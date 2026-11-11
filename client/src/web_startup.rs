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
//! solo cablea las piezas.

use bevy::prelude::*;

use crate::app_screen::{AppScreen, AppScreenRes};
use crate::project_store::StoreClientRes;
use crate::web_import::{projects_import_dialog, projects_import_poll, ProjectsPickRes};
use crate::web_storage::WebStoragePlugin;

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
            .add_systems(Update, projects_import_poll);
        app.insert_non_send_resource(StoreClientRes::web());
    }
}
