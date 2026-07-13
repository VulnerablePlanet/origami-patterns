//! Serialización manual de `engine::validate::ValidationReport` a JSON.
//!
//! El struct vive en `/engine` y deliberadamente NO deriva `Serialize` (ese
//! crate no depende de `serde_json` para tipos de dominio salvo `cp.rs`, que
//! sí es el contrato serializado de `docs/cp-format.md`). La persistencia es
//! quien decide cómo aplanar el reporte de validación a JSON para la columna
//! `crease_patterns.stages`; este módulo aísla esa decisión de formato.

use engine::kawasaki::KawasakiViolation;
use engine::maekawa::MaekawaViolation;
use engine::validate::{StageStatus, ValidationReport};
use serde_json::{json, Value};

fn stage_status_str(status: StageStatus) -> &'static str {
    match status {
        StageStatus::Passed => "passed",
        StageStatus::Failed => "failed",
        StageStatus::Warning => "warning",
        StageStatus::Skipped => "skipped",
    }
}

fn kawasaki_violation_json(v: &KawasakiViolation) -> Value {
    json!({ "vertex": v.vertex, "residual": v.residual })
}

fn maekawa_violation_json(v: &MaekawaViolation) -> Value {
    json!({
        "vertex": v.vertex,
        "mountains": v.mountains,
        "valleys": v.valleys,
    })
}

/// Aplana un `ValidationReport` al JSON que se persiste en
/// `crease_patterns.stages` (ver `db/README.md`: una entrada por etapa del
/// pipeline `kawasaki | maekawa | rigid_foldability | collision_free`).
pub fn report_to_json(report: &ValidationReport) -> Value {
    json!({
        "kawasaki": {
            "status": stage_status_str(report.kawasaki),
            "violations": report.kawasaki_violations.iter().map(kawasaki_violation_json).collect::<Vec<_>>(),
        },
        "maekawa": {
            "status": stage_status_str(report.maekawa),
            "violations": report.maekawa_violations.iter().map(maekawa_violation_json).collect::<Vec<_>>(),
        },
        "rigid_foldability": {
            "status": stage_status_str(report.rigid_foldability),
        },
        "collision_free": {
            "status": stage_status_str(report.collision_free),
        },
        "is_valid": report.is_valid,
    })
}
