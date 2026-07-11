//! Tests end-to-end del orquestador de validación (tarea 0.7 de #1) y del
//! contrato del formato JSON (docs/cp-format.md).

use engine::cp::{CpError, CreasePattern};
use engine::validate::{validate_crease_pattern, StageStatus, ValidationConfig};

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const KAWASAKI_VIOLATION: &str = include_str!("fixtures/kawasaki_violation.json");
const MAEKAWA_VIOLATION: &str = include_str!("fixtures/maekawa_violation.json");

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
fn miura_passes_full_pipeline() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let report = engine::validate::validate_crease_pattern(
        &cp,
        &engine::validate::ValidationConfig::default(),
    );
    assert!(report.is_valid);
}

/// Cada fixture negativa falla exactamente en la etapa esperada y solo en ella.
///
/// Contenido REAL de las fixtures (verificado, no asumido):
/// - `kawasaki_violation.json`: vértice interior grado 4 con sectores
///   80/100/90/90 → viola SOLO Kawasaki (Maekawa pasaría: 3M/1V, |3−1| = 2).
///   El pipeline debe cortar en la primera etapa.
/// - `maekawa_violation.json`: vértice interior grado 4 simétrico respecto al
///   eje x con 2M/2V (|2−2| ≠ 2) → viola SOLO Maekawa. Pasa Kawasaki (sectores
///   106.7/73.3/73.3/106.7 alternan a 0) y ES rígidamente plegable (par M
///   colineal sobre el eje x + par V simétrico), por lo que en modo default el
///   pipeline continúa hasta el final y el CP resulta válido con Warning:
///   exactamente el escenario que motiva el ADR-0001.
#[test]
fn negative_fixtures_fail_at_expected_stage() {
    // --- kawasaki_violation → Failed en Kawasaki, TODO lo posterior Skipped.
    let cp = CreasePattern::from_json_str(KAWASAKI_VIOLATION).unwrap();
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    assert_eq!(report.kawasaki, StageStatus::Failed);
    assert!(!report.kawasaki_violations.is_empty());
    assert_eq!(report.maekawa, StageStatus::Skipped);
    assert_eq!(report.rigid_foldability, StageStatus::Skipped);
    assert_eq!(report.collision_free, StageStatus::Skipped);
    assert!(!report.is_valid);

    // --- maekawa_violation con config default (strict_flat_foldability: false):
    // Warning que NO corta el pipeline ni invalida el CP (ADR-0001).
    let cp = CreasePattern::from_json_str(MAEKAWA_VIOLATION).unwrap();
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    assert_eq!(report.kawasaki, StageStatus::Passed);
    assert_eq!(report.maekawa, StageStatus::Warning);
    // El informe persiste la violación aunque sea Warning (ADR-0001).
    assert_eq!(report.maekawa_violations.len(), 1);
    assert_eq!(report.maekawa_violations[0].mountains, 2);
    assert_eq!(report.maekawa_violations[0].valleys, 2);
    // El pipeline CONTINUÓ: las etapas posteriores se ejecutaron y pasan
    // (la fixture es rígidamente plegable y sin colisiones, ver doc-comment).
    assert_eq!(report.rigid_foldability, StageStatus::Passed);
    assert_eq!(report.collision_free, StageStatus::Passed);
    assert!(report.is_valid);

    // --- maekawa_violation con strict_flat_foldability: true → fallo duro,
    // etapas posteriores Skipped.
    let strict = ValidationConfig {
        strict_flat_foldability: true,
        ..ValidationConfig::default()
    };
    let report = validate_crease_pattern(&cp, &strict);
    assert_eq!(report.kawasaki, StageStatus::Passed);
    assert_eq!(report.maekawa, StageStatus::Failed);
    assert!(!report.maekawa_violations.is_empty());
    assert_eq!(report.rigid_foldability, StageStatus::Skipped);
    assert_eq!(report.collision_free, StageStatus::Skipped);
    assert!(!report.is_valid);
}
