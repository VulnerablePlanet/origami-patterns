//! La hoja como malla: triángulos parejos que respetan los pliegues, el borde y los cortes.

use super::delaunay::{triangulate, GRID, P};
use crate::cp::{CreaseAssignment, CreasePattern};
use nalgebra::{Point2, Vector2};
use std::collections::HashMap;

/// Largo de la diagonal del papel en las unidades de la hoja: milímetros, como si el patrón se
/// imprimiera en una hoja de unos 18 cm de lado.
pub(super) const DIAGONAL: f64 = 250.0;

/// Una bisagra: la arista `a`-`b` y los vértices opuestos `c` y `d` de sus dos triángulos.
pub(super) struct Hinge {
    pub nodes: [usize; 4],
    /// Largo de la arista y suma de las áreas de sus dos triángulos.
    pub len: f64,
    pub area: f64,
    /// Ángulo al que se quiere llevar si es un pliegue del dibujo (valle positivo).
    pub target: Option<f64>,
}

pub(super) struct Sheet {
    /// Milímetros por unidad del patrón.
    pub scale: f64,
    /// Nodos en milímetros.
    pub paper: Vec<Point2<f64>>,
    pub tris: Vec<[usize; 3]>,
    /// Cara del patrón de cada triángulo. Las que solo separa una línea sin plegar son la misma.
    pub face: Vec<usize>,
    pub hinges: Vec<Hinge>,
}

/// Separación de los nodos sueltos respecto de los trazos, en fracciones del lado de la malla.
const CLEARANCE: f64 = 0.6;

fn distance(p: Point2<f64>, a: Point2<f64>, b: Point2<f64>) -> f64 {
    let e = b - a;
    let s = ((p - a).dot(&e) / e.norm_squared().max(1e-300)).clamp(0.0, 1.0);
    (p - (a + e * s)).norm()
}

fn inside(poly: &[Point2<f64>], p: Point2<f64>) -> bool {
    let mut odd = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            odd = !odd;
        }
    }
    odd
}

fn root(of: &mut [usize], mut i: usize) -> usize {
    while of[i] != i {
        of[i] = of[of[i]];
        i = of[i];
    }
    i
}

/// Lo que sabe la malla de una arista del dibujo.
#[derive(Clone, Copy)]
struct Line {
    target: Option<f64>,
    /// El papel está separado aquí: borde o corte.
    open: bool,
}

impl Sheet {
    /// La malla de `cp` con unos `nodes` nodos repartidos por el papel, más los que pidan los
    /// trazos. `None` si el patrón no tiene papel o no se puede triangular.
    pub fn new(cp: &CreasePattern, nodes: usize) -> Option<Sheet> {
        let at = |v: usize| cp.vertices.get(v).map(|v| v.position);
        let (mut lo, mut hi) = (Vector2::repeat(f64::MAX), Vector2::repeat(f64::MIN));
        for v in &cp.vertices {
            (lo, hi) = (lo.inf(&v.position.coords), hi.sup(&v.position.coords));
        }
        let size = (hi - lo).norm();
        if !size.is_finite() || size <= 0.0 {
            return None;
        }
        let scale = DIAGONAL / size;
        let paper = |p: Point2<f64>| Point2::from((p.coords - lo) * scale);
        // Las caras que solo separa una línea sin plegar son la misma hoja lisa.
        let polys: Vec<Vec<Point2<f64>>> = (cp.faces.iter())
            .map(|f| f.vertices.iter().filter_map(|&v| at(v)).map(paper).collect())
            .collect();
        let mut group: Vec<usize> = (0..polys.len()).collect();
        let mut sides: HashMap<[usize; 2], usize> = HashMap::new();
        for (f, face) in cp.faces.iter().enumerate() {
            for (i, &a) in face.vertices.iter().enumerate() {
                let b = face.vertices[(i + 1) % face.vertices.len()];
                if let Some(&g) = sides.get(&[a.min(b), a.max(b)]) {
                    let flat = cp.creases.iter().any(|c| {
                        c.assignment == CreaseAssignment::Flat
                            && [c.v0.min(c.v1), c.v0.max(c.v1)] == [a.min(b), a.max(b)]
                    });
                    if flat {
                        let (x, y) = (root(&mut group, f), root(&mut group, g));
                        group[x.max(y)] = x.min(y);
                    }
                } else {
                    sides.insert([a.min(b), a.max(b)], f);
                }
            }
        }
        let area: f64 = polys
            .iter()
            .map(|q| {
                let cross = |i: usize| q[i].coords.perp(&q[(i + 1) % q.len()].coords);
                0.5 * (0..q.len()).map(cross).sum::<f64>().abs()
            })
            .sum();
        let side = (area / (nodes as f64 * 3f64.sqrt() / 2.0)).sqrt();
        if !(side.is_finite() && side > 0.0) {
            return None;
        }

        // Puntos: los de los trazos, partidos a la medida de la malla, y una rejilla de triángulos.
        let snap = GRID / DIAGONAL;
        let mut points: Vec<P> = Vec::new();
        let mut index: HashMap<P, usize> = HashMap::new();
        let mut add = |p: Point2<f64>| {
            let q = [(p.x * snap).round() as i64, (p.y * snap).round() as i64];
            *index.entry(q).or_insert_with(|| {
                points.push(q);
                points.len() - 1
            })
        };
        let mut lines: HashMap<[usize; 2], Line> = HashMap::new();
        let mut strokes = Vec::new();
        for c in &cp.creases {
            let (a, b) = (paper(at(c.v0)?), paper(at(c.v1)?));
            strokes.push((a, b));
            let n = ((b - a).norm() / side).ceil().max(1.0) as usize;
            let ids: Vec<usize> =
                (0..=n).map(|i| add(a + (b - a) * (i as f64 / n as f64))).collect();
            let open = matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Cut);
            let target = c.assignment.is_fold().then(|| {
                let sign = if c.assignment == CreaseAssignment::Valley { 1.0 } else { -1.0 };
                let size = c.target_fold_angle.abs();
                sign * if size > 0.0 { size } else { std::f64::consts::PI }
            });
            for w in ids.windows(2).filter(|w| w[0] != w[1]) {
                lines.insert([w[0].min(w[1]), w[0].max(w[1])], Line { target, open });
            }
        }
        let near = Near::new(&strokes, side);
        let middle = Point2::from((hi - lo) * (0.5 * scale));
        let (rows, cols) = ((DIAGONAL / (side * 0.8)) as i64, (DIAGONAL / side) as i64);
        for j in -rows..=rows {
            for i in -cols..=cols {
                let x = (i as f64 + 0.5 * (j & 1) as f64) * side;
                let p = middle + Vector2::new(x, j as f64 * side * 3f64.sqrt() / 2.0);
                if polys.iter().any(|q| inside(q, p)) && near.clear(p, CLEARANCE * side) {
                    add(p);
                }
            }
        }
        let mut forced: Vec<[usize; 2]> = lines.keys().copied().collect();
        forced.sort_unstable();
        let all = triangulate(&points, &forced)?;

        // Solo queda lo que es papel, y cada triángulo sabe su cara.
        let back = |i: usize| Point2::new(points[i][0] as f64, points[i][1] as f64) / snap;
        let boxes: Vec<_> = (polys.iter())
            .map(|q| {
                q.iter()
                    .fold((Vector2::repeat(f64::MAX), Vector2::repeat(f64::MIN)), |(lo, hi), p| {
                        (lo.inf(&p.coords), hi.sup(&p.coords))
                    })
            })
            .collect();
        let (mut tris, mut face) = (Vec::new(), Vec::new());
        for t in all {
            let [a, b, c] = t.map(back);
            let m = Point2::from((a.coords + b.coords + c.coords) / 3.0);
            let found = (0..polys.len()).find(|&f| {
                let (lo, hi) = boxes[f];
                m.x >= lo.x && m.x <= hi.x && m.y >= lo.y && m.y <= hi.y && inside(&polys[f], m)
            });
            if let Some(f) = found {
                tris.push(t);
                face.push(root(&mut group, f));
            }
        }
        if tris.is_empty() {
            return None;
        }

        // Un nodo es un punto con sus triángulos unidos por aristas de papel entero: a los dos
        // lados de un corte, y donde el papel solo se toca en un punto, son nodos distintos.
        let mut uses: HashMap<[usize; 2], Vec<usize>> = HashMap::new();
        for (t, v) in tris.iter().enumerate() {
            for i in 0..3 {
                let (a, b) = (v[i], v[(i + 1) % 3]);
                uses.entry([a.min(b), a.max(b)]).or_default().push(t);
            }
        }
        let mut edges: Vec<([usize; 2], Vec<usize>)> = uses.into_iter().collect();
        edges.sort_unstable();
        let corner = |tris: &[[usize; 3]], t: usize, v: usize| {
            3 * t + tris[t].iter().position(|&x| x == v).unwrap_or(0)
        };
        let mut same: Vec<usize> = (0..3 * tris.len()).collect();
        let open = |e: &[usize; 2]| lines.get(e).is_some_and(|l| l.open);
        for (e, ts) in &edges {
            if let ([t, u], false) = (&ts[..], open(e)) {
                for &v in e {
                    let (x, y) = (corner(&tris, *t, v), corner(&tris, *u, v));
                    let (x, y) = (root(&mut same, x), root(&mut same, y));
                    same[x.max(y)] = x.min(y);
                }
            }
        }
        let mut node: HashMap<usize, usize> = HashMap::new();
        let mut paper = Vec::new();
        let mut out = tris.clone();
        for (t, v) in tris.iter().enumerate() {
            for i in 0..3 {
                let r = root(&mut same, 3 * t + i);
                out[t][i] = *node.entry(r).or_insert_with(|| {
                    paper.push(back(v[i]));
                    paper.len() - 1
                });
            }
        }
        let twice = |t: [usize; 3]| {
            let [a, b, c] = t.map(|i| paper[i]);
            (b - a).perp(&(c - a))
        };
        let mut hinges = Vec::new();
        for (e, ts) in &edges {
            let ([t, u], false) = (&ts[..], open(e)) else { continue };
            let i = (0..3).find(|&i| !e.contains(&tris[*t][i]))?;
            let j = (0..3).find(|&j| !e.contains(&tris[*u][j]))?;
            let [a, b] = [out[*t][(i + 1) % 3], out[*t][(i + 2) % 3]];
            hinges.push(Hinge {
                nodes: [a, b, out[*t][i], out[*u][j]],
                len: (paper[b] - paper[a]).norm(),
                area: 0.5 * (twice(out[*t]) + twice(out[*u])),
                target: lines.get(e).and_then(|l| l.target),
            });
        }
        Some(Sheet { scale, paper, tris: out, face, hinges })
    }
}

/// Los trazos repartidos en casillas, para preguntar si un punto está lejos de todos.
struct Near<'a> {
    strokes: &'a [(Point2<f64>, Point2<f64>)],
    cell: f64,
    at: HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> Near<'a> {
    fn new(strokes: &'a [(Point2<f64>, Point2<f64>)], cell: f64) -> Near<'a> {
        let key = |v: f64| (v / cell).floor() as i64;
        let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, (a, b)) in strokes.iter().enumerate() {
            for x in key(a.x.min(b.x) - cell)..=key(a.x.max(b.x) + cell) {
                for y in key(a.y.min(b.y) - cell)..=key(a.y.max(b.y) + cell) {
                    at.entry((x, y)).or_default().push(i);
                }
            }
        }
        Near { strokes, cell, at }
    }

    /// ¿Está `p` a `reach` o más (menos que una casilla) de todos los trazos?
    fn clear(&self, p: Point2<f64>, reach: f64) -> bool {
        let key = |v: f64| (v / self.cell).floor() as i64;
        let list = self.at.get(&(key(p.x), key(p.y))).map_or(&[][..], |v| v);
        list.iter().all(|&i| distance(p, self.strokes[i].0, self.strokes[i].1) >= reach)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::lobes;
    use super::*;
    use crate::planar::{planarize, Segment, SegmentAssignment};

    fn area(s: &Sheet) -> f64 {
        let twice = |t: &[usize; 3]| {
            let [a, b, c] = t.map(|i| s.paper[i]);
            (b - a).perp(&(c - a))
        };
        assert!(s.tris.iter().all(|t| twice(t) > 0.0), "ninguno del revés");
        0.5 * s.tris.iter().map(twice).sum::<f64>()
    }

    /// GARANTIZA que la malla es la hoja entera, sin triángulos del revés ni afilados, con todos
    /// los pliegues como bisagras.
    #[test]
    fn la_malla_cubre_la_hoja_y_sigue_los_pliegues() {
        let cp = lobes(16);
        let s = Sheet::new(&cp, 900).unwrap();
        let real: f64 = cp
            .faces
            .iter()
            .map(|f| {
                let q: Vec<_> =
                    f.vertices.iter().map(|&v| cp.vertices[v].position.coords).collect();
                0.5 * (0..q.len()).map(|i| q[i].perp(&q[(i + 1) % q.len()])).sum::<f64>()
            })
            .sum();
        assert!((area(&s) / (real * s.scale * s.scale) - 1.0).abs() < 1e-5);
        let folds: f64 =
            s.hinges.iter().filter(|h| h.target.is_some()).map(|h| h.len).sum::<f64>() / s.scale;
        let drawn: f64 = (cp.creases.iter().filter(|c| c.assignment.is_fold()))
            .map(|c| (cp.vertices[c.v0].position - cp.vertices[c.v1].position).norm())
            .sum();
        assert!((folds / drawn - 1.0).abs() < 1e-6, "{folds} de {drawn}");
        let sharpest = s
            .tris
            .iter()
            .flat_map(|t| {
                let p = t.map(|i| s.paper[i]);
                (0..3).map(move |i| (p[(i + 1) % 3] - p[i]).angle(&(p[(i + 2) % 3] - p[i])))
            })
            .fold(f64::MAX, f64::min);
        assert!(sharpest.to_degrees() > 10.0, "{}", sharpest.to_degrees());
        assert!((700..1300).contains(&s.paper.len()), "{}", s.paper.len());
    }

    /// GARANTIZA que un corte separa el papel: a lo largo de él hay dos nodos donde había uno, y
    /// ninguna bisagra lo cruza.
    #[test]
    fn un_corte_separa_el_papel() {
        let half = |assignment| Segment { p1: (0.0, 2.0), p2: (2.0, 2.0), assignment };
        let sheet = |assignment| {
            let cp = planarize(4.0, &[half(assignment), Segment::mountain((2.0, 2.0), (4.0, 2.0))]);
            Sheet::new(&cp.unwrap(), 300).unwrap()
        };
        let (cut, whole) = (sheet(SegmentAssignment::Cut), sheet(SegmentAssignment::Mountain));
        let on = |s: &Sheet, right: bool| {
            let here = |p: &&Point2<f64>| {
                (p.y / s.scale - 2.0).abs() < 1e-6 && (p.x / s.scale > 2.0 + 1e-6) == right
            };
            s.paper.iter().filter(here).count()
        };
        assert!((area(&cut) - area(&whole)).abs() < 1e-6);
        assert_eq!(on(&cut, true), on(&whole, true));
        assert_eq!(on(&cut, false), 2 * on(&whole, false) - 1, "todos menos el final del corte");
        let folds = |s: &Sheet| s.hinges.iter().filter(|h| h.target.is_some()).count();
        assert_eq!(2 * folds(&cut), folds(&whole));
    }
}
