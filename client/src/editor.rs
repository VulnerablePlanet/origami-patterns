//! Utilidades CLIENT-side del modo editor: layout de render y feedback de
//! construcción.
//!
//! El DOCUMENTO del editor vivió aquí como `EditorSketch` desde la Fase 4.1;
//! en la 6.1 se generalizó a `editor_core::document::EditorDocument` (capas,
//! grupos, guías, referencias, coordenadas crudas con el snap movido a la
//! herramienta — ver las decisiones documentadas en ese crate). Lo que queda
//! aquí es lo que es genuinamente del CLIENT:
//!
//! - los helpers de LAYOUT de render (papel del engine (x, y) → plano XZ de
//!   Bevy con y = 0 y la y del papel hacia −Z, mismo convenio que
//!   `view_transition`);
//! - el [`BuildFeedback`] del último "Construir 3D" (estado de UI, no de
//!   documento).
//!
//! El historial de undo/redo del documento sigue el patrón de `history.rs`
//! con un `History<EditorDocument>` SEPARADO del historial de plegado 3D
//! (misma decisión que en 4.1, ver el test de integración de este módulo).

use bevy::math::Vec3;
use editor_core::document::GuideAxis;

// ---------------------------------------------------------------------------
// Layout de render (mismo convenio que `view_transition::flat_layout_positions`:
// papel del engine (x, y) → "suelo" XZ de Bevy con y = 0)
// ---------------------------------------------------------------------------

/// Punto de papel (coordenadas del engine) desde un impacto del rayo del
/// cursor contra el plano y = 0 de render. Inverso exacto de
/// [`paper_point_to_render`].
pub fn paper_point_from_hit(hit: Vec3) -> (f64, f64) {
    (f64::from(hit.x), -f64::from(hit.z))
}

/// Punto de papel → posición de render sobre el plano del suelo.
///
/// ES LA FRONTERA documento→mundo, y la y se NIEGA aquí: la cámara cenital
/// tiene el «arriba» de pantalla en −Z, así que sin el signo la y del documento
/// bajaba en pantalla mientras los exports y el import de PNG la tratan hacia
/// arriba. Ninguna cámara lo arregla (un reflejo no es una rotación): tiene que
/// ser el mapeo. Todo lo que pasa de papel a mundo pasa por aquí o por
/// `fold_model::engine_to_render`, que comparte el convenio.
pub fn paper_point_to_render(p: (f64, f64)) -> Vec3 {
    Vec3::new(p.0 as f32, 0.0, -p.1 as f32)
}

/// Esquinas del papel en coordenadas de render (para dibujar el contorno y
/// encuadrar la cámara cenital del modo editor con `top_down_orbit`).
pub fn paper_corners_layout(paper_size: f64) -> [Vec3; 4] {
    let s = paper_size;
    [(0.0, 0.0), (s, 0.0), (s, s), (0.0, s)].map(paper_point_to_render)
}

/// Pares (inicio, fin) de las líneas INTERIORES de la rejilla de snap en
/// coordenadas de render (el contorno lo dibujan las esquinas, no la rejilla).
pub fn grid_lines_layout(paper_size: f64, divisions: u32) -> Vec<(Vec3, Vec3)> {
    let step = Some(paper_size / f64::from(divisions.max(1)));
    grid_lines_layout_extent((paper_size, paper_size), step, step)
}

/// Variante para papel de extensión rectangular (papel poligonal de 6.1: la
/// rejilla cubre el bounding box; con papel cóncavo algunas líneas cruzan
/// fuera del polígono — cosmético y documentado, el snap de rejilla sigue
/// siendo el mismo paso en todo el plano).
pub fn grid_lines_layout_extent(
    extent: (f64, f64),
    step_x: Option<f64>,
    step_y: Option<f64>,
) -> Vec<(Vec3, Vec3)> {
    let (w, h) = extent;
    let mut lines = Vec::new();
    let segment = |a, b| (paper_point_to_render(a), paper_point_to_render(b));
    // Cada familia con SU paso: las columnas parten el ancho y las filas el alto,
    // y una puede estar activa sin la otra.
    if let Some(sx) = step_x.filter(|s| *s > 0.0) {
        let mut x = sx;
        while x < w - sx * 0.5 {
            lines.push(segment((x, 0.0), (x, h)));
            x += sx;
        }
    }
    if let Some(sy) = step_y.filter(|s| *s > 0.0) {
        let mut y = sy;
        while y < h - sy * 0.5 {
            lines.push(segment((0.0, y), (w, y)));
            y += sy;
        }
    }
    lines
}

/// Líneas de la familia de DIAGONALES a 45° (7.1), recortadas al bounding box
/// del papel. Ambas pendientes (±1) por los nodos de la rejilla: sus cruces son
/// los CENTROS de celda (los vértices virtuales que aporta la diagonal 45°).
pub fn grid_diagonals_layout_extent(extent: (f64, f64), step: f64) -> Vec<(Vec3, Vec3)> {
    let (w, h) = extent;
    let mut lines = Vec::new();
    if step <= 0.0 {
        return lines;
    }
    // Recorta `y = sign·x + c` al rectángulo [0,w]×[0,h]; devuelve el segmento
    // por su rango de x válido (None si no lo cruza con longitud > 0).
    let clip = |c: f64, sign: f64| -> Option<(Vec3, Vec3)> {
        let (lo, hi) = if sign > 0.0 {
            // y = x + c ∈ [0,h]  →  x ∈ [-c, h-c]
            ((-c).max(0.0), (h - c).min(w))
        } else {
            // y = -x + c ∈ [0,h] →  x ∈ [c-h, c]
            ((c - h).max(0.0), c.min(w))
        };
        if hi - lo <= step * 1e-6 {
            return None;
        }
        let y = |x: f64| if sign > 0.0 { x + c } else { -x + c };
        Some((paper_point_to_render((lo, y(lo))), paper_point_to_render((hi, y(hi)))))
    };
    // c = m·step para cada familia (rango que cubre el rectángulo).
    let m_lo = (-w / step).floor() as i64;
    let m_hi = (h / step).ceil() as i64;
    for m in m_lo..=m_hi {
        if let Some(seg) = clip(m as f64 * step, 1.0) {
            lines.push(seg);
        }
    }
    let n_hi = ((w + h) / step).ceil() as i64;
    for m in 0..=n_hi {
        if let Some(seg) = clip(m as f64 * step, -1.0) {
            lines.push(seg);
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// Feedback de la construcción 3D
// ---------------------------------------------------------------------------

/// Resultado del último intento de "Construir 3D" (tecla Enter / botón),
/// CONSULTABLE por la UI (color del botón, barra de estado; el diálogo fino
/// por violación llega en 6.3). Un rechazo NUNCA cambia de documento: el
/// documento del editor queda intacto para corregirlo.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum BuildFeedback {
    /// Sin intento pendiente (estado inicial, o el documento cambió desde el
    /// último intento y el veredicto anterior ya no describe el dibujo).
    #[default]
    Idle,
    /// El intento falló; el motivo es explicable en términos del trazado
    /// (error de `planar`, veredicto de `validate_crease_pattern` o fallo de
    /// trayectoria).
    Rejected(String),
    /// El intento SALIÓ ADELANTE pero con una salvedad que el usuario debe
    /// conocer. Existe porque faltaba el escalón intermedio: un plegado por
    /// FÍSICA de un patrón que incumple Maekawa funciona —hay papel en pantalla,
    /// se pliega con la rueda— y sin embargo se anunciaba como «rechazado».
    /// Etiquetar de fallo algo que funcionó enseña al usuario a IGNORAR los
    /// avisos, que es justo lo contrario de lo que queremos.
    Warning(String),
    /// El último intento construyó y cargó el documento 3D.
    Built,
    /// Hay un intento EN VUELO: validación y trayectoria corren en segundo
    /// plano (ver `build_task`). La barra de estado lo dice con un spinner.
    Computing,
}

impl BuildFeedback {
    pub fn is_rejected(&self) -> bool {
        matches!(self, BuildFeedback::Rejected(_))
    }
}

/// Punto del TIRADOR DE ROTACIÓN en coordenadas de papel: la esquina superior
/// derecha del papel, separada hacia AFUERA por la diagonal.
///
/// Va fuera de la hoja a propósito (no tapa el dibujo) y se separa en función de
/// la semiextensión de la VISTA, así que conserva su tamaño aparente con
/// cualquier zoom. Es puro: la posición solo depende del papel y del zoom.
pub fn rotate_handle_point(
    paper_extent: (f64, f64),
    view_half_extent: f64,
    gap: f64,
) -> (f64, f64) {
    let (w, h) = paper_extent;
    let d = view_half_extent * gap;
    (w + d, h + d)
}

/// ¿Un arrastre que empieza en `p` debe crear una GUÍA, y de qué eje?
///
/// La banda de regla rodea el papel POR FUERA, pero deja una ZONA MUERTA pegada
/// al borde: ahí el clic es de la HERRAMIENTA, no de la regla. Sin esa zona, un
/// pliegue que arranca en el borde del papel —el caso más común del origami: casi
/// todo pliegue nace en un borde o una esquina— salía convertido en guía en cuanto
/// el cursor caía un píxel fuera. El snap ya recorta ese punto al papel, así que
/// el trazo empieza exactamente en el borde, que es lo que el usuario pedía.
///
/// `None` = no es zona de regla (clic para la herramienta). Las esquinas, donde
/// las dos bandas coinciden, también devuelven `None`: el eje sería ambiguo.
pub fn guide_band_axis(
    p: (f64, f64),
    extent: (f64, f64),
    band: f64,
    dead_zone: f64,
) -> Option<GuideAxis> {
    let (w, h) = extent;
    let in_x = (p.0 < -dead_zone && p.0 >= -band) || (p.0 > w + dead_zone && p.0 <= w + band);
    let in_y = (p.1 < -dead_zone && p.1 >= -band) || (p.1 > h + dead_zone && p.1 <= h + band);
    match (in_x, in_y) {
        (true, false) => Some(GuideAxis::Vertical),
        (false, true) => Some(GuideAxis::Horizontal),
        _ => None,
    }
}

/// ¿Cae el punto en el LIENZO, más allá del papel y de su banda de regla?
///
/// Ahí el botón izquierdo mueve la CÁMARA — la «manito» de cualquier editor de
/// dibujo. Antes ese arrastre solo existía con el botón central o con Espacio,
/// que son gestos que hay que conocer; encuadrar el papel obligaba a ir a
/// buscarlos o a pelearse con la rueda.
///
/// Fuera de la banda no hay nada más que reclame el puntero, así que la manito
/// no le quita el gesto a nadie: el papel es de la herramienta, la banda es de
/// las guías y el lienzo es de la cámara. Y de paso arregla algo que estaba mal
/// de por sí — un trazo empezado en mitad del lienzo se recortaba al papel y
/// aparecía pegado a un borde, sin que nadie lo hubiera dibujado ahí.
pub fn pointer_in_pan_zone(p: (f64, f64), extent: (f64, f64), band: f64) -> bool {
    let (w, h) = extent;
    p.0 < -band || p.0 > w + band || p.1 < -band || p.1 > h + band
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{History, DEFAULT_CAPACITY};
    use editor_core::document::EditorDocument;
    use engine::planar::SegmentAssignment;

    /// GARANTIZA: los helpers de layout usan el MISMO convenio de render que
    /// `view_transition::flat_layout_positions` (papel en el plano XZ, y = 0)
    /// y el roundtrip cursor→papel→render es la identidad sobre el plano.
    #[test]
    fn layout_helpers_share_render_convention() {
        let corners = paper_corners_layout(2.0);
        assert!(corners.iter().all(|c| c.y == 0.0), "el papel vive en y = 0");
        // La y del documento va a −Z: la cámara cenital tiene el «arriba» en −Z.
        assert_eq!(corners[2], Vec3::new(2.0, 0.0, -2.0));
        assert_eq!(paper_point_from_hit(Vec3::new(0.5, 0.0, -1.25)), (0.5, 1.25));
        assert_eq!(paper_point_to_render((0.5, 1.25)), Vec3::new(0.5, 0.0, -1.25));
        // Rejilla 8×8: 7 líneas verticales + 7 horizontales, todas en y = 0.
        let grid = grid_lines_layout(2.0, 8);
        assert_eq!(grid.len(), 14);
        assert!(grid.iter().all(|(a, b)| a.y == 0.0 && b.y == 0.0));
        // Con 1 división no hay líneas interiores (solo el contorno).
        assert!(grid_lines_layout(2.0, 1).is_empty());
    }

    /// GARANTIZA (7.1): las diagonales 45° viven en y=0, se recortan al papel
    /// (sus extremos dentro del bbox) y tienen pendiente ±1.
    #[test]
    fn diagonals_are_clipped_and_45_degrees() {
        let diags = grid_diagonals_layout_extent((2.0, 2.0), 0.5);
        assert!(!diags.is_empty());
        for (a, b) in &diags {
            assert!(a.y == 0.0 && b.y == 0.0, "en el plano del papel");
            for p in [a, b] {
                assert!(p.x >= -1e-4 && p.x <= 2.0 + 1e-4, "x dentro del papel: {}", p.x);
                assert!(-p.z >= -1e-4 && -p.z <= 2.0 + 1e-4, "y dentro del papel: {}", -p.z);
            }
            let (dx, dz) = (b.x - a.x, b.z - a.z);
            assert!((dx.abs() - dz.abs()).abs() < 1e-4, "pendiente ±1 (|dx|=|dz|)");
        }
    }

    /// GARANTIZA la integración documento↔historial heredada de 4.1 (misma
    /// granularidad de gesto): cada mutación efectiva registra UNA entrada
    /// vía `push_if_changed`, un gesto sin efecto no consume historial, y
    /// undo/redo restauran clones EXACTOS del documento (elementos e IDs).
    #[test]
    fn history_integration_with_gesture_granularity() {
        let mut doc = EditorDocument::default();
        let mut history = History::new(doc.clone(), DEFAULT_CAPACITY);

        doc.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        assert!(history.push_if_changed(doc.clone()));

        // Gesto sin efecto (degenerado): el documento no cambió ⇒ sin entrada.
        assert_eq!(doc.add_crease((0.1, 0.1), (0.1, 0.1), SegmentAssignment::Valley), Ok(None));
        assert!(!history.push_if_changed(doc.clone()));

        doc.toggle_assignment_near((1.0, 1.0), 0.1).unwrap();
        assert!(history.push_if_changed(doc.clone()));

        // Undo: vuelve al estado con la diagonal montaña, bit a bit.
        let restored = history.undo().expect("hay algo que deshacer").clone();
        match restored.elements()[0].kind {
            editor_core::document::ElementKind::Crease { assignment, .. } => {
                assert_eq!(assignment, SegmentAssignment::Mountain)
            }
            _ => unreachable!(),
        }
        // Redo: recupera la reasignación exacta.
        let redone = history.redo().expect("hay rama de redo").clone();
        assert_eq!(redone, doc, "el snapshot restaurado ES el documento actual");
    }

    // --- Banda de regla vs trazos desde el borde (zona muerta) --------------

    const BAND_EXT: (f64, f64) = (2.0, 2.0);
    const BAND: f64 = 0.12;
    const DEAD: f64 = 0.04;

    /// GARANTIZA: empezar un trazo EN el borde o la esquina del papel NO crea
    /// una guía. Es el gesto más común del origami —casi todo pliegue nace en un
    /// borde— y antes se lo comía la banda de regla en cuanto el cursor caía un
    /// píxel fuera del papel.
    #[test]
    fn strokes_from_the_paper_edge_are_not_guides() {
        for p in [(0.0, 1.0), (2.0, 1.0), (1.0, 0.0), (1.0, 2.0), (0.0, 0.0), (2.0, 2.0)] {
            assert_eq!(guide_band_axis(p, BAND_EXT, BAND, DEAD), None, "borde {p:?}");
        }
        // Tampoco justo fuera: la zona muerta es del dibujo, no de la regla.
        assert_eq!(guide_band_axis((-0.02, 1.0), BAND_EXT, BAND, DEAD), None);
        assert_eq!(guide_band_axis((1.0, -0.02), BAND_EXT, BAND, DEAD), None);
    }

    /// GARANTIZA: la regla sigue creando guías claramente fuera del papel, con
    /// el eje que corresponde al lado por el que se arrastra.
    #[test]
    fn guides_still_come_from_the_ruler_band() {
        use editor_core::document::GuideAxis::{Horizontal, Vertical};
        assert_eq!(guide_band_axis((-0.08, 1.0), BAND_EXT, BAND, DEAD), Some(Vertical));
        assert_eq!(guide_band_axis((2.08, 1.0), BAND_EXT, BAND, DEAD), Some(Vertical));
        assert_eq!(guide_band_axis((1.0, -0.08), BAND_EXT, BAND, DEAD), Some(Horizontal));
        assert_eq!(guide_band_axis((1.0, 2.08), BAND_EXT, BAND, DEAD), Some(Horizontal));
        assert_eq!(guide_band_axis((-1.0, 1.0), BAND_EXT, BAND, DEAD), None, "lejos: nada");
        // Esquina diagonal: las dos bandas coinciden, el eje sería ambiguo.
        assert_eq!(guide_band_axis((-0.08, -0.08), BAND_EXT, BAND, DEAD), None);
    }

    /// GARANTIZA que el LIENZO —más allá del papel y de su banda de regla— es
    /// zona de CÁMARA, y que el papel y la banda no lo son.
    ///
    /// Las tres capas tienen dueño y no se pisan: el papel es de la herramienta,
    /// la banda es de las guías y el lienzo es de la manito. Si esta frontera se
    /// moviera, o la manito se comería el gesto de dibujar en el borde —el más
    /// común del origami— o las guías dejarían de poder crearse.
    #[test]
    fn the_canvas_beyond_the_ruler_band_belongs_to_the_camera() {
        let extent = (2.0, 2.0);
        let band = 0.16; // 8 % de 2.0, como en el editor

        // Dentro del papel: de la herramienta.
        assert!(!pointer_in_pan_zone((1.0, 1.0), extent, band));
        assert!(!pointer_in_pan_zone((0.0, 0.0), extent, band), "la esquina es papel");
        // En la banda de regla: de las guías.
        assert!(!pointer_in_pan_zone((-0.10, 1.0), extent, band));
        assert!(!pointer_in_pan_zone((1.0, 2.10), extent, band));
        // Más allá: de la cámara.
        assert!(pointer_in_pan_zone((-0.30, 1.0), extent, band));
        assert!(pointer_in_pan_zone((2.40, 1.0), extent, band));
        assert!(pointer_in_pan_zone((1.0, -0.30), extent, band));
        assert!(pointer_in_pan_zone((1.0, 2.40), extent, band));
    }

    /// GARANTIZA que la manito y las guías no se solapan: todo punto que crea
    /// guía queda FUERA de la zona de cámara.
    ///
    /// Es la mitad que evita la regresión silenciosa — una manito demasiado
    /// ancha se tragaría la banda y las guías dejarían de existir sin que
    /// ningún test se quejara.
    #[test]
    fn the_hand_never_steals_the_guide_band() {
        let extent = (2.0, 2.0);
        let (band, dead) = (0.12, 0.04);
        let total = band + dead;
        for k in 0..40 {
            let t = k as f64 / 39.0;
            for p in [
                (-(dead + t * band) - 1e-9, 1.0),
                (2.0 + dead + t * band + 1e-9, 1.0),
                (1.0, -(dead + t * band) - 1e-9),
            ] {
                if guide_band_axis(p, extent, total, dead).is_some() {
                    assert!(
                        !pointer_in_pan_zone(p, extent, total),
                        "{p:?} crea guia Y panea: los dos gestos se pisan"
                    );
                }
            }
        }
    }
}
