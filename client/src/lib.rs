//! Cliente Bevy del visor 3D de crease patterns (Fase 2).
//!
//! Arquitectura: la lógica no trivial vive en módulos PUROS testeables sin
//! ventana ni `App` ([`camera_controller`], [`input_map`], [`fold_model`],
//! [`picking`], [`selection`]); los systems de Bevy ([`app`]) son adaptadores
//! finos sobre ellos. El estado de verdad del plegado es `FoldState` + índice
//! de frame — nunca los transforms de Bevy — preparando el undo/redo de 2.7.

pub mod app;
pub mod camera_controller;
pub mod fold_model;
pub mod input_map;
pub mod picking;
pub mod selection;
