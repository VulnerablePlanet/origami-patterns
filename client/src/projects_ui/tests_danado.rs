//! Un proyecto DAÑADO no entra al editor: su fila explica el error y ofrece
//! «Exportar bruto» y «Eliminar» (T17.3 / PM-OPEN-1 / PS-META-3).

use super::tests::{client, existing, listed, pump};
use super::*;
use bevy_egui::egui;
use project_store::block_on::block_on;
use project_store::{VPath, Vfs};

const BASURA: &[u8] = b"esto no es json";

/// Un proyecto cuyo `.origami` no se puede leer (y sin `meta.json`, para que el
/// listado tenga que mirarlo y lo marque dañado).
pub(super) fn danado(c: &mut StoreClientRes) -> ProjectId {
    let id = existing(c, "Roto");
    let dir = VPath::root().join(&id.as_dir_name()).unwrap();
    let vfs = c.inline_store().unwrap().vfs();
    block_on(vfs.write_atomic(&dir.join("project.origami").unwrap(), BASURA)).unwrap().unwrap();
    block_on(vfs.remove_file(&dir.join("meta.json").unwrap())).unwrap().unwrap();
    id
}

fn tarjeta(state: &ProjectsScreenRes, id: ProjectId) -> Card {
    state.cards(UtcMillis(0)).into_iter().find(|c| c.id == id).expect("tarjeta")
}

#[test]
fn la_fila_danada_ofrece_exportar_bruto_y_eliminar_y_la_sana_nada() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let roto = danado(&mut c);
    let sano = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    assert_eq!(tarjeta(&state, roto).row_actions(), vec![RowAction::ExportRaw, RowAction::Delete]);
    assert_eq!(tarjeta(&state, sano).row_actions(), vec![]);
    assert_eq!(RowAction::ExportRaw.label(), "Exportar bruto");
}

/// Abrirlo no pide nada al almacén (ni el bloqueo) y no hay nada que adoptar.
#[test]
fn abrir_un_proyecto_danado_no_entra_al_editor_ni_toma_el_bloqueo() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = danado(&mut c);
    listed(&mut state, &mut c);
    assert!(!state.open_project(id, &mut c));
    assert!(pump(&mut state, &mut c).is_none());
    assert!(c.drain().is_empty(), "ni Acquire ni Open");
    assert!(!state.is_busy());
}

/// «Exportar bruto» entrega los bytes TAL CUAL (también si no son un `.origami`).
#[test]
fn exportar_bruto_entrega_los_bytes_sin_interpretarlos() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = danado(&mut c);
    listed(&mut state, &mut c);
    state.export_project(id, &mut c);
    pump(&mut state, &mut c);
    let (nombre, bytes) = state.take_export().expect("export listo");
    assert_eq!(bytes, BASURA);
    assert!(nombre.ends_with(".origami"), "{nombre}");
}

/// «Eliminar» lo manda a la papelera con «Deshacer», como cualquier otro.
#[test]
fn eliminar_un_proyecto_danado_lo_manda_a_la_papelera_con_deshacer() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = danado(&mut c);
    listed(&mut state, &mut c);
    assert!(state.delete_project(id, &mut c));
    pump(&mut state, &mut c);
    assert_eq!(state.toasts.items().len(), 1);
    state.show_trash(&mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.trash_count(), 1);
    assert!(state.cards(UtcMillis(0)).is_empty());
}

mod pintado {
    use super::*;

    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    fn pintado(state: &mut ProjectsScreenRes) -> Vec<String> {
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let mut out = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            let full = ctx.run(input, |ctx| paint_projects(ctx, state, UtcMillis(0)));
            out = texts(&full.shapes);
        }
        out
    }

    #[test]
    fn la_tarjeta_danada_explica_el_error_y_enseña_sus_dos_botones() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        danado(&mut c);
        listed(&mut state, &mut c);
        let t = pintado(&mut state);
        for esperado in ["No se puede abrir", "ilegible", "Dañado", "Exportar bruto", "Eliminar"] {
            assert!(t.iter().any(|x| x.contains(esperado)), "falta «{esperado}»: {t:?}");
        }
    }

    #[test]
    fn la_tarjeta_sana_no_enseña_exportar_bruto() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        let t = pintado(&mut state);
        assert!(!t.iter().any(|x| x.contains("Exportar bruto")), "{t:?}");
    }
}
