//! Tests de la subfase 8.0 (Fase 8, ADR-0007): estado dinámico `PhysicsState`.
//!
//! Los tres invariantes de HECHO de 8.0 como oráculos independientes:
//! 1. La masa total se conserva y se reparte por ÁREA DUAL.
//! 2. La construcción desde un CP es determinista.
//! 3. El estado de reposo coincide bit a bit con el estado plano.

use approx::assert_relative_eq;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::physics::{PhysicsParams, PhysicsState};
use nalgebra::{Point2, Point3, Vector3};

/// Papel cuadrado unidad: 4 vértices de borde, una cara, 4 aristas `Border`.
fn unit_square() -> CreasePattern {
    let vertex = |x: f64, y: f64| Vertex {
        position: Point2::new(x, y),
        is_boundary: true,
    };
    let border = |v0, v1| Crease {
        v0,
        v1,
        assignment: CreaseAssignment::Border,
        target_fold_angle: 0.0,
    };
    CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0),
            vertex(1.0, 0.0),
            vertex(1.0, 1.0),
            vertex(0.0, 1.0),
        ],
        creases: vec![border(0, 1), border(1, 2), border(2, 3), border(3, 0)],
        faces: vec![Face {
            vertices: vec![0, 1, 2, 3],
        }],
    }
}

/// Cuadrado unidad partido por la diagonal 0→2 en dos triángulos. Ejercita la
/// deduplicación de una arista compartida (la diagonal) y el reparto de masa
/// por área dual sobre triángulos.
fn square_split_diagonal() -> CreasePattern {
    let vertex = |x: f64, y: f64| Vertex {
        position: Point2::new(x, y),
        is_boundary: true,
    };
    let crease = |v0, v1, a| Crease {
        v0,
        v1,
        assignment: a,
        target_fold_angle: 0.0,
    };
    use CreaseAssignment::{Border, Valley};
    CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0),
            vertex(1.0, 0.0),
            vertex(1.0, 1.0),
            vertex(0.0, 1.0),
        ],
        creases: vec![
            crease(0, 1, Border),
            crease(1, 2, Border),
            crease(2, 3, Border),
            crease(3, 0, Border),
            crease(0, 2, Valley),
        ],
        faces: vec![
            Face {
                vertices: vec![0, 1, 2],
            },
            Face {
                vertices: vec![0, 2, 3],
            },
        ],
    }
}

// --- Invariante 1: masa total y reparto por área dual ------------------------

#[test]
fn total_mass_equals_density_times_area() {
    let cp = unit_square();
    let params = PhysicsParams {
        surface_density: 2.0,
    };
    let state = PhysicsState::rest_from_pattern(&cp, &params).unwrap();
    // Área del cuadrado unidad = 1; densidad 2 → masa total 2.
    assert_relative_eq!(state.total_mass(), 2.0, epsilon = 1e-12);
    // Reparto por área dual: una cara de 4 vértices reparte 1/4 a cada esquina.
    for m in &state.masses {
        assert_relative_eq!(*m, 0.5, epsilon = 1e-12);
    }
}

#[test]
fn dual_area_distribution_on_two_triangles() {
    let cp = square_split_diagonal();
    let params = PhysicsParams::default(); // densidad 1.0
    let state = PhysicsState::rest_from_pattern(&cp, &params).unwrap();
    // Dos triángulos de área 0.5; cada uno reparte 1/6 a sus tres vértices.
    // v0 y v2 (extremos de la diagonal) están en AMBAS caras → 1/3; v1, v3 → 1/6.
    assert_relative_eq!(state.total_mass(), 1.0, epsilon = 1e-12);
    assert_relative_eq!(state.masses[0], 1.0 / 3.0, epsilon = 1e-12);
    assert_relative_eq!(state.masses[1], 1.0 / 6.0, epsilon = 1e-12);
    assert_relative_eq!(state.masses[2], 1.0 / 3.0, epsilon = 1e-12);
    assert_relative_eq!(state.masses[3], 1.0 / 6.0, epsilon = 1e-12);
}

// --- Barras: aristas de cara únicas ------------------------------------------

#[test]
fn bars_are_unique_face_edges_with_flat_rest_lengths() {
    let cp = square_split_diagonal();
    let state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    // 4 bordes + 1 diagonal; la diagonal (compartida por las dos caras) es UNA
    // sola barra, no dos.
    assert_eq!(state.bars.len(), 5);
    // Invariante i < j y orden determinista por (i, j).
    for b in &state.bars {
        assert!(b.i < b.j);
    }
    let pairs: Vec<(usize, usize)> = state.bars.iter().map(|b| (b.i, b.j)).collect();
    assert_eq!(pairs, vec![(0, 1), (0, 2), (0, 3), (1, 2), (2, 3)]);
    // La diagonal (0,2) tiene longitud de reposo √2; los bordes, 1.
    let diagonal = state.bars.iter().find(|b| (b.i, b.j) == (0, 2)).unwrap();
    assert_relative_eq!(diagonal.rest_length, 2.0_f64.sqrt(), epsilon = 1e-12);
    for b in state.bars.iter().filter(|b| (b.i, b.j) != (0, 2)) {
        assert_relative_eq!(b.rest_length, 1.0, epsilon = 1e-12);
    }
}

// --- Invariante 2: determinismo ----------------------------------------------

#[test]
fn construction_is_deterministic() {
    let cp = square_split_diagonal();
    let a = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    let b = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    assert_eq!(a.positions, b.positions);
    assert_eq!(a.velocities, b.velocities);
    assert_eq!(a.masses, b.masses);
    assert_eq!(a.bars, b.bars);
}

// --- Invariante 3: el reposo coincide bit a bit con el plano ------------------

#[test]
fn rest_state_matches_flat_pattern_bit_exact() {
    let cp = square_split_diagonal();
    let state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    // Posiciones = estado plano (x, y, 0) BIT A BIT.
    for (v, vertex) in cp.vertices.iter().enumerate() {
        assert_eq!(
            state.positions[v],
            Point3::new(vertex.position.x, vertex.position.y, 0.0)
        );
    }
    // Velocidad nula en reposo.
    for velocity in &state.velocities {
        assert_eq!(*velocity, Vector3::zeros());
    }
    // La longitud de reposo de cada barra es la distancia plana de sus extremos.
    for b in &state.bars {
        let expected = (state.positions[b.j] - state.positions[b.i]).norm();
        assert_eq!(b.rest_length, expected);
    }
}

// --- Errores tipados (doctrina del engine: nunca aprobación silenciosa) -------

#[test]
fn invalid_density_is_rejected() {
    let cp = unit_square();
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let params = PhysicsParams {
            surface_density: bad,
        };
        assert!(PhysicsState::rest_from_pattern(&cp, &params).is_err());
    }
}

#[test]
fn degenerate_face_is_rejected() {
    let mut cp = unit_square();
    cp.faces.push(Face {
        vertices: vec![0, 1],
    });
    assert!(PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).is_err());
}
