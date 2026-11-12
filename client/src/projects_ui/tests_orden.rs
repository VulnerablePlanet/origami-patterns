//! Búsqueda y orden de la lista de proyectos (T16.1 / T16.2) sobre la pantalla.

use super::tests::{client, existing, listed, pump};
use super::*;
use crate::projects_view::SortOrder;
use project_store::block_on::block_on;
use project_store::{Fault, Op, VPath, Vfs};

fn con(nombres: &[&str]) -> (ProjectsScreenRes, StoreClientRes) {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    for n in nombres {
        existing(&mut c, n);
    }
    listed(&mut state, &mut c);
    (state, c)
}

fn en_pantalla(state: &ProjectsScreenRes) -> Vec<String> {
    state.cards(UtcMillis(0)).into_iter().map(|c| c.name).collect()
}

#[test]
fn buscar_filtra_sin_mayusculas_ni_acentos() {
    let (mut state, _c) = con(&["Vacío", "Ñandú", "Grulla"]);
    state.set_query("vac");
    assert_eq!(en_pantalla(&state), ["Vacío"]);
    state.set_query("NANDU");
    assert_eq!(en_pantalla(&state), ["Ñandú"]);
    state.set_query("");
    assert_eq!(en_pantalla(&state).len(), 3);
    assert_eq!(state.query(), "");
}

#[test]
fn sin_resultados_dice_que_no_hay_y_sin_proyectos_dice_que_no_tienes() {
    let (mut state, _c) = con(&["Grulla"]);
    assert_eq!(state.list_message(), None, "hay tarjetas");
    state.set_query("zzz");
    let m = state.list_message().expect("mensaje");
    assert!(m.contains("Ningún proyecto") && m.contains("«zzz»"), "{m}");
    let (mut vacio, _c) = con(&[]);
    assert_eq!(vacio.list_message().as_deref(), Some("Aún no tienes proyectos"));
    vacio.set_query("algo");
    assert_eq!(vacio.list_message().as_deref(), Some("Aún no tienes proyectos"));
}

#[test]
fn la_busqueda_tambien_filtra_la_tarjeta_reanudar() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let a = existing(&mut c, "Grulla");
    existing(&mut c, "Rana");
    c.submit(StoreRequest::SetSession { active: Some(a) });
    c.drain();
    listed(&mut state, &mut c);
    assert_eq!(state.cards(UtcMillis(0))[0].kind, CardKind::Resume);
    state.set_query("rana");
    let tarjetas = state.cards(UtcMillis(0));
    assert_eq!(tarjetas.len(), 1);
    assert_eq!(tarjetas[0].kind, CardKind::Project);
}

#[test]
fn cambiar_el_orden_reordena_la_lista() {
    let (mut state, mut c) = con(&["Sin título 10", "Sin título 2", "Sin título 1"]);
    state.set_order(SortOrder::Name, &mut c);
    assert_eq!(state.order(), SortOrder::Name);
    assert_eq!(en_pantalla(&state), ["Sin título 1", "Sin título 2", "Sin título 10"]);
}

fn prefs_cargadas(c: &mut StoreClientRes) -> ProjectsScreenRes {
    let mut state = ProjectsScreenRes::default();
    state.visit(c);
    pump(&mut state, c);
    state
}

#[test]
fn el_orden_se_guarda_en_prefs_y_la_siguiente_visita_lo_recupera() {
    let (mut state, mut c) = con(&["B", "A"]);
    state.set_order(SortOrder::Name, &mut c);
    pump(&mut state, &mut c);
    let otra = prefs_cargadas(&mut c);
    assert_eq!(otra.order(), SortOrder::Name);
}

#[test]
fn guardar_el_orden_conserva_las_otras_preferencias() {
    let (mut state, mut c) = con(&["A"]);
    let store = c.inline_store().unwrap();
    block_on(store.set_prefs(&project_store::Prefs { sort: None, durability_ack: true }))
        .unwrap()
        .unwrap();
    state.set_order(SortOrder::Created, &mut c);
    pump(&mut state, &mut c);
    let prefs = block_on(c.inline_store().unwrap().prefs()).unwrap();
    assert_eq!(prefs.sort.as_deref(), Some("created"));
    assert!(prefs.durability_ack, "no se pisa lo que no es suyo");
}

#[test]
fn si_no_se_puede_guardar_el_orden_no_es_un_error() {
    let (mut state, mut c) = con(&["B", "A"]);
    c.inline_store().unwrap().vfs().inject(Op::Write, "prefs.json", Fault::Quota, None);
    state.set_order(SortOrder::Name, &mut c);
    pump(&mut state, &mut c);
    assert!(state.notices().is_empty(), "sin aviso: {:?}", state.notices());
    assert_eq!(state.order(), SortOrder::Name, "vale hasta cerrar");
}

#[test]
fn una_preferencia_ilegible_deja_el_orden_por_defecto_sin_avisar() {
    let (_state, mut c) = con(&["A"]);
    let path = VPath::root().join("prefs.json").unwrap();
    block_on(c.inline_store().unwrap().vfs().write_atomic(&path, b"{ roto")).unwrap().unwrap();
    let otra = prefs_cargadas(&mut c);
    assert_eq!(otra.order(), SortOrder::Modified);
    assert!(otra.notices().is_empty());
}

#[test]
fn las_peticiones_de_busqueda_y_orden_se_ejecutan() {
    let (mut state, mut c) = con(&["Grulla", "Rana"]);
    state.apply_intent(Intent::SetOrder(SortOrder::Name), 0.0, &mut c);
    assert_eq!(state.order(), SortOrder::Name);
    state.apply_intent(Intent::Search("gru".into()), 0.0, &mut c);
    assert_eq!(en_pantalla(&state), ["Grulla"]);
}
