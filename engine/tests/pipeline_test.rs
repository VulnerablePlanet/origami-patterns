//! Tests end-to-end del orquestador de validación (tarea 0.7 de #1) y del
//! contrato del formato JSON (docs/cp-format.md).

use engine::cp::{CpError, CreasePattern};

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

/// JSON malformado → error de deserialización claro. Este test define de facto
/// el contrato de errores del formato de intercambio con el ai-service.
#[test]
fn malformed_json_yields_clear_error() {
    let err = CreasePattern::from_json_str("{ \"vertices\": [ ").unwrap_err();
    assert!(matches!(err, CpError::Json(_)));
}

/// Índices de vértice fuera de rango se rechazan en la carga, antes de
/// cualquier validación geométrica.
#[test]
fn out_of_range_vertex_index_is_rejected() {
    let json = r#"{
      "vertices": [{ "position": [0.0, 0.0], "is_boundary": true }],
      "creases": [{ "v0": 0, "v1": 99, "assignment": "Border", "target_fold_angle": 0.0 }],
      "faces": []
    }"#;
    let err = CreasePattern::from_json_str(json).unwrap_err();
    assert!(matches!(err, CpError::VertexOutOfRange { .. }));
}

/// End-to-end: el Miura 3x3 pasa las cuatro etapas del pipeline.
#[test]
#[ignore = "Fase 0 (0.7): pendiente validate_crease_pattern"]
fn miura_passes_full_pipeline() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let report = engine::validate::validate_crease_pattern(
        &cp,
        &engine::validate::ValidationConfig::default(),
    );
    assert!(report.is_valid);
}

/// Cada fixture negativa falla exactamente en la etapa esperada y solo en ella.
#[test]
#[ignore = "Fase 0 (0.7): pendiente validate_crease_pattern"]
fn negative_fixtures_fail_at_expected_stage() {
    // TODO(Fase 0): kawasaki_violation → Failed en etapa Kawasaki (resto Skipped);
    // maekawa_violation → Warning/Failed según strict_flat_foldability (ADR-0001).
}
