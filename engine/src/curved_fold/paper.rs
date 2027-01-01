//! El papel como lámina fina: cuesta muchísimo estirarlo, muy poco curvarlo, y cada pliegue tira
//! hacia su ángulo. La postura es la que menos cuesta (Gauss-Newton amortiguado, disperso).

use super::sheet::Sheet;
use crate::fold_track::math::{dihedral, V3};
use faer::linalg::solvers::Solve;
use faer::sparse::linalg::solvers::{Llt, SymbolicLlt};
use faer::sparse::{SparseColMat, SymbolicSparseColMat};
use faer::{Mat, Side};
use nalgebra::{Matrix2, Matrix3, Vector3};

/// Grosor del papel, en milímetros: el de un folio. Solo cuenta para lo que cuesta curvarlo.
const THICKNESS: f64 = 0.1;
/// Fuerza de los pliegues. Poca: si el papel no cede, quien cede es el pliegue, no el papel.
const FOLD: f64 = 0.002;
/// Un nodo no se mueve más que esto, en milímetros, de una vuelta a la siguiente.
const LONGEST_MOVE: f64 = 8.0;
/// Se deja de afinar cuando una vuelta mejora menos que esta fracción.
const SETTLED: f64 = 1e-5;

/// Un trozo de la energía: sus nodos y dónde va cada pareja en la matriz.
struct Piece<const N: usize> {
    nodes: [usize; N],
    slots: [[u32; N]; N],
}

pub(super) struct Paper<'a> {
    sheet: &'a Sheet,
    tris: Vec<Piece<3>>,
    /// Derivada de las posiciones respecto del papel, por triángulo, y la raíz de su área.
    rest: Vec<([[f64; 2]; 3], f64)>,
    hinges: Vec<Piece<4>>,
    stiff: Vec<f64>,
    /// Estructura de la matriz (mitad inferior) y el análisis de su factorización.
    pattern: SymbolicSparseColMat<usize>,
    analysis: SymbolicLlt<usize>,
    /// Por columna de nodos, dónde empieza cada una de sus tres columnas.
    starts: Vec<[usize; 3]>,
    /// Posición de cada pareja de nodos `(columna, puesto dentro de la columna)`.
    pairs: Vec<(u32, u32)>,
}

/// El sistema de una vuelta.
struct System {
    value: Vec<f64>,
    down: Vec<V3>,
    energy: f64,
}

impl<'a> Paper<'a> {
    pub fn new(sheet: &'a Sheet) -> Option<Paper<'a>> {
        let n = sheet.paper.len();
        let mut below: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
        let mut link = |nodes: &[usize]| {
            for &a in nodes {
                below[a].extend(nodes.iter().filter(|&&b| b > a));
            }
        };
        sheet.tris.iter().for_each(|t| link(t));
        sheet.hinges.iter().for_each(|h| link(&h.nodes));
        let (mut starts, mut pairs, mut first) = (Vec::new(), Vec::new(), Vec::new());
        let (mut cols, mut rows) = (vec![0usize], Vec::new());
        for (a, list) in below.iter_mut().enumerate() {
            list.sort_unstable();
            list.dedup();
            first.push(pairs.len() as u32);
            pairs.extend((0..list.len()).map(|k| (a as u32, k as u32)));
            let mut start = [0; 3];
            for (c, start) in start.iter_mut().enumerate() {
                *start = rows.len();
                rows.extend((c..3).map(|r| 3 * a + r));
                rows.extend(list[1..].iter().flat_map(|&b| (0..3).map(move |r| 3 * b + r)));
                cols.push(rows.len());
            }
            starts.push(start);
        }
        let slot = |a: usize, b: usize| {
            let (lo, hi) = (a.min(b), a.max(b));
            first[lo] + below[lo].binary_search(&hi).unwrap_or(0) as u32
        };
        fn piece<const N: usize>(
            nodes: [usize; N],
            slot: impl Fn(usize, usize) -> u32,
        ) -> Piece<N> {
            Piece { nodes, slots: nodes.map(|a| nodes.map(|b| slot(a, b))) }
        }
        let tris: Vec<_> = sheet.tris.iter().map(|&t| piece(t, slot)).collect();
        let hinges: Vec<_> = sheet.hinges.iter().map(|h| piece(h.nodes, slot)).collect();
        let mut rest = Vec::new();
        for t in &sheet.tris {
            let [a, b, c] = t.map(|i| sheet.paper[i]);
            let inv = Matrix2::from_columns(&[b - a, c - a]).try_inverse()?;
            let (p, q) = ([inv[(0, 0)], inv[(0, 1)]], [inv[(1, 0)], inv[(1, 1)]]);
            rest.push((
                [[-p[0] - q[0], -p[1] - q[1]], p, q],
                (0.5 * (b - a).perp(&(c - a))).sqrt(),
            ));
        }
        let stiff = (sheet.hinges.iter())
            .map(|h| match h.target {
                Some(_) => (FOLD * h.len).sqrt(),
                None => THICKNESS * h.len * (0.25 / h.area).sqrt(),
            })
            .collect();
        let pattern = SymbolicSparseColMat::new_checked(3 * n, 3 * n, cols, None, rows);
        let analysis = SymbolicLlt::try_new(pattern.as_ref(), Side::Lower).ok()?;
        Some(Paper { sheet, tris, rest, hinges, stiff, pattern, analysis, starts, pairs })
    }

    /// Lo que cuesta la postura `x` con los pliegues llevados a la fracción `g` de su ángulo.
    fn energy(&self, x: &[V3], g: f64) -> f64 {
        let mut e = 0.0;
        for (t, (d, w)) in self.tris.iter().zip(&self.rest) {
            e += membrane(&t.nodes.map(|i| x[i]), d, *w).1.iter().map(|r| r * r).sum::<f64>();
        }
        for ((h, piece), w) in self.sheet.hinges.iter().zip(&self.hinges).zip(&self.stiff) {
            let [a, b, c, d] = piece.nodes;
            let Some((th, _)) = dihedral(&x[c], &x[d], &x[a], &x[b]) else { return f64::MAX };
            e += (w * (th - g * h.target.unwrap_or(0.0))).powi(2);
        }
        e
    }

    fn add(&self, s: &mut System, slot: u32, flip: bool, m: &Matrix3<f64>) {
        let (col, k) = self.pairs[slot as usize];
        let starts = &self.starts[col as usize];
        for (c, start) in starts.iter().enumerate() {
            for r in 0..3 {
                let v = if flip { m[(c, r)] } else { m[(r, c)] };
                if k > 0 {
                    s.value[start + (3 - c) + 3 * (k as usize - 1) + r] += v;
                } else if r >= c {
                    s.value[start + r - c] += v;
                }
            }
        }
    }

    fn system(&self, x: &[V3], g: f64) -> Option<System> {
        let mut s = System {
            value: vec![0.0; self.pattern.row_idx().len()],
            down: vec![V3::zeros(); x.len()],
            energy: 0.0,
        };
        for (t, (d, w)) in self.tris.iter().zip(&self.rest) {
            let (f, r) = membrane(&t.nodes.map(|i| x[i]), d, *w);
            s.energy += r.iter().map(|r| r * r).sum::<f64>();
            let h = std::f64::consts::FRAC_1_SQRT_2;
            let j = d.map(|d| {
                [f[0] * (d[0] * w), f[1] * (d[1] * w), (f[1] * d[0] + f[0] * d[1]) * (w * h)]
            });
            for a in 0..3 {
                for k in 0..3 {
                    s.down[t.nodes[a]] -= j[a][k] * r[k];
                }
                for b in (0..3).filter(|&b| t.nodes[b] >= t.nodes[a]) {
                    let m = (0..3).map(|k| j[b][k] * j[a][k].transpose()).sum();
                    self.add(&mut s, t.slots[a][b], false, &m);
                }
            }
        }
        for ((h, piece), w) in self.sheet.hinges.iter().zip(&self.hinges).zip(&self.stiff) {
            let [a, b, c, d] = piece.nodes;
            let (th, [gc, gd, ga, gb]) = dihedral(&x[c], &x[d], &x[a], &x[b])?;
            let grad = [ga * *w, gb * *w, gc * *w, gd * *w];
            let r = w * (th - g * h.target.unwrap_or(0.0));
            s.energy += r * r;
            for i in 0..4 {
                s.down[piece.nodes[i]] -= grad[i] * r;
                for j in (0..4).filter(|&j| piece.nodes[j] >= piece.nodes[i]) {
                    let m = grad[j] * grad[i].transpose();
                    self.add(&mut s, piece.slots[i][j], false, &m);
                }
            }
        }
        Some(s)
    }

    /// Lleva `x` a la postura que menos cuesta con los pliegues a la fracción `g`, en `most`
    /// vueltas como mucho. Devuelve las que ha dado; `None` si se canceló o no hay solución.
    pub fn relax(
        &self,
        x: &mut Vec<V3>,
        g: f64,
        most: usize,
        damp: &mut f64,
        keep_going: &dyn Fn() -> bool,
    ) -> Option<usize> {
        let mut s = self.system(x, g)?;
        for round in 0..most {
            if !keep_going() {
                return None;
            }
            let mut better = None;
            for _ in 0..8 {
                let mut value = s.value.clone();
                for start in &self.starts {
                    start.iter().for_each(|&i| value[i] += *damp);
                }
                let m = SparseColMat::new(self.pattern.clone(), value);
                let found =
                    Llt::try_new_with_symbolic(self.analysis.clone(), m.as_ref(), Side::Lower);
                if let Ok(solver) = found {
                    let b = Mat::from_fn(3 * x.len(), 1, |i, _| s.down[i / 3][i % 3]);
                    let d = solver.solve(&b);
                    let longest = (0..3 * x.len()).map(|i| d[(i, 0)].abs()).fold(0.0, f64::max);
                    let k = (LONGEST_MOVE / longest.max(1e-300)).min(1.0);
                    let y: Vec<V3> = (x.iter().enumerate())
                        .map(|(i, p)| {
                            p + V3::new(d[(3 * i, 0)], d[(3 * i + 1, 0)], d[(3 * i + 2, 0)]) * k
                        })
                        .collect();
                    let e = self.energy(&y, g);
                    if e < s.energy {
                        better = Some((y, e));
                        break;
                    }
                }
                *damp *= 6.0;
            }
            let Some((y, e)) = better else { return Some(round) };
            let gain = (s.energy - e) / s.energy;
            *x = y;
            *damp = (*damp / 5.0).max(1e-9);
            if gain < SETTLED {
                return Some(round + 1);
            }
            s = self.system(x, g)?;
        }
        Some(most)
    }

    /// Cuánto se alarga o encoge cada triángulo, en la dirección en que más.
    pub fn stretch(&self, x: &[V3]) -> Vec<f64> {
        (self.tris.iter().zip(&self.rest))
            .map(|(t, (d, _))| {
                let f = columns(&t.nodes.map(|i| x[i]), d);
                let (a, b, c) = (f[0].dot(&f[0]), f[0].dot(&f[1]), f[1].dot(&f[1]));
                let (mid, half) = (0.5 * (a + c), (0.25 * (a - c).powi(2) + b * b).sqrt());
                let long = (mid + half).max(0.0).sqrt() - 1.0;
                long.abs().max(((mid - half).max(0.0).sqrt() - 1.0).abs())
            })
            .collect()
    }

    /// Ángulo medio de los pliegues, en radianes, hacia donde cada uno tiene que ir.
    pub fn angle(&self, x: &[V3]) -> f64 {
        let (mut sum, mut all) = (0.0, 0.0);
        for h in &self.sheet.hinges {
            let [a, b, c, d] = h.nodes;
            if let (Some(t), Some((th, _))) = (h.target, dihedral(&x[c], &x[d], &x[a], &x[b])) {
                sum += h.len * th * t.signum();
                all += h.len;
            }
        }
        if all > 0.0 {
            sum / all
        } else {
            0.0
        }
    }
}

/// Las dos direcciones del papel llevadas a la postura.
fn columns(x: &[V3; 3], d: &[[f64; 2]; 3]) -> [Vector3<f64>; 2] {
    [0, 1].map(|k| x[0] * d[0][k] + x[1] * d[1][k] + x[2] * d[2][k])
}

/// Las direcciones del papel y lo que se aparta de medir y cruzarse como en plano.
fn membrane(x: &[V3; 3], d: &[[f64; 2]; 3], w: f64) -> ([Vector3<f64>; 2], [f64; 3]) {
    let f = columns(x, d);
    let long = |v: &Vector3<f64>| 0.5 * (v.norm_squared() - 1.0) * w;
    let across = f[0].dot(&f[1]) * std::f64::consts::FRAC_1_SQRT_2 * w;
    (f, [long(&f[0]), long(&f[1]), across])
}
