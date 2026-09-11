//! Herramienta interactiva de plegado por axiomas (Fase 6.6, parte 2).
//!
//! Envuelve los resolvedores puros de [`crate::axioms`] en una máquina de
//! estados que la UI alimenta con clicks. Cada axioma declara su FIRMA — la
//! secuencia de entradas (punto o recta) que necesita — y la herramienta va
//! recogiéndolas en orden; cuando están todas, [`AxiomTool::solve`] devuelve
//! la(s) recta(s) de pliegue. El adaptador del client las recorta al papel
//! ([`crate::axioms::clip_to_paper`]) y las inserta como líneas de REFERENCIA
//! (decisión semántica nº3 del documento: geometría de construcción, nunca
//! pliegues), al estilo de ORIPA.
//!
//! El estado (axioma + picks) es puro y testeable headless: el client solo
//! traduce clicks a `push_point`/`push_line` y pinta el progreso.

use crate::axioms::{self, Line, Point};
use crate::document::{EditorDocument, ElementKind, GuideAxis};

/// Los siete axiomas de Huzita-Justin, en el orden canónico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axiom {
    /// O1 — recta por dos puntos.
    O1,
    /// O2 — pliega un punto sobre otro (mediatriz).
    O2,
    /// O3 — pliega una recta sobre otra (bisectrices).
    O3,
    /// O4 — pliega por un punto perpendicular a una recta.
    O4,
    /// O5 — pliega por un punto llevando otro punto sobre una recta.
    O5,
    /// O6 — lleva un punto a una recta y otro punto a otra recta a la vez.
    O6,
    /// O7 — pliega perpendicular a una recta llevando un punto a otra recta.
    O7,
    /// Incentro (7.4) — tres puntos → tres segmentos vértice→incentro.
    Incenter,
    /// Por valor (7.4) — un punto origen + longitud/ángulo del panel.
    ByValue,
}

/// Tipo de la siguiente entrada que la herramienta espera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    Point,
    Line,
}

/// Una entrada ya recogida por la herramienta.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    Point(Point),
    Line(Line),
}

/// Geometría que produce una construcción (7.4): una recta INFINITA (los
/// axiomas O1–O7, se recorta al papel) o un SEGMENTO concreto (incentro, por
/// valor — no se recorta).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Construction {
    Line(Line),
    Segment(Point, Point),
}

impl Axiom {
    /// Todas las construcciones para poblar la UI (axiomas + incentro + valor).
    pub const ALL: [Axiom; 9] = [
        Axiom::O1,
        Axiom::O2,
        Axiom::O3,
        Axiom::O4,
        Axiom::O5,
        Axiom::O6,
        Axiom::O7,
        Axiom::Incenter,
        Axiom::ByValue,
    ];

    /// Etiqueta corta para el botón.
    pub fn label(&self) -> &'static str {
        match self {
            Axiom::O1 => "O1",
            Axiom::O2 => "O2",
            Axiom::O3 => "O3",
            Axiom::O4 => "O4",
            Axiom::O5 => "O5",
            Axiom::O6 => "O6",
            Axiom::O7 => "O7",
            Axiom::Incenter => "Inc",
            Axiom::ByValue => "Val",
        }
    }

    /// Descripción de la construcción (tooltip / cabecera del panel).
    pub fn description(&self) -> &'static str {
        match self {
            Axiom::O1 => "Recta por dos puntos",
            Axiom::O2 => "Pliega un punto sobre otro",
            Axiom::O3 => "Pliega una recta sobre otra",
            Axiom::O4 => "Perpendicular a una recta por un punto",
            Axiom::O5 => "Lleva un punto a una recta, pivotando en otro punto",
            Axiom::O6 => "Lleva dos puntos a dos rectas a la vez",
            Axiom::O7 => "Perpendicular a una recta, llevando un punto a otra",
            Axiom::Incenter => "Incentro de tres puntos (tres segmentos)",
            Axiom::ByValue => "Segmento por longitud y ángulo desde un punto",
        }
    }

    /// Firma: la secuencia de entradas que consume, en orden.
    pub fn signature(&self) -> &'static [InputKind] {
        use InputKind::{Line, Point};
        match self {
            Axiom::O1 | Axiom::O2 => &[Point, Point],
            Axiom::O3 => &[Line, Line],
            Axiom::O4 => &[Point, Line],
            Axiom::O5 => &[Point, Point, Line],
            Axiom::O6 => &[Point, Line, Point, Line],
            Axiom::O7 => &[Point, Line, Line],
            Axiom::Incenter => &[Point, Point, Point],
            Axiom::ByValue => &[Point],
        }
    }

    /// Rótulo de la entrada `i` para guiar al usuario (`"punto pivote"`, etc.).
    pub fn input_label(&self, i: usize) -> &'static str {
        match (self, i) {
            (Axiom::O5, 0) => "punto pivote",
            (Axiom::O5, 1) => "punto a mover",
            (Axiom::O5, 2) => "recta destino",
            (Axiom::O6, 0) => "punto 1",
            (Axiom::O6, 1) => "recta destino 1",
            (Axiom::O6, 2) => "punto 2",
            (Axiom::O6, 3) => "recta destino 2",
            (Axiom::O7, 0) => "punto a mover",
            (Axiom::O7, 1) => "recta destino",
            (Axiom::O7, 2) => "recta de perpendicularidad",
            (Axiom::Incenter, 0) => "vértice 1",
            (Axiom::Incenter, 1) => "vértice 2",
            (Axiom::Incenter, 2) => "vértice 3",
            (Axiom::ByValue, 0) => "punto origen",
            (_, i) => match (self.signature().get(i), i) {
                (Some(InputKind::Point), 0) => "primer punto",
                (Some(InputKind::Point), _) => "segundo punto",
                (Some(InputKind::Line), 0) => "primera recta",
                (Some(InputKind::Line), _) => "segunda recta",
                _ => "listo",
            },
        }
    }
}

/// Estado de la herramienta: un axioma fijo, los picks acumulados y (para
/// `ByValue`) la longitud/ángulo del panel.
#[derive(Debug, Clone, PartialEq)]
pub struct AxiomTool {
    axiom: Axiom,
    picks: Vec<Pick>,
    value_length: f64,
    value_angle_deg: f64,
}

impl AxiomTool {
    /// Nueva herramienta para `axiom`, sin picks (valor por defecto 1×0°).
    pub fn new(axiom: Axiom) -> Self {
        AxiomTool { axiom, picks: Vec::new(), value_length: 1.0, value_angle_deg: 0.0 }
    }

    /// Fija longitud y ángulo (grados) de la entrada por valor (`ByValue`).
    pub fn set_value(&mut self, length: f64, angle_deg: f64) {
        self.value_length = length;
        self.value_angle_deg = angle_deg;
    }

    pub fn value_length(&self) -> f64 {
        self.value_length
    }

    pub fn value_angle_deg(&self) -> f64 {
        self.value_angle_deg
    }

    pub fn axiom(&self) -> Axiom {
        self.axiom
    }

    pub fn picks(&self) -> &[Pick] {
        &self.picks
    }

    /// Índice de la siguiente entrada a recoger (== nº de picks).
    fn cursor(&self) -> usize {
        self.picks.len()
    }

    /// Tipo de la siguiente entrada esperada, o `None` si ya está completa.
    pub fn next_input(&self) -> Option<InputKind> {
        self.axiom.signature().get(self.cursor()).copied()
    }

    /// `true` cuando se han recogido todas las entradas de la firma.
    pub fn is_ready(&self) -> bool {
        self.cursor() == self.axiom.signature().len()
    }

    /// Prompt para la UI: qué debe clicar ahora el usuario.
    pub fn prompt(&self) -> String {
        let sig = self.axiom.signature();
        match self.next_input() {
            None => "Completo — genera la referencia".to_string(),
            Some(kind) => {
                let noun = match kind {
                    InputKind::Point => "punto",
                    InputKind::Line => "recta",
                };
                format!(
                    "Clic en {} ({} — {} de {})",
                    self.axiom.input_label(self.cursor()),
                    noun,
                    self.cursor() + 1,
                    sig.len()
                )
            }
        }
    }

    /// Añade un punto. `false` (sin efecto) si la siguiente entrada no es un
    /// punto o la herramienta ya está completa.
    pub fn push_point(&mut self, p: Point) -> bool {
        if self.next_input() == Some(InputKind::Point) {
            self.picks.push(Pick::Point(p));
            true
        } else {
            false
        }
    }

    /// Añade una recta. `false` si la siguiente entrada no es una recta.
    pub fn push_line(&mut self, l: Line) -> bool {
        if self.next_input() == Some(InputKind::Line) {
            self.picks.push(Pick::Line(l));
            true
        } else {
            false
        }
    }

    /// Deshace el último pick. `false` si no había ninguno.
    pub fn undo(&mut self) -> bool {
        self.picks.pop().is_some()
    }

    /// Limpia los picks conservando el axioma (para repetir la construcción).
    pub fn reset(&mut self) {
        self.picks.clear();
    }

    /// Resuelve la construcción con las entradas recogidas. `Vec` vacío si aún
    /// no está completa o si no hay solución real (O5 sin corte, O6 sin
    /// tangente, incentro degenerado). O1–O7 dan RECTAS (se recortarán al
    /// papel); incentro y por-valor dan SEGMENTOS concretos.
    pub fn solve(&self) -> Vec<Construction> {
        if !self.is_ready() {
            return Vec::new();
        }
        let pt = |i: usize| match self.picks[i] {
            Pick::Point(p) => p,
            Pick::Line(_) => unreachable!("firma garantiza punto en {i}"),
        };
        let ln = |i: usize| match self.picks[i] {
            Pick::Line(l) => l,
            Pick::Point(_) => unreachable!("firma garantiza recta en {i}"),
        };
        let lines = |v: Vec<Line>| v.into_iter().map(Construction::Line).collect();
        match self.axiom {
            Axiom::O1 => axioms::o1(pt(0), pt(1)).into_iter().map(Construction::Line).collect(),
            Axiom::O2 => axioms::o2(pt(0), pt(1)).into_iter().map(Construction::Line).collect(),
            Axiom::O3 => lines(axioms::o3(ln(0), ln(1))),
            Axiom::O4 => axioms::o4(pt(0), ln(1)).into_iter().map(Construction::Line).collect(),
            Axiom::O5 => lines(axioms::o5(pt(0), pt(1), ln(2))),
            Axiom::O6 => lines(axioms::o6(pt(0), ln(1), pt(2), ln(3))),
            Axiom::O7 => {
                axioms::o7(pt(0), ln(1), ln(2)).into_iter().map(Construction::Line).collect()
            }
            Axiom::Incenter => match axioms::incenter(pt(0), pt(1), pt(2)) {
                Some(i) => vec![
                    Construction::Segment(pt(0), i),
                    Construction::Segment(pt(1), i),
                    Construction::Segment(pt(2), i),
                ],
                None => Vec::new(),
            },
            Axiom::ByValue => {
                match axioms::segment_by_value(pt(0), self.value_length, self.value_angle_deg) {
                    Some((a, b)) => vec![Construction::Segment(a, b)],
                    None => Vec::new(),
                }
            }
        }
    }
}

/// Distancia de un punto a un segmento cerrado `[a, b]`.
fn point_segment_distance(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-18 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

/// Recta bajo el cursor para la herramienta de axiomas: la más cercana a `p`
/// dentro de `radius`, considerando (en este orden de desempate por
/// proximidad real) los ELEMENTOS visibles del documento — creases y
/// referencias —, las GUÍAS y los BORDES del papel. Devuelve la recta INFINITA
/// que soporta ese objeto (los axiomas trabajan con rectas, no segmentos).
///
/// Que un borde del papel cuente es deliberado: «plegar por el borde» es el
/// gesto más común del origami. Las guías son rectas de diseño explícitas.
pub fn line_under_cursor(doc: &EditorDocument, p: Point, radius: f64) -> Option<Line> {
    let mut best: Option<(f64, Line)> = None;
    let mut consider = |a: Point, b: Point| {
        let d = point_segment_distance(p, a, b);
        if d <= radius && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
            if let Some(line) = Line::through(a, b) {
                best = Some((d, line));
            }
        }
    };

    for e in doc.elements() {
        if !doc.element_visible(e) {
            continue;
        }
        let (a, b) = e.kind.endpoints();
        match e.kind {
            ElementKind::Crease { .. } | ElementKind::Reference { .. } => consider(a, b),
        }
    }
    let (w, h) = doc.paper_extent();
    for g in doc.guides() {
        let (a, b) = match g.axis {
            GuideAxis::Vertical => ((g.position, 0.0), (g.position, h)),
            GuideAxis::Horizontal => ((0.0, g.position), (w, g.position)),
        };
        consider(a, b);
    }
    let outline = doc.paper_outline();
    for i in 0..outline.len() {
        consider(outline[i], outline[(i + 1) % outline.len()]);
    }
    best.map(|(_, l)| l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::planar::SegmentAssignment;

    #[test]
    fn signature_drives_the_state_machine() {
        let mut t = AxiomTool::new(Axiom::O4); // Point, Line
        assert_eq!(t.next_input(), Some(InputKind::Point));
        assert!(!t.push_line(Line::from_coeffs(0.0, 1.0, 0.0).unwrap())); // rechaza recta
        assert!(t.push_point((1.0, 1.0)));
        assert_eq!(t.next_input(), Some(InputKind::Line));
        assert!(!t.push_point((2.0, 2.0))); // rechaza punto
        assert!(t.push_line(Line::from_coeffs(0.0, 1.0, 0.0).unwrap()));
        assert!(t.is_ready());
        assert_eq!(t.next_input(), None);
    }

    #[test]
    fn undo_and_reset() {
        let mut t = AxiomTool::new(Axiom::O1);
        t.push_point((0.0, 0.0));
        assert_eq!(t.picks().len(), 1);
        assert!(t.undo());
        assert_eq!(t.picks().len(), 0);
        assert!(!t.undo());
        t.push_point((0.0, 0.0));
        t.reset();
        assert!(t.picks().is_empty());
        assert_eq!(t.axiom(), Axiom::O1);
    }

    #[test]
    fn solve_o2_is_perpendicular_bisector() {
        let mut t = AxiomTool::new(Axiom::O2);
        t.push_point((0.0, 0.0));
        t.push_point((2.0, 0.0));
        let sols = t.solve();
        assert_eq!(sols.len(), 1);
        match sols[0] {
            Construction::Line(l) => assert!(l.signed_distance((1.0, 5.0)).abs() < 1e-9), // x = 1
            Construction::Segment(..) => panic!("O2 produce una recta"),
        }
    }

    #[test]
    fn solve_empty_until_ready() {
        let mut t = AxiomTool::new(Axiom::O1);
        assert!(t.solve().is_empty());
        t.push_point((0.0, 0.0));
        assert!(t.solve().is_empty());
        t.push_point((1.0, 1.0));
        assert_eq!(t.solve().len(), 1);
    }

    #[test]
    fn solve_incenter_yields_three_segments_to_incenter() {
        let mut t = AxiomTool::new(Axiom::Incenter);
        t.push_point((0.0, 0.0));
        t.push_point((4.0, 0.0));
        t.push_point((0.0, 3.0));
        let sols = t.solve();
        assert_eq!(sols.len(), 3, "tres segmentos vértice→incentro");
        // Todos terminan en el incentro (1,1) del triángulo 3-4-5.
        for s in &sols {
            match s {
                Construction::Segment(_, i) => {
                    assert!((i.0 - 1.0).abs() < 1e-9 && (i.1 - 1.0).abs() < 1e-9)
                }
                Construction::Line(_) => panic!("el incentro produce segmentos"),
            }
        }
    }

    #[test]
    fn solve_by_value_uses_length_and_angle() {
        let mut t = AxiomTool::new(Axiom::ByValue);
        t.set_value(2.0, 90.0);
        t.push_point((1.0, 1.0));
        let sols = t.solve();
        assert_eq!(sols.len(), 1);
        match sols[0] {
            Construction::Segment(a, b) => {
                assert_eq!(a, (1.0, 1.0));
                assert!((b.0 - 1.0).abs() < 1e-9 && (b.1 - 3.0).abs() < 1e-9);
            }
            Construction::Line(_) => panic!("por valor produce un segmento"),
        }
    }

    #[test]
    fn line_under_cursor_picks_nearest_and_paper_edge() {
        let mut doc = EditorDocument::new(2.0, 8).unwrap();
        // Una crease horizontal en y = 1.
        doc.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Mountain).unwrap();
        // Cursor cerca de la crease → la recta y = 1.
        let l = line_under_cursor(&doc, (1.0, 0.98), 0.1).unwrap();
        assert!(l.signed_distance((0.5, 1.0)).abs() < 1e-9);
        // Cursor cerca del borde inferior (y = 0) → borde del papel.
        let edge = line_under_cursor(&doc, (1.0, 0.02), 0.1).unwrap();
        assert!(edge.signed_distance((1.7, 0.0)).abs() < 1e-9);
        // Cursor en el vacío → nada dentro del radio.
        assert!(line_under_cursor(&doc, (1.0, 0.5), 0.05).is_none());
    }
}
