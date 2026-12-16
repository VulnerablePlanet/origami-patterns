//! Malla FINA de la figura final, deduplicada por punto de papel, con sus aristas y bisagras.
//!
//! La figura (`FlatFigure`) trae un nodo por punto del overlay y una triangulación por celda.
//! Para simular el plegado hace falta una malla del PAPEL: cada punto de papel una sola vez
//! (las caras que comparten un pliegue comparten nodo), conforme (sin uniones en T), con las
//! posiciones de la figura como configuración final. Todo en unidades de `D`, la diagonal del
//! papel: así las constantes del modelo no dependen del tamaño del patrón.

use super::math::{dihedral, V3};
use crate::cp::{CreaseAssignment, CreasePattern};
use crate::flat_diagnosis::flat_frame;
use crate::flat_figure::triangulate::triangulate_cell;
use crate::flat_figure::{FlatFigure, PaperRef};
use nalgebra::Point2;
use std::collections::{BTreeMap, BTreeSet};

/// Por qué no se pudo construir la malla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshProblem {
    /// El desarrollo plano del patrón no se pudo rehacer.
    NoFlatFrame,
    /// La figura no tiene triángulos utilizables.
    Empty,
    /// Celdas que no se pudieron triangular sin uniones en T.
    Triangulation(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum HKind {
    /// Pliegue del patrón (índice de crease del patrón convexificado).
    Crease(usize),
    /// Arista interior de una cara (o entre caras sin pliegue): casi plana.
    Flat,
}

/// Bisagra de Bridson: arista `a`-`b`, alas `c` y `d`.
#[derive(Clone, Debug)]
pub(crate) struct Hinge {
    pub a: usize,
    pub b: usize,
    pub c: usize,
    pub d: usize,
    pub kind: HKind,
    pub theta_fig: f64,
    /// Ángulo en el estado MENOS plegado (0 en el papel plano; solo en los tramos por etapas).
    pub theta_lo: f64,
    /// Largo en papel de la arista (unidades de D).
    pub le: f64,
    /// Peso de la bisagra: 0 la apaga (un ala aguja no tiene diedro fiable), 1 siempre en la pista
    /// de una sola etapa.
    pub wgt: f64,
}

/// Un triángulo que usa una arista: (triángulo, nodo opuesto, ¿recorre la arista de menor a mayor?).
type EdgeUse = (usize, usize, bool);

/// Arista: nodos, largo en el papel y largo en la figura (unidades de D).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Edge {
    pub a: usize,
    pub b: usize,
    pub lp: f64,
    pub lf: f64,
    /// Largo en el estado MENOS plegado (= `lp` en el papel plano).
    pub ll: f64,
}

pub(crate) struct SimMesh {
    /// Diagonal del papel: la unidad de longitud de todo lo de abajo.
    pub d: f64,
    pub paper: Vec<Point2<f64>>,
    pub tris: Vec<[usize; 3]>,
    pub tri_face: Vec<usize>,
    pub edges: Vec<Edge>,
    pub hinges: Vec<Hinge>,
    pub fig: Vec<V3>,
    /// Posiciones del estado MENOS plegado sobre esta malla (solo en los tramos por etapas; en la
    /// pista de una etapa es el papel plano y no se guarda).
    pub lo: Option<Vec<V3>>,
    /// Aristas con más de dos triángulos (no tienen bisagra).
    pub nonmanifold_edges: usize,
}

#[derive(Clone, Copy)]
struct Aff {
    m: [[f64; 2]; 2],
    t: [f64; 2],
}

impl Aff {
    fn apply(&self, p: Point2<f64>) -> Point2<f64> {
        Point2::new(
            self.m[0][0] * p.x + self.m[0][1] * p.y + self.t[0],
            self.m[1][0] * p.x + self.m[1][1] * p.y + self.t[1],
        )
    }
    fn inverse(&self) -> Aff {
        let d = self.m[0][0] * self.m[1][1] - self.m[0][1] * self.m[1][0];
        let m = [[self.m[1][1] / d, -self.m[0][1] / d], [-self.m[1][0] / d, self.m[0][0] / d]];
        let t = [
            -(m[0][0] * self.t[0] + m[0][1] * self.t[1]),
            -(m[1][0] * self.t[0] + m[1][1] * self.t[1]),
        ];
        Aff { m, t }
    }
}

/// Holgura (fracción del pliegue) dentro de la cual un nodo que cae más allá de un extremo es un
/// redondeo y va AL extremo.
const ON_CREASE_SLACK: f64 = 1e-9;

/// El punto de papel de un nodo de la figura que está sobre el pliegue `a → b`: `raw` (su
/// posición por el mapa inverso de su cara) proyectada sobre el pliegue. Si cae claramente fuera
/// del tramo, la etiqueta es la de otro pliegue de la MISMA recta (el overlay funde las aristas
/// colineales de una cara en un segmento): se proyecta sobre la recta, sin aplastarlo contra el
/// extremo.
pub(crate) fn on_crease(a: Point2<f64>, b: Point2<f64>, raw: Point2<f64>) -> Point2<f64> {
    let s = (raw - a).dot(&(b - a)) / (b - a).norm_squared();
    let s =
        if (-ON_CREASE_SLACK..=1.0 + ON_CREASE_SLACK).contains(&s) { s.clamp(0.0, 1.0) } else { s };
    a + (b - a) * s
}

fn cross2(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Diagonal de la caja del patrón.
pub(crate) fn paper_diagonal(cp: &CreasePattern) -> f64 {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for v in &cp.vertices {
        lo = [lo[0].min(v.position.x), lo[1].min(v.position.y)];
        hi = [hi[0].max(v.position.x), hi[1].max(v.position.y)];
    }
    ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2)).sqrt()
}

/// Caras de cada crease y creases de cada cara (aristas de cara que son creases).
fn topology(cp: &CreasePattern) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let mut by_pair: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (i, c) in cp.creases.iter().enumerate() {
        by_pair.insert((c.v0.min(c.v1), c.v0.max(c.v1)), i);
    }
    let mut crease_faces = vec![Vec::new(); cp.creases.len()];
    let mut face_creases = vec![Vec::new(); cp.faces.len()];
    for (f, face) in cp.faces.iter().enumerate() {
        let n = face.vertices.len();
        for k in 0..n {
            let (a, b) = (face.vertices[k], face.vertices[(k + 1) % n]);
            if let Some(&c) = by_pair.get(&(a.min(b), a.max(b))) {
                crease_faces[c].push(f);
                face_creases[f].push(c);
            }
        }
    }
    (crease_faces, face_creases)
}

/// Rejilla de puntos de papel para deduplicar con tolerancia `q`.
struct PointGrid {
    q: f64,
    cells: BTreeMap<(i64, i64), Vec<usize>>,
}

impl PointGrid {
    fn key(&self, p: Point2<f64>) -> (i64, i64) {
        ((p.x / (4.0 * self.q)).floor() as i64, (p.y / (4.0 * self.q)).floor() as i64)
    }
    fn find(&self, paper: &[Point2<f64>], p: Point2<f64>) -> Option<usize> {
        let (kx, ky) = self.key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(list) = self.cells.get(&(kx + dx, ky + dy)) {
                    for &n in list {
                        if (paper[n] - p).norm() < self.q {
                            return Some(n);
                        }
                    }
                }
            }
        }
        None
    }
}

/// Distancia de `p` al segmento `u`-`v` si cae dentro (con tolerancia `q`), si no `None`.
fn on_segment(u: Point2<f64>, v: Point2<f64>, p: Point2<f64>, q: f64) -> bool {
    let len = (v - u).norm();
    if len <= 0.0 {
        return false;
    }
    (cross2(u, v, p) / len).abs() < q
        && (p - u).dot(&(v - u)) >= -q * len
        && (p - v).dot(&(u - v)) >= -q * len
}

/// Construye la malla de simulación. `cp` es el patrón CONVEXIFICADO sobre el que se hizo la
/// figura (los índices de cara de la figura son los suyos); `rel_tolerance` es la del desarrollo
/// plano de las capas.
pub(crate) fn build_mesh(
    cp: &CreasePattern,
    fig: &FlatFigure,
    rel_tolerance: f64,
) -> Result<SimMesh, MeshProblem> {
    build_mesh_with(cp, fig, rel_tolerance, &|c| cp.creases[c].assignment.is_fold())
}

/// Como [`build_mesh`], pero `is_fold(c)` decide qué pliegues llevan bisagra de pliegue (en un
/// tramo por etapas, los plegados en alguno de los dos hitos).
pub(crate) fn build_mesh_with(
    cp: &CreasePattern,
    fig: &FlatFigure,
    rel_tolerance: f64,
    is_fold: &dyn Fn(usize) -> bool,
) -> Result<SimMesh, MeshProblem> {
    let frame = flat_frame(cp, rel_tolerance).map_err(|_| MeshProblem::NoFlatFrame)?;
    let d = paper_diagonal(cp);
    if !(d.is_finite() && d > 0.0) || fig.triangles.is_empty() {
        return Err(MeshProblem::Empty);
    }
    let inv: Vec<Aff> = (0..cp.faces.len())
        .map(|f| {
            let o = frame.map_point(f, Point2::new(0.0, 0.0));
            let ex = frame.map_point(f, Point2::new(1.0, 0.0)) - o;
            let ey = frame.map_point(f, Point2::new(0.0, 1.0)) - o;
            Aff { m: [[ex.x, ey.x], [ex.y, ey.y]], t: [o.x, o.y] }.inverse()
        })
        .collect();
    let (crease_faces, face_creases) = topology(cp);
    let pos3 = fig.positions_3d();
    let q = 1e-9 * d;

    // Nodos únicos por punto de papel canónico (el mismo venga de la cara que venga).
    let mut grid = PointGrid { q, cells: BTreeMap::new() };
    let mut paper: Vec<Point2<f64>> = Vec::new();
    let mut p3: Vec<V3> = Vec::new();
    let mut face_nodes: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); cp.faces.len()];
    let mut cells: Vec<(usize, [usize; 3])> = Vec::new();
    for t in &fig.triangles {
        let f = t.face as usize;
        if f >= cp.faces.len() {
            return Err(MeshProblem::Empty);
        }
        let mut ids = [0usize; 3];
        for (slot, &n) in t.nodes.iter().enumerate() {
            let n = n as usize;
            let raw = inv[f].apply(Point2::new(
                fig.points[fig.nodes[n].point as usize][0],
                fig.points[fig.nodes[n].point as usize][1],
            ));
            let pp = match fig.nodes[n].paper {
                PaperRef::Vertex(v) => cp.vertices[v].position,
                PaperRef::Crease { crease } => {
                    let c = &cp.creases[crease];
                    on_crease(cp.vertices[c.v0].position, cp.vertices[c.v1].position, raw)
                }
                PaperRef::Interior { .. } => raw,
            };
            ids[slot] = match grid.find(&paper, pp) {
                Some(i) => i,
                None => {
                    let i = paper.len();
                    paper.push(pp);
                    p3.push(pos3[n].coords);
                    grid.cells.entry(grid.key(pp)).or_default().push(i);
                    i
                }
            };
            face_nodes[f].insert(ids[slot]);
        }
        let area = cross2(paper[ids[0]], paper[ids[1]], paper[ids[2]]).abs();
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] && area >= 1e-14 * d * d {
            cells.push((f, ids));
        }
    }
    if cells.is_empty() {
        return Err(MeshProblem::Empty);
    }

    // Un nodo de una cara vecina que cae en el borde de ESTA cara también cuenta (unión en T).
    let base_nodes: Vec<Vec<usize>> =
        face_nodes.iter().map(|s| s.iter().copied().collect()).collect();
    for f in 0..cp.faces.len() {
        let vs = &cp.faces[f].vertices;
        let poly: Vec<Point2<f64>> = vs.iter().map(|&v| cp.vertices[v].position).collect();
        // los nodos están en papel: los bordes de la cara, en papel
        for &c in &face_creases[f] {
            for &g in &crease_faces[c] {
                if g == f {
                    continue;
                }
                for &n in &base_nodes[g] {
                    let p = paper[n];
                    let on = (0..poly.len())
                        .any(|k| on_segment(poly[k], poly[(k + 1) % poly.len()], p, q));
                    if on {
                        face_nodes[f].insert(n);
                    }
                }
            }
        }
    }

    // Cada celda (triángulo de la figura) con los nodos que caen sobre sus aristas.
    let pts: Vec<[f64; 2]> = paper.iter().map(|p| [p.x, p.y]).collect();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    let mut tri_face: Vec<usize> = Vec::new();
    let mut failed = 0usize;
    for &(f, ids) in &cells {
        let mut cyc: Vec<usize> = Vec::new();
        for k in 0..3 {
            let (u, v) = (ids[k], ids[(k + 1) % 3]);
            cyc.push(u);
            let (pu, pv) = (paper[u], paper[v]);
            let len = (pv - pu).norm();
            let mut on: Vec<(f64, usize)> = Vec::new();
            for &w in &face_nodes[f] {
                if w == u || w == v {
                    continue;
                }
                let s = (paper[w] - pu).dot(&(pv - pu)) / (len * len);
                if s <= 1e-9 || s >= 1.0 - 1e-9 {
                    continue;
                }
                if (cross2(pu, pv, paper[w]) / len).abs() < q {
                    on.push((s, w));
                }
            }
            on.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            cyc.extend(on.into_iter().map(|(_, w)| w));
        }
        if cyc.len() == 3 {
            tris.push(ids);
            tri_face.push(f);
            continue;
        }
        match triangulate_cell(&pts, &cyc, q) {
            Ok(ts) => {
                for t in ts {
                    tris.push(t);
                    tri_face.push(f);
                }
            }
            Err(_) => failed += 1,
        }
    }
    if failed > 0 {
        return Err(MeshProblem::Triangulation(failed));
    }

    // Unidades de D y orientación antihoraria en el papel.
    let s = 1.0 / d;
    let paper: Vec<Point2<f64>> = paper.iter().map(|p| Point2::new(p.x * s, p.y * s)).collect();
    let fig_x: Vec<V3> = p3.iter().map(|p| p * s).collect();
    for t in tris.iter_mut() {
        if cross2(paper[t[0]], paper[t[1]], paper[t[2]]) < 0.0 {
            t.swap(1, 2);
        }
    }

    let mut em: BTreeMap<(usize, usize), Vec<EdgeUse>> = BTreeMap::new();
    for (ti, t) in tris.iter().enumerate() {
        for e in 0..3 {
            let (a, b, o) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            em.entry((a.min(b), a.max(b))).or_default().push((ti, o, a < b));
        }
    }
    let mut edges = Vec::new();
    let mut hinges = Vec::new();
    let mut nonmanifold_edges = 0;
    for (&(a, b), l) in &em {
        let lp = (paper[a] - paper[b]).norm();
        edges.push(Edge { a, b, lp, lf: (fig_x[a] - fig_x[b]).norm(), ll: lp });
        if l.len() > 2 {
            nonmanifold_edges += 1;
        }
        if l.len() != 2 {
            continue;
        }
        let (t1, t2) = if l[0].2 { (l[0], l[1]) } else { (l[1], l[0]) };
        if t1.2 == t2.2 {
            continue;
        }
        let (f1, f2) = (tri_face[t1.0], tri_face[t2.0]);
        let kind = if f1 == f2 {
            HKind::Flat
        } else {
            let c = face_creases[f1].iter().copied().find(|c| face_creases[f2].contains(c));
            match c {
                Some(c) if is_fold(c) => HKind::Crease(c),
                _ => HKind::Flat,
            }
        };
        let mut h =
            Hinge { a, b, c: t1.1, d: t2.1, kind, theta_fig: 0.0, theta_lo: 0.0, le: lp, wgt: 1.0 };
        if let Some((th, _)) = dihedral(&fig_x[h.c], &fig_x[h.d], &fig_x[h.a], &fig_x[h.b]) {
            h.theta_fig = th;
        }
        // Convenio medido: valle = θ NEGATIVO en este diedro. Un pliegue plegado que sale con
        // el signo cambiado (a ±π por un pellizco) se desenrolla al equivalente.
        if let HKind::Crease(c) = kind {
            let sgn = match cp.creases[c].assignment {
                CreaseAssignment::Valley => -1.0,
                CreaseAssignment::Mountain => 1.0,
                _ => 0.0,
            };
            if sgn * h.theta_fig < 0.0 && h.theta_fig.abs() > std::f64::consts::FRAC_PI_2 {
                h.theta_fig += sgn * std::f64::consts::TAU;
            }
        }
        hinges.push(h);
    }
    Ok(SimMesh { d, paper, tris, tri_face, edges, hinges, fig: fig_x, lo: None, nonmanifold_edges })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: un nodo etiquetado con un pliegue COLINEAL con el suyo (el overlay funde en un
    /// segmento las aristas colineales de una cara, y la etiqueta sale de la primera que lo
    /// contiene) se queda en su sitio de la recta, no se aplasta contra el extremo del pliegue.
    /// MEDIDO en un 5×5 de la comunidad sin sus líneas auxiliares: el punto (2, 2) de la
    /// hipotenusa x + y = 4 venía como del pliegue (3, 1)→(4, 0) y acababa en (3, 1): 43
    /// triángulos de área 0, nodos fundidos, la malla con huecos y un salto de √2 (0,031·D) en
    /// cada costura de la pista.
    #[test]
    fn un_nodo_de_un_pliegue_colineal_no_se_aplasta_contra_su_extremo() {
        let p = |x: f64, y: f64| Point2::new(x, y);
        let (a, b) = (p(3.0, 1.0), p(4.0, 0.0));
        // en el pliegue: igual que siempre
        assert!((on_crease(a, b, p(3.5, 0.5)) - p(3.5, 0.5)).norm() < 1e-12);
        // un redondeo más allá del extremo sigue cayendo EN el extremo (sin cambio de bits)
        assert_eq!(on_crease(a, b, p(3.0 - 1e-15, 1.0 + 1e-15)), a);
        // de la misma recta pero fuera del pliegue: su sitio, no el extremo
        let q = on_crease(a, b, p(2.0, 2.0));
        assert!((q - p(2.0, 2.0)).norm() < 1e-12, "{q:?}");
    }
}
