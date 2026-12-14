//! `run_build`: el «Construir 3D» del editor, fuera del hilo de la ventana.
//!
//! Es la funcion que antes era `compute_build` en el cliente: validacion local obligatoria,
//! trayectoria rigida (o sesion de fisica) y nada mas. Vive aqui, en Rust puro, para que corra
//! IGUAL en un hilo del pool (escritorio) y en un Web Worker (web): lo caro es una sola pregunta,
//! `bar_hinge_solve`, y bloqueaba el hilo de la pagina durante decenas de segundos.
//!
//! Viaja la sesion de fisica YA montada: con solo el informe, el hilo principal tendria que
//! repetir el solver rigido cuando la pista no es aplicable.

use engine::bar_hinge::FoldTrajectory;
use engine::cp::CreasePattern;
use engine::physics::{Material, PhysicsParams, PhysicsSession, RigidHint};
use engine::validate::{
    validate_and_solve_with, StageStatus, Validated, ValidationConfig, ValidationReport,
};

/// Que pidio el usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildKind {
    /// `Enter` / «Construir 3D»: por el camino rigido certificado si se puede, y por fisica si lo
    /// unico que falla es el plegado rigido.
    Rigid,
    /// «Plegar por fisica» / `F6`: directamente por fisica.
    Physics,
}

/// Por que se acabo plegando por fisica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildReason {
    /// Se pidio el camino rigido y el patron no lo tiene.
    NotRigid,
    /// Se pidio la fisica directamente.
    Requested,
}

/// Veredicto de un «Construir 3D».
#[derive(Debug)]
pub enum BuildOutcome {
    /// Valida y tiene trayectoria rigida.
    Ready { cp: CreasePattern, trajectory: FoldTrajectory },
    /// Sesion de FISICA ya montada. Lleva el informe: los avisos salen de el.
    Physics {
        session: Box<PhysicsSession>,
        cp: CreasePattern,
        report: Box<ValidationReport>,
        reason: BuildReason,
    },
    /// No valida por otra causa (colision, ...). Lleva el CP para localizar cada violacion.
    Invalid { cp: CreasePattern, report: Box<ValidationReport> },
    /// No se pudo construir nada; el texto dice por que.
    Failed(String),
}

/// Validacion local OBLIGATORIA + trayectoria (o sesion de fisica). Pura y sin reloj.
///
/// `keep_going` se consulta en cada pieza cara del solver rigido y antes de montar la sesion;
/// si dice `false` devuelve `None` (la cancelacion nativa; en la web se cancela con
/// `terminate()`). Con `|| true` da lo que daba `compute_build`.
pub fn run_build(
    cp: CreasePattern,
    request: BuildKind,
    keep_going: &dyn Fn() -> bool,
) -> Option<BuildOutcome> {
    let Validated { report, rigid } =
        validate_and_solve_with(&cp, &ValidationConfig::default(), keep_going)?;
    let hint = match &rigid {
        Some(Err(_)) => RigidHint::SolveFailed,
        _ => RigidHint::Unknown,
    };
    let outcome = match request {
        BuildKind::Physics => physics(cp, report, hint, BuildReason::Requested),
        BuildKind::Rigid if report.is_valid => match rigid {
            // Validar exige una trayectoria de 1 GDL: es esa misma.
            Some(Ok(trajectory)) => BuildOutcome::Ready { cp, trajectory },
            _ => BuildOutcome::Failed("validó sin trayectoria rígida".to_string()),
        },
        BuildKind::Rigid => {
            // ¿El UNICO impedimento es que no pliega RIGIDO? Entonces es origami fuera de la
            // clase 1-GDL y se pliega por fisica. Las colisiones SI son veto.
            let only_rigid = report.collision_free != StageStatus::Failed
                && report.rigid_foldability == StageStatus::Failed;
            if only_rigid {
                physics(cp, report, hint, BuildReason::NotRigid)
            } else {
                BuildOutcome::Invalid { cp, report: Box::new(report) }
            }
        }
    };
    keep_going().then_some(outcome)
}

/// Monta la sesion de fisica, reutilizando lo que ya se sabe del rigido.
fn physics(
    cp: CreasePattern,
    report: ValidationReport,
    hint: RigidHint,
    reason: BuildReason,
) -> BuildOutcome {
    let params = PhysicsParams::default();
    match PhysicsSession::folded_from_pattern_with(&cp, &params, Material::default(), hint) {
        Ok(session) => BuildOutcome::Physics {
            session: Box::new(session),
            cp,
            report: Box::new(report),
            reason,
        },
        Err(err) => BuildOutcome::Failed(format!("No se pudo plegar: {err}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::cp::CreasePattern;

    const MIURA: &str = include_str!("../../engine/tests/fixtures/miura_3x3.json");
    const NON_RIGID: &str = include_str!("../../engine/tests/fixtures/non_rigid.json");

    fn always() -> bool {
        true
    }

    /// GARANTIZA: un patron que valida y pliega rigido sale LISTO, con la trayectoria del solver.
    #[test]
    fn run_build_miura_ready() {
        let cp = CreasePattern::from_json_str(MIURA).unwrap();
        match run_build(cp, BuildKind::Rigid, &always) {
            Some(BuildOutcome::Ready { trajectory, .. }) => {
                assert_eq!(trajectory.dof, 1);
                assert!(trajectory.frames.len() > 2);
            }
            other => panic!("el Miura 3x3 debe salir listo: {other:?}"),
        }
    }

    /// GARANTIZA: lo unico que falla es el rigido -> la sesion de fisica YA montada, con su motivo.
    #[test]
    fn run_build_non_rigid_physics() {
        let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
        match run_build(cp, BuildKind::Rigid, &always) {
            Some(BuildOutcome::Physics { reason, report, .. }) => {
                assert_eq!(reason, BuildReason::NotRigid);
                assert!(!report.is_valid);
            }
            other => panic!("debia volver con la fisica montada: {other:?}"),
        }
    }

    /// GARANTIZA: con `keep_going` falso no hay resultado (y no se monta nada).
    #[test]
    fn run_build_keep_going_falso_none() {
        let cp = CreasePattern::from_json_str(MIURA).unwrap();
        assert!(run_build(cp, BuildKind::Rigid, &|| false).is_none());
    }

    /// GARANTIZA: pedir la fisica la trae montada y, si el patron SI tiene trayectoria rigida,
    /// la sesion la adopta.
    #[test]
    fn run_build_fisica_pedida_adopta_la_rigida() {
        let cp = CreasePattern::from_json_str(MIURA).unwrap();
        match run_build(cp, BuildKind::Physics, &always) {
            Some(BuildOutcome::Physics { session, reason, .. }) => {
                assert_eq!(reason, BuildReason::Requested);
                assert!(session.trajectory_is_ready());
            }
            other => panic!("debia volver con la fisica montada: {other:?}"),
        }
    }

    /// GARANTIZA: una cancelacion que llega justo al final (tras montar la sesion) tambien da
    /// `None`: el resultado tardio no se entrega.
    #[test]
    fn run_build_cancelado_en_la_ultima_consulta_es_none() {
        use std::cell::Cell;
        let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
        // Consultas que hace la validacion sola: la de `run_build` es UNA mas, tras montar la sesion.
        let validacion = Cell::new(0usize);
        engine::validate::validate_and_solve_with(
            &cp,
            &engine::validate::ValidationConfig::default(),
            &|| {
                validacion.set(validacion.get() + 1);
                true
            },
        )
        .unwrap();
        let ultima = validacion.get() + 1;
        let calls = Cell::new(0usize);
        let out = run_build(cp, BuildKind::Rigid, &|| {
            calls.set(calls.get() + 1);
            calls.get() < ultima
        });
        assert_eq!(calls.get(), ultima, "una consulta final tras montar la sesion");
        assert!(out.is_none());
    }
}
