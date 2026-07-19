//! Tests de integración de `engine::box_pleating` (Fase 5.7).
//!
//! El oráculo de referencia es el fixture Miura 3×3 del proyecto: NO es box
//! pleating (sus diagonales no van a 45°) y el check debe decirlo. El
//! positivo canónico es el waterbomb/diagonal sobre rejilla. Ningún test
//! afirma nada de PLEGABILIDAD: la clase es sintáctica (Akitaya et al.,
//! JCDCGG 2015 — la rejilla no hace tratable la plano-plegabilidad).

use engine::box_pleating::{box_pleating_check, BoxPleatingError, BoxPleatingViolation};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use nalgebra::Point2;

const TOL: f64 = 1e-9;

fn vertex(x: f64, y: f64, boundary: bool) -> Vertex {
    Vertex {
        position: Point2::new(x, y),
        is_boundary: boundary,
    }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease {
        v0,
        v1,
        assignment,
        target_fold_angle: 0.0,
    }
}

/// Cuadrado unidad con las dos diagonales al centro: el CP box pleating
/// mínimo con contenido (rejilla de paso 0.5, diagonales exactas a 45°).
fn diagonal_square() -> CreasePattern {
    CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0, true),
            vertex(1.0, 0.0, true),
            vertex(1.0, 1.0, true),
            vertex(0.0, 1.0, true),
            vertex(0.5, 0.5, false),
        ],
        creases: vec![
            crease(0, 1, CreaseAssignment::Border),
            crease(1, 2, CreaseAssignment::Border),
            crease(2, 3, CreaseAssignment::Border),
            crease(3, 0, CreaseAssignment::Border),
            crease(0, 4, CreaseAssignment::Mountain),
            crease(1, 4, CreaseAssignment::Valley),
            crease(2, 4, CreaseAssignment::Mountain),
            crease(3, 4, CreaseAssignment::Valley),
        ],
        faces: vec![
            Face {
                vertices: vec![0, 1, 4],
            },
            Face {
                vertices: vec![1, 2, 4],
            },
            Face {
                vertices: vec![2, 3, 4],
            },
            Face {
                vertices: vec![3, 0, 4],
            },
        ],
    }
}

#[test]
fn diagonal_square_is_box_pleated() {
    let cp = diagonal_square();
    box_pleating_check(&cp, 0.5, TOL).expect("ejes + diagonales 45° en rejilla 0.5");
}

#[test]
fn miura_fixture_is_not_box_pleated_and_says_where() {
    // El Miura 3×3 del proyecto tiene diagonales de pendiente ≠ ±1: es el
    // NEGATIVO de referencia — un CP completamente válido del MVP que NO
    // pertenece a la clase. Si este test falla, o el fixture cambió o el
    // check se volvió permisivo.
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/miura_3x3.json"
    ))
    .expect("fixture Miura del proyecto");
    let cp = CreasePattern::from_json_str(&json).expect("fixture válido");
    match box_pleating_check(&cp, 0.25, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            assert!(
                violations
                    .iter()
                    .any(|v| matches!(v, BoxPleatingViolation::CreaseOffAxes { .. })),
                "el Miura debe fallar por DIRECCIÓN, no solo por rejilla: {violations:?}"
            );
        }
        other => panic!("el Miura no es box pleating; llegó {other:?}"),
    }
}

#[test]
fn off_grid_vertex_is_reported_with_nearest_point() {
    let mut cp = diagonal_square();
    cp.vertices[4].position = Point2::new(0.5, 0.3); // fuera de rejilla 0.5
    match box_pleating_check(&cp, 0.5, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            let off_grid = violations.iter().find_map(|v| match v {
                BoxPleatingViolation::VertexOffGrid {
                    vertex, nearest, ..
                } => Some((*vertex, *nearest)),
                _ => None,
            });
            let (v, nearest) = off_grid.expect("debe reportar VertexOffGrid");
            assert_eq!(v, 4);
            assert_eq!(nearest, Point2::new(0.5, 0.5));
        }
        other => panic!("esperaba NotBoxPleated, llegó {other:?}"),
    }
}

#[test]
fn slope_one_half_line_fails_direction_even_on_grid() {
    // La trampa que motiva el check direccional: extremos EN rejilla con
    // pendiente 1/2. El snap del editor no la detecta; esto sí.
    let cp = CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0, true),
            vertex(1.0, 0.5, true),
            vertex(1.0, 0.0, true),
        ],
        creases: vec![
            crease(0, 1, CreaseAssignment::Mountain),
            crease(1, 2, CreaseAssignment::Border),
            crease(2, 0, CreaseAssignment::Border),
        ],
        faces: vec![Face {
            vertices: vec![0, 1, 2],
        }],
    };
    match box_pleating_check(&cp, 0.5, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            let angle = violations.iter().find_map(|v| match v {
                BoxPleatingViolation::CreaseOffAxes {
                    crease: 0,
                    angle_degrees,
                } => Some(*angle_degrees),
                _ => None,
            });
            let angle = angle.expect("la crease 0 (pendiente 1/2) debe fallar dirección");
            assert!((angle - 26.565051177077994).abs() < 1e-9);
        }
        other => panic!("esperaba NotBoxPleated, llegó {other:?}"),
    }
}

#[test]
fn nan_vertex_is_explicit_never_silent_pass() {
    // NaN > tolerance es false: sin el caso explícito, un vértice NaN
    // APROBARÍA la rejilla en silencio (lección de 5.4).
    let mut cp = diagonal_square();
    cp.vertices[2].position = Point2::new(f64::NAN, 1.0);
    match box_pleating_check(&cp, 0.5, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            assert!(violations
                .iter()
                .any(|v| matches!(v, BoxPleatingViolation::NonFiniteVertex { vertex: 2 })));
            // Y sus creases incidentes NO añaden ruido encima.
            assert!(!violations
                .iter()
                .any(|v| matches!(v, BoxPleatingViolation::DegenerateCrease { .. })));
        }
        other => panic!("esperaba NotBoxPleated, llegó {other:?}"),
    }
}

#[test]
fn invalid_pitch_is_an_error_not_a_verdict() {
    let cp = diagonal_square();
    assert!(matches!(
        box_pleating_check(&cp, 0.0, TOL),
        Err(BoxPleatingError::InvalidPitch { .. })
    ));
    assert!(matches!(
        box_pleating_check(&cp, f64::NAN, TOL),
        Err(BoxPleatingError::InvalidPitch { .. })
    ));
}

#[test]
fn degenerate_crease_between_coincident_vertices_is_reported() {
    let mut cp = diagonal_square();
    cp.vertices.push(vertex(0.5, 0.5, false)); // v5 coincide con v4
    cp.creases.push(crease(4, 5, CreaseAssignment::Valley));
    match box_pleating_check(&cp, 0.5, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            assert!(violations
                .iter()
                .any(|v| matches!(v, BoxPleatingViolation::DegenerateCrease { crease: 8 })));
        }
        other => panic!("esperaba NotBoxPleated, llegó {other:?}"),
    }
}
