//! Cliente Bevy del visor 3D de crease patterns (Fase 2).
//!
//! Arquitectura: la lógica no trivial vive en módulos PUROS testeables sin
//! ventana ni `App` ([`camera_controller`], [`input_map`], [`fold_model`],
//! [`fold_fraction`], [`gizmo_arc`], [`picking`], [`selection`],
//! [`collision_feedback`], [`view_transition`], [`history`]); los systems
//! de Bevy ([`app`]) son adaptadores finos sobre ellos. El estado de verdad
//! del plegado es `FoldState` + posición fraccional en la trayectoria — nunca
//! los transforms de Bevy — y el undo/redo de 2.7 opera sobre snapshots de
//! ese estado con granularidad de gesto.

pub mod app;
pub mod camera_controller;
pub mod collision_feedback;
pub mod drag;
pub mod fold_fraction;
pub mod fold_model;
pub mod gizmo_arc;
pub mod history;
pub mod input_map;
pub mod picking;
pub mod selection;
pub mod view_transition;
