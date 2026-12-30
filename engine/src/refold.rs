//! Doblar una figura YA PLEGADA por una línea cualquiera, y saber qué pliegues deja en el papel.
//!
//! No hay catálogo de texturas ni de técnicas: hay una línea y unos trozos de papel que se reflejan en
//! ella. Plisar, invertir una punta, hundirla, afilarla o hacer una teja son combinaciones de esto.
//!
//! # Qué se puede mover
//!
//! Al reflejar una parte del papel el resto no se rompe si la frontera entre las dos cae sobre la
//! línea. Así que lo que se mueve son TROZOS enteros ([`Piece`]): las partes conexas del papel que en
//! la figura plegada quedan al otro lado. Una capa que no está suelta forma parte de un trozo mayor.
//!
//! En la frontera el papel cambia: donde era liso aparece un pliegue y donde había uno desaparece
//! ([`Refold`]). Los demás pliegues siguen donde estaban.
//!
//! # Montes y valles
//!
//! Con [`Toward::Front`] o [`Toward::Back`] el trozo pasa entero por delante o por detrás, y los pliegues
//! que ya había no cambian. Con [`Toward::Any`] los de ese trozo quedan libres y los decide el orden de
//! capas ([`crate::mv_assign`]): así salen los dobleces invertidos y los hundidos.
//!
//! La geometría cierra siempre; que las capas no se atraviesen NO se comprueba aquí.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::cp::{CreaseAssignment, CreasePattern, FaceId};
use crate::flat_diagnosis::{convexify_with_parents, flat_frame, HOLONOMY_REL_TOLERANCE};
use crate::flat_layers::job::{FlatLayerJob, LayerParams};
use crate::flat_layers::solver::marks_of_cp;
use crate::flat_layers::{build_overlay, FlatInput};

pub type P = [f64; 2];

/// Lo que se perdona al decir por dónde pasa la línea, como parte del lado del papel: si roza un
/// vértice, pasa por él. Un modelo escribe pocas cifras, y un tramo de una millonésima no se pliega.
const NEAR: f64 = 5e-4;
/// Lo que se considera estar en la línea.
const ON: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq, Error)]
pub enum RefoldError {
    #[error("el patrón no pliega plano: corrígelo antes de doblar la figura")]
    NotFlat,
    #[error("la línea necesita dos puntos distintos y separados")]
    BadLine,
    #[error("al lado que hay que mover no hay papel: la línea no corta la figura por ahí")]
    NothingBeyond,
    #[error("la línea deja toda la figura al mismo lado: no hay nada que doblar")]
    NothingStays,
    #[error("ningún trozo suelto contiene lo que has indicado")]
    NoSuchPiece,
}

/// Una isometría del plano.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Map {
    m: [P; 2],
    t: P,
}

impl Map {
    const IDENTITY: Map = Map { m: [[1.0, 0.0], [0.0, 1.0]], t: [0.0, 0.0] };

    pub fn apply(&self, [x, y]: P) -> P {
        let [a, b] = self.m;
        [a[0] * x + a[1] * y + self.t[0], b[0] * x + b[1] * y + self.t[1]]
    }

    fn after(&self, first: &Map) -> Map {
        let t = self.apply(first.t);
        let column = |k: usize| {
            let p = self.apply([first.m[0][k], first.m[1][k]]);
            [p[0] - self.t[0], p[1] - self.t[1]]
        };
        let (x, y) = (column(0), column(1));
        Map { m: [[x[0], y[0]], [x[1], y[1]]], t }
    }

    pub fn inverse(&self) -> Map {
        let [a, b] = self.m;
        let m = [[a[0], b[0]], [a[1], b[1]]];
        let back = Map { m, t: [0.0, 0.0] }.apply(self.t);
        Map { m, t: [-back[0], -back[1]] }
    }

    fn flips(&self) -> bool {
        self.m[0][0] * self.m[1][1] - self.m[0][1] * self.m[1][0] < 0.0
    }
}

/// Un punto del papel y dónde está en la figura: lo que no se mueve de un doblez al siguiente.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hold {
    paper: P,
    map: Map,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    /// Hacia quien mira.
    Front,
    Back,
    /// Como quepa: por dentro, por fuera o hundido.
    Any,
}

/// La figura plegada, con las caras convexas del patrón y dónde cae cada una.
#[derive(Debug, Clone)]
pub struct Folded {
    /// El patrón partido en caras convexas; sus primeros pliegues son los del original, en orden.
    pub cp: CreasePattern,
    /// La cara del patrón original de cada cara.
    pub parents: Vec<FaceId>,
    /// Pliegues del patrón original.
    originals: usize,
    /// Dónde está cada vértice en la figura.
    pub at: Vec<P>,
    maps: Vec<Map>,
    side: f64,
}

/// Un trozo que se puede mover por su cuenta.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// Las caras que tienen algo al otro lado de la línea.
    pub faces: Vec<usize>,
    /// Lo que se mueve, en el papel: polígonos convexos.
    pub paper: Vec<Vec<P>>,
    pub area: f64,
}

/// Los pliegues que cambian con un doblez.
#[derive(Debug, Clone, PartialEq)]
pub struct Refold {
    /// Pliegues nuevos, en el papel.
    pub add: Vec<(P, P, CreaseAssignment)>,
    /// Pliegues que ya estaban en la línea (índices del patrón original) y lo que pasan a ser.
    pub change: Vec<(usize, CreaseAssignment)>,
    /// La parte del papel que se ha movido.
    pub moved: Vec<Vec<P>>,
    /// Lo que sigue en su sitio, para la figura siguiente.
    pub hold: Hold,
}

/// Una línea de la figura y el lado que se mueve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    a: P,
    /// Unitario, hacia el lado que se mueve.
    normal: P,
}

impl Line {
    /// Por `a` y `b`; se mueve el lado de `toward`.
    pub fn through(a: P, b: P, toward: P) -> Result<Line, RefoldError> {
        let (d, l) = unit(a, b).ok_or(RefoldError::BadLine)?;
        let mut line = Line { a, normal: [-d[1], d[0]] };
        let s = line.beyond(toward);
        if s.is_nan() || s.abs() <= ON * l {
            return Err(RefoldError::BadLine);
        }
        if s < 0.0 {
            line.normal = [d[1], -d[0]];
        }
        Ok(line)
    }

    /// La que lleva `from` hasta `to`.
    pub fn bringing(from: P, to: P) -> Result<Line, RefoldError> {
        let (d, _) = unit(to, from).ok_or(RefoldError::BadLine)?;
        Ok(Line { a: [0.5 * (from[0] + to[0]), 0.5 * (from[1] + to[1])], normal: d })
    }

    /// `p` al otro lado.
    pub fn reflect(&self, p: P) -> P {
        let s = 2.0 * self.beyond(p);
        [p[0] - s * self.normal[0], p[1] - s * self.normal[1]]
    }

    /// Cuánto queda `p` al lado que se mueve.
    pub fn beyond(&self, p: P) -> f64 {
        (p[0] - self.a[0]) * self.normal[0] + (p[1] - self.a[1]) * self.normal[1]
    }
}

fn unit(a: P, b: P) -> Option<(P, f64)> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0].hypot(d[1]);
    (l.is_finite() && l > 0.0).then(|| ([d[0] / l, d[1] / l], l))
}

fn area(poly: &[P]) -> f64 {
    let cross = |(i, p): (usize, &P)| {
        let q = poly[(i + 1) % poly.len()];
        p[0] * q[1] - p[1] * q[0]
    };
    0.5 * poly.iter().enumerate().map(cross).sum::<f64>().abs()
}

/// El centro de sus vértices: dentro, si es convexo.
pub fn middle(poly: &[P]) -> P {
    let n = poly.len().max(1) as f64;
    let sum = poly.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
    [sum[0] / n, sum[1] / n]
}

/// ¿Está `p` en el polígono convexo, con ese margen?
pub fn inside(poly: &[P], p: P, margin: f64) -> bool {
    let (mut left, mut right) = (false, false);
    for (i, &a) in poly.iter().enumerate() {
        let Some((d, _)) = unit(a, poly[(i + 1) % poly.len()]) else { continue };
        let s = d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0]);
        left |= s > margin;
        right |= s < -margin;
    }
    !(left && right)
}

impl Folded {
    /// Sin `hold`, la hoja lisa más grande queda donde está en el papel y vista por su cara: es la que se
    /// reconoce, y un punto fijo podría caer en una tira escondida y del revés.
    pub fn new(cp: &CreasePattern, hold: Option<Hold>) -> Result<Folded, RefoldError> {
        let (convex, parents) =
            convexify_with_parents(cp, HOLONOMY_REL_TOLERANCE).map_err(|_| RefoldError::NotFlat)?;
        let frame =
            flat_frame(&convex, HOLONOMY_REL_TOLERANCE).map_err(|_| RefoldError::NotFlat)?;
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for v in &convex.vertices {
            for (k, x) in [v.position.x, v.position.y].into_iter().enumerate() {
                (low[k], high[k]) = (low[k].min(x), high[k].max(x));
            }
        }
        let side = (high[0] - low[0]).max(high[1] - low[1]);
        let center = [0.5 * (low[0] + high[0]), 0.5 * (low[1] + high[1])];
        let raw = |f: FaceId| {
            let p = |x, y| {
                let q = frame.map_point(f, nalgebra::Point2::new(x, y));
                [q.x, q.y]
            };
            let (o, x, y) = (p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0));
            Map { m: [[x[0] - o[0], y[0] - o[0]], [x[1] - o[1], y[1] - o[1]]], t: o }
        };
        let mut folded = Folded {
            originals: cp.creases.len(),
            parents,
            at: Vec::new(),
            maps: Vec::new(),
            side,
            cp: convex,
        };
        if folded.cp.faces.is_empty() {
            return Err(RefoldError::NotFlat);
        }
        let (base, map) = match hold {
            Some(hold) => (folded.face_at(hold.paper).unwrap_or(0), hold.map),
            None => (folded.biggest_sheet(center), Map::IDENTITY),
        };
        let view = map.after(&raw(base).inverse());
        folded.maps = (0..folded.cp.faces.len()).map(|f| view.after(&raw(f))).collect();
        folded.at = frame.positions.iter().map(|p| view.apply([p.x, p.y])).collect();
        Ok(folded)
    }

    /// Una cara de la hoja lisa más grande; si empatan, la que tenga la más cercana al centro.
    fn biggest_sheet(&self, center: P) -> FaceId {
        let sheets = self.sheets();
        let mut areas = vec![0.0; sheets.len()];
        (0..sheets.len()).for_each(|f| areas[sheets[f]] += area(&self.face(f)));
        let most = areas.iter().copied().fold(0.0, f64::max);
        let away = |f: usize| {
            let c = middle(&self.face(f));
            // En una figura simétrica hay dos iguales: un pelo a favor de una esquina.
            (c[0] - center[0]).hypot(c[1] - center[1]) + 1e-6 * (c[0] + 0.5 * c[1])
        };
        (0..sheets.len())
            .filter(|&f| areas[sheets[f]] >= most * (1.0 - 1e-6))
            .min_by(|&f, &g| away(f).total_cmp(&away(g)))
            .unwrap_or(0)
    }

    fn paper(&self, v: usize) -> P {
        let p = self.cp.vertices[v].position;
        [p.x, p.y]
    }

    /// Una cara en el papel.
    pub fn face(&self, f: FaceId) -> Vec<P> {
        self.cp.faces[f].vertices.iter().map(|&v| self.paper(v)).collect()
    }

    /// La cara que contiene ese punto del papel.
    pub fn face_at(&self, paper: P) -> Option<FaceId> {
        (0..self.cp.faces.len()).find(|&f| inside(&self.face(f), paper, ON * self.side))
    }

    /// De papel a figura, para esa cara.
    pub fn map(&self, f: FaceId) -> &Map {
        &self.maps[f]
    }

    /// ¿Enseña esa cara el DORSO del papel a quien mira de frente?
    pub fn shows_back(&self, f: FaceId) -> bool {
        self.maps[f].flips()
    }

    /// El lado mayor del papel.
    pub fn side(&self) -> f64 {
        self.side
    }

    /// El cálculo del orden de capas con los montes y valles que hay. Un valle, visto por la cara del
    /// papel, trae el papel hacia quien mira, y [`FlatLayerJob`] pone entonces debajo la cara doblada:
    /// sus pilas van de DELANTE a atrás, la primera es la que se ve.
    pub fn layers(&self, params: LayerParams) -> FlatLayerJob {
        let flipped = self.maps.iter().map(Map::flips).collect();
        FlatLayerJob::from_input(self.input(), marks_of_cp(&self.cp), flipped, params)
    }

    /// Capas de papel donde más hay. No necesita saber en qué orden van.
    pub fn thickness(&self) -> Option<usize> {
        build_overlay(&self.input()).ok()?.cells_faces.iter().map(Vec::len).max()
    }

    fn input(&self) -> FlatInput {
        FlatInput {
            positions: self.at.clone(),
            edges: self.cp.creases.iter().map(|c| [c.v0, c.v1]).collect(),
            faces: self.cp.faces.iter().map(|f| f.vertices.clone()).collect(),
        }
    }

    /// La misma línea, pero exacta por los vértices que roza.
    pub fn settle(&self, line: Line) -> Line {
        let near: Vec<P> =
            self.at.iter().copied().filter(|&p| line.beyond(p).abs() <= NEAR * self.side).collect();
        let along = |p: P| p[0] * line.normal[1] - p[1] * line.normal[0];
        let first = near.iter().copied().min_by(|p, q| along(*p).total_cmp(&along(*q)));
        let last = near.iter().copied().max_by(|p, q| along(*p).total_cmp(&along(*q)));
        let (Some(a), Some(b)) = (first, last) else { return line };
        // Dos muy juntos no dan una dirección fiable.
        if along(b) - along(a) < 0.02 * self.side {
            let by = |p: &P| line.beyond(*p).abs();
            let closest = near.iter().copied().min_by(|p, q| by(p).total_cmp(&by(q)));
            return Line { a: closest.unwrap_or(a), ..line };
        }
        let toward = [a[0] + line.normal[0], a[1] + line.normal[1]];
        Line::through(a, b, toward).unwrap_or(line)
    }

    /// Por cada vértice, a qué lado queda; cero si está en la línea.
    fn sides(&self, line: &Line) -> Vec<f64> {
        let snap = |s: f64| if s.abs() <= ON * self.side { 0.0 } else { s };
        self.at.iter().map(|&p| snap(line.beyond(p))).collect()
    }

    /// Dónde corta la línea a la arista. Las dos caras que la comparten dan el MISMO punto.
    fn crossing(&self, s: &[f64], u: usize, v: usize) -> P {
        let (u, v) = (u.min(v), u.max(v));
        let (p, q, t) = (self.paper(u), self.paper(v), s[u] / (s[u] - s[v]));
        [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]
    }

    /// La parte de la cara a ese lado (`1.0`, el que se mueve), en el papel.
    fn clip(&self, s: &[f64], f: FaceId, sign: f64) -> Vec<P> {
        let around = &self.cp.faces[f].vertices;
        let mut out = Vec::with_capacity(around.len() + 1);
        for (i, &u) in around.iter().enumerate() {
            let v = around[(i + 1) % around.len()];
            if s[u] * sign >= 0.0 {
                out.push(self.paper(u));
            }
            if s[u] * s[v] < 0.0 {
                out.push(self.crossing(s, u, v));
            }
        }
        out
    }

    /// Las caras a cada lado de cada pliegue.
    fn neighbors(&self) -> Vec<Vec<FaceId>> {
        let mut edges = BTreeMap::new();
        for (f, face) in self.cp.faces.iter().enumerate() {
            for (i, &u) in face.vertices.iter().enumerate() {
                let v = face.vertices[(i + 1) % face.vertices.len()];
                edges.entry((u.min(v), u.max(v))).or_insert_with(Vec::new).push(f);
            }
        }
        let key = |c: &crate::cp::Crease| (c.v0.min(c.v1), c.v0.max(c.v1));
        self.cp.creases.iter().map(|c| edges.remove(&key(c)).unwrap_or_default()).collect()
    }

    /// Por cada cara, la hoja lisa de la que es parte: las que no separa ningún pliegue son la misma.
    pub fn sheets(&self) -> Vec<usize> {
        let mut group: Vec<usize> = (0..self.cp.faces.len()).collect();
        for (c, faces) in self.cp.creases.iter().zip(self.neighbors()) {
            if let ([f, g], false) = (&faces[..], c.assignment.is_fold()) {
                let (a, b) = (root(&mut group, *f), root(&mut group, *g));
                group[a.max(b)] = a.min(b);
            }
        }
        (0..group.len()).map(|f| root(&mut group, f)).collect()
    }

    /// Los trozos que se pueden mover por su cuenta al doblar por `line`, del mayor al menor.
    pub fn pieces(&self, line: &Line) -> Vec<Piece> {
        let s = self.sides(line);
        let mut group: Vec<usize> = (0..self.cp.faces.len()).collect();
        for (c, faces) in self.cp.creases.iter().zip(self.neighbors()) {
            if let ([f, g], true) = (&faces[..], s[c.v0].max(s[c.v1]) > 0.0) {
                let (a, b) = (root(&mut group, *f), root(&mut group, *g));
                group[a.max(b)] = a.min(b);
            }
        }
        let mut found: BTreeMap<usize, Piece> = BTreeMap::new();
        for (f, face) in self.cp.faces.iter().enumerate() {
            if !face.vertices.iter().any(|&v| s[v] > 0.0) {
                continue;
            }
            let part = self.clip(&s, f, 1.0);
            let piece = found.entry(root(&mut group, f)).or_insert_with(|| Piece {
                faces: Vec::new(),
                paper: Vec::new(),
                area: 0.0,
            });
            piece.faces.push(f);
            piece.area += area(&part);
            piece.paper.push(part);
        }
        let mut out: Vec<Piece> = found.into_values().collect();
        out.sort_by(|a, b| b.area.total_cmp(&a.area));
        out
    }

    /// Dobla esos trozos (de [`Folded::pieces`] con la misma línea).
    pub fn refold(
        &self,
        line: &Line,
        pieces: &[Piece],
        toward: Toward,
    ) -> Result<Refold, RefoldError> {
        if pieces.is_empty() {
            return Err(RefoldError::NothingBeyond);
        }
        let s = self.sides(line);
        let mut moves = vec![false; self.cp.faces.len()];
        pieces.iter().flat_map(|p| &p.faces).for_each(|&f| moves[f] = true);
        // Con la cara del papel a la vista, traer el trozo hacia delante es un valle.
        let fold = |f: FaceId| match (toward == Toward::Back) == self.shows_back(f) {
            true => CreaseAssignment::Valley,
            false => CreaseAssignment::Mountain,
        };
        let (mut add, mut change) = (Vec::new(), Vec::new());
        for (f, face) in self.cp.faces.iter().enumerate().filter(|(f, _)| moves[*f]) {
            let around = &face.vertices;
            if !around.iter().any(|&v| s[v] < 0.0) {
                continue;
            }
            let mut ends = Vec::with_capacity(2);
            for (i, &u) in around.iter().enumerate() {
                let v = around[(i + 1) % around.len()];
                if s[u] == 0.0 {
                    ends.push(self.paper(u));
                } else if s[u] * s[v] < 0.0 {
                    ends.push(self.crossing(&s, u, v));
                }
            }
            if let [a, b] = ends[..] {
                add.push((a, b, fold(f)));
            }
        }
        for (i, (c, faces)) in self.cp.creases.iter().zip(self.neighbors()).enumerate() {
            let [f, g] = faces[..] else { continue };
            if s[c.v0] != 0.0 || s[c.v1] != 0.0 || moves[f] == moves[g] {
                continue;
            }
            let new = if c.assignment.is_fold() { CreaseAssignment::Flat } else { fold(f) };
            if i < self.originals {
                change.push((i, new));
            } else {
                add.push((self.paper(c.v0), self.paper(c.v1), new));
            }
        }
        let still = (0..self.cp.faces.len()).map(|f| {
            let part = if moves[f] { self.clip(&s, f, -1.0) } else { self.face(f) };
            (area(&part), f, part)
        });
        let (_, f, part) = still
            .filter(|(a, ..)| *a > ON * self.side * self.side)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .ok_or(RefoldError::NothingStays)?;
        Ok(Refold {
            add,
            change,
            moved: pieces.iter().flat_map(|p| p.paper.clone()).collect(),
            hold: Hold { paper: middle(&part), map: self.maps[f] },
        })
    }
}

fn root(group: &mut [usize], mut f: usize) -> usize {
    while group[f] != f {
        group[f] = group[group[f]];
        f = group[f];
    }
    f
}

/// El tramo de `a` a `b` partido en los puntos de `points` que caen dentro de él, con esos puntos tal
/// cual. Los pliegues nuevos acaban sobre otros: si el cruce se recalculara, saldría a una billonésima
/// y quedarían dos vértices donde hay uno.
pub fn cut_at(a: P, b: P, points: &[P], tolerance: f64) -> Vec<P> {
    let mut chain = vec![(0.0, a)];
    if let Some((d, l)) = unit(a, b) {
        for &p in points {
            let q = [p[0] - a[0], p[1] - a[1]];
            let (t, off) = (q[0] * d[0] + q[1] * d[1], q[0] * d[1] - q[1] * d[0]);
            if off.abs() <= tolerance && t > tolerance && t < l - tolerance {
                chain.push((t, p));
            }
        }
        chain.sort_by(|p, q| p.0.total_cmp(&q.0));
        chain.dedup_by(|p, q| (p.0 - q.0).abs() <= tolerance);
    }
    let mut out: Vec<P> = chain.into_iter().map(|c| c.1).collect();
    out.push(b);
    out
}
