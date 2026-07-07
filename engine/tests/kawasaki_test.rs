//! Tests del validador de Kawasaki contra patrones conocidos.
//! Los tests #[ignore] definen el contrato de la tarea 0.2 (#1): se activan
//! al implementar `kawasaki_check`.

use approx::assert_relative_eq;
use engine::cp::CreasePattern;
use engine::kawasaki::kawasaki_check;

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const SINGLE_VERTEX_MIURA: &str = include_str!("fixtures/single_vertex_miura.json");
const KAWASAKI_VIOLATION: &str = include_str!("fixtures/kawasaki_violation.json");

const TOL: f64 = 1e-9;

/// La fixture Miura 3x3 carga y su único vértice interior es el 4.
#[test]
fn miura_fixture_loads_and_has_expected_interior_vertex() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).expect("fixture válida");
    let interior: Vec<_> = cp.interior_vertices().collect();
    assert_eq!(interior, vec![4]);
    assert_eq!(cp.faces.len(), 4);
    assert_eq!(cp.creases.len(), 12);
}

/// Ángulos sectoriales del vértice interior del Miura: dos de β = π − atan(1/0.3)
/// (≈106.7°) y dos de π − β (≈73.3°), en pares adyacentes. Kawasaki se cumple
/// por construcción: β − β + (π−β) − (π−β) = 0.
#[test]
fn miura_sector_angles_match_analytic_values() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let sectors = cp.sector_angles(4);
    assert_eq!(sectors.len(), 4);
    let beta = std::f64::consts::PI - 1.0f64.atan2(0.3);
    assert_relative_eq!(sectors[0], beta, epsilon = 1e-12);
    assert_relative_eq!(sectors[1], beta, epsilon = 1e-12);
    assert_relative_eq!(sectors[2], std::f64::consts::PI - beta, epsilon = 1e-12);
    assert_relative_eq!(sectors[3], std::f64::consts::PI - beta, epsilon = 1e-12);
}

/// La fixture negativa tiene sectores 80°/90°/90°/100° por construcción
/// (suma alternada = ±20°).
#[test]
fn kawasaki_violation_fixture_has_expected_sectors() {
    let cp = CreasePattern::from_json_str(KAWASAKI_VIOLATION).unwrap();
    let mut sectors: Vec<f64> = cp.sector_angles(0).iter().map(|a| a.to_degrees()).collect();
    sectors.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_relative_eq!(sectors[0], 80.0, epsilon = 1e-9);
    assert_relative_eq!(sectors[1], 90.0, epsilon = 1e-9);
    assert_relative_eq!(sectors[2], 90.0, epsilon = 1e-9);
    assert_relative_eq!(sectors[3], 100.0, epsilon = 1e-9);
}

/// El Miura-ori satisface Kawasaki en su vértice interior.
#[test]
#[ignore = "Fase 0 (0.2): pendiente kawasaki_check"]
fn miura_passes_kawasaki() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    assert!(kawasaki_check(&cp, TOL).is_ok());
}

/// El vértice Miura aislado también satisface Kawasaki.
#[test]
#[ignore = "Fase 0 (0.2): pendiente kawasaki_check"]
fn single_vertex_miura_passes_kawasaki() {
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    assert!(kawasaki_check(&cp, TOL).is_ok());
}

/// Vértice con sectores 80°/100°/90°/90°: falla con residuo EXACTO de 20°
/// (0.349066 rad). Se verifica el valor, no solo el fallo.
#[test]
#[ignore = "Fase 0 (0.2): pendiente kawasaki_check"]
fn known_violation_fails_with_exact_residual() {
    let cp = CreasePattern::from_json_str(KAWASAKI_VIOLATION).unwrap();
    let violations = kawasaki_check(&cp, TOL).unwrap_err();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].vertex, 0);
    assert_relative_eq!(violations[0].residual, 20.0f64.to_radians(), epsilon = 1e-9);
}

/// Los vértices de borde NUNCA se reportan como violaciones, aunque sus
/// ángulos no sumen 2π.
#[test]
#[ignore = "Fase 0 (0.2): pendiente kawasaki_check"]
fn boundary_vertices_are_excluded() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    if let Err(violations) = kawasaki_check(&cp, TOL) {
        assert!(violations.iter().all(|v| v.vertex == 4));
    }
}
