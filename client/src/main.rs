//! Punto de entrada nativo del visor 3D (el target WASM llega en Fase 3).

use bevy::prelude::*;
use client::app::ClientPlugin;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(client::project_session::window_plugin()))
        .add_plugins(ClientPlugin)
        .run();
}
