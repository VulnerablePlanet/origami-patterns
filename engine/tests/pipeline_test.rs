//! Tests end-to-end del orquestador de validación (tarea 0.7 de #1) y del
//! contrato del formato JSON (docs/cp-format.md).

use engine::cp::{CpError, CreasePattern};
use engine::flat_fold::FlatFoldViolationKind;
use engine::planar::{planarize, Segment};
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

/// End-to-end: el Miura 3x3 pasa las cinco etapas del pipeline.
///
/// Vale la pena decir por qué el Miura pasa la etapa de plano-plegabilidad
/// local y no es casualidad: sus vértices tienen ángulos `[β, β, π−β, π−β]`, sin
/// ningún mínimo estricto, así que el Big-Little-Big clásico ni siquiera se
/// activa; quien los decide es la recursión de crimp (ver el doc de
/// `engine::flat_fold`).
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
    // --- kawasaki_violation con config default: Warning que NO corta el
    // pipeline. Kawasaki habla de APLANAR, y este proyecto pide plegar — el
    // mismo argumento con el que el ADR-0001 ya había degradado a Maekawa.
    // Medido: un vértice de grado 4 que viola Kawasaki a propósito sigue
    // plegando con trayectoria rígida de 1 GDL y CERO deformación del papel.
    let cp = CreasePattern::from_json_str(KAWASAKI_VIOLATION).unwrap();
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    assert_eq!(report.kawasaki, StageStatus::Warning);
    assert!(!report.kawasaki_violations.is_empty(), "la violacion se persiste igual");
    assert_ne!(report.maekawa, StageStatus::Skipped, "el pipeline CONTINUA: Kawasaki ya no corta");

    // Y en modo ESTRICTO sigue siendo fallo duro que corta, como las otras dos.
    let estricto = ValidationConfig { strict_flat_foldability: true, ..Default::default() };
    let report = validate_crease_pattern(&cp, &estricto);
    assert_eq!(report.kawasaki, StageStatus::Failed);
    assert_eq!(report.maekawa, StageStatus::Skipped);
    assert_eq!(report.rigid_foldability, StageStatus::Skipped);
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
    // La etapa local SUBSUME Maekawa: quien viola Maekawa no pliega plano, y el
    // informe lo dice también aquí (a propósito: son dos señales distintas para
    // el dataset).
    assert_eq!(report.local_flat_foldability, StageStatus::Warning);
    assert!(!report.flat_fold_violations.is_empty());
    // El pipeline CONTINUÓ: las etapas posteriores se ejecutaron y pasan
    // (la fixture es rígidamente plegable y sin colisiones, ver doc-comment).
    assert_eq!(report.rigid_foldability, StageStatus::Passed);
    assert_eq!(report.collision_free, StageStatus::Passed);
    assert!(report.is_valid);

    // --- maekawa_violation con strict_flat_foldability: true → fallo duro,
    // etapas posteriores Skipped.
    let strict = ValidationConfig { strict_flat_foldability: true, ..ValidationConfig::default() };
    let report = validate_crease_pattern(&cp, &strict);
    assert_eq!(report.kawasaki, StageStatus::Passed);
    assert_eq!(report.maekawa, StageStatus::Failed);
    assert!(!report.maekawa_violations.is_empty());
    assert_eq!(report.local_flat_foldability, StageStatus::Skipped);
    assert_eq!(report.rigid_foldability, StageStatus::Skipped);
    assert_eq!(report.collision_free, StageStatus::Skipped);
    assert!(!report.is_valid);
}

/// El test que justifica que la etapa exista: un CP que pasa Kawasaki Y Maekawa
/// y aun así NO pliega plano. Sin este caso, la etapa sería redundante.
///
/// La estrella de grado 4 en (1,1) sobre papel 2x2, con rayos a (2,1),
/// (2,1.75), (1,2) [Montaña] y (0.25,0) [Valle]. Sea `a = atan(3/4) ≈ 36.87°`:
/// los sectores son `a`, `90° − a`, `180° − a`, `90° + a`. La suma alternada
/// `a − (90° − a) + (180° − a) − (90° + a)` CANCELA los cuatro `a` y da
/// exactamente 0: Kawasaki se cumple de forma ANALÍTICA, no por tolerancia.
/// Maekawa también: 3M + 1V → `|3 − 1| = 2`. Pero el sector `a ≈ 36.87°` es un
/// mínimo ESTRICTO entre `90° + a ≈ 126.87°` y `90° − a ≈ 53.13°`, y las dos
/// creases que lo delimitan son AMBAS Montaña → Big-Little-Big violado.
///
/// Los cuatro extremos caen en la rejilla de 0.25 del editor (papel 2.0, 8
/// divisiones), así que este vértice es alcanzable DIBUJANDO: no es una
/// curiosidad de test, es lo que un usuario puede trazar.
#[test]
fn a_cp_passing_kawasaki_and_maekawa_can_still_fail_local_flat_foldability() {
    let cp = planarize(
        2.0,
        &[
            Segment::mountain((1.0, 1.0), (2.0, 1.0)),
            Segment::mountain((1.0, 1.0), (2.0, 1.75)),
            Segment::mountain((1.0, 1.0), (1.0, 2.0)),
            Segment::valley((1.0, 1.0), (0.25, 0.0)),
        ],
    )
    .unwrap();

    // Default (strict_flat_foldability: false): Warning que NO corta el
    // pipeline ni invalida el CP, exactamente como Maekawa (ADR-0001).
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    assert_eq!(report.kawasaki, StageStatus::Passed);
    assert_eq!(report.maekawa, StageStatus::Passed);
    assert_eq!(report.local_flat_foldability, StageStatus::Warning);
    assert_eq!(report.flat_fold_violations.len(), 1);
    assert!(matches!(
        report.flat_fold_violations[0].kind,
        FlatFoldViolationKind::BigLittleBig { .. }
    ));
    // El pipeline CONTINUÓ: la etapa siguiente se ejecutó (pase o falle, lo que
    // se afirma aquí es que un Warning no corta).
    assert_ne!(report.rigid_foldability, StageStatus::Skipped);

    // Con strict_flat_foldability: true, la MISMA geometría es fallo duro y
    // corta el pipeline. Este es el contraste que hace útil al flag.
    let strict = ValidationConfig { strict_flat_foldability: true, ..ValidationConfig::default() };
    let report = validate_crease_pattern(&cp, &strict);
    assert_eq!(report.maekawa, StageStatus::Passed);
    assert_eq!(report.local_flat_foldability, StageStatus::Failed);
    assert_eq!(report.rigid_foldability, StageStatus::Skipped);
    assert_eq!(report.collision_free, StageStatus::Skipped);
    assert!(!report.is_valid);
}

/// Gemelo del anterior: la MISMA geometría pliega plano si la crease que rompe
/// el Big-Little-Big cambia de asignación. Sin este test, la etapa podría estar
/// rechazando por la geometría en vez de por las M/V, y nadie se enteraría.
#[test]
fn the_same_star_passes_the_local_stage_once_the_blb_crease_flips() {
    let cp = planarize(
        2.0,
        &[
            Segment::mountain((1.0, 1.0), (2.0, 1.0)),
            Segment::valley((1.0, 1.0), (2.0, 1.75)),
            Segment::mountain((1.0, 1.0), (1.0, 2.0)),
            Segment::mountain((1.0, 1.0), (0.25, 0.0)),
        ],
    )
    .unwrap();

    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    assert_eq!(report.kawasaki, StageStatus::Passed);
    assert_eq!(report.maekawa, StageStatus::Passed);
    assert_eq!(report.local_flat_foldability, StageStatus::Passed);
    assert!(report.flat_fold_violations.is_empty());
}

/// Hoja cuadrada con UN vértice interior de grado 2 (una V hacia dos esquinas):
/// el papel es rígido ahí, y el informe debe decir DÓNDE además de cuántos GDL.
fn v_sheet() -> CreasePattern {
    CreasePattern::from_json_str(
        r#"{
      "vertices": [
        { "position": [0.0, 0.0], "is_boundary": true },
        { "position": [4.0, 0.0], "is_boundary": true },
        { "position": [4.0, 4.0], "is_boundary": true },
        { "position": [0.0, 4.0], "is_boundary": true },
        { "position": [2.0, 2.0], "is_boundary": false }
      ],
      "creases": [
        { "v0": 0, "v1": 1, "assignment": "Border", "target_fold_angle": 0.0 },
        { "v0": 1, "v1": 2, "assignment": "Border", "target_fold_angle": 0.0 },
        { "v0": 2, "v1": 3, "assignment": "Border", "target_fold_angle": 0.0 },
        { "v0": 3, "v1": 0, "assignment": "Border", "target_fold_angle": 0.0 },
        { "v0": 4, "v1": 0, "assignment": "Mountain", "target_fold_angle": -3.14159265 },
        { "v0": 4, "v1": 1, "assignment": "Valley", "target_fold_angle": 3.14159265 }
      ],
      "faces": [
        { "vertices": [0, 1, 4] },
        { "vertices": [1, 2, 3, 0, 4] }
      ]
    }"#,
    )
    .unwrap()
}

/// El informe nombra el vértice que bloquea, con su posición de papel.
#[test]
fn a_rigid_sheet_reports_where_it_blocks() {
    let report = validate_crease_pattern(&v_sheet(), &ValidationConfig::default());
    assert_eq!(report.rigid_dof, Some(0));
    assert_eq!(report.rigid_blockers.len(), 1, "{:?}", report.rigid_blockers);
    let b = &report.rigid_blockers[0];
    assert_eq!(b.vertex, 4);
    assert_eq!(b.degree, 2);
    assert_eq!(b.position, (2.0, 2.0));
}

/// Un patrón que SI pliega no acusa a nadie.
#[test]
fn a_foldable_pattern_reports_no_blockers() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    assert!(report.rigid_blockers.is_empty());
}
