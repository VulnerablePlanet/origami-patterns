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

use bevy::math::Vec2;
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

// ---------------------------------------------------------------------------
// Fracción de plegado (slider de 2.4)
// ---------------------------------------------------------------------------

/// Fracción de plegado → posición fraccional: 0.0 = plano (frame 0),
/// 1.0 = target (último frame). Satura fuera de [0, 1].
pub fn fraction_to_position(fraction: f64, last_index: usize) -> f64 {
    fraction.clamp(0.0, 1.0) * last_index as f64
}

/// Posición fraccional → fracción de plegado en [0, 1] (inverso del anterior).
pub fn position_to_fraction(position: f64, last_index: usize) -> f64 {
    if last_index == 0 {
        return 0.0;
    }
    clamp_position(position, last_index) / last_index as f64
}

// ---------------------------------------------------------------------------
// Geometría de pantalla del slider (dibujado con gizmos, sin bevy_ui)
// ---------------------------------------------------------------------------

/// Margen lateral del track como fracción del ancho de la ventana.
pub const SLIDER_MARGIN_FRACTION: f32 = 0.15;
/// Altura del track sobre el borde inferior de la ventana, en píxeles.
pub const SLIDER_BOTTOM_OFFSET_PX: f32 = 40.0;
/// Banda vertical (y holgura horizontal) de captura del track, en píxeles.
pub const SLIDER_CAPTURE_PX: f32 = 14.0;

/// Track del slider en coordenadas de ventana (origen arriba-izquierda, Y
/// hacia abajo: la convención de `Window::cursor_position` de Bevy).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderTrack {
    pub start: Vec2,
    pub end: Vec2,
}

/// Track horizontal centrado cerca del borde inferior de la ventana.
pub fn slider_track(width: f32, height: f32) -> SliderTrack {
    let y = height - SLIDER_BOTTOM_OFFSET_PX;
    SliderTrack {
        start: Vec2::new(width * SLIDER_MARGIN_FRACTION, y),
        end: Vec2::new(width * (1.0 - SLIDER_MARGIN_FRACTION), y),
    }
}

/// Posición del handle sobre el track para una fracción dada.
pub fn slider_handle(track: &SliderTrack, fraction: f64) -> Vec2 {
    track.start.lerp(track.end, fraction.clamp(0.0, 1.0) as f32)
}

/// Fracción correspondiente a una x de cursor, saturada a los extremos del
/// track (durante el arrastre el cursor puede salirse del track sin soltarlo).
pub fn slider_drag_fraction(track: &SliderTrack, cursor_x: f32) -> f64 {
    let span = track.end.x - track.start.x;
    if span <= 0.0 {
        return 0.0;
    }
    (((cursor_x - track.start.x) / span).clamp(0.0, 1.0)) as f64
}

/// `Some(fracción)` si el cursor cae dentro de la banda de captura del track
/// (el gate de INICIO del gesto; una vez agarrado se usa `slider_drag_fraction`).
pub fn slider_grab_fraction(track: &SliderTrack, cursor: Vec2) -> Option<f64> {
    let within_y = (cursor.y - track.start.y).abs() <= SLIDER_CAPTURE_PX;
    let within_x = cursor.x >= track.start.x - SLIDER_CAPTURE_PX
        && cursor.x <= track.end.x + SLIDER_CAPTURE_PX;
    (within_y && within_x).then(|| slider_drag_fraction(track, cursor.x))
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

    /// GARANTIZA: ida-vuelta %↔posición con saturación en los extremos —
    /// 0 % = plano (posición 0), 100 % = target (último frame), las fracciones
    /// fuera de [0, 1] y las posiciones fuera de rango saturan, y el round-trip
    /// es la identidad dentro del rango (incluida la trayectoria de 1 frame).
    #[test]
    fn fraction_position_roundtrip_saturates() {
        let last = 100usize;
        assert_eq!(fraction_to_position(0.0, last), 0.0);
        assert_eq!(fraction_to_position(1.0, last), 100.0);
        assert_eq!(fraction_to_position(-0.3, last), 0.0, "satura por debajo");
        assert_eq!(fraction_to_position(1.7, last), 100.0, "satura por encima");
        assert_eq!(position_to_fraction(-5.0, last), 0.0);
        assert_eq!(position_to_fraction(400.0, last), 1.0);
        for f in [0.0, 0.25, 0.37, 0.5, 0.99, 1.0] {
            let p = fraction_to_position(f, last);
            assert!((position_to_fraction(p, last) - f).abs() < 1e-12, "round-trip de {f}");
        }
        // Trayectoria degenerada de un único frame: todo mapea a 0 sin división
        // por cero.
        assert_eq!(fraction_to_position(0.8, 0), 0.0);
        assert_eq!(position_to_fraction(0.0, 0), 0.0);
    }

    /// GARANTIZA: la geometría de pantalla del slider — el handle interpola el
    /// track, el agarre solo dentro de la banda de captura, y el arrastre
    /// satura la fracción a [0, 1] aunque el cursor se salga del track.
    #[test]
    fn slider_screen_mapping_and_capture_band() {
        let track = slider_track(1000.0, 800.0);
        assert_eq!(track.start, Vec2::new(150.0, 760.0));
        assert_eq!(track.end, Vec2::new(850.0, 760.0));
        // Handle: interpolación lineal del track.
        assert_eq!(slider_handle(&track, 0.0), track.start);
        assert_eq!(slider_handle(&track, 1.0), track.end);
        assert_eq!(slider_handle(&track, 0.5), Vec2::new(500.0, 760.0));
        // Round-trip handle → fracción.
        for f in [0.0, 0.2, 0.5, 0.9, 1.0] {
            let h = slider_handle(&track, f);
            assert!((slider_drag_fraction(&track, h.x) - f).abs() < 1e-6);
        }
        // Captura: dentro de la banda sí, fuera (vertical u horizontal) no.
        assert_eq!(slider_grab_fraction(&track, Vec2::new(500.0, 760.0)), Some(0.5));
        assert!(slider_grab_fraction(&track, Vec2::new(500.0, 760.0 + SLIDER_CAPTURE_PX + 1.0))
            .is_none());
        assert!(slider_grab_fraction(&track, Vec2::new(20.0, 760.0)).is_none());
        // Arrastre fuera del track: satura sin soltar el gesto.
        assert_eq!(slider_drag_fraction(&track, -50.0), 0.0);
        assert_eq!(slider_drag_fraction(&track, 2000.0), 1.0);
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
