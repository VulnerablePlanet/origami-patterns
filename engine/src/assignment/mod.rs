//! Asignador M/V guiado por roles («Calcular montes y valles» en modo estructural).
//!
//! - [`role`]: el rol de cada trazo (qué es en el dibujo del autor).
//! - [`domain`]: rol → dominio (si pliega y con qué M/V); decide si hay modo estructural.
//! - [`table`]: tablas locales por vértice (interior y de borde), troceables y con caché.
//! - [`encode`]: la codificación SAT de las tablas (selector por tupla, `P` única, activaciones).
//! - [`job`]: `InterpretJob`, la máquina de estados reanudable (tablas → SAT).
//! - [`nogood`]: el nogood del bucle global (qué cambiar para no repetir un conflicto).
//! - [`sat`]: envoltorio del solver SAT (BatSat).

pub mod domain;
pub mod encode;
pub mod job;
pub(crate) mod nogood;
pub mod role;
pub mod sat;
pub mod table;

#[cfg(test)]
mod spike;
