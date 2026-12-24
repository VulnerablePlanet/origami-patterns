//! El flujo de la pantalla de proyectos SIN ratón (T19.1 / PM-UX-1 / PM-UX-3): orden
//! de Tab, flechas por la cuadrícula, Ctrl+F, Escape y el foco tras eliminar.

use super::tests::{client, existing, listed, pump};
use super::*;
use crate::keyboard::Stop;
use bevy_egui::egui;
use project_store::{Health, IdSource, ProjectMeta, ProjectName, RandomIdsForTests};

// ---- Escape ----

#[test]
fn escape_en_la_papelera_vuelve_a_la_lista_salvo_que_algo_lo_gaste_antes() {
    use ListView::{Projects, Trash};
    assert_eq!(escape_intent(Trash, false, false, false, true), Some(Intent::ShowProjects));
    assert_eq!(escape_intent(Trash, true, false, false, true), None, "renombrando");
    assert_eq!(escape_intent(Trash, false, true, false, true), None, "confirmando un borrado");
    assert_eq!(escape_intent(Projects, false, false, false, true), None, "nada que cerrar");
}

#[test]
fn escape_en_la_busqueda_la_vacia_solo_si_tiene_el_foco_y_algo_escrito() {
    use ListView::Projects;
    assert_eq!(
        escape_intent(Projects, false, false, true, false),
        Some(Intent::Search(String::new()))
    );
    assert_eq!(escape_intent(Projects, false, false, true, true), None, "ya está vacía");
    assert_eq!(escape_intent(Projects, false, false, false, false), None, "sin el foco");
    assert_eq!(escape_intent(Projects, true, false, true, false), None, "renombrando");
}

// ---- Foco tras eliminar ----

fn tres() -> (ProjectsScreenRes, StoreClientRes) {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    for n in ["A", "B", "C"] {
        existing(&mut c, n);
    }
    listed(&mut state, &mut c);
    (state, c)
}

fn ids_en_orden(state: &ProjectsScreenRes) -> Vec<ProjectId> {
    state.cards(UtcMillis(0)).iter().map(|c| c.id).collect()
}

#[test]
fn eliminar_la_tarjeta_con_el_foco_lo_pasa_a_la_que_ocupa_su_lugar() {
    let (mut state, mut c) = tres();
    let ids = ids_en_orden(&state);
    state.focus_card(Some(ids[1]));
    state.delete_project(ids[1], &mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.focus_target(), Some(ids[2]), "la siguiente ocupa su lugar");
}

#[test]
fn eliminar_la_ultima_con_el_foco_lo_pasa_a_la_anterior() {
    let (mut state, mut c) = tres();
    let ids = ids_en_orden(&state);
    state.focus_card(Some(ids[2]));
    state.delete_project(ids[2], &mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.focus_target(), Some(ids[1]));
}

#[test]
fn eliminar_una_tarjeta_sin_el_foco_no_mueve_el_foco_de_nadie() {
    let (mut state, mut c) = tres();
    let ids = ids_en_orden(&state);
    state.focus_card(Some(ids[0]));
    state.delete_project(ids[2], &mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.focus_target(), None);
    // Y sin foco en ninguna tarjeta tampoco.
    let (mut state, mut c) = tres();
    let ids = ids_en_orden(&state);
    state.focus_card(None);
    state.delete_project(ids[1], &mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.focus_target(), None);
}

#[test]
fn eliminar_la_unica_tarjeta_devuelve_el_foco_a_nuevo_proyecto() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Sola");
    listed(&mut state, &mut c);
    state.focus_card(Some(id));
    state.focus_pending = false;
    state.delete_project(id, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.focus_target(), None);
    assert!(state.focus_pending, "el foco inicial vuelve a «+ Nuevo proyecto»");
}

// ---- Pintado con teclas reales ----

fn frame(
    ctx: &egui::Context,
    state: &mut ProjectsScreenRes,
    time: &mut f64,
    events: Vec<egui::Event>,
) {
    *time += 0.1;
    let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
    let input = egui::RawInput {
        screen_rect: Some(pantalla),
        time: Some(*time),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| paint_projects(ctx, state, UtcMillis(0)));
}

fn tecla(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }
}

/// Una tecla y dos fotogramas más para que el foco se asiente; luego ejecuta lo que
/// el pintado pidió (como haría `projects_actions`).
fn pulsar(
    ctx: &egui::Context,
    state: &mut ProjectsScreenRes,
    time: &mut f64,
    c: &mut StoreClientRes,
    key: egui::Key,
    modifiers: egui::Modifiers,
) {
    frame(ctx, state, time, vec![tecla(key, modifiers)]);
    for intent in state.take_intents() {
        state.apply_intent(intent, *time, c);
    }
    frame(ctx, state, time, vec![]);
    frame(ctx, state, time, vec![]);
}

fn reposo(ctx: &egui::Context, state: &mut ProjectsScreenRes, time: &mut f64, n: usize) {
    for _ in 0..n {
        frame(ctx, state, time, vec![]);
    }
}

/// T19.1: Tab recorre la pantalla en el orden de `tab_order` y da la vuelta.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn tab_recorre_la_pantalla_de_arriba_abajo_y_da_la_vuelta() {
    let (mut state, mut c) = tres();
    let ctx = egui::Context::default();
    let mut time = 0.0;
    reposo(&ctx, &mut state, &mut time, 3);
    assert_eq!(state.focused_stop(), Some(Stop::NewProject), "el foco inicial");

    let mut visitados = vec![Stop::NewProject];
    for _ in 0..60 {
        pulsar(&ctx, &mut state, &mut time, &mut c, egui::Key::Tab, egui::Modifiers::NONE);
        if let Some(stop) = state.focused_stop() {
            if visitados.last() != Some(&stop) {
                visitados.push(stop);
            }
        }
        if visitados.len() > 1 && visitados.last() == Some(&Stop::NewProject) {
            break;
        }
    }
    let mut esperado = crate::keyboard::tests::tab_order(3);
    // El foco inicial no es el primer puesto (el engranaje), sino «Nuevo proyecto».
    esperado.rotate_left(1);
    esperado.push(Stop::NewProject);
    assert_eq!(visitados, esperado);
}

#[test]
fn las_flechas_mueven_el_foco_entre_tarjetas_y_inicio_fin_van_a_los_extremos() {
    let (mut state, mut c) = tres();
    let ids = ids_en_orden(&state);
    let ctx = egui::Context::default();
    let mut time = 0.0;
    state.apply_intent(Intent::FocusCard(ids[0]), 0.0, &mut c);
    reposo(&ctx, &mut state, &mut time, 3);
    assert_eq!(state.focused_stop(), Some(Stop::Card(0)));
    assert_eq!(state.focus_target(), None, "el pedido de foco se consume");

    pulsar(&ctx, &mut state, &mut time, &mut c, egui::Key::ArrowRight, egui::Modifiers::NONE);
    assert_eq!(state.focused_stop(), Some(Stop::Card(1)));
    assert_eq!(state.focused_card(), Some(ids[1]));
    pulsar(&ctx, &mut state, &mut time, &mut c, egui::Key::End, egui::Modifiers::NONE);
    assert_eq!(state.focused_stop(), Some(Stop::Card(2)));
    pulsar(&ctx, &mut state, &mut time, &mut c, egui::Key::Home, egui::Modifiers::NONE);
    assert_eq!(state.focused_stop(), Some(Stop::Card(0)));
    pulsar(&ctx, &mut state, &mut time, &mut c, egui::Key::ArrowLeft, egui::Modifiers::NONE);
    assert_eq!(state.focused_stop(), Some(Stop::Card(0)), "en el borde no da la vuelta");
}

#[test]
fn las_flechas_no_abren_nada_ni_mueven_el_foco_de_egui_por_su_cuenta() {
    // Con egui moviendo el foco además de nosotros, una flecha saltaría DOS tarjetas.
    let (mut state, mut c) = tres();
    let ids = ids_en_orden(&state);
    let ctx = egui::Context::default();
    let mut time = 0.0;
    state.apply_intent(Intent::FocusCard(ids[0]), 0.0, &mut c);
    reposo(&ctx, &mut state, &mut time, 3);
    pulsar(&ctx, &mut state, &mut time, &mut c, egui::Key::ArrowRight, egui::Modifiers::NONE);
    assert_eq!(state.focused_stop(), Some(Stop::Card(1)), "una flecha = una tarjeta");
    assert!(!state.is_busy(), "mover el foco no abre nada");
}

#[test]
fn ctrl_f_lleva_el_foco_a_la_busqueda() {
    let (mut state, mut c) = tres();
    let ctx = egui::Context::default();
    let mut time = 0.0;
    reposo(&ctx, &mut state, &mut time, 3);
    state.apply_intent(Intent::FocusSearch, 0.0, &mut c);
    reposo(&ctx, &mut state, &mut time, 3);
    assert_eq!(state.focused_stop(), Some(Stop::Search));
}

/// Una tarjeta fuera de pantalla (la lista es virtual) también recibe el foco: se
/// desplaza hasta ella y se pinta.
#[test]
fn el_foco_alcanza_una_tarjeta_que_aun_no_se_habia_pintado() {
    let src = RandomIdsForTests::new(77);
    let ids: Vec<ProjectId> = (0..200).map(|_| src.new_id()).collect();
    let proyecto = |id: ProjectId, n: usize| ListedProject {
        meta: ProjectMeta {
            id,
            name: ProjectName::parse(&format!("P{n:03}")).unwrap(),
            created_at: UtcMillis(0),
            modified_at: UtcMillis(n as i64),
            trashed_at: None,
            format_version: 1,
            revision: 0,
        },
        health: Health::Ok,
        locked_elsewhere: false,
        cache_stale: false,
    };
    let mut state = ProjectsScreenRes {
        projects: ids.iter().enumerate().map(|(i, id)| proyecto(*id, i)).collect(),
        loaded: true,
        ..Default::default()
    };
    let mut c = client();
    let ctx = egui::Context::default();
    let mut time = 0.0;
    reposo(&ctx, &mut state, &mut time, 3);
    let ultima = state.cards(UtcMillis(0)).len() - 1;
    let destino = ids_en_orden(&state)[ultima];
    state.apply_intent(Intent::FocusCard(destino), 0.0, &mut c);
    reposo(&ctx, &mut state, &mut time, 6);
    assert_eq!(state.focused_stop(), Some(Stop::Card(ultima)));
    assert_eq!(state.focus_target(), None);
}

// ---- Las teclas llegan de Bevy a la pantalla (`projects_actions`) ----

fn app_con_lista() -> App {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ProjectsScreenRes>()
        .insert_non_send_resource(StoreClientRes::inline())
        .add_systems(Update, projects_actions);
    app
}

fn pulsar_tecla(app: &mut App, keys: &[KeyCode]) {
    {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.clear();
        for k in keys {
            input.press(*k);
        }
    }
    app.update();
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
}

#[test]
fn ctrl_f_pide_el_foco_en_la_busqueda_y_solo_en_la_lista() {
    let mut app = app_con_lista();
    pulsar_tecla(&mut app, &[KeyCode::ControlLeft, KeyCode::KeyF]);
    assert!(app.world().resource::<ProjectsScreenRes>().search_focus_pending);
    // En la papelera no hay búsqueda.
    let mut app = app_con_lista();
    {
        let mut c = app.world_mut().non_send_resource_mut::<StoreClientRes>();
        let mut state = ProjectsScreenRes::default();
        state.show_trash(&mut c);
        *app.world_mut().resource_mut::<ProjectsScreenRes>() = state;
    }
    pulsar_tecla(&mut app, &[KeyCode::ControlLeft, KeyCode::KeyF]);
    assert!(!app.world().resource::<ProjectsScreenRes>().search_focus_pending);
}

#[test]
fn escape_en_la_papelera_vuelve_a_la_lista() {
    let mut app = app_con_lista();
    {
        let mut c = app.world_mut().non_send_resource_mut::<StoreClientRes>();
        let mut state = ProjectsScreenRes::default();
        state.show_trash(&mut c);
        *app.world_mut().resource_mut::<ProjectsScreenRes>() = state;
    }
    assert_eq!(app.world().resource::<ProjectsScreenRes>().view(), ListView::Trash);
    pulsar_tecla(&mut app, &[KeyCode::Escape]);
    assert_eq!(app.world().resource::<ProjectsScreenRes>().view(), ListView::Projects);
}

#[test]
fn escape_con_la_busqueda_enfocada_y_con_texto_la_vacia() {
    let mut app = app_con_lista();
    {
        let mut s = app.world_mut().resource_mut::<ProjectsScreenRes>();
        s.set_query("gru");
        s.focused_stop = Some(Stop::Search);
    }
    pulsar_tecla(&mut app, &[KeyCode::Escape]);
    assert_eq!(app.world().resource::<ProjectsScreenRes>().query(), "");
}
