//! Cliente Bevy del visor 3D de crease patterns (Fase 2).
//!
//! Arquitectura: la lógica no trivial vive en módulos PUROS testeables sin
//! ventana ni `App` ([`camera_controller`], [`input_map`], [`fold_model`],
//! [`fold_fraction`], [`gizmo_arc`], [`picking`], [`selection`],
//! [`collision_feedback`], [`view_transition`], [`history`],
//! [`candidates`], [`presets`], [`fold_animation`], [`ui_panel`]); los
//! systems de Bevy ([`app`], [`ui`]) son adaptadores finos sobre ellos. El
//! estado de verdad del plegado es `FoldState` + posición fraccional en la
//! trayectoria — nunca los transforms de Bevy — y el undo/redo de 2.7 opera
//! sobre snapshots de ese estado con granularidad de gesto. Los candidatos
//! del ai-service (2.8) y las formas predefinidas domo/puente (3.3) pasan
//! OBLIGATORIAMENTE por la validación local del engine antes de poder
//! mostrarse. Desde 4.4 la IA y los presets son asistencia OPCIONAL relegada
//! a un panel de botones on-screen y un overlay de ayuda (tecla `H`): cada
//! botón dispara EXACTAMENTE el mismo camino de código que su atajo (mensaje
//! `ui::UiActionMsg` fundido con la tecla sobre el mismo predicado puro de
//! `input_map`).

pub mod app;
pub mod camera_controller;
pub mod candidates;
pub mod collision_feedback;
pub mod drag;
pub mod fold_animation;
pub mod fold_fraction;
pub mod fold_model;
pub mod gizmo_arc;
pub mod history;
pub mod input_map;
pub mod picking;
pub mod presets;
pub mod selection;
pub mod ui;
pub mod ui_panel;
pub mod view_transition;
