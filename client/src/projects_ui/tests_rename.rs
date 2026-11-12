//! Renombrado en línea sobre la pantalla de proyectos (T15.4): la máquina de
//! estados pura ya se prueba en `rename`; aquí, que la pantalla la usa bien.

use super::tests::{client, existing, listed, pump};
use super::*;

fn dos() -> (ProjectsScreenRes, StoreClientRes, [ProjectId; 2]) {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let ids = [existing(&mut c, "Grulla"), existing(&mut c, "Rana")];
    listed(&mut state, &mut c);
    (state, c, ids)
}

fn nombres(state: &ProjectsScreenRes) -> Vec<String> {
    let mut v: Vec<_> = state.cards(UtcMillis(0)).into_iter().map(|c| c.name).collect();
    v.sort();
    v
}

/// Entrega al estado lo que contestó el almacén y cuenta los `Renamed`.
fn renombrados(state: &mut ProjectsScreenRes, c: &mut StoreClientRes) -> usize {
    let mut n = 0;
    for _ in 0..10 {
        let envelopes = c.drain();
        if envelopes.is_empty() {
            break;
        }
        for e in envelopes {
            n += usize::from(matches!(e.result, Ok(StoreReply::Renamed(_))));
            state.on_reply(&e, c);
        }
    }
    n
}

#[test]
fn empezar_a_renombrar_edita_con_el_nombre_actual() {
    let (mut state, _c, [grulla, rana]) = dos();
    assert!(state.begin_rename(grulla));
    assert!(state.renaming(grulla) && !state.renaming(rana) && state.is_renaming());
    assert_eq!(state.rename_text(), Some("Grulla"));
}

#[test]
fn confirmar_llama_una_sola_vez_a_rename_y_la_tarjeta_cambia() {
    let (mut state, mut c, [grulla, _]) = dos();
    state.begin_rename(grulla);
    state.set_rename_text("Garza");
    state.confirm_rename(&mut c);
    // Enter + perder el foco: el segundo evento no pide nada.
    state.confirm_rename(&mut c);
    assert_eq!(renombrados(&mut state, &mut c), 1, "UNA llamada a rename");
    assert!(!state.is_renaming());
    assert_eq!(nombres(&state), ["Garza", "Rana"]);
    // Y en el almacén de verdad.
    c.submit(StoreRequest::List);
    let Ok(StoreReply::Listed(l)) = c.drain().pop().unwrap().result else { panic!("List") };
    assert!(l.iter().any(|p| p.meta.name.as_str() == "Garza"));
}

#[test]
fn escape_cancela_sin_llamar_a_nadie() {
    let (mut state, mut c, [grulla, _]) = dos();
    state.begin_rename(grulla);
    state.set_rename_text("Garza");
    state.cancel_rename();
    state.confirm_rename(&mut c); // la pérdida de foco posterior
    assert!(c.drain().is_empty());
    assert_eq!(nombres(&state), ["Grulla", "Rana"]);
}

#[test]
fn el_mismo_nombre_no_llama_a_nadie() {
    let (mut state, mut c, [grulla, _]) = dos();
    state.begin_rename(grulla);
    state.confirm_rename(&mut c);
    assert!(c.drain().is_empty());
    assert!(!state.is_renaming());
}

#[test]
fn vacio_revierte_avisa_y_no_llama_a_nadie() {
    let (mut state, mut c, [grulla, _]) = dos();
    state.begin_rename(grulla);
    state.set_rename_text("   ");
    state.confirm_rename(&mut c);
    assert!(c.drain().is_empty());
    assert_eq!(nombres(&state), ["Grulla", "Rana"], "se mantiene");
    let aviso = state.notices().last().expect("hay aviso");
    assert_eq!(aviso.level, Level::Warning);
    assert!(aviso.text.contains("vacío") && aviso.text.contains("Grulla"), "{}", aviso.text);
}

#[test]
fn el_nombre_se_recorta_a_120_caracteres() {
    let (mut state, mut c, [grulla, _]) = dos();
    state.begin_rename(grulla);
    state.set_rename_text(&"x".repeat(300));
    assert_eq!(state.rename_text().unwrap().chars().count(), 120);
    state.confirm_rename(&mut c);
    assert_eq!(renombrados(&mut state, &mut c), 1);
}

#[test]
fn solo_se_renombra_lo_activo_y_sano() {
    let (mut state, mut c, [grulla, _]) = dos();
    state.delete_project(grulla, &mut c);
    pump(&mut state, &mut c);
    assert!(!state.begin_rename(grulla), "en la papelera no");
    assert!(!state.is_renaming());
    let inventado = existing(&mut client(), "otro mundo");
    assert!(!state.begin_rename(inventado), "ni lo que no está en la lista");
}

#[test]
fn si_el_almacen_falla_se_avisa_y_el_nombre_no_cambia() {
    let (mut state, mut c, [grulla, _]) = dos();
    state.begin_rename(grulla);
    state.set_rename_text("Garza");
    // El proyecto desaparece justo antes de confirmar.
    c.submit(StoreRequest::Trash { id: grulla });
    c.submit(StoreRequest::Purge { id: grulla });
    c.drain();
    state.confirm_rename(&mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.notices().last().unwrap().level, Level::Error);
    assert_eq!(nombres(&state), ["Grulla", "Rana"], "la lista no inventa el cambio");
}

#[test]
fn las_peticiones_de_renombrado_se_ejecutan() {
    let (mut state, mut c, [grulla, _]) = dos();
    state.apply_intent(Intent::BeginRename(grulla), 0.0, &mut c);
    assert!(state.renaming(grulla));
    state.apply_intent(Intent::RenameCancel, 0.0, &mut c);
    assert!(!state.is_renaming());
    state.apply_intent(Intent::BeginRename(grulla), 0.0, &mut c);
    state.set_rename_text("Garza");
    state.apply_intent(Intent::RenameConfirm, 0.0, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(nombres(&state), ["Garza", "Rana"]);
}

#[test]
fn f2_renombra_la_tarjeta_con_el_foco_y_supr_no_actua_mientras_se_escribe() {
    let (_, _, [grulla, _]) = dos();
    let f2 = ListKeys { delete: false, f2: true };
    let supr = ListKeys { delete: true, f2: false };
    assert_eq!(
        key_intent(ListView::Projects, Some(grulla), f2, false),
        Some(Intent::BeginRename(grulla))
    );
    assert_eq!(key_intent(ListView::Projects, None, f2, false), None, "sin tarjeta con foco");
    assert_eq!(key_intent(ListView::Trash, Some(grulla), f2, false), None, "en la papelera no");
    // Mientras se escribe un nombre, Supr borra letras, no proyectos.
    assert_eq!(key_intent(ListView::Projects, Some(grulla), supr, true), None);
    assert_eq!(key_intent(ListView::Projects, Some(grulla), f2, true), None);
}
