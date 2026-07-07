//! Tests del validador de Maekawa. Contrato de la tarea 0.3 (#1).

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
#[ignore = "Fase 0 (0.3): pendiente maekawa_check"]
fn miura_passes_maekawa() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    assert!(maekawa_check(&cp).is_ok());
}

/// Vértice 2M/2V: falla reportando los conteos exactos.
#[test]
#[ignore = "Fase 0 (0.3): pendiente maekawa_check"]
fn two_two_assignment_fails_with_exact_counts() {
    let cp = CreasePattern::from_json_str(MAEKAWA_VIOLATION).unwrap();
    let violations = maekawa_check(&cp).unwrap_err();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].vertex, 0);
    assert_eq!((violations[0].mountains, violations[0].valleys), (2, 2));
}

/// Las aristas Border y Flat no cuentan en el conteo M/V.
#[test]
#[ignore = "Fase 0 (0.3): pendiente maekawa_check"]
fn border_and_flat_edges_do_not_count() {
    // TODO(Fase 0): añadir fixture con arista Flat de triangulación incidente
    // al vértice interior; el conteo M/V no debe cambiar.
}
