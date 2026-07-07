//! Validador de Kawasaki: en cada vértice interior, la suma alternada de
//! ángulos sectoriales debe ser 0 (equivalente: cada suma alternada = π).
//!
//! Devuelve residuos, no booleanos: los residuos son señal de calidad para el
//! pipeline generativo de Fase 1 (permiten calibrar tolerancias del VAE).

use crate::cp::{CreasePattern, VertexId};

#[derive(Debug, Clone, PartialEq)]
pub struct KawasakiViolation {
    pub vertex: VertexId,
    /// |Σ α_impar − Σ α_par| en radianes.
    pub residual: f64,
}

/// Comprueba Kawasaki en todos los vértices interiores.
///
/// - Vértices de borde: se ignoran SIEMPRE (no aplica el teorema).
/// - `tolerance`: 1e-9 rad recomendado para fixtures exactos; configurable
///   para la salida del VAE.
///
/// TODO(Fase 0, tarea 0.2 de #1): implementar usando
/// `CreasePattern::sector_angles`; la paridad del sumatorio es irrelevante
/// para el valor absoluto del residuo.
pub fn kawasaki_check(
    cp: &CreasePattern,
    tolerance: f64,
) -> Result<(), Vec<KawasakiViolation>> {
    let _ = (cp, tolerance);
    todo!("Fase 0: kawasaki_check pendiente de implementación")
}
