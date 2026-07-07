//! Validador de Maekawa: en cada vértice interior plegable-plano,
//! |montañas − valles| = 2.
//!
//! Alcance según ADR-0001 (`docs/adr/0001-maekawa-scope.md`): Maekawa aplica a
//! plegado PLANO; para CPs rígidos no planos se reporta como advertencia salvo
//! que `ValidationConfig.strict_flat_foldability` sea true.

use crate::cp::{CreasePattern, VertexId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaekawaViolation {
    pub vertex: VertexId,
    pub mountains: usize,
    pub valleys: usize,
}

/// Comprueba Maekawa en todos los vértices interiores.
///
/// Solo cuentan las creases con `CreaseAssignment::is_fold()` == true;
/// las aristas `Border` y `Flat` (triangulación auxiliar) se ignoran.
///
/// TODO(Fase 0, tarea 0.3 de #1): implementar el conteo M/V por vértice.
pub fn maekawa_check(cp: &CreasePattern) -> Result<(), Vec<MaekawaViolation>> {
    let _ = cp;
    todo!("Fase 0: maekawa_check pendiente de implementación")
}
