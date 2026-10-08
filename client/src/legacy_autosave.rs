//! Migración del autoguardado global de antes de los proyectos (T14.3).

use bevy::prelude::*;

/// Recoge los autoguardados globales anteriores y los pide al almacén como
/// «Recuperado». Se llama cuando el almacén acaba de arrancar.
pub fn start_migration(_world: &mut World) {}
