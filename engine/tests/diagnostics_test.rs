//! El diagnóstico por pliegue sobre una sesión de física REAL.

use engine::cp::CreasePattern;
use engine::diagnostics::{diagnose_folds, DiagnosisSummary, FoldStatus};
use engine::physics::{Material, PhysicsParams, PhysicsSession};

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

/// GARANTIZA, sobre el Miura 3×3 (que pliega rígido: la sesión adopta su
/// trayectoria rígida entera): con el mando a cero no se juzga ningún pliegue,
/// y al final de su recorrido TODOS llegan a lo pedido, cada uno identificado
/// por su crease del patrón.
#[test]
fn a_rigid_miura_reaches_every_fold_and_nothing_is_judged_at_zero() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    assert!(s.trajectory_is_ready(), "el Miura trae su trayectoria rígida");

    s.set_fold_progress(0.0);
    s.step();
    let d0 = diagnose_folds(&cp, &s.hinges, s.positions(), 0.0);
    assert!(!d0.is_empty());
    assert!(d0.iter().all(|d| d.status == FoldStatus::Idle), "a cero no se juzga nada");

    s.set_fold_progress(1.0);
    for _ in 0..8 {
        s.step();
    }
    let d1 = diagnose_folds(&cp, &s.hinges, s.positions(), 1.0);
    let resumen = DiagnosisSummary::of(&d1);
    assert_eq!(resumen.reached, d1.len(), "todos alcanzados: {resumen:?}");
    for d in &d1 {
        assert!(cp.creases[d.crease].assignment.is_fold(), "cada diagnóstico es de un pliegue");
    }
}
