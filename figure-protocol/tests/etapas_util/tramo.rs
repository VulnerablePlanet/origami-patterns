//! Un TRAMO de la pista entre dos hitos: malla común de los dos estados planos y desplegado
//! cuasiestático (el generador de `engine::fold_track`, candidato B) desde el hito MÁS plegado
//! (`hi`, s = 1) hasta el MENOS plegado (`lo`, s = 0), con los ángulos objetivo interpolados
//! entre los dos hitos (no hacia el papel plano).
//!
//! Copia adaptada de `engine::fold_track::{math, model}` (que son `pub(crate)`): mismas
//! constantes, mismo Gauss-Newton + Marquardt + Armijo, mismo Cholesky en perfil con RCM.
#![allow(dead_code)]

use super::hitos::Hito;
use super::pu::*;
use engine::cp::CreaseAssignment;
use nalgebra::{Matrix3, Point2, Point3, Vector3};
use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

pub type V3 = Vector3<f64>;

// ------------------------------------------------------------------ matemática (copia)

pub fn dihedral(x1: &V3, x2: &V3, x3: &V3, x4: &V3) -> Option<(f64, [V3; 4])> {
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

pub fn unwrap(th: f64, prev: f64) -> f64 {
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

pub struct Skyline {
    n: usize,
    perm: Vec<usize>,
    first: Vec<usize>,
    rows: Vec<Vec<f64>>,
}

impl Skyline {
    pub fn new(nn: usize, adj: &[Vec<usize>]) -> Self {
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
    pub fn flops(&self) -> u64 {
        self.rows.iter().map(|r| (r.len() as u64) * (r.len() as u64)).sum()
    }
    pub fn zero(&mut self) {
        for r in self.rows.iter_mut() {
            r.iter_mut().for_each(|v| *v = 0.0);
        }
    }
    pub fn add(&mut self, u: usize, v: usize, m: &Matrix3<f64>) {
        let (pu, pv) = (self.perm[u], self.perm[v]);
        for i in 0..3 {
            for j in 0..3 {
                let (r, c) = (3 * pu + i, 3 * pv + j);
                if r >= c {
                    let f = self.first[r];
                    self.rows[r][c - f] += m[(i, j)];
                } else if u == v {
                } else {
                    let f = self.first[c];
                    self.rows[c][r - f] += m[(i, j)];
                }
            }
        }
    }
    pub fn add_marquardt(&mut self, mu: f64, floor: f64) {
        for i in 0..self.n {
            let f = self.first[i];
            let d = self.rows[i][i - f];
            self.rows[i][i - f] += mu * (d.max(0.0) + floor);
        }
    }
    pub fn factor(&mut self) -> bool {
        for i in 0..self.n {
            let fi = self.first[i];
            for j in fi..=i {
                let fj = self.first[j];
                let k0 = fi.max(fj);
                let mut s = self.rows[i][j - fi];
                {
                    let (ri, rj) = if j < i {
                        let (lo, hi) = self.rows.split_at(i);
                        (&hi[0], &lo[j])
                    } else {
                        (&self.rows[i], &self.rows[i])
                    };
                    for k in k0..j {
                        s -= ri[k - fi] * rj[k - fj];
                    }
                }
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
    pub fn solve(&self, b: &[V3]) -> Vec<V3> {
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

// ------------------------------------------------------------------ malla del tramo

#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    pub lp: f64,
    pub lhi: f64,
    pub llo: f64,
}

/// Calendario de un pliegue DENTRO del tramo: el objetivo es
/// `θ_lo + g(s)·(θ_hi − θ_lo) − open·θ_hi·bump(s)` con `g` lineal en la ventana `[s0, s1]`
/// (0 antes, 1 después) y `bump(s) = sin(π·s)` (abrir y volver a cerrar).
#[derive(Clone, Copy, Debug)]
pub struct Cal {
    pub s0: f64,
    pub s1: f64,
    pub open: f64,
}

impl Default for Cal {
    fn default() -> Self {
        Cal { s0: 0.0, s1: 1.0, open: 0.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Hinge {
    pub a: usize,
    pub b: usize,
    pub c: usize,
    pub d: usize,
    /// Pliegue del patrón (plegado en alguno de los dos hitos) o `None` (bisagra de cara).
    pub crease: Option<usize>,
    pub th_hi: f64,
    pub th_lo: f64,
    pub le: f64,
    pub cal: Cal,
    /// 0 = bisagra apagada (un ala es una aguja: el diedro no está definido).
    pub wgt: f64,
}

pub struct TMesh {
    pub d: f64,
    pub paper: Vec<Point2<f64>>,
    pub tris: Vec<[usize; 3]>,
    pub tri_face: Vec<usize>,
    pub edges: Vec<Edge>,
    pub hinges: Vec<Hinge>,
    pub x_hi: Vec<V3>,
    pub x_lo: Vec<V3>,
    /// (papel, hi, lo) por triángulo.
    pub area: Vec<(f64, f64, f64)>,
    pub nonmanifold: usize,
    pub merged: usize,
    pub dropped: usize,
    pub failed_cells: usize,
}

fn cross2(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn sgn_of(a: CreaseAssignment) -> f64 {
    match a {
        CreaseAssignment::Valley => -1.0,
        CreaseAssignment::Mountain => 1.0,
        _ => 0.0,
    }
}

/// Ángulo de la bisagra en `x` con el convenio de signo de la asignación (valle negativo): un
/// pliegue plegado que sale con el signo cambiado (a ±π por un pellizco) se desenrolla.
fn hinge_angle(x: &[V3], h: &Hinge, a: Option<CreaseAssignment>) -> f64 {
    let Some((mut th, _)) = dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) else { return 0.0 };
    if let Some(a) = a {
        let s = sgn_of(a);
        if s * th < 0.0 && th.abs() > std::f64::consts::FRAC_PI_2 {
            th += s * std::f64::consts::TAU;
        }
    }
    th
}

pub fn build_tmesh(ctx: &Ctx, hi: &Hito, lo: &Hito) -> TMesh {
    let pa = paper_tris(ctx, &hi.st, &hi.fig);
    let pb = paper_tris(ctx, &lo.st, &lo.fig);
    // MESH=hi: la malla del hito MÁS plegado (sin superponer la del otro); las posiciones del
    // hito menos plegado se interpolan de su figura en esos nodos (no es exacta en lo)
    let hi_mesh = std::env::var("MESH").map(|v| v == "hi").unwrap_or(false);
    let mut m = if hi_mesh { common_mesh(ctx, &pa, &pa) } else { common_mesh(ctx, &pa, &pb) };
    if hi_mesh {
        for i in 0..m.paper.len() {
            let p = m.paper[i];
            let mut best: Option<(f64, nalgebra::Point3<f64>)> = None;
            for &f in &m.node_faces[i] {
                for t in &pb.by_face[f] {
                    let l = bary(&t.0, p);
                    let worst = l[0].min(l[1]).min(l[2]);
                    if best.as_ref().map_or(true, |b| worst > b.0) {
                        best = Some((worst, interp(t, p)));
                    }
                }
            }
            if let Some((_, q)) = best {
                m.p1[i] = q;
            }
        }
    }
    let d = ctx.d;
    let s = 1.0 / d;
    let paper0: Vec<Point2<f64>> = m.paper.iter().map(|p| Point2::new(p.x * s, p.y * s)).collect();
    // LIMPIEZA de astillas (la superposición de dos triangulaciones deja aristas de 1e-9·D):
    // colapso de aristas de papel < MERGE·D hacia el nodo de más rango (vértice del patrón >
    // nodo de pliegue > interior). Constante declarada, igual para todos los tramos.
    let merge: f64 = std::env::var("MERGE").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let nn0 = paper0.len();
    let rank: Vec<u8> = (0..nn0)
        .map(|i| {
            let p = m.paper[i];
            if ctx.cpc.vertices.iter().any(|v| (v.position - p).norm() < 1e-9 * d) {
                2
            } else if m.node_faces[i].len() >= 2 {
                1
            } else {
                0
            }
        })
        .collect();
    let mut rep: Vec<usize> = (0..nn0).collect();
    fn root(r: &mut Vec<usize>, x: usize) -> usize {
        let mut a = x;
        while r[a] != a {
            a = r[a];
        }
        r[x] = a;
        a
    }
    let mut short: Vec<(f64, usize, usize)> = Vec::new();
    for t in &m.tris {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            let l = (paper0[a] - paper0[b]).norm();
            if l < merge {
                short.push((l, a.min(b), a.max(b)));
            }
        }
    }
    short.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
    short.dedup();
    for (_, a, b) in short {
        let (ra, rb) = (root(&mut rep, a), root(&mut rep, b));
        if ra == rb {
            continue;
        }
        if (paper0[ra] - paper0[rb]).norm() >= merge || (rank[ra] == 2 && rank[rb] == 2) {
            continue;
        }
        let (keep, drop) =
            if (rank[ra], std::cmp::Reverse(ra)) >= (rank[rb], std::cmp::Reverse(rb)) { (ra, rb) } else { (rb, ra) };
        rep[drop] = keep;
    }
    let mut newid = vec![usize::MAX; nn0];
    let mut paper = Vec::new();
    let mut x_hi: Vec<V3> = Vec::new();
    let mut x_lo: Vec<V3> = Vec::new();
    for i in 0..nn0 {
        if root(&mut rep, i) == i {
            newid[i] = paper.len();
            paper.push(paper0[i]);
            x_hi.push(m.p0[i].coords * s);
            x_lo.push(m.p1[i].coords * s);
        }
    }
    let mut tris = Vec::new();
    let mut tri_face = Vec::new();
    let mut dropped = 0usize;
    for (ti, t) in m.tris.iter().enumerate() {
        let n: Vec<usize> = t.iter().map(|&v| newid[root(&mut rep, v)]).collect();
        let a0 = cross2(paper0[t[0]], paper0[t[1]], paper0[t[2]]);
        let a1 = cross2(paper[n[0]], paper[n[1]], paper[n[2]]);
        if n[0] == n[1] || n[1] == n[2] || n[0] == n[2] || a0 * a1 <= 0.0 {
            dropped += 1;
            continue;
        }
        let mut tt = [n[0], n[1], n[2]];
        if a1 < 0.0 {
            tt.swap(1, 2);
        }
        tris.push(tt);
        tri_face.push(m.tri_face[ti]);
    }
    let merged = nn0 - paper.len();
    let area = tris
        .iter()
        .map(|t| {
            let ap = 0.5 * cross2(paper[t[0]], paper[t[1]], paper[t[2]]).abs();
            let a3 = |x: &[V3]| 0.5 * (x[t[1]] - x[t[0]]).cross(&(x[t[2]] - x[t[0]])).norm();
            (ap, a3(&x_hi), a3(&x_lo))
        })
        .collect();
    let mut em: BTreeMap<(usize, usize), Vec<(usize, usize, bool)>> = BTreeMap::new();
    for (ti, t) in tris.iter().enumerate() {
        for e in 0..3 {
            let (a, b, o) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            em.entry((a.min(b), a.max(b))).or_default().push((ti, o, a < b));
        }
    }
    let mut edges = Vec::new();
    let mut hinges = Vec::new();
    for (&(a, b), l) in &em {
        let lp = (paper[a] - paper[b]).norm();
        edges.push(Edge { a, b, lp, lhi: (x_hi[a] - x_hi[b]).norm(), llo: (x_lo[a] - x_lo[b]).norm() });
        if l.len() != 2 {
            continue;
        }
        let (t1, t2) = if l[0].2 { (l[0], l[1]) } else { (l[1], l[0]) };
        if t1.2 == t2.2 {
            continue;
        }
        let (f1, f2) = (tri_face[t1.0], tri_face[t2.0]);
        let crease = if f1 == f2 {
            None
        } else {
            ctx.topo.face_creases[f1]
                .iter()
                .copied()
                .find(|c| ctx.topo.face_creases[f2].contains(c))
                .filter(|&c| hi.asg[c].is_fold() || lo.asg[c].is_fold())
        };
        // altura mínima de cada ala (2A / arista mayor): una aguja no tiene diedro fiable
        let minh = |ti: usize| {
            let t = tris[ti];
            let a2 = cross2(paper[t[0]], paper[t[1]], paper[t[2]]).abs();
            let mx = (0..3).map(|e| (paper[t[e]] - paper[t[(e + 1) % 3]]).norm()).fold(0.0, f64::max);
            a2 / mx.max(1e-300)
        };
        let wh = minh(t1.0).min(minh(t2.0));
        let hfloor: f64 = std::env::var("HMIN").ok().and_then(|v| v.parse().ok()).unwrap_or(1e-4);
        let mut h = Hinge { a, b, c: t1.1, d: t2.1, crease, th_hi: 0.0, th_lo: 0.0, le: lp, cal: Cal::default(), wgt: if wh < hfloor { 0.0 } else { 1.0 } };
        let (ah, al) = match crease {
            Some(c) => (Some(hi.asg[c]), Some(lo.asg[c])),
            None => (None, None),
        };
        h.th_hi = hinge_angle(&x_hi, &h, ah.filter(|a| a.is_fold()));
        // cada extremo con el signo de SU asignación: un pliegue que pasa de M a V (pliegue
        // invertido) se interpola de +π a −π pasando por 0
        h.th_lo = hinge_angle(&x_lo, &h, al.filter(|a| a.is_fold()));
        hinges.push(h);
    }
    TMesh {
        d,
        paper,
        tris,
        tri_face,
        edges,
        hinges,
        x_hi,
        x_lo,
        area,
        nonmanifold: em.values().filter(|l| l.len() > 2).count(),
        merged,
        dropped,
        failed_cells: m.failed_cells,
    }
}

// ------------------------------------------------------------------ modelo

#[derive(Clone, Debug)]
pub struct Params {
    pub kb: f64,
    pub kc: f64,
    pub kf: f64,
    pub ka: f64,
    pub power: f64,
    pub dt0: f64,
    pub dtmin: f64,
    pub dmax: f64,
    pub iters: usize,
    pub gtol: f64,
    pub stepcap: f64,
    pub mu: f64,
    /// Tope de pasos de Gauss-Newton del tramo.
    pub max_steps: u64,
    /// Largo mínimo para la rigidez kb/L de una barra (las astillas no dominan el Hessiano).
    pub lfloor: f64,
    /// F4-T1f: nodos de la parte QUIETA del tramo (todas sus caras con el mismo mapa en los dos
    /// hitos) atados por resorte a una trayectoria prescrita entre `x_hi` y `x_lo` (vacío = sin
    /// atar). `pin_k` = rigidez del resorte; `pin_lin` = peso lineal en `s` (si no, `s^power`,
    /// el mismo calendario que los largos de reposo).
    pub pin: Vec<bool>,
    pub pin_k: f64,
    pub pin_lin: bool,
    /// Trayectoria prescrita de los nodos atados (si no está vacía, en lugar de la interpolación
    /// lineal `x_lo + w·(x_hi − x_lo)`): `pin_lo` es el extremo en s = 0.
    pub pin_lo: Vec<V3>,
    /// Nodos atados con un resorte BLANDO (`pin_ksoft`): la solapa que envuelve al grupo puede
    /// separarse lo que la geometría le obligue, pero vuelve a su interpolación si nada la empuja.
    pub pin_soft: Vec<bool>,
    pub pin_ksoft: f64,
    /// F4-T1f lote 2: guía de PLIEGUE INVERTIDO «abrir la solapa, pasar, cerrar». `env_side[i]`
    /// = +1 / −1 si el nodo es de la mitad de arriba / abajo de la solapa envolvente (0 = no); la
    /// mitad gira `±env_phi·b(s)` alrededor del lomo (punto `env_p`, dirección `env_u`), con
    /// `b` = 0 -> 1 en s ∈ [1, 1−a], 1 en medio, 1 -> 0 en [a, 0] (rampas suaves).
    pub env_side: Vec<f64>,
    pub env_p: V3,
    pub env_u: V3,
    pub env_phi: f64,
    pub env_a: f64,
    /// F4-T1f lote 2: CONTACTO DE BARRERA LIMITADO a pares de orden conocido y constante en el
    /// tramo: (vértice, triángulo, signo) exige `signo·n̂·(x_v − x_t0) ≥ con_delta` cuando la
    /// proyección del vértice cae dentro del triángulo (penalización cuadrática `con_k`). El
    /// lado lo fija el ORDEN de los hitos, no la posición actual: no hay efecto túnel posible.
    pub con: Vec<(usize, [usize; 3], f64)>,
    pub con_k: f64,
    pub con_delta: f64,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            kb: 1.0,
            kc: 1e-5,
            kf: 1e-5,
            ka: 1.0,
            power: 4.0,
            dt0: 0.01,
            dtmin: 1.0 / 1280.0,
            dmax: 0.01,
            iters: std::env::var("ITERS").ok().and_then(|v| v.parse().ok()).unwrap_or(40),
            gtol: std::env::var("GTOL").ok().and_then(|v| v.parse().ok()).unwrap_or(1e-9),
            stepcap: 0.01,
            mu: 1e-8,
            max_steps: 200_000,
            lfloor: std::env::var("LFLOOR").ok().and_then(|v| v.parse().ok()).unwrap_or(1e-3),
            pin: Vec::new(),
            pin_k: 0.0,
            pin_lin: false,
            pin_lo: Vec::new(),
            pin_soft: Vec::new(),
            pin_ksoft: 0.0,
            env_side: Vec::new(),
            env_p: V3::zeros(),
            env_u: V3::zeros(),
            env_phi: 0.0,
            env_a: 0.25,
            con: Vec::new(),
            con_k: 0.0,
            con_delta: 0.0,
        }
    }
}

pub struct Model<'a> {
    pub m: &'a TMesh,
    pub p: Params,
}

pub struct Eval {
    pub e: f64,
    pub g: Vec<V3>,
    pub th: Vec<f64>,
}

impl<'a> Model<'a> {
    pub fn adjacency(&self) -> Vec<Vec<usize>> {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); self.m.paper.len()];
        let mut link = |u: usize, v: usize| {
            if u != v && !adj[u].contains(&v) {
                adj[u].push(v);
                adj[v].push(u);
            }
        };
        for e in &self.m.edges {
            link(e.a, e.b);
        }
        for h in &self.m.hinges {
            link(h.c, h.d);
        }
        for &(v, t, _) in &self.p.con {
            for &u in &t {
                link(v, u);
            }
        }
        adj
    }
    fn w(&self, s: f64) -> f64 {
        s.clamp(0.0, 1.0).powf(self.p.power)
    }
    pub fn pin_w(&self, s: f64) -> f64 {
        if self.p.pin_lin {
            s.clamp(0.0, 1.0)
        } else {
            self.w(s)
        }
    }
    pub fn pinned(&self, i: usize) -> bool {
        self.p.pin_k > 0.0 && self.p.pin.get(i).copied().unwrap_or(false)
    }
    /// Posición prescrita del nodo atado `i` en `s`.
    pub fn pin_target(&self, i: usize, s: f64) -> V3 {
        let lo = if self.p.pin_lo.is_empty() { self.m.x_lo[i] } else { self.p.pin_lo[i] };
        let q = lo + (self.m.x_hi[i] - lo) * self.pin_w(s);
        let side = self.p.env_side.get(i).copied().unwrap_or(0.0);
        if side == 0.0 || self.p.env_phi == 0.0 {
            return q;
        }
        let phi = side * self.p.env_phi * self.env_b(s);
        let (c, sn) = (phi.cos(), phi.sin());
        let (p, u) = (self.p.env_p, self.p.env_u);
        let v = q - p;
        p + v * c + u.cross(&v) * sn + u * (u.dot(&v) * (1.0 - c))
    }
    /// Apertura relativa de la solapa en `s` (0 en los hitos, 1 en el paso del grupo).
    pub fn env_b(&self, s: f64) -> f64 {
        let a = self.p.env_a.max(1e-9);
        let t = if s >= 1.0 - a { (1.0 - s) / a } else if s <= a { s / a } else { 1.0 };
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
    pub fn env_node(&self, i: usize) -> bool {
        self.p.env_side.get(i).copied().unwrap_or(0.0) != 0.0
    }
    pub fn target(&self, h: &Hinge, s: f64) -> f64 {
        match h.crease {
            Some(_) => {
                let c = h.cal;
                let g = if c.s1 > c.s0 { ((s - c.s0) / (c.s1 - c.s0)).clamp(0.0, 1.0) } else if s >= c.s1 { 1.0 } else { 0.0 };
                h.th_lo + g * (h.th_hi - h.th_lo) - c.open * h.th_hi * (std::f64::consts::PI * s.clamp(0.0, 1.0)).sin()
            }
            None => h.th_lo + self.w(s) * (h.th_hi - h.th_lo),
        }
    }
    fn kh(&self, h: &Hinge) -> f64 {
        match h.crease {
            Some(_) => self.p.kc * h.le,
            None => self.p.kf * h.le,
        }
    }
    pub fn eval(&self, x: &[V3], cur: &[f64], s: f64, mut sky: Option<(&mut Skyline, f64)>) -> Eval {
        let m = self.m;
        let ws = self.w(s);
        let mut e = 0.0;
        let mut g = vec![V3::zeros(); x.len()];
        if let Some((sk, _)) = sky.as_mut() {
            sk.zero();
        }
        for ed in &m.edges {
            let (a, b) = (ed.a, ed.b);
            let lr = ed.llo + ws * (ed.lhi - ed.llo);
            let dv = x[b] - x[a];
            let l = dv.norm();
            if l < 1e-300 {
                continue;
            }
            let k = self.p.kb / ed.lp.max(self.p.lfloor);
            let n = dv / l;
            e += 0.5 * k * (l - lr) * (l - lr);
            let f = k * (l - lr);
            g[a] -= n * f;
            g[b] += n * f;
            if let Some((sk, _)) = sky.as_mut() {
                let nnt = n * n.transpose();
                let geo = (k * (l - lr) / l).max(0.0);
                let mm = nnt * k + (Matrix3::identity() - nnt) * geo;
                sk.add(a, a, &mm);
                sk.add(b, b, &mm);
                sk.add(b, a, &(-mm));
            }
        }
        if self.p.ka > 0.0 {
            for (ti, tr) in m.tris.iter().enumerate() {
                let (ap, ah, al) = m.area[ti];
                // las agujas de área casi nula no llevan membrana (la rigidez ka/A explota);
                // sus aristas siguen con barras
                if ap < 1e-7 {
                    continue;
                }
                let a0 = al + ws * (ah - al);
                let (xi, xj, xk) = (x[tr[0]], x[tr[1]], x[tr[2]]);
                let c = (xj - xi).cross(&(xk - xi));
                let cn = c.norm();
                if cn < 1e-300 || a0 < 1e-300 {
                    continue;
                }
                let n = c / cn;
                let a = 0.5 * cn;
                let k = self.p.ka / a0;
                e += 0.5 * k * (a - a0) * (a - a0);
                let ga = [n.cross(&(xk - xj)) * 0.5, n.cross(&(xi - xk)) * 0.5, n.cross(&(xj - xi)) * 0.5];
                let f = k * (a - a0);
                for q in 0..3 {
                    g[tr[q]] += ga[q] * f;
                }
                if let Some((sk, _)) = sky.as_mut() {
                    for p in 0..3 {
                        for q in 0..=p {
                            let mm = ga[p] * ga[q].transpose() * k;
                            sk.add(tr[p], tr[q], &mm);
                        }
                    }
                }
            }
        }
        let mut th = cur.to_vec();
        for (hi, h) in m.hinges.iter().enumerate() {
            let Some((t0, gr)) = dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) else { continue };
            let tt = unwrap(t0, cur[hi]);
            th[hi] = tt;
            let w = self.kh(h) * h.wgt;
            if w == 0.0 {
                continue;
            }
            let r = tt - self.target(h, s);
            e += 0.5 * w * r * r;
            let ids = [h.c, h.d, h.a, h.b];
            for q in 0..4 {
                g[ids[q]] += gr[q] * (w * r);
            }
            if let Some((sk, _)) = sky.as_mut() {
                for p in 0..4 {
                    for q in 0..=p {
                        let mm = gr[p] * gr[q].transpose() * w;
                        sk.add(ids[p], ids[q], &mm);
                    }
                }
            }
        }
        if self.p.pin_k > 0.0 {
            for i in 0..x.len() {
                let soft = self.p.pin_ksoft > 0.0 && self.p.pin_soft.get(i).copied().unwrap_or(false);
                let k = if soft { self.p.pin_ksoft } else { self.p.pin_k };
                if !self.pinned(i) && !soft {
                    continue;
                }
                let d = x[i] - self.pin_target(i, s);
                e += 0.5 * k * d.norm_squared();
                g[i] += d * k;
                if let Some((sk, _)) = sky.as_mut() {
                    sk.add(i, i, &(Matrix3::identity() * k));
                }
            }
        }
        if self.p.con_k > 0.0 {
            let (k, dl) = (self.p.con_k, self.p.con_delta);
            for &(v, t, sg) in &self.p.con {
                let (x0, x1, x2, xv) = (x[t[0]], x[t[1]], x[t[2]], x[v]);
                let (e1, e2) = (x1 - x0, x2 - x0);
                let n = e1.cross(&e2);
                let l = n.norm();
                if l < 1e-300 {
                    continue;
                }
                let w = xv - x0;
                let nn = n.dot(&w);
                let d = sg * nn / l;
                if d >= dl {
                    continue;
                }
                // ¿la proyección del vértice cae dentro del triángulo? (margen 5 %)
                let q = w - n * (nn / (l * l));
                let b1 = q.cross(&e2).dot(&n) / (l * l);
                let b2 = e1.cross(&q).dot(&n) / (l * l);
                let eps = -0.05;
                if b1 < eps || b2 < eps || 1.0 - b1 - b2 < eps {
                    continue;
                }
                let nh = n / l;
                // ∂N y ∂L respecto de (x0, x1, x2, xv)
                let dn1 = e2.cross(&w);
                let dn2 = w.cross(&e1);
                let dnv = n;
                let dn0 = -dn1 - dn2 - n;
                let dl1 = e2.cross(&nh);
                let dl2 = nh.cross(&e1);
                let dl0 = -dl1 - dl2;
                let r = nn / l;
                let jd = [
                    (dn0 - dl0 * r) * (sg / l),
                    (dn1 - dl1 * r) * (sg / l),
                    (dn2 - dl2 * r) * (sg / l),
                    dnv * (sg / l),
                ];
                let ids = [t[0], t[1], t[2], v];
                let viol = dl - d;
                e += 0.5 * k * viol * viol;
                for q in 0..4 {
                    g[ids[q]] -= jd[q] * (k * viol);
                }
                if let Some((sk, _)) = sky.as_mut() {
                    for p in 0..4 {
                        for q in 0..=p {
                            let mm = jd[p] * jd[q].transpose() * k;
                            sk.add(ids[p], ids[q], &mm);
                        }
                    }
                }
            }
        }
        if let Some((sk, mu)) = sky {
            sk.add_marquardt(mu, 1e-9);
        }
        Eval { e, g, th }
    }
}

fn gmax_of(g: &[V3]) -> f64 {
    g.iter().map(|v| v.norm()).fold(0.0, f64::max)
}

pub struct Relax {
    pub x: Vec<V3>,
    pub cur: Vec<f64>,
    s: f64,
    ev: Eval,
    pub gmax: f64,
    pub it: usize,
    mu: f64,
    fails: usize,
    pub path: Vec<Vec<V3>>,
}

impl Relax {
    pub fn start(m: &Model, x: Vec<V3>, cur: Vec<f64>, s: f64) -> Relax {
        let ev = m.eval(&x, &cur, s, None);
        let gmax = gmax_of(&ev.g);
        Relax { x, cur, s, ev, gmax, it: 0, mu: m.p.mu, fails: 0, path: Vec::new() }
    }
    pub fn finished(&self, m: &Model) -> bool {
        !(self.it < m.p.iters && self.gmax > m.p.gtol && self.fails < 8)
    }
    pub fn step(&mut self, m: &Model, sky: &mut Skyline) {
        if self.finished(m) {
            return;
        }
        let (s, mu) = (self.s, self.mu);
        let _ = m.eval(&self.x, &self.cur, s, Some((&mut *sky, mu)));
        if !sky.factor() {
            self.mu = (self.mu * 10.0).max(1e-12);
            self.fails += 1;
            return;
        }
        self.it += 1;
        let neg: Vec<V3> = self.ev.g.iter().map(|v| -v).collect();
        let dx = sky.solve(&neg);
        let mx = dx.iter().map(|v| v.norm()).fold(0.0, f64::max);
        let gd: f64 = dx.iter().zip(&self.ev.g).map(|(a, b)| a.dot(b)).sum();
        if !mx.is_finite() || gd >= 0.0 || gd.is_nan() {
            self.mu *= 10.0;
            self.fails += 1;
            return;
        }
        let mut alpha = if mx > m.p.stepcap { m.p.stepcap / mx } else { 1.0 };
        let mut accepted = false;
        for _ in 0..24 {
            let xn: Vec<V3> = self.x.iter().zip(&dx).map(|(a, b)| a + b * alpha).collect();
            let en = m.eval(&xn, &self.cur, s, None);
            if en.e <= self.ev.e + 1e-4 * alpha * gd {
                self.x = xn;
                self.cur = en.th.clone();
                self.ev = en;
                accepted = true;
                break;
            }
            alpha *= 0.5;
        }
        self.gmax = gmax_of(&self.ev.g);
        if accepted {
            self.fails = 0;
            self.path.push(self.x.clone());
        } else {
            self.mu *= 10.0;
            self.fails += 1;
        }
    }
}

// ------------------------------------------------------------------ marcha del tramo

#[derive(Clone)]
pub struct Frame {
    pub s: f64,
    pub x: Vec<V3>,
    pub snap: bool,
}

#[derive(Default, Debug, Clone)]
pub struct MarchStats {
    pub solves: u32,
    pub lm_steps: u64,
    pub retries: u32,
    pub unconverged: u32,
    pub jumps: Vec<(f64, f64)>,
    pub units: u64,
    pub step_cost: u64,
    pub secs: f64,
    pub capped: bool,
    pub energy_end: f64,
    pub gmax_end: f64,
}

fn max_disp(a: &[V3], b: &[V3]) -> f64 {
    a.iter().zip(b).map(|(p, q)| (p - q).norm()).fold(0.0, f64::max)
}

/// Desde `x0` (con ángulos `cur0`) en `s_from` hasta `s_to` (< s_from). Fotogramas de s_from
/// hacia s_to.
pub fn march(m: &Model, x0: Vec<V3>, cur0: Vec<f64>, s_from: f64, s_to: f64) -> (Vec<Frame>, MarchStats) {
    march_guided(m, x0, cur0, s_from, s_to, None)
}

/// Guía de un pliegue SIMPLE: los nodos del grupo X giran rígidamente alrededor del eje (punto
/// `p`, dirección `u`) como predictor de cada resolución; el solver solo relaja.
pub struct Guide {
    pub xnode: Vec<bool>,
    pub p: V3,
    pub u: V3,
    pub sign: f64,
}

impl Guide {
    pub fn rotate(&self, x: &[V3], phi: f64) -> Vec<V3> {
        let (c, s) = (phi.cos(), phi.sin());
        x.iter()
            .enumerate()
            .map(|(i, q)| {
                if !self.xnode[i] {
                    return *q;
                }
                let v = q - self.p;
                let r = v * c + self.u.cross(&v) * s + self.u * (self.u.dot(&v) * (1.0 - c));
                self.p + r
            })
            .collect()
    }
}

pub fn march_guided(m: &Model, x0: Vec<V3>, cur0: Vec<f64>, s_from: f64, s_to: f64, guide: Option<&Guide>) -> (Vec<Frame>, MarchStats) {
    let t0 = Instant::now();
    let adj = m.adjacency();
    let mut sky = Skyline::new(m.m.paper.len(), &adj);
    let step_cost = 1 + sky.flops() / 1_000_000;
    let mut st = MarchStats { step_cost, ..Default::default() };
    let xstart = x0.clone();
    let mut x = x0;
    let mut cur = cur0;
    let mut s = s_from;
    let mut dt = m.p.dt0;
    let mut frames = vec![Frame { s, x: x.clone(), snap: false }];
    while s > s_to + 1e-12 {
        if st.lm_steps > m.p.max_steps {
            st.capped = true;
            break;
        }
        let sn = if s - dt <= s_to + 1e-12 { s_to } else { s - dt };
        let mut guess = match guide {
            Some(g) if std::env::var("GUIDE_ABS").is_ok() => g.rotate(&xstart, g.sign * std::f64::consts::PI * (s_from - sn)),
            Some(g) => g.rotate(&x, g.sign * std::f64::consts::PI * (s - sn)),
            None => x.clone(),
        };
        for i in 0..guess.len() {
            if m.pinned(i) || (m.env_node(i) && m.p.pin_ksoft > 0.0) {
                guess[i] = m.pin_target(i, sn);
            }
        }
        let mut r = Relax::start(m, guess, cur.clone(), sn);
        while !r.finished(m) {
            r.step(m, &mut sky);
            st.lm_steps += 1;
        }
        st.solves += 1;
        if st.solves % 50 == 0 && std::env::var("PROG").is_ok() {
            eprintln!(
                "   [{} nodos] s={sn:.4} dt={dt:.5} resoluciones {} pasos {} ({:.0} s)",
                m.m.paper.len(),
                st.solves,
                st.lm_steps,
                t0.elapsed().as_secs_f64()
            );
        }
        let disp = max_disp(&r.x, &x);
        if disp > m.p.dmax && dt > m.p.dtmin * 1.0001 {
            dt *= 0.5;
            st.retries += 1;
            continue;
        }
        if r.gmax > 1e-6 {
            st.unconverged += 1;
        }
        if disp > m.p.dmax {
            let mut last = x.clone();
            for p in &r.path {
                if max_disp(p, &last) >= 0.5 * m.p.dmax {
                    frames.push(Frame { s: sn, x: p.clone(), snap: true });
                    last = p.clone();
                }
            }
            st.jumps.push((sn, disp));
        }
        x = r.x;
        cur = r.cur;
        s = sn;
        frames.push(Frame { s, x: x.clone(), snap: false });
        if disp < 0.35 * m.p.dmax {
            dt = (dt * 2.0).min(m.p.dt0);
        }
    }
    // relajación final en s_to hasta converger del todo (el hito es el mínimo de energía 0)
    let mut r = Relax::start(m, x.clone(), cur.clone(), s_to);
    let mut extra = 0;
    while !r.finished(m) || (r.gmax > m.p.gtol && extra < 400) {
        if r.finished(m) {
            r = Relax::start(m, r.x.clone(), r.cur.clone(), s_to);
        }
        r.step(m, &mut sky);
        st.lm_steps += 1;
        extra += 1;
        if extra > 400 {
            break;
        }
    }
    if max_disp(&r.x, &x) > 1e-9 {
        let mut last = x.clone();
        for p in &r.path {
            if max_disp(p, &last) >= 0.5 * m.p.dmax {
                frames.push(Frame { s: s_to, x: p.clone(), snap: true });
                last = p.clone();
            }
        }
        frames.push(Frame { s: s_to, x: r.x.clone(), snap: false });
    }
    let ev = m.eval(&r.x, &r.cur, s_to, None);
    st.energy_end = ev.e;
    st.gmax_end = r.gmax;
    st.units = st.lm_steps * step_cost + st.solves as u64;
    st.secs = t0.elapsed().as_secs_f64();
    (frames, st)
}

pub fn initial_cur(m: &TMesh, x: &[V3]) -> Vec<f64> {
    m.hinges
        .iter()
        .map(|h| match dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) {
            Some((t, _)) => unwrap(t, h.th_hi),
            None => h.th_hi,
        })
        .collect()
}

// ------------------------------------------------------------------ medidas

pub fn p3(x: &[V3]) -> Vec<Point3<f64>> {
    x.iter().map(|v| Point3::from(*v)).collect()
}

pub fn rms_aligned(x: &[V3], y: &[V3]) -> f64 {
    let n = x.len() as f64;
    let cx = x.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let cy = y.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let mut hm = Matrix3::zeros();
    for (p, q) in x.iter().zip(y) {
        hm += (p - cx) * (q - cy).transpose();
    }
    let svd = hm.svd(true, true);
    let (Some(u), Some(vt)) = (svd.u, svd.v_t) else { return f64::INFINITY };
    let mut d = Matrix3::identity();
    if (vt.transpose() * u.transpose()).determinant() < 0.0 {
        d[(2, 2)] = -1.0;
    }
    let r = vt.transpose() * d * u.transpose();
    let s: f64 = x.iter().zip(y).map(|(p, q)| (r * (p - cx) - (q - cy)).norm_squared()).sum();
    (s / n).sqrt()
}

/// Movimiento rígido (R, t) que lleva `src` sobre `dst` (Kabsch sin reflexión).
pub fn kabsch(src: &[V3], dst: &[V3]) -> (Matrix3<f64>, V3) {
    let n = src.len() as f64;
    let cs = src.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let cd = dst.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let mut hm = Matrix3::zeros();
    for (p, q) in src.iter().zip(dst) {
        hm += (p - cs) * (q - cd).transpose();
    }
    let svd = hm.svd(true, true);
    let (u, vt) = (svd.u.unwrap(), svd.v_t.unwrap());
    let mut d = Matrix3::identity();
    if (vt.transpose() * u.transpose()).determinant() < 0.0 {
        d[(2, 2)] = -1.0;
    }
    let r = vt.transpose() * d * u.transpose();
    (r, cd - r * cs)
}

/// Estirado (relativo al PAPEL) de las aristas de papel ≥ `min_len`: (máximo, p99, arista del máx).
pub fn strains(m: &TMesh, x: &[V3], min_len: f64) -> (f64, f64, usize) {
    let mut v: Vec<(f64, usize)> = m
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.lp >= min_len)
        .map(|(i, e)| ((((x[e.a] - x[e.b]).norm() - e.lp) / e.lp).abs(), i))
        .collect();
    if v.is_empty() {
        return (0.0, 0.0, 0);
    }
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let p99 = v[((v.len() as f64 * 0.99) as usize).min(v.len() - 1)].0;
    let (mx, i) = *v.last().unwrap();
    (mx, p99, i)
}

/// Signos de los pliegues del hito `lo` en `x`: (bien, total) — plegado: mismo signo y |θ| > 90°;
/// desplegado: |θ| < 10°.
pub fn signs_at(m: &TMesh, x: &[V3], lo: &Hito) -> (usize, usize, Vec<usize>) {
    let mut ok: BTreeMap<usize, bool> = BTreeMap::new();
    for h in &m.hinges {
        let Some(c) = h.crease else { continue };
        let th = hinge_angle(x, h, Some(lo.asg[c]).filter(|a| a.is_fold()));
        let good = if lo.asg[c].is_fold() {
            th * h.th_lo > 0.0 && th.abs() > std::f64::consts::FRAC_PI_2
        } else {
            th.abs() < 10f64.to_radians()
        };
        let e = ok.entry(c).or_insert(true);
        *e = *e && good;
    }
    let bad: Vec<usize> = ok.iter().filter(|(_, &b)| !b).map(|(&c, _)| c).collect();
    (ok.values().filter(|&&b| b).count(), ok.len(), bad)
}

/// Estirado PROPIO del movimiento: |l − L(s)| / L_papel con L(s) el largo de reposo interpolado
/// entre los dos hitos (sin el estirado que la figura de cada hito ya trae por los escalones
/// de grosor). Aristas de papel ≥ `min_len`: (máximo, p99).
pub fn strains_motion(m: &TMesh, x: &[V3], s: f64, power: f64, min_len: f64) -> (f64, f64) {
    let w = s.clamp(0.0, 1.0).powf(power);
    let mut v: Vec<f64> = m
        .edges
        .iter()
        .filter(|e| e.lp >= min_len)
        .map(|e| (((x[e.a] - x[e.b]).norm() - (e.llo + w * (e.lhi - e.llo))) / e.lp).abs())
        .collect();
    if v.is_empty() {
        return (0.0, 0.0);
    }
    v.sort_by(|a, b| a.total_cmp(b));
    (*v.last().unwrap(), v[((v.len() as f64 * 0.99) as usize).min(v.len() - 1)])
}
