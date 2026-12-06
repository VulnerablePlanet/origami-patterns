//! L19c LOW 5–8 y 10 sobre la pantalla de proyectos: los avisos no se acumulan, la
//! carga fallida se puede reintentar, un almacén mudo no deja «Abriendo…» eterno, los
//! avisos con «Deshacer» corren en las dos pantallas, y los casos de «ya no existe».

use super::tests::{client, existing, listed, pump};
use super::*;

// ---- Avisos de la lista: sin acumulación ----

#[test]
fn los_avisos_no_crecen_sin_limite_y_se_queda_el_mas_reciente() {
    let mut state = ProjectsScreenRes::default();
    for n in 0..40 {
        state.push_notice(Level::Warning, format!("aviso {n}"), None);
    }
    assert!(state.notices().len() <= MAX_NOTICES, "{}", state.notices().len());
    assert_eq!(state.notices().last().unwrap().text, "aviso 39");
}

#[test]
fn un_aviso_repetido_se_agrupa_en_vez_de_duplicarse() {
    let mut state = ProjectsScreenRes::default();
    state.push_failure("No se pudo leer tu lista de proyectos.", "x");
    state.push_failure("No se pudo leer tu lista de proyectos.", "x");
    state.push_failure("No se pudo leer tu lista de proyectos.", "x");
    assert_eq!(state.notices().len(), 1);
}

#[test]
fn los_avisos_informativos_caducan_y_los_de_error_se_quedan() {
    let mut state = ProjectsScreenRes::default();
    state.push_notice(Level::Info, "Se importó «A».", None);
    state.push_notice(Level::Error, "No se pudo importar B.", None);
    state.tick_notices(NOTICE_INFO_SECS - 1.0);
    assert_eq!(state.notices().len(), 2, "aún no caduca");
    state.tick_notices(2.0);
    assert_eq!(state.notices().len(), 1, "el informativo caducó");
    assert_eq!(state.notices()[0].level, Level::Error);
}

// ---- «Cargando tus proyectos…» con error y reintento ----

#[test]
fn si_la_lista_falla_deja_de_decir_cargando_y_ofrece_reintentar() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    state.visit(&mut c);
    // La respuesta de la lista es un error (disco que no contesta, carpeta ilegible…).
    let list = *state.tags.iter().find(|(_, t)| **t == Tag::List).unwrap().0;
    state.on_reply(
        &StoreEnvelope { id: list, result: Err(StoreError::Io("disco caído".into())) },
        &mut c,
    );
    assert!(state.load_failed());
    assert!(!state.is_loaded());
    // Reintentar vuelve a pedir la lista y quita el error.
    state.apply_intent(Intent::RetryList, 0.0, &mut c);
    assert!(!state.load_failed());
    pump(&mut state, &mut c);
    assert!(state.is_loaded());
}

// ---- Un almacén que no contesta no deja «Abriendo…» eterno ----

#[test]
fn si_el_almacen_no_contesta_abrir_termina_con_aviso_y_salida() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    assert!(state.open_project(id, &mut c));
    // No se entregan las respuestas: el hilo del almacén «murió».
    assert!(state.is_busy());
    state.tick_flow(FLOW_TIMEOUT_SECS - 1.0);
    assert!(state.is_busy(), "aún se espera");
    state.tick_flow(2.0);
    assert!(!state.is_busy(), "se acabó la espera: se puede volver a intentar");
    assert!(
        state.notices().iter().any(|n| n.text.contains("no responde")),
        "{:?}",
        state.notices()
    );
    // Si la respuesta llegara tarde, ya no mete al usuario en un proyecto que no pidió.
    assert!(pump(&mut state, &mut c).is_none());
}

#[test]
fn crear_sin_respuesta_tambien_termina() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    assert!(state.new_project(0.0, &mut c));
    state.tick_flow(FLOW_TIMEOUT_SECS + 1.0);
    assert!(!state.is_busy());
}

// ---- «Deshacer» ----

#[test]
fn deshacer_tras_purgar_el_proyecto_lo_dice_claro() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    state.delete_project(id, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.toasts.items().len(), 1);
    // Otra ventana (o el plazo) lo purga para siempre.
    c.submit(StoreRequest::Purge { id });
    c.drain();
    let toast = state.toasts.items()[0].id;
    state.press_toast(toast, &mut c);
    pump(&mut state, &mut c);
    let aviso = state.notices().iter().map(|n| n.text.as_str()).collect::<Vec<_>>().join(" | ");
    assert!(
        aviso.contains("para siempre") && aviso.contains("Grulla"),
        "mensaje claro, no un error técnico: {aviso}"
    );
}

#[test]
fn abrir_algo_que_ya_no_existe_refresca_la_lista() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    // Desaparece del almacén mientras la lista aún lo enseña.
    c.submit(StoreRequest::Trash { id });
    c.submit(StoreRequest::Purge { id });
    c.drain();
    assert!(state.open_project(id, &mut c));
    pump(&mut state, &mut c);
    assert!(state.list_stale, "la lista quedó vieja: hay que releerla");
    assert!(!state.is_busy());
}

// ---- El reloj corre en las dos pantallas ----

#[test]
fn los_avisos_con_deshacer_siguen_corriendo_en_el_editor() {
    let mut app = crate::app_screen::tests::app(); // arranca en el editor
    app.init_resource::<Time>().init_resource::<ProjectsScreenRes>();
    app.add_systems(Update, projects_clock);
    assert!(matches!(
        app.world().resource::<crate::app_screen::AppScreenRes>().screen(),
        crate::app_screen::AppScreen::Editor(_)
    ));
    let id = project_store::RandomIdsForTests::new(9);
    let id = project_store::IdSource::new_id(&id);
    app.world_mut().resource_mut::<ProjectsScreenRes>().toasts.push_undo("Se eliminó «X».", id);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_secs_f32(crate::toasts::UNDO_SECS + 1.0));
    app.update();
    assert!(
        app.world().resource::<ProjectsScreenRes>().toasts.items().is_empty(),
        "el aviso caducó aunque no se esté en la lista"
    );
}

// ---- Errores de trabajo en segundo plano (el `init` del almacén) ----

#[test]
fn un_error_del_arranque_del_almacen_se_muestra() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let env = StoreEnvelope {
        id: ReqId::BACKGROUND,
        result: Err(StoreError::Io("no se pudo barrer la carpeta".into())),
    };
    state.on_reply(&env, &mut c);
    let aviso = &state.notices()[0];
    assert!(aviso.text.contains("arrancar"), "{aviso:?}");
    assert!(aviso.details.as_deref().is_some_and(|d| d.contains("barrer")), "{aviso:?}");
    // Lo que sale bien en segundo plano no avisa de nada.
    let bien = StoreEnvelope {
        id: ReqId::BACKGROUND,
        result: Ok(StoreReply::MetaPersisted { written: 2 }),
    };
    state.on_reply(&bien, &mut c);
    assert_eq!(state.notices().len(), 1);
}

// ---- L19d: la respuesta que llega TARDE no deja un bloqueo huérfano ----

/// ¿Sigue el bloqueo del almacén en memoria tomado por «nosotros»? (Otra ventana no
/// puede tomarlo; si estuviera libre, esta lo toma y el test ya no mira nada más.)
fn bloqueado(c: &StoreClientRes, id: ProjectId) -> bool {
    use project_store::Locks;
    let otra = c.inline_locks().unwrap().peer("testigo");
    project_store::block_on::block_on(otra.acquire(id)).unwrap().is_err()
}

#[test]
fn una_respuesta_tardia_escribible_libera_su_bloqueo_y_no_cambia_la_pantalla() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    assert!(state.open_project(id, &mut c));
    assert!(bloqueado(&c, id), "el almacén ya tomó el bloqueo");
    state.tick_flow(FLOW_TIMEOUT_SECS + 1.0);
    // La respuesta (Acquired) llega después del tope.
    assert!(pump(&mut state, &mut c).is_none(), "no entra en ningún proyecto");
    assert!(!bloqueado(&c, id), "el bloqueo tardío se soltó");
    assert!(!state.is_busy());
}

#[test]
fn una_apertura_tardia_ya_leida_tambien_libera_su_bloqueo() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    assert!(state.open_project(id, &mut c));
    // Acquired llega a tiempo; el Open sale y su respuesta se queda sin entregar.
    let acquired = c.drain();
    for e in &acquired {
        assert!(state.on_reply(e, &mut c).is_none());
    }
    assert!(bloqueado(&c, id));
    state.tick_flow(FLOW_TIMEOUT_SECS + 1.0);
    assert!(pump(&mut state, &mut c).is_none());
    assert!(!bloqueado(&c, id), "el Opened tardío soltó el bloqueo");
}

#[test]
fn una_respuesta_tardia_de_solo_lectura_no_suelta_el_bloqueo_de_otra_ventana() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    let otra = c.inline_locks().unwrap().peer("otra ventana");
    project_store::block_on::block_on(project_store::Locks::acquire(&otra, id)).unwrap().unwrap();
    assert!(state.open_project(id, &mut c));
    // Locked: se abre para mirar (Open sin bloqueo propio).
    for e in c.drain() {
        assert!(state.on_reply(&e, &mut c).is_none());
    }
    state.tick_flow(FLOW_TIMEOUT_SECS + 1.0);
    let antes = c.submit(StoreRequest::List).0;
    assert!(pump(&mut state, &mut c).is_none());
    let despues = c.submit(StoreRequest::List).0;
    assert_eq!(despues, antes + 1, "una respuesta sin bloqueo propio no manda ningún Release");
    assert!(bloqueado(&c, id), "el bloqueo ajeno sigue intacto: no se mandó ningún Release");
}

#[test]
fn reabrir_el_mismo_proyecto_tras_el_tope_deja_un_solo_bloqueo_vivo() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    assert!(state.open_project(id, &mut c));
    state.tick_flow(FLOW_TIMEOUT_SECS + 1.0);
    // El usuario lo vuelve a pedir ANTES de que llegue la respuesta vieja.
    assert!(state.open_project(id, &mut c));
    let opened = pump(&mut state, &mut c).expect("la reapertura entra");
    assert!(opened.writable && opened.id == id);
    assert!(bloqueado(&c, id), "el bloqueo de la reapertura NO se soltó con la respuesta vieja");
}

#[test]
fn un_crear_tardio_no_abre_nada_y_refresca_la_lista() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    listed(&mut state, &mut c);
    assert!(state.new_project(0.0, &mut c));
    state.tick_flow(FLOW_TIMEOUT_SECS + 1.0);
    assert!(pump(&mut state, &mut c).is_none(), "no abre un proyecto que ya no se esperaba");
    assert!(state.list_stale, "el proyecto creado tarde aún no está en la lista");
    assert!(!state.is_busy());
}

#[test]
fn una_respuesta_tardia_no_suelta_el_bloqueo_del_proyecto_ya_entregado() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    assert!(state.open_project(id, &mut c));
    state.tick_flow(FLOW_TIMEOUT_SECS + 1.0);
    assert!(state.open_project(id, &mut c));
    // Las dos respuestas Acquired: la vieja (r1) y la de la reapertura (r2). Se entrega
    // primero la nueva (un orden que el hilo no debería dar, pero no se confía en él).
    let mut replies = c.drain();
    let vieja = replies.remove(0);
    for e in replies {
        assert!(state.on_reply(&e, &mut c).is_none());
    }
    let opened = pump(&mut state, &mut c).expect("la reapertura entra");
    assert!(opened.writable);
    assert!(state.on_reply(&vieja, &mut c).is_none());
    assert!(bloqueado(&c, id), "la respuesta vieja NO suelta el bloqueo del proyecto entregado");
}

// ---- Avisos largos: ajuste de linea, sin desbordar el panel (P3a) ----

/// Ventana de la prueba: la barra de herramientas de la lista necesita ~480 px y, si no
/// cabe, ENSANCHA el panel entero (egui expande `max_rect`): con 400 px el aviso se
/// ajustaria a un ancho que no es el de la ventana. A 400 px del PANEL se prueba en
/// `paint::tests` (`paint_notices` solo).
const ANCHO_VENTANA: f32 = 600.0;

/// Lo mas a la derecha que llega el texto de los avisos (los que empiezan por `inicio`) y
/// cuantos textos son.
fn derecha_de_los_avisos(state: &mut ProjectsScreenRes, ancho: f32, inicio: &str) -> (f32, usize) {
    fn walk(s: &egui::Shape, inicio: &str, out: &mut Vec<f32>) {
        match s {
            egui::Shape::Text(t) if t.galley.text().starts_with(inicio) => {
                out.push(t.visual_bounding_rect().right())
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, inicio, out)),
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(ancho, 300.0));
    let mut derechas = Vec::new();
    for _ in 0..3 {
        derechas.clear();
        let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
        let full = ctx.run(input, |ctx| paint_projects(ctx, state, UtcMillis(0)));
        full.shapes.iter().for_each(|s| walk(&s.shape, inicio, &mut derechas));
    }
    (derechas.iter().copied().fold(0.0, f32::max), derechas.len())
}

fn aviso_de(letras: usize) -> String {
    let texto = "Aviso largo del import con muchas palabras sueltas ".repeat(letras / 50 + 1);
    texto.chars().take(letras).collect()
}

#[test]
fn un_aviso_largo_se_ajusta_y_no_desborda_el_panel() {
    let mut state = ProjectsScreenRes::default();
    state.push_notice(Level::Warning, aviso_de(300), None);
    let (derecha, textos) = derecha_de_los_avisos(&mut state, ANCHO_VENTANA, "Aviso largo");
    assert_eq!(textos, 1, "el aviso se pinta una vez");
    assert!(derecha <= ANCHO_VENTANA, "el aviso llega a {derecha} px de {ANCHO_VENTANA}");
}

/// Triangulacion: con «Abrir» y «×» al lado el aviso tambien cabe, y uno corto no se parte.
#[test]
fn un_aviso_largo_con_boton_abrir_cabe_y_uno_corto_queda_en_una_linea() {
    let mut state = ProjectsScreenRes::default();
    state.push_notice(
        Level::Info,
        aviso_de(300),
        Some(ProjectId::parse("0190a1b2-c3d4-4e5f-8a9b-0c1d2e3f4a5b").unwrap()),
    );
    let (derecha, textos) = derecha_de_los_avisos(&mut state, ANCHO_VENTANA, "Aviso largo");
    assert_eq!(textos, 1);
    assert!(derecha <= ANCHO_VENTANA, "el aviso llega a {derecha} px de {ANCHO_VENTANA}");

    let mut corto = ProjectsScreenRes::default();
    corto.push_notice(Level::Info, "Aviso largo breve.", None);
    let (derecha, _) = derecha_de_los_avisos(&mut corto, ANCHO_VENTANA, "Aviso largo");
    assert!(derecha < 200.0, "{derecha}");
}
