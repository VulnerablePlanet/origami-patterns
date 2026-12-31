//! Papel REDONDO, círculos y óvalos, rejilla radial y simetría alrededor del centro.
//!
//! El motor solo conoce polígonos, así que un papel redondo es un polígono regular de
//! [`CIRCLE_SIDES`] lados: se ve redondo y todo lo demás (validar, plegar, exportar) funciona sin
//! cambios. No hay un tipo de papel nuevo en el archivo: [`circle_of`] reconoce la forma por el
//! contorno, y por eso vale igual para uno importado.
//!
//! Los ángulos se miden desde ARRIBA (90°): con 5 o 7 sectores uno apunta hacia arriba y el
//! dibujo queda simétrico de izquierda a derecha.

use crate::document::{
    segment_lies_on_border, DocumentError, EditorDocument, ElementId, ElementKind, Paper,
};
use crate::paper_cut::{clip_segment_pieces, point_in_polygon, Point};
use engine::planar::SegmentAssignment;
use std::f64::consts::{FRAC_PI_2, TAU};

/// Lados de un papel redondo. Divisible entre 2, 3, 4, 6, 8, 12, 16, 24, 32 y 48: los radios de
/// esos repartos acaban en un vértice del contorno.
pub const CIRCLE_SIDES: usize = 96;

/// Con menos lados que estos, un polígono regular es un polígono y no un círculo.
const MIN_ROUND_SIDES: usize = 24;
/// Desvío del radio (relativo) que se perdona: los archivos ajenos redondean las coordenadas.
const ROUND_TOLERANCE: f64 = 2e-3;
/// A esta distancia (relativa al papel) dos puntos son el mismo.
const SAME_POINT: f64 = 1e-7;
/// Lo mismo al buscar las copias de un trazo: las que acaban en el borde se ajustan a él.
const SAME_COPY: f64 = 2e-3;

/// Un trazo por sus dos extremos.
pub type Stroke = (Point, Point);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    pub center: Point,
    pub radius: f64,
}

/// La rejilla radial: `sectors` radios y `rings` circunferencias (0 = ninguna).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PolarGrid {
    pub sectors: u32,
    pub rings: u32,
}

impl PolarGrid {
    pub const MAX_SECTORS: u32 = 180;
    pub const MAX_RINGS: u32 = 64;

    pub fn is_valid(self) -> bool {
        self.sectors + self.rings > 0
            && self.sectors <= Self::MAX_SECTORS
            && self.rings <= Self::MAX_RINGS
    }
}

impl Default for PolarGrid {
    fn default() -> Self {
        PolarGrid { sectors: 16, rings: 8 }
    }
}

/// El punto a `radius` del centro en la dirección `angle` (radianes desde arriba, antihorario).
pub fn at_angle(center: Point, radius: f64, angle: f64) -> Point {
    let (s, c) = (angle + FRAC_PI_2).sin_cos();
    (center.0 + radius * c, center.1 + radius * s)
}

/// El ángulo de `p` visto desde el centro, en la medida de [`at_angle`].
fn angle_of(center: Point, p: Point) -> f64 {
    (p.1 - center.1).atan2(p.0 - center.0) - FRAC_PI_2
}

fn dist(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Contorno de un papel redondo, con su caja en el origen.
pub fn circle_outline(diameter: f64) -> Vec<Point> {
    let r = diameter / 2.0;
    (0..CIRCLE_SIDES)
        .map(|k| at_angle((r, r), r, TAU * k as f64 / CIRCLE_SIDES as f64))
        // Los cuatro extremos salen a un pelo del origen por el redondeo del coseno.
        .map(|(x, y)| (x.max(0.0), y.max(0.0)))
        .collect()
}

/// El círculo que dibuja el contorno, si se parece a uno. Vale con otro número de lados y con
/// vértices de más en ellos: los de los pliegues que llegan al borde.
pub fn circle_of(outline: &[Point]) -> Option<Circle> {
    let n = outline.len();
    let area = crate::paper_cut::signed_area(outline);
    if n < MIN_ROUND_SIDES || area == 0.0 {
        return None;
    }
    // Centroide del área: los vértices de más no lo mueven, y a la media de los vértices sí.
    let origin = outline[0];
    let mut c = (0.0, 0.0);
    for i in 0..n {
        let from = |p: Point| (p.0 - origin.0, p.1 - origin.1);
        let (p, q) = (from(outline[i]), from(outline[(i + 1) % n]));
        let cross = p.0 * q.1 - q.0 * p.1;
        c = (c.0 + (p.0 + q.0) * cross, c.1 + (p.1 + q.1) * cross);
    }
    let center = (origin.0 + c.0 / (6.0 * area), origin.1 + c.1 / (6.0 * area));
    let radius = outline.iter().map(|&p| dist(center, p)).fold(0.0, f64::max);
    let longest = 2.2 * radius * (std::f64::consts::PI / MIN_ROUND_SIDES as f64).sin();
    let round = (0..n).all(|i| {
        let (p, q) = (outline[i], outline[(i + 1) % n]);
        radius - dist(center, p) <= ROUND_TOLERANCE * radius && dist(p, q) <= longest
    });
    round.then_some(Circle { center, radius })
}

/// Dónde sale del papel la semirrecta `from → toward`. `None` si no toca el contorno.
pub fn exit_point(outline: &[Point], from: Point, toward: Point) -> Option<Point> {
    let largo = dist(from, toward);
    if largo <= 0.0 {
        return None;
    }
    let d = ((toward.0 - from.0) / largo, (toward.1 - from.1) / largo);
    let mut primero: Option<f64> = None;
    for i in 0..outline.len() {
        let (p, q) = (outline[i], outline[(i + 1) % outline.len()]);
        let e = (q.0 - p.0, q.1 - p.1);
        let den = d.0 * e.1 - d.1 * e.0;
        if den == 0.0 {
            continue;
        }
        let t = ((p.0 - from.0) * e.1 - (p.1 - from.1) * e.0) / den;
        let u = ((p.0 - from.0) * d.1 - (p.1 - from.1) * d.0) / den;
        if t > 0.0 && (-1e-12..=1.0 + 1e-12).contains(&u) && primero.is_none_or(|m| t < m) {
            primero = Some(t);
        }
    }
    primero.map(|t| (from.0 + t * d.0, from.1 + t * d.1))
}

/// Un polígono regular de `sides` lados centrado en `center` y con un vértice en `through`, lado
/// a lado.
pub fn ring(center: Point, through: Point, sides: usize) -> Vec<Stroke> {
    let (r, a0) = (dist(center, through), angle_of(center, through));
    if sides < 3 || !r.is_finite() || r <= 0.0 {
        return Vec::new();
    }
    let vertice = |k: usize| match k % sides {
        0 => through,
        k => at_angle(center, r, a0 + TAU * k as f64 / sides as f64),
    };
    (0..sides).map(|k| (vertice(k), vertice(k + 1))).collect()
}

/// Un óvalo (elipse) de `sides` lados centrado en `center` y metido en la caja que tiene una
/// esquina en `corner`, lado a lado.
pub fn oval(center: Point, corner: Point, sides: usize) -> Vec<Stroke> {
    let points = oval_outline(center, corner, sides);
    (0..points.len()).map(|k| (points[k], points[(k + 1) % points.len()])).collect()
}

/// Los vértices de [`oval`], en sentido antihorario desde arriba. Vacío si la caja es plana.
fn oval_outline(center: Point, corner: Point, sides: usize) -> Vec<Point> {
    let half = ((corner.0 - center.0).abs(), (corner.1 - center.1).abs());
    let flat = !(half.0.is_finite() && half.1.is_finite()) || half.0 <= 0.0 || half.1 <= 0.0;
    if sides < 3 || flat {
        return Vec::new();
    }
    (0..sides)
        .map(|k| at_angle((0.0, 0.0), 1.0, TAU * k as f64 / sides as f64))
        .map(|u| (center.0 + half.0 * u.0, center.1 + half.1 * u.1))
        .collect()
}

/// Repetir alrededor de un centro: `copies` giros y, con `mirror`, además su espejo respecto al
/// eje vertical que pasa por él.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radial {
    pub center: Point,
    pub copies: u32,
    pub mirror: bool,
}

impl Radial {
    /// Las imágenes de un punto; la primera es él mismo.
    fn images_of(&self, p: Point) -> impl Iterator<Item = Point> + '_ {
        let (r, a) = (dist(self.center, p), angle_of(self.center, p));
        let copies = self.copies.max(1);
        let espejos = if self.mirror { 2 } else { 1 };
        (0..espejos).flat_map(move |m| {
            let a = if m == 0 { a } else { -a };
            (0..copies).map(move |k| match (m, k) {
                (0, 0) => p,
                _ => at_angle(self.center, r, a + TAU * f64::from(k) / f64::from(copies)),
            })
        })
    }

    /// Las copias de un trazo, él el primero, sin recortar ni quitar las que coinciden.
    pub fn copies_of(&self, a: Point, b: Point) -> Vec<Stroke> {
        self.images_of(a).zip(self.images_of(b)).collect()
    }

    /// El trazo y todas sus copias, recortadas al papel y sin repetir las que coinciden. Una copia
    /// de un trazo que llega al borde también llega: si no, sería un pliegue colgante.
    pub fn strokes(&self, outline: &[Point], a: Point, b: Point) -> Vec<Stroke> {
        let size = extent(outline);
        let en_borde = |p: Point| on_outline(outline, p, SAME_POINT * size);
        let (toca_a, toca_b) = (en_borde(a), en_borde(b));
        let mut out: Vec<Stroke> = vec![(a, b)];
        for (p, q) in self.copies_of(a, b).into_iter().skip(1) {
            let q = if toca_b { exit_point(outline, p, q).unwrap_or(q) } else { q };
            let p = if toca_a { exit_point(outline, q, p).unwrap_or(p) } else { p };
            for (p, q) in inside_paper(outline, p, q) {
                if !out.iter().any(|&s| same_stroke(s, (p, q), SAME_POINT * size)) {
                    out.push((p, q));
                }
            }
        }
        out
    }

    /// Los elementos editables que son copia de `id`, él incluido.
    pub fn twins(&self, document: &EditorDocument, id: ElementId) -> Vec<ElementId> {
        let Some(e) = document.element(id) else { return Vec::new() };
        let (a, b) = e.kind.endpoints();
        let outline = document.paper_outline();
        let tolerance = SAME_COPY * document.paper_size();
        let copias = self.strokes(&outline, a, b);
        document
            .elements()
            .iter()
            .filter(|o| {
                o.id == id || std::mem::discriminant(&o.kind) == std::mem::discriminant(&e.kind)
            })
            .filter(|o| document.element_editable(o))
            .filter(|o| copias.iter().any(|&c| same_stroke(c, o.kind.endpoints(), tolerance)))
            .map(|o| o.id)
            .collect()
    }
}

/// Lo que queda de un trazo dentro del papel, sin lo que cae sobre el propio borde.
pub fn inside_paper(outline: &[Point], a: Point, b: Point) -> Vec<Stroke> {
    let tolerance = SAME_POINT * extent(outline);
    // Recalcular un extremo que ya estaba dentro lo movería un pelo.
    let exact = |p: Point| [a, b].into_iter().find(|&q| dist(p, q) <= tolerance).unwrap_or(p);
    clip_segment_pieces(outline, a, b)
        .into_iter()
        .map(|(p, q)| (exact(p), exact(q)))
        .filter(|&(p, q)| dist(p, q) > tolerance)
        .filter(|&(p, q)| !segment_lies_on_border(outline, p, q, tolerance))
        .collect()
}

fn extent(outline: &[Point]) -> f64 {
    let (lo, hi) = bounds(outline);
    (hi.0 - lo.0).max(hi.1 - lo.1)
}

fn bounds(outline: &[Point]) -> (Point, Point) {
    outline.iter().fold(
        ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY)),
        |(lo, hi), p| ((lo.0.min(p.0), lo.1.min(p.1)), (hi.0.max(p.0), hi.1.max(p.1))),
    )
}

fn on_outline(outline: &[Point], p: Point, tolerance: f64) -> bool {
    (0..outline.len()).any(|i| {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        crate::document::point_segment_distance(p, a, b) <= tolerance
    })
}

fn same_stroke(s: Stroke, t: Stroke, tolerance: f64) -> bool {
    let igual = |a: Point, b: Point| dist(a, b) <= tolerance;
    (igual(s.0, t.0) && igual(s.1, t.1)) || (igual(s.0, t.1) && igual(s.1, t.0))
}

impl EditorDocument {
    /// Un papel redondo vacío, con su rejilla radial.
    pub fn with_round_paper(diameter: f64) -> Result<Self, String> {
        if !diameter.is_finite() || diameter <= 0.0 {
            return Err(format!("diámetro inválido: {diameter} (debe ser finito y > 0)"));
        }
        let mut doc = Self::with_polygon_paper(
            &circle_outline(diameter),
            crate::document::DEFAULT_GRID_DIVISIONS,
        )?;
        doc.set_polar_grid(Some(PolarGrid::default()));
        Ok(doc)
    }

    /// El círculo, si el papel es redondo.
    pub fn round_paper(&self) -> Option<Circle> {
        match self.paper() {
            Paper::Polygon { outline } => circle_of(outline),
            _ => None,
        }
    }

    /// El centro del papel: el del círculo o el de la caja que ocupa.
    pub fn paper_center(&self) -> Point {
        self.round_paper().map_or_else(
            || {
                let (lo, hi) = bounds(&self.paper_outline());
                ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0)
            },
            |c| c.center,
        )
    }

    /// Centro y radio de la rejilla radial: el círculo del papel o el mayor que cabe en su caja.
    pub fn polar_frame(&self) -> Circle {
        self.round_paper().unwrap_or_else(|| {
            let (lo, hi) = bounds(&self.paper_outline());
            Circle { center: self.paper_center(), radius: (hi.0 - lo.0).min(hi.1 - lo.1) / 2.0 }
        })
    }

    /// Recorta el papel en el mayor círculo centrado que cabe, y con él lo dibujado fuera.
    pub fn make_round(&mut self) -> Result<(), String> {
        if self.round_paper().is_some() {
            return Ok(());
        }
        let center = self.paper_center();
        let radius = self.room_around(center);
        self.cut_to_circle(Circle { center, radius })
    }

    /// ¿Cabe un círculo centrado en el papel? Solo falla en uno cóncavo con el centro fuera.
    pub fn can_be_round(&self) -> bool {
        self.room_around(self.paper_center()) > 0.0
    }

    /// Recorta el papel en ese círculo, que tiene que caber en él.
    pub fn cut_to_circle(&mut self, circle: Circle) -> Result<(), String> {
        let Circle { center, radius } = circle;
        let size = self.paper_size();
        if !radius.is_finite() || radius <= SAME_POINT * size {
            return Err("el centro está fuera del papel: no cabe un círculo".to_string());
        }
        if radius > self.room_around(center) + SAME_POINT * size {
            return Err("el círculo se sale del papel".to_string());
        }
        let origin = (center.0 - radius, center.1 - radius);
        let redondo: Vec<Point> = circle_outline(2.0 * radius)
            .into_iter()
            .map(|p| (p.0 + origin.0, p.1 + origin.1))
            .collect();
        self.crop_to(&redondo);
        self.map_geometry(1.0, origin);
        self.set_paper(Paper::Polygon { outline: circle_outline(2.0 * radius) })?;
        if self.polar_grid().is_none() {
            self.set_polar_grid(Some(PolarGrid::default()));
        }
        Ok(())
    }

    /// Recorta el papel en el óvalo centrado en `center` y metido en la caja que tiene una
    /// esquina en `corner`. Tiene que caber en la hoja.
    pub fn cut_to_oval(&mut self, center: Point, corner: Point) -> Result<(), String> {
        let half = ((corner.0 - center.0).abs(), (corner.1 - center.1).abs());
        let size = self.paper_size();
        let tolerance = SAME_POINT * size;
        if (half.0 - half.1).abs() <= tolerance {
            return self.cut_to_circle(Circle { center, radius: half.0 });
        }
        let least = half.0.min(half.1);
        if least.is_nan() || least <= tolerance {
            return Err("el óvalo es demasiado estrecho".to_string());
        }
        let outline = self.paper_outline();
        let cut = oval_outline(center, corner, CIRCLE_SIDES);
        let inside = |p: Point| point_in_polygon(&outline, p) || on_outline(&outline, p, tolerance);
        if !cut.iter().all(|&p| inside(p)) {
            return Err("el óvalo se sale del papel".to_string());
        }
        let origin = (center.0 - half.0, center.1 - half.1);
        self.crop_to(&cut);
        self.map_geometry(1.0, origin);
        let outline =
            cut.iter().map(|p| ((p.0 - origin.0).max(0.0), (p.1 - origin.1).max(0.0))).collect();
        self.set_polar_grid(None);
        self.set_paper(Paper::Polygon { outline })
    }

    /// Distancia de un punto del papel a su borde (0 si está fuera).
    fn room_around(&self, p: Point) -> f64 {
        let outline = self.paper_outline();
        if !point_in_polygon(&outline, p) {
            return 0.0;
        }
        (0..outline.len())
            .map(|i| {
                let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
                crate::document::point_segment_distance(p, a, b)
            })
            .fold(f64::INFINITY, f64::min)
    }

    /// Un papel cuadrado del tamaño del que hay. El dibujo no se toca.
    pub fn make_square(&mut self) -> Result<(), String> {
        if self.round_paper().is_some() {
            self.set_polar_grid(None);
        }
        self.set_paper(Paper::Square { size: self.paper_size() })
    }

    /// Un papel rectangular con el ancho y el alto del que hay, para cambiarlos por separado.
    pub fn make_rect(&mut self) -> Result<(), String> {
        if self.round_paper().is_some() {
            self.set_polar_grid(None);
        }
        let (width, height) = self.paper_extent();
        self.set_paper(Paper::Rect { width, height })
    }

    /// Cambia el diámetro de un papel redondo, y con él todo el dibujo: si solo cambiara el
    /// papel, ningún pliegue llegaría ya al borde.
    pub fn resize_round(&mut self, diameter: f64) -> Result<(), String> {
        let circle = self.round_paper().ok_or("el papel no es redondo")?;
        if !diameter.is_finite() || diameter <= 0.0 {
            return Err(format!("diámetro inválido: {diameter} (debe ser finito y > 0)"));
        }
        let k = diameter / (2.0 * circle.radius);
        let outline = self.paper_outline().iter().map(|p| (p.0 * k, p.1 * k)).collect();
        // Primero el papel si crece y después si encoge: `set_paper` recorta lo que no cabe.
        if k >= 1.0 {
            self.set_paper(Paper::Polygon { outline })?;
            self.map_geometry(k, (0.0, 0.0));
        } else {
            self.map_geometry(k, (0.0, 0.0));
            self.set_paper(Paper::Polygon { outline })?;
        }
        Ok(())
    }

    /// Añade varios pliegues de una vez. Devuelve los que entraron.
    pub fn add_creases(
        &mut self,
        strokes: &[Stroke],
        assignment: SegmentAssignment,
    ) -> Result<Vec<ElementId>, DocumentError> {
        let mut ids = Vec::with_capacity(strokes.len());
        for &(a, b) in strokes {
            ids.extend(self.add_crease(a, b, assignment)?);
        }
        Ok(ids)
    }

    /// Repite los elementos de `ids` alrededor del centro, sin duplicar los que ya están.
    /// Devuelve los nuevos, en la capa activa.
    pub fn repeat_around(
        &mut self,
        ids: &[ElementId],
        radial: &Radial,
    ) -> Result<Vec<ElementId>, DocumentError> {
        let outline = self.paper_outline();
        let tolerance = SAME_COPY * self.paper_size();
        let mut nuevos = Vec::new();
        for &id in ids {
            let Some(e) = self.element(id).copied() else { continue };
            let (a, b) = e.kind.endpoints();
            for (p, q) in radial.strokes(&outline, a, b).into_iter().skip(1) {
                let ya = self
                    .elements()
                    .iter()
                    .any(|o| same_stroke(o.kind.endpoints(), (p, q), tolerance));
                if ya {
                    continue;
                }
                let nuevo = match e.kind {
                    ElementKind::Crease { assignment, .. } => self.add_crease(p, q, assignment)?,
                    ElementKind::Reference { .. } => self.add_reference(p, q)?,
                };
                if let Some(nuevo) = nuevo {
                    if matches!(e.kind, ElementKind::Crease { .. }) {
                        self.set_stroke_info(nuevo, e.info)?;
                    }
                    nuevos.push(nuevo);
                }
            }
        }
        Ok(nuevos)
    }

    /// El nudo de la rejilla radial más cercano a `p`. `None` si no hay rejilla radial.
    pub(crate) fn polar_node(&self, p: Point) -> Option<Point> {
        let grid = self.polar_grid()?;
        let Circle { center, radius } = self.polar_frame();
        let r = dist(center, p);
        let anillo = match grid.rings {
            0 => None,
            n => Some((r / radius * f64::from(n)).round()),
        };
        let r = anillo.map_or(r, |k| k * radius / f64::from(grid.rings));
        if r <= 0.0 {
            return Some(center);
        }
        let angle = match grid.sectors {
            0 => angle_of(center, p),
            n => {
                let paso = TAU / f64::from(n);
                (angle_of(center, p) / paso).round() * paso
            }
        };
        let nudo = at_angle(center, r, angle);
        // El último anillo de un papel redondo es el borde, que es un polígono.
        let en_el_borde = self.round_paper().is_some() && r >= radius * (1.0 - 1e-9);
        let outline = self.paper_outline();
        if en_el_borde || !point_in_polygon(&outline, nudo) {
            return exit_point(&outline, center, nudo);
        }
        Some(nudo)
    }

    /// Donde el radio de la rejilla más cercano a `p` llega al borde.
    pub(crate) fn polar_border_node(&self, p: Point) -> Option<Point> {
        let n = self.polar_grid()?.sectors;
        if n == 0 {
            return None;
        }
        let Circle { center, radius } = self.polar_frame();
        let paso = TAU / f64::from(n);
        let angle = (angle_of(center, p) / paso).round() * paso;
        exit_point(&self.paper_outline(), center, at_angle(center, radius, angle))
    }

    /// La rejilla radial en la que caen los vértices del dibujo, si el papel es redondo y casi
    /// todos caen en una. `cp` es el patrón de este documento.
    pub fn infer_polar_grid(&self, cp: &engine::cp::CreasePattern) -> Option<PolarGrid> {
        const MOST_SECTORS: u32 = 96;
        const MOST_RINGS: u32 = 32;
        const CLOSE: f64 = 2e-3;
        let Circle { center, radius } = self.round_paper()?;
        let outline = self.paper_outline();
        let mut used = vec![false; cp.vertices.len()];
        for c in cp.creases.iter().filter(|c| c.assignment.is_fold()) {
            used[c.v0] = true;
            used[c.v1] = true;
        }
        let (border, inner): (Vec<Point>, Vec<Point>) = (cp.vertices.iter().zip(used))
            .filter(|(_, used)| *used)
            .map(|(v, _)| (v.position.x, v.position.y))
            .filter(|&p| dist(center, p) > CLOSE * radius)
            .partition(|&p| on_outline(&outline, p, CLOSE * radius));
        // Los del borde no mandan: en un giro, los pliegues llegan a él por donde les toca.
        let points = if inner.is_empty() { &border } else { &inner };
        if points.is_empty() {
            return None;
        }
        let nearly_all = |off: &dyn Fn(Point) -> f64| {
            let close = points.iter().filter(|&&p| off(p) <= CLOSE * radius).count();
            10 * close >= 9 * points.len()
        };
        let sectors = (3..=MOST_SECTORS).find(|&n| {
            let step = TAU / f64::from(n);
            nearly_all(&|p| {
                let turns = angle_of(center, p) / step;
                (turns - turns.round()).abs() * step * dist(center, p)
            })
        })?;
        let rings = if inner.is_empty() {
            PolarGrid::default().rings
        } else {
            let fits = |n: &u32| {
                nearly_all(&|p| {
                    let k = dist(center, p) / radius * f64::from(*n);
                    (k - k.round()).abs() / f64::from(*n) * radius
                })
            };
            (2..=MOST_RINGS).find(fits).unwrap_or(0)
        };
        Some(PolarGrid { sectors, rings })
    }

    /// Las líneas de la rejilla radial, sin recortar al papel.
    pub fn polar_grid_lines(&self) -> Vec<Stroke> {
        let Some(grid) = self.polar_grid() else { return Vec::new() };
        let Circle { center, radius } = self.polar_frame();
        let outline = self.paper_outline();
        let mut lines = Vec::new();
        for k in 0..grid.sectors {
            let lejos = at_angle(center, radius, TAU * f64::from(k) / f64::from(grid.sectors));
            lines.extend(exit_point(&outline, center, lejos).map(|p| (center, p)));
        }
        // El último anillo de un papel redondo ya lo pinta el contorno.
        let anillos =
            if self.round_paper().is_some() { grid.rings.saturating_sub(1) } else { grid.rings };
        for k in 1..=anillos {
            let r = radius * f64::from(k) / f64::from(grid.rings);
            lines.extend(ring(center, at_angle(center, r, 0.0), CIRCLE_SIDES));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapping::{snap_drag_end, snap_point, SnapConfig, SnapKind};
    use engine::cp::CreaseAssignment;
    use SegmentAssignment::{Mountain, Valley};

    fn redondo() -> EditorDocument {
        EditorDocument::with_round_paper(2.0).unwrap()
    }

    fn cerca(a: Point, b: Point) -> bool {
        dist(a, b) < 1e-9
    }

    #[test]
    fn el_papel_redondo_se_reconoce_y_ocupa_su_caja() {
        let d = redondo();
        let c = d.round_paper().expect("es redondo");
        assert!(cerca(c.center, (1.0, 1.0)) && (c.radius - 1.0).abs() < 1e-9, "{c:?}");
        let (w, h) = d.paper_extent();
        assert!((w - 2.0).abs() < 1e-9 && (h - 2.0).abs() < 1e-9);
        assert!(d.check_integrity().is_ok());
        assert!(EditorDocument::default().round_paper().is_none());
        // Un octógono o un hexágono son polígonos, no círculos.
        let hexagono: Vec<Point> =
            (0..6).map(|k| at_angle((1.0, 1.0), 1.0, TAU * k as f64 / 6.0)).collect();
        assert!(circle_of(&hexagono).is_none());
        assert!(EditorDocument::with_round_paper(f64::NAN).is_err());
    }

    /// Un círculo de otro programa trae las coordenadas redondeadas y otro número de lados.
    #[test]
    fn reconoce_un_circulo_ajeno_y_no_un_ovalo() {
        let redondear = |v: f64| (v * 1000.0).round() / 1000.0;
        let ajeno: Vec<Point> = (0..50)
            .map(|k| at_angle((3.0, 5.0), 1.0, TAU * k as f64 / 50.0))
            .map(|(x, y)| (redondear(x), redondear(y)))
            .collect();
        assert!(circle_of(&ajeno).is_some());
        // Con los vértices que dejan los pliegues al llegar al borde, todos en el mismo lado.
        let mut partido = circle_outline(2.0);
        let (a, b) = (partido[0], partido[1]);
        for t in [0.8, 0.5, 0.2] {
            partido.insert(1, (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)));
        }
        let c = circle_of(&partido).expect("sigue siendo redondo");
        assert!(cerca(c.center, (1.0, 1.0)) && (c.radius - 1.0).abs() < 1e-9);
        let ovalo: Vec<Point> = ajeno.iter().map(|p| (p.0, p.1 * 1.2)).collect();
        assert!(circle_of(&ovalo).is_none());
    }

    #[test]
    fn guardar_y_abrir_conserva_el_papel_y_la_rejilla_radial() {
        let mut d = redondo();
        d.set_polar_grid(Some(PolarGrid { sectors: 12, rings: 5 }));
        let json = serde_json::to_string(&d).unwrap();
        let vuelta: EditorDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(vuelta.polar_grid(), d.polar_grid());
        assert!(vuelta.round_paper().is_some());
        // Un documento sin rejilla radial se escribe como siempre.
        let cuadrado = serde_json::to_string(&EditorDocument::default()).unwrap();
        assert!(!cuadrado.contains("polar"), "{cuadrado}");
    }

    #[test]
    fn la_rejilla_radial_sustituye_a_la_cuadrada_y_se_apaga_con_ella() {
        use crate::document::GridSpec;
        let mut d = redondo();
        assert_eq!(d.polar_grid(), Some(PolarGrid::default()));
        assert!(d.grid_families().is_empty(), "la cuadrada no se hereda");
        d.set_grid_spec(GridSpec::Off);
        assert_eq!(d.polar_grid(), None);
        assert!(d.polar_grid_lines().is_empty());
        d.set_grid_spec(GridSpec::Inherit);
        assert_eq!(d.polar_grid(), Some(PolarGrid::default()), "vuelve la misma");
        d.set_polar_grid(None);
        assert!(!d.grid_families().is_empty(), "sin radial, la de siempre");
    }

    #[test]
    fn el_iman_lleva_a_los_nudos_radiales_y_al_borde_exacto() {
        let mut d = redondo();
        // 5 no divide a 96: el radio acaba en mitad de un lado del contorno.
        d.set_polar_grid(Some(PolarGrid { sectors: 5, rings: 4 }));
        let cfg = SnapConfig::all(0.06);
        let centro = snap_point(&d, (1.02, 0.97), &cfg);
        assert!(cerca(centro.point, (1.0, 1.0)), "{centro:?}");
        let nudo = snap_point(&d, (1.03, 1.53), &cfg);
        assert!(cerca(nudo.point, (1.0, 1.5)) && nudo.kind == SnapKind::Grid, "{nudo:?}");
        let objetivo = at_angle((1.0, 1.0), 1.0, TAU / 5.0);
        let borde = snap_drag_end(&d, (1.0, 1.0), objetivo, &cfg);
        let salida = exit_point(&d.paper_outline(), (1.0, 1.0), objetivo).unwrap();
        assert!(cerca(borde.point, salida), "{borde:?} {salida:?}");
        assert!(on_outline(&d.paper_outline(), borde.point, 1e-12));
    }

    /// Repetir 5 veces en un contorno de 96 lados: cada copia tiene que llegar al borde, o el
    /// patrón no se puede construir.
    #[test]
    fn los_radios_repetidos_forman_un_patron() {
        for copies in [3, 5, 7, 8, 12, 16] {
            let mut d = redondo();
            let outline = d.paper_outline();
            let radial = Radial { center: (1.0, 1.0), copies, mirror: false };
            let radios = radial.strokes(&outline, (1.0, 1.0), (1.0, 2.0));
            assert_eq!(radios.len(), copies as usize);
            d.add_creases(&radios, Mountain).unwrap();
            // Y un anillo que pasa por ellos.
            let anillo = ring((1.0, 1.0), (1.0, 1.5), copies as usize);
            d.add_creases(&anillo, Valley).unwrap();
            let cp = d.to_crease_pattern().unwrap_or_else(|e| panic!("{copies}: {e:?}"));
            assert_eq!(cp.faces.len(), 2 * copies as usize, "{copies} copias");
        }
    }

    #[test]
    fn el_espejo_y_las_copias_que_coinciden_no_se_repiten() {
        let outline = redondo().paper_outline();
        let centro = (1.0, 1.0);
        let con = |copies, mirror| Radial { center: centro, copies, mirror };
        let inclinado = ((1.1, 1.5), (1.3, 1.6));
        assert_eq!(con(6, false).strokes(&outline, inclinado.0, inclinado.1).len(), 6);
        assert_eq!(con(6, true).strokes(&outline, inclinado.0, inclinado.1).len(), 12);
        // Un radio vertical es su propio espejo.
        assert_eq!(con(6, true).strokes(&outline, (1.0, 1.2), (1.0, 1.8)).len(), 6);
        // Un diámetro girado media vuelta es el mismo.
        assert_eq!(con(4, false).strokes(&outline, (1.0, 0.0), (1.0, 2.0)).len(), 2);
    }

    #[test]
    fn borrar_con_simetria_encuentra_las_copias() {
        let mut d = redondo();
        let radial = Radial { center: (1.0, 1.0), copies: 5, mirror: true };
        let trazos = radial.strokes(&d.paper_outline(), (1.0, 1.0), (1.4, 1.8));
        let ids = d.add_creases(&trazos, Mountain).unwrap();
        let otro = d.add_crease((1.0, 1.0), (1.0, 1.3), Valley).unwrap().unwrap();
        let mut hallados = radial.twins(&d, ids[3]);
        hallados.sort_unstable();
        assert_eq!(hallados, ids);
        assert_eq!(radial.twins(&d, otro), [otro]);
    }

    #[test]
    fn repetir_lo_elegido_no_duplica_lo_que_ya_esta() {
        let mut d = redondo();
        let id = d.add_crease((1.0, 1.2), (1.2, 1.5), Valley).unwrap().unwrap();
        let radial = Radial { center: d.paper_center(), copies: 8, mirror: false };
        assert_eq!(d.repeat_around(&[id], &radial).unwrap().len(), 7);
        assert!(d.repeat_around(&[id], &radial).unwrap().is_empty(), "ya estaban");
        assert_eq!(d.len(), 8);
    }

    #[test]
    fn un_circulo_fuera_del_centro_se_recorta_al_papel() {
        let d = redondo();
        let outline = d.paper_outline();
        let arcos: Vec<_> = ring((1.0, 2.0), (1.0, 1.4), 32)
            .into_iter()
            .flat_map(|(a, b)| inside_paper(&outline, a, b))
            .collect();
        assert!(!arcos.is_empty() && arcos.len() < 32);
        let c = d.round_paper().unwrap();
        assert!(arcos.iter().all(|s| dist(s.0, c.center) < 1.0 + 1e-9));
    }

    #[test]
    fn hacer_redonda_una_hoja_recorta_lo_de_fuera_y_se_puede_volver() {
        let mut d = EditorDocument::with_rect_paper(4.0, 2.0, 8).unwrap();
        d.add_crease((0.0, 1.0), (4.0, 1.0), Mountain).unwrap();
        d.add_crease((0.0, 0.0), (0.5, 0.5), Valley).unwrap(); // fuera del círculo
        d.make_round().unwrap();
        let c = d.round_paper().expect("redonda");
        assert!(cerca(c.center, (1.0, 1.0)), "la caja vuelve al origen: {c:?}");
        assert_eq!(d.len(), 1);
        let (a, b) = d.elements()[0].kind.endpoints();
        assert!(cerca(a, (0.0, 1.0)) && cerca(b, (2.0, 1.0)), "{a:?} {b:?}");
        assert!(d.to_crease_pattern().is_ok());
        d.make_square().unwrap();
        assert!(matches!(d.paper(), Paper::Square { size } if (size - 2.0).abs() < 1e-9));
        assert_eq!(d.polar_grid(), None);
    }

    #[test]
    fn cambiar_el_diametro_escala_el_dibujo() {
        for diametro in [5.0, 0.7] {
            let mut d = redondo();
            let radial = Radial { center: (1.0, 1.0), copies: 6, mirror: false };
            let trazos = radial.strokes(&d.paper_outline(), (1.0, 1.0), (1.0, 2.0));
            d.add_creases(&trazos, Mountain).unwrap();
            d.resize_round(diametro).unwrap();
            let c = d.round_paper().unwrap();
            assert!((c.radius - diametro / 2.0).abs() < 1e-9);
            assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 6, "sigue llegando al borde");
        }
        assert!(EditorDocument::default().resize_round(3.0).is_err());
    }

    #[test]
    fn la_rejilla_radial_se_deduce_del_dibujo() {
        use crate::generators::{radial_star, round_twist};
        let infer = |d: &EditorDocument| d.infer_polar_grid(&d.to_crease_pattern().unwrap());
        let star = radial_star(14, 2.0).unwrap();
        assert_eq!(infer(&star), Some(PolarGrid { sectors: 14, rings: 8 }));
        let twist = round_twist(6, 0.3, 30.0, 2.0).unwrap();
        assert_eq!(infer(&twist), Some(PolarGrid { sectors: 6, rings: 10 }));
        // Una hoja cuadrada no la tiene, y una redonda con vértices en cualquier sitio tampoco.
        assert_eq!(infer(&EditorDocument::default()), None);
        let mut suelto = redondo();
        for (x, y) in [(1.313, 1.171), (0.671, 1.297), (0.533, 0.779), (1.217, 0.623)] {
            let outline = suelto.paper_outline();
            let mut lines = inside_paper(&outline, (x, 0.0), (x, 2.0));
            lines.extend(inside_paper(&outline, (0.0, y), (2.0, y)));
            suelto.add_creases(&lines, Mountain).unwrap();
        }
        assert_eq!(infer(&suelto), None);
    }

    #[test]
    fn empezar_de_cero_quita_la_rejilla_radial() {
        let mut d = redondo();
        assert!(!d.is_blank_sheet());
        d.reset_to_blank_sheet().unwrap();
        assert!(d.is_blank_sheet());
        assert_eq!(d.polar_grid(), None);
    }

    /// Voltear un papel redondo lo deja redondo, y un vértice de grado 4 en su centro pliega.
    #[test]
    fn un_papel_redondo_se_pliega_como_cualquiera() {
        let mut d = redondo();
        for (p, kind) in [
            ((1.0, 2.0), Mountain),
            ((0.0, 1.0), Mountain),
            ((1.0, 0.0), Mountain),
            ((2.0, 1.0), Valley),
        ] {
            d.add_crease((1.0, 1.0), p, kind).unwrap();
        }
        d.flip(crate::document::FlipAxis::Horizontal);
        assert!(d.round_paper().is_some());
        let cp = d.to_crease_pattern().unwrap();
        assert!(engine::flat_fold::local_flat_foldability_check(&cp, 1e-6).is_ok());
        let bordes = cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border).count();
        assert_eq!(bordes, CIRCLE_SIDES);
    }

    #[test]
    fn cortar_un_circulo_tiene_que_caber() {
        let mut d = EditorDocument::default();
        assert!(d.cut_to_circle(Circle { center: (0.3, 0.3), radius: 0.5 }).is_err());
        assert!(d.cut_to_circle(Circle { center: (5.0, 0.3), radius: 0.5 }).is_err());
        assert_eq!(d, EditorDocument::default(), "un corte rechazado no toca nada");
        d.add_crease((0.6, 0.0), (0.6, 2.0), Mountain).unwrap();
        d.cut_to_circle(Circle { center: (0.6, 0.6), radius: 0.5 }).unwrap();
        assert!((d.round_paper().unwrap().radius - 0.5).abs() < 1e-9);
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 2);
    }

    /// Un óvalo solo, en una hoja rectangular: no toca el borde y aun así es un patrón.
    #[test]
    fn un_ovalo_suelto_en_un_rectangulo_es_un_patron() {
        let mut d = EditorDocument::with_rect_paper(3.0, 2.0, 8).unwrap();
        for k in 1..=3 {
            let k = f64::from(k) / 3.0;
            let anillo = oval((1.5, 1.0), (1.5 + 1.2 * k, 1.0 + 0.7 * k), 24);
            assert_eq!(anillo.len(), 24);
            d.add_creases(&anillo, Mountain).unwrap();
        }
        let cp = d.to_crease_pattern().expect("se une solo");
        assert_eq!(cp.faces.len(), 1 + 2 * 3);
        assert_eq!(cp.creases.iter().filter(|c| c.assignment.is_fold()).count(), 3 * 24);
        assert_eq!(d.len(), 3 * 24, "los tramos auxiliares no son del dibujo");
    }

    #[test]
    fn el_ovalo_llena_su_caja() {
        let anillo = oval((1.0, 1.0), (1.8, 0.5), 32);
        let puntos: Vec<Point> = anillo.iter().map(|s| s.0).collect();
        let (lo, hi) = bounds(&puntos);
        assert!(cerca(lo, (0.2, 0.5)) && cerca(hi, (1.8, 1.5)), "{lo:?} {hi:?}");
        assert!(anillo.windows(2).all(|w| w[0].1 == w[1].0), "sin saltos");
        // Aplastado no es un óvalo.
        assert!(oval((1.0, 1.0), (1.8, 1.0), 32).is_empty());
    }

    #[test]
    fn cortar_un_ovalo_deja_una_hoja_ovalada() {
        let mut d = EditorDocument::with_rect_paper(3.0, 2.0, 8).unwrap();
        d.add_crease((0.0, 1.0), (3.0, 1.0), Mountain).unwrap();
        let antes = d.clone();
        assert!(d.cut_to_oval((1.5, 1.0), (3.5, 1.5)).is_err());
        assert_eq!(d, antes, "si no cabe no se toca nada");
        d.cut_to_oval((1.5, 1.0), (2.75, 1.75)).unwrap();
        let (w, h) = d.paper_extent();
        assert!((w - 2.5).abs() < 1e-9 && (h - 1.5).abs() < 1e-9, "{w} x {h}");
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 2, "el pliegue llega a los bordes");
        // En una caja cuadrada es un círculo, con su rejilla.
        let mut d = EditorDocument::default();
        d.cut_to_oval((1.0, 1.0), (1.5, 1.5)).unwrap();
        assert!(d.round_paper().is_some() && d.polar_grid().is_some());
    }

    #[test]
    fn de_redondo_a_rectangular_se_conserva_el_dibujo() {
        let mut d = redondo();
        d.add_crease((1.0, 0.0), (1.0, 2.0), Mountain).unwrap();
        d.make_rect().unwrap();
        assert!(matches!(d.paper(), Paper::Rect { .. }) && d.polar_grid().is_none());
        assert_eq!((d.paper_extent(), d.len()), ((2.0, 2.0), 1));
    }

    #[test]
    fn lo_que_ya_esta_dentro_no_se_mueve() {
        let outline = redondo().paper_outline();
        let trazo = ((0.7123, 0.9), (1.3, 1.1 / 3.0));
        assert_eq!(inside_paper(&outline, trazo.0, trazo.1), [trazo]);
        // Y sobre el borde no queda nada.
        assert!(inside_paper(&outline, outline[3], outline[4]).is_empty());
    }
}
