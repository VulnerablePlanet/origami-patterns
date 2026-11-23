//! Punto de entrada del visor 3D.

use bevy::prelude::*;
use client::app::ClientPlugin;

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(client::project_session::window_plugin()))
        .add_plugins(ClientPlugin);
    // Proyectos: la aplicación arranca en la lista. En escritorio, con el almacén en su
    // carpeta; en la web, con el almacén del navegador (OPFS, o memoria con un aviso
    // rojo permanente si el navegador no lo ofrece).
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins(client::projects_startup::ProjectsStartupPlugin::from_system());
    #[cfg(target_arch = "wasm32")]
    app.add_plugins(client::web_startup::WebStartupPlugin);
    // La pista de plegado calculada se guarda junto a los datos de la app (solo escritorio; en la
    // web vive en memoria mientras dura la sesión).
    #[cfg(not(target_arch = "wasm32"))]
    app.insert_resource(client::final_figure::TrackDiskRes::from_system());
    app.run();
}
