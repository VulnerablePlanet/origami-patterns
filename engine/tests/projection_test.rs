//! Contrato de tests de `project_to_valid_configuration` (precondición 2.0 de
//! la Fase 2, ver #3). La interacción del cliente (gizmo/drag) depende 100% de
//! que esta función esté validada, no al revés: ningún código de UI antes de
//! que estos tests pasen.

use engine::cp::CreasePattern;
use engine::fold_state::FoldState;
use engine::projection::{project_to_valid_configuration, DragRequest, ProjectionConfig};
use nalgebra::Vector3;

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

fn flat_state(cp: &CreasePattern) -> FoldState {
    FoldState {
        fold_angles: vec![0.0; cp.creases.len()],
    }
}

/// (1) Delta tangente a la trayectoria de plegado del Miura (1 GDL): el estado
/// proyectado avanza a lo largo de la trayectoria y el residuo de lazo queda
/// por debajo de 1e-9.
#[test]
#[ignore = "Fase 2.0: pendiente project_to_valid_configuration"]
fn tangent_drag_advances_along_fold_path() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    // TODO(Fase 2.0): partir de un frame intermedio de bar_hinge_solve y usar
    // como delta la velocidad del vértice interior a lo largo de la trayectoria.
    let drag = DragRequest {
        vertex: 4,
        desired_delta: Vector3::new(0.0, 0.0, 0.1),
    };
    let result =
        project_to_valid_configuration(&cp, &flat_state(&cp), &drag, &ProjectionConfig::default())
            .unwrap();
    assert!(result.loop_residual < 1e-9);
    assert!(result.achieved_ratio > 0.0);
}

/// (2) Delta ortogonal al subespacio factible (estirar barras en el plano):
/// achieved_ratio ≈ 0 y el estado no cambia. El vértice NUNCA se mueve
/// libremente en 3D.
#[test]
#[ignore = "Fase 2.0: pendiente project_to_valid_configuration"]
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

/// (3) Invariante (property test): para CUALQUIER delta aleatorio, el estado
/// devuelto satisface cierre de lazos y longitudes de barra.
#[test]
#[ignore = "Fase 2.0: pendiente project_to_valid_configuration"]
fn projected_state_always_satisfies_constraints() {
    // TODO(Fase 2.0): proptest sobre deltas aleatorios; verificar residuo de
    // lazo < tolerancia y conservación de longitudes en el estado devuelto.
}

/// (4) Cerca de autointersección: collision_warning presente y
/// achieved_ratio < 1 (frenado suave; nunca atravesar paneles silenciosamente).
#[test]
#[ignore = "Fase 2.0: pendiente project_to_valid_configuration"]
fn near_collision_produces_soft_braking() {
    // TODO(Fase 2.0): construir estado casi plegado del Miura donde dos paneles
    // se aproximan y verificar el frenado suave con collision_warning.
}

/// (5) Idempotencia: delta cero sobre un estado válido devuelve el mismo estado.
#[test]
#[ignore = "Fase 2.0: pendiente project_to_valid_configuration"]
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
