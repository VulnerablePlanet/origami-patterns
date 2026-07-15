//! Serialización manual de `engine::validate::ValidationReport` a JSON.
//!
//! El struct vive en `/engine` y deliberadamente NO deriva `Serialize` (ese
//! crate no depende de `serde_json` para tipos de dominio salvo `cp.rs`, que
//! sí es el contrato serializado de `docs/cp-format.md`). La persistencia es
//! quien decide cómo aplanar el reporte de validación a JSON para la columna
//! `crease_patterns.stages`; este módulo aísla esa decisión de formato.

use engine::flat_fold::{FlatFoldViolation, FlatFoldViolationKind};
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

/// Discriminante estable de `FlatFoldViolationKind` para el JSON persistido.
///
/// Deliberadamente solo el MOTIVO, sin los campos internos de cada variante: la
/// señal que el pipeline generativo agrupa y cuenta es "por qué falló este
/// vértice", y acoplar la columna `stages` a la forma interna de cada variante
/// obligaría a migrar la persistencia cada vez que el engine afine un dato de
/// diagnóstico. El detalle completo vive en el tipo de Rust, para el editor.
/// `residual` de Kawasaki es la excepción: es métrica de calidad continua, la
/// misma que ya se persiste en la etapa `kawasaki`.
fn flat_fold_violation_json(v: &FlatFoldViolation) -> Value {
    let kind = match v.kind {
        FlatFoldViolationKind::VertexOutOfRange => "vertex_out_of_range",
        FlatFoldViolationKind::DegenerateGeometry { .. } => "degenerate_geometry",
        FlatFoldViolationKind::BorderCreaseAtInteriorVertex { .. } => {
            "border_crease_at_interior_vertex"
        }
        FlatFoldViolationKind::DegreeNotFoldable { .. } => "degree_not_foldable",
        FlatFoldViolationKind::Kawasaki { .. } => "kawasaki",
        FlatFoldViolationKind::BigLittleBig { .. } => "big_little_big",
        FlatFoldViolationKind::GeneralizedBigLittleBig { .. } => {
            "generalized_big_little_big"
        }
        FlatFoldViolationKind::CrimpStuck { .. } => "crimp_stuck",
    };
    match v.kind {
        FlatFoldViolationKind::Kawasaki { residual } => {
            json!({ "vertex": v.vertex, "kind": kind, "residual": residual })
        }
        _ => json!({ "vertex": v.vertex, "kind": kind }),
    }
}

/// Aplana un `ValidationReport` al JSON que se persiste en
/// `crease_patterns.stages` (ver `db/README.md`: una entrada por etapa del
/// pipeline `kawasaki | maekawa | local_flat_foldability | rigid_foldability |
/// collision_free`).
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
        "local_flat_foldability": {
            "status": stage_status_str(report.local_flat_foldability),
            "violations": report.flat_fold_violations.iter().map(flat_fold_violation_json).collect::<Vec<_>>(),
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
