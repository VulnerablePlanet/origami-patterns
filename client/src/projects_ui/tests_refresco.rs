//! H1 + M2 de la revisión de lógica (L19c): refrescar la lista NO es entrar en la
//! pantalla. Un refresco (fin de una importación, migración) no apaga el guardián de
//! «ocupado», ni roba el foco, ni confirma un renombrado en curso; y dos `Opened`
//! en el mismo fotograma no dejan el editor sin sesión.

use super::tests::{client, existing};
use super::*;
use crate::app_screen::AppScreen;
use project_store::IdSource;

/// Una app con las piezas que intervienen: la pantalla (ya en la lista y con la lista
/// cargada), los sistemas de visita y de respuestas y el almacén inline (que responde
/// al instante). Los proyectos se crean ANTES de arrancarla.
fn app_con(nombres: &[&str]) -> (App, Vec<ProjectId>) {
    let mut c = client();
    let ids: Vec<ProjectId> = nombres.iter().map(|n| existing(&mut c, n)).collect();
    // La app de las pruebas de pantallas: con TODOS los recursos de sesión del editor.
    let mut app = crate::app_screen::tests::app();
    app.init_resource::<crate::app::ViewTransitionRes>()
        .init_resource::<crate::app::SavedOrbitRes>();
    app.init_resource::<crate::project_session::ProjectSessionRes>();
    app.init_resource::<ProjectsScreenRes>()
        .init_resource::<PendingOpenRes>()
        .insert_non_send_resource(c)
        .add_systems(Update, (projects_visit, projects_replies.after(poll_store_replies)));
    app.world_mut().resource_mut::<AppScreenRes>().request(Transition::BackToProjects);
    // Visita, lista y sesión, ya asentadas.
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(app.world().resource::<AppScreenRes>().screen(), AppScreen::Projects);
    assert!(app.world().resource::<ProjectsScreenRes>().is_loaded());
    (app, ids)
}

fn estado(app: &mut App) -> Mut<'_, ProjectsScreenRes> {
    app.world_mut().resource_mut::<ProjectsScreenRes>()
}

/// Da acceso a la vez al estado de la pantalla y al almacén (que es un recurso no-Send).
fn con_cliente<R>(
    app: &mut App,
    f: impl FnOnce(&mut ProjectsScreenRes, &mut StoreClientRes) -> R,
) -> R {
    let world = app.world_mut();
    let mut client = world.remove_non_send_resource::<StoreClientRes>().unwrap();
    let mut state = world.remove_resource::<ProjectsScreenRes>().unwrap();
    let r = f(&mut state, &mut client);
    world.insert_resource(state);
    world.insert_non_send_resource(client);
    r
}

/// Termina una migración: lo que hace que la lista tenga que volver a pedirse.
fn migracion_terminada(app: &mut App) {
    let id = project_store::RandomIdsForTests::new(77).new_id();
    let mut meta = super::tests_thumbs_support::proyecto(id, 0).meta;
    meta.name = project_store::ProjectName::parse("Recuperado").unwrap();
    estado(app).on_migrated(&MigrationOutcome::Migrated(meta));
}

/// H1: el refresco de una migración durante «Abriendo…» no apaga `is_busy`.
#[test]
fn un_refresco_durante_la_apertura_no_apaga_el_guardian_de_ocupado() {
    let (mut app, ids) = app_con(&["Grulla"]);
    con_cliente(&mut app, |state, c| state.begin_open(ids[0], c));
    assert!(estado(&mut app).is_busy());
    migracion_terminada(&mut app);
    app.update();
    assert!(estado(&mut app).is_busy(), "refrescar la lista no es volver a entrar");
}

/// H1: igual con el fin de una importación.
#[test]
fn un_refresco_por_importacion_no_apaga_el_guardian_de_ocupado() {
    let (mut app, ids) = app_con(&["Grulla"]);
    con_cliente(&mut app, |state, c| {
        state.begin_open(ids[0], c);
        let lote = ImportBatch { created: vec![(ids[0], "x".into())], ..Default::default() };
        state.batches.insert(9, lote);
        state.import_finished_if_done(9);
    });
    app.update();
    assert!(estado(&mut app).is_busy());
}

/// M2: refrescar no vuelve a dar el foco inicial.
#[test]
fn un_refresco_no_roba_el_foco() {
    let (mut app, _) = app_con(&[]);
    estado(&mut app).focus_pending = false;
    migracion_terminada(&mut app);
    app.update();
    assert!(!estado(&mut app).focus_pending, "no se vuelve a pedir el foco de «+ Nuevo proyecto»");
}

/// M2: refrescar no deshace un renombrado en curso (perder el foco lo confirmaría).
#[test]
fn un_refresco_no_toca_un_renombrado_en_curso() {
    let (mut app, ids) = app_con(&["Grulla"]);
    estado(&mut app).focus_pending = false;
    assert!(estado(&mut app).begin_rename(ids[0]));
    estado(&mut app).rename_focus_pending = false;
    migracion_terminada(&mut app);
    app.update();
    let state = estado(&mut app);
    assert!(state.is_renaming());
    assert!(!state.focus_pending && !state.rename_focus_pending);
}

/// El refresco SÍ pide la lista de nuevo (para que lo recuperado aparezca).
#[test]
fn el_refresco_vuelve_a_pedir_la_lista() {
    let (mut app, _) = app_con(&[]);
    // Algo que solo existe en el almacén (lo que dejó la migración):
    con_cliente(&mut app, |_, c| {
        existing(c, "Recuperado");
    });
    migracion_terminada(&mut app);
    app.update();
    app.update();
    let nombres: Vec<String> =
        estado(&mut app).cards(UtcMillis(0)).into_iter().map(|c| c.name).collect();
    assert!(nombres.iter().any(|n| n == "Recuperado"), "{nombres:?}");
}

/// Defensa en profundidad: dos `Opened` en el mismo fotograma => queda pendiente la
/// sesión del primero y el bloqueo del segundo se libera.
#[test]
fn dos_opened_en_el_mismo_fotograma_conservan_el_primero_y_liberan_el_bloqueo_del_segundo() {
    let (mut app, ids) = app_con(&["A", "B"]);
    let (a, b) = (ids[0], ids[1]);
    // Dos aperturas en vuelo a la vez (lo que un refresco indebido permitía).
    con_cliente(&mut app, |state, c| {
        state.begin_open(a, c);
        state.begin_open(b, c);
    });
    // Ronda 1: los dos Acquired; 2: los dos Opened JUNTOS; 3: la transición (en First).
    app.update();
    app.update();
    app.update();
    let sesion = app.world().resource::<crate::project_session::ProjectSessionRes>().id();
    assert_eq!(sesion, Some(a), "queda activa la sesión del primero");
    assert_eq!(app.world().resource::<AppScreenRes>().screen(), AppScreen::Editor(Some(a)));
    // El bloqueo de B se soltó: otro Acquire lo consigue.
    app.update();
    let mut c = app.world_mut().non_send_resource_mut::<StoreClientRes>();
    c.submit(StoreRequest::Acquire { id: b });
    let r = c.drain().pop().unwrap().result;
    assert!(matches!(r, Ok(StoreReply::Acquired)), "el bloqueo del segundo sigue puesto: {r:?}");
}

/// Sin un `PendingOpen` que coincida, la transición no entra (no hay nada que adoptar).
#[test]
fn una_transicion_sin_pendiente_que_coincida_no_entra_al_editor() {
    let (mut app, ids) = app_con(&["A"]);
    app.world_mut().resource_mut::<AppScreenRes>().request(Transition::OpenProject(ids[0]));
    app.update();
    assert_eq!(
        app.world().resource::<AppScreenRes>().screen(),
        AppScreen::Projects,
        "sin pendiente no se entra"
    );
}

/// Feedback inmediato: mientras el almacén abre un proyecto, SU tarjeta lo dice.
#[test]
fn la_tarjeta_que_se_esta_abriendo_lo_dice() {
    let (mut app, ids) = app_con(&["A", "B"]);
    con_cliente(&mut app, |state, c| state.begin_open(ids[0], c));
    let cards = estado(&mut app).cards(UtcMillis(0));
    let abriendo: Vec<_> = cards.iter().filter(|c| c.opening).map(|c| c.id).collect();
    assert_eq!(abriendo, [ids[0]], "solo la tarjeta que se abre");
}

/// T21.2: un aviso de otra pestaña vuelve a pedir la lista, sin re-entrar.
#[test]
fn un_aviso_de_otra_pestana_refresca_la_lista_sin_reentrar() {
    let (mut app, _) = app_con(&["Grulla"]);
    assert_eq!(estado(&mut app).cards(UtcMillis(0)).len(), 1);
    // Otra pestaña crea un proyecto: aquí no se ve hasta que llegue el aviso.
    con_cliente(&mut app, |_, c| existing(c, "De otra pestaña"));
    app.update();
    assert_eq!(estado(&mut app).cards(UtcMillis(0)).len(), 1, "sin aviso no hay refresco");
    estado(&mut app).mark_list_stale();
    for _ in 0..2 {
        app.update();
    }
    assert_eq!(estado(&mut app).cards(UtcMillis(0)).len(), 2, "el aviso refresca la lista");
}

/// T21.2: refrescar por un aviso no apaga el guardián de «ocupado» (H1).
#[test]
fn un_aviso_de_otra_pestana_durante_la_apertura_no_apaga_el_guardian() {
    let (mut app, ids) = app_con(&["Grulla"]);
    con_cliente(&mut app, |state, c| state.begin_open(ids[0], c));
    assert!(estado(&mut app).is_busy());
    estado(&mut app).mark_list_stale();
    app.update();
    assert!(estado(&mut app).is_busy());
}

/// T21.2: fuera de la pantalla no se acumula nada (al volver se pide la lista igual).
#[test]
fn un_aviso_fuera_de_la_pantalla_no_deja_la_lista_por_pedir() {
    let mut state = ProjectsScreenRes::default();
    state.mark_list_stale();
    assert!(!state.list_stale);
}
