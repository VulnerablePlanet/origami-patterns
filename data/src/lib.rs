//! Crate `data`: gramática generativa Miura-ori 1-GDL y generador de dataset
//! sintético validado contra `/engine`.
//!
//! - [`grammar`] — implementación exacta de `docs/grammar-three-units.md`:
//!   [`grammar::GrammarParams`], conversión bidireccional con el vector
//!   normalizado y [`grammar::expand`] (parámetros → crease pattern).
//! - [`dataset`] — tipos serializables del dataset JSONL
//!   ([`dataset::DatasetSample`]).
//!
//! El RNG del hot path (binario `generate`) es Rust puro (`rand::StdRng` con
//! semilla); toda la validación se delega en `engine::validate`.

pub mod dataset;
pub mod grammar;

pub use dataset::{DatasetSample, StageReport};
pub use grammar::{expand, GrammarError, GrammarParams, PARAM_DIM};
