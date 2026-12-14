//! Validador de Kawasaki: en cada vértice interior, la suma alternada de
//! ángulos sectoriales debe ser 0 (equivalente: cada suma alternada = π).
//!
//! Devuelve residuos, no booleanos: los residuos son señal de calidad para el
//! pipeline generativo de Fase 1 (permiten calibrar tolerancias del VAE).

use crate::cp::{CreasePattern, VertexId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KawasakiViolation {
    pub vertex: VertexId,
    /// |Σ α_impar − Σ α_par| en radianes.
    pub residual: f64,
}

/// Comprueba Kawasaki en todos los vértices interiores.
///
/// - Vértices de borde: se ignoran SIEMPRE (no aplica el teorema).
/// - Aristas `Flat` (triangulación auxiliar): no dividen sectores; se usan
///   los sectores de `fold_sector_angles`.
/// - La paridad del punto de arranque del sumatorio solo cambia el signo,
///   por eso el residuo se reporta en valor absoluto.
/// - Un vértice interior con número impar de pliegues no puede satisfacer
///   Kawasaki y se reporta con su residuo natural.
/// - `tolerance`: 1e-9 rad recomendado para fixtures exactos; configurable
///   para la salida del VAE.
pub fn kawasaki_check(cp: &CreasePattern, tolerance: f64) -> Result<(), Vec<KawasakiViolation>> {
    let mut violations = Vec::new();
    for v in cp.interior_vertices() {
        let sectors = cp.fold_sector_angles(v);
        let mut alternating = 0.0;
        for (i, s) in sectors.iter().enumerate() {
            if i % 2 == 0 {
                alternating += s;
            } else {
                alternating -= s;
            }
        }
        let residual = alternating.abs();
        if residual > tolerance {
            violations.push(KawasakiViolation { vertex: v, residual });
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}
