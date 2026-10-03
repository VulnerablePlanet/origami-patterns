//! Ritmo y progreso de la física en el VISOR 3D.
//!
//! # El problema
//!
//! El visor da varios pasos de física por fotograma (ver
//! `app::PHYSICS_STEPS_PER_FRAME`), y mientras se construye el recorrido cada
//! paso calcula una MUESTRA entera. Con los patrones de juguete eso es un
//! milisegundo; con uno de la comunidad (el `dragon_drop` de Lang, 886 creases)
//! está medido en 60 ms por muestra en release. Ocho por fotograma son medio
//! segundo por fotograma, sin un solo aviso en pantalla: la vista parecía colgada.
//!
//! # La solución
//!
//! - Un PRESUPUESTO de tiempo por fotograma para el trabajo aplazable (construir
//!   y afinar el recorrido): se da al menos un paso, y se para al pasarse. Un
//!   patrón pequeño sigue dando sus ocho; uno grande da uno y el fotograma vuelve.
//! - El PROGRESO, para que la barra de estado lo diga.

use std::time::Duration;

use engine::physics::PhysicsSession;

/// Tope de pasos por fotograma: el de siempre (ver por qué son ocho en
/// `app::PHYSICS_STEPS_PER_FRAME`).
pub const MAX_STEPS_PER_FRAME: usize = crate::app::PHYSICS_STEPS_PER_FRAME;

/// Tiempo por fotograma que se deja al trabajo APLAZABLE. Por debajo de los
/// 16 ms de un fotograma a 60 Hz, para que el resto del frame quepa.
pub const DEFERRABLE_BUDGET: Duration = Duration::from_millis(12);

/// ¿Se da otro paso de física en este fotograma?
///
/// `done` pasos dados, `elapsed` desde el primero. Con trabajo `deferrable`
/// (construir o afinar el recorrido) manda el presupuesto; si no, los ocho de
/// siempre, porque ahí el ritmo de la animación depende de dar exactamente esos.
pub fn keep_stepping(done: usize, elapsed: Duration, deferrable: bool) -> bool {
    if done == 0 {
        return true;
    }
    done < MAX_STEPS_PER_FRAME && (!deferrable || elapsed < DEFERRABLE_BUDGET)
}

/// Lo que la física está haciendo por detrás y el usuario debe ver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PhysicsProgress {
    /// Calculando el recorrido de plegado; fracción hecha en [0, 1].
    Building(f64),
    /// Afinando un recorrido ya utilizable.
    Refining,
}

/// El progreso visible de una sesión, o `None` si no hay nada en marcha.
pub fn physics_progress(session: &PhysicsSession) -> Option<PhysicsProgress> {
    if session.is_building_trajectory() {
        let hecho = session.trajectory.as_ref().map_or(0.0, |t| t.completeness());
        return Some(PhysicsProgress::Building(hecho));
    }
    session.is_refining().then_some(PhysicsProgress::Refining)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::cp::CreasePattern;
    use engine::physics::{Material, PhysicsParams};

    const NON_RIGID_JSON: &str = include_str!("../../engine/tests/fixtures/non_rigid.json");
    const MS: Duration = Duration::from_millis(1);

    /// GARANTIZA: siempre se da al menos UN paso (si no, el trabajo no avanza
    /// nunca) y nunca más de ocho.
    #[test]
    fn at_least_one_step_and_never_more_than_eight() {
        for deferrable in [false, true] {
            assert!(keep_stepping(0, Duration::from_secs(1), deferrable), "el primero, siempre");
            assert!(!keep_stepping(MAX_STEPS_PER_FRAME, Duration::ZERO, deferrable));
        }
    }

    /// GARANTIZA: con trabajo aplazable, el presupuesto corta. Es lo que evita
    /// los fotogramas de medio segundo con un patrón grande.
    #[test]
    fn the_budget_cuts_deferrable_work() {
        assert!(keep_stepping(1, 2 * MS, true), "patrón pequeño: sigue");
        assert!(!keep_stepping(1, 60 * MS, true), "una muestra de 60 ms: basta por hoy");
    }

    /// GARANTIZA: sin trabajo aplazable NO manda el presupuesto: el ritmo de la
    /// animación depende de dar los ocho pasos.
    #[test]
    fn the_budget_does_not_touch_the_animation() {
        assert!(keep_stepping(1, 60 * MS, false));
    }

    /// GARANTIZA: el progreso dice «construyendo» con la fracción mientras el
    /// recorrido se calcula, y desaparece al terminar.
    #[test]
    fn progress_follows_the_trajectory_build() {
        let cp = CreasePattern::from_json_str(NON_RIGID_JSON).unwrap();
        let mut s = PhysicsSession::folded_from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .unwrap();
        match physics_progress(&s) {
            Some(PhysicsProgress::Building(f)) => assert!((0.0..1.0).contains(&f), "{f}"),
            other => panic!("recién montada debe estar construyendo: {other:?}"),
        }
        while !s.trajectory_is_ready() {
            s.step();
        }
        assert_eq!(physics_progress(&s), None, "terminado y sin afinar: nada en marcha");
    }
}
