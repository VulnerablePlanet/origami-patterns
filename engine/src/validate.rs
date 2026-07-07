//! Orquestador de validación: ÚNICO punto de entrada del pipeline de IA.
//!
//! Orden: Kawasaki → Maekawa → bar_hinge_solve → Möller sobre cada frame.
//! Falla rápido pero devuelve informe completo para persistir en PostgreSQL:
//! los CPs inválidos también tienen valor como dataset futuro.

use crate::bar_hinge::BarHingeConfig;
use crate::cp::CreasePattern;
use crate::kawasaki::KawasakiViolation;
use crate::maekawa::MaekawaViolation;

#[derive(Debug, Clone)]
pub struct ValidationConfig {
    pub kawasaki_tolerance: f64,
    /// Ver ADR-0001: si es false, una violación de Maekawa es Warning (los CPs
    /// rígidos no planos del MVP no requieren plegado plano); si es true, es
    /// fallo duro.
    pub strict_flat_foldability: bool,
    pub collision_epsilon: f64,
    pub bar_hinge: BarHingeConfig,
}

impl Default for ValidationConfig {
    fn default() -> Self {
        Self {
            kawasaki_tolerance: 1e-9,
            strict_flat_foldability: false,
            collision_epsilon: 1e-9,
            bar_hinge: BarHingeConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageStatus {
    Passed,
    Failed,
    Warning,
    /// Etapa no ejecutada porque una anterior falló.
    Skipped,
}

#[derive(Debug)]
pub struct ValidationReport {
    pub kawasaki: StageStatus,
    pub kawasaki_violations: Vec<KawasakiViolation>,
    pub maekawa: StageStatus,
    pub maekawa_violations: Vec<MaekawaViolation>,
    pub rigid_foldability: StageStatus,
    pub collision_free: StageStatus,
    /// true solo si todas las etapas obligatorias pasan. Un CP con
    /// `is_valid == false` NUNCA se muestra al usuario.
    pub is_valid: bool,
}

/// TODO(Fase 0, tarea 0.7 de #1): encadenar los cuatro validadores respetando
/// `ValidationConfig` y el ADR-0001.
pub fn validate_crease_pattern(
    cp: &CreasePattern,
    config: &ValidationConfig,
) -> ValidationReport {
    let _ = (cp, config);
    todo!("Fase 0: validate_crease_pattern pendiente de implementación")
}
