//! Arranque de la WEB con proyectos: levanta el almacén del navegador y deja la
//! aplicación en la pantalla de proyectos, como el escritorio.
//!
//! Va aparte de `ClientPlugin` por la misma razón que `ProjectsStartupPlugin`: el
//! plugin del cliente no toca el almacenamiento (los tests lo montan sin él) y
//! quien quiere proyectos de verdad —`main.rs`— añade este además.
//!
//! No hay que decidir aquí si el navegador tiene OPFS: el backend lo comprueba por
//! su cuenta (milisegundos, con las peticiones esperando en cola) y, si no lo tiene,
//! cae a memoria y [`WebStoragePlugin`] pinta el aviso rojo permanente. Este plugin
//! solo cablea las piezas, incluidas las que escuchan al navegador (T21.2/T21.3):
//! los avisos de otras pestañas y el guardado de emergencia al ocultarse la página.

use bevy::prelude::*;

use crate::app_screen::{AppScreen, AppScreenRes};
use crate::editor_ui::{EditorDocumentRes, EditorViewRes};
use crate::legacy_autosave::{web_migration_step, web_source, WebMigration};
use crate::project_session::{project_autosave_tick, view_prefs, HideKey, ProjectSessionRes};
use crate::project_store::{poll_store_replies, web_events, StoreClientRes};
use crate::projects_ui::{projects_visit, ProjectsScreenRes};
use crate::web_import::{projects_import_dialog, projects_import_poll, ProjectsPickRes};
use crate::web_storage::{memory_mode, WebStoragePlugin};
use crate::web_tabs::{HideArming, RefreshPolicy};

pub struct WebStartupPlugin;

impl Plugin for WebStartupPlugin {
    fn build(&self, app: &mut App) {
        use crate::app_screen::ScreenSet;
        // La app NO arranca en un documento anónimo: arranca en la lista.
        app.insert_resource(AppScreenRes::starting_at(AppScreen::Projects))
            .init_resource::<ProjectsPickRes>()
            .add_plugins(WebStoragePlugin)
            // «Importar…» de la lista abre el selector del navegador; lo elegido
            // llega por el canal y se importa como en escritorio. El poll corre
            // siempre: un lote que llega ya elegido no debe perderse al cambiar de
            // pantalla.
            .add_systems(Update, projects_import_dialog.in_set(ScreenSet::Projects))
            .add_systems(Update, projects_import_poll)
            .add_systems(Update, hide_loading_screen)
            // El autoguardado antiguo de `localStorage` pasa a ser un «Recuperado».
            .add_systems(Update, web_migrate_legacy)
            // Avisos de otras pestañas y foco: ANTES de la visita, que es quien
            // vuelve a pedir la lista si quedó vieja.
            .add_systems(Update, web_tabs_refresh.before(projects_visit))
            // El guardado de emergencia: se adopta ANTES de que lleguen respuestas
            // y del autoguardado, y se prepara DESPUÉS de ellos.
            .add_systems(
                Update,
                adopt_hide_save.before(poll_store_replies).before(project_autosave_tick),
            )
            .add_systems(
                Update,
                arm_hide_save.after(project_autosave_tick).run_if(not(memory_mode)),
            );
        app.insert_non_send_resource(StoreClientRes::web());
    }
}

/// Quita la pantalla de carga de `index.html` cuando ya hay algo pintado debajo. Al tercer
/// fotograma y no al primero: en ese la interfaz aún no se ha dibujado y se vería un parpadeo.
fn hide_loading_screen(mut frame: Local<u32>) {
    if *frame > 3 {
        return;
    }
    *frame += 1;
    if *frame == 3 {
        let page = web_sys::window().and_then(|w| w.document());
        if let Some(screen) = page.and_then(|d| d.get_element_by_id("cargando")) {
            screen.remove();
        }
    }
}

/// Ofrece al almacén el autoguardado antiguo de `localStorage` (T21.5) en cuanto se
/// sabe que hay OPFS. Una vez por carga: el almacén no duplica lo ya migrado y el
/// original NO se borra. En modo memoria no se migra (esa copia es la red de seguridad).
fn web_migrate_legacy(world: &mut World, mut done: Local<bool>) {
    let mode = world.resource::<crate::web_storage::WebStorageRes>().0.mode.clone();
    match web_migration_step(&mode, *done) {
        WebMigration::Wait => {}
        WebMigration::Skip => *done = true,
        WebMigration::Run => {
            *done = true;
            let source = web_source(crate::file_io::legacy_web_autosave());
            crate::legacy_autosave::start_migration_from(world, source.into_iter().collect());
        }
    }
}

/// Refresca la lista cuando otra pestaña cambió algo o esta recuperó el foco.
/// La decisión es de [`RefreshPolicy`]; aquí solo se marca la lista como vieja.
fn web_tabs_refresh(
    mut policy: Local<RefreshPolicy>,
    screen: Res<AppScreenRes>,
    projects: Option<ResMut<ProjectsScreenRes>>,
) {
    let events = web_events::take_events();
    let now = js_sys::Date::now() as i64;
    let on_projects = screen.screen() == AppScreen::Projects;
    if policy.plan(events, now, on_projects) {
        if let Some(mut projects) = projects {
            projects.mark_list_stale();
        }
    }
}

/// La sesión se entera de un guardado de emergencia que el manejador del DOM ya
/// envió (la pestaña se ocultó y no hubo fotogramas): queda «en vuelo» y su
/// respuesta pondrá al día la huella.
fn adopt_hide_save(mut session: ResMut<ProjectSessionRes>) {
    if let Some((req, request)) = web_events::take_fired_hide() {
        session.adopt_hide_save(req, &request);
    }
}

/// Deja preparada la petición de guardado para el momento de ocultarse la página.
/// Recalcularla CLONA el documento entero, así que solo se hace cuando algo que la
/// afecta cambió (decide [`HideArming`]): `session.is_changed()` NO sirve de filtro,
/// porque el autoguardado toma la sesión mutable cada fotograma.
fn arm_hide_save(
    document: Res<EditorDocumentRes>,
    view: Res<EditorViewRes>,
    session: Res<ProjectSessionRes>,
    client: Option<NonSendMut<StoreClientRes>>,
    mut arming: Local<HideArming<HideKey>>,
) {
    let Some(mut client) = client else { return };
    let prefs = view_prefs(&view);
    let touched = document.is_changed() || view.is_changed();
    let key = session.hide_key();
    let due = arming.plan(&key, touched, web_events::hide_is_armed(), || {
        web_events::armed_is_current(|armed| {
            session.hide_request_is_current(armed, &document.0, prefs)
        })
    });
    if !due {
        return;
    }
    let request = session.hide_save(&document.0, prefs);
    arming.record(request.is_some());
    web_events::arm_hide(request, || client.reserve_id());
}
