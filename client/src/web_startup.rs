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
use crate::project_session::{project_autosave_tick, view_prefs, ProjectSessionRes};
use crate::project_store::{poll_store_replies, web_events, StoreClientRes};
use crate::projects_ui::{projects_visit, ProjectsScreenRes};
use crate::web_import::{projects_import_dialog, projects_import_poll, ProjectsPickRes};
use crate::web_storage::{memory_mode, WebStoragePlugin};
use crate::web_tabs::RefreshPolicy;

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
/// Solo se recalcula en los fotogramas en que cambia el documento, la vista o la
/// sesión.
fn arm_hide_save(
    document: Res<EditorDocumentRes>,
    view: Res<EditorViewRes>,
    session: Res<ProjectSessionRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    if !(document.is_changed() || view.is_changed() || session.is_changed()) {
        return;
    }
    let Some(mut client) = client else { return };
    let request = session.hide_save(&document.0, view_prefs(&view));
    web_events::arm_hide(request, || client.reserve_id());
}
