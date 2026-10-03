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
pub fn classify(asked: f64, actual: f64) -> FoldStatus {
    if asked.abs() < MIN_ASKED_RAD {
        return FoldStatus::Idle;
    }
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
            let actual = dihedral_angle(positions, h.i, h.j, h.flap_a, h.flap_b);
            Some(CreaseDiagnosis { crease, asked, actual, status: classify(asked, actual) })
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
            assert_eq!(classify(pedido, signo * 85.0 * GRADO), FoldStatus::Reached, "94 %");
            assert_eq!(classify(pedido, signo * 120.0 * GRADO), FoldStatus::Reached, "de más");
            assert_eq!(classify(pedido, signo * 40.0 * GRADO), FoldStatus::Short, "44 %");
            assert_eq!(classify(pedido, -signo * 30.0 * GRADO), FoldStatus::Reversed);
            // Un poco al revés, dentro del ruido del plano: corto, no al revés.
            assert_eq!(classify(pedido, -signo * 2.0 * GRADO), FoldStatus::Short);
            // Casi nada pedido: no se juzga.
            assert_eq!(classify(signo * 2.0 * GRADO, 0.0), FoldStatus::Idle);
        }
    }
}
