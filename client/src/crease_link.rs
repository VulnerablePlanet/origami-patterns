//! El ENLACE entre un pliegue del 3D y su trazo en el editor 2D.
//!
//! Un origamista arregla el PATRÓN, no el 3D: cuando el diagnóstico señala un
//! pliegue que no hace lo que debe, tiene que poder ir derecho a su trazo. Y al
//! revés, al seleccionar un trazo en el editor quiere ver qué hace en el papel.
//!
//! La correspondencia es GEOMÉTRICA porque no hay otra: el editor guarda
//! trazos largos y el patrón que pliega (`to_crease_pattern`) los parte por
//! cada intersección. Un pliegue del 3D es un TROZO de un trazo del editor; los
//! dos viven en las mismas coordenadas de papel.

/// Un segmento en coordenadas de PANTALLA (píxeles).
pub type ScreenSegment = ((f32, f32), (f32, f32));

/// Un segmento en coordenadas de PAPEL (las del editor y del patrón).
pub type PaperSegment = ((f64, f64), (f64, f64));

/// ¿Cae el pliegue `a → b` sobre el trazo `p1 → p2`? Sus dos extremos tienen
/// que estar sobre el segmento, a menos de `tol`.
pub fn crease_on_segment(
    a: (f64, f64),
    b: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    tol: f64,
) -> bool {
    let (dx, dy) = (p2.0 - p1.0, p2.1 - p1.1);
    let largo2 = dx * dx + dy * dy;
    if largo2 <= tol * tol {
        return false; // trazo degenerado: no contiene nada
    }
    let largo = largo2.sqrt();
    let sobre = |q: (f64, f64)| {
        let (qx, qy) = (q.0 - p1.0, q.1 - p1.1);
        // Distancia a la RECTA y posición a lo largo del segmento.
        let dist = (qx * dy - qy * dx).abs() / largo;
        let t = (qx * dx + qy * dy) / largo2;
        dist <= tol && t >= -tol / largo && t <= 1.0 + tol / largo
    };
    sobre(a) && sobre(b)
}

/// El segmento de pantalla más cercano a `cursor`, si está a `max_px` o menos.
/// Devuelve su índice en `segments`.
pub fn nearest_segment_px(
    cursor: (f32, f32),
    segments: &[ScreenSegment],
    max_px: f32,
) -> Option<usize> {
    let dist = |(a, b): ScreenSegment| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let largo2 = dx * dx + dy * dy;
        let t = if largo2 > 0.0 {
            (((cursor.0 - a.0) * dx + (cursor.1 - a.1) * dy) / largo2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (px, py) = (a.0 + t * dx, a.1 + t * dy);
        ((cursor.0 - px).powi(2) + (cursor.1 - py).powi(2)).sqrt()
    };
    segments
        .iter()
        .enumerate()
        .map(|(k, &s)| (k, dist(s)))
        .filter(|&(_, d)| d <= max_px)
        // El más cercano; ante empate, el primero (min_by es estable).
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(k, _)| k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: un trozo de un trazo cae sobre él (el editor guarda el trazo
    /// entero y el patrón lo parte por las intersecciones); un trozo de OTRO
    /// trazo, aunque sea paralelo y cercano o lo cruce, no.
    #[test]
    fn a_piece_of_a_stroke_lies_on_it_and_others_do_not() {
        let (p1, p2) = ((0.0, 0.0), (4.0, 4.0));
        let tol = 1e-6;
        assert!(crease_on_segment((1.0, 1.0), (2.0, 2.0), p1, p2, tol), "trozo interior");
        assert!(crease_on_segment((0.0, 0.0), (4.0, 4.0), p1, p2, tol), "el trazo entero");
        assert!(crease_on_segment((3.0, 3.0), (1.0, 1.0), p1, p2, tol), "al revés de sentido");
        assert!(!crease_on_segment((1.0, 1.1), (2.0, 2.1), p1, p2, tol), "paralelo y cerca");
        assert!(!crease_on_segment((0.0, 4.0), (4.0, 0.0), p1, p2, tol), "lo cruza");
        assert!(!crease_on_segment((3.0, 3.0), (5.0, 5.0), p1, p2, tol), "se sale por un extremo");
    }

    /// GARANTIZA: se elige el segmento MÁS CERCANO al cursor (por distancia al
    /// segmento, no a sus extremos), y nada si el más cercano queda lejos.
    #[test]
    fn the_nearest_segment_on_screen_is_picked_within_the_radius() {
        let segs = [((0.0, 0.0), (100.0, 0.0)), ((0.0, 20.0), (100.0, 20.0))];
        assert_eq!(nearest_segment_px((50.0, 4.0), &segs, 8.0), Some(0));
        assert_eq!(nearest_segment_px((50.0, 15.0), &segs, 8.0), Some(1));
        // A 10 px de los dos: con un radio que los alcance, gana el primero.
        assert_eq!(nearest_segment_px((50.0, 10.0), &segs, 12.0), Some(0), "empate: el primero");
        assert_eq!(nearest_segment_px((50.0, 60.0), &segs, 8.0), None, "lejos de todos");
        assert_eq!(nearest_segment_px((-30.0, 0.0), &segs, 8.0), None, "más allá del extremo");
    }
}
