//! DIAGNÓSTICO DE PLEGADO por pliegue: ¿hace cada pliegue lo que se le pide?
//!
//! Un origamista no arregla el 3D, arregla el PATRÓN, y para eso necesita saber
//! QUÉ pliegue no hace lo que debe. Un número global de deformación no se lo
//! dice. Esto compara, pliegue a pliegue, el ángulo diedro ACTUAL con el que
//! pide el mando en ese momento (el objetivo escalado por el progreso) y lo
//! clasifica.
//!
//! Es la métrica con la que se midió por qué el plegado por física no llegaba
//! al final (Miura 4×4: media del 40,8 % del objetivo y 6 pliegues al revés),
//! convertida en algo que se puede pintar sobre el papel.

use std::collections::HashMap;

use nalgebra::Point3;

use crate::cp::CreasePattern;
use crate::physics::{dihedral_angle, Hinge, HingeKind};

/// Desde esta fracción del ángulo pedido, el pliegue cuenta como ALCANZADO.
pub const REACHED_RATIO: f64 = 0.9;

/// Por debajo de este ángulo pedido (en radianes, 5°) no se juzga nada: con el
/// mando casi a cero todos los pliegues están «cortos», y pintarlos de ámbar
/// sería ruido.
pub const MIN_ASKED_RAD: f64 = 5.0 * std::f64::consts::PI / 180.0;

/// Un pliegue va AL REVÉS si se dobla más de esto (5°) en el sentido contrario
/// al pedido: por debajo es ruido alrededor del plano.
pub const REVERSED_MIN_RAD: f64 = 5.0 * std::f64::consts::PI / 180.0;

/// Distancia a ±π (radianes) dentro de la cual un pliegue cuenta como cerrado
/// EN ±π EXACTO, donde +π y −π son el mismo estado físico.
///
/// Es 1e-9 y no una banda ancha: un pliegue cerrado hacia el lado CONTRARIO
/// (objetivo +π, medido −3.05) es el estado espejo, otro distinto. Medido en
/// la rama `feat/modelo-energia` (`physics::FOLD_CLOSED_EPS`, `dihedral_toward`):
/// el ruido del ancla en ±π es ≤ 2.2e-15 y un pliegue cerrado físico nunca
/// queda a menos de 3.2e-4 de π. Los 151 falsos «al revés» del Bookman son del
/// ancla, que está en ±π exacto.
///
/// TODO: unificar con `physics::FOLD_CLOSED_EPS` cuando las ramas se unan.
pub const FOLD_CLOSED_BAND_RAD: f64 = 1e-9;

/// El ángulo diedro `actual` visto en la rama del objetivo.
///
/// El diedro vive en (−π, π], pero un pliegue cerrado cruza ese corte sin que
/// el papel haga nada: objetivo +π con −3.05 medido es un pliegue cerrado, no
/// uno doblado al revés. Eso SOLO vale si el objetivo FINAL del pliegue
/// (`target`, no `asked` = objetivo × progreso, que al principio es pequeño) es
/// también un pliegue cerrado, |target| ≥ π − [`FOLD_CLOSED_BAND_RAD`]. Con
/// objetivo +π/2 y medido −3.05 el pliegue está cerrado casi del todo hacia el
/// lado CONTRARIO —el +3.23 equivalente no se alcanza sin atravesar el papel—:
/// es un «al revés» real y no se toca. Cumplida la condición, un `actual` en la
/// zona de cierre (|θ| > π − banda) se devuelve en el SENTIDO del objetivo
/// (θ ∓ 2π); si no, tal cual.
pub fn fold_angle_toward(target: f64, asked: f64, actual: f64) -> f64 {
    let pi = std::f64::consts::PI;
    if target.abs() >= pi - FOLD_CLOSED_BAND_RAD
        && actual.abs() > pi - FOLD_CLOSED_BAND_RAD
        && actual.signum() != asked.signum()
    {
        actual + 2.0 * pi * asked.signum()
    } else {
        actual
    }
}

/// Qué hace un pliegue frente a lo que se le pide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldStatus {
    /// Se le pide demasiado poco para juzgarlo.
    Idle,
    /// Llega a [`REACHED_RATIO`] de lo pedido, o más.
    Reached,
    /// Va en el sentido correcto pero no llega.
    Short,
    /// Se dobla en el sentido CONTRARIO al pedido.
    Reversed,
}

/// El diagnóstico de un pliegue del patrón.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreaseDiagnosis {
    /// Índice de la crease en `CreasePattern::creases`.
    pub crease: usize,
    /// Ángulo diedro que pide el mando ahora (objetivo × progreso), en radianes.
    pub asked: f64,
    /// Ángulo diedro que tiene, en radianes.
    pub actual: f64,
    pub status: FoldStatus,
}

impl CreaseDiagnosis {
    /// Fracción de lo pedido que se alcanza (negativa si va al revés).
    pub fn achieved(&self) -> f64 {
        if self.asked == 0.0 {
            return 0.0;
        }
        self.actual / self.asked
    }
}

/// Clasifica un pliegue por el ángulo que se le pide y el que tiene.
pub fn classify(target: f64, asked: f64, actual: f64) -> FoldStatus {
    if asked.abs() < MIN_ASKED_RAD {
        return FoldStatus::Idle;
    }
    // El corte de ±π no es un «al revés»: ver `fold_angle_toward`.
    let actual = fold_angle_toward(target, asked, actual);
    // Lo que se dobla EN EL SENTIDO pedido (negativo si va al revés).
    let a_favor = actual * asked.signum();
    if a_favor < -REVERSED_MIN_RAD {
        return FoldStatus::Reversed;
    }
    if a_favor / asked.abs() >= REACHED_RATIO {
        FoldStatus::Reached
    } else {
        FoldStatus::Short
    }
}

/// El diagnóstico de todos los pliegues (bisagras `Fold`) de una sesión.
///
/// `progress` es el del mando, en [0, 1]: lo pedido es el objetivo de cada
/// bisagra escalado por él. Las bisagras que no son de pliegue (las diagonales
/// de los paneles) no se diagnostican: no se les pide nada.
pub fn diagnose_folds(
    cp: &CreasePattern,
    hinges: &[Hinge],
    positions: &[Point3<f64>],
    progress: f64,
) -> Vec<CreaseDiagnosis> {
    let indice: HashMap<(usize, usize), usize> =
        cp.creases.iter().enumerate().map(|(k, c)| ((c.v0.min(c.v1), c.v0.max(c.v1)), k)).collect();
    let p = progress.clamp(0.0, 1.0);
    hinges
        .iter()
        .filter(|h| h.kind == HingeKind::Fold)
        .filter_map(|h| {
            let crease = *indice.get(&(h.i.min(h.j), h.i.max(h.j)))?;
            let asked = h.target_angle * p;
            // Desenvuelto hacia el objetivo, para que `achieved()` sea coherente
            // con el estado (y no un −97 % sobre un pliegue cerrado).
            let actual = fold_angle_toward(
                h.target_angle,
                asked,
                dihedral_angle(positions, h.i, h.j, h.flap_a, h.flap_b),
            );
            Some(CreaseDiagnosis {
                crease,
                asked,
                actual,
                status: classify(h.target_angle, asked, actual),
            })
        })
        .collect()
}

/// Recuento por estado, para la barra de plegado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiagnosisSummary {
    pub reached: usize,
    pub short: usize,
    pub reversed: usize,
    pub idle: usize,
}

impl DiagnosisSummary {
    pub fn of(diagnoses: &[CreaseDiagnosis]) -> Self {
        let mut s = DiagnosisSummary::default();
        for d in diagnoses {
            match d.status {
                FoldStatus::Reached => s.reached += 1,
                FoldStatus::Short => s.short += 1,
                FoldStatus::Reversed => s.reversed += 1,
                FoldStatus::Idle => s.idle += 1,
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRADO: f64 = std::f64::consts::PI / 180.0;

    /// GARANTIZA los cuatro estados, en los dos sentidos de pliegue (valle
    /// positivo, montaña negativo).
    #[test]
    fn classify_covers_the_four_states_in_both_senses() {
        for signo in [1.0, -1.0] {
            let pedido = signo * 90.0 * GRADO;
            assert_eq!(classify(pedido, pedido, signo * 85.0 * GRADO), FoldStatus::Reached, "94 %");
            assert_eq!(
                classify(pedido, pedido, signo * 120.0 * GRADO),
                FoldStatus::Reached,
                "de más"
            );
            assert_eq!(classify(pedido, pedido, signo * 40.0 * GRADO), FoldStatus::Short, "44 %");
            assert_eq!(classify(pedido, pedido, -signo * 30.0 * GRADO), FoldStatus::Reversed);
            // Un poco al revés, dentro del ruido del plano: corto, no al revés.
            assert_eq!(classify(pedido, pedido, -signo * 2.0 * GRADO), FoldStatus::Short);
            // Casi nada pedido: no se juzga.
            assert_eq!(classify(signo * 2.0 * GRADO, signo * 2.0 * GRADO, 0.0), FoldStatus::Idle);
        }
    }

    /// GARANTIZA: el envoltorio ±π NO es «al revés». Un pliegue cerrado mide
    /// +π o −π según de qué lado salga el ruido del ancla, y solo en ±π EXACTO
    /// son el MISMO estado físico.
    #[test]
    fn the_pi_wrap_is_the_same_closed_state_in_all_four_signs() {
        let pi = std::f64::consts::PI;
        for pedido in [pi, -pi] {
            for medido in [pi - 1e-12, 1e-12 - pi, pi, -pi] {
                assert_eq!(
                    classify(pedido, pedido, medido),
                    FoldStatus::Reached,
                    "pedido {pedido:.2}, medido {medido}"
                );
            }
        }
    }

    /// GARANTIZA: la regla del envoltorio no se traga el «al revés» REAL: a
    /// ±90° los dos sentidos son estados físicos distintos, y también a un
    /// ángulo grande pero fuera de la zona de cierre (aquí −2.8 con +π).
    #[test]
    fn a_real_reversal_is_still_reversed() {
        let pi = std::f64::consts::PI;
        assert_eq!(classify(pi / 2.0, pi / 2.0, -pi / 2.0), FoldStatus::Reversed);
        assert_eq!(classify(-pi / 2.0, -pi / 2.0, pi / 2.0), FoldStatus::Reversed);
        // Objetivo +-90° con el pliegue casi cerrado al lado CONTRARIO: real.
        assert_eq!(classify(pi / 2.0, pi / 2.0, -3.05), FoldStatus::Reversed);
        assert_eq!(classify(-pi / 2.0, -pi / 2.0, 3.05), FoldStatus::Reversed);
        // Objetivo +-π con el pliegue cerrado al lado CONTRARIO (-3.05): son dos
        // estados distintos (espejo), no el envoltorio.
        assert_eq!(classify(pi, pi, -3.05), FoldStatus::Reversed);
        assert_eq!(classify(-pi, -pi, 3.05), FoldStatus::Reversed);
        assert_eq!(classify(pi, pi, -2.8), FoldStatus::Reversed);
        assert_eq!(classify(-pi, -pi, 2.8), FoldStatus::Reversed);
    }

    /// GARANTIZA: lo «alcanzado» que se enseña es coherente con el estado: el
    /// ángulo desenvuelto da ~100 %, no un −97 % absurdo.
    #[test]
    fn the_unwrapped_angle_gives_a_coherent_achieved_ratio() {
        let pi = std::f64::consts::PI;
        let medido = 1e-12 - pi;
        let a = fold_angle_toward(pi, pi, medido);
        assert!((a - (medido + 2.0 * pi)).abs() < 1e-12, "{a}");
        let hecho =
            CreaseDiagnosis { crease: 0, asked: pi, actual: a, status: classify(pi, pi, medido) }
                .achieved();
        assert!((hecho - 1.0).abs() < 1e-9, "{hecho}");
        // Fuera de la zona de cierre no se toca.
        assert_eq!(fold_angle_toward(pi, pi, -3.05), -3.05);
        assert_eq!(fold_angle_toward(pi / 2.0, pi / 2.0, -pi / 2.0), -pi / 2.0);
    }
}
