//! El patrón o el árbol como IMAGEN, para los modelos que ven.
//!
//! No es el PNG de exportar (`formats::raster`), que se dibuja para una persona: aquí el tamaño
//! es el que un modelo aprovecha, se puede ampliar una zona y lo que se marca va numerado. Los
//! números se explican en el texto que acompaña a la imagen, así que no hace falta ninguna letra.
//! Los colores sí son los mismos.

use editor_core::document::{EditorDocument, ElementId, FoldState};
use formats::style::{stroke_for_element, ExportProfile, Stroke as Role};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tiny_skia::{
    Color, FillRule, LineCap, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, StrokeDash, Transform,
};

use crate::compute;
use crate::edit::Pt;
use crate::error::{ErrorCode, ToolError};
use crate::fold::{self, Solved};
use crate::motion::{self, LastMotion, MotionNotes};
use crate::view::{flap_views, rounded, Region};

/// Lado mayor de la imagen, en píxeles: se distinguen los pliegues y cuesta poco leerla.
pub const LONG_SIDE: u32 = 1024;
/// El menor, por estrecho que sea el papel.
const SHORT_SIDE: f64 = 128.0;
/// Aire alrededor de lo pedido, en píxeles.
pub(crate) const MARGIN: f64 = 40.0;
/// Lo que se puede ampliar, como parte del lado del papel.
const CLOSEST: f64 = 0.005;
/// Con más líneas que estas a la vista, más finas.
const CROWDED: usize = 400;

const INK: [u8; 3] = [0, 0, 0];
const UNASSIGNED: [u8; 3] = [0x1f, 0x99, 0x3d];
const GLOW: [u8; 3] = [0xff, 0xd5, 0x33];
/// La cara del papel y su dorso.
pub(crate) const FACE: [u8; 3] = [0xfb, 0xf3, 0xdc];
pub(crate) const BACK: [u8; 3] = [0x9c, 0xbc, 0xe0];
const TROUBLE: [u8; 3] = [0xf5, 0x7c, 0x00];
/// Zonas vecinas, con tonos distintos.
const TINTS: [[u8; 3]; 6] = [
    [0xff, 0xe0, 0xb2],
    [0xc8, 0xe6, 0xc9],
    [0xe1, 0xbe, 0xe7],
    [0xb2, 0xeb, 0xf2],
    [0xf8, 0xbb, 0xd0],
    [0xe6, 0xee, 0x9c],
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Subject {
    /// The crease pattern on the unfolded paper.
    #[default]
    Pattern,
    /// The stick figure, with every joint numbered.
    Tree,
    /// The figure folded flat, with the layers that are really on top.
    Folded,
    /// The paper in 3D at one moment of the folding, seen from any angle.
    Motion,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Seen {
    #[default]
    Front,
    /// What the back shows, NOT mirrored: every point keeps its coordinates.
    Back,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PictureRequest {
    pub what: Subject,
    /// Zoom into this area of the paper, such as the region of a flap (default: all of it). With
    /// what=folded, an area of the folded figure; with what=motion, wherever that paper is by then.
    pub region: Option<Region>,
    /// Ids of lines to highlight in yellow.
    pub highlight: Vec<ElementId>,
    /// Tint and number the area of each flap. With what=folded, number where each tip is.
    pub flaps: bool,
    /// Circle and number the points that do not fold flat, as validate finds them.
    pub problems: bool,
    /// Only for what=folded: the side you look from.
    pub from: Seen,
    /// Only for what=motion: how folded, from 0 (flat paper) to 100 (finished figure). Default 50.
    pub fold: Option<f64>,
    /// Only for what=motion: degrees the paper is turned on the table. Default 30.
    pub turn: Option<f64>,
    /// Only for what=motion: 0 looks straight at the front, 90 from the side, 180 from behind.
    /// Default 50.
    pub tilt: Option<f64>,
}

/// Un número de la imagen y la parte de la figura que es.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Label {
    pub number: usize,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trouble {
    pub number: usize,
    pub rules: Vec<&'static str>,
    pub at: Pt,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Troubles {
    pub points: Vec<Trouble>,
    /// Los que no son de un punto: el patrón no cierra.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub general: Vec<String>,
    /// Puntos que fallan y no se ven: caen fuera de la imagen o ya hay demasiados.
    pub not_shown: usize,
}

/// Lo que se cuenta con la imagen. Una lista vacía es que se pidió y no hay; ausente, que no se
/// pidió.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Notes {
    pub width: u32,
    pub height: u32,
    /// Lo que abarca la imagen de borde a borde: `min` es la esquina de abajo a la izquierda. En 3D
    /// no hay: un píxel no es un punto del papel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<Region>,
    pub legend: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flaps: Option<Vec<Label>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problems: Option<Troubles>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<Label>>,
    /// Capas de papel donde más hay, en la figura plegada.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub most_layers: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<MotionNotes>,
}

impl Notes {
    pub(crate) fn of(width: u32, height: u32, legend: &'static str) -> Notes {
        Notes {
            width,
            height,
            area: None,
            legend,
            flaps: None,
            problems: None,
            parts: None,
            most_layers: None,
            motion: None,
        }
    }
}

pub struct Picture {
    pub png: Vec<u8>,
    pub notes: Notes,
}

/// `going` corta el cálculo de las capas, que solo hace falta para el papel plegado.
pub fn picture(
    doc: &EditorDocument,
    ask: &PictureRequest,
    going: impl Fn() -> bool + Sync,
) -> Result<Picture, ToolError> {
    picture_again(doc, ask, &LastMotion::default(), going)
}

/// [`picture`] aprovechando el último movimiento calculado, y dejando este para la siguiente.
pub fn picture_again(
    doc: &EditorDocument,
    ask: &PictureRequest,
    last: &LastMotion,
    going: impl Fn() -> bool + Sync,
) -> Result<Picture, ToolError> {
    if ask.from != Seen::Front && ask.what != Subject::Folded {
        return Err(ToolError::invalid("from es solo de la figura plegada (what=folded)"));
    }
    let of_motion = ask.fold.is_some() || ask.turn.is_some() || ask.tilt.is_some();
    if of_motion && ask.what != Subject::Motion {
        return Err(ToolError::invalid("fold, turn y tilt son solo del papel en 3D (what=motion)"));
    }
    match ask.what {
        Subject::Motion => motion::motion(doc, ask, last, &going),
        Subject::Folded => folded(doc, ask, &mut || going()),
        Subject::Pattern => pattern(doc, ask),
        Subject::Tree => {
            if *ask != (PictureRequest { what: Subject::Tree, ..Default::default() }) {
                return Err(ToolError::invalid(
                    "region, highlight, flaps y problems son del patrón, no del árbol",
                ));
            }
            tree(doc)
        }
    }
}

fn pattern(doc: &EditorDocument, ask: &PictureRequest) -> Result<Picture, ToolError> {
    let (width, height) = doc.paper_extent();
    let side = width.max(height);
    let whole = Region { min: Pt { x: 0.0, y: 0.0 }, max: Pt { x: width, y: height } };
    let region = ask.region.unwrap_or(whole);
    let inside = region.min.x < width
        && region.min.y < height
        && region.max.x > 0.0
        && region.max.y > 0.0
        && region.max.x - region.min.x <= 10.0 * side
        && region.max.y - region.min.y <= 10.0 * side;
    let least = CLOSEST * side;
    let wide = region.max.x - region.min.x >= least && region.max.y - region.min.y >= least;
    if !(inside && wide) {
        return Err(ToolError::invalid(format!(
            "region debe tocar el papel ({width} x {height}) y medir al menos {least} por lado"
        )));
    }
    if let Some(id) = ask.highlight.iter().find(|id| doc.element(**id).is_none()) {
        return Err(ToolError::new(ErrorCode::NotFound, format!("no existe el trazo {id}")));
    }

    let mut canvas = Canvas::new(region)?;
    let flaps = ask.flaps.then(|| flap_views(doc));
    for (i, flap) in flaps.iter().flatten().enumerate() {
        canvas.area(flap.region, TINTS[i % TINTS.len()]);
    }

    // Las auxiliares al fondo y las montes arriba, como al exportar.
    let shown: Vec<_> = doc.elements().iter().filter(|e| doc.element_visible(e)).collect();
    let in_view = shown.iter().filter(|e| canvas.sees(e.kind.endpoints())).count();
    let thick = if in_view > CROWDED { 1.4 } else { 2.4 };
    for e in shown.iter().filter(|e| ask.highlight.contains(&e.id)) {
        canvas.line(e.kind.endpoints(), GLOW, thick + 8.0, false);
    }
    for role in [Role::Auxiliary, Role::Border, Role::Valley, Role::Mountain] {
        if role == Role::Border {
            let outline = doc.paper_outline();
            for (i, a) in outline.iter().enumerate() {
                canvas.line((*a, outline[(i + 1) % outline.len()]), INK, 3.0, false);
            }
        }
        for e in shown.iter().filter(|e| stroke_for_element(e) == role) {
            let rgb = ExportProfile::Color.style(role).rgb;
            let folds = matches!(role, Role::Valley | Role::Mountain);
            // Su monte o valle es un marcador: pintarlo sería afirmar algo que no se sabe.
            let color = match e.info.fold {
                FoldState::Unassigned if folds => UNASSIGNED,
                _ => [rgb.0, rgb.1, rgb.2],
            };
            canvas.line(e.kind.endpoints(), color, thick, role == Role::Auxiliary);
        }
    }

    let flaps = flaps.map(|all| {
        let label = |(i, f): (usize, crate::view::FlapView)| {
            let Region { min, max } = f.region;
            canvas.badge((0.5 * (min.x + max.x), 0.5 * (min.y + max.y)), (0.0, 0.0), i + 1, INK);
            Label { number: i + 1, name: f.name }
        };
        all.into_iter().enumerate().map(label).collect()
    });
    let problems = ask.problems.then(|| troubles(doc, side, &mut canvas));
    canvas.finish(
        side,
        "red = mountain, blue = valley, green = fold without mountain or valley yet, black = paper \
         edge or cut, dashed gray = reference or unfolded line, yellow = highlighted, orange \
         circle = problem. Hidden layers are not drawn",
        |notes| (notes.flaps, notes.problems) = (flaps, problems),
    )
}

/// Rodea y numera cada punto que falla, UNA vez aunque incumpla varias reglas.
fn troubles(doc: &EditorDocument, side: f64, canvas: &mut Canvas) -> Troubles {
    let mut out = Troubles { points: Vec::new(), general: Vec::new(), not_shown: 0 };
    let mut found: Vec<(Pt, Vec<&'static str>)> = Vec::new();
    for p in compute::check(doc).problems {
        match p.at {
            None => out.general.push(p.detail.unwrap_or_else(|| p.rule.to_string())),
            Some(at) => match found.iter_mut().find(|(q, _)| *q == at) {
                Some((_, rules)) => rules.push(p.rule),
                None => found.push((at, vec![p.rule])),
            },
        }
    }
    for (at, rules) in found {
        if out.points.len() == compute::MAX_DETAILS || !canvas.holds((at.x, at.y)) {
            out.not_shown += 1;
            continue;
        }
        let number = out.points.len() + 1;
        canvas.ring((at.x, at.y));
        canvas.badge((at.x, at.y), (22.0, -22.0), number, TROUBLE);
        out.points.push(Trouble { number, rules, at: rounded((at.x, at.y), side) });
    }
    out
}

/// La figura plegada: en cada zona, el papel que queda encima, y una línea donde cambia.
fn folded(
    doc: &EditorDocument,
    ask: &PictureRequest,
    going: &mut dyn FnMut() -> bool,
) -> Result<Picture, ToolError> {
    if ask.problems || !ask.highlight.is_empty() {
        return Err(ToolError::invalid("highlight y problems son del patrón, no de la figura"));
    }
    let Solved { figure, layers } = fold::solve(doc, going)?;
    let whole = fold::bounds(figure.at.iter().copied(), figure.side());
    let region = ask.region.unwrap_or(whole);
    let least = CLOSEST * figure.side();
    let (w, h) = (region.max.x - region.min.x, region.max.y - region.min.y);
    let touches = region.min.x < whole.max.x
        && region.max.x > whole.min.x
        && region.min.y < whole.max.y
        && region.max.y > whole.min.y;
    if !(touches && w >= least && h >= least && w.max(h) <= 10.0 * figure.side()) {
        return Err(ToolError::invalid(format!(
            "region debe tocar la figura, que va de ({}, {}) a ({}, {}), y medir al menos {least} \
             por lado",
            whole.min.x, whole.min.y, whole.max.x, whole.max.y
        )));
    }
    let mut canvas = Canvas::new(region)?;
    let (graph, sheets) = (layers.graph(), figure.sheets());
    let front = ask.from == Seen::Front;
    // Las pilas van de delante a atrás.
    let top = |cell: usize| {
        let stack = &layers.state.stacks[cell];
        if front { stack.first() } else { stack.last() }.map(|&f| f as usize)
    };
    for (cell, points) in graph.cells_points.iter().enumerate() {
        let Some(face) = top(cell) else { continue };
        let color = if figure.shows_back(face) == front { BACK } else { FACE };
        canvas.polygon(points.iter().map(|&i| graph.points[i].into()), color);
    }
    for (ends, cells) in graph.segments_points.iter().zip(&graph.segments_cells) {
        let sheet = |c: usize| top(c).map(|f| sheets[f]);
        let same = matches!(cells[..], [a, b] if sheet(a) == sheet(b));
        if !same && cells.iter().any(|&c| top(c).is_some()) {
            let [a, b] = ends.map(|i| graph.points[i].into());
            canvas.line((a, b), INK, 1.8, false);
        }
    }
    let flaps = ask.flaps.then(|| {
        let mut taken: Vec<engine::refold::P> = Vec::new();
        let label = |(i, flap): (usize, &editor_core::flaps::Flap)| {
            if let Some(face) = figure.face_at(flap.tip) {
                let tip = figure.map(face).apply(flap.tip);
                // Las puntas suelen caer unas sobre otras: sus números, en columna.
                let close = |q: &&engine::refold::P| {
                    (q[0] - tip[0]).hypot(q[1] - tip[1]) * canvas.scale < 30.0
                };
                let below = taken.iter().filter(close).count();
                canvas.badge(tip.into(), (0.0, 32.0 * below as f32), i + 1, INK);
                taken.push(tip);
            }
            Label { number: i + 1, name: flap.name.clone() }
        };
        doc.flaps().iter().enumerate().map(label).collect()
    });
    let most = layers.state.stacks.iter().map(Vec::len).max();
    canvas.finish(
        figure.side(),
        "the figure folded flat, in its own coordinates (area), which fold_figure uses. cream = front \
         of the paper, blue = back of the paper, black = edge of a layer. Only what is on top shows",
        |notes| (notes.flaps, notes.most_layers) = (flaps, most),
    )
}

fn tree(doc: &EditorDocument) -> Result<Picture, ToolError> {
    let tree = doc.tree();
    if tree.is_empty() {
        return Err(ToolError::new(ErrorCode::NotFound, "no hay ningún árbol dibujado"));
    }
    let nodes = tree.nodes();
    let edge = |pick: fn(f64, f64) -> f64| {
        let first = (nodes[0].x, nodes[0].y);
        nodes.iter().fold(first, |m, p| (pick(m.0, p.x), pick(m.1, p.y)))
    };
    let (lo, hi) = (edge(f64::min), edge(f64::max));
    let side = (hi.0 - lo.0).max(hi.1 - lo.1).max(1e-6);
    // Uno recto no tiene ancho.
    let grow = |a: f64, b: f64| (0.5 * (0.2 * side - (b - a))).max(0.0);
    let (gx, gy) = (grow(lo.0, hi.0), grow(lo.1, hi.1));
    let mut canvas = Canvas::new(Region {
        min: Pt { x: lo.0 - gx, y: lo.1 - gy },
        max: Pt { x: hi.0 + gx, y: hi.1 + gy },
    })?;
    for e in tree.edges() {
        let ends = [e.a, e.b].map(|i| (nodes[i].x, nodes[i].y));
        canvas.line((ends[0], ends[1]), INK, 4.0, false);
    }
    let parts = (0..nodes.len())
        .map(|i| {
            canvas.badge((nodes[i].x, nodes[i].y), (0.0, 0.0), i + 1, INK);
            Label { number: i + 1, name: tree.handle(i) }
        })
        .collect();
    canvas.finish(side, "each number is a joint or tip; the lines are the bones", |notes| {
        notes.parts = Some(parts);
    })
}

/// La imagen que se va pintando, y cómo se pasa del papel a ella.
struct Canvas {
    map: Pixmap,
    area: Region,
    scale: f64,
}

impl Canvas {
    /// Con `region` centrada, sin deformarla y con aire alrededor.
    fn new(region: Region) -> Result<Canvas, ToolError> {
        let (w, h) = (region.max.x - region.min.x, region.max.y - region.min.y);
        let long = f64::from(LONG_SIDE);
        let scale = (long - 2.0 * MARGIN) / w.max(h);
        let pixels = |v: f64| (v * scale + 2.0 * MARGIN).round().clamp(SHORT_SIDE, long);
        let (width, height) = (pixels(w), pixels(h));
        let mut map = Pixmap::new(width as u32, height as u32)
            .ok_or_else(|| ToolError::new(ErrorCode::Internal, "no se pudo crear la imagen"))?;
        map.fill(Color::WHITE);
        let (cx, cy) = (0.5 * (region.min.x + region.max.x), 0.5 * (region.min.y + region.max.y));
        let (dx, dy) = (0.5 * width / scale, 0.5 * height / scale);
        let area =
            Region { min: Pt { x: cx - dx, y: cy - dy }, max: Pt { x: cx + dx, y: cy + dy } };
        Ok(Canvas { map, area, scale })
    }

    fn at(&self, p: (f64, f64)) -> (f32, f32) {
        (
            ((p.0 - self.area.min.x) * self.scale) as f32,
            ((self.area.max.y - p.1) * self.scale) as f32,
        )
    }

    fn holds(&self, (x, y): (f64, f64)) -> bool {
        let Region { min, max } = self.area;
        (min.x..=max.x).contains(&x) && (min.y..=max.y).contains(&y)
    }

    /// ¿Puede verse? Mira la caja de la línea: solo se usa para contar.
    fn sees(&self, (a, b): ((f64, f64), (f64, f64))) -> bool {
        let Region { min, max } = self.area;
        a.0.min(b.0) <= max.x
            && a.0.max(b.0) >= min.x
            && a.1.min(b.1) <= max.y
            && a.1.max(b.1) >= min.y
    }

    fn stroke(&mut self, path: Option<Path>, color: [u8; 3], width: f32, dashed: bool) {
        let Some(path) = path else { return };
        let stroke = Stroke {
            width,
            line_cap: if dashed { LineCap::Butt } else { LineCap::Round },
            dash: if dashed { StrokeDash::new(vec![6.0, 6.0], 0.0) } else { None },
            ..Default::default()
        };
        self.map.stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
    }

    fn line(&mut self, ends: ((f64, f64), (f64, f64)), color: [u8; 3], width: f32, dashed: bool) {
        if !self.sees(ends) {
            return;
        }
        let (a, b) = (self.at(ends.0), self.at(ends.1));
        let mut path = PathBuilder::new();
        path.move_to(a.0, a.1);
        path.line_to(b.0, b.1);
        self.stroke(path.finish(), color, width, dashed);
    }

    /// Sin suavizar: entre dos zonas vecinas no debe asomar el fondo.
    fn polygon(&mut self, points: impl Iterator<Item = (f64, f64)>, color: [u8; 3]) {
        let mut path = PathBuilder::new();
        for (i, p) in points.enumerate() {
            let (x, y) = self.at(p);
            if i == 0 {
                path.move_to(x, y);
            } else {
                path.line_to(x, y);
            }
        }
        path.close();
        let Some(path) = path.finish() else { return };
        let fill = Paint { anti_alias: false, ..paint(color) };
        self.map.fill_path(&path, &fill, FillRule::Winding, Transform::identity(), None);
    }

    fn area(&mut self, region: Region, color: [u8; 3]) {
        let (left, bottom) = self.at((region.min.x, region.min.y));
        let (right, top) = self.at((region.max.x, region.max.y));
        if let Some(rect) = Rect::from_ltrb(left, top, right, bottom) {
            self.map.fill_rect(rect, &paint(color), Transform::identity(), None);
        }
    }

    fn ring(&mut self, p: (f64, f64)) {
        let (x, y) = self.at(p);
        self.stroke(PathBuilder::from_circle(x, y, 12.0), TROUBLE, 3.5, false);
    }

    /// Un número en una placa blanca, entera dentro de la imagen aunque el punto esté en el borde.
    fn badge(&mut self, p: (f64, f64), shift: (f32, f32), number: usize, color: [u8; 3]) {
        if !self.holds(p) {
            return;
        }
        const DIGIT: (f32, f32) = (8.0, 14.0);
        const STEP: f32 = 13.0;
        const PAD: f32 = 7.0;
        let digits: Vec<usize> =
            number.to_string().bytes().map(|b| usize::from(b - b'0')).collect();
        let (w, h) = (STEP * (digits.len() - 1) as f32 + DIGIT.0 + 2.0 * PAD, DIGIT.1 + 2.0 * PAD);
        let (x, y) = self.at(p);
        let fit =
            |v: f32, size: f32, most: u32| (v - 0.5 * size).clamp(2.0, most as f32 - size - 2.0);
        let (x, y) =
            (fit(x + shift.0, w, self.map.width()), fit(y + shift.1, h, self.map.height()));
        let Some(plate) = Rect::from_xywh(x, y, w, h) else { return };
        self.map.fill_rect(plate, &paint([255; 3]), Transform::identity(), None);
        self.stroke(Some(PathBuilder::from_rect(plate)), color, 1.5, false);
        for (i, digit) in digits.into_iter().enumerate() {
            let (left, top) = (x + PAD + STEP * i as f32, y + PAD);
            let mut path = PathBuilder::new();
            for (k, [a, b]) in SEGMENTS.into_iter().enumerate() {
                if DIGITS[digit] >> k & 1 == 1 {
                    path.move_to(left + a.0 * DIGIT.0, top + a.1 * DIGIT.1);
                    path.line_to(left + b.0 * DIGIT.0, top + b.1 * DIGIT.1);
                }
            }
            self.stroke(path.finish(), INK, 2.4, false);
        }
    }

    fn finish(
        self,
        side: f64,
        legend: &'static str,
        fill: impl FnOnce(&mut Notes),
    ) -> Result<Picture, ToolError> {
        let png = self.map.encode_png().map_err(|e| {
            ToolError::new(ErrorCode::Internal, format!("no se pudo crear la imagen: {e}"))
        })?;
        let corner = |p: Pt| rounded((p.x, p.y), side);
        let area = Region { min: corner(self.area.min), max: corner(self.area.max) };
        let mut notes =
            Notes { area: Some(area), ..Notes::of(self.map.width(), self.map.height(), legend) };
        fill(&mut notes);
        Ok(Picture { png, notes })
    }
}

fn paint([r, g, b]: [u8; 3]) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(r, g, b, 255);
    paint
}

/// Los siete trazos de una cifra de reloj: arriba, derecha (dos), abajo, izquierda (dos) y centro.
const SEGMENTS: [[(f32, f32); 2]; 7] = [
    [(0.0, 0.0), (1.0, 0.0)],
    [(1.0, 0.0), (1.0, 0.5)],
    [(1.0, 0.5), (1.0, 1.0)],
    [(0.0, 1.0), (1.0, 1.0)],
    [(0.0, 0.5), (0.0, 1.0)],
    [(0.0, 0.0), (0.0, 0.5)],
    [(0.0, 0.5), (1.0, 0.5)],
];
/// Qué trazos lleva cada cifra, del 0 al 9.
const DIGITS: [u8; 10] = [
    0b011_1111, 0b000_0110, 0b101_1011, 0b100_1111, 0b110_0110, 0b110_1101, 0b111_1101, 0b000_0111,
    0b111_1111, 0b110_1111,
];
