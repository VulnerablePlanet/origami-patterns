//! Validador de Maekawa: en cada vértice interior plegable-plano,
//! |montañas − valles| = 2.
//!
//! Alcance según ADR-0001 (`docs/adr/0001-maekawa-scope.md`): Maekawa aplica a
//! plegado PLANO; para CPs rígidos no planos se reporta como advertencia salvo
//! que `ValidationConfig.strict_flat_foldability` sea true.

use crate::cp::{CreaseAssignment, CreasePattern, VertexId};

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
pub fn maekawa_check(cp: &CreasePattern) -> Result<(), Vec<MaekawaViolation>> {
    let mut violations = Vec::new();
    for v in cp.interior_vertices() {
        let mut mountains = 0usize;
        let mut valleys = 0usize;
        for c in &cp.creases {
            if c.v0 == v || c.v1 == v {
                match c.assignment {
                    CreaseAssignment::Mountain => mountains += 1,
                    CreaseAssignment::Valley => valleys += 1,
                    CreaseAssignment::Border
                    | CreaseAssignment::Flat
                    | CreaseAssignment::Cut => {}
                }
            }
        }
        if mountains.abs_diff(valleys) != 2 {
            violations.push(MaekawaViolation {
                vertex: v,
                mountains,
                valleys,
            });
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}
