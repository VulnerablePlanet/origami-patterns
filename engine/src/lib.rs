//! Motor de geometría y validación física para crease patterns rígidamente plegables.
//!
//! Fase 0 del plan de implementación (ver `docs/plan.md`). Garantía central del
//! proyecto: toda salida del modelo generativo DEBE pasar por
//! [`validate::validate_crease_pattern`] antes de mostrarse al usuario; nunca se
//! confía ciegamente en la salida del modelo de IA.

pub mod analytic;
pub mod assignment;
pub mod bar_hinge;
pub mod border_fold;
pub mod box_pleating;
pub mod ccd;
pub mod collision;
pub mod cp;
pub mod curved_fold;
pub mod curves;
pub mod design;
pub mod diagnostics;
pub mod faces;
pub mod flat_diagnosis;
pub mod flat_figure;
pub mod flat_fold;
pub mod flat_layers;
pub mod flat_milestones;
pub mod fold_state;
pub mod fold_track;
pub mod grid_design;
pub mod islands;
pub mod kawasaki;
pub mod layer_order;
pub mod maekawa;
pub mod molecule;
pub mod mv_assign;
pub mod packing;
pub mod physics;
pub mod planar;
pub mod projection;
pub mod proposals;
pub mod refold;
pub mod skeleton;
pub mod tree;
pub mod validate;
