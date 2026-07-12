//! Parametrización CONTINUA de la trayectoria de plegado.
//!
//! La trayectoria de `bar_hinge_solve` es una secuencia discreta de frames
//! validados; este módulo la trata como una curva continua parametrizada por
//! una posición fraccional `t ∈ [0, frames−1]`: interpolación lineal de los
//! ángulos de pliegue entre frames adyacentes (la vía "trayectoria validada"
//! del principio de diseño: nunca estados libres, siempre sobre — o
//! infinitesimalmente cerca de — la variedad resuelta en Fase 0).
//!
//! ADVERTENCIA DE VALIDEZ: un estado interpolado linealmente NO satisface el
//! cierre de lazos con precisión 1e-9 (la variedad es curva); es válido como
//! aproximación de render/scrubbing, pero NO como estado de partida de
//! `project_to_valid_configuration` (que exige residuo ≤ 1e-9). Por eso
//! `FoldModel` etiqueta la procedencia del estado y hace snap al frame exacto
//! más cercano antes de iniciar un drag de vértice (ver `fold_model`).
//!
//! Puro: sin ECS ni ventana, testeable headless.

use engine::fold_state::FoldFrame;

/// Acota una posición fraccional al rango válido `[0, last_index]`.
pub fn clamp_position(position: f64, last_index: usize) -> f64 {
    position.clamp(0.0, last_index as f64)
}

/// Si `position` está a menos de este epsilon de un entero, se considera un
/// frame exacto (absorbe el ruido de float de los mapeos %↔posición).
pub const INTEGER_SNAP_EPS: f64 = 1e-6;

/// Avanza (`+`) o retrocede (`−`) frames ENTEROS desde una posición fraccional,
/// saturando en los extremos. Semántica de scrubbing estándar: desde una
/// posición fraccional, `+1` va al siguiente frame entero y `−1` al anterior
/// (así las flechas ←/→ siempre re-alinean con la rejilla de frames y quedan
/// coherentes con el slider de 2.4).
pub fn step_position(position: f64, delta: isize, last_index: usize) -> f64 {
    let nearest = position.round();
    // Posición ya (numéricamente) entera: paso aritmético normal.
    let base = if (position - nearest).abs() < INTEGER_SNAP_EPS {
        nearest
    } else if delta > 0 {
        // Fraccional avanzando: el primer paso "completa" hasta el entero
        // superior; los restantes avanzan de uno en uno.
        position.floor()
    } else {
        position.ceil()
    };
    clamp_position(base + delta as f64, last_index)
}

/// Ángulos de pliegue en la posición fraccional `position`: interpolación
/// lineal entre los dos frames adyacentes (clamp en los extremos).
pub fn interpolate_fold_angles(frames: &[FoldFrame], position: f64) -> Vec<f64> {
    assert!(!frames.is_empty(), "la trayectoria debe tener frames");
    let last = frames.len() - 1;
    let p = clamp_position(position, last);
    let i0 = (p.floor() as usize).min(last);
    let i1 = (i0 + 1).min(last);
    let t = p - i0 as f64;
    frames[i0]
        .state
        .fold_angles
        .iter()
        .zip(&frames[i1].state.fold_angles)
        .map(|(a, b)| a + (b - a) * t)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::fold_state::FoldState;

    /// Trayectoria sintética de 4 frames con ángulos conocidos (2 creases).
    fn frames() -> Vec<FoldFrame> {
        [[0.0, 0.0], [0.1, -0.2], [0.2, -0.4], [0.3, -0.6]]
            .iter()
            .map(|a| FoldFrame {
                state: FoldState { fold_angles: a.to_vec() },
                positions: Vec::new(),
            })
            .collect()
    }

    /// GARANTIZA: el stepping desde posiciones ENTERAS avanza/retrocede de uno
    /// en uno y satura en ambos extremos (semántica original de ←/→ intacta).
    #[test]
    fn step_from_integer_positions_saturates() {
        assert_eq!(step_position(0.0, -3, 3), 0.0, "satura en 0");
        assert_eq!(step_position(0.0, 1, 3), 1.0);
        assert_eq!(step_position(2.0, 1, 3), 3.0);
        assert_eq!(step_position(3.0, 5, 3), 3.0, "satura en el último");
        assert_eq!(step_position(2.0, -1, 3), 1.0);
    }

    /// GARANTIZA: desde una posición FRACCIONAL, `+1` completa hasta el
    /// siguiente entero y `−1` cae al entero anterior (re-alineación con la
    /// rejilla de frames, coherente con el slider).
    #[test]
    fn step_from_fractional_realigns_to_grid() {
        assert_eq!(step_position(1.4, 1, 3), 2.0);
        assert_eq!(step_position(1.4, -1, 3), 1.0);
        assert_eq!(step_position(2.9, 1, 3), 3.0);
        assert_eq!(step_position(0.2, -1, 3), 0.0);
        // El ruido de float alrededor de un entero no cambia la semántica.
        assert_eq!(step_position(2.0 - 1e-9, 1, 3), 3.0);
        assert_eq!(step_position(2.0 + 1e-9, -1, 3), 1.0);
    }

    /// GARANTIZA: la interpolación devuelve EXACTAMENTE los ángulos del frame
    /// en posiciones enteras y el promedio en el punto medio; fuera de rango
    /// satura en los extremos.
    #[test]
    fn interpolation_matches_frames_and_midpoints() {
        let f = frames();
        assert_eq!(interpolate_fold_angles(&f, 0.0), vec![0.0, 0.0]);
        assert_eq!(interpolate_fold_angles(&f, 2.0), vec![0.2, -0.4]);
        let mid = interpolate_fold_angles(&f, 1.5);
        assert!((mid[0] - 0.15).abs() < 1e-12 && (mid[1] + 0.3).abs() < 1e-12);
        assert_eq!(interpolate_fold_angles(&f, -7.0), vec![0.0, 0.0], "satura por debajo");
        assert_eq!(interpolate_fold_angles(&f, 42.0), vec![0.3, -0.6], "satura por encima");
    }
}
