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

// =========================================================================
// 8.1 — Energías discretas y sus gradientes analíticos
// =========================================================================

use engine::physics::{
    dihedral_angle, elastic_energy, elastic_gradient, hinges_from_pattern, kinetic_energy,
    max_interior_angular_defect, xpbd_step, Bar, HingeKind, IntegratorParams, Material,
};
use nalgebra::Rotation3;

use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
use engine::physics::{quasi_static_solve, QuasiStaticParams};

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const SINGLE_VERTEX_MIURA: &str = include_str!("fixtures/single_vertex_miura.json");
/// Patrón SIN trayectoria rígida: el camino que se pliega por física.
const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");

/// Gradiente por diferencias finitas centrales de una energía dada como función
/// de las posiciones — el oráculo independiente del gradiente analítico.
fn fd_gradient(f: &dyn Fn(&[Point3<f64>]) -> f64, x: &[Point3<f64>], h: f64) -> Vec<Vector3<f64>> {
    let mut g = vec![Vector3::zeros(); x.len()];
    for (n, gn) in g.iter_mut().enumerate() {
        let mut comp = [0.0_f64; 3];
        for (a, c) in comp.iter_mut().enumerate() {
            let mut xp = x.to_vec();
            let mut xm = x.to_vec();
            xp[n].coords[a] += h;
            xm[n].coords[a] -= h;
            *c = (f(&xp) - f(&xm)) / (2.0 * h);
        }
        *gn = Vector3::new(comp[0], comp[1], comp[2]);
    }
    g
}

/// Config plegada genérica de `square_split_diagonal`: levanta los dos flaps de
/// la bisagra fuera del plano (asimétrico, para no caer en casos especiales).
/// Dobla la bisagra Y estira las barras que tocan los flaps.
fn folded_split_state() -> PhysicsState {
    let cp = square_split_diagonal();
    let mut state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    state.positions[1].coords[2] = 0.3;
    state.positions[3].coords[2] = -0.2;
    state
}

#[test]
fn dihedral_angle_is_zero_when_flat() {
    // Bisagra i=0,j=1 (arista), flaps k=2 (izq), l=3 (der), todo plano.
    let flat = vec![
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1.0, 0.0, 0.0),
        Point3::new(0.0, 1.0, 0.0),
        Point3::new(0.0, -1.0, 0.0),
    ];
    assert_relative_eq!(dihedral_angle(&flat, 0, 1, 2, 3), 0.0, epsilon = 1e-12);
}

#[test]
fn dihedral_angle_of_right_angle_fold() {
    // Flap der rotado 90° sobre la arista (eje x): de (0,-1,0) a (0,0,-1).
    let bent = vec![
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1.0, 0.0, 0.0),
        Point3::new(0.0, 1.0, 0.0),
        Point3::new(0.0, 0.0, -1.0),
    ];
    assert_relative_eq!(
        dihedral_angle(&bent, 0, 1, 2, 3).abs(),
        std::f64::consts::FRAC_PI_2,
        epsilon = 1e-9
    );
}

#[test]
fn square_yields_one_bending_hinge_on_the_diagonal() {
    // La cara cuadrada triangula en abanico: la diagonal (0,2) NO es crease →
    // bisagra de FLEXIÓN.
    let hinges = hinges_from_pattern(&unit_square()).unwrap();
    assert_eq!(hinges.len(), 1);
    let h = hinges[0];
    assert_eq!((h.i, h.j), (0, 2));
    // Los flaps van por LADO en el papel plano: `flap_a` a la DERECHA de la
    // arista dirigida i→j y `flap_b` a la izquierda. Antes iban por la
    // orientación de las caras, que fallaba en las aristas donde las dos caras
    // vienen en el mismo sentido y caía a un orden por índice sin ningún
    // significado. El lado es intrínseco a la geometría y no depende de cómo se
    // haya devanado la malla.
    let derecha = |f: usize| {
        let e = unit_square().vertices[h.j].position - unit_square().vertices[h.i].position;
        let d = unit_square().vertices[f].position - unit_square().vertices[h.i].position;
        e.x * d.y - e.y * d.x < 0.0
    };
    assert!(derecha(h.flap_a), "flap_a debe quedar a la derecha de i->j");
    assert!(!derecha(h.flap_b), "flap_b debe quedar a la izquierda de i->j");
    assert_eq!(h.kind, HingeKind::Bending);
    assert_relative_eq!(h.rest_angle, 0.0, epsilon = 1e-12);
}

#[test]
fn split_diagonal_yields_one_fold_hinge() {
    // Misma geometría, pero (0,2) ES una crease Valley → bisagra de PLIEGUE.
    let hinges = hinges_from_pattern(&square_split_diagonal()).unwrap();
    assert_eq!(hinges.len(), 1);
    let h = hinges[0];
    assert_eq!((h.i, h.j), (0, 2));
    assert_eq!(h.kind, HingeKind::Fold);

    // Y lo que ese orden SIGNIFICA, que es lo unico que importa de verdad: con
    // los flaps levantados —el papel hundiendose por la crease, o sea un VALLE—
    // el angulo diedro sale POSITIVO. Es el mismo convenio que usa `planar` al
    // asignar, y sin el un pliegue se dobla al reves de como se dibujo.
    let mut alzado: Vec<Point3<f64>> = square_split_diagonal()
        .vertices
        .iter()
        .map(|v| Point3::new(v.position.x, v.position.y, 0.0))
        .collect();
    alzado[h.flap_a].z = 0.2;
    alzado[h.flap_b].z = 0.2;
    let theta = dihedral_angle(&alzado, h.i, h.j, h.flap_a, h.flap_b);
    assert!(
        theta > 0.0,
        "con los dos flaps levantados el pliegue es un VALLE y su angulo debe ser          POSITIVO; mide {theta:+.3}"
    );
}

#[test]
fn stretch_gradient_matches_finite_differences() {
    // Solo barras (sin bisagras): aísla la energía de estiramiento.
    let state = folded_split_state();
    let hinges = [];
    let mat = Material::default();
    let analytic = elastic_gradient(&state, &hinges, &mat);
    let energy_of = |x: &[Point3<f64>]| {
        let mut s = state.clone();
        s.positions = x.to_vec();
        elastic_energy(&s, &hinges, &mat)
    };
    let numeric = fd_gradient(&energy_of, &state.positions, 1e-6);
    for (a, n) in analytic.iter().zip(numeric.iter()) {
        assert_relative_eq!(a.x, n.x, epsilon = 1e-6);
        assert_relative_eq!(a.y, n.y, epsilon = 1e-6);
        assert_relative_eq!(a.z, n.z, epsilon = 1e-6);
    }
}

#[test]
fn elastic_gradient_matches_finite_differences() {
    // Estiramiento + pliegue juntos, sobre una config plegada.
    let state = folded_split_state();
    let hinges = hinges_from_pattern(&square_split_diagonal()).unwrap();
    let mat = Material::default();
    let analytic = elastic_gradient(&state, &hinges, &mat);
    let energy_of = |x: &[Point3<f64>]| {
        let mut s = state.clone();
        s.positions = x.to_vec();
        elastic_energy(&s, &hinges, &mat)
    };
    let numeric = fd_gradient(&energy_of, &state.positions, 1e-6);
    for (a, n) in analytic.iter().zip(numeric.iter()) {
        assert_relative_eq!(a.x, n.x, epsilon = 1e-6);
        assert_relative_eq!(a.y, n.y, epsilon = 1e-6);
        assert_relative_eq!(a.z, n.z, epsilon = 1e-6);
    }
}

#[test]
fn net_force_is_zero_at_flat_rest_state() {
    // En el estado plano: barras a su longitud de reposo, bisagras a ángulo 0.
    // La fuerza interna neta (−gradiente) es cero en todos los nodos.
    let cp = square_split_diagonal();
    let state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    let hinges = hinges_from_pattern(&cp).unwrap();
    let grad = elastic_gradient(&state, &hinges, &Material::default());
    for g in &grad {
        assert!(g.norm() < 1e-12, "fuerza residual en reposo: {}", g.norm());
    }
}

#[test]
fn energy_is_se3_invariant() {
    // La energía depende solo de longitudes y ángulos diédricos: invariante bajo
    // rotación + traslación rígidas.
    let state = folded_split_state();
    let hinges = hinges_from_pattern(&square_split_diagonal()).unwrap();
    let mat = Material::default();
    let base = elastic_energy(&state, &hinges, &mat);

    let r = Rotation3::from_euler_angles(0.3, -0.7, 1.1);
    let t = Vector3::new(2.5, -1.0, 4.2);
    let mut moved = state.clone();
    moved.positions = state
        .positions
        .iter()
        .map(|p| Point3::from(r * p.coords + t))
        .collect();
    let transformed = elastic_energy(&moved, &hinges, &mat);
    assert_relative_eq!(base, transformed, epsilon = 1e-9);
}

// =========================================================================
// 8.2 — Integrador XPBD "small steps"
// =========================================================================

fn total_momentum(state: &PhysicsState) -> Vector3<f64> {
    let mut p = Vector3::zeros();
    for (m, v) in state.masses.iter().zip(&state.velocities) {
        p += v * *m;
    }
    p
}

#[test]
fn linear_momentum_is_conserved() {
    // Sin fuerzas externas, sin anclajes: cada corrección de constraint cumple
    // Σ m·Δx = 0, así que el momento lineal total se conserva exactamente.
    let cp = square_split_diagonal();
    let mut state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    let hinges = hinges_from_pattern(&cp).unwrap();
    let mat = Material::default();
    // Perturbación (energía) + velocidades iniciales (momento no nulo).
    state.positions[1].coords[2] = 0.2;
    state.velocities[0] = Vector3::new(0.1, -0.05, 0.0);
    state.velocities[2] = Vector3::new(-0.03, 0.02, 0.07);
    let p0 = total_momentum(&state);

    // Sin disipación: este test certifica el integrador CONSERVATIVO de 8.2.
    let params = IntegratorParams {
        dt: 1.0 / 60.0,
        substeps: 10,
        ..IntegratorParams::default()
    };
    for _ in 0..50 {
        xpbd_step(&mut state, &hinges, &mat, &params, &[]);
    }
    let p1 = total_momentum(&state);
    assert_relative_eq!(p1.x, p0.x, epsilon = 1e-9);
    assert_relative_eq!(p1.y, p0.y, epsilon = 1e-9);
    assert_relative_eq!(p1.z, p0.z, epsilon = 1e-9);
}

#[test]
fn mechanical_energy_does_not_grow() {
    // Liberado desde reposo en un estado de alta energía potencial: la energía
    // mecánica total (cinética + elástica) permanece acotada por la inicial —
    // el integrador no INYECTA energía (estabilidad de small-steps).
    let mut state = folded_split_state();
    let hinges = hinges_from_pattern(&square_split_diagonal()).unwrap();
    let mat = Material::default();
    let e0 = kinetic_energy(&state) + elastic_energy(&state, &hinges, &mat);

    // Sin disipación: amortiguar haría BAJAR la energía, y lo que se certifica
    // aquí es que no CRECE — con damping el test pasaría por el motivo
    // equivocado y dejaría de vigilar la estabilidad del integrador.
    let params = IntegratorParams {
        dt: 1.0 / 120.0,
        substeps: 10,
        ..IntegratorParams::default()
    };
    let mut max_e: f64 = e0;
    for _ in 0..300 {
        xpbd_step(&mut state, &hinges, &mat, &params, &[]);
        let e = kinetic_energy(&state) + elastic_energy(&state, &hinges, &mat);
        assert!(e.is_finite(), "energía no finita");
        max_e = max_e.max(e);
    }
    assert!(
        max_e <= e0 * (1.0 + 1e-3),
        "la energía creció: {max_e} > {e0}"
    );
}

#[test]
fn single_bar_oscillator_matches_analytic_frequency() {
    // Barra entre un nodo FIJO y una masa m, desplazada una amplitud pequeña a
    // lo largo del eje: oscilador armónico de frecuencia ω = √(k/m), periodo
    // T = 2π·√(m/k). Medimos el periodo del semiciclo (mínimo de la posición).
    let k = 1.0;
    let m = 1.0;
    let amp = 0.01;
    let mut state = PhysicsState {
        positions: vec![Point3::new(0.0, 0.0, 0.0), Point3::new(1.0 + amp, 0.0, 0.0)],
        velocities: vec![Vector3::zeros(); 2],
        masses: vec![1.0, m],
        bars: vec![Bar {
            i: 0,
            j: 1,
            rest_length: 1.0,
        }],
    };
    let mat = Material {
        k_stretch: k,
        k_bend: 1.0,
        k_fold: 1.0,
    };
    let pinned = [true, false];
    let dt = 0.01;
    // Sin disipación: un oscilador amortiguado NO tiene la frecuencia analítica
    // √(k/m) que este test compara.
    let params = IntegratorParams {
        dt,
        substeps: 1,
        ..IntegratorParams::default()
    };

    let mut xs = Vec::new();
    for _ in 0..800 {
        xpbd_step(&mut state, &[], &mat, &params, &pinned);
        xs.push(state.positions[1].x);
    }
    // El mínimo de x ocurre en el semiperiodo (extremo opuesto de la oscilación).
    let imin = xs
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.partial_cmp(b.1).unwrap())
        .unwrap()
        .0;
    let measured_period = 2.0 * (imin as f64 + 1.0) * dt;
    let analytic_period = 2.0 * std::f64::consts::PI * (m / k).sqrt();
    assert_relative_eq!(measured_period, analytic_period, epsilon = 0.02);
}

// =========================================================================
// 8.3 — Desarrollabilidad (certificado)
// =========================================================================

/// Abanico plano de `n` triángulos: vértice central INTERIOR + anillo de borde.
/// Los radios son creases; el aro, borde. Plano → defecto del centro = 0.
fn flat_fan(n: usize) -> CreasePattern {
    use std::f64::consts::TAU;
    let mut vertices = vec![Vertex {
        position: Point2::new(0.0, 0.0),
        is_boundary: false,
    }];
    for k in 0..n {
        let a = TAU * k as f64 / n as f64;
        vertices.push(Vertex {
            position: Point2::new(a.cos(), a.sin()),
            is_boundary: true,
        });
    }
    let mut creases = Vec::new();
    let mut faces = Vec::new();
    for k in 0..n {
        let r0 = 1 + k;
        let r1 = 1 + (k + 1) % n;
        creases.push(Crease {
            v0: 0,
            v1: r0,
            assignment: CreaseAssignment::Valley,
            target_fold_angle: 0.0,
        });
        creases.push(Crease {
            v0: r0,
            v1: r1,
            assignment: CreaseAssignment::Border,
            target_fold_angle: 0.0,
        });
        faces.push(Face {
            vertices: vec![0, r0, r1],
        });
    }
    CreasePattern {
        vertices,
        creases,
        faces,
    }
}

#[test]
fn flat_miura_interior_vertex_is_developable() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let flat = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    assert!(max_interior_angular_defect(&flat.positions, &cp) < 1e-9);
}

#[test]
fn isometric_fold_preserves_developability() {
    // Plegar con el solver rígido conserva las longitudes de barra (cada cara se
    // coloca por una isometría) → conserva los ángulos intrínsecos → el defecto
    // angular permanece nulo. Es la ESENCIA de la desarrollabilidad.
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let frame = traj.frames.last().unwrap();
    let defect = max_interior_angular_defect(&frame.positions, &cp);
    assert!(defect < 1e-9, "defecto tras plegado isométrico: {defect}");
}

#[test]
fn angular_defect_is_rigid_motion_invariant() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let frame = traj.frames.last().unwrap();
    let base = max_interior_angular_defect(&frame.positions, &cp);

    let r = Rotation3::from_euler_angles(0.4, -0.9, 1.3);
    let t = Vector3::new(-3.0, 1.5, 2.0);
    let moved: Vec<Point3<f64>> = frame
        .positions
        .iter()
        .map(|p| Point3::from(r * p.coords + t))
        .collect();
    let after = max_interior_angular_defect(&moved, &cp);
    assert_relative_eq!(base, after, epsilon = 1e-9);
}

#[test]
fn stretching_a_vertex_is_detected_as_non_developable() {
    // El certificado debe poder FALLAR: mover el vértice interior fuera del plano
    // dejando fijos sus vecinos estira las barras y curva el papel → defecto ≠ 0.
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let mut pos = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default())
        .unwrap()
        .positions;
    pos[4].coords[2] += 0.3; // vértice interior 4 levantado.
    let defect = max_interior_angular_defect(&pos, &cp);
    assert!(
        defect > 1e-2,
        "el certificado no detectó el estiramiento: {defect}"
    );
}

#[test]
fn developability_certificate_does_not_grow_with_resolution() {
    // Al refinar la malla (más triángulos), el defecto del abanico plano no crece:
    // permanece acotado cerca de cero.
    for n in [6, 24, 96] {
        let cp = flat_fan(n);
        let flat = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
        let defect = max_interior_angular_defect(&flat.positions, &cp);
        assert!(defect < 1e-12, "abanico n={n}: defecto {defect}");
    }
}

// =========================================================================
// 8.4 — Modo cuasi-estático y el límite rígido
// =========================================================================

/// Máxima diferencia de distancia entre pares de vértices — congruencia de dos
/// configuraciones INVARIANTE a movimiento rígido y reflexión (el gauge que el
/// solver cuasi-estático deja libre y que `bar_hinge` fija con la cara 0).
fn max_pairwise_distance_diff(a: &[Point3<f64>], b: &[Point3<f64>]) -> f64 {
    let n = a.len();
    let mut worst = 0.0_f64;
    for i in 0..n {
        for j in (i + 1)..n {
            let da = (a[i] - a[j]).norm();
            let db = (b[i] - b[j]).norm();
            worst = worst.max((da - db).abs());
        }
    }
    worst
}

/// Bisagras con el reposo de cada pliegue fijado al ángulo diédrico OBJETIVO,
/// leído de un frame rígido de referencia.
fn hinges_driven_to_frame(cp: &CreasePattern, frame_positions: &[Point3<f64>]) -> Vec<engine::physics::Hinge> {
    let mut hinges = hinges_from_pattern(cp).unwrap();
    for h in hinges.iter_mut() {
        if h.kind == HingeKind::Fold {
            h.rest_angle = dihedral_angle(frame_positions, h.i, h.j, h.flap_a, h.flap_b);
        }
    }
    hinges
}

#[test]
fn rigid_state_is_a_physics_equilibrium() {
    // La configuración rígida de bar_hinge, con el reposo de cada pliegue igual a
    // su ángulo diédrico real, es un EQUILIBRIO de fuerzas de la energía elástica
    // (barras a reposo, paneles planos, pliegues a reposo → gradiente ~0).
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let frame = traj.frames.last().unwrap();
    let hinges = hinges_driven_to_frame(&cp, &frame.positions);

    let mut state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    state.positions = frame.positions.clone();
    let mat = Material {
        k_stretch: 1.0,
        k_bend: 1.0,
        k_fold: 1.0,
    };
    let grad = elastic_gradient(&state, &hinges, &mat);
    let max_force = grad.iter().map(|g| g.norm()).fold(0.0, f64::max);
    assert!(max_force < 1e-6, "el estado rígido no es equilibrio: {max_force}");
}

#[test]
fn rigid_limit_reproduces_bar_hinge_solve() {
    // Plegando desde el plano con constraints DUROS (compliance = 0), el
    // equilibrio cuasi-estático es congruente con la configuración de bar_hinge.
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let frame = traj.frames.last().unwrap();
    let hinges = hinges_driven_to_frame(&cp, &frame.positions);

    let qs = quasi_static_solve(&cp, &hinges, &QuasiStaticParams::default()).unwrap();
    let dev = max_pairwise_distance_diff(&qs.positions, &frame.positions);
    assert!(dev < 1e-3, "el límite rígido no reproduce bar_hinge: {dev}");
}

#[test]
fn quasi_static_fold_stays_developable() {
    // El estado plegado por el solver cuasi-estático es isométrico: su defecto
    // angular es ~0 (conecta el certificado de 8.3 con el pliegue de 8.4).
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let frame = traj.frames.last().unwrap();
    let hinges = hinges_driven_to_frame(&cp, &frame.positions);

    let qs = quasi_static_solve(&cp, &hinges, &QuasiStaticParams::default()).unwrap();
    let defect = max_interior_angular_defect(&qs.positions, &cp);
    assert!(defect < 1e-6, "el pliegue cuasi-estático se estiró: {defect}");
}

// =========================================================================
// 8.6 — Respuesta de contacto y arrastre protegido por CCD
// =========================================================================

use engine::ccd::{collision_mesh, point_triangle_gap, CcdParams};
use engine::collision::{moller_intersect, IntersectResult};
use engine::cp::CreasePattern as Cp;
use engine::physics::{advance_with_ccd, drag_vertex, StepOutcome};

/// CP mínimo de dos triángulos independientes (papeles separados).
fn two_triangle_cp() -> Cp {
    let vtx = || Vertex {
        position: Point2::new(0.0, 0.0),
        is_boundary: true,
    };
    Cp {
        vertices: (0..6).map(|_| vtx()).collect(),
        creases: vec![],
        faces: vec![
            Face {
                vertices: vec![0, 1, 2],
            },
            Face {
                vertices: vec![3, 4, 5],
            },
        ],
    }
}

fn two_triangle_positions(b_z: f64) -> Vec<Point3<f64>> {
    vec![
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(2.0, 0.0, 0.0),
        Point3::new(0.0, 2.0, 0.0),
        Point3::new(0.2, 0.2, b_z),
        Point3::new(1.2, 0.2, b_z),
        Point3::new(0.2, 1.2, b_z),
    ]
}

fn state_with(positions: Vec<Point3<f64>>) -> PhysicsState {
    let n = positions.len();
    PhysicsState {
        positions,
        velocities: vec![Vector3::zeros(); n],
        masses: vec![1.0; n],
        bars: vec![],
    }
}

fn tri(pos: &[Point3<f64>], idx: [usize; 3]) -> [Point3<f64>; 3] {
    [pos[idx[0]], pos[idx[1]], pos[idx[2]]]
}

#[test]
fn ccd_protected_step_never_leaves_penetration() {
    // El paso propuesto dejaría B coplanar y solapando A (penetración). El paso
    // protegido se detiene antes: el estado final NO penetra.
    let cp = two_triangle_cp();
    let mesh = collision_mesh(&cp);
    let mut state = state_with(two_triangle_positions(1.0));
    let proposed = two_triangle_positions(0.0);

    assert_eq!(
        moller_intersect(&tri(&proposed, [0, 1, 2]), &tri(&proposed, [3, 4, 5]), 1e-9),
        IntersectResult::Penetrating
    );

    let outcome = advance_with_ccd(&mut state, &mesh, &proposed, &CcdParams::default(), 0.9);
    assert!(matches!(outcome, StepOutcome::Partial { .. }));
    assert_ne!(
        moller_intersect(
            &tri(&state.positions, [0, 1, 2]),
            &tri(&state.positions, [3, 4, 5]),
            1e-9
        ),
        IntersectResult::Penetrating,
        "el paso protegido dejó penetración"
    );
}

#[test]
fn infeasible_step_leaves_geometry_intact() {
    // Sin presupuesto para garantizar seguridad → Rejected y geometría INTACTA.
    let cp = two_triangle_cp();
    let mesh = collision_mesh(&cp);
    let mut state = state_with(two_triangle_positions(1.0));
    let before = state.positions.clone();
    let proposed = two_triangle_positions(-1.0); // tunneling

    let params = CcdParams {
        contact_gap: 1e-3,
        max_iterations: 1,
    };
    let outcome = advance_with_ccd(&mut state, &mesh, &proposed, &params, 0.9);
    assert_eq!(outcome, StepOutcome::Rejected);
    assert_eq!(state.positions, before, "la geometría debía quedar intacta");
}

#[test]
fn blocked_drag_reports_residual_and_stays_above_obstacle() {
    // Arrastrar un vértice de B hacia un objetivo AL OTRO LADO de A: la CCD lo
    // frena antes de atravesar; queda por encima del plano y el residual > 0.
    let cp = two_triangle_cp();
    let mesh = collision_mesh(&cp);
    let mut state = state_with(two_triangle_positions(1.0));

    let target = Point3::new(0.2, 0.2, -1.0);
    let res = drag_vertex(&mut state, &mesh, 3, target, &CcdParams::default(), 0.9);
    assert!(matches!(res.outcome, StepOutcome::Partial { .. }));
    assert!(res.residual > 0.0, "residual debería reflejar el bloqueo");
    assert!(
        state.positions[3].z > 0.0,
        "el vértice cruzó el obstáculo: z={}",
        state.positions[3].z
    );
    // Y no penetró la cara A (distancia positiva).
    assert!(
        point_triangle_gap(
            &state.positions[3],
            &state.positions[0],
            &state.positions[1],
            &state.positions[2]
        ) > 0.0
    );
}

#[test]
fn unobstructed_drag_reaches_target() {
    // Objetivo con trayecto libre (alejándose de A): el vértice lo alcanza.
    let cp = two_triangle_cp();
    let mesh = collision_mesh(&cp);
    let mut state = state_with(two_triangle_positions(1.0));

    let target = Point3::new(0.2, 0.2, 1.5);
    let res = drag_vertex(&mut state, &mesh, 3, target, &CcdParams::default(), 0.9);
    assert_eq!(res.outcome, StepOutcome::Full);
    assert!(res.residual < 1e-9);
}

// =========================================================================
// 8.7 parte 1 — Sesión de simulación pura (bucle headless)
// =========================================================================

use engine::physics::PhysicsSession;

#[test]
fn session_at_rest_stays_at_rest() {
    // Desde el reposo plano, el bucle no inyecta movimiento: tras muchos pasos
    // las posiciones no cambian (constraints satisfechos, CCD siempre Safe).
    let cp = square_split_diagonal();
    let mut session =
        PhysicsSession::from_pattern(&cp, &PhysicsParams::default(), Material::default()).unwrap();
    let initial = session.state.positions.clone();
    for _ in 0..50 {
        session.step();
    }
    let max_disp = initial
        .iter()
        .zip(session.positions())
        .map(|(a, b)| (a - b).norm())
        .fold(0.0, f64::max);
    assert!(max_disp < 1e-9, "el reposo derivó: {max_disp}");
}

#[test]
fn session_loop_is_stable() {
    // Liberada desde una perturbación, la energía mecánica del bucle permanece
    // acotada por la inicial (no hay inyección) y todo se mantiene finito.
    let cp = square_split_diagonal();
    let mut session =
        PhysicsSession::from_pattern(&cp, &PhysicsParams::default(), Material::default()).unwrap();
    session.state.positions[1].coords[2] = 0.3;
    let e0 = kinetic_energy(&session.state)
        + elastic_energy(&session.state, &session.hinges, &session.material);

    let mut max_e = e0;
    for _ in 0..200 {
        session.step();
        let e = kinetic_energy(&session.state)
            + elastic_energy(&session.state, &session.hinges, &session.material);
        assert!(e.is_finite(), "energía no finita");
        assert!(session.positions().iter().all(|p| p.coords.iter().all(|c| c.is_finite())));
        max_e = max_e.max(e);
    }
    assert!(max_e <= e0 * (1.0 + 1e-3), "la energía del bucle creció: {max_e} > {e0}");
}

// =========================================================================
// 8.9 — Plegado por física de patrones no rígidos
// =========================================================================

use engine::physics::fold_by_physics;

/// GARANTIZA (el ORÁCULO del mapeo de signo): sobre un patrón que SÍ es
/// rígidamente plegable, plegar por física llega a la MISMA forma que el solver
/// rígido. Es lo que certifica que el convenio valle+/montaña− del CP se traduce
/// correctamente al signo del ángulo diédrico — con los flaps mal orientados,
/// unos pliegues irían al revés que otros y las formas no coincidirían.
#[test]
fn physics_folding_agrees_with_the_rigid_solver() {
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let rigid = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let target = rigid.frames.last().unwrap();

    let folded = fold_by_physics(&cp, &QuasiStaticParams::default()).unwrap();
    let dev = max_pairwise_distance_diff(&folded.positions, &target.positions);
    assert!(dev < 1e-2, "la fisica no reproduce el plegado rigido: {dev}");
}

/// GARANTIZA: la física ACTÚA sobre patrones que el solver RÍGIDO rechaza — el
/// caso que motiva esta subfase. El vértice de grado 8 (X + cruz, ocho sectores
/// de 45°) no tiene trayectoria 1-GDL, y aun así el papel sale del plano y el
/// resultado es finito.
///
/// Y GARANTIZA ALGO MÁS IMPORTANTE: que la física NO MIENTE. Este vértice es
/// 4M/4V, viola Maekawa y por tanto NO pliega plano; el solver lo delata
/// distorsionando la métrica (defecto angular grande) en vez de fabricar un
/// plegado inventado. La honestidad es el contrato: si el patrón no pliega, se
/// ve que no pliega.
#[test]
fn physics_acts_where_the_rigid_solver_refuses_and_does_not_fake_it() {
    let cp = eight_fold_vertex();
    // El solver rígido NO certifica este vértice como 1-GDL, que es lo que la
    // física viene a cubrir. Antes esto se comprobaba con `is_err()`, porque el
    // solver se negaba a plegar nada multi-GDL; desde que sabe conducirlos
    // devuelve un recorrido y dice cuántos grados tiene. Lo que importa aquí
    // sigue siendo lo mismo: que NO sea uno.
    let dof = bar_hinge_solve(&cp, &BarHingeConfig::default())
        .map(|t| t.dof)
        .unwrap_or(0);
    assert_ne!(dof, 1, "el vertice de grado 8 NO debe certificar 1-GDL");
    let folded = fold_by_physics(&cp, &QuasiStaticParams::default()).unwrap();
    assert!(
        folded.positions.iter().all(|p| p.coords.iter().all(|c| c.is_finite())),
        "el resultado debe ser finito"
    );
    let out_of_plane = folded.positions.iter().map(|p| p.z.abs()).fold(0.0, f64::max);
    assert!(out_of_plane > 1e-3, "el papel deberia salir del plano: {out_of_plane}");
    // 4M/4V viola Maekawa: no hay plegado plano posible y la distorsión lo
    // evidencia. Si algún día esto bajara a ~0, sería señal de que el solver está
    // inventando un plegado — no de que haya mejorado.
    let defect = max_interior_angular_defect(&folded.positions, &cp);
    assert!(defect > 0.1, "una asignacion imposible DEBE notarse: {defect}");
}

/// Vértice de grado 8: cuadrado con las dos diagonales (montaña) y la cruz
/// central (valle) — el patrón que un usuario dibuja en dos gestos y que el
/// solver rígido rechaza por multi-GDL.
fn eight_fold_vertex() -> CreasePattern {
    use engine::planar::{planarize, Segment};
    let s = 2.0;
    planarize(
        s,
        &[
            Segment::mountain((0.0, 0.0), (s, s)),
            Segment::mountain((s, 0.0), (0.0, s)),
            Segment::valley((0.0, s / 2.0), (s, s / 2.0)),
            Segment::valley((s / 2.0, 0.0), (s / 2.0, s)),
        ],
    )
    .expect("el patron de grado 8 planariza")
}

/// GARANTIZA: la sesión de plegado arranca PLANA y se dobla con el tiempo — el
/// papel se ve doblarse en vez de aparecer ya doblado. Antes saltaba al estado
/// final y lo que se percibía como «animación» era solo el asentamiento.
#[test]
fn a_folding_session_starts_flat_and_folds_over_time() {
    use engine::physics::PhysicsSession;
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let mut session = PhysicsSession::folded_from_pattern(
        &cp,
        &PhysicsParams::default(),
        Material::default(),
    )
    .unwrap();
    assert_eq!(session.fold_progress, 0.0, "arranca sin plegar");
    assert!(!session.is_animating(), "y en MANUAL: no se pliega sola");
    let flat = session.positions().iter().map(|p| p.z.abs()).fold(0.0, f64::max);
    assert!(flat < 0.05, "arranca practicamente plano: {flat}");

    // La animación se PIDE (el botón Plegar); no viene de serie.
    //
    // Se mide el MÁXIMO alcanzado durante el recorrido, no el valor al final del
    // bucle: desde que la animación va en CICLO, tras 200 pasos el progreso ya
    // puede estar de vuelta, y comprobar el valor final haría fallar al test por
    // haber mirado tarde. Lo que este test afirma —y sigue siendo cierto— es que
    // el papel SE DOBLA con el tiempo en vez de aparecer ya doblado.
    // Los pasos son 8× los de antes a propósito: desde que el objetivo avanza
    // una vez cada `RELAX_PER_ADVANCE` pasos —y los demás RELAJAN, que es lo que
    // quita la turbulencia—, un paso ya no equivale a un avance. El ritmo en
    // TIEMPO REAL no ha cambiado (el visor da ocho pasos por frame); lo que
    // cambia es la relación entre pasos y recorrido, y este test cuenta pasos.
    session.set_animating(true);
    let (mut max_progress, mut folded) = (0.0_f64, 0.0_f64);
    for _ in 0..1600 {
        session.step();
        max_progress = max_progress.max(session.fold_progress);
        folded = folded.max(session.positions().iter().map(|p| p.z.abs()).fold(0.0, f64::max));
    }
    assert!(max_progress > 0.5, "el plegado avanza: llego a {max_progress}");
    assert!(folded > flat * 2.0, "el papel se dobla con el tiempo: {flat} -> {folded}");
}

/// GARANTIZA: un panel cuadrilátero RESISTE la cizalla. La deformación en rombo
/// conserva las CUATRO longitudes del perímetro, así que sin diagonal la energía
/// sería exactamente cero y nada se opondría — el papel se desmoronaría de lado
/// como una caja de cartón sin fondo. Con la diagonal de la triangulación como
/// barra, la deformación cuesta energía.
#[test]
fn a_quad_panel_resists_shear() {
    let cp = unit_square();
    let state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
    // El perímetro son 4 aristas; la diagonal del abanico hace la quinta.
    assert_eq!(state.bars.len(), 5, "perimetro + diagonal de triangulacion");
    assert!(
        state.bars.iter().any(|b| (b.i, b.j) == (0, 2)),
        "la diagonal debe existir como barra"
    );

    // Rombo: cada lado sigue midiendo 1, pero las diagonales cambian.
    let (c, s) = (0.6_f64, 0.8_f64); // c² + s² = 1
    let mut sheared = state.clone();
    sheared.positions[2] = Point3::new(1.0 + c, s, 0.0);
    sheared.positions[3] = Point3::new(c, s, 0.0);
    for b in &state.bars {
        let len = (sheared.positions[b.j] - sheared.positions[b.i]).norm();
        if (b.i, b.j) != (0, 2) {
            assert_relative_eq!(len, b.rest_length, epsilon = 1e-12);
        }
    }

    let mat = Material::default();
    let energy = elastic_energy(&sheared, &[], &mat);
    assert!(energy > 1e-6, "la cizalla DEBE costar energia: {energy}");
}

/// GARANTIZA: la animación RECORRE EL PLEGADO EN BUCLE — llega al tope y
/// vuelve— y la simulación se DETIENE en cuanto se para la animación.
///
/// Las dos mitades importan y por eso van juntas. El bucle es lo que hace legible
/// un plegado: verlo una vez y quedarse en la foto final obliga a rebobinar a
/// mano para volver a mirarlo. Y la terminación es la garantía de que el modelo
/// no tiembla bajo el cursor ni quema CPU cuando lo único que queda es girarlo.
///
/// Este test sustituye a `a_finished_fold_settles_and_stops`, que fijaba que la
/// animación acababa en `fold_progress == 1.0` y se asentaba. Eso era correcto
/// mientras la animación era una pasada única; con el ciclo dejó de serlo, y el
/// test cambia a conciencia en vez de relajarse.
#[test]
fn the_animation_loops_back_and_forth_and_stops_when_asked() {
    use engine::physics::PhysicsSession;
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let mut session =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    session.set_animating(true);
    assert!(!session.is_settled(), "animando: nunca asentada, el ciclo no termina");

    // Va: el progreso sube hasta el tope.
    let mut llego_al_tope = false;
    for _ in 0..8000 {
        session.step();
        if session.fold_progress >= 1.0 {
            llego_al_tope = true;
            break;
        }
    }
    assert!(llego_al_tope, "el plegado debe llegar a 1.0; quedo en {}", session.fold_progress);
    assert!(!session.is_settled(), "en el tope NO se para: da la vuelta");

    // Y VUELVE: sin tocar nada, el progreso baja.
    let mut bajo = false;
    for _ in 0..8000 {
        session.step();
        if session.fold_progress < 0.5 {
            bajo = true;
            break;
        }
    }
    assert!(bajo, "la animacion debe DESPLEGAR de vuelta; quedo en {}", session.fold_progress);

    // Parar la deja donde esté y la simulación termina: sin esto, el bucle
    // infinito de la animación se llevaría por delante la garantía de que el
    // papel se queda quieto para inspeccionarlo.
    let donde = session.fold_progress;
    session.set_animating(false);
    let mut pasos = 0;
    while !session.is_settled() && pasos < 10_000 {
        session.step();
        pasos += 1;
    }
    assert!(session.is_settled(), "parada la animacion, la simulacion DEBE asentarse");
    assert_eq!(session.fold_progress, donde, "parar no rebobina: se queda donde estaba");
}

/// GARANTIZA que el mando de plegado FUNCIONA TAL Y COMO LO USA EL VISOR: no
/// basta con que la simulación sepa plegar, tiene que hacerlo a través del
/// mismo bucle que corre por frame.
///
/// # El bug que este test habría cazado
///
/// `sync_physics_mesh` pregunta `is_settled()` ANTES de cada paso y corta si es
/// cierto. `is_settled()` decidía por la VELOCIDAD, y una sesión recién creada
/// —o recién cambiada de objetivo— tiene las velocidades a cero porque el papel
/// aún no ha empezado a moverse. Resultado: el visor no daba NI UN PASO y mover
/// el mando no hacía absolutamente nada. La animación sí funcionaba, pero por
/// accidente: `is_animating()` sale antes de llegar a ese criterio.
///
/// Los tests que había plegaban dando pasos a pelo, así que ninguno pasaba por
/// el bucle real y el fallo era invisible para la suite. Por eso este replica
/// `sync_physics_mesh` en vez de llamar a `step` directamente.
#[test]
fn the_fold_control_works_through_the_viewers_own_loop() {
    use engine::physics::{dihedral_angle, HingeKind, PhysicsSession};
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    let folds: Vec<(usize, usize, usize, usize)> = s
        .hinges
        .iter()
        .filter(|h| h.kind == HingeKind::Fold)
        .map(|h| (h.i, h.j, h.flap_a, h.flap_b))
        .collect();

    // UN FRAME del visor, exactamente como lo hace `sync_physics_mesh`.
    let frame = |s: &mut PhysicsSession| {
        for _ in 0..8 {
            if s.is_settled() {
                break;
            }
            s.step();
        }
    };
    let plegado = |s: &PhysicsSession| -> f64 {
        folds
            .iter()
            .map(|&(i, j, a, b)| dihedral_angle(s.positions(), i, j, a, b).abs())
            .sum()
    };

    // El recorrido va en pasos, como cuando se ARRASTRA el mando: cada posición
    // intermedia repone el presupuesto de relajación y el papel la sigue. Un
    // salto seco de 1.0 a 0.0 le da al papel un solo presupuesto para deshacer
    // el plegado entero, y no siempre le llega — eso es una propiedad del
    // control, no un fallo, y por eso el test usa el gesto real.
    let inicial = plegado(&s);
    for k in 1..=10 {
        s.set_fold_progress(k as f64 / 10.0);
        for _ in 0..12 {
            frame(&mut s);
        }
    }
    let plegado_arriba = plegado(&s);
    assert!(
        plegado_arriba > inicial + 1.0,
        "subir el mando NO plegó el papel: {inicial:.3} -> {plegado_arriba:.3} rad. Si esto \
         falla, el visor no está integrando (mira `is_settled`)."
    );

    // ...y bajarlo lo DESPLIEGA. Esta mitad es la que se quedaba atascada
    // cuando el papel se aplastaba contra sí mismo y la CCD lo congelaba.
    for k in (0..10).rev() {
        s.set_fold_progress(k as f64 / 10.0);
        for _ in 0..12 {
            frame(&mut s);
        }
    }
    let plegado_abajo = plegado(&s);
    assert!(
        plegado_abajo < plegado_arriba * 0.6,
        "bajar el mando NO desplegó el papel: se quedó en {plegado_abajo:.3} rad viniendo de \
         {plegado_arriba:.3}. Suele significar que el papel se aplastó y la CCD lo atrapó \
         (mira MAX_FOLD_ANGLE)."
    );
}

/// GARANTIZA que el papel SIGUE AL INDICADOR: cada pliegue se dobla en el
/// sentido que dice su asignación, y pedir MÁS plegado nunca despliega el papel.
///
/// # Las dos cosas que se miden, y por qué esas
///
/// **El sentido.** Montaña hacia fuera, valle hacia dentro. Es lo único que el
/// usuario declara al dibujar, así que es lo único que el plegado tiene que
/// respetar. Con el objetivo anterior (±π/2 bilateral) dos de los cuatro
/// pliegues del Miura arrancaban en el sentido CONTRARIO.
///
/// **La monotonía global.** Subir el indicador no puede desplegar el papel. Con
/// ±π/2 el Miura pasaba de 4.57 a 3.59 radianes de plegado total al ir de 0.8 a
/// 1.0: el papel se abría al pedirle que se cerrara, porque los pliegues que la
/// geometría lleva más allá de 90° eran tirados de vuelta.
///
/// No se exige monotonía pliegue a pliegue: un pliegue puede ceder para que otro
/// avance, y eso es papel comportándose como papel. Lo que no puede es que el
/// conjunto retroceda.
#[test]
fn the_paper_follows_the_indicator_in_the_right_direction() {
    use engine::physics::{dihedral_angle, HingeKind, PhysicsSession};
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    let folds: Vec<(usize, usize, usize, usize, f64)> = s
        .hinges
        .iter()
        .filter(|h| h.kind == HingeKind::Fold)
        .map(|h| (h.i, h.j, h.flap_a, h.flap_b, h.target_angle))
        .collect();
    assert!(!folds.is_empty(), "el fixture debe tener pliegues");

    let mut recorrido: Vec<f64> = Vec::new();
    for k in 1..=10 {
        s.set_fold_progress(k as f64 / 10.0);
        for _ in 0..120 {
            s.step();
        }
        let mut total = 0.0;
        for &(i, j, a, b, objetivo) in &folds {
            let theta = dihedral_angle(s.positions(), i, j, a, b);
            total += theta.abs();
            // La tolerancia es de 0.05 rad (~3°) y no 1e-6: un pliegue con esa
            // apertura está ESENCIALMENTE PLANO, y de un pliegue plano el signo
            // no dice nada — es ruido del arranque, cuando el papel todavía no
            // ha decidido hacia dónde doblar. Pedir el signo exacto ahí es
            // pedirle sentido a un número que no lo tiene.
            assert!(
                theta.abs() < 0.05 || theta.signum() == objetivo.signum(),
                "con el indicador a {:.1} un pliegue va al REVES: {theta:+.4} rad cuando su \
                 asignacion pide {}",
                k as f64 / 10.0,
                if objetivo < 0.0 { "montaña (-)" } else { "valle (+)" }
            );
        }
        recorrido.push(total);
    }

    let maximo = recorrido.iter().copied().fold(0.0_f64, f64::max);
    let final_ = *recorrido.last().unwrap();
    assert!(final_ > 1.0, "el papel debe acabar plegado de verdad: {final_:.3} rad");
    // EL criterio que separa las dos variantes: con el indicador al máximo el
    // papel tiene que estar en su plegado máximo, no de vuelta. Con el objetivo
    // anterior (±π/2) el Miura terminaba en 3.59 habiendo pasado por 4.57 — un
    // 78 % del máximo, o sea el papel abriéndose al pedirle que se cerrara.
    assert!(
        final_ >= maximo * 0.95,
        "el papel se DESPLIEGA al final del recorrido: acaba en {final_:.3} rad habiendo \
         llegado a {maximo:.3}. El plegado debe seguir al indicador, no desandarlo. \
         Recorrido completo: {recorrido:?}"
    );
    // Y ninguna caída intermedia brusca: el papel puede reacomodarse cediendo un
    // poco, no dar marcha atrás.
    for par in recorrido.windows(2) {
        assert!(
            par[1] > par[0] * 0.75,
            "caida brusca en el recorrido: {:.3} -> {:.3} rad. Completo: {recorrido:?}",
            par[0],
            par[1]
        );
    }
}

/// Energía cinética total: lo que el papel arrastra encima.
fn kinetic(s: &engine::physics::PhysicsSession) -> f64 {
    s.state
        .velocities
        .iter()
        .zip(&s.state.masses)
        .map(|(v, m)| 0.5 * m * v.norm_squared())
        .sum()
}

/// GARANTIZA que la animación NO produce TURBULENCIA.
///
/// # Por qué el umbral es CERO y no un margen
///
/// Este test comparaba antes la energía cinética de la animación contra la del
/// mismo recorrido hecho a mano, y pedía que estuviera en el mismo orden de
/// magnitud. Ese era el test correcto mientras animar significaba SIMULAR
/// persiguiendo un objetivo móvil: la turbulencia era energía que el papel
/// acumulaba por no llegar nunca a la forma que le pedían.
///
/// Con la trayectoria precalculada eso ya no ocurre, y no por grados: **animar
/// dejó de ser simular**. Cada fotograma es una forma leída de un recorrido que
/// ya está resuelto, así que no hay velocidades que acumular. La garantía se
/// vuelve exacta, y por eso se comprueba exacta — un umbral con margen aquí
/// dejaría pasar precisamente el regreso a la simulación en vivo, que es lo que
/// no debe volver.
#[test]
fn the_animation_carries_no_kinetic_energy_at_all() {
    use engine::physics::PhysicsSession;
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let mut animada =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    animada.set_animating(true);
    for _ in 0..2000 {
        animada.step();
        assert_eq!(
            kinetic(&animada),
            0.0,
            "TURBULENCIA: el papel arrastra energia cinetica en el progreso {}. \
             Animar debe LEER la trayectoria, no simular en vivo.",
            animada.fold_progress
        );
        if animada.fold_progress >= 1.0 {
            break;
        }
    }
    assert!(
        animada.fold_progress >= 1.0,
        "la animacion debe completar el recorrido; quedo en {}",
        animada.fold_progress
    );
}

/// GARANTIZA que el camino SIN trayectoria —el que sigue simulando en vivo— no
/// se queda sin su protección contra la turbulencia.
///
/// Ese camino no está muerto: es el de una sesión montada a mano y el que usa
/// [`PhysicsSession::precompute_trajectory`] por dentro para CALCULAR la
/// trayectoria. Si `RELAX_PER_ADVANCE` bajara a uno, el objetivo se movería más
/// deprisa de lo que el papel puede seguir y la turbulencia volvería — ahora
/// horneada en la trayectoria, que es peor, porque ya no se vería como temblor
/// sino como un recorrido feo e imposible de rastrear.
///
/// El umbral se compara contra el MISMO recorrido hecho a mano, que es el caso
/// donde el papel se ve quieto.
#[test]
fn simulating_without_a_trajectory_still_relaxes_between_advances() {
    use engine::physics::PhysicsSession;
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let desnuda = || {
        let mut s =
            PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
                .unwrap();
        s.trajectory = None;
        s
    };

    // Referencia: el mismo recorrido A MANO, que es como se ve bien.
    let mut manual = desnuda();
    let mut pico_manual = 0.0_f64;
    for k in 1..=10 {
        manual.set_fold_progress(k as f64 / 10.0);
        for _ in 0..90 {
            manual.step();
            pico_manual = pico_manual.max(kinetic(&manual));
        }
    }

    let mut animada = desnuda();
    animada.set_animating(true);
    let mut pico_animado = 0.0_f64;
    for _ in 0..2000 {
        animada.step();
        pico_animado = pico_animado.max(kinetic(&animada));
        if animada.fold_progress >= 1.0 {
            break;
        }
    }

    assert!(
        animada.fold_progress >= 1.0,
        "la animacion debe completar el recorrido; quedo en {}",
        animada.fold_progress
    );
    assert!(
        pico_animado < pico_manual * 4.0,
        "TURBULENCIA: animando sin trayectoria el papel arrastra {pico_animado:.4e} de \
         energia cinetica, contra {pico_manual:.4e} haciendolo a mano. Si esto falla, el \
         objetivo se mueve mas deprisa de lo que el papel puede seguir (ver RELAX_PER_ADVANCE)."
    );
}

/// GARANTIZA: el plegado se puede conducir A MANO (la rueda) — fijar la fracción
/// detiene el avance automático, igual que un tick de rueda pausa la animación
/// del plegado rígido (4.3: el manual manda).
#[test]
fn manual_fold_progress_takes_over_the_animation() {
    use engine::physics::PhysicsSession;
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let mut session =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    session.set_fold_progress(0.5);
    assert_eq!(session.fold_progress, 0.5);
    session.step();
    assert_eq!(session.fold_progress, 0.5, "el avance automatico queda desactivado");
    session.set_fold_progress(2.0);
    assert_eq!(session.fold_progress, 1.0, "se acota a [0,1]");
}

/// GARANTIZA (terminación): con una asignación M/V IMPOSIBLE la simulación se
/// PARA igualmente. Un vértice 4M/4V viola Maekawa, así que ninguna forma
/// satisface esos ángulos y las restricciones se contradicen para siempre. Sin
/// una cota, eso se ve como una animación infinita que ignora el control — el
/// peor comportamiento posible en una herramienta. La cota convierte «no
/// converge» en un hecho consultable (`gave_up_relaxing`) en vez de un cuelgue.
#[test]
fn an_impossible_assignment_still_terminates() {
    use engine::physics::PhysicsSession;
    let cp = eight_fold_vertex(); // 4M/4V: no pliega plano
    let mut session =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    session.set_fold_progress(0.5);
    let mut steps = 0;
    while !session.is_settled() && steps < 10_000 {
        session.step();
        steps += 1;
    }
    assert!(session.is_settled(), "la simulacion DEBE parar aunque no converja");
    assert!(steps < 1_000, "y parar pronto, no tras miles de pasos: {steps}");
}

// ===========================================================================
// El MANDO como relación cinemática (la trayectoria precalculada)
// ===========================================================================
//
// Lo que un indicador de plegado promete es concreto: a cada posición le
// corresponde UNA forma. Súbelo y el papel se cierra; bájalo y deshace
// exactamente lo que hizo. Los tests de aquí abajo fijan esa promesa, y entre
// todos cubren el fallo que la motivó —«el papel se mueve de forma aleatoria»—,
// que no era ruido visual sino esto: la forma dependía del HISTORIAL y no de
// dónde estaba el mando.

/// Las formas de un recorrido del mando: una por paso, cada una con la posicion
/// de todos los vertices.
type Recorrido = Vec<Vec<Point3<f64>>>;

/// Recorre el mando de 0 a 1 y de vuelta a 0, guardando la forma en cada punto.
fn round_trip(cp: &CreasePattern, pasos: usize) -> (Recorrido, Recorrido) {
    use engine::physics::PhysicsSession;
    let mut s =
        PhysicsSession::folded_from_pattern(cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    // El bucle del visor, tal cual: pregunta si está asentada antes de cada paso.
    let avanza = |s: &mut PhysicsSession, p: f64| {
        s.set_fold_progress(p);
        for _ in 0..96 {
            if s.is_settled() {
                break;
            }
            s.step();
        }
        s.positions().to_vec()
    };
    let ida: Vec<_> = (0..=pasos)
        .map(|k| avanza(&mut s, k as f64 / pasos as f64))
        .collect();
    let mut vuelta: Vec<_> = (0..=pasos)
        .rev()
        .map(|k| avanza(&mut s, k as f64 / pasos as f64))
        .collect();
    vuelta.reverse();
    (ida, vuelta)
}

/// GARANTIZA que bajar el indicador deshace EXACTAMENTE lo que hizo subirlo.
///
/// # Por qué la igualdad es exacta y no aproximada
///
/// Porque la forma se LEE de un recorrido ya calculado: la ida y la vuelta no
/// son dos simulaciones que casualmente se parezcan, son los mismos fotogramas
/// recorridos en un sentido y en el otro. Si esto dejara de ser exacto es que
/// alguien volvió a simular en vivo bajo el mando, y entonces el papel vuelve a
/// depender de por dónde vino — que es el fallo entero.
///
/// # Lo que se medía ANTES de la trayectoria
///
/// Con la simulación en vivo, sobre el vértice suelto: bajando el mando el
/// plegado total SUBÍA en 7 de los 20 tramos, y al volver a 0 el papel se
/// quedaba con 1.71 rad — o sea, no volvía a plano.
#[test]
fn moving_the_indicator_down_undoes_exactly_what_moving_it_up_did() {
    for (nombre, json) in [
        ("vertice suelto", SINGLE_VERTEX_MIURA),
        ("miura 3x3", MIURA_3X3),
    ] {
        let cp = CreasePattern::from_json_str(json).unwrap();
        let (ida, vuelta) = round_trip(&cp, 20);
        for (k, (a, b)) in ida.iter().zip(&vuelta).enumerate() {
            let peor = a
                .iter()
                .zip(b)
                .map(|(p, q)| (p - q).norm())
                .fold(0.0, f64::max);
            assert_eq!(
                peor, 0.0,
                "{nombre}: en el punto {k}/20 del mando la forma de la VUELTA no es la de \
                 la IDA (difieren {peor:.3e}). El mando debe recorrer las mismas formas en \
                 los dos sentidos."
            );
        }
    }
}

/// GARANTIZA que el papel vuelve a PLANO cuando el indicador vuelve a cero.
///
/// Es la mitad de la promesa que más se nota cuando falta: un papel que se queda
/// medio doblado al abrir el mando del todo está diciéndole al usuario que
/// perdió su trabajo.
#[test]
fn the_paper_comes_back_flat_when_the_indicator_returns_to_zero() {
    use engine::physics::{dihedral_angle, HingeKind, PhysicsSession};
    for (nombre, json) in [
        ("vertice suelto", SINGLE_VERTEX_MIURA),
        ("miura 3x3", MIURA_3X3),
    ] {
        let cp = CreasePattern::from_json_str(json).unwrap();
        let mut s =
            PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
                .unwrap();
        for k in (0..=20).rev().chain(0..=20).chain((0..=20).rev()) {
            s.set_fold_progress(k as f64 / 20.0);
            for _ in 0..96 {
                if s.is_settled() {
                    break;
                }
                s.step();
            }
        }
        let plegado: f64 = s
            .hinges
            .iter()
            .filter(|h| h.kind == HingeKind::Fold)
            .map(|h| dihedral_angle(s.positions(), h.i, h.j, h.flap_a, h.flap_b).abs())
            .sum();
        // 0.1 rad repartidos entre TODOS los pliegues: el papel de la simulación
        // tiene barras blandas y no queda matemáticamente plano ni al principio.
        // Lo que se vigila es que no se quede DOBLADO, y 1.71 rad —lo que dejaba
        // el camino anterior— está diecisiete veces por encima de esto.
        assert!(
            plegado < 0.1,
            "{nombre}: con el indicador a cero el papel conserva {plegado:.3} rad de plegado"
        );
    }
}

/// GARANTIZA que la forma depende de DÓNDE está el mando, no de cómo se llegó.
///
/// El test anterior fija que la ida y la vuelta coinciden; este fija algo más
/// fuerte y más difícil de conseguir por casualidad: que **saltar** directamente
/// a una posición del mando dé la misma forma que llegar a ella arrastrando, o
/// dando un rodeo hasta el otro extremo y volviendo. Eso es lo que convierte el
/// indicador en un mando de verdad y no en un acelerador.
#[test]
fn the_shape_depends_only_on_where_the_indicator_is_not_on_how_it_got_there() {
    use engine::physics::PhysicsSession;
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let forma = |camino: &[f64]| -> Vec<Point3<f64>> {
        let mut s =
            PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
                .unwrap();
        for &p in camino {
            s.set_fold_progress(p);
            for _ in 0..96 {
                if s.is_settled() {
                    break;
                }
                s.step();
            }
        }
        s.positions().to_vec()
    };

    let salto = forma(&[0.6]);
    let arrastre = forma(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
    let rodeo = forma(&[1.0, 0.0, 1.0, 0.3, 0.6]);
    for (nombre, otra) in [("arrastrando", &arrastre), ("con rodeo", &rodeo)] {
        let peor = salto
            .iter()
            .zip(otra)
            .map(|(p, q)| (p - q).norm())
            .fold(0.0, f64::max);
        assert_eq!(
            peor, 0.0,
            "llegar al 0.6 {nombre} da una forma distinta que saltar ahi directamente \
             (difieren {peor:.3e}): el mando arrastra HISTORIAL, y no debe."
        );
    }
}

/// GARANTIZA que el recorrido precalculado respeta la ASIGNACIÓN del patrón: en
/// todo el camino, cada pliegue dobla en el sentido que el usuario le dibujó —
/// montaña hacia fuera, valle hacia dentro.
///
/// Es lo único que el usuario declara al dibujar, así que es lo único que el
/// plegado está obligado a respetar. Que la forma sea reversible no sirve de
/// nada si el recorrido reversible es el equivocado.
#[test]
fn the_precomputed_trajectory_folds_every_crease_the_way_it_was_drawn() {
    use engine::physics::{dihedral_angle, HingeKind, PhysicsSession};
    for (nombre, json) in [
        ("vertice suelto", SINGLE_VERTEX_MIURA),
        ("miura 3x3", MIURA_3X3),
    ] {
        let cp = CreasePattern::from_json_str(json).unwrap();
        let mut s =
            PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
                .unwrap();
        for k in 0..=40 {
            s.set_fold_progress(k as f64 / 40.0);
            for h in s.hinges.iter().filter(|h| h.kind == HingeKind::Fold) {
                let theta = dihedral_angle(s.positions(), h.i, h.j, h.flap_a, h.flap_b);
                // Por debajo de ~3° el pliegue está esencialmente plano y su
                // signo es ruido: ahí el papel aún no ha decidido hacia dónde
                // doblar, y exigirle sentido sería exigirle adivinar.
                if theta.abs() <= 0.05 {
                    continue;
                }
                assert_eq!(
                    theta.signum(),
                    h.target_angle.signum(),
                    "{nombre}: en el {}% del recorrido el pliegue ({},{}) dobla a {theta:+.3} \
                     cuando se dibujo hacia {:+.3}",
                    k * 100 / 40,
                    h.i,
                    h.j,
                    h.target_angle
                );
            }
        }
    }
}


/// GARANTIZA que el recorrido se termina de calcular SOLO, con el bucle del
/// visor, sin que nadie tenga que pedírselo.
///
/// El cálculo se reparte a trozos para no congelar la interfaz (ver
/// `PhysicsSession::begin_trajectory`), y repartir algo tiene un riesgo obvio:
/// que se quede a medias para siempre. Lo único que empuja el trabajo es que
/// `is_settled` diga que no está asentada; si alguien «optimiza» eso, el mando
/// se queda gobernando el trocito calculado al construir la sesión y el papel no
/// llega a plegarse nunca. Este test lo sujeta.
#[test]
fn the_trajectory_finishes_itself_through_the_viewers_own_loop() {
    use engine::physics::PhysicsSession;
    // Un patrón SIN trayectoria rígida, que es el que se construye a trozos: los
    // que sí la tienen la adoptan entera al construir la sesión y no tendrían
    // nada que terminar, con lo que este test pasaría sin comprobar nada.
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    assert!(
        !s.trajectory_is_ready(),
        "construir la sesion NO debe bloquear calculando el recorrido entero"
    );

    // El bucle del visor, tal cual: ocho pasos por frame y corta si esta asentada.
    let mut frames = 0;
    while !s.trajectory_is_ready() {
        for _ in 0..8 {
            if s.is_settled() {
                break;
            }
            s.step();
        }
        frames += 1;
        assert!(
            frames < 600,
            "el recorrido no se termina solo: lleva {frames} frames y va por {:.0}%",
            s.trajectory.as_ref().unwrap().completeness() * 100.0
        );
    }
    // 120 muestras a ocho por frame: quince frames, un cuarto de segundo.
    assert!(
        frames <= 20,
        "el recorrido deberia estar listo en ~15 frames, tardo {frames}"
    );
}

/// GARANTIZA que mientras el recorrido se calcula, el papel QUE SE VE obedece al
/// mando y no al constructor.
///
/// El constructor va por delante plegando el papel hasta el final; si compartiera
/// geometría con lo que se muestra, el usuario vería el papel salir corriendo
/// solo hacia la forma plegada durante el primer cuarto de segundo — que es,
/// literalmente, el fallo que todo esto viene a arreglar, reintroducido por la
/// puerta de atrás.
#[test]
fn while_the_trajectory_is_being_built_the_paper_still_obeys_the_indicator() {
    use engine::physics::{dihedral_angle, HingeKind, PhysicsSession};
    // SIN trayectoria rígida: si no, no hay construcción que observar.
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    let plegado = |s: &PhysicsSession| -> f64 {
        s.hinges
            .iter()
            .filter(|h| h.kind == HingeKind::Fold)
            .map(|h| dihedral_angle(s.positions(), h.i, h.j, h.flap_a, h.flap_b).abs())
            .sum()
    };
    // Con el mando a cero, el papel se QUEDA DONDE ESTA por mucho que por dentro
    // se este calculando el recorrido entero.
    //
    // Se compara contra su propio punto de partida y no contra cero: este
    // fixture no esta plano ni al principio —sus caras se solapan, y eso hace
    // que dos bisagras midan +-pi con el papel sin doblar—, asi que un umbral
    // absoluto no diria nada. Lo que se vigila es que NO SE MUEVA.
    s.set_fold_progress(0.0);
    let partida = plegado(&s);
    while !s.trajectory_is_ready() {
        s.step();
        let ahora = plegado(&s);
        assert!(
            (ahora - partida).abs() < 0.1,
            "con el mando a cero el papel ha pasado de {partida:.3} a {ahora:.3} rad de \
             plegado mientras se calculaba el recorrido: el constructor esta moviendo la \
             geometria VISIBLE"
        );
    }
}


/// GARANTIZA que con el indicador AL MÁXIMO el papel se pliega de verdad: sus
/// pliegues llegan a cerrarse, no se quedan a medias.
///
/// # Por qué esto necesita un test propio
///
/// Porque el empuje del plegado tiene un TOPE ([`MAX_FOLD_ANGLE`]) y ese tope
/// estuvo capado en `0.7π` durante un tiempo, con buena razón entonces y ninguna
/// después. El síntoma de haberlo capado no es un fallo ni un test rojo: es un
/// papel que se dobla bien, respeta el patrón, va y vuelve con el mando… y
/// sencillamente no acaba de cerrarse. Eso no lo caza ningún test de los otros,
/// y desde fuera parece un límite de la física en vez de un número.
///
/// # El umbral
///
/// El 90 % de π, y separa de sobra: con el tope actual el vértice suelto llega
/// al 98 % y el Miura 3×3 al 95 %, mientras que con el tope viejo de `0.7π` se
/// quedaban en el 85 % y el 80 %. No se pide el 100 % porque el constraint del
/// pliegue es BLANDO a propósito (`k_fold = 1` contra `k_stretch = 100`): quien
/// decide cuánto cede cada pliegue es la geometría, y forzar el 100 % exigiría
/// endurecerlo — medido, y eso rompe el papel en los patrones complejos.
#[test]
fn at_full_indicator_the_creases_actually_close() {
    use engine::physics::{dihedral_angle, HingeKind, PhysicsSession};
    use std::f64::consts::PI;
    for (nombre, json) in [
        ("vertice suelto", SINGLE_VERTEX_MIURA),
        ("miura 3x3", MIURA_3X3),
    ] {
        let cp = CreasePattern::from_json_str(json).unwrap();
        let mut s =
            PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
                .unwrap();
        s.precompute_trajectory(120);
        s.set_fold_progress(1.0);
        let mas_cerrado = s
            .hinges
            .iter()
            .filter(|h| h.kind == HingeKind::Fold)
            .map(|h| dihedral_angle(s.positions(), h.i, h.j, h.flap_a, h.flap_b).abs())
            .fold(0.0, f64::max);
        assert!(
            mas_cerrado > 0.9 * PI,
            "{nombre}: con el indicador al 100 % el pliegue mas cerrado se queda en \
             {:.0} % de pi. El papel no acaba de plegarse — mira MAX_FOLD_ANGLE.",
            100.0 * mas_cerrado / PI
        );
    }
}

/// GARANTIZA que plegar del todo no ROMPE el papel.
///
/// Es la otra mitad del test anterior, y va junta a propósito: subir el tope del
/// empuje sin vigilar esto sería comprar cierre a cambio de estirar el papel, que
/// no es plegar sino desgarrar. Lo medido dice que no hay tal compra —al soltar
/// el tope el estiramiento CAYÓ del 0.96 % al 0.03 %, porque llegar a la forma
/// plegada real cuesta menos energía que quedarse a medias— pero eso vale hoy;
/// mañana alguien sube `k_fold` buscando cerrar más y este test se lo dice.
#[test]
fn folding_all_the_way_does_not_stretch_the_paper() {
    use engine::physics::PhysicsSession;
    for (nombre, json) in [
        ("vertice suelto", SINGLE_VERTEX_MIURA),
        ("miura 3x3", MIURA_3X3),
    ] {
        let cp = CreasePattern::from_json_str(json).unwrap();
        let mut s =
            PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
                .unwrap();
        s.precompute_trajectory(120);
        s.set_fold_progress(1.0);
        let estira = s
            .state
            .bars
            .iter()
            .map(|b| {
                let l = (s.positions()[b.j] - s.positions()[b.i]).norm();
                (l - b.rest_length).abs() / b.rest_length
            })
            .fold(0.0, f64::max);
        assert!(
            estira < 0.02,
            "{nombre}: plegado del todo, alguna barra se estira un {:.2} % sobre su \
             reposo. El papel se dobla, no se estira.",
            estira * 100.0
        );
    }
}


/// El mismo CP con todas sus posiciones multiplicadas por `k`: el MISMO dibujo,
/// dibujado más grande o más pequeño.
fn scaled(cp: &CreasePattern, k: f64) -> CreasePattern {
    let mut out = cp.clone();
    for v in out.vertices.iter_mut() {
        v.position = Point2::new(v.position.x * k, v.position.y * k);
    }
    out
}

/// GARANTIZA que el mismo dibujo pliega IGUAL sea cual sea su tamaño.
///
/// # Por qué esto no se cumplía solo
///
/// Porque las constantes elásticas y el paso de tiempo son absolutos, y los dos
/// constraints del papel escalan con potencias DISTINTAS: el gradiente de una
/// barra es adimensional y el de un ángulo diedro tiene unidades de 1/longitud.
/// Al encoger el papel el pliegue se volvía relativamente mucho más rígido que
/// la barra y le ganaba a la isometría; al agrandarlo, tan blando que no
/// doblaba.
///
/// Medido antes de corregirlo, sobre un waterbomb 3×3 del editor: con la barra
/// media en 0.12 el papel se estiraba un **50.8 %**, y con la barra media en
/// 2.88 se quedaba en un **27 %** de cierre. Mismo patrón, misma topología, sólo
/// el tamaño. Y como el tamaño lo pone quien dibuja, ese fallo aparecía sin que
/// nadie hiciera nada raro.
///
/// # Qué se compara
///
/// La forma plegada, LLEVADA DE VUELTA a tamaño uno. Si la física es invariante
/// de escala, plegar el papel grande y encogerlo tiene que dar lo mismo que
/// encogerlo y plegarlo. La tolerancia es del 5 % de la barra media: no se pide
/// igualdad exacta porque el mallado de colisión y la siembra introducen ruido,
/// pero un 5 % está dos órdenes de magnitud por debajo del 50 % que había.
#[test]
fn the_same_drawing_folds_the_same_at_any_size() {
    use engine::physics::PhysicsSession;
    for (nombre, json) in [
        ("vertice suelto", SINGLE_VERTEX_MIURA),
        ("miura 3x3", MIURA_3X3),
    ] {
        let base = CreasePattern::from_json_str(json).unwrap();
        let forma = |k: f64| -> Vec<Point3<f64>> {
            let cp = scaled(&base, k);
            let mut s = PhysicsSession::folded_from_pattern(
                &cp,
                &PhysicsParams::default(),
                Material::default(),
            )
            .unwrap();
            s.precompute_trajectory(120);
            s.set_fold_progress(1.0);
            // De vuelta a tamaño uno para poder comparar.
            s.positions().iter().map(|p| *p / k).collect()
        };
        let referencia = forma(1.0);
        let escala: f64 = 1.0;
        for k in [0.2, 5.0] {
            let otra = forma(k);
            let peor = referencia
                .iter()
                .zip(&otra)
                .map(|(a, b)| (a - b).norm())
                .fold(0.0, f64::max);
            assert!(
                peor < 0.05 * escala,
                "{nombre}: dibujado {k}x mas grande, la forma plegada difiere en {peor:.3} \
                 al volver a tamaño uno. El mismo dibujo debe plegar igual a cualquier \
                 tamaño — mira Material::for_paper_of_size."
            );
        }
    }
}
