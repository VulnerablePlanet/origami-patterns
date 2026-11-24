//! El aviso de versión nueva en la pantalla de proyectos: sus dos botones se traducen en
//! peticiones para quien toca el sistema (abrir el enlace, escribir `config.json`). Sin egui.

use super::tests::client;
use super::*;
use crate::toasts::UpdateRequest;

const TAG: &str = "v0.2.0";
const URL: &str = "https://gitlab.example/recyclators/origami-patterns/-/releases/v0.2.0";

fn con_aviso() -> (ProjectsScreenRes, StoreClientRes, u64) {
    let mut state = ProjectsScreenRes::default();
    let id = state.toasts.push_update("Hay una versión nueva: v0.2.0.", TAG, URL);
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
fn un_boton_de_aviso_caducado_no_hace_nada() {
    let (mut state, mut c, id) = con_aviso();
    state.tick_toasts(crate::toasts::UPDATE_SECS + 1.0);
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
