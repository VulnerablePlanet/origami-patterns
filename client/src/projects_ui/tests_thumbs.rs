//! Miniaturas perezosas (T16.3): solo se piden las de las tarjetas que se ven (más
//! una pantalla), una vez cada una, y se invalidan cuando el proyecto cambia.

use super::tests::{client, existing, listed, pump};
use super::*;
use project_store::block_on::block_on;
use project_store::{Health, IdSource, ProjectMeta, ProjectName, RandomIdsForTests};

fn proyecto(id: ProjectId, n: usize, modified: i64) -> ListedProject {
    ListedProject {
        meta: ProjectMeta {
            id,
            name: ProjectName::parse(&format!("P{n:03}")).unwrap(),
            created_at: UtcMillis(0),
            modified_at: UtcMillis(modified),
            trashed_at: None,
            format_version: 1,
            revision: 0,
        },
        health: Health::Ok,
        locked_elsewhere: false,
        cache_stale: false,
    }
}

/// `n` proyectos inventados (sin pasar por el almacén: rasterizar 200 miniaturas en
/// depuración tardaría minutos y aquí no se prueba el rasterizador). Con fechas
/// distintas, así que la lista (más recientes primero) es P{n-1}, ..., P000.
fn lista(n: usize) -> (ProjectsScreenRes, StoreClientRes, Vec<ProjectId>) {
    let src = RandomIdsForTests::new(41);
    let ids: Vec<ProjectId> = (0..n).map(|_| src.new_id()).collect();
    let state = ProjectsScreenRes {
        projects: ids.iter().enumerate().map(|(i, id)| proyecto(*id, i, i as i64)).collect(),
        loaded: true,
        ..Default::default()
    };
    (state, client(), ids)
}

fn respuestas(state: &mut ProjectsScreenRes, c: &mut StoreClientRes) -> usize {
    let envelopes = c.drain();
    let n = envelopes.len();
    for e in envelopes {
        state.on_reply(&e, c);
    }
    n
}

#[test]
fn con_200_proyectos_solo_se_piden_las_del_recorte() {
    let (mut state, mut c, _) = lista(200);
    state.set_viewport(0..16);
    assert_eq!(state.request_thumbs(&mut c), 16);
    assert_eq!(c.drain().len(), 16, "y al almacén solo llegaron esas 16");
}

#[test]
fn pedir_otra_vez_lo_mismo_no_repite_peticiones_ni_las_pendientes() {
    let (mut state, mut c, _) = lista(200);
    state.set_viewport(0..16);
    state.request_thumbs(&mut c);
    assert_eq!(state.request_thumbs(&mut c), 0, "ya pendientes");
    respuestas(&mut state, &mut c);
    assert_eq!(state.request_thumbs(&mut c), 0, "ya resueltas");
    assert!(c.drain().is_empty());
}

#[test]
fn al_desplazarse_solo_se_piden_las_nuevas() {
    let (mut state, mut c, _) = lista(200);
    state.set_viewport(0..16);
    state.request_thumbs(&mut c);
    respuestas(&mut state, &mut c);
    state.set_viewport(8..24);
    assert_eq!(state.request_thumbs(&mut c), 8, "las de 16..24");
}

#[test]
fn un_recorte_fuera_de_la_lista_no_pide_nada() {
    let (mut state, mut c, _) = lista(10);
    state.set_viewport(500..600);
    assert_eq!(state.request_thumbs(&mut c), 0);
    state.set_viewport(8..600);
    assert_eq!(state.request_thumbs(&mut c), 2, "solo las que existen");
}

#[test]
fn sin_respuesta_esta_pendiente_y_sin_miniatura_se_pinta_el_papel() {
    let (mut state, mut c, ids) = lista(3);
    state.set_viewport(0..3);
    state.request_thumbs(&mut c);
    assert!(state.thumb_pending(ids[0]));
    assert!(state.thumb_image(ids[0]).is_none());
    respuestas(&mut state, &mut c); // los proyectos inventados no tienen miniatura
    assert!(!state.thumb_pending(ids[0]), "resuelta: ya no se espera");
    assert!(state.thumb_image(ids[0]).is_none(), "no existe: marcador de papel");
}

#[test]
fn una_miniatura_real_llega_decodificada() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla"); // al crear se genera su miniatura
    listed(&mut state, &mut c);
    state.set_viewport(0..1);
    assert_eq!(state.request_thumbs(&mut c), 1);
    pump(&mut state, &mut c);
    let thumb = state.thumb_image(id).expect("llegó");
    assert!(thumb.width > 0 && thumb.width <= 256 && thumb.height > 0);
    assert_eq!(thumb.rgba.len(), (thumb.width * thumb.height * 4) as usize);
}

#[test]
fn si_el_proyecto_cambia_la_miniatura_vieja_se_descarta_y_se_vuelve_a_pedir() {
    let (mut state, mut c, ids) = lista(3);
    state.set_viewport(0..3);
    state.request_thumbs(&mut c);
    respuestas(&mut state, &mut c);
    assert_eq!(state.request_thumbs(&mut c), 0);
    // El proyecto 1 se guardó más tarde (otra fecha de modificación).
    state.projects[1].meta.modified_at = UtcMillis(1_000);
    assert_eq!(state.request_thumbs(&mut c), 1, "solo el que cambió");
    assert!(state.thumb_pending(ids[1]), "y mientras llega, pendiente");
}

#[test]
fn un_proyecto_danado_no_pide_miniatura() {
    let (mut state, mut c, _) = lista(3);
    state.projects[0].health = Health::Damaged("roto".into());
    state.set_viewport(0..3);
    assert_eq!(state.request_thumbs(&mut c), 2);
}

#[test]
fn la_busqueda_y_el_orden_cambian_que_tarjetas_hay_en_el_recorte() {
    let (mut state, mut c, _) = lista(50);
    state.set_query("P04"); // P040..P049: 10 proyectos
    state.set_viewport(0..100);
    assert_eq!(state.request_thumbs(&mut c), 10, "solo las que pasan el filtro");
}

#[test]
fn la_respuesta_de_un_proyecto_ya_cambiado_no_pisa_la_nueva_peticion() {
    let (mut state, mut c, ids) = lista(1);
    state.set_viewport(0..1);
    state.request_thumbs(&mut c);
    let vieja = c.drain();
    state.projects[0].meta.modified_at = UtcMillis(9_999);
    state.request_thumbs(&mut c); // pide de nuevo con la fecha nueva
    for e in vieja {
        state.on_reply(&e, &mut c); // llega la respuesta de la petición vieja
    }
    assert!(state.thumb_pending(ids[0]), "sigue esperando la buena");
}

#[test]
fn al_releer_la_lista_se_sueltan_las_miniaturas_de_lo_que_ya_no_esta() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    state.set_viewport(0..1);
    state.request_thumbs(&mut c);
    pump(&mut state, &mut c);
    assert!(state.thumb_image(id).is_some());
    c.submit(StoreRequest::Trash { id });
    c.submit(StoreRequest::Purge { id });
    c.drain();
    listed(&mut state, &mut c);
    assert!(state.thumbs.is_empty(), "no se acumula memoria de proyectos borrados");
}

// ---- Cuándo se regenera la miniatura (T16.4) ----
//
// Sale del almacén (`ThumbPolicy`): al crear, al salir del proyecto y al importar se
// regenera; el autoguardado NUNCA (rasterizar cuesta ~150 ms en depuración cada 20 s).
// Aquí se cuentan las escrituras de `thumb.png` desde la pantalla.

fn escrituras_de_miniatura(c: &StoreClientRes) -> usize {
    c.inline_store().unwrap().vfs().write_count("thumb.png")
}

#[test]
fn crear_un_proyecto_regenera_su_miniatura_una_vez() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    assert_eq!(escrituras_de_miniatura(&c), 0);
    state.new_project(0.0, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(escrituras_de_miniatura(&c), 1);
}

#[test]
fn importar_un_origami_regenera_su_miniatura() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let bytes = formats::project::save_project("Grulla", &Default::default(), None).into_bytes();
    state.import_files(
        vec![IncomingFile { name: "grulla.origami".into(), bytes: Ok(bytes) }],
        &mut c,
    );
    pump(&mut state, &mut c);
    assert_eq!(escrituras_de_miniatura(&c), 1);
}

#[test]
fn importar_un_patron_deja_la_miniatura_del_contenido_no_la_del_papel_vacio() {
    const FOLD: &str = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0],[0,2]],"edges_assignment":["B","B","B","B","V"]}"#;
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let vacio = existing(&mut c, "Vacío");
    state.import_files(
        vec![IncomingFile { name: "cuadrado.fold".into(), bytes: Ok(FOLD.as_bytes().to_vec()) }],
        &mut c,
    );
    pump(&mut state, &mut c);
    listed(&mut state, &mut c);
    let importado = state.projects.iter().find(|p| p.meta.id != vacio).unwrap().meta.id;
    let store = c.inline_store().unwrap();
    let miniatura = |id| block_on(store.thumbnail(id)).unwrap().unwrap().expect("tiene miniatura");
    assert_ne!(miniatura(importado), miniatura(vacio), "la del patrón no es la del papel vacío");
}

// ---- LOW 4 (L19c): la memoria de las miniaturas está acotada ----

fn miniatura_de_prueba() -> project_store::Thumb {
    project_store::Thumb { width: 64, height: 64, rgba: vec![200; 64 * 64 * 4] }
}

#[test]
fn tras_subir_la_textura_la_copia_de_cpu_se_libera() {
    let (mut state, mut c, ids) = lista(1);
    state.set_viewport(0..1);
    state.request_thumbs(&mut c);
    let stamp = state.projects[0].meta.modified_at;
    state.thumb_arrived(ids[0], stamp, Some(miniatura_de_prueba()));
    assert_eq!(
        state.thumb_cpu_bytes(),
        64 * 64 * 4,
        "recién llegada: los píxeles esperan la subida"
    );
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        let handle = ctx.load_texture(
            "t",
            egui::ColorImage::from_rgba_unmultiplied(
                [64, 64],
                &state.thumb_image(ids[0]).unwrap().rgba,
            ),
            egui::TextureOptions::LINEAR,
        );
        state.set_thumb_texture(ids[0], handle);
    });
    assert_eq!(state.thumb_cpu_bytes(), 0, "ya está en la GPU: sobra la copia de CPU");
    assert!(state.thumb_texture(ids[0]).is_some());
    // Y el tamaño sigue sabiéndose (para pintarla con su proporción).
    let t = state.thumb_image(ids[0]).expect("sigue el tamaño");
    assert_eq!((t.width, t.height), (64, 64));
}

/// Recorrer la lista de punta a punta con 2000 proyectos no hace crecer la memoria: las
/// texturas de las tarjetas lejanas se sueltan (LRU con tope).
#[test]
fn con_2000_proyectos_recorridos_la_memoria_retenida_esta_acotada() {
    let (mut state, mut c, _) = lista(2000);
    let ctx = egui::Context::default();
    let mut texturas_vivas = 0usize;
    let mut pico = 0usize;
    for inicio in (0..2000).step_by(16) {
        state.set_viewport(inicio..(inicio + 16).min(2000));
        state.request_thumbs(&mut c);
        // El almacén contestaría «no hay» (proyectos inventados): se inyecta la miniatura.
        let pendientes: Vec<(ProjectId, UtcMillis)> = state
            .thumbs
            .iter()
            .filter(|(_, s)| matches!(s.state, ThumbState::Pending))
            .map(|(id, s)| (*id, s.stamp))
            .collect();
        for (id, stamp) in pendientes {
            state.thumb_arrived(id, stamp, Some(miniatura_de_prueba()));
            let _ = ctx.run(Default::default(), |ctx| {
                let thumb = state.thumb_image(id).unwrap();
                let image = egui::ColorImage::from_rgba_unmultiplied([64, 64], &thumb.rgba);
                let handle =
                    ctx.load_texture(format!("m-{id:?}"), image, egui::TextureOptions::LINEAR);
                state.set_thumb_texture(id, handle);
            });
        }
        texturas_vivas = state
            .thumbs
            .values()
            .filter(|s| matches!(&s.state, ThumbState::Ready { texture: Some(_), .. }))
            .count();
        pico = pico.max(texturas_vivas).max(state.thumb_slots());
        assert_eq!(state.thumb_cpu_bytes(), 0);
    }
    let _ = texturas_vivas;
    assert!(
        pico <= MAX_THUMB_SLOTS,
        "pico de {pico} miniaturas retenidas (tope {MAX_THUMB_SLOTS})"
    );
}

#[test]
fn las_miniaturas_del_recorte_visible_nunca_se_expulsan() {
    let (mut state, mut c, _) = lista(200);
    for inicio in (0..200).step_by(16) {
        state.set_viewport(inicio..inicio + 16);
        state.request_thumbs(&mut c);
    }
    state.set_viewport(184..200);
    state.request_thumbs(&mut c);
    let visibles = state.cards(UtcMillis(0))[184..200].iter().map(|c| c.id).collect::<Vec<_>>();
    for id in visibles {
        assert!(state.thumbs.contains_key(&id), "la tarjeta visible conserva su hueco");
    }
}
