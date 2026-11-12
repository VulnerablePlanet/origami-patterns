//! La pregunta «¿pliega rígido?» se contesta UNA vez.
//!
//! Medido con un patrón de la comunidad (el `dragon_drop` de Lang, 886 creases,
//! en release): `bar_hinge_solve` tarda 105 s en concluir que el papel es rígido
//! (0 GDL), y el paso a 3D la contestaba TRES veces sobre el mismo patrón —la
//! validación de `Enter`, la del camino de física y la de `rigid_trajectory`
//! dentro de `folded_from_pattern`—. Estos tests sujetan las dos piezas que
//! permiten reutilizar la respuesta sin cambiarla.

use engine::bar_hinge::RigidFoldError;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::physics::{Material, PhysicsParams, PhysicsSession, RigidHint};
use engine::validate::{validate_and_solve, validate_crease_pattern, ValidationConfig};

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");

/// El Miura con los objetivos que pediría `physics::rigid_trajectory` (±0,99·π
/// según la asignación): es el caso en que la pista es APLICABLE.
fn miura_with_rigid_targets() -> CreasePattern {
    let mut cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    for c in cp.creases.iter_mut() {
        c.target_fold_angle = match c.assignment {
            CreaseAssignment::Mountain => -0.99 * std::f64::consts::PI,
            CreaseAssignment::Valley => 0.99 * std::f64::consts::PI,
            _ => c.target_fold_angle,
        };
    }
    cp
}

/// GARANTIZA: `validate_and_solve` da EXACTAMENTE el informe de
/// `validate_crease_pattern` y, además, lo que contestó el solver: la
/// trayectoria cuando pliega y el error cuando no. Es lo que permite no volver
/// a preguntarlo.
#[test]
fn validate_and_solve_returns_the_same_report_plus_the_solver_answer() {
    let config = ValidationConfig::default();

    let miura = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let solved = validate_and_solve(&miura, &config);
    assert_eq!(
        format!("{:?}", solved.report),
        format!("{:?}", validate_crease_pattern(&miura, &config))
    );
    match &solved.rigid {
        Some(Ok(t)) => assert_eq!(t.dof, 1, "el Miura pliega con un grado de libertad"),
        other => panic!("el Miura debe traer su trayectoria: {other:?}"),
    }

    let non_rigid = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let solved = validate_and_solve(&non_rigid, &config);
    assert_eq!(
        format!("{:?}", solved.report),
        format!("{:?}", validate_crease_pattern(&non_rigid, &config))
    );
    assert!(
        matches!(solved.rigid, Some(Err(RigidFoldError::LoopClosureDiverged { .. }))),
        "el no rígido debe traer el error del solver: {:?}",
        solved.rigid
    );
}

/// GARANTIZA: con la pista `SolveFailed`, y siendo aplicable, la sesión NO
/// vuelve a preguntar si hay plegado rígido y va directa a la física.
///
/// Se prueba con un patrón que SÍ pliega rígido para que se note: preguntando,
/// adopta la trayectoria rígida entera al construirse; con la pista, arranca el
/// recorrido por física a trozos.
#[test]
fn the_solve_failed_hint_skips_the_rigid_question() {
    let cp = miura_with_rigid_targets();
    let (params, material) = (PhysicsParams::default(), Material::default());

    let asking =
        PhysicsSession::folded_from_pattern_with(&cp, &params, material, RigidHint::Unknown)
            .unwrap();
    assert!(asking.trajectory_is_ready(), "preguntando, adopta la trayectoria rígida");

    let told =
        PhysicsSession::folded_from_pattern_with(&cp, &params, material, RigidHint::SolveFailed)
            .unwrap();
    assert!(!told.trajectory_is_ready(), "con la pista, no pregunta: construye por física");
}

/// GARANTIZA: la pista se IGNORA cuando no es aplicable. `SolveFailed` habla
/// del solver sobre los objetivos DEL PATRÓN, y `rigid_trajectory` pregunta
/// sobre ±0,99·π; si no coinciden, la respuesta podría no ser la misma y el
/// motor vuelve a preguntar en vez de fiarse.
#[test]
fn the_hint_is_ignored_when_the_targets_differ() {
    let mut cp = miura_with_rigid_targets();
    for c in cp.creases.iter_mut().filter(|c| c.assignment.is_fold()) {
        c.target_fold_angle *= 0.5;
    }
    let s = PhysicsSession::folded_from_pattern_with(
        &cp,
        &PhysicsParams::default(),
        Material::default(),
        RigidHint::SolveFailed,
    )
    .unwrap();
    assert!(s.trajectory_is_ready(), "pista no aplicable: pregunta y adopta la rígida");
}

/// GARANTIZA: `is_building_trajectory` dice si el recorrido por física se está
/// calculando AHORA, que es lo que el visor enseña como «plegando…». No vale
/// `!trajectory_is_ready()`: eso también es cierto en una sesión que nunca
/// tendrá recorrido, y el aviso se quedaría puesto para siempre.
#[test]
fn is_building_trajectory_is_true_only_while_it_is_being_built() {
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let (params, material) = (PhysicsParams::default(), Material::default());

    let mut s = PhysicsSession::folded_from_pattern(&cp, &params, material).unwrap();
    assert!(s.is_building_trajectory(), "recién montada, está calculando el recorrido");
    while !s.trajectory_is_ready() {
        s.step();
    }
    assert!(!s.is_building_trajectory(), "terminado el recorrido, ya no");

    let bare = PhysicsSession::from_pattern(&cp, &params, material).unwrap();
    assert!(!bare.trajectory_is_ready(), "una sesión desnuda no tiene recorrido…");
    assert!(!bare.is_building_trajectory(), "…ni lo está calculando");
}
