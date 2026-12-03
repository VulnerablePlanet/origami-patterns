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
