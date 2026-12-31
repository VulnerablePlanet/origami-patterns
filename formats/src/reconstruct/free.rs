//! El lector sin rejilla: rectas en cualquier dirección y papel de cualquier forma convexa.

use super::curve;
use super::evidence::{unexplained_by, Ink};
use super::exact;
use super::graph::Graph;
use super::sheet::Sheet;
use super::solve::Line;
use super::trace::{Stroke, Tracer};

pub(super) struct FreeReader {
    tracer: Tracer,
}

/// Lo leído, en píxeles con la `y` hacia arriba.
pub(super) struct Drawing {
    /// Contorno del papel, en sentido antihorario.
    pub border: Vec<(f64, f64)>,
    pub lines: Vec<Line>,
    /// Parte de la tinta que no es de ninguna línea.
    pub unexplained: f64,
    /// Lo anterior más la parte de los vértices que no pueden plegarse: 0 es una lectura perfecta.
    pub doubt: f64,
}

impl FreeReader {
    pub fn new(ink: &Ink) -> FreeReader {
        FreeReader { tracer: Tracer::new(ink) }
    }

    pub fn progress(&self) -> (usize, usize) {
        self.tracer.progress()
    }

    /// Avanza `max_units`; `true` al terminar.
    pub fn step(&mut self, ink: &Ink, max_units: u64) -> bool {
        self.tracer.step(ink, max_units)
    }

    /// El dibujo, con todos los trazos ya seguidos. `None` = no hay papel.
    pub fn finish(self, ink: &Ink) -> Option<Drawing> {
        let width = self.tracer.width;
        let mut strokes: Vec<Stroke> = self.tracer.strokes;
        let mut sheet = Sheet::detect(ink, &strokes, width)?;
        // El borde de un papel redondo también es una curva, y no es un pliegue.
        strokes.retain(|s| !sheet.along_border(s, width));
        let curves = curve::find(ink, &mut strokes, width);
        let mut graph = Graph::build(ink, &sheet, &strokes, &curves, width);
        let edges = graph.edges.iter().map(|e| (graph.nodes[e.a].at, graph.nodes[e.b].at));
        let margin = (width / 2.0).ceil() as isize + 1;
        let unexplained = unexplained_by(ink, edges.chain(sheet.sides()), margin);
        let doubt = super::LEFT_OUT * unexplained + graph.crooked();
        exact::settle(&mut graph, &mut sheet);
        let up = |p: (f64, f64)| (p.0, -p.1);
        // Lo que acaba en una esquina del papel acaba justo en ella: por una millonésima, el motor
        // lo daría por fuera.
        let seated = |p: (f64, f64)| {
            let near = |c: &&(f64, f64)| (c.0 - p.0).hypot(c.1 - p.1) < 1e-6;
            up(sheet.corners.iter().find(near).copied().unwrap_or(p))
        };
        let lines: Vec<Line> = (graph.edges.iter())
            .map(|e| Line {
                a: seated(graph.nodes[e.a].at),
                b: seated(graph.nodes[e.b].at),
                kind: e.kind,
                weak: e.weak,
                curved: e.curved,
            })
            .collect();
        let mut border: Vec<(f64, f64)> = sheet.corners.iter().map(|&p| up(p)).collect();
        let n = border.len();
        let area: f64 = (0..n)
            .map(|i| {
                let (p, q) = (border[i], border[(i + 1) % n]);
                p.0 * q.1 - q.0 * p.1
            })
            .sum();
        if area < 0.0 {
            border.reverse();
        }
        Some(Drawing { border, lines, unexplained, doubt })
    }
}
