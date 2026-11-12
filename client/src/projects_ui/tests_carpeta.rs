//! La pantalla de proyectos y el ajuste «Carpeta de proyectos…» (T18.2 / T18.5):
//! el botón que abre el panel, el cambio de raíz y «Elegir otra».

use super::tests::{client, existing, listed};
use super::*;
use bevy_egui::egui;

#[test]
fn el_intent_de_carpeta_de_proyectos_se_atiende_una_sola_vez() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    assert!(!state.take_folder_request());
    state.apply_intent(Intent::OpenFolderSettings, 0.0, &mut c);
    assert!(state.take_folder_request());
    assert!(!state.take_folder_request(), "una sola vez");
}

/// Al cambiar de carpeta lo que se sabía de la anterior no vale, y la lista se pide
/// de nuevo en la raíz nueva.
#[test]
fn cambiar_de_raiz_vacia_la_lista_y_vuelve_a_pedirla() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    assert_eq!(state.cards(UtcMillis(0)).len(), 1);
    state.push_notice(Level::Info, "se conserva", None);
    state.reset_for_new_root();
    assert!(state.cards(UtcMillis(0)).is_empty(), "nada de la raíz anterior");
    assert!(!state.is_loaded());
    assert_eq!(state.notices().len(), 1, "los avisos no se pierden");
    // La siguiente visita vuelve a pedir la lista.
    c.drain();
    state.visit(&mut c);
    assert!(
        c.drain().iter().any(|e| matches!(e.result, Ok(StoreReply::Listed(_)))),
        "volvió a pedir la lista"
    );
}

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

fn posicion_de(shapes: &[egui::epaint::ClippedShape], parte: &str) -> egui::Pos2 {
    fn walk(shape: &egui::Shape, parte: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(parte) => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, parte)),
            _ => None,
        }
    }
    shapes.iter().find_map(|s| walk(&s.shape, parte)).unwrap_or_else(|| panic!("sin «{parte}»"))
}

fn frame(
    ctx: &egui::Context,
    state: &mut ProjectsScreenRes,
    time: f64,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
    let input = egui::RawInput {
        screen_rect: Some(pantalla),
        time: Some(time),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| paint_projects(ctx, state, UtcMillis(0)))
}

fn pulsar(pos: egui::Pos2) -> Vec<egui::Event> {
    let boton = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    vec![egui::Event::PointerMoved(pos), boton(true), boton(false)]
}

/// En escritorio la lista ofrece «Carpeta de proyectos…» y el botón abre el panel.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn la_lista_ofrece_carpeta_de_proyectos_y_el_boton_lo_pide() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    let ctx = egui::Context::default();
    frame(&ctx, &mut state, 0.0, vec![]);
    let full = frame(&ctx, &mut state, 0.1, vec![]);
    assert!(texts(&full.shapes).iter().any(|t| t.contains("Carpeta de proyectos")));
    let pos = posicion_de(&full.shapes, "Carpeta de proyectos");
    frame(&ctx, &mut state, 0.2, pulsar(pos));
    frame(&ctx, &mut state, 0.3, vec![]);
    assert!(state.take_intents().contains(&Intent::OpenFolderSettings));
}

fn con_problema() -> ProjectsScreenRes {
    let mut state = ProjectsScreenRes::default();
    state.set_root_problem(Some(RootProblem {
        message: "La carpeta «E:\\proyectos» ya no está disponible.".into(),
        detail: "unidad desconectada".into(),
        default_dir: Some(std::path::PathBuf::from("C:\\datos\\proyectos")),
        can_retry: true,
    }));
    state
}

/// T18.5: la pantalla completa ofrece las tres salidas.
#[test]
fn la_pantalla_de_carpeta_no_encontrada_ofrece_reintentar_elegir_otra_y_la_de_por_defecto() {
    let mut state = con_problema();
    let ctx = egui::Context::default();
    frame(&ctx, &mut state, 0.0, vec![]);
    let full = frame(&ctx, &mut state, 0.1, vec![]);
    let t = texts(&full.shapes);
    for esperado in ["Reintentar", "Elegir otra", "Usar la carpeta por defecto"] {
        assert!(t.iter().any(|x| x.contains(esperado)), "falta «{esperado}»: {t:?}");
    }
}

#[test]
fn elegir_otra_se_anota_como_eleccion_del_usuario() {
    let mut state = con_problema();
    let ctx = egui::Context::default();
    frame(&ctx, &mut state, 0.0, vec![]);
    let full = frame(&ctx, &mut state, 0.1, vec![]);
    let pos = posicion_de(&full.shapes, "Elegir otra");
    frame(&ctx, &mut state, 0.2, pulsar(pos));
    frame(&ctx, &mut state, 0.3, vec![]);
    assert_eq!(state.take_root_choice(), Some(RootChoice::ChooseOther));
}

#[test]
fn la_nota_de_por_que_no_sirvio_la_carpeta_elegida_se_ve() {
    let mut state = con_problema();
    state.set_root_note(Some("Esa carpeta es la de instalación.".into()));
    let ctx = egui::Context::default();
    frame(&ctx, &mut state, 0.0, vec![]);
    let full = frame(&ctx, &mut state, 0.1, vec![]);
    assert!(texts(&full.shapes).iter().any(|t| t.contains("la de instalación")));
}

/// Mientras se mueven los proyectos, la pantalla no admite crear, abrir ni importar:
/// el almacén está a punto de cambiar de carpeta.
#[test]
fn mientras_se_mueve_la_carpeta_no_se_crea_ni_se_abre_nada() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    state.set_folder_busy(true);
    assert!(state.is_busy());
    assert!(!state.new_project(100.0, &mut c));
    assert!(!state.open_project(id, &mut c));
    assert!(c.drain().is_empty(), "no se pidió nada al almacén");
    state.set_folder_busy(false);
    assert!(!state.is_busy());
    assert!(state.open_project(id, &mut c));
}
