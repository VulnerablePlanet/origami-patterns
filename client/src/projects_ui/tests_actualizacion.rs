//! El aviso de versión nueva en la pantalla de proyectos: sus dos botones se traducen en
//! peticiones para quien toca el sistema (abrir el enlace, escribir `config.json`). Sin egui.

use super::tests::client;
use super::*;
use crate::toasts::UpdateRequest;

const TAG: &str = "v0.2.0";
const URL: &str = "https://github.example/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0";

fn con_aviso() -> (ProjectsScreenRes, StoreClientRes, u64) {
    let mut state = ProjectsScreenRes::default();
    let id = state.toasts.push_update(
        "Hay una versión nueva: v0.2.0.",
        TAG,
        Some(URL.to_string()),
        false,
    );
    (state, client(), id)
}

#[test]
fn ver_la_version_pide_abrir_su_enlace_y_retira_el_aviso() {
    let (mut state, mut c, id) = con_aviso();
    state.apply_intent(Intent::UpdateOpen(id), 0.0, &mut c);
    assert_eq!(state.take_update_requests(), [UpdateRequest::OpenRelease(URL.to_string())]);
    assert!(state.toasts.items().is_empty(), "el aviso se consume");
    assert!(state.take_update_requests().is_empty(), "y la peticion se entrega una vez");
}

#[test]
fn no_avisar_de_esta_pide_guardar_la_etiqueta_descartada_y_retira_el_aviso() {
    let (mut state, mut c, id) = con_aviso();
    state.apply_intent(Intent::UpdateDismiss(id), 0.0, &mut c);
    assert_eq!(state.take_update_requests(), [UpdateRequest::Dismiss(TAG.to_string())]);
    assert!(state.toasts.items().is_empty());
}

#[test]
fn cerrar_el_aviso_con_la_x_no_descarta_la_version() {
    let (mut state, mut c, id) = con_aviso();
    state.apply_intent(Intent::DismissToast(id), 0.0, &mut c);
    assert!(state.toasts.items().is_empty());
    assert!(state.take_update_requests().is_empty(), "cerrar no es «no avisar de esta»");
}

#[test]
fn el_aviso_sigue_ahi_con_el_usuario_en_el_editor_y_no_caduca_nunca() {
    // `projects_clock` corre en CUALQUIER pantalla: el reloj avanza aunque el aviso no se pinte.
    let (mut state, mut c, id) = con_aviso();
    for _ in 0..600 {
        state.tick_toasts(1.0);
    }
    assert_eq!(state.toasts.items().len(), 1, "diez minutos despues sigue pendiente");
    state.apply_intent(Intent::UpdateOpen(id), 0.0, &mut c);
    assert_eq!(state.take_update_requests(), [UpdateRequest::OpenRelease(URL.to_string())]);
}

#[test]
fn un_boton_de_aviso_ya_retirado_no_hace_nada() {
    let (mut state, mut c, id) = con_aviso();
    state.apply_intent(Intent::DismissToast(id), 0.0, &mut c);
    state.apply_intent(Intent::UpdateOpen(id), 0.0, &mut c);
    state.apply_intent(Intent::UpdateDismiss(id), 0.0, &mut c);
    assert!(state.take_update_requests().is_empty());
}

#[test]
fn el_boton_de_deshacer_no_abre_enlaces_ni_descarta_versiones() {
    let (mut state, mut c, id) = con_aviso();
    state.apply_intent(Intent::UndoToast(id), 0.0, &mut c);
    assert!(state.take_update_requests().is_empty());
}

// --- «Actualizar ahora»: botones de instalar, reintentar y cancelar (lote 1.13) ---

fn aviso(install: bool, page: Option<&str>) -> (ProjectsScreenRes, StoreClientRes, u64) {
    let mut state = ProjectsScreenRes::default();
    let id = state.toasts.push_update(
        "Hay una versión nueva: v0.2.0.",
        TAG,
        page.map(str::to_string),
        install,
    );
    (state, client(), id)
}

#[test]
fn actualizar_ahora_pide_instalar_la_version_y_consume_el_aviso() {
    let (mut state, mut c, id) = aviso(true, Some(URL));
    state.apply_intent(Intent::UpdateInstall(id), 0.0, &mut c);
    assert_eq!(state.take_update_requests(), [UpdateRequest::Install(TAG.to_string())]);
    assert!(state.toasts.items().is_empty());
    assert!(state.take_update_requests().is_empty(), "una sola vez");
}

#[test]
fn un_aviso_que_no_ofrece_instalar_ignora_la_peticion_de_instalar() {
    let (mut state, mut c, id) = aviso(false, Some(URL));
    state.apply_intent(Intent::UpdateInstall(id), 0.0, &mut c);
    assert!(state.take_update_requests().is_empty());
    assert_eq!(state.toasts.items().len(), 1, "y el aviso sigue ahi");
}

#[test]
fn reintentar_tras_un_error_pide_instalar_otra_vez() {
    let (mut state, mut c, id) = aviso(true, Some(URL));
    state.toasts.show_update_error(TAG, "No se pudo actualizar.", Some(URL.to_string()));
    state.apply_intent(Intent::UpdateInstall(id), 0.0, &mut c);
    assert_eq!(state.take_update_requests(), [UpdateRequest::Install(TAG.to_string())]);
    assert!(state.toasts.items().is_empty());
}

#[test]
fn cancelar_la_descarga_pide_cancelar_esa_version() {
    let (mut state, mut c, id) = aviso(true, Some(URL));
    state.toasts.show_update_progress(TAG, 10, Some(100));
    state.apply_intent(Intent::UpdateCancel(id), 0.0, &mut c);
    assert_eq!(state.take_update_requests(), [UpdateRequest::Cancel(TAG.to_string())]);
}

#[test]
fn cancelar_sobre_un_aviso_que_no_es_una_descarga_no_hace_nada() {
    let (mut state, mut c, id) = aviso(true, Some(URL));
    state.apply_intent(Intent::UpdateCancel(id), 0.0, &mut c);
    assert!(state.take_update_requests().is_empty());
    assert_eq!(state.toasts.items().len(), 1, "el aviso no se pierde");
}

#[test]
fn ver_la_version_sin_pagina_no_pide_abrir_nada() {
    let (mut state, mut c, id) = aviso(false, None);
    state.apply_intent(Intent::UpdateOpen(id), 0.0, &mut c);
    assert!(state.take_update_requests().is_empty());
}

// --- En el editor (lote 4) ---

/// Pinta un fotograma del editor y devuelve los textos que salen, con su sitio.
fn en_el_editor(
    ctx: &egui::Context,
    state: &mut ProjectsScreenRes,
    time: f64,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Pos2)> {
    fn textos(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_string(), t.visual_bounding_rect().center()));
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| textos(s, out)),
            _ => {}
        }
    }
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        time: Some(time),
        events,
        ..Default::default()
    };
    let full = ctx.run(input, |ctx| paint_update_toasts(ctx, state));
    let mut out = Vec::new();
    full.shapes.iter().for_each(|s| textos(&s.shape, &mut out));
    out
}

#[test]
fn en_el_editor_se_ve_la_descarga_y_se_puede_cancelar() {
    let (mut state, _, _) = aviso(true, Some(URL));
    state.toasts.show_update_progress(TAG, 42, Some(100));
    let ctx = egui::Context::default();
    en_el_editor(&ctx, &mut state, 0.0, vec![]);
    let textos = en_el_editor(&ctx, &mut state, 0.1, vec![]);
    assert!(textos.iter().any(|(t, _)| t.contains("42 %")), "{textos:?}");
    let pos = textos.iter().find(|(t, _)| t == "Cancelar").expect("«Cancelar»").1;
    let boton = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let clic = vec![egui::Event::PointerMoved(pos), boton(true), boton(false)];
    en_el_editor(&ctx, &mut state, 0.2, clic);
    en_el_editor(&ctx, &mut state, 0.3, vec![]);
    state.apply_update_intents();
    assert_eq!(state.take_update_requests(), [UpdateRequest::Cancel(TAG.to_string())]);
}

#[test]
fn en_el_editor_se_ve_el_error_y_ningun_otro_aviso() {
    let (mut state, _, _) = aviso(true, Some(URL));
    state.toasts.push_info("Listo");
    let ctx = egui::Context::default();
    en_el_editor(&ctx, &mut state, 0.0, vec![]);
    assert!(en_el_editor(&ctx, &mut state, 0.1, vec![]).is_empty(), "el aviso es de la lista");
    state.toasts.show_update_error(TAG, "No se pudo descargar.", Some(URL.to_string()));
    en_el_editor(&ctx, &mut state, 0.2, vec![]);
    let textos = en_el_editor(&ctx, &mut state, 0.3, vec![]);
    assert!(textos.iter().any(|(t, _)| t == "No se pudo descargar."), "{textos:?}");
    assert!(textos.iter().any(|(t, _)| t == "Reintentar"), "{textos:?}");
    assert!(!textos.iter().any(|(t, _)| t == "Listo"), "{textos:?}");
}

/// Lo que no es del aviso de actualización se queda para quien tiene el almacén.
#[test]
fn los_botones_de_actualizar_no_se_llevan_las_demas_peticiones() {
    let (mut state, _, id) = aviso(true, Some(URL));
    state.request(Intent::New);
    state.request(Intent::UpdateInstall(id));
    state.request(Intent::FocusSearch);
    state.apply_update_intents();
    assert_eq!(state.take_update_requests(), [UpdateRequest::Install(TAG.to_string())]);
    assert_eq!(state.take_intents(), [Intent::New, Intent::FocusSearch]);
}
