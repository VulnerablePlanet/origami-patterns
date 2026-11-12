//! Durabilidad y «Exportar todo» sobre la pantalla de proyectos (T21.4).

use super::tests::{client, existing, listed, pump};
use super::*;
use crate::project_session::export_file_name;
use crate::projects_view::SortOrder;
use project_store::block_on::block_on;

fn con(nombres: &[&str]) -> (ProjectsScreenRes, StoreClientRes, Vec<ProjectId>) {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let ids = nombres.iter().map(|n| existing(&mut c, n)).collect();
    listed(&mut state, &mut c);
    (state, c, ids)
}

fn prefs_en_disco(c: &StoreClientRes) -> project_store::Prefs {
    block_on(c.inline_store().unwrap().prefs()).unwrap()
}

#[test]
fn el_entendido_es_desconocido_hasta_leer_las_preferencias() {
    assert_eq!(ProjectsScreenRes::default().durability_ack(), None);
    let (state, _, _) = con(&["A"]);
    assert_eq!(state.durability_ack(), Some(false), "leídas: aún no aceptó el aviso");
}

#[test]
fn un_entendido_anterior_se_lee_de_prefs_json() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    block_on(
        c.inline_store()
            .unwrap()
            .set_prefs(&project_store::Prefs { sort: None, durability_ack: true }),
    )
    .unwrap()
    .unwrap();
    listed(&mut state, &mut c);
    assert_eq!(state.durability_ack(), Some(true));
}

#[test]
fn entendido_se_guarda_y_conserva_el_orden() {
    let (mut state, mut c, _) = con(&["A"]);
    state.set_order(SortOrder::Created, &mut c);
    pump(&mut state, &mut c);
    state.ack_durability(&mut c);
    assert_eq!(state.durability_ack(), Some(true), "el aviso desaparece al instante");
    pump(&mut state, &mut c);
    let prefs = prefs_en_disco(&c);
    assert!(prefs.durability_ack);
    assert_eq!(prefs.sort.as_deref(), Some("created"), "no se pisa el orden");
}

#[test]
fn guardar_el_orden_despues_no_deshace_el_entendido() {
    let (mut state, mut c, _) = con(&["A"]);
    state.ack_durability(&mut c);
    pump(&mut state, &mut c);
    state.set_order(SortOrder::Name, &mut c);
    pump(&mut state, &mut c);
    assert!(prefs_en_disco(&c).durability_ack);
}

fn exportados(state: &mut ProjectsScreenRes, c: &mut StoreClientRes, now: i64) -> Option<String> {
    state.tick_export_all(now, c);
    pump(state, c);
    state.take_export().map(|(name, _)| name)
}

#[test]
fn exportar_todo_pide_un_proyecto_activo_cada_vez_y_escalona() {
    let (mut state, mut c, ids) = con(&["A", "B", "C"]);
    c.submit(StoreRequest::Trash { id: ids[1] });
    listed(&mut state, &mut c);
    assert_eq!(state.active_project_count(), 2, "la papelera no cuenta");

    assert!(state.begin_export_all());
    assert!(state.export_all_running());
    let mut nombres = vec![exportados(&mut state, &mut c, 10_000).expect("la primera, ya")];
    assert_eq!(exportados(&mut state, &mut c, 10_100), None, "escalonadas");
    nombres.push(
        exportados(&mut state, &mut c, 10_000 + crate::web_durability::EXPORT_STAGGER_MS).unwrap(),
    );
    assert_eq!(exportados(&mut state, &mut c, 99_000), None, "no quedan");
    assert!(!state.export_all_running());
    nombres.sort();
    assert_eq!(nombres, [export_file_name("A"), export_file_name("C")]);
}

#[test]
fn exportar_todo_sigue_el_orden_de_la_lista() {
    let (mut state, mut c, _) = con(&["A", "B", "C"]);
    state.set_order(SortOrder::Name, &mut c);
    pump(&mut state, &mut c);
    assert!(state.begin_export_all());
    let mut nombres = Vec::new();
    for i in 0..3 {
        nombres.push(exportados(&mut state, &mut c, 10_000 + i * 1_000).unwrap());
    }
    assert_eq!(nombres, [export_file_name("A"), export_file_name("B"), export_file_name("C")]);
}

#[test]
fn exportar_todo_no_arranca_dos_veces_ni_sin_proyectos() {
    let (mut vacia, _, _) = con(&[]);
    assert!(!vacia.begin_export_all());
    assert!(!vacia.export_all_running());
    let (mut state, _, _) = con(&["A", "B"]);
    assert!(state.begin_export_all());
    assert!(!state.begin_export_all(), "ya está en marcha");
}

#[test]
fn un_proyecto_danado_tambien_se_exporta_en_bruto() {
    let (mut state, mut c, _) = con(&["Sano"]);
    super::tests_danado::danado(&mut c);
    listed(&mut state, &mut c);
    assert!(
        state.projects.iter().any(|p| matches!(p.health, Health::Damaged(_))),
        "el fixture debe estar dañado de verdad (sin meta.json)"
    );
    assert!(state.begin_export_all());
    assert_eq!(state.export_all_pending(), 2);
}
