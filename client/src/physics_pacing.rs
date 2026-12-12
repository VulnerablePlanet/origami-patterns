//! Ritmo y progreso de la física en el VISOR 3D.
//!
//! # El problema
//!
//! El visor da varios pasos de física por fotograma (ver
//! `app::PHYSICS_STEPS_PER_FRAME`). Antes, mientras se construía el recorrido cada
//! paso calculaba una MUESTRA entera: con los patrones de juguete, un milisegundo;
//! con uno de la comunidad (el `dragon_drop` de Lang, 886 creases) 60 ms, y Hu Tao
//! 111 ms. Ocho por fotograma eran medio segundo (casi un segundo), sin un solo
//! aviso en pantalla: la vista parecía colgada. Ahora un paso es UNA integración
//! (la octava parte de una muestra), pero el presupuesto sigue siendo el que acota.
//!
//! # La solución
//!
//! - Un PRESUPUESTO de tiempo por fotograma para el trabajo aplazable (construir
//!   y afinar el recorrido): se da al menos un paso, y se para al pasarse. Un
//!   patrón pequeño da hasta 64; uno grande da los que quepan en 12 ms.
//! - El PROGRESO, para que la barra de estado lo diga.

use std::time::Duration;

use engine::physics::{PhysicsSession, RefinementStatus};

/// Tope de pasos por fotograma: el de siempre (ver por qué son ocho en
/// `app::PHYSICS_STEPS_PER_FRAME`).
pub const MAX_STEPS_PER_FRAME: usize = crate::app::PHYSICS_STEPS_PER_FRAME;

/// Tope de pasos por fotograma del trabajo APLAZABLE (construir y afinar el recorrido). Un paso es
/// una integración, así que un patrón pequeño necesita muchos para no tardar ocho veces más.
pub const MAX_DEFERRABLE_STEPS: usize = 64;

/// Tiempo por fotograma que se deja al trabajo APLAZABLE. Por debajo de los
/// 16 ms de un fotograma a 60 Hz, para que el resto del frame quepa.
pub const DEFERRABLE_BUDGET: Duration = Duration::from_millis(12);

/// ¿Se da otro paso de física en este fotograma?
///
/// `done` pasos dados, `elapsed` desde el primero. Con trabajo `deferrable`
/// (construir o afinar el recorrido) manda el presupuesto, con hasta 64 pasos; si
/// no, los ocho de siempre, porque ahí el ritmo de la animación depende de dar
/// exactamente esos.
pub fn keep_stepping(done: usize, elapsed: Duration, deferrable: bool) -> bool {
    if done == 0 {
        return true;
    }
    if deferrable {
        done < MAX_DEFERRABLE_STEPS && elapsed < DEFERRABLE_BUDGET
    } else {
        done < MAX_STEPS_PER_FRAME
    }
}

/// Lo que la física está haciendo por detrás y el usuario debe ver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PhysicsProgress {
    /// Calculando el recorrido de plegado; fracción hecha en [0, 1].
    Building(f64),
    /// Afinando un recorrido ya utilizable: fracción del TOPE de pasadas hecha y
    /// la cuenta del motor. Ver [`refining_note`].
    Refining {
        /// Fracción del tope de pasadas hecha, en [0, 1].
        fraction: f64,
        /// Cuenta del afinado (pasada, estirado de partida y mejor, estancamiento).
        status: RefinementStatus,
    },
}

/// El progreso visible de una sesión, o `None` si no hay nada en marcha.
pub fn physics_progress(session: &PhysicsSession) -> Option<PhysicsProgress> {
    if session.is_building_trajectory() {
        let hecho = session.trajectory.as_ref().map_or(0.0, |t| t.completeness());
        return Some(PhysicsProgress::Building(hecho));
    }
    let status = session.refinement_status()?;
    let fraction = session.refinement_progress().unwrap_or(0.0);
    Some(PhysicsProgress::Refining { fraction, status })
}

/// Lo que la barra enseña mientras se afina: la barra con su rótulo y el detalle.
#[derive(Debug, Clone, PartialEq)]
pub struct RefiningNote {
    /// Llenado de la barra, en [0, 1].
    pub fraction: f32,
    /// Rótulo DENTRO de la barra.
    pub bar_text: String,
    /// Detalle a su lado: mejora conseguida, tiempo transcurrido y estimación.
    pub detail: String,
}

/// Segundos mínimos y fracción mínima antes de estimar nada: con menos, el ritmo
/// medido es ruido (las primeras pasadas arrastran el arranque) y una cifra
/// inventada es peor que ninguna.
const MIN_SECS_FOR_ETA: f64 = 5.0;
const MIN_FRACTION_FOR_ETA: f64 = 0.03;

/// `83 s` -> «1 min 23 s»; `7 s` -> «7 s». Redondea a segundos.
pub fn format_duration(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    if total < 60 {
        format!("{total} s")
    } else {
        format!("{} min {:02} s", total / 60, total % 60)
    }
}

/// El texto del indicador de afinado.
///
/// # Qué fracción se enseña, y por qué
///
/// El afinado para en cuanto tres ventanas de 20 pasadas seguidas no ganan un
/// 5 %, o al llegar al tope de 300. Casi siempre es lo primero, así que la
/// fracción de pasadas sobre el tope NO es «cuánto falta»: es una COTA SUPERIOR.
/// Se enseña igualmente —es lo único real que el motor sabe— pero el rótulo lo
/// dice («de 300 como máximo») y se añade el estancamiento («sin mejora 2/3»),
/// que es lo que de verdad avisa de que el final está cerca.
///
/// # Tiempo
///
/// El ritmo por pasada es constante, así que `transcurrido·(1−f)/f` es el tiempo
/// que faltaría para llegar al TOPE. Se enseña como «como mucho», nunca como
/// predicción, y solo con ritmo medido suficiente (ver `MIN_SECS_FOR_ETA`).
pub fn refining_note(fraction: f64, status: &RefinementStatus, elapsed: Duration) -> RefiningNote {
    let secs = elapsed.as_secs_f64();
    let fraction = fraction.clamp(0.0, 1.0);
    let bar_text =
        format!("Afinando el plegado… pasada {} de {} como máximo", status.pass, status.max_passes);
    let mut partes =
        vec![format!("estirado {:.1} % → {:.1} %", status.baseline * 100.0, status.best * 100.0)];
    if status.stalled_windows > 0 {
        partes
            .push(format!("sin mejora {}/{}", status.stalled_windows, status.max_stalled_windows));
    }
    partes.push(format_duration(secs));
    if secs >= MIN_SECS_FOR_ETA && (MIN_FRACTION_FOR_ETA..1.0).contains(&fraction) {
        let resto = secs * (1.0 - fraction) / fraction;
        partes.push(format!("como mucho {} más", format_duration(resto)));
    }
    RefiningNote { fraction: fraction as f32, bar_text, detail: partes.join(" · ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::cp::CreasePattern;
    use engine::physics::{Material, PhysicsParams};

    const NON_RIGID_JSON: &str = include_str!("../../engine/tests/fixtures/non_rigid.json");
    const MS: Duration = Duration::from_millis(1);

    /// GARANTIZA: siempre se da al menos UN paso (si no, el trabajo no avanza
    /// nunca), y nunca más de ocho al animar ni de 64 con trabajo aplazable.
    #[test]
    fn at_least_one_step_and_never_more_than_the_cap() {
        for deferrable in [false, true] {
            assert!(keep_stepping(0, Duration::from_secs(1), deferrable), "el primero, siempre");
        }
        assert!(!keep_stepping(MAX_STEPS_PER_FRAME, Duration::ZERO, false), "animando: ocho");
        assert!(!keep_stepping(MAX_DEFERRABLE_STEPS, Duration::ZERO, true), "aplazable: 64");
    }

    /// GARANTIZA: con trabajo aplazable BARATO se dan hasta 64 pasos por fotograma.
    /// Un paso ya es una integración (la octava parte de una muestra), así que ocho
    /// son una muestra y un patrón pequeño tardaría ocho veces más en construirse.
    #[test]
    fn cheap_deferrable_work_gets_sixty_four_steps() {
        let hechos = (0..).take_while(|&done| keep_stepping(done, Duration::ZERO, true)).count();
        assert_eq!(hechos, MAX_DEFERRABLE_STEPS);
        assert_eq!(MAX_DEFERRABLE_STEPS, 64);
    }

    /// GARANTIZA: el presupuesto corta a los 12 ms, ni antes ni después. Es lo que
    /// evita los fotogramas largos con un patrón grande.
    #[test]
    fn the_budget_cuts_deferrable_work_at_twelve_ms() {
        assert!(keep_stepping(1, 11 * MS, true), "11 ms: cabe otro");
        assert!(!keep_stepping(1, 12 * MS, true), "12 ms: basta por hoy");
        assert!(!keep_stepping(1, 60 * MS, true), "un paso de 60 ms: basta por hoy");
    }

    /// GARANTIZA: al animar son ocho y ocho: el ritmo de la animación depende de
    /// dar exactamente esos, con o sin prisa.
    #[test]
    fn animating_always_gets_eight() {
        for done in 1..MAX_STEPS_PER_FRAME {
            assert!(keep_stepping(done, 60 * MS, false), "el paso {} cabe aunque tarde", done + 1);
        }
        assert!(!keep_stepping(MAX_STEPS_PER_FRAME, Duration::ZERO, false));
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

    fn status(pass: u32, best: f64, stalled: u32) -> RefinementStatus {
        RefinementStatus {
            pass,
            max_passes: 300,
            baseline: 0.1267,
            best,
            stalled_windows: stalled,
            max_stalled_windows: 3,
        }
    }

    /// GARANTIZA: el rótulo dice pasadas hechas y que el tope es un máximo (no
    /// una promesa), y el detalle la mejora conseguida.
    #[test]
    fn the_note_shows_passes_cap_and_improvement() {
        let n = refining_note(0.2, &status(60, 0.0787, 0), 10 * MS * 1000);
        assert_eq!(n.bar_text, "Afinando el plegado… pasada 60 de 300 como máximo");
        assert!(n.detail.starts_with("estirado 12.7 % → 7.9 %"), "{}", n.detail);
        assert!((n.fraction - 0.2).abs() < 1e-6);
    }

    /// GARANTIZA: la estimación es una COTA («como mucho») y sale de extrapolar
    /// el ritmo: 60 s al 20 % -> 240 s más hasta el tope.
    #[test]
    fn the_estimate_is_an_upper_bound_from_the_pace() {
        let n = refining_note(0.2, &status(60, 0.08, 0), Duration::from_secs(60));
        assert!(n.detail.contains("1 min 00 s"), "{}", n.detail);
        assert!(n.detail.contains("como mucho 4 min 00 s más"), "{}", n.detail);
    }

    /// GARANTIZA: sin ritmo medido (poco tiempo o fracción mínima) NO se inventa
    /// una estimación: solo el transcurrido.
    #[test]
    fn no_estimate_without_a_measured_pace() {
        let pronto = refining_note(0.2, &status(60, 0.08, 0), Duration::from_secs(2));
        assert!(!pronto.detail.contains("como mucho"), "{}", pronto.detail);
        assert!(pronto.detail.ends_with("2 s"), "{}", pronto.detail);
        let sin_avance = refining_note(0.0, &status(0, 0.1267, 0), Duration::from_secs(30));
        assert!(!sin_avance.detail.contains("como mucho"), "{}", sin_avance.detail);
    }

    /// GARANTIZA: el estancamiento se enseña (es lo que avisa de que el final
    /// está cerca) y solo cuando lo hay.
    #[test]
    fn stalling_is_shown_only_when_present() {
        let con = refining_note(0.5, &status(150, 0.08, 2), Duration::from_secs(30));
        assert!(con.detail.contains("sin mejora 2/3"), "{}", con.detail);
        let sin = refining_note(0.5, &status(150, 0.08, 0), Duration::from_secs(30));
        assert!(!sin.detail.contains("sin mejora"), "{}", sin.detail);
    }

    #[test]
    fn durations_are_formatted_in_minutes_and_seconds() {
        assert_eq!(format_duration(7.4), "7 s");
        assert_eq!(format_duration(59.6), "1 min 00 s");
        assert_eq!(format_duration(83.0), "1 min 23 s");
        assert_eq!(format_duration(-3.0), "0 s");
    }
}
