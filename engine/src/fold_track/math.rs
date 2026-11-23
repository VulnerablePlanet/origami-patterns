//! Matemática del generador de pista: diedro de Bridson con su gradiente y Cholesky en perfil.

use nalgebra::{Matrix3, Vector3};
use std::collections::VecDeque;

pub(crate) type V3 = Vector3<f64>;

/// Diedro firmado (0 = plano) y gradiente respecto de (x1, x2, x3, x4) de Bridson: la arista es
/// `x3`-`x4` y `x1`, `x2` son las alas. `None` si la arista o un ala degeneran.
pub(crate) fn dihedral(x1: &V3, x2: &V3, x3: &V3, x4: &V3) -> Option<(f64, [V3; 4])> {
    let e = x4 - x3;
    let el = e.norm();
    let n1 = (x1 - x3).cross(&(x1 - x4));
    let n2 = (x2 - x4).cross(&(x2 - x3));
    let (q1, q2) = (n1.norm_squared(), n2.norm_squared());
    if el < 1e-300 || q1 < 1e-300 || q2 < 1e-300 {
        return None;
    }
    let y = -(n1.cross(&n2)).dot(&e) / el;
    let x = n1.dot(&n2);
    let th = y.atan2(x);
    let a1 = n1 / q1;
    let a2 = n2 / q2;
    let u1 = a1 * el;
    let u2 = a2 * el;
    let u3 = a1 * ((x1 - x4).dot(&e) / el) + a2 * ((x2 - x4).dot(&e) / el);
    let u4 = -a1 * ((x1 - x3).dot(&e) / el) - a2 * ((x2 - x3).dot(&e) / el);
    Some((th, [u1, u2, u3, u4]))
}

/// `th` desenrollado al representante más cercano a `prev` (múltiplos de 2π).
pub(crate) fn unwrap(th: f64, prev: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    let mut t = th;
    while t - prev > std::f64::consts::PI {
        t -= tau;
    }
    while t - prev < -std::f64::consts::PI {
        t += tau;
    }
    t
}

/// Producto escalar con CUATRO acumuladores independientes: el bucle de un solo acumulador
/// encadena cada resta con la anterior (va al ritmo de la latencia de la suma, sin vectorizar);
/// con varios, el compilador lo vectoriza y las sumas se solapan. Cambia el orden de las sumas
/// (el redondeo, no la precisión). Es el núcleo del Cholesky en perfil. MEDIDO (`medida_cholesky`:
/// rejilla de 40×40 nodos, 37 M de operaciones por factorización): 4 acumuladores 5,55 ms, 8 →
/// 6,5 ms; 2 y 16, peor que 4: las filas del perfil son cortas y pesan la reducción de los
/// acumuladores y el resto escalar. AVX (con detección en ejecución) no mejora ninguno.
#[inline]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    let mut acc = [0.0f64; 4];
    let (ca, cb) = (a.chunks_exact(4), b.chunks_exact(4));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        for l in 0..4 {
            acc[l] += x[l] * y[l];
        }
    }
    let mut s = (acc[0] + acc[2]) + (acc[1] + acc[3]);
    for (x, y) in ra.iter().zip(rb) {
        s += x * y;
    }
    s
}

/// Matriz simétrica definida positiva por bloques 3×3, en perfil (skyline) con orden RCM.
pub(crate) struct Skyline {
    n: usize,
    /// nodo -> índice permutado
    perm: Vec<usize>,
    /// por dof permutado: primera columna con entrada
    first: Vec<usize>,
    rows: Vec<Vec<f64>>,
}

impl Skyline {
    /// `adj`: adyacencia por nodo (simétrica, sin el propio nodo).
    pub(crate) fn new(nn: usize, adj: &[Vec<usize>]) -> Self {
        // Reverse Cuthill-McKee, determinista (empates por índice).
        let deg: Vec<usize> = adj.iter().map(|a| a.len()).collect();
        let mut order = Vec::with_capacity(nn);
        let mut seen = vec![false; nn];
        loop {
            let start = (0..nn).filter(|&i| !seen[i]).min_by_key(|&i| (deg[i], i));
            let Some(s) = start else { break };
            let mut q = VecDeque::new();
            q.push_back(s);
            seen[s] = true;
            while let Some(u) = q.pop_front() {
                order.push(u);
                let mut nb: Vec<usize> = adj[u].iter().copied().filter(|&v| !seen[v]).collect();
                nb.sort_by_key(|&v| (deg[v], v));
                for v in nb {
                    if !seen[v] {
                        seen[v] = true;
                        q.push_back(v);
                    }
                }
            }
        }
        order.reverse();
        let mut perm = vec![0; nn];
        for (i, &u) in order.iter().enumerate() {
            perm[u] = i;
        }
        let n = 3 * nn;
        let mut first = vec![0; n];
        for u in 0..nn {
            let pu = perm[u];
            let mn = adj[u].iter().map(|&v| perm[v]).chain(std::iter::once(pu)).min().unwrap_or(pu);
            for k in 0..3 {
                first[3 * pu + k] = 3 * mn;
            }
        }
        let rows = (0..n).map(|i| vec![0.0; i - first[i] + 1]).collect();
        Skyline { n, perm, first, rows }
    }

    /// Coste de una factorización en multiplicaciones-sumas (suma de largo² por fila): la unidad
    /// de trabajo del presupuesto, función solo de la malla.
    pub(crate) fn flops(&self) -> u64 {
        self.rows.iter().map(|r| (r.len() as u64) * (r.len() as u64)).sum()
    }

    pub(crate) fn zero(&mut self) {
        for r in self.rows.iter_mut() {
            r.iter_mut().for_each(|v| *v = 0.0);
        }
    }

    /// Suma el bloque 3x3 `m` en (nodo u, nodo v) (y su simétrico implícito).
    pub(crate) fn add(&mut self, u: usize, v: usize, m: &Matrix3<f64>) {
        let (pu, pv) = (self.perm[u], self.perm[v]);
        for i in 0..3 {
            for j in 0..3 {
                let (r, c) = (3 * pu + i, 3 * pv + j);
                if r >= c {
                    let f = self.first[r];
                    self.rows[r][c - f] += m[(i, j)];
                } else if u == v {
                    // la parte superior del bloque diagonal ya la cubre su simétrico
                } else {
                    let f = self.first[c];
                    self.rows[c][r - f] += m[(i, j)];
                }
            }
        }
    }

    /// Marquardt: H + μ·(diag(H) + suelo).
    pub(crate) fn add_marquardt(&mut self, mu: f64, floor: f64) {
        for i in 0..self.n {
            let f = self.first[i];
            let d = self.rows[i][i - f];
            self.rows[i][i - f] += mu * (d.max(0.0) + floor);
        }
    }

    /// Cholesky en el sitio (L·Lᵀ). `false` si la matriz no es definida positiva.
    pub(crate) fn factor(&mut self) -> bool {
        for i in 0..self.n {
            let fi = self.first[i];
            for j in fi..=i {
                let fj = self.first[j];
                let k0 = fi.max(fj);
                let s = {
                    let (ri, rj) = if j < i {
                        let (lo, hi) = self.rows.split_at(i);
                        (&hi[0], &lo[j])
                    } else {
                        (&self.rows[i], &self.rows[i])
                    };
                    ri[j - fi] - dot(&ri[k0 - fi..j - fi], &rj[k0 - fj..j - fj])
                };
                if j < i {
                    let d = self.rows[j][j - fj];
                    self.rows[i][j - fi] = s / d;
                } else {
                    if s <= 0.0 || !s.is_finite() {
                        return false;
                    }
                    self.rows[i][i - fi] = s.sqrt();
                }
            }
        }
        true
    }

    /// Resuelve L·Lᵀ·x = b (b por nodo, sin permutar).
    pub(crate) fn solve(&self, b: &[V3]) -> Vec<V3> {
        let n = self.n;
        let mut y = vec![0.0; n];
        for (u, v) in b.iter().enumerate() {
            for k in 0..3 {
                y[3 * self.perm[u] + k] = v[k];
            }
        }
        for i in 0..n {
            let fi = self.first[i];
            let s = self.rows[i][..i - fi].iter().zip(&y[fi..i]).fold(y[i], |s, (a, b)| s - a * b);
            y[i] = s / self.rows[i][i - fi];
        }
        for i in (0..n).rev() {
            let fi = self.first[i];
            y[i] /= self.rows[i][i - fi];
            let yi = y[i];
            for (yk, a) in y[fi..i].iter_mut().zip(&self.rows[i][..i - fi]) {
                *yk -= a * yi;
            }
        }
        (0..b.len())
            .map(|u| {
                let p = 3 * self.perm[u];
                V3::new(y[p], y[p + 1], y[p + 2])
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_gradiente_del_diedro_coincide_con_las_diferencias_finitas() {
        let pts = [
            V3::new(0.4, 1.0, 0.3),
            V3::new(0.6, -1.0, -0.2),
            V3::new(0.0, 0.0, 0.0),
            V3::new(1.0, 0.1, 0.05),
        ];
        let (th, g) = dihedral(&pts[0], &pts[1], &pts[2], &pts[3]).unwrap();
        for i in 0..4 {
            for k in 0..3 {
                let mut q = pts;
                q[i][k] += 1e-7;
                let (t2, _) = dihedral(&q[0], &q[1], &q[2], &q[3]).unwrap();
                let fd = (t2 - th) / 1e-7;
                assert!((fd - g[i][k]).abs() < 1e-4, "nodo {i} eje {k}: {fd} frente a {}", g[i][k]);
            }
        }
    }

    #[test]
    fn el_diedro_de_caras_planas_es_cero_y_el_de_alas_perpendiculares_pi_medio() {
        // arista X; ala c en +y plano, ala d en -y plano: plano => 0
        let (x3, x4) = (V3::new(0.0, 0.0, 0.0), V3::new(1.0, 0.0, 0.0));
        let (th, _) =
            dihedral(&V3::new(0.5, 1.0, 0.0), &V3::new(0.5, -1.0, 0.0), &x3, &x4).unwrap();
        assert!(th.abs() < 1e-12, "plano: {th}");
        // d levantada hacia +z: el diedro deja de ser 0, con signo y magnitud pi/2
        let (th, _) = dihedral(&V3::new(0.5, 1.0, 0.0), &V3::new(0.5, 0.0, 1.0), &x3, &x4).unwrap();
        assert!((th.abs() - std::f64::consts::FRAC_PI_2).abs() < 1e-12, "{th}");
        // degenerado: sin arista
        assert!(dihedral(&V3::zeros(), &V3::zeros(), &x3, &x3).is_none());
    }

    #[test]
    fn unwrap_elige_el_representante_mas_cercano() {
        let tau = std::f64::consts::TAU;
        assert!((unwrap(0.1, 0.0) - 0.1).abs() < 1e-15);
        assert!((unwrap(0.1 - tau, 0.0) - 0.1).abs() < 1e-12);
        assert!((unwrap(3.0, -3.0) - (3.0 - tau)).abs() < 1e-12);
    }

    #[test]
    fn el_cholesky_en_perfil_coincide_con_el_denso() {
        let adj = vec![vec![1], vec![0, 2], vec![1, 3], vec![2]];
        let mut sky = Skyline::new(4, &adj);
        let mut dense = nalgebra::DMatrix::<f64>::zeros(12, 12);
        let m = Matrix3::new(2.0, 0.3, 0.1, 0.3, 1.5, 0.2, 0.1, 0.2, 1.8);
        for (u, v) in [(0usize, 1usize), (1, 2), (2, 3)] {
            for (a, b, s) in [(u, u, 1.0), (v, v, 1.0), (v, u, -0.5)] {
                let mm = m * s;
                sky.add(a, b, &mm);
                for i in 0..3 {
                    for j in 0..3 {
                        dense[(3 * a + i, 3 * b + j)] += mm[(i, j)];
                        if a != b {
                            dense[(3 * b + j, 3 * a + i)] += mm[(i, j)];
                        }
                    }
                }
            }
        }
        // refuerzo de la diagonal (Marquardt con suelo): sumar mu*(d + floor)
        let (mu, floor) = (0.1, 1e-9);
        sky.add_marquardt(mu, floor);
        for i in 0..12 {
            let d = dense[(i, i)];
            dense[(i, i)] += mu * (d.max(0.0) + floor);
        }
        assert!(sky.factor());
        let b: Vec<V3> = (0..4).map(|i| V3::new(i as f64, 1.0, -0.5 * i as f64)).collect();
        let x = sky.solve(&b);
        let bd = nalgebra::DVector::from_iterator(12, b.iter().flat_map(|v| [v.x, v.y, v.z]));
        let xd = dense.cholesky().unwrap().solve(&bd);
        for i in 0..4 {
            for k in 0..3 {
                assert!(
                    (x[i][k] - xd[3 * i + k]).abs() < 1e-10,
                    "{} frente a {}",
                    x[i][k],
                    xd[3 * i + k]
                );
            }
        }
    }

    /// La matriz de una rejilla de `side`×`side` nodos con alas (como las bisagras): definida
    /// positiva, con perfiles de decenas de columnas.
    fn grid_matrix(side: usize) -> Skyline {
        let nn = side * side;
        let id = |r: usize, c: usize| r * side + c;
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nn];
        let mut pairs = Vec::new();
        for r in 0..side {
            for c in 0..side {
                for (dr, dc) in [(0, 1), (1, 0), (1, 1), (2, 1)] {
                    if r + dr < side && c + dc < side {
                        let (u, v) = (id(r, c), id(r + dr, c + dc));
                        adj[u].push(v);
                        adj[v].push(u);
                        pairs.push((u, v));
                    }
                }
            }
        }
        let mut sky = Skyline::new(nn, &adj);
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 1000) as f64 / 1000.0
        };
        for &(u, v) in &pairs {
            let w = V3::new(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5);
            let m = w * w.transpose() + Matrix3::identity() * (0.1 + rnd());
            sky.add(u, u, &m);
            sky.add(v, v, &m);
            sky.add(v, u, &(-m * 0.9));
        }
        sky
    }

    /// MEDIDA (a mano): tiempo de una factorización de una rejilla de 40×40 nodos (del orden de
    /// la grulla: 37 M de operaciones), el mejor de 8 tandas de 10.
    #[test]
    #[ignore = "medida"]
    fn medida_cholesky() {
        let base = grid_matrix(40);
        let mut best = f64::MAX;
        for _ in 0..8 {
            let t0 = std::time::Instant::now();
            for _ in 0..10 {
                let mut s = Skyline {
                    n: base.n,
                    perm: base.perm.clone(),
                    first: base.first.clone(),
                    rows: base.rows.clone(),
                };
                assert!(s.factor());
            }
            best = best.min(t0.elapsed().as_secs_f64() * 1e3 / 10.0);
        }
        eprintln!("{} operaciones: {best:.2} ms", base.flops());
    }

    /// Una malla de 12x12 nodos (perfiles de decenas de columnas, más largos que el bloque del
    /// producto escalar): el perfil resuelve lo mismo que el Cholesky denso.
    #[test]
    fn el_cholesky_en_perfil_de_una_rejilla_coincide_con_el_denso() {
        let side = 12;
        let nn = side * side;
        let id = |r: usize, c: usize| r * side + c;
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nn];
        let mut pairs = Vec::new();
        for r in 0..side {
            for c in 0..side {
                for (dr, dc) in [(0, 1), (1, 0), (1, 1)] {
                    if r + dr < side && c + dc < side {
                        let (u, v) = (id(r, c), id(r + dr, c + dc));
                        adj[u].push(v);
                        adj[v].push(u);
                        pairs.push((u, v));
                    }
                }
            }
        }
        let mut sky = Skyline::new(nn, &adj);
        let mut dense = nalgebra::DMatrix::<f64>::zeros(3 * nn, 3 * nn);
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 1000) as f64 / 1000.0
        };
        let mut put = |sky: &mut Skyline, a: usize, b: usize, mm: Matrix3<f64>| {
            sky.add(a, b, &mm);
            for i in 0..3 {
                for j in 0..3 {
                    dense[(3 * a + i, 3 * b + j)] += mm[(i, j)];
                    if a != b {
                        dense[(3 * b + j, 3 * a + i)] += mm[(i, j)];
                    }
                }
            }
        };
        for &(u, v) in &pairs {
            let w = V3::new(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5);
            let m = w * w.transpose() + Matrix3::identity() * (0.1 + rnd());
            put(&mut sky, u, u, m);
            put(&mut sky, v, v, m);
            put(&mut sky, v, u, -m * 0.9);
        }
        assert!(sky.factor());
        let b: Vec<V3> = (0..nn).map(|i| V3::new(rnd(), (i % 7) as f64, -rnd())).collect();
        let x = sky.solve(&b);
        let bd = nalgebra::DVector::from_iterator(3 * nn, b.iter().flat_map(|v| [v.x, v.y, v.z]));
        let xd = dense.cholesky().unwrap().solve(&bd);
        let scale = xd.amax();
        for i in 0..nn {
            for k in 0..3 {
                let e = (x[i][k] - xd[3 * i + k]).abs();
                assert!(e < 1e-10 * scale, "{} frente a {}", x[i][k], xd[3 * i + k]);
            }
        }
    }

    #[test]
    fn una_matriz_indefinida_no_se_factoriza() {
        let mut sky = Skyline::new(1, &[vec![]]);
        sky.add(0, 0, &Matrix3::new(1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0));
        assert!(!sky.factor());
    }
}
