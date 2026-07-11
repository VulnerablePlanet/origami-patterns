//! Punto de entrada nativo del visor 3D (el target WASM llega en Fase 3).

use bevy::prelude::*;
use client::app::ClientPlugin;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Origami Patterns — visor 3D".into(),
                ..Default::default()
            }),
            ..Default::default()
        }))
        .add_plugins(ClientPlugin)
        .run();
}
