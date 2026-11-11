//! Los errores del almacén se cuentan en español claro y con el detalle técnico
//! aparte, plegado bajo «Detalles» (T19.1 / PM-UX-1).

use super::tests::{client, listed};
use super::*;
use bevy_egui::egui;
use project_store::{Fault, IdSource, Op, RandomIdsForTests};

fn desconocido() -> ProjectId {
    RandomIdsForTests::new(1234).new_id()
}

#[test]
fn un_aviso_de_fallo_separa_la_frase_clara_del_detalle_tecnico() {
    let mut state = ProjectsScreenRes::default();
    state.push_failure("No se pudo eliminar «Grulla».", StoreError::NotFound);
    let aviso = &state.notices()[0];
    assert_eq!(aviso.level, Level::Error);
    assert_eq!(aviso.text, "No se pudo eliminar «Grulla».");
    assert_eq!(aviso.details.as_deref(), Some(StoreError::NotFound.to_string().as_str()));
    assert!(!aviso.text.contains(&StoreError::NotFound.to_string()));
}

#[test]
fn un_aviso_normal_no_tiene_detalles() {
    let mut state = ProjectsScreenRes::default();
    state.push_notice(Level::Info, "hola", None);
    assert_eq!(state.notices()[0].details, None);
}

#[test]
fn crear_un_proyecto_que_falla_deja_el_detalle_aparte() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    c.inline_store().unwrap().vfs().inject(Op::Write, "project.origami", Fault::Quota, None);
    state.new_project(0.0, &mut c);
    super::tests::pump(&mut state, &mut c);
    let aviso = &state.notices()[0];
    assert_eq!(aviso.text, "No se pudo crear el proyecto.");
    assert!(aviso.details.as_deref().is_some_and(|d| !d.is_empty()), "{aviso:?}");
    assert!(!state.is_busy(), "el fallo libera la pantalla");
}

#[test]
fn eliminar_restaurar_y_exportar_un_inexistente_dicen_la_causa() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    listed(&mut state, &mut c);
    let id = desconocido();
    state.delete_project(id, &mut c);
    state.restore_project(id, &mut c);
    state.export_project(id, &mut c);
    super::tests::pump(&mut state, &mut c);
    let textos: Vec<&str> = state.notices().iter().map(|n| n.text.as_str()).collect();
    assert_eq!(textos.len(), 3, "{textos:?}");
    for aviso in state.notices() {
        assert!(aviso.text.ends_with('.'), "frase clara: {}", aviso.text);
    }
    // Eliminar y exportar cuentan el detalle técnico aparte; restaurar uno que ya no
    // existe (se purgó) lo dice con palabras, sin volcado de error (L19c).
    let con_detalle = state.notices().iter().filter(|n| n.details.is_some()).count();
    assert_eq!(con_detalle, 2, "{:?}", state.notices());
    assert!(textos.iter().any(|t| t.contains("para siempre")), "{textos:?}");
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

    #[test]
    fn el_aviso_enseña_la_frase_y_un_detalles_plegado() {
        let mut state = ProjectsScreenRes::default();
        state.push_failure(
            "No se pudo eliminar «Grulla».",
            StoreError::Io("clave-tecnica-9f2".into()),
        );
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let mut t = Vec::new();
        for i in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(pantalla),
                time: Some(f64::from(i) * 0.1),
                ..Default::default()
            };
            t = texts(&ctx.run(input, |ctx| paint_projects(ctx, &mut state, UtcMillis(0))).shapes);
        }
        assert!(t.iter().any(|x| x.contains("No se pudo eliminar «Grulla».")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("Detalles")), "{t:?}");
        assert!(!t.iter().any(|x| x.contains("clave-tecnica-9f2")), "plegado: {t:?}");
    }

    #[test]
    fn un_aviso_sin_detalles_no_pinta_detalles() {
        let mut state = ProjectsScreenRes::default();
        state.push_notice(Level::Info, "Todo bien", None);
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
        let t = texts(&ctx.run(input, |ctx| paint_projects(ctx, &mut state, UtcMillis(0))).shapes);
        assert!(!t.iter().any(|x| x.contains("Detalles")), "{t:?}");
    }
}
