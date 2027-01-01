//! CURVAS: pliegues y bordes curvos que se retocan moviendo sus puntos.
//!
//! Una curva guarda los puntos por los que pasa y cómo se repite. De ahí salen TRAMOS rectos
//! cortos, que son pliegues como los demás: el motor, los exportadores y los agentes no saben nada
//! de curvas. El documento recuerda qué tramos son de cada una ([`Curve::pieces`]) y al cambiarla
//! los rehace.
//!
//! La curva manda mientras sus tramos sean los que ella dibuja. Si algo los edita por su cuenta
//! (mover un extremo, borrar uno), quedan como trazos sueltos y ella deja de contar, sin que nadie
//! tenga que borrarla: ver [`EditorDocument::curves`].

use crate::document::{EditorDocument, Element, ElementId, ElementKind, Paper, StrokeInfo};
use crate::paper_cut::{signed_area, Point};
use crate::round::{at_angle, exit_point, inside_paper, Radial, Stroke};
use engine::planar::SegmentAssignment;
use std::f64::consts::TAU;

pub type CurveId = u64;

pub const MAX_POINTS: usize = 200;
pub const MAX_COPIES: u32 = 64;
pub const MAX_INNER: u32 = 32;

/// Lo que un tramo puede separarse de la curva, relativo al tamaño de esta. Un círculo sale con
/// unos 50 tramos.
const FLATNESS: f64 = 1e-3;
/// Lo que puede girar la curva dentro de un tramo, en radianes.
const TURN: f64 = 0.2;
/// A esta distancia (relativa) dos puntos son el mismo.
const SAME: f64 = 1e-7;
/// Aire alrededor de una curva que deja de ser el borde de la hoja.
const MARGIN: f64 = 1.2;
/// Los tramos de un círculo, o los que hagan falta por encima para que cada radio acabe en un
/// vértice.
const CIRCLE_PARTS: u32 = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CurveShape {
    /// De un extremo al otro.
    Open,
    /// Vuelve al primer punto.
    Closed,
    /// Una sola curva cerrada que rodea el centro y pasa por los puntos y todas sus copias.
    Around,
    /// FORMA: polígono regular de [`Curve::copies`] lados con una esquina en su único punto.
    Polygon,
    /// FORMA: círculo por su único punto, con [`Curve::copies`] radios si los lleva.
    Circle,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Curve {
    /// Lo pone el documento.
    #[serde(default)]
    pub id: CurveId,
    pub points: Vec<Point>,
    pub shape: CurveShape,
    /// Monte o valle de la curva de fuera. Hacia dentro se van alternando.
    pub pen: SegmentAssignment,
    /// Centro de las repeticiones.
    pub center: Point,
    /// Hacia dónde mira el eje de simetría, en radianes desde arriba.
    #[serde(default)]
    pub axis: f64,
    /// Cuántas veces se repite alrededor del centro (1 = ninguna).
    pub copies: u32,
    pub mirror: bool,
    /// Copias a escala hacia dentro. Solo en curvas cerradas.
    pub inner: u32,
    /// Un radio entre cada dos copias (en una forma, a cada esquina), que cambia de monte a valle
    /// en cada curva. Solo en las que rodean su centro.
    pub spokes: bool,
    /// La curva de fuera es el borde de la hoja, no un pliegue. Solo en curvas cerradas.
    pub edge: bool,
    #[serde(default)]
    pieces: Vec<ElementId>,
}

/// Dónde se ve un punto de la curva: él mismo o una de sus copias.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Handle {
    pub at: Point,
    /// Cuál de [`Curve::points`].
    pub point: usize,
    pub copy: u32,
    pub flipped: bool,
}

impl Handle {
    /// ¿Es el punto que se dibujó, y no una copia?
    pub fn is_main(&self) -> bool {
        self.copy == 0 && !self.flipped
    }
}

/// Lo que dibuja una curva.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawn {
    pub strokes: Vec<(Stroke, SegmentAssignment)>,
    /// El borde de la hoja, si la curva lo es.
    pub edge: Option<Vec<Point>>,
}

fn dist(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn angle_of(center: Point, p: Point) -> f64 {
    (p.1 - center.1).atan2(p.0 - center.0) - std::f64::consts::FRAC_PI_2
}

fn flip(pen: SegmentAssignment) -> SegmentAssignment {
    match pen {
        SegmentAssignment::Mountain => SegmentAssignment::Valley,
        SegmentAssignment::Valley => SegmentAssignment::Mountain,
        other => other,
    }
}

impl Curve {
    /// Una curva suelta por `points`, sin repetir.
    pub fn new(points: Vec<Point>, shape: CurveShape, pen: SegmentAssignment) -> Curve {
        Curve {
            id: 0,
            points,
            shape,
            pen,
            center: (0.0, 0.0),
            axis: 0.0,
            copies: 1,
            mirror: false,
            inner: 0,
            spokes: false,
            edge: false,
            pieces: Vec::new(),
        }
    }

    /// Un polígono regular de `sides` lados con una esquina en `corner`.
    pub fn polygon(center: Point, corner: Point, sides: u32, pen: SegmentAssignment) -> Curve {
        let one = Curve::new(vec![corner], CurveShape::Polygon, pen);
        Curve { center, copies: sides, ..one }
    }

    /// Un círculo que pasa por `through`, con sitio para `spokes` radios.
    pub fn circle(center: Point, through: Point, spokes: u32, pen: SegmentAssignment) -> Curve {
        let one = Curve::new(vec![through], CurveShape::Circle, pen);
        Curve { center, copies: spokes.max(1), ..one }
    }

    /// ¿Es una forma (polígono o círculo) y no una curva por puntos?
    pub fn is_shape(&self) -> bool {
        matches!(self.shape, CurveShape::Polygon | CurveShape::Circle)
    }

    /// La medida de una forma: el lado del polígono o el radio del círculo.
    pub fn size(&self) -> f64 {
        self.reach() * self.size_per_radius()
    }

    /// La medida de una forma de radio 1.
    fn size_per_radius(&self) -> f64 {
        match self.shape {
            CurveShape::Polygon => 2.0 * (self.step() / 2.0).sin(),
            _ => 1.0,
        }
    }

    /// Le da a una forma esa medida, sin moverla ni girarla.
    pub fn set_size(&mut self, size: f64) {
        let radius = size / self.size_per_radius();
        for p in &mut self.points {
            *p = at_angle(self.center, radius, angle_of(self.center, *p));
        }
    }

    /// Lleva la curva entera, con su centro, a otro sitio.
    pub fn move_to(&mut self, center: Point) {
        let by = (center.0 - self.center.0, center.1 - self.center.1);
        self.points.iter_mut().for_each(|p| *p = (p.0 + by.0, p.1 + by.1));
        self.center = center;
    }

    /// La forma y sus copias alrededor de un centro, sin las que caen encima de otra.
    pub fn around(&self, radial: &Radial) -> Vec<Curve> {
        let near = SAME * self.reach();
        let mut out: Vec<Curve> = Vec::new();
        for (center, p) in radial.copies_of(self.center, self.points[0]) {
            let copy = Curve { center, points: vec![p], ..self.clone() };
            let corners = copy.handles();
            let same = |c: &Curve| {
                let old = c.handles();
                dist(c.center, center) <= near
                    && (self.shape == CurveShape::Circle
                        || corners.iter().all(|h| old.iter().any(|o| dist(o.at, h.at) <= near)))
            };
            if !out.iter().any(same) {
                out.push(copy);
            }
        }
        out
    }

    /// Una curva de `copies` puntas alrededor de `center`, para empezar a darle forma: la punta a
    /// `radius` y el lado, más metido y casi recto.
    pub fn rosette(center: Point, radius: f64, copies: u32, pen: SegmentAssignment) -> Curve {
        let half = TAU / f64::from(2 * copies.max(2));
        let side = radius * (0.4 + 0.6 * half.cos());
        let points = vec![
            at_angle(center, radius, 0.0),
            at_angle(center, (radius + side) / 2.0, half / 2.0),
            at_angle(center, side, half),
        ];
        let copies = copies.clamp(2, MAX_COPIES);
        Curve {
            center,
            copies,
            mirror: true,
            inner: 2,
            spokes: true,
            ..Curve::new(points, CurveShape::Around, pen)
        }
    }

    /// Cambia cuántas veces se repite. En la que da la vuelta, los puntos se reparten en el ángulo
    /// que le queda a cada copia: si no, se montarían con los de las copias de al lado.
    pub fn repeat(&mut self, copies: u32) {
        let old = self.step();
        self.copies = copies;
        if self.shape == CurveShape::Around {
            let k = self.step() / old;
            let (center, axis) = (self.center, self.axis);
            for p in &mut self.points {
                let a = angle_of(center, *p) - axis;
                *p = at_angle(center, dist(center, *p), axis + a * k);
            }
        }
    }

    /// Cambia montes por valles.
    pub fn invert(&mut self) {
        self.pen = flip(self.pen);
    }

    pub fn is_closed(&self) -> bool {
        self.shape != CurveShape::Open
    }

    /// Los tramos que dejó en el documento.
    pub fn pieces(&self) -> &[ElementId] {
        &self.pieces
    }

    fn step(&self) -> f64 {
        TAU / f64::from(self.copies.max(1))
    }

    /// La copia `copy` de un punto, reflejada en el eje si `flipped`.
    fn image(&self, p: Point, copy: u32, flipped: bool) -> Point {
        if copy == 0 && !flipped {
            return p;
        }
        let a = angle_of(self.center, p);
        let a = if flipped { 2.0 * self.axis - a } else { a };
        at_angle(self.center, dist(self.center, p), a + self.step() * f64::from(copy))
    }

    /// Dónde está el punto cuya copia es `p`.
    fn source(&self, p: Point, copy: u32, flipped: bool) -> Point {
        if copy == 0 && !flipped {
            return p;
        }
        let a = angle_of(self.center, p) - self.step() * f64::from(copy);
        let a = if flipped { 2.0 * self.axis - a } else { a };
        at_angle(self.center, dist(self.center, p), a)
    }

    fn images(&self) -> impl Iterator<Item = (u32, bool)> {
        // Las de un círculo son sus radios, no copias de su punto.
        let copies = if self.shape == CurveShape::Circle { 1 } else { self.copies.max(1) };
        let flips: &[bool] = if self.mirror { &[false, true] } else { &[false] };
        flips.iter().flat_map(move |&f| (0..copies).map(move |k| (k, f)))
    }

    /// Los puntos y sus copias, sin repetir las que caen en el mismo sitio. Los que se dibujaron
    /// van primero.
    pub fn handles(&self) -> Vec<Handle> {
        let near = SAME * self.reach();
        let mut out: Vec<Handle> = Vec::new();
        for (copy, flipped) in self.images() {
            for (point, &p) in self.points.iter().enumerate() {
                let at = self.image(p, copy, flipped);
                if copy == 0 && !flipped || out.iter().all(|h| dist(h.at, at) > near) {
                    out.push(Handle { at, point, copy, flipped });
                }
            }
        }
        out
    }

    /// ¿Es una sola línea alrededor de su centro?
    fn surrounds(&self) -> bool {
        self.shape == CurveShape::Around || self.is_shape()
    }

    /// Lo grande que es: de ahí salen las tolerancias, para que no dependan del papel.
    fn reach(&self) -> f64 {
        let from = if self.surrounds() {
            self.center
        } else {
            self.points.first().copied().unwrap_or_default()
        };
        self.points.iter().map(|&p| dist(from, p)).fold(f64::MIN_POSITIVE, f64::max)
    }

    /// Lleva el punto de `handle`, sea él o una copia, a `to`. A menos de `pull` del eje del
    /// espejo se queda en él: dos puntos casi juntos harían un pico.
    pub fn move_handle(&mut self, handle: &Handle, to: Point, pull: f64) {
        let p = self.source(to, handle.copy, handle.flipped);
        self.points[handle.point] = self.on_axis(p, pull);
    }

    /// `p`, llevado al eje del espejo si le queda a menos de `pull`.
    pub fn on_axis(&self, p: Point, pull: f64) -> Point {
        if !self.mirror {
            return p;
        }
        let (r, a) = (dist(self.center, p), angle_of(self.center, p) - self.axis);
        let half = self.step() / 2.0;
        let axis = (a / half).round() * half;
        if r * (a - axis).abs() < pull {
            at_angle(self.center, r, axis + self.axis)
        } else {
            p
        }
    }

    /// Añade un punto en `at`, que está sobre la curva o sobre una de sus copias, y devuelve cómo
    /// agarrarlo. `None` si ya no caben más.
    pub fn insert_point(&mut self, at: Point, pull: f64) -> Option<Handle> {
        if self.points.len() >= MAX_POINTS {
            return None;
        }
        if self.shape == CurveShape::Around {
            // El orden lo pone el ángulo.
            self.points.push(self.on_axis(at, pull));
            return Some(Handle { at, point: self.points.len() - 1, copy: 0, flipped: false });
        }
        // El tramo más cercano, en cualquiera de las copias.
        let mut best: Option<(f64, usize, u32, bool)> = None;
        for (copy, flipped) in self.images() {
            let p = self.source(at, copy, flipped);
            for (span, line) in spans(&self.points, self.is_closed()).iter().enumerate() {
                let d = line
                    .windows(2)
                    .map(|w| crate::document::point_segment_distance(p, w[0], w[1]))
                    .fold(f64::INFINITY, f64::min);
                if best.is_none_or(|(b, ..)| d < b) {
                    best = Some((d, span, copy, flipped));
                }
            }
        }
        let (_, span, copy, flipped) = best?;
        self.points.insert(span + 1, self.source(at, copy, flipped));
        Some(Handle { at, point: span + 1, copy, flipped })
    }

    /// Quita un punto. `false` si la curva se quedaría sin forma.
    pub fn remove_point(&mut self, point: usize) -> bool {
        let mut less = self.clone();
        if point >= less.points.len() {
            return false;
        }
        less.points.remove(point);
        if less.check().is_err() {
            return false;
        }
        *self = less;
        true
    }

    /// Por qué no se puede dibujar.
    pub fn check(&self) -> Result<(), String> {
        let finite = |p: &Point| p.0.is_finite() && p.1.is_finite();
        if !self.points.iter().chain([&self.center]).all(finite) || !self.axis.is_finite() {
            return Err("la curva tiene coordenadas no finitas".to_string());
        }
        if self.points.len() > MAX_POINTS
            || !(1..=MAX_COPIES).contains(&self.copies)
            || self.inner > MAX_INNER
        {
            return Err("la curva tiene demasiados puntos o copias".to_string());
        }
        if !matches!(self.pen, SegmentAssignment::Mountain | SegmentAssignment::Valley) {
            return Err("una curva es monte o valle".to_string());
        }
        let least = if self.is_closed() { 3 } else { 2 };
        let enough = match self.shape {
            _ if !self.is_shape() => self.knots().len() >= least,
            CurveShape::Polygon if self.copies < 3 => false,
            _ => self.points.len() == 1 && dist(self.center, self.points[0]) > 1e-9,
        };
        if !enough {
            return Err(match self.shape {
                CurveShape::Open => "faltan puntos: una curva necesita al menos 2",
                CurveShape::Closed => "faltan puntos: una curva cerrada necesita al menos 3",
                CurveShape::Around => {
                    "faltan puntos: con las copias tienen que salir al menos 3 alrededor del centro"
                }
                CurveShape::Polygon | CurveShape::Circle => "la forma no tiene tamaño",
            }
            .to_string());
        }
        Ok(())
    }

    /// Los puntos por los que pasa, en orden y sin repetidos seguidos.
    fn knots(&self) -> Vec<Point> {
        let near = SAME * self.reach();
        let mut out: Vec<Point> = if self.shape == CurveShape::Around {
            let mut all: Vec<(f64, Point)> = self
                .handles()
                .iter()
                .filter(|h| dist(h.at, self.center) > near)
                .map(|h| ((angle_of(self.center, h.at) - self.axis).rem_euclid(TAU), h.at))
                // Un ángulo a un pelo de la vuelta entera es el cero.
                .map(|(a, p)| (if TAU - a < 1e-9 { 0.0 } else { a }, p))
                .collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            all.into_iter().map(|(_, p)| p).collect()
        } else {
            self.points.clone()
        };
        out.dedup_by(|a, b| dist(*a, *b) <= near);
        while self.is_closed() && out.len() > 1 && dist(out[0], out[out.len() - 1]) <= near {
            out.pop();
        }
        out
    }

    /// La curva en tramos rectos. Si es cerrada, el último une con el primero sin repetirlo.
    fn line(&self) -> Vec<Point> {
        if self.is_shape() {
            let parts = match self.shape {
                CurveShape::Circle => self.copies * CIRCLE_PARTS.div_ceil(self.copies),
                _ => self.copies,
            };
            let (r, a) = (self.reach(), angle_of(self.center, self.points[0]));
            let corner = |k| at_angle(self.center, r, a + TAU * f64::from(k) / f64::from(parts));
            return [self.points[0]].into_iter().chain((1..parts).map(corner)).collect();
        }
        let knots = self.knots();
        let mut out: Vec<Point> = Vec::new();
        for span in spans(&knots, self.is_closed()) {
            out.extend(&span[..span.len() - 1]);
        }
        if !self.is_closed() {
            out.extend(knots.last());
        }
        out
    }

    /// Las direcciones de los radios: a medio camino entre cada dos copias o, en una forma, a sus
    /// esquinas.
    fn spoke_angles(&self) -> impl Iterator<Item = f64> + '_ {
        let first = if self.is_shape() {
            angle_of(self.center, self.points[0])
        } else {
            self.axis + self.step() / 2.0
        };
        (0..self.copies.max(1)).map(move |k| first + self.step() * f64::from(k))
    }

    /// Los ejes del espejo, como direcciones desde el centro. Vacío sin espejo.
    pub fn axes(&self) -> Vec<f64> {
        let half = self.step() / 2.0;
        let count = if self.mirror { 2 * self.copies.max(1) } else { 0 };
        (0..count).map(|k| self.axis + half * f64::from(k)).collect()
    }

    /// Lo lejos que queda `p` de la curva de fuera o de una de sus copias.
    pub fn distance(&self, p: Point) -> f64 {
        let mut line = self.line();
        if self.is_closed() {
            line.extend(line.first().copied());
        }
        let images: Vec<(u32, bool)> =
            if self.surrounds() { vec![(0, false)] } else { self.images().collect() };
        images
            .into_iter()
            .map(|(copy, flipped)| self.source(p, copy, flipped))
            .flat_map(|q| {
                line.windows(2).map(move |w| crate::document::point_segment_distance(q, w[0], w[1]))
            })
            .fold(f64::INFINITY, f64::min)
    }

    /// El centro hacia el que se encogen las curvas de dentro.
    fn heart(&self, line: &[Point]) -> Point {
        if self.surrounds() {
            return self.center;
        }
        let (area, o) = (signed_area(line), line[0]);
        if area == 0.0 {
            return o;
        }
        let mut c = (0.0, 0.0);
        for i in 0..line.len() {
            let from = |p: Point| (p.0 - o.0, p.1 - o.1);
            let (p, q) = (from(line[i]), from(line[(i + 1) % line.len()]));
            let cross = p.0 * q.1 - q.0 * p.1;
            c = (c.0 + (p.0 + q.0) * cross, c.1 + (p.1 + q.1) * cross);
        }
        (o.0 + c.0 / (6.0 * area), o.1 + c.1 / (6.0 * area))
    }

    /// Lo que la curva dibuja en una hoja con ese contorno.
    pub fn drawn(&self, outline: &[Point]) -> Drawn {
        let mut line = self.line();
        if line.len() < 2 {
            return Drawn::default();
        }
        if !self.is_closed() {
            return Drawn { strokes: self.open_strokes(&line, outline), edge: None };
        }
        let mut spokes: Vec<(f64, Point)> = Vec::new();
        if self.surrounds() && self.spokes {
            for angle in self.spoke_angles() {
                spokes.extend(cross_ray(&mut line, self.center, angle).map(|p| (angle, p)));
            }
        }
        let heart = self.heart(&line);
        let rings = self.inner + 1;
        // Cada anillo es el de fuera a escala: los radios se parten en los mismos puntos.
        let scaled = |p: Point, k: u32| {
            if k == rings {
                return p;
            }
            let s = f64::from(k) / f64::from(rings);
            (heart.0 + s * (p.0 - heart.0), heart.1 + s * (p.1 - heart.1))
        };
        let creases = if self.edge { self.inner } else { rings };
        let top = creases.max(1);
        let pen = |k: u32| if k.abs_diff(top) % 2 == 0 { self.pen } else { flip(self.pen) };
        let mut strokes: Vec<(Stroke, SegmentAssignment)> = Vec::new();
        for k in (1..=creases).rev() {
            for i in 0..line.len() {
                let (a, b) = (line[i], line[(i + 1) % line.len()]);
                strokes.push(((scaled(a, k), scaled(b, k)), pen(k)));
            }
        }
        let edge = self.edge.then(|| line.clone());
        let sheet: &[Point] = edge.as_deref().unwrap_or(outline);
        // En una esquina que sale, el pliegue de dentro va al contrario que ella; en un entrante, que
        // es donde caen los radios de una curva, el de fuera. Si no, el cruce no se puede aplanar.
        let out = u32::from(!self.is_shape());
        for (angle, p) in spokes {
            for k in 0..rings {
                strokes.push(((scaled(p, k), scaled(p, k + 1)), pen(k + out)));
            }
            if !self.edge {
                // Un radio que acabara en la curva sería un pliegue colgante: llega hasta el borde.
                let far = at_angle(self.center, dist(self.center, p) * 2.0, angle);
                if let Some(end) = exit_point(sheet, p, far) {
                    strokes.push(((p, end), pen(rings + out)));
                }
            }
        }
        // Una curva cerrada suelta también se repite; la que rodea el centro ya son sus copias.
        if self.shape == CurveShape::Closed {
            let one = std::mem::take(&mut strokes);
            for (copy, flipped) in self.distinct_images() {
                let at = |p| self.image(p, copy, flipped);
                strokes.extend(one.iter().map(|&((a, b), pen)| ((at(a), at(b)), pen)));
            }
        }
        let strokes = clip(strokes, sheet);
        Drawn { strokes, edge }
    }

    /// Las copias que no caen encima de otra (un óvalo centrado, a media vuelta, es él mismo).
    fn distinct_images(&self) -> Vec<(u32, bool)> {
        let near = SAME * self.reach();
        let mut out: Vec<(u32, bool)> = Vec::new();
        let mut seen: Vec<Vec<Point>> = Vec::new();
        for (copy, flipped) in self.images() {
            let these: Vec<Point> =
                self.points.iter().map(|&p| self.image(p, copy, flipped)).collect();
            let same = |old: &Vec<Point>| {
                these.iter().all(|&p| old.iter().any(|&q| dist(p, q) <= near.max(1e-12)))
            };
            if !seen.iter().any(same) {
                seen.push(these);
                out.push((copy, flipped));
            }
        }
        out
    }

    fn open_strokes(&self, line: &[Point], sheet: &[Point]) -> Vec<(Stroke, SegmentAssignment)> {
        let size = extent(sheet);
        let ends = |p: Point| {
            (0..sheet.len()).any(|i| {
                let (a, b) = (sheet[i], sheet[(i + 1) % sheet.len()]);
                crate::document::point_segment_distance(p, a, b) <= SAME * size
            })
        };
        let last = line.len() - 1;
        let (starts_there, ends_there) = (ends(line[0]), ends(line[last]));
        let mut out = Vec::new();
        for (copy, flipped) in self.distinct_images() {
            let mut line: Vec<Point> = line.iter().map(|&p| self.image(p, copy, flipped)).collect();
            // La copia de una curva que llega al borde también llega.
            if (copy, flipped) != (0, false) {
                if starts_there {
                    line[0] = exit_point(sheet, line[1], line[0]).unwrap_or(line[0]);
                }
                if ends_there {
                    line[last] =
                        exit_point(sheet, line[last - 1], line[last]).unwrap_or(line[last]);
                }
            }
            out.extend(line.windows(2).map(|w| ((w[0], w[1]), self.pen)));
        }
        clip(out, sheet)
    }

    /// Lleva la curva por `f`, que conserva las formas (mover, girar, reflejar, escalar).
    fn map(&mut self, f: &impl Fn(Point) -> Point) {
        let pointer = f(at_angle(self.center, 1.0, self.axis));
        for p in &mut self.points {
            *p = f(*p);
        }
        self.center = f(self.center);
        self.axis = angle_of(self.center, pointer);
    }
}

fn clip(
    strokes: Vec<(Stroke, SegmentAssignment)>,
    sheet: &[Point],
) -> Vec<(Stroke, SegmentAssignment)> {
    strokes
        .into_iter()
        .flat_map(|((a, b), pen)| inside_paper(sheet, a, b).into_iter().map(move |s| (s, pen)))
        .collect()
}

fn extent(outline: &[Point]) -> f64 {
    let (lo, hi) = bounds(outline);
    (hi.0 - lo.0).max(hi.1 - lo.1)
}

fn bounds(points: &[Point]) -> (Point, Point) {
    points.iter().fold(
        ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY)),
        |(lo, hi), p| ((lo.0.min(p.0), lo.1.min(p.1)), (hi.0.max(p.0), hi.1.max(p.1))),
    )
}

/// Dónde corta la semirrecta a una línea cerrada, y deja ahí uno de sus vértices para que los
/// pliegues que lleguen se encuentren justo en él. El corte más lejano, si hay varios.
fn cross_ray(line: &mut Vec<Point>, center: Point, angle: f64) -> Option<Point> {
    let u = {
        let p = at_angle((0.0, 0.0), 1.0, angle);
        (p.0, p.1)
    };
    let side = |p: Point| (p.0 - center.0) * u.1 - (p.1 - center.1) * u.0;
    let along = |p: Point| (p.0 - center.0) * u.0 + (p.1 - center.1) * u.1;
    let n = line.len();
    let mut best: Option<(f64, usize, f64)> = None;
    for i in 0..n {
        let (p, q) = (line[i], line[(i + 1) % n]);
        let (sp, sq) = (side(p), side(q));
        if sp * sq > 0.0 || sp == sq {
            continue;
        }
        let t = sp / (sp - sq);
        let r = along(p) + t * (along(q) - along(p));
        if r > 0.0 && best.is_none_or(|(b, ..)| r > b) {
            best = Some((r, i, t));
        }
    }
    let (r, i, t) = best?;
    let at = (center.0 + r * u.0, center.1 + r * u.1);
    // Junto a un vértice se mueve ese vértice: un tramo diminuto no es papel, es ruido.
    if t < 0.25 {
        line[i] = at;
    } else if t > 0.75 {
        line[(i + 1) % n] = at;
    } else {
        line.insert(i + 1, at);
    }
    Some(at)
}

/// La curva suave por `knots`, partida en tramos: una lista de puntos por cada par de nudos
/// seguidos, con los dos extremos incluidos.
///
/// Es una spline cúbica con la longitud como parámetro: la curvatura no salta en los nudos, y el
/// papel se dobla igual de suave a los dos lados de cada uno.
fn spans(knots: &[Point], closed: bool) -> Vec<Vec<Point>> {
    let n = knots.len();
    if n < 2 {
        return Vec::new();
    }
    let count = if closed { n } else { n - 1 };
    let h: Vec<f64> =
        (0..count).map(|i| dist(knots[i], knots[(i + 1) % n]).max(f64::MIN_POSITIVE)).collect();
    let slope = |i: usize| {
        let (p, q) = (knots[i], knots[(i + 1) % n]);
        ((q.0 - p.0) / h[i], (q.1 - p.1) / h[i])
    };
    // Las tangentes. Cada vuelta deja el error en la mitad, así que 64 lo agotan; y hacerlo todos
    // a la vez mantiene iguales las copias de un punto.
    let mut m: Vec<Point> = (0..n).map(|i| slope(i.min(count - 1))).collect();
    for _ in 0..64 {
        let next: Vec<Point> = (0..n)
            .map(|i| {
                if !closed && (i == 0 || i == n - 1) {
                    let (span, other) = if i == 0 { (0, 1) } else { (count - 1, n - 2) };
                    let s = slope(span);
                    return ((3.0 * s.0 - m[other].0) / 2.0, (3.0 * s.1 - m[other].1) / 2.0);
                }
                let before = (i + count - 1) % count;
                let (a, b) = (1.0 / h[before], 1.0 / h[i]);
                let (sa, sb) = (slope(before), slope(i));
                let (ma, mb) = (m[(i + n - 1) % n], m[(i + 1) % n]);
                let solve = |sa: f64, sb: f64, ma: f64, mb: f64| {
                    (3.0 * (a * sa + b * sb) - a * ma - b * mb) / (2.0 * (a + b))
                };
                (solve(sa.0, sb.0, ma.0, mb.0), solve(sa.1, sb.1, ma.1, mb.1))
            })
            .collect();
        m = next;
    }
    let size = extent(knots);
    (0..count)
        .map(|i| {
            let j = (i + 1) % n;
            let (p, q, h) = (knots[i], knots[j], h[i]);
            let (mp, mq) = (m[i], m[j]);
            let at = |t: f64| {
                let (t2, t3) = (t * t, t * t * t);
                let (a, b) = (2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t);
                let (c, d) = (3.0 * t2 - 2.0 * t3, t3 - t2);
                let mix =
                    |p: f64, mp: f64, q: f64, mq: f64| a * p + b * h * mp + c * q + d * h * mq;
                (mix(p.0, mp.0, q.0, mq.0), mix(p.1, mp.1, q.1, mq.1))
            };
            let mut out = vec![p];
            // Una curva de uno o dos tramos se parte al menos en cuatro: con menos, el motor la
            // tomaría por un quiebro.
            let least = if count <= 2 { 2 } else { 0 };
            split(&at, (0.0, p), (1.0, q), FLATNESS * size, least, 0, &mut out);
            out
        })
        .collect()
}

/// Parte el trozo de curva entre dos parámetros hasta que cada tramo se le parezca. Deja en `out`
/// los puntos tras el primero.
fn split(
    at: &impl Fn(f64) -> Point,
    from: (f64, Point),
    to: (f64, Point),
    flat: f64,
    least: u32,
    depth: u32,
    out: &mut Vec<Point>,
) {
    let t = |s: f64| from.0 + s * (to.0 - from.0);
    let inner = [at(t(0.25)), at(t(0.5)), at(t(0.75))];
    let off = inner
        .iter()
        .map(|&p| crate::document::point_segment_distance(p, from.1, to.1))
        .fold(0.0, f64::max);
    let turn = {
        let (a, b) = (from.1, inner[0]);
        let (c, d) = (inner[2], to.1);
        let (u, v) = ((b.0 - a.0, b.1 - a.1), (d.0 - c.0, d.1 - c.1));
        (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1).abs()
    };
    let straight = off <= 1e-6 * flat;
    let done = straight || (off <= flat && turn <= TURN && depth >= least);
    if done || depth >= 8 {
        out.push(to.1);
        return;
    }
    let middle = (t(0.5), inner[1]);
    split(at, from, middle, flat, least, depth + 1, out);
    split(at, middle, to, flat, least, depth + 1, out);
}

/// ¿Se cruza consigo misma una línea cerrada?
fn crosses_itself(line: &[Point]) -> bool {
    let n = line.len();
    let side = |a: Point, b: Point, p: Point| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
    (0..n).any(|i| {
        let (a, b) = (line[i], line[(i + 1) % n]);
        (i + 2..n).filter(|&j| (j + 1) % n != i).any(|j| {
            let (c, d) = (line[j], line[(j + 1) % n]);
            side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0
        })
    })
}

impl EditorDocument {
    /// Las curvas que mandan sobre sus tramos.
    pub fn curves(&self) -> Vec<&Curve> {
        let outline = self.paper_outline();
        self.curves.iter().filter(|c| self.obeys(c, &outline)).collect()
    }

    pub fn curve(&self, id: CurveId) -> Option<&Curve> {
        self.curves.iter().find(|c| c.id == id && self.obeys(c, &self.paper_outline()))
    }

    /// La curva de la que es tramo un elemento.
    pub fn curve_of(&self, piece: ElementId) -> Option<&Curve> {
        self.curves
            .iter()
            .find(|c| c.pieces.contains(&piece) && self.obeys(c, &self.paper_outline()))
    }

    /// La curva que pasa a menos de `reach` de un punto, también por sus curvas de dentro.
    pub fn curve_near(&self, p: Point, reach: f64) -> Option<CurveId> {
        let shown = |c: &&Curve| {
            let first = c.pieces.first().and_then(|&id| self.element(id));
            first.is_none_or(|e| self.element_editable(e))
        };
        let outer = self
            .curves()
            .into_iter()
            .filter(shown)
            .map(|c| (c.distance(p), c.id))
            .filter(|&(d, _)| d <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let piece = || self.nearest_editable(p, reach).and_then(|id| self.curve_of(id));
        outer.map(|(_, id)| id).or_else(|| piece().map(|c| c.id))
    }

    /// `ids` y, de cada curva con algún tramo entre ellos, todos los demás: una curva se elige, se
    /// borra y se mueve entera.
    pub fn with_whole_curves(&self, ids: &[ElementId]) -> Vec<ElementId> {
        let mut out = ids.to_vec();
        for c in self.curves() {
            if c.pieces.iter().any(|p| ids.contains(p)) {
                out.extend(c.pieces.iter().filter(|p| !ids.contains(p)));
            }
        }
        out
    }

    /// ¿Siguen siendo sus tramos los que dibuja?
    fn obeys(&self, curve: &Curve, outline: &[Point]) -> bool {
        let near = 1e-6 * extent(outline);
        // Sin trazos que mirar, lo barato primero.
        let Some(pieces) =
            curve.pieces.iter().map(|&id| self.element(id)).collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let Drawn { strokes, edge } = curve.drawn(outline);
        if let Some(edge) = edge {
            let same = edge.len() == outline.len()
                && edge.iter().zip(outline).all(|(&p, &q)| dist(p, q) <= near);
            if !same {
                return false;
            }
        }
        strokes.len() == pieces.len()
            && strokes.iter().zip(pieces).all(|(&((a, b), pen), e)| {
                let (p, q) = e.kind.endpoints();
                matches!(e.kind, ElementKind::Crease { assignment, .. } if assignment == pen)
                    && dist(a, p) <= near
                    && dist(b, q) <= near
            })
    }

    /// Pone una curva, o cambia la que ya tiene ese `id`, y devuelve su `id`. Si es el borde de la
    /// hoja, la hoja pasa a tener su forma. Con error, el documento no cambia.
    pub fn put_curve(&mut self, curve: Curve) -> Result<CurveId, String> {
        curve.check()?;
        let mut next = self.clone();
        let id = next.try_put(curve)?;
        *self = next;
        Ok(id)
    }

    fn try_put(&mut self, mut curve: Curve) -> Result<CurveId, String> {
        let old = self.curve(curve.id).cloned();
        curve.edge &= curve.is_closed();
        curve.pieces = old.as_ref().map(|c| c.pieces.clone()).unwrap_or_default();
        // Las que ya no mandan sobre nada no se guardan para siempre.
        let live: Vec<CurveId> = self.curves().iter().map(|c| c.id).collect();
        self.curves.retain(|c| live.contains(&c.id));
        let (layer, info) = self.home_of(&curve);
        if self.layer(layer).is_none_or(|l| l.locked) {
            return Err("la capa está bloqueada".to_string());
        }
        if old.is_none() {
            curve.id = self.fresh_id();
        }
        let was_edge = old.is_some_and(|c| c.edge);
        let mut others: Vec<Curve> =
            self.curves().into_iter().filter(|c| c.id != curve.id && !c.edge).cloned().collect();
        self.elements.retain(|e| !curve.pieces.contains(&e.id));
        let paper = self.paper().clone();
        if curve.edge {
            let line = curve.drawn(&[]).edge.unwrap_or_default();
            let size = extent(&line);
            if crosses_itself(&line) || signed_area(&line).abs() <= SAME * size * size {
                return Err("la curva se cruza consigo misma: no puede ser el borde".to_string());
            }
            self.crop_strokes(&line);
            let (origin, _) = bounds(&line);
            let shift = |p: Point| (p.0 - origin.0, p.1 - origin.1);
            self.map_geometry(1.0, origin);
            curve.map(&shift);
            others.iter_mut().for_each(|c| c.map(&shift));
            // Rehacer la línea tras moverla podría dejar un punto a un pelo por debajo de cero.
            let line = curve.drawn(&[]).edge.unwrap_or_default();
            let outline = line.into_iter().map(|p| (p.0.max(0.0), p.1.max(0.0))).collect();
            // Una hoja redonda conserva la rejilla radial; en las demás no encaja.
            let polar = self.polar_grid().unwrap_or_default();
            self.set_polar_grid((curve.shape == CurveShape::Circle).then_some(polar));
            self.replace_paper(Paper::Polygon { outline })?;
        } else if was_edge {
            // La hoja vuelve a ser cuadrada, con sitio alrededor de la curva.
            let (w, h) = self.paper_extent();
            let size = MARGIN * w.max(h);
            let origin = ((w - size) / 2.0, (h - size) / 2.0);
            let shift = |p: Point| (p.0 - origin.0, p.1 - origin.1);
            self.map_geometry(1.0, origin);
            curve.map(&shift);
            others.iter_mut().for_each(|c| c.map(&shift));
            self.replace_paper(Paper::Square { size })?;
        }
        let id = curve.id;
        if !self.draw_curve(curve, layer, info) {
            return Err("eso queda fuera del papel".to_string());
        }
        if *self.paper() != paper {
            for c in others {
                self.refresh_curve(c);
            }
        }
        self.prune_constraints();
        Ok(id)
    }

    /// La capa y el estado de los tramos de una curva; los de un trazo nuevo si no tiene.
    fn home_of(&self, curve: &Curve) -> (u64, StrokeInfo) {
        let first = curve.pieces.iter().find_map(|&id| self.element(id));
        first.map_or((self.active_layer(), StrokeInfo::default()), |e| (e.layer, e.info))
    }

    /// Escribe los tramos de una curva, con los `id` que ya tenía mientras alcancen. `false` si no
    /// queda nada de ella.
    fn draw_curve(&mut self, mut curve: Curve, layer: u64, info: StrokeInfo) -> bool {
        let old = std::mem::take(&mut curve.pieces);
        self.elements.retain(|e| !old.contains(&e.id));
        let (w, h) = self.paper_extent();
        let inside = |p: Point| (p.0.clamp(0.0, w), p.1.clamp(0.0, h));
        let mut ids = old.into_iter();
        for ((a, b), assignment) in curve.drawn(&self.paper_outline()).strokes {
            let (p1, p2) = (inside(a), inside(b));
            if p1 == p2 {
                continue;
            }
            let id = ids.next().unwrap_or_else(|| self.fresh_id());
            let kind = ElementKind::Crease { p1, p2, assignment };
            self.elements.push(Element { id, layer, group: None, kind, info });
            curve.pieces.push(id);
        }
        let drawn = curve.edge || !curve.pieces.is_empty();
        match self.curves.iter_mut().find(|c| c.id == curve.id) {
            Some(place) => *place = curve,
            None => self.curves.push(curve),
        }
        drawn
    }

    /// Rehace los tramos de una curva que seguía mandando antes de cambiar la hoja.
    fn refresh_curve(&mut self, curve: Curve) {
        let (layer, info) = self.home_of(&curve);
        self.draw_curve(curve, layer, info);
    }

    /// Hace un cambio que afecta a la hoja o lo mueve todo, y las curvas lo siguen: `f` dice dónde
    /// acaba cada punto. La que era el borde de la hoja y ya no lo es deja sueltos sus tramos.
    pub(crate) fn keeping_curves<R>(
        &mut self,
        f: impl Fn(Point) -> Point,
        edit: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if self.curves.is_empty() {
            return edit(self);
        }
        let mut live: Vec<Curve> = self.curves().into_iter().cloned().collect();
        let done = edit(self);
        live.iter_mut().for_each(|c| c.map(&f));
        let outline = self.paper_outline();
        let near = 1e-6 * extent(&outline);
        for c in live {
            let is_edge = c.drawn(&outline).edge.is_none_or(|edge| {
                edge.len() == outline.len()
                    && edge.iter().all(|&p| outline.iter().any(|&q| dist(p, q) <= near))
            });
            if is_edge {
                self.refresh_curve(c);
            } else {
                self.curves.retain(|o| o.id != c.id);
            }
        }
        done
    }

    /// Mueve las curvas con algún tramo en `ids` y devuelve los elementos que ya no hay que mover:
    /// los suyos. La que es el borde de la hoja no se mueve.
    pub(crate) fn transform_curves(
        &mut self,
        ids: &[ElementId],
        f: &impl Fn(Point) -> Point,
    ) -> Vec<ElementId> {
        let touched: Vec<Curve> = self
            .curves()
            .into_iter()
            .filter(|c| c.pieces.iter().any(|p| ids.contains(p)))
            .cloned()
            .collect();
        let mut taken = Vec::new();
        for mut c in touched {
            taken.extend(&c.pieces);
            if c.edge {
                continue;
            }
            c.map(f);
            // Fuera del papel no queda nada que agarrar: se queda donde estaba.
            if !c.drawn(&self.paper_outline()).strokes.is_empty() {
                self.refresh_curve(c);
            }
        }
        taken
    }

    /// Cambia el monte y valle de las curvas ENTERAS que haya en `ids` y devuelve sus tramos. Las
    /// de dentro se siguen alternando.
    pub(crate) fn paint_curves(
        &mut self,
        ids: &[ElementId],
        pen: SegmentAssignment,
    ) -> Vec<ElementId> {
        let whole: Vec<Curve> = self
            .curves()
            .into_iter()
            .filter(|c| !c.pieces.is_empty() && c.pieces.iter().all(|p| ids.contains(p)))
            .cloned()
            .collect();
        let mut taken = Vec::new();
        for mut c in whole {
            taken.extend(&c.pieces);
            c.pen = pen;
            self.refresh_curve(c);
        }
        taken
    }

    /// Tras invertir todos los pliegues, las curvas también.
    pub(crate) fn invert_curves(&mut self) {
        self.curves.iter_mut().for_each(Curve::invert);
    }

    /// Quita una curva y sus tramos. La hoja se queda como está.
    pub fn remove_curve(&mut self, id: CurveId) -> bool {
        let Some(curve) = self.curve(id).cloned() else { return false };
        let locked = |id: &ElementId| self.element(*id).is_some_and(|e| !self.element_editable(e));
        if curve.pieces.iter().any(locked) {
            return false;
        }
        self.elements.retain(|e| !curve.pieces.contains(&e.id));
        self.curves.retain(|c| c.id != id);
        self.prune_constraints();
        true
    }

    /// Las curvas que se copian enteras, sin los tramos.
    pub(crate) fn copied_curves(&self, ids: &[ElementId]) -> Vec<Curve> {
        let whole = |c: &&Curve| {
            !c.edge && !c.pieces.is_empty() && c.pieces.iter().all(|p| ids.contains(p))
        };
        self.curves().into_iter().filter(whole).cloned().collect()
    }

    /// Pega una curva copiada. Devuelve sus tramos.
    pub(crate) fn paste_curve(&mut self, curve: &Curve, offset: Point) -> Vec<ElementId> {
        let mut new = Curve { id: 0, pieces: Vec::new(), ..curve.clone() };
        new.map(&|p| (p.0 + offset.0, p.1 + offset.1));
        match self.put_curve(new) {
            Ok(id) => self.curve(id).map(|c| c.pieces.clone()).unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    }

    /// El centro de la curva que es el borde de la hoja, si la hay.
    pub(crate) fn edge_center(&self) -> Option<Point> {
        let edge = self.curves.iter().find(|c| c.edge && c.surrounds())?;
        self.obeys(edge, &self.paper_outline()).then_some(edge.center)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SegmentAssignment::{Mountain, Valley};

    fn montes(d: &EditorDocument) -> usize {
        let es = |e: &&Element| matches!(e.kind, ElementKind::Crease { assignment: Mountain, .. });
        d.elements().iter().filter(es).count()
    }

    /// El patrón del usuario: tres puntas, dos curvas dentro y tres radios.
    fn tres_puntas(edge: bool) -> Curve {
        let pen = if edge { Valley } else { Mountain };
        Curve { edge, ..Curve::rosette((1.0, 1.0), 0.8, 3, pen) }
    }

    /// Un cuadrado son cuatro pliegues con las esquinas donde se pide, derecho o girado, y se
    /// estira por cualquiera de ellas.
    #[test]
    fn un_cuadrado_tiene_cuatro_lados_y_se_estira_por_sus_esquinas() {
        let (mut d, id) = puesta(Curve::polygon((1.0, 1.0), (1.5, 1.5), 4, Mountain));
        assert_eq!((d.len(), montes(&d)), (4, 4));
        let mut c = d.curve(id).unwrap().clone();
        assert!(c.is_shape() && (c.size() - 1.0).abs() < 1e-12);
        let esquinas = [(1.5, 1.5), (0.5, 1.5), (0.5, 0.5), (1.5, 0.5)];
        assert_eq!(c.handles().len(), 4);
        for (h, e) in c.handles().iter().zip(esquinas) {
            assert!(dist(h.at, e) < 1e-12, "{h:?}");
        }
        // Una esquina que no es la que se dibujó, hasta media hoja: queda en rombo.
        let otra = c.handles()[2];
        c.move_handle(&otra, (0.0, 1.0), 0.1);
        d.put_curve(c.clone()).unwrap();
        assert_eq!(d.len(), 4);
        assert!(c.handles().iter().any(|h| dist(h.at, (1.0, 2.0)) < 1e-12));
        c.set_size(0.5);
        assert!((c.size() - 0.5).abs() < 1e-12 && c.center == (1.0, 1.0));
        c.move_to((0.5, 0.5));
        d.put_curve(c).unwrap();
        assert!(d.elements().iter().all(|e| e.kind.endpoints().0 .0 < 1.0));
    }

    /// Cuadrados uno dentro de otro con sus diagonales: un patrón que cumple Kawasaki y Maekawa en
    /// todos los cruces menos el centro.
    #[test]
    fn cuadrados_concentricos_con_diagonales_forman_un_patron() {
        let mut c = Curve::polygon((1.0, 1.0), (1.75, 1.75), 4, Mountain);
        (c.inner, c.spokes) = (2, true);
        let (d, _) = puesta(c);
        // Tres cuadrados y cuatro diagonales de cuatro tramos, que llegan a las esquinas.
        assert_eq!(d.len(), 3 * 4 + 4 * 4);
        let cp = d.to_crease_pattern().unwrap();
        assert_eq!(cp.faces.len(), 16);
        let malos = engine::flat_fold::local_flat_foldability_check(&cp, 1e-9).unwrap_err();
        assert!(malos.iter().all(|v| dist_a(&cp, v.vertex, (1.0, 1.0)) < 1e-9), "{malos:?}");
    }

    /// El círculo se agarra por un sitio, sus radios acaban en vértices suyos y, si es el borde, la
    /// hoja es redonda de verdad, con su rejilla.
    #[test]
    fn un_circulo_con_radios_y_como_borde() {
        let mut c = Curve::circle((1.0, 1.0), (1.5, 1.0), 5, Valley);
        assert!((c.size() - 0.5).abs() < 1e-12);
        assert_eq!(c.handles().len(), 1);
        let (d, _) = puesta(c.clone());
        // Suelto no toca el borde: dos uniones auxiliares parten la corona en dos.
        assert_eq!((d.len(), d.to_crease_pattern().unwrap().faces.len()), (50, 3));
        c.spokes = true;
        let (d, _) = puesta(c.clone());
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 10);
        (c.edge, c.inner) = (true, 1);
        let (d, id) = puesta(c);
        let hoja = d.round_paper().expect("redonda");
        assert!((hoja.radius - 0.5).abs() < 1e-9 && d.polar_grid().is_some());
        assert!(dist(d.curve(id).unwrap().center, d.paper_center()) < 1e-9);
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 10);
    }

    #[test]
    fn una_forma_sin_tamano_o_con_dos_lados_no_vale() {
        let mut d = EditorDocument::default();
        assert!(d.put_curve(Curve::polygon((1.0, 1.0), (1.0, 1.0), 4, Mountain)).is_err());
        assert!(d.put_curve(Curve::polygon((1.0, 1.0), (1.5, 1.0), 2, Mountain)).is_err());
        assert!(d.put_curve(Curve::circle((1.0, 1.0), (1.0, 1.0), 4, Mountain)).is_err());
        assert!(d.is_empty());
    }

    /// Con la simetría puesta sale una por copia; la que está en el centro es su propia copia.
    #[test]
    fn las_formas_se_repiten_alrededor_sin_encimarse() {
        let radial = |copies, mirror| Radial { center: (1.0, 1.0), copies, mirror };
        let fuera = Curve::polygon((1.0, 1.5), (1.1, 1.6), 4, Mountain);
        assert_eq!(fuera.around(&radial(4, false)).len(), 4);
        assert_eq!(fuera.around(&radial(4, true)).len(), 4, "en el eje, el espejo es él mismo");
        let centro = Curve::polygon((1.0, 1.0), (1.5, 1.5), 4, Mountain);
        assert_eq!(centro.around(&radial(4, true)).len(), 1);
        assert_eq!(centro.around(&radial(8, false)).len(), 2, "y a 45 grados, otro");
        let circulo = Curve::circle((1.0, 1.0), (1.5, 1.0), 8, Mountain);
        assert_eq!(circulo.around(&radial(7, true)).len(), 1);
    }

    /// Guardar y abrir, copiar y girar: una forma sigue siendo una forma.
    #[test]
    fn una_forma_se_guarda_y_se_gira_entera() {
        let (mut d, id) = puesta(Curve::polygon((1.0, 1.0), (1.4, 1.0), 6, Mountain));
        let json = serde_json::to_string(&d).unwrap();
        let abierto: EditorDocument = serde_json::from_str(&json).unwrap();
        assert!(abierto.curve(id).is_some_and(Curve::is_shape));
        let ids: Vec<ElementId> = d.elements().iter().map(|e| e.id).collect();
        d.transform_curves(&ids, &|p| (p.1, 2.0 - p.0));
        let c = d.curve(id).expect("sigue mandando");
        assert!(dist(c.points[0], (1.0, 0.6)) < 1e-9);
    }

    /// A cuánto queda un vértice del patrón de un punto.
    fn dist_a(cp: &engine::cp::CreasePattern, v: usize, p: Point) -> f64 {
        let q = cp.vertices[v].position;
        dist((q.x, q.y), p)
    }

    /// Repetirla más veces reparte la forma en el sitio que le queda a cada copia: ni se monta con
    /// las de al lado ni salen puntas entre medias.
    #[test]
    fn al_cambiar_las_repeticiones_la_forma_se_reparte() {
        let mut c = tres_puntas(true);
        c.repeat(5);
        assert_eq!((c.copies, c.points.len()), (5, 3));
        let angulo = |p: Point| angle_of(c.center, p) - c.axis;
        for (p, parte) in c.points.iter().zip([0.0, 0.5, 1.0]) {
            assert!((angulo(*p) - parte * TAU / 10.0).abs() < 1e-9, "{p:?}");
        }
        // Las copias del primer y del último punto caen en los ejes: 5 + 10 + 5.
        assert_eq!(c.handles().len(), 20);
        // Y al volver, la de antes.
        c.repeat(3);
        for (a, b) in c.points.iter().zip(tres_puntas(true).points) {
            assert!(dist(*a, b) < 1e-9);
        }
        // Una curva abierta conserva su forma: solo se copia más veces.
        let mut suelta = Curve::new(vec![(0.2, 0.2), (0.5, 0.3)], CurveShape::Open, Mountain);
        suelta.copies = 2;
        suelta.repeat(4);
        assert_eq!((suelta.copies, suelta.points[1]), (4, (0.5, 0.3)));
    }

    fn puesta(curve: Curve) -> (EditorDocument, CurveId) {
        let mut d = EditorDocument::default();
        let id = d.put_curve(curve).unwrap();
        (d, id)
    }

    fn radio(d: &EditorDocument, c: &Curve) -> f64 {
        d.elements()
            .iter()
            .flat_map(|e| {
                let (a, b) = e.kind.endpoints();
                [a, b]
            })
            .map(|p| dist(p, c.center))
            .fold(0.0, f64::max)
    }

    #[test]
    fn una_curva_pasa_por_sus_puntos_y_se_dobla_suave() {
        let puntos = vec![(0.2, 0.2), (0.8, 1.0), (1.4, 0.8), (1.8, 1.7)];
        let line = Curve::new(puntos.clone(), CurveShape::Open, Mountain).line();
        for p in puntos {
            assert!(line.iter().any(|&q| dist(p, q) < 1e-9), "{p:?}");
        }
        for w in line.windows(3) {
            let (u, v) = ((w[1].0 - w[0].0, w[1].1 - w[0].1), (w[2].0 - w[1].0, w[2].1 - w[1].1));
            let giro = (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1).abs();
            assert!(giro < 0.3, "un pico de {giro} en {:?}", w[1]);
        }
        // Dos puntos son una recta: un solo tramo.
        let recta = Curve::new(vec![(0.0, 0.0), (2.0, 2.0)], CurveShape::Open, Valley);
        assert_eq!(recta.line(), [(0.0, 0.0), (2.0, 2.0)]);
    }

    /// Un punto repetido ocho veces alrededor del centro es un círculo, sin una herramienta para
    /// hacerlos.
    #[test]
    fn un_punto_con_copias_es_un_circulo() {
        let c = Curve {
            center: (1.0, 1.0),
            copies: 8,
            ..Curve::new(vec![(1.0, 1.7)], CurveShape::Around, Mountain)
        };
        let line = c.line();
        assert!((32..=96).contains(&line.len()), "{} tramos", line.len());
        assert!(line.iter().all(|&p| (dist(p, (1.0, 1.0)) - 0.7).abs() < 1e-3));
    }

    /// El dibujo del usuario entero: curvas alternas, radios que cambian en cada cruce y el borde
    /// curvo. Con el papel de borde a borde forma un patrón de nueve caras.
    #[test]
    fn el_patron_de_tres_puntas_sale_entero() {
        let (d, id) = puesta(tres_puntas(true));
        let c = d.curve(id).unwrap();
        assert!(matches!(d.paper(), Paper::Polygon { .. }));
        let cp = d.to_crease_pattern().unwrap();
        assert_eq!(cp.faces.len(), 9);
        // De dentro afuera: monte, valle y el borde; los radios, monte, valle y monte.
        let en = |r: f64| {
            let (_, p) = (0, at_angle(c.center, 1.0, c.spoke_angles().next().unwrap()));
            let u = (p.0 - c.center.0, p.1 - c.center.1);
            let q = (c.center.0 + r * u.0, c.center.1 + r * u.1);
            let id = d.nearest_editable(q, 0.01).unwrap();
            match d.element(id).unwrap().kind {
                ElementKind::Crease { assignment, .. } => assignment,
                _ => unreachable!(),
            }
        };
        let lado = c.points[2];
        let r = dist(lado, c.center);
        assert_eq!([en(r / 6.0), en(r / 2.0), en(r * 5.0 / 6.0)], [Mountain, Valley, Mountain]);
        // Los cruces de los radios con las curvas son vértices compartidos, sin tramos sueltos.
        let grado4 = cp.vertices.iter().enumerate().filter(|(v, w)| {
            !w.is_boundary && cp.creases.iter().filter(|c| c.v0 == *v || c.v1 == *v).count() == 4
        });
        assert_eq!(grado4.count(), 6);
    }

    #[test]
    fn sin_ser_el_borde_los_radios_llegan_hasta_el() {
        let (d, _) = puesta(tres_puntas(false));
        assert_eq!(d.paper_extent(), (2.0, 2.0));
        let cp = d.to_crease_pattern().unwrap();
        // Tres sectores por cada una de las cuatro zonas.
        assert_eq!(cp.faces.len(), 12);
    }

    #[test]
    fn mover_un_punto_mueve_todas_sus_copias() {
        let (mut d, id) = puesta(tres_puntas(false));
        let mut c = d.curve(id).unwrap().clone();
        assert_eq!(c.handles().len(), 3 * 4, "los del eje no se repiten");
        // Se tira de una copia, no del punto que se dibujó.
        let copia = *c.handles().iter().find(|h| h.point == 1 && !h.is_main()).unwrap();
        let lejos = dist(copia.at, c.center) + 0.1;
        let u = ((copia.at.0 - 1.0) / (lejos - 0.1), (copia.at.1 - 1.0) / (lejos - 0.1));
        let a = (1.0 + lejos * u.0, 1.0 + lejos * u.1);
        c.move_handle(&copia, a, 0.0);
        assert!(c.handles().iter().any(|h| dist(h.at, a) < 1e-9), "sigue al ratón");
        assert!((dist(c.points[1], c.center) - lejos).abs() < 1e-9);
        assert_eq!(d.put_curve(c).unwrap(), id);
        assert_eq!(d.curves().len(), 1);
        assert!(d.to_crease_pattern().is_ok());
    }

    #[test]
    fn cerca_del_eje_del_espejo_el_punto_se_queda_en_el() {
        let mut c = tres_puntas(false);
        let punta = c.handles()[0];
        c.move_handle(&punta, (1.01, 1.7), 0.03);
        assert!((c.points[0].0 - 1.0).abs() < 1e-12);
        c.move_handle(&punta, (1.1, 1.7), 0.03);
        assert!((c.points[0].0 - 1.1).abs() < 1e-9);
    }

    #[test]
    fn se_anaden_y_se_quitan_puntos() {
        let mut c = Curve::new(vec![(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)], CurveShape::Open, Valley);
        let h = c.insert_point((1.5, 0.1), 0.0).unwrap();
        assert_eq!((h.point, c.points[2]), (2, (1.5, 0.1)));
        assert!(c.remove_point(2) && c.remove_point(1));
        assert!(!c.remove_point(0), "con un punto no hay curva");
        let mut c = tres_puntas(false);
        assert!(c.insert_point((1.2, 1.6), 0.0).is_some());
        assert_eq!(c.points.len(), 4);
    }

    #[test]
    fn se_encuentra_por_fuera_por_dentro_y_en_las_copias() {
        let (d, id) = puesta(tres_puntas(false));
        let c = d.curve(id).unwrap();
        assert_eq!(c.axes().len(), 6);
        assert!(c.distance((1.0, 1.8)) < 1e-9 && c.distance((1.0, 1.0)) > 0.3);
        let copia = at_angle((1.0, 1.0), 0.81, TAU / 3.0);
        assert!((c.distance(copia) - 0.01).abs() < 1e-3);
        assert_eq!(d.curve_near(copia, 0.02), Some(id));
        assert_eq!(d.curve_near((1.0, 1.0 + 0.8 / 3.0), 0.02), Some(id), "una de dentro");
        assert_eq!(d.curve_near((0.05, 0.05), 0.02), None);
    }

    /// Una copia que cae encima de otra no se dibuja dos veces.
    #[test]
    fn un_ovalo_centrado_repetido_cuatro_veces_son_dos() {
        let ovalo = vec![(1.6, 1.0), (1.0, 1.2), (0.4, 1.0), (1.0, 0.8)];
        let una = Curve::new(ovalo, CurveShape::Closed, Mountain);
        let n = una.drawn(&EditorDocument::default().paper_outline()).strokes.len();
        let cuatro = Curve { center: (1.0, 1.0), copies: 4, ..una };
        assert_eq!(cuatro.drawn(&EditorDocument::default().paper_outline()).strokes.len(), 2 * n);
    }

    /// Una curva que llega al borde llega en todas las copias.
    #[test]
    fn las_copias_de_un_arco_llegan_al_borde() {
        let arco = vec![(1.0, 1.0), (1.4, 1.3), (1.5, 2.0)];
        let c =
            Curve { center: (1.0, 1.0), copies: 5, ..Curve::new(arco, CurveShape::Open, Mountain) };
        let (d, _) = puesta(c);
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 5);
    }

    #[test]
    fn el_borde_curvo_se_puede_agrandar_y_quitar() {
        let (mut d, id) = puesta(tres_puntas(true));
        let antes = d.paper_extent();
        let mut c = d.curve(id).unwrap().clone();
        let punta = c.handles()[0];
        c.move_handle(&punta, at_angle(c.center, 1.2, c.axis), 0.0);
        d.put_curve(c).unwrap();
        assert!(d.paper_extent().1 > antes.1 + 0.3, "{:?}", d.paper_extent());
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 9);
        let centro = d.curve(id).unwrap().center;
        assert!(dist(d.paper_center(), centro) < 1e-9, "la simetría gira donde la curva");
        let suelta = Curve { edge: false, ..d.curve(id).unwrap().clone() };
        d.put_curve(suelta).unwrap();
        assert!(matches!(d.paper(), Paper::Square { .. }));
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 12);
    }

    #[test]
    fn un_borde_que_se_cruza_se_rechaza_sin_tocar_nada() {
        let ocho = vec![(0.2, 0.2), (1.8, 1.8), (1.8, 0.2), (0.2, 1.8)];
        let mut d = EditorDocument::default();
        let c = Curve { edge: true, ..Curve::new(ocho, CurveShape::Closed, Mountain) };
        assert!(d.put_curve(c).unwrap_err().contains("se cruza"));
        assert_eq!(d, EditorDocument::default());
    }

    #[test]
    fn mover_un_tramo_mueve_la_curva_entera() {
        let (mut d, id) = puesta(tres_puntas(false));
        let tramo = d.curve(id).unwrap().pieces()[5];
        let ids = d.curve(id).unwrap().pieces().to_vec();
        d.translate_elements(&[tramo], (0.05, -0.05));
        let c = d.curve(id).unwrap();
        assert!(dist(c.center, (1.05, 0.95)) < 1e-9);
        assert_eq!(c.pieces()[..6], ids[..6], "la selección no se pierde");
        d.rotate_elements(&[tramo], (1.0, 1.0), 0.3);
        assert!((d.curve(id).unwrap().axis - 0.3).abs() < 1e-9);
        d.flip(crate::document::FlipAxis::Horizontal);
        assert!((d.curve(id).unwrap().axis + 0.3).abs() < 1e-9);
        assert!(d.to_crease_pattern().is_ok());
    }

    #[test]
    fn cambiar_la_hoja_lleva_consigo_las_curvas() {
        let (mut d, id) = puesta(tres_puntas(false));
        d.set_paper(Paper::Square { size: 3.0 }).unwrap();
        assert!((radio(&d, d.curve(id).unwrap()) - dist((1.0, 1.0), (3.0, 1.0))).abs() < 1.5);
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 12, "los radios llegan al borde");
        d.make_round().unwrap();
        assert!(d.curve(id).is_some());
        assert!(d.to_crease_pattern().is_ok());
    }

    #[test]
    fn el_borde_que_se_cambia_por_otra_hoja_deja_los_pliegues_sueltos() {
        let (mut d, id) = puesta(tres_puntas(true));
        let n = d.len();
        d.make_square().unwrap();
        assert!(d.curve(id).is_none());
        assert_eq!(d.len(), n);
    }

    #[test]
    fn invertir_y_pintar_no_rompen_la_curva() {
        let (mut d, id) = puesta(tres_puntas(false));
        let (m, total) = (montes(&d), d.len());
        d.invert_all().unwrap();
        assert_eq!((montes(&d), d.curve(id).unwrap().pen), (total - m, Valley));
        let todos = d.curve(id).unwrap().pieces().to_vec();
        d.set_assignment_bulk(&todos, Mountain);
        assert_eq!((montes(&d), d.curve(id).unwrap().pen), (m, Mountain));
    }

    /// Editar un tramo por su cuenta suelta la curva; deshacer la devuelve.
    #[test]
    fn un_tramo_editado_aparte_suelta_la_curva() {
        let (d, id) = puesta(tres_puntas(false));
        let mut otro = d.clone();
        let tramo = d.curve(id).unwrap().pieces()[3];
        otro.remove_element(tramo).unwrap();
        assert!(otro.curves().is_empty() && otro.curve_of(tramo).is_none());
        assert_eq!(otro.len(), d.len() - 1, "los demás tramos siguen");
        assert_eq!(d.with_whole_curves(&[tramo]).len(), d.len());
    }

    #[test]
    fn copiar_y_pegar_una_curva_da_otra_curva() {
        let c = Curve::new(vec![(0.2, 0.2), (0.6, 0.5), (1.0, 0.2)], CurveShape::Open, Valley);
        let (mut d, id) = puesta(c);
        let todos = d.curve(id).unwrap().pieces().to_vec();
        let nuevos = d.duplicate_elements(&todos, (0.5, 0.5)).unwrap();
        assert_eq!((nuevos.len(), d.curves().len()), (todos.len(), 2));
        assert!(dist(d.curves()[1].points[0], (0.7, 0.7)) < 1e-9);
        assert!(d.remove_curve(id));
        assert_eq!((d.curves().len(), d.len()), (1, todos.len()));
    }

    #[test]
    fn retocar_una_curva_no_toca_las_demas() {
        let c = Curve::new(vec![(0.2, 0.2), (0.6, 0.5), (1.0, 0.2)], CurveShape::Open, Valley);
        let (mut d, id) = puesta(c.clone());
        let mas_arriba = c.points.iter().map(|p| (p.0, p.1 + 1.0)).collect();
        let otra = d.put_curve(Curve { points: mas_arriba, ..c }).unwrap();
        let antes = d.curve(otra).unwrap().clone();
        let mut primera = d.curve(id).unwrap().clone();
        primera.points[1].1 = 0.8;
        d.put_curve(primera).unwrap();
        let orden: Vec<CurveId> = d.curves().iter().map(|c| c.id).collect();
        assert_eq!(orden, [id, otra]);
        assert_eq!(*d.curve(otra).unwrap(), antes);
    }

    #[test]
    fn se_guarda_con_el_proyecto_y_sin_curvas_no_se_escribe() {
        let (d, id) = puesta(tres_puntas(true));
        let texto = serde_json::to_string(&d).unwrap();
        let otra: EditorDocument = serde_json::from_str(&texto).unwrap();
        // Al releerlo cambia el último decimal de algunas coordenadas: la curva sigue mandando.
        assert!(otra.check_integrity().is_ok());
        assert_eq!(otra.curve(id).unwrap().pieces(), d.curve(id).unwrap().pieces());
        let vacio = serde_json::to_string(&EditorDocument::default()).unwrap();
        assert!(!vacio.contains("curves"));
        // Un archivo tocado a mano no puede colar una curva imposible.
        let mala = texto.replace("\"copies\":3", "\"copies\":100000");
        let mala: EditorDocument = serde_json::from_str(&mala).unwrap();
        assert!(mala.check_integrity().is_err());
    }

    #[test]
    fn en_una_capa_bloqueada_no_se_dibuja() {
        let mut d = EditorDocument::default();
        d.set_layer_locked(d.active_layer(), true).unwrap();
        assert!(d.put_curve(tres_puntas(false)).is_err());
        assert!(d.is_empty());
    }
}
