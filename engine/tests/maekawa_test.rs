//! Tests del validador de Maekawa (tarea 0.3 de #1).

use engine::cp::CreasePattern;
use engine::maekawa::maekawa_check;

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const MAEKAWA_VIOLATION: &str = include_str!("fixtures/maekawa_violation.json");

/// La fixture negativa carga y tiene exactamente un vértice interior.
#[test]
fn maekawa_violation_fixture_loads() {
    let cp = CreasePattern::from_json_str(MAEKAWA_VIOLATION).unwrap();
    assert_eq!(cp.interior_vertices().count(), 1);
}

/// Miura-ori: cada vértice interior tiene 3M/1V (o 1M/3V) → pasa.
#[test]
fn miura_passes_maekawa() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    assert!(maekawa_check(&cp).is_ok());
}

/// Vértice 2M/2V: falla reportando los conteos exactos.
#[test]
fn two_two_assignment_fails_with_exact_counts() {
    let cp = CreasePattern::from_json_str(MAEKAWA_VIOLATION).unwrap();
    let violations = maekawa_check(&cp).unwrap_err();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].vertex, 0);
    assert_eq!((violations[0].mountains, violations[0].valleys), (2, 2));
}

/// Las aristas Border y Flat no cuentan en el conteo M/V: un vértice Miura
/// válido (3M/1V) sigue pasando con una arista Flat auxiliar incidente.
#[test]
fn border_and_flat_edges_do_not_count() {
    let json = r#"{
      "vertices": [
        { "position": [0.0, 0.0], "is_boundary": false },
        { "position": [1.0, 0.0], "is_boundary": true },
        { "position": [-0.3, 1.0], "is_boundary": true },
        { "position": [-1.0, 0.0], "is_boundary": true },
        { "position": [-0.3, -1.0], "is_boundary": true },
        { "position": [0.5, 0.5], "is_boundary": true }
      ],
      "creases": [
        { "v0": 0, "v1": 1, "assignment": "Mountain", "target_fold_angle": -1.5707963267948966 },
        { "v0": 0, "v1": 2, "assignment": "Mountain", "target_fold_angle": -1.5707963267948966 },
        { "v0": 0, "v1": 3, "assignment": "Mountain", "target_fold_angle": -1.5707963267948966 },
        { "v0": 0, "v1": 4, "assignment": "Valley", "target_fold_angle": 1.5707963267948966 },
        { "v0": 0, "v1": 5, "assignment": "Flat", "target_fold_angle": 0.0 },
        { "v0": 1, "v1": 2, "assignment": "Border", "target_fold_angle": 0.0 },
        { "v0": 2, "v1": 3, "assignment": "Border", "target_fold_angle": 0.0 },
        { "v0": 3, "v1": 4, "assignment": "Border", "target_fold_angle": 0.0 },
        { "v0": 4, "v1": 1, "assignment": "Border", "target_fold_angle": 0.0 },
        { "v0": 5, "v1": 1, "assignment": "Border", "target_fold_angle": 0.0 },
        { "v0": 5, "v1": 2, "assignment": "Border", "target_fold_angle": 0.0 }
      ],
      "faces": [
        { "vertices": [0, 1, 5] },
        { "vertices": [0, 5, 2] },
        { "vertices": [0, 2, 3] },
        { "vertices": [0, 3, 4] },
        { "vertices": [0, 4, 1] }
      ]
    }"#;
    let cp = CreasePattern::from_json_str(json).unwrap();
    assert!(maekawa_check(&cp).is_ok());
}
