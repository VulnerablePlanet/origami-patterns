//! Contrato de tests de `project_to_valid_configuration` (precondición 2.0 de
//! la Fase 2, ver #3). La interacción del cliente (gizmo/drag) depende 100% de
//! que esta función esté validada, no al revés: ningún código de UI antes de
//! que estos tests pasen.

use engine::bar_hinge::{bar_hinge_solve, reconstruct_positions, BarHingeConfig};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::fold_state::FoldState;
use engine::projection::{
    loop_residual, project_to_valid_configuration, DragRequest, ProjectionConfig, ProjectionError,
};
use nalgebra::{Matrix3, Point2, Point3, Vector3};
use proptest::prelude::*;

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

fn flat_state(cp: &CreasePattern) -> FoldState {
    FoldState {
        fold_angles: vec![0.0; cp.creases.len()],
    }
}

/// Mejor movimiento rígido (Kabsch) que lleva `from` sobre `reference`. Se usa
/// SOLO en el test para medir el desplazamiento del vértice interior en el mismo
/// gauge que emplea el proyector (el vértice interior del Miura pertenece a todas
/// las caras y en el gauge crudo de la reconstrucción nunca se movería).
fn kabsch_align(from: &[Point3<f64>], reference: &[Point3<f64>]) -> Vec<Point3<f64>> {
    let n = from.len() as f64;
    let cf = from.iter().fold(Vector3::zeros(), |a, p| a + p.coords) / n;
    let cr = reference.iter().fold(Vector3::zeros(), |a, p| a + p.coords) / n;
    let mut h = Matrix3::zeros();
    for (f, r) in from.iter().zip(reference.iter()) {
        h += (f.coords - cf) * (r.coords - cr).transpose();
    }
    let svd = h.svd(true, true);
    let (u, v_t) = (svd.u.unwrap(), svd.v_t.unwrap());
    let mut d = Matrix3::identity();
    d[(2, 2)] = (v_t.transpose() * u.transpose()).determinant().signum();
    let r = v_t.transpose() * d * u.transpose();
    let t = cr - r * cf;
    from.iter().map(|p| Point3::from(r * p.coords + t)).collect()
}

/// (1) Delta tangente a la trayectoria de plegado del Miura (1 GDL): el estado
/// proyectado avanza a lo largo de la trayectoria y el residuo de lazo queda
/// por debajo de 1e-9.
#[test]
fn tangent_drag_advances_along_fold_path() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();

    // Se parte de un frame intermedio real de bar_hinge_solve y se toma como
    // delta la VELOCIDAD del vértice interior a lo largo de la trayectoria,
    // medida en el gauge de mejor ajuste (Kabsch) respecto al frame de partida.
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let k = 40usize;
    let start = FoldState {
        fold_angles: traj.frames[k].state.fold_angles.clone(),
    };
    let pos_k = &traj.frames[k].positions;
    let next_aligned = kabsch_align(&traj.frames[k + 1].positions, pos_k);
    let velocity = next_aligned[4] - pos_k[4]; // vértice interior = 4

    let drag = DragRequest {
        vertex: 4,
        desired_delta: velocity,
    };
    let result =
        project_to_valid_configuration(&cp, &start, &drag, &ProjectionConfig::default()).unwrap();

    // Avanza a lo largo de la trayectoria (delta factible) y cierra los lazos.
    assert!(result.loop_residual < 1e-9);
    assert!(result.achieved_ratio > 0.0);
    // Un delta genuinamente tangente se logra casi por completo.
    assert!(result.achieved_ratio > 0.9);
}

/// (2) Delta ortogonal al subespacio factible (estirar barras en el plano):
/// achieved_ratio ≈ 0 y el estado no cambia. El vértice NUNCA se mueve
/// libremente en 3D.
#[test]
fn orthogonal_drag_produces_no_motion() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let state = flat_state(&cp);
    let drag = DragRequest {
        vertex: 4,
        desired_delta: Vector3::new(1.0, 0.0, 0.0),
    };
    let result =
        project_to_valid_configuration(&cp, &state, &drag, &ProjectionConfig::default()).unwrap();
    assert!(result.achieved_ratio.abs() < 1e-6);
    for (a, b) in result.state.fold_angles.iter().zip(state.fold_angles.iter()) {
        assert!((a - b).abs() < 1e-9);
    }
}

// (3) Invariante (property test): para CUALQUIER delta aleatorio, el estado
// devuelto satisface cierre de lazos y longitudes de barra.
proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn projected_state_always_satisfies_constraints(
        dx in -2.0f64..2.0,
        dy in -2.0f64..2.0,
        dz in -2.0f64..2.0,
    ) {
        let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
        let config = ProjectionConfig::default();
        let drag = DragRequest {
            vertex: 4,
            desired_delta: Vector3::new(dx, dy, dz),
        };
        let result =
            project_to_valid_configuration(&cp, &flat_state(&cp), &drag, &config).unwrap();

        // (a) Cierre de lazos por debajo de la tolerancia en el estado devuelto.
        prop_assert!(
            result.loop_residual < config.loop_residual_tolerance,
            "residuo de lazo {:e} ≥ tolerancia",
            result.loop_residual
        );

        // (b) Conservación de longitudes de barra en el estado devuelto: se
        //     reconstruyen las posiciones 3D y se comparan con las de reposo.
        let positions = reconstruct_positions(&cp, &result.state.fold_angles);
        for crease in &cp.creases {
            let rest =
                (cp.vertices[crease.v1].position - cp.vertices[crease.v0].position).norm();
            let length = (positions[crease.v1] - positions[crease.v0]).norm();
            prop_assert!(
                ((length - rest) / rest).abs() < 1e-9,
                "longitud de barra no conservada: {length} vs {rest}"
            );
        }

        // (c) achieved_ratio siempre en [0, 1].
        prop_assert!((0.0..=1.0).contains(&result.achieved_ratio));
    }
}

/// Acordeón de 4 paneles (3 creases plegables, sin vértices interiores) usado
/// para el frenado por colisión: al plegarlo en tubo, los paneles 0 y 3 (que no
/// comparten vértices) se aproximan hasta el contacto.
fn accordion() -> CreasePattern {
    let mk = |x: f64, y: f64| Vertex {
        position: Point2::new(x, y),
        is_boundary: true,
    };
    let vertices = vec![
        mk(0.0, 0.0), mk(1.0, 0.0), mk(2.0, 0.0), mk(3.0, 0.0), mk(4.0, 0.0),
        mk(0.0, 1.0), mk(1.0, 1.0), mk(2.0, 1.0), mk(3.0, 1.0), mk(4.0, 1.0),
    ];
    use CreaseAssignment::*;
    let c = |v0, v1, assignment| Crease { v0, v1, assignment, target_fold_angle: 0.0 };
    let creases = vec![
        c(1, 6, Valley), c(2, 7, Valley), c(3, 8, Valley), // c0, c1, c2 (plegables)
        c(0, 1, Border), c(1, 2, Border), c(2, 3, Border), c(3, 4, Border),
        c(5, 6, Border), c(6, 7, Border), c(7, 8, Border), c(8, 9, Border),
        c(0, 5, Border), c(4, 9, Border),
    ];
    let faces = vec![
        Face { vertices: vec![0, 1, 6, 5] }, // P0
        Face { vertices: vec![1, 2, 7, 6] }, // P1
        Face { vertices: vec![2, 3, 8, 7] }, // P2
        Face { vertices: vec![3, 4, 9, 8] }, // P3
    ];
    CreasePattern { vertices, creases, faces }
}

/// (4) Cerca de autointersección: collision_warning presente y
/// achieved_ratio < 1 (frenado suave; nunca atravesar paneles silenciosamente).
#[test]
fn near_collision_produces_soft_braking() {
    let cp = accordion();

    // Estado de partida: acordeón curvado (cada crease a 1.4 rad). Los paneles 0
    // y 3 están a ~0.52 de distancia, muy por encima del margen de colisión.
    let mut angles = vec![0.0; cp.creases.len()];
    angles[0] = 1.4;
    angles[1] = 1.4;
    angles[2] = 1.4;
    let start = FoldState { fold_angles: angles };

    // Se arrastra el extremo libre (vértice 9) hacia el cierre del tubo, con
    // sobrepaso deliberado para forzar el contacto entre los paneles 0 y 3.
    let drag = DragRequest {
        vertex: 9,
        desired_delta: Vector3::new(0.5, 0.0, -0.9),
    };
    let config = ProjectionConfig::default();
    let result = project_to_valid_configuration(&cp, &start, &drag, &config).unwrap();

    // Frenado suave: hay advertencia de colisión y el avance es parcial.
    let warning = result
        .collision_warning
        .expect("debe frenar por colisión inminente y reportar la advertencia");
    assert_eq!(warning.faces, (0, 3));
    // Se detiene rozando el margen de colisión, sin atravesar los paneles.
    assert!(warning.distance >= config.collision_soft_margin - 1e-9);
    assert!(warning.distance <= config.collision_soft_margin + 1e-3);
    assert!(result.achieved_ratio < 1.0);
    assert!(result.achieved_ratio > 0.0);

    // El estado frenado sigue siendo válido: los paneles 0 y 3 no se atraviesan.
    let positions = reconstruct_positions(&cp, &result.state.fold_angles);
    for crease in &cp.creases {
        let rest = (cp.vertices[crease.v1].position - cp.vertices[crease.v0].position).norm();
        let length = (positions[crease.v1] - positions[crease.v0]).norm();
        assert!(((length - rest) / rest).abs() < 1e-9);
    }
}

/// (6) `loop_residual` certifica DIRECTAMENTE la validez de un estado: cada
/// frame real de la trayectoria de `bar_hinge_solve` (rígidamente plegable por
/// construcción) queda por debajo del gate 1e-9.
#[test]
fn loop_residual_below_gate_for_trajectory_frames() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let gate = ProjectionConfig::default().loop_residual_tolerance;
    for frame in &traj.frames {
        let state = FoldState {
            fold_angles: frame.state.fold_angles.clone(),
        };
        let r = loop_residual(&cp, &state);
        assert!(r <= gate, "frame válido con residuo {r:e} > gate {gate:e}");
    }
}

/// (7) `loop_residual` DELATA un estado que no cierra los lazos: mover un único
/// ángulo diédrico interior fuera de la trayectoria 1-GDL rompe la holonomía del
/// vértice de grado 4 y el residuo sube muy por encima del gate.
#[test]
fn loop_residual_flags_invalid_state() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let mut angles = traj.frames[30].state.fold_angles.clone();
    // Índice de la primera crease plegable: perturbarla sola saca al estado de la
    // variedad de cierre de lazos (los otros ángulos ya no la compensan).
    let fold_idx = cp
        .creases
        .iter()
        .position(|c| c.assignment.is_fold())
        .expect("el Miura tiene creases plegables");
    angles[fold_idx] += 0.3;
    let state = FoldState { fold_angles: angles };
    let r = loop_residual(&cp, &state);
    assert!(r > 1e-3, "estado inválido con residuo {r:e} demasiado bajo");
}

/// (8) Un CP sin vértices interiores no tiene restricciones de lazo: el residuo
/// es 0 para CUALQUIER configuración de ángulos (el acordeón es 1-GDL sin lazos).
#[test]
fn loop_residual_zero_without_interior_vertices() {
    let cp = accordion();
    let state = FoldState {
        fold_angles: vec![1.4, -0.7, 0.9, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    };
    assert_eq!(state.fold_angles.len(), cp.creases.len());
    assert_eq!(loop_residual(&cp, &state), 0.0);
}

/// (9) Coherencia con el gate interno del proyector: `loop_residual` es la MISMA
/// medida que decide `InvalidStartState`. Un estado aceptado como partida tiene
/// residuo ≤ tolerancia; uno rechazado reporta EXACTAMENTE ese residuo.
#[test]
fn loop_residual_agrees_with_projector_start_gate() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let config = ProjectionConfig::default();
    let probe = DragRequest {
        vertex: 4,
        desired_delta: Vector3::zeros(),
    };

    // Estado válido: aceptado como partida ⇒ residuo por debajo de la tolerancia.
    let valid = flat_state(&cp);
    assert!(loop_residual(&cp, &valid) <= config.loop_residual_tolerance);
    assert!(project_to_valid_configuration(&cp, &valid, &probe, &config).is_ok());

    // Estado inválido: el proyector lo rechaza y el residuo que reporta coincide
    // con el que devuelve la API pública.
    let mut angles = flat_state(&cp).fold_angles;
    let fold_idx = cp
        .creases
        .iter()
        .position(|c| c.assignment.is_fold())
        .unwrap();
    angles[fold_idx] = 0.5;
    let invalid = FoldState { fold_angles: angles };
    let residual = loop_residual(&cp, &invalid);
    assert!(residual > config.loop_residual_tolerance);
    match project_to_valid_configuration(&cp, &invalid, &probe, &config) {
        Err(ProjectionError::InvalidStartState { residual: reported }) => {
            assert!((reported - residual).abs() < 1e-15, "{reported:e} vs {residual:e}");
        }
        other => panic!("se esperaba InvalidStartState, se obtuvo {other:?}"),
    }
}

/// (5) Idempotencia: delta cero sobre un estado válido devuelve el mismo estado.
#[test]
fn zero_delta_is_identity() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let state = flat_state(&cp);
    let drag = DragRequest {
        vertex: 4,
        desired_delta: Vector3::zeros(),
    };
    let result =
        project_to_valid_configuration(&cp, &state, &drag, &ProjectionConfig::default()).unwrap();
    assert_eq!(result.state, state);
}
