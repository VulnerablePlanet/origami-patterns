//! Aviso de actualizacion (change `instalador-escritorio`) y actualizacion desde la app (change
//! `actualizacion-automatica`). Solo escritorio.

pub mod apply;
pub mod driver;
pub mod endpoints;
pub mod feed;
pub mod handoff;
pub mod install;
pub mod install_kind;
pub mod instances;
pub mod keys;
pub mod policy;
pub mod signature;
pub mod stage;
#[cfg(test)]
mod test_support;
pub mod transport;
pub mod version;
