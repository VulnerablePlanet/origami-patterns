//! Punto de entrada del visor 3D.

use bevy::prelude::*;
use client::app::ClientPlugin;

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(client::project_session::window_plugin()))
        .add_plugins(ClientPlugin);
    // Proyectos: en escritorio la aplicación arranca en la lista, con el almacén en
    // su carpeta. En la web (F5 aún no existe su almacén) se sigue arrancando en el
    // editor con el autoguardado de `localStorage`, para no dejar sin red a quien
    // trabaja hoy en el navegador.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins(client::projects_startup::ProjectsStartupPlugin::from_system());
    app.run();
}
