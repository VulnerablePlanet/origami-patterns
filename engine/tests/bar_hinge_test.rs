//! Tests del solver barra-bisagra con cierre de lazos. Contrato de las
//! tareas 0.5 y 0.6 (#1). Invariantes duros: cierre de lazos = identidad y
//! conservación de longitudes de barra en TODOS los frames aceptados.

use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
use engine::cp::CreasePattern;

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

/// El Miura-ori es rígidamente plegable con exactamente 1 GDL: el solver
/// completa la trayectoria de plano a plegado y reporta dof == 1.
#[test]
#[ignore = "Fase 0 (0.5): pendiente bar_hinge_solve"]
fn miura_folds_rigidly_with_single_dof() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj =
        bar_hinge_solve(&cp, &BarHingeConfig::default()).expect("Miura es rígidamente plegable");
    assert_eq!(traj.dof, 1);
    assert!(traj.frames.len() >= 2);
}

/// Relación analítica del vértice grado 4 (Huffman): comparar los ángulos
/// diédricos de la trayectoria contra la fórmula cerrada, frame a frame,
/// con tolerancia 1e-6. Usa single_vertex_miura.json.
#[test]
#[ignore = "Fase 0 (0.6): pendiente bar_hinge_solve + derivación analítica"]
fn single_vertex_matches_analytic_relation() {
    // TODO(Fase 0): implementar la relación cerrada entre el ángulo diédrico
    // de las creases colineales y el de las creases en zigzag en función del
    // ángulo sectorial β, y comparar frame a frame. Refinar con esto los
    // target_fold_angle provisionales de las fixtures (ver docs/cp-format.md).
}

/// Invariante duro: producto de rotaciones alrededor de cada vértice interior
/// = identidad (residuo < 1e-9) en todos los frames aceptados.
#[test]
#[ignore = "Fase 0 (0.5): pendiente bar_hinge_solve"]
fn loop_closure_residual_is_identity_on_every_frame() {
    // TODO(Fase 0): reconstruir, por vértice interior y por frame, el producto
    // de rotaciones del lazo y verificar ||R − I|| < 1e-9.
}

/// Conservación de longitudes de barra (< 1e-9 relativo) en cada frame:
/// la rigidez de los paneles es la garantía central del modelo.
#[test]
#[ignore = "Fase 0 (0.5): pendiente bar_hinge_solve"]
fn bar_lengths_are_conserved() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    for frame in &traj.frames {
        for crease in &cp.creases {
            let rest =
                (cp.vertices[crease.v1].position - cp.vertices[crease.v0].position).norm();
            let len = (frame.positions[crease.v1] - frame.positions[crease.v0]).norm();
            assert!(((len - rest) / rest).abs() < 1e-9);
        }
    }
}

/// Negativo: un CP plano-plegable pero NO rígidamente plegable (exige flexión
/// de panel) debe rechazarse con un error explícito.
#[test]
#[ignore = "Fase 0 (0.5): pendiente fixture negativa + bar_hinge_solve"]
fn non_rigidly_foldable_pattern_is_rejected() {
    // TODO(Fase 0): añadir fixture (ej. patrón con vértice que requiere
    // deformación de cara) y verificar RigidFoldError::LoopClosureDiverged.
}
