//! Tipos serializables del dataset sintético (formato JSONL).
//!
//! Cada línea del dataset es un [`DatasetSample`]. Las muestras INVÁLIDAS
//! también se persisten (principio del plan: valor como dataset futuro y como
//! señal para el VAE).

use engine::cp::CreasePattern;
use engine::validate::{StageStatus, ValidationReport};
use serde::{Deserialize, Serialize};

/// Estado de cada etapa del pipeline de validación, como cadena legible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageReport {
    pub kawasaki: String,
    pub maekawa: String,
    /// `None` significa "muestra generada ANTES de que la etapa existiera
    /// (Fase 5.1b)", no "no se ejecutó" — para eso está `"Skipped"`. Es
    /// `Option` para poder releer los datasets ya generados sin mentir sobre
    /// ellos: un `#[serde(default)]` a `"Skipped"` los marcaría como si la
    /// etapa se hubiese saltado, que es falso.
    #[serde(default)]
    pub local_flat_foldability: Option<String>,
    pub rigid_foldability: String,
    pub collision_free: String,
}

impl StageReport {
    /// Proyecta un `ValidationReport` del engine a cadenas.
    pub fn from_report(report: &ValidationReport) -> Self {
        Self {
            kawasaki: stage_name(report.kawasaki).to_string(),
            maekawa: stage_name(report.maekawa).to_string(),
            local_flat_foldability: Some(
                stage_name(report.local_flat_foldability).to_string(),
            ),
            rigid_foldability: stage_name(report.rigid_foldability).to_string(),
            collision_free: stage_name(report.collision_free).to_string(),
        }
    }
}

/// Nombre estable de un [`StageStatus`] para serialización.
pub fn stage_name(status: StageStatus) -> &'static str {
    match status {
        StageStatus::Passed => "Passed",
        StageStatus::Failed => "Failed",
        StageStatus::Warning => "Warning",
        StageStatus::Skipped => "Skipped",
    }
}

/// Una muestra del dataset: parámetros normalizados, crease pattern expandido,
/// veredicto de validez y desglose por etapa.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetSample {
    /// Vector de parámetros normalizado (dimensión fija, ver `grammar::PARAM_DIM`).
    pub params: Vec<f64>,
    /// Crease pattern expandido (formato `docs/cp-format.md`).
    pub cp: CreasePattern,
    /// `true` solo si el CP pasa todas las puertas duras de la Fase 0.
    pub valid: bool,
    /// Estado por etapa del pipeline de validación.
    pub stages: StageReport,
}
