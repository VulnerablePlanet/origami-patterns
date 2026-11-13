//! SPIKE F4-T1d del cambio `estado-plano-con-capas`: la BARRA de plegado llega hasta el final.
//!
//! Pista precalculada t ∈ [0,1] en la malla fina de la figura (deduplicada por punto de papel):
//! t = 0 papel plano, t = 1 la figura certificada. Modelo estilo Origami Simulator (Ghassaei et
//! al. 2018): BARRAS (aristas casi inextensibles) + BISAGRAS (diedro firmado de Bridson) con
//! ángulo objetivo θ*(t) = t·θ_fig en todos los pliegues a la vez, y flexión de cara. Se resuelve
//! CUASIESTÁTICO por fotograma con Gauss-Newton + Levenberg-Marquardt (Cholesky en perfil con
//! orden RCM), sin colisiones (y, como variante, con contacto BLANDO de lado conocido).
//!
//! Candidatos: A (hacia delante desde el plano), B (hacia atrás desde la figura, reproducido al
//! revés), C (costura). Cada fotograma se mide: desplazamiento entre fotogramas, estirado y pares
//! que se ATRAVIESAN (Möller estricto, sin contar contactos a distancia 0 ni vecinos).
//!
//! Arnés de medición (`#[ignore]`), no código de producción.
#![allow(clippy::all)]

#[path = "spike_pasos.rs"]
#[allow(dead_code)]
pub(crate) mod pasos;

use engine::ccd::{active_contacts, closest_barycentric, closest_segment_params, CollisionMesh, ContactKind};
use engine::cp::CreaseAssignment;
use nalgebra::{Matrix3, Point2, Point3, Vector3};
use pasos::*;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::Instant;

type V3 = Vector3<f64>;

const OUT: &str = r"C:\Users\sergi\AppData\Local\Temp\claude\f62c9a953e9d15cb\a824bb85-d622-4c5a-8251-0554ba1582c6\scratchpad\barra";

fn env_f(k: &str, d: f64) -> f64 {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d)
}
fn env_u(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d)
}

// ------------------------------------------------------------------ malla y bisagras

#[derive(Clone, Copy, Debug, PartialEq)]
enum HKind {
    Crease(usize),
    Flat,
}

#[derive(Clone, Debug)]
struct Hinge {
    /// Bridson: x3 = a, x4 = b (la arista), x1 = c, x2 = d (alas).
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    kind: HKind,
    theta_fig: f64,
    /// Largo en papel de la arista (unidades de D).
    le: f64,
}

/// Malla fina en unidades de D (papel y figura escalados por 1/D).
struct Sim {
    paper: Vec<Point2<f64>>,
    tris: Vec<[usize; 3]>,
    tri_face: Vec<usize>,
    edges: Vec<(usize, usize, f64, f64)>, // a, b, largo papel, largo figura
    hinges: Vec<Hinge>,
    cm: CollisionMesh,
    fig: Vec<V3>,
    tau: f64,
    sign_fixed: usize,
    degenerate_fig: usize,
}

fn cross2(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Diedro firmado (0 = plano) y gradiente respecto de (x1, x2, x3, x4) de Bridson.
fn dihedral(x1: &V3, x2: &V3, x3: &V3, x4: &V3) -> Option<(f64, [V3; 4])> {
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

fn unwrap(th: f64, prev: f64) -> f64 {
    let tau = 2.0 * std::f64::consts::PI;
    let mut t = th;
    while t - prev > std::f64::consts::PI {
        t -= tau;
    }
    while t - prev < -std::f64::consts::PI {
        t += tau;
    }
    t
}

fn build_sim(ctx: &Ctx) -> Sim {
    let pt = paper_tris(ctx, &ctx.final_state, &ctx.final_fig);
    let m = common_mesh(ctx, &pt, &pt);
    let s = 1.0 / ctx.d;
    let paper: Vec<Point2<f64>> = m.paper.iter().map(|p| Point2::new(p.x * s, p.y * s)).collect();
    let fig: Vec<V3> = m.p0.iter().map(|p| p.coords * s).collect();
    let mut tris = m.tris.clone();
    for t in tris.iter_mut() {
        if cross2(paper[t[0]], paper[t[1]], paper[t[2]]) < 0.0 {
            t.swap(1, 2);
        }
    }
    let mut em: BTreeMap<(usize, usize), Vec<(usize, usize, bool)>> = BTreeMap::new();
    for (ti, t) in tris.iter().enumerate() {
        for e in 0..3 {
            let (a, b, o) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            em.entry((a.min(b), a.max(b))).or_default().push((ti, o, a < b));
        }
    }
    let mut edges = Vec::new();
    let mut hinges = Vec::new();
    let mut sign_fixed = 0;
    for (&(a, b), l) in &em {
        let lp = (paper[a] - paper[b]).norm();
        edges.push((a, b, lp, (fig[a] - fig[b]).norm()));
        if l.len() != 2 {
            continue;
        }
        let (t1, t2) = if l[0].2 { (l[0], l[1]) } else { (l[1], l[0]) };
        if t1.2 == t2.2 {
            continue;
        }
        let (f1, f2) = (m.tri_face[t1.0], m.tri_face[t2.0]);
        let kind = if f1 == f2 {
            HKind::Flat
        } else {
            let c = ctx.topo.face_creases[f1].iter().copied().find(|c| ctx.topo.face_creases[f2].contains(c));
            match c {
                Some(c) if ctx.cpc.creases[c].assignment.is_fold() => HKind::Crease(c),
                _ => HKind::Flat,
            }
        };
        let mut h = Hinge { a, b, c: t1.1, d: t2.1, kind, theta_fig: 0.0, le: lp };
        if let Some((th, _)) = dihedral(&fig[h.c], &fig[h.d], &fig[h.a], &fig[h.b]) {
            h.theta_fig = th;
        }
        // Convenio medido (F4-T1b): valle = θ NEGATIVO en este diedro. Si un pliegue plegado
        // sale con el signo cambiado (a ±π por un pellizco), se desenrolla al equivalente.
        if let HKind::Crease(c) = kind {
            let sgn = match ctx.cpc.creases[c].assignment {
                CreaseAssignment::Valley => -1.0,
                CreaseAssignment::Mountain => 1.0,
                _ => 0.0,
            };
            if sgn * h.theta_fig < 0.0 && h.theta_fig.abs() > std::f64::consts::FRAC_PI_2 {
                h.theta_fig += sgn * 2.0 * std::f64::consts::PI;
                sign_fixed += 1;
            }
        }
        hinges.push(h);
    }
    let degenerate_fig = tris
        .iter()
        .filter(|t| (fig[t[1]] - fig[t[0]]).cross(&(fig[t[2]] - fig[t[0]])).norm() < 1e-14)
        .count();
    let reference: Vec<Point3<f64>> = paper.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect();
    let cm = CollisionMesh::from_triangles(tris.clone(), &reference);
    Sim {
        paper,
        tri_face: m.tri_face.clone(),
        tris,
        edges,
        hinges,
        cm,
        fig,
        tau: ctx.thickness * s,
        sign_fixed,
        degenerate_fig,
    }
}

fn p3(x: &[V3]) -> Vec<Point3<f64>> {
    x.iter().map(|v| Point3::from(*v)).collect()
}

// ------------------------------------------------------------------ Cholesky en perfil (RCM)

struct Skyline {
    n: usize,
    perm: Vec<usize>, // nodo -> índice permutado
    first: Vec<usize>, // por dof permutado
    rows: Vec<Vec<f64>>,
}

impl Skyline {
    fn new(nn: usize, adj: &[Vec<usize>]) -> Self {
        // Reverse Cuthill-McKee
        let deg: Vec<usize> = adj.iter().map(|a| a.len()).collect();
        let mut order = Vec::with_capacity(nn);
        let mut seen = vec![false; nn];
        loop {
            let start = (0..nn).filter(|&i| !seen[i]).min_by_key(|&i| deg[i]);
            let Some(s) = start else { break };
            let mut q = VecDeque::new();
            q.push_back(s);
            seen[s] = true;
            while let Some(u) = q.pop_front() {
                order.push(u);
                let mut nb: Vec<usize> = adj[u].iter().copied().filter(|&v| !seen[v]).collect();
                nb.sort_by_key(|&v| deg[v]);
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
            let mn = adj[u].iter().map(|&v| perm[v]).chain(std::iter::once(pu)).min().unwrap();
            for k in 0..3 {
                first[3 * pu + k] = 3 * mn;
            }
        }
        let rows = (0..n).map(|i| vec![0.0; i - first[i] + 1]).collect();
        Skyline { n, perm, first, rows }
    }
    fn profile(&self) -> usize {
        self.rows.iter().map(|r| r.len()).sum()
    }
    fn zero(&mut self) {
        for r in self.rows.iter_mut() {
            r.iter_mut().for_each(|v| *v = 0.0);
        }
    }
    /// Suma el bloque 3x3 `m` en (nodo u, nodo v) (y su simétrico implícito).
    fn add(&mut self, u: usize, v: usize, m: &Matrix3<f64>) {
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
    fn add_diag(&mut self, mu: f64) {
        for i in 0..self.n {
            let f = self.first[i];
            self.rows[i][i - f] += mu;
        }
    }
    /// Marquardt: H + μ·(diag(H) + suelo).
    fn add_marquardt(&mut self, mu: f64, floor: f64) {
        for i in 0..self.n {
            let f = self.first[i];
            let d = self.rows[i][i - f];
            self.rows[i][i - f] += mu * (d.max(0.0) + floor);
        }
    }
    fn factor(&mut self) -> bool {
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
                    if !(s > 0.0) || !s.is_finite() {
                        return false;
                    }
                    self.rows[i][i - fi] = s.sqrt();
                }
            }
        }
        true
    }
    /// Resuelve L·Lᵀ·x = b (b por nodo, sin permutar).
    fn solve(&self, b: &[V3]) -> Vec<V3> {
        let n = self.n;
        let mut y = vec![0.0; n];
        for (u, v) in b.iter().enumerate() {
            for k in 0..3 {
                y[3 * self.perm[u] + k] = v[k];
            }
        }
        for i in 0..n {
            let fi = self.first[i];
            let mut s = y[i];
            for k in fi..i {
                s -= self.rows[i][k - fi] * y[k];
            }
            y[i] = s / self.rows[i][i - fi];
        }
        for i in (0..n).rev() {
            let fi = self.first[i];
            y[i] /= self.rows[i][i - fi];
            let yi = y[i];
            for k in fi..i {
                y[k] -= self.rows[i][k - fi] * yi;
            }
        }
        (0..b.len()).map(|u| V3::new(y[3 * self.perm[u]], y[3 * self.perm[u] + 1], y[3 * self.perm[u] + 2])).collect()
    }
}

// ------------------------------------------------------------------ modelo de energía

#[derive(Clone, Debug)]
struct Params {
    kb: f64,
    kc: f64,
    kf: f64,
    /// Potencia del calendario de los largos de reposo (papel -> figura) y de las bisagras de cara.
    pl: f64,
    pf: f64,
    dt0: f64,
    dtmin: f64,
    /// Desplazamiento máximo admitido entre fotogramas (unidades de D).
    dmax: f64,
    iters: usize,
    gtol: f64,
    /// Paso máximo de un nodo por iteración LM (unidades de D).
    stepcap: f64,
    /// Contacto blando: rigidez (0 = sin contacto), separación (grosores), radio de detección.
    kcon: f64,
    gap: f64,
    yield_tau: f64,
    refac: usize,
    mu: f64,
    ka: f64,
    ds: bool,
}

impl Params {
    fn from_env() -> Self {
        Params {
            kb: env_f("KB", 1.0),
            kc: env_f("KC", 1e-3),
            kf: env_f("KF", 1e-3),
            pl: env_f("PL", 4.0),
            pf: env_f("PF", 4.0),
            dt0: env_f("DT0", 0.01),
            dtmin: env_f("DTMIN", 1.0 / 1280.0),
            dmax: env_f("DMAX", 0.01),
            iters: env_u("ITERS", 40),
            gtol: env_f("GTOL", 1e-9),
            stepcap: env_f("STEPCAP", 0.01),
            kcon: env_f("KCON", 0.0),
            gap: env_f("CGAP", 1.0),
            yield_tau: env_f("YIELD", 3.0),
            refac: env_u("REFAC", 1),
            mu: env_f("MU", 1e-8),
            ka: env_f("KA", 0.0),
            ds: env_u("DS", 0) == 1,
        }
    }
}

#[derive(Clone, Copy)]
struct CPair {
    kind: ContactKind,
    nodes: [usize; 4],
    side: f64,
}

struct Model<'a> {
    sim: &'a Sim,
    p: Params,
    sky: std::cell::RefCell<Skyline>,
    /// Área en papel y en la figura por triángulo; peso de lámina discreta por bisagra.
    area: Vec<(f64, f64)>,
    ds_w: Vec<f64>,
}

struct Eval {
    e: f64,
    /// barras, área, pliegues, caras, contacto
    parts: [f64; 5],
    g: Vec<V3>,
    th: Vec<f64>,
}

impl<'a> Model<'a> {
    fn new(sim: &'a Sim, p: Params) -> Self {
        let nn = sim.paper.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nn];
        let mut link = |u: usize, v: usize| {
            if u != v && !adj[u].contains(&v) {
                adj[u].push(v);
                adj[v].push(u);
            }
        };
        for &(a, b, _, _) in &sim.edges {
            link(a, b);
        }
        for h in &sim.hinges {
            link(h.c, h.d);
        }
        let sky = Skyline::new(nn, &adj);
        let area: Vec<(f64, f64)> = sim
            .tris
            .iter()
            .map(|t| {
                let ap = 0.5 * cross2(sim.paper[t[0]], sim.paper[t[1]], sim.paper[t[2]]).abs();
                let af = 0.5 * (sim.fig[t[1]] - sim.fig[t[0]]).cross(&(sim.fig[t[2]] - sim.fig[t[0]])).norm();
                (ap, af)
            })
            .collect();
        // lámina discreta (Grinspun 2003): 3·le² / (A1 + A2) en papel, normalizado para que un
        // triángulo equilátero de lado le dé el mismo peso que `le` (=> independiente de la malla)
        let mut opp: HashMap<(usize, usize), f64> = HashMap::new();
        for (ti, t) in sim.tris.iter().enumerate() {
            for e in 0..3 {
                let (a, b) = (t[e], t[(e + 1) % 3]);
                *opp.entry((a.min(b), a.max(b))).or_default() += area[ti].0;
            }
        }
        let ds_w = sim
            .hinges
            .iter()
            .map(|h| {
                let a2 = opp.get(&(h.a.min(h.b), h.a.max(h.b))).copied().unwrap_or(1.0).max(1e-300);
                3.0 * h.le * h.le / a2
            })
            .collect();
        Model { sim, p, sky: std::cell::RefCell::new(sky), area, ds_w }
    }

    fn rest(&self, t: f64, lp: f64, lf: f64) -> f64 {
        lp + t.max(0.0).powf(self.p.pl) * (lf - lp)
    }
    fn target(&self, h: &Hinge, t: f64) -> f64 {
        match h.kind {
            HKind::Crease(_) => t * h.theta_fig,
            HKind::Flat => t.max(0.0).powf(self.p.pf) * h.theta_fig,
        }
    }
    fn kh(&self, hi: usize, h: &Hinge) -> f64 {
        match h.kind {
            HKind::Crease(_) => self.p.kc * h.le,
            HKind::Flat if self.p.ds => self.p.kf * self.ds_w[hi],
            HKind::Flat => self.p.kf * h.le,
        }
    }

    fn contact_term(&self, pr: &CPair, x: &[V3]) -> Option<(f64, V3, [f64; 4])> {
        // distancia firmada (lado conocido) y gradiente aproximado (normal fija)
        let [i, j, k, l] = pr.nodes;
        let (pt, w, q) = match pr.kind {
            ContactKind::VertexFace => {
                let bc = closest_barycentric(&Point3::from(x[i]), &Point3::from(x[j]), &Point3::from(x[k]), &Point3::from(x[l]));
                let q = x[j] * bc[0] + x[k] * bc[1] + x[l] * bc[2];
                (x[i], [1.0, -bc[0], -bc[1], -bc[2]], q)
            }
            ContactKind::EdgeEdge => {
                let (s, u) = closest_segment_params(&Point3::from(x[i]), &Point3::from(x[j]), &Point3::from(x[k]), &Point3::from(x[l]));
                let p = x[i] * (1.0 - s) + x[j] * s;
                let q = x[k] * (1.0 - u) + x[l] * u;
                (p, [1.0 - s, s, -(1.0 - u), -u], q)
            }
        };
        // normal: la de la cara (VF) o la del producto de aristas (EE), orientada por el lado
        let n = match pr.kind {
            ContactKind::VertexFace => (x[k] - x[j]).cross(&(x[l] - x[j])),
            ContactKind::EdgeEdge => (x[j] - x[i]).cross(&(x[l] - x[k])),
        };
        let nn = n.norm();
        if nn < 1e-300 {
            return None;
        }
        let n = n / nn * pr.side;
        let d = (pt - q).dot(&n);
        Some((d, n, w))
    }

    fn eval(&self, x: &[V3], cur: &[f64], t: f64, pairs: &[CPair], hess: bool, mu: f64) -> Eval {
        let sim = self.sim;
        let mut e = 0.0;
        let mut g = vec![V3::zeros(); x.len()];
        let mut parts = [0.0; 5];
        let mut sky = self.sky.borrow_mut();
        if hess {
            sky.zero();
        }
        for &(a, b, lp, lf) in &sim.edges {
            let lr = self.rest(t, lp, lf);
            let d = x[b] - x[a];
            let l = d.norm();
            if l < 1e-300 {
                continue;
            }
            let k = self.p.kb / lp.max(1e-6);
            let n = d / l;
            e += 0.5 * k * (l - lr) * (l - lr);
            parts[0] += 0.5 * k * (l - lr) * (l - lr);
            let f = k * (l - lr);
            g[a] -= n * f;
            g[b] += n * f;
            if hess {
                let nnt = n * n.transpose();
                let geo = (k * (l - lr) / l).max(0.0);
                let m = nnt * k + (Matrix3::identity() - nnt) * geo;
                sky.add(a, a, &m);
                sky.add(b, b, &m);
                sky.add(b, a, &(-m));
            }
        }
        if self.p.ka > 0.0 {
            // membrana: área de cada triángulo (impide el colapso de triángulos alargados)
            for (ti, tr) in sim.tris.iter().enumerate() {
                let (ap, af) = self.area[ti];
                let a0 = ap + t.max(0.0).powf(self.p.pl) * (af - ap);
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
                parts[1] += 0.5 * k * (a - a0) * (a - a0);
                let ga = [n.cross(&(xk - xj)) * 0.5, n.cross(&(xi - xk)) * 0.5, n.cross(&(xj - xi)) * 0.5];
                let f = k * (a - a0);
                for q in 0..3 {
                    g[tr[q]] += ga[q] * f;
                }
                if hess {
                    for p in 0..3 {
                        for q in 0..=p {
                            let m = ga[p] * ga[q].transpose() * k;
                            sky.add(tr[p], tr[q], &m);
                        }
                    }
                }
            }
        }
        let mut th = cur.to_vec();
        for (hi, h) in sim.hinges.iter().enumerate() {
            let Some((t0, gr)) = dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) else { continue };
            let tt = unwrap(t0, cur[hi]);
            th[hi] = tt;
            let w = self.kh(hi, h);
            let r = tt - self.target(h, t);
            e += 0.5 * w * r * r;
            parts[if matches!(h.kind, HKind::Crease(_)) { 2 } else { 3 }] += 0.5 * w * r * r;
            let ids = [h.c, h.d, h.a, h.b];
            for q in 0..4 {
                g[ids[q]] += gr[q] * (w * r);
            }
            if hess {
                for p in 0..4 {
                    for q in 0..=p {
                        let m = gr[p] * gr[q].transpose() * w;
                        if ids[p] == ids[q] {
                            sky.add(ids[p], ids[p], &m);
                        } else {
                            sky.add(ids[p], ids[q], &m);
                        }
                    }
                }
            }
        }
        if self.p.kcon > 0.0 {
            let h0 = self.p.gap * sim.tau;
            for pr in pairs {
                let Some((d, n, w)) = self.contact_term(pr, x) else { continue };
                if d >= h0 {
                    continue;
                }
                // cede: si ya lo atraviesa más de `yield_tau` grosores, el par deja de empujar
                if d < -self.p.yield_tau * sim.tau {
                    continue;
                }
                let k = self.p.kcon;
                let r = d - h0;
                e += 0.5 * k * r * r;
                parts[4] += 0.5 * k * r * r;
                for q in 0..4 {
                    g[pr.nodes[q]] += n * (k * r * w[q]);
                }
                if hess {
                    // aproximación diagonal por nodo (el par acopla nodos lejanos fuera del perfil)
                    for q in 0..4 {
                        let m = n * n.transpose() * (k * w[q] * w[q]);
                        sky.add(pr.nodes[q], pr.nodes[q], &m);
                    }
                }
            }
        }
        if hess {
            sky.add_marquardt(mu, 1e-9);
        }
        Eval { e, parts, g, th }
    }

    /// Relaja a la configuración de equilibrio con objetivo `t`, desde `x`. Devuelve
    /// (iteraciones, |g|∞ final). Si `rec` está, guarda cada iterado aceptado.
    ///
    /// Gauss-Newton con amortiguamiento de Marquardt PEQUEÑO y fijo + búsqueda lineal con
    /// retroceso (Armijo). Newton MODIFICADO: el factor se reutiliza `refac` pasos.
    fn relax(&self, x: &mut Vec<V3>, cur: &mut Vec<f64>, t: f64, pairs: &[CPair], mut rec: Option<&mut Vec<Vec<V3>>>) -> (usize, f64) {
        let mut mu = self.p.mu;
        let mut it = 0;
        let mut ev = self.eval(x, cur, t, pairs, false, 0.0);
        let mut gmax = ev.g.iter().map(|v| v.norm()).fold(0.0, f64::max);
        let refac = self.p.refac.max(1);
        let mut age = usize::MAX;
        let mut fails = 0;
        while it < self.p.iters && gmax > self.p.gtol && fails < 8 {
            if age >= refac {
                let _ = self.eval(x, cur, t, pairs, true, mu);
                if !self.sky.borrow_mut().factor() {
                    mu = (mu * 10.0).max(1e-12);
                    fails += 1;
                    continue;
                }
                age = 0;
            }
            it += 1;
            let neg: Vec<V3> = ev.g.iter().map(|v| -v).collect();
            let mut dx = self.sky.borrow().solve(&neg);
            let mx = dx.iter().map(|v| v.norm()).fold(0.0, f64::max);
            let gd: f64 = dx.iter().zip(&ev.g).map(|(a, b)| a.dot(b)).sum();
            if !mx.is_finite() || !(gd < 0.0) {
                if age > 0 {
                    age = usize::MAX;
                } else {
                    mu *= 10.0;
                    age = usize::MAX;
                    fails += 1;
                }
                continue;
            }
            let mut sc = 1.0;
            if mx > self.p.stepcap {
                sc = self.p.stepcap / mx;
            }
            let mut alpha = sc;
            let mut accepted = false;
            for _ in 0..24 {
                let xn: Vec<V3> = x.iter().zip(&dx).map(|(a, b)| a + b * alpha).collect();
                let en = self.eval(&xn, cur, t, pairs, false, 0.0);
                if en.e <= ev.e + 1e-4 * alpha * gd {
                    *x = xn;
                    *cur = en.th.clone();
                    ev = en;
                    accepted = true;
                    break;
                }
                alpha *= 0.5;
            }
            gmax = ev.g.iter().map(|v| v.norm()).fold(0.0, f64::max);
            if accepted {
                age += 1;
                fails = 0;
                if let Some(r) = rec.as_deref_mut() {
                    r.push(x.clone());
                }
            } else if age > 0 {
                age = usize::MAX;
            } else {
                // ni con el factor fresco baja: más amortiguamiento
                mu *= 10.0;
                age = usize::MAX;
                fails += 1;
            }
        }
        (it, gmax)
    }
}

// ------------------------------------------------------------------ contacto: pares con lado conocido

fn detect_pairs(sim: &Sim, x: &[V3], r: f64, known: &mut HashMap<(bool, [usize; 4]), f64>) -> Vec<CPair> {
    let xp = p3(x);
    active_contacts(&sim.cm, &xp, r)
        .into_iter()
        .filter_map(|c| {
            let key = (c.kind == ContactKind::VertexFace, c.nodes);
            let side = match known.get(&key) {
                Some(&s) => s,
                None => {
                    let pr = CPair { kind: c.kind, nodes: c.nodes, side: 1.0 };
                    // par pellizcado (casi a distancia 0 al verlo por primera vez): lado DESCONOCIDO, no empuja
                    let d = Model::dummy_side(&pr, x)?;
                    let m = if d.abs() < 0.25 * sim.tau { 0.0 } else { d.signum() };
                    known.insert(key, m);
                    m
                }
            };
            if side == 0.0 {
                return None;
            }
            Some(CPair { kind: c.kind, nodes: c.nodes, side })
        })
        .collect()
}

impl<'a> Model<'a> {
    /// Lado del par visto en `x` (signo de la distancia con la normal sin orientar).
    fn dummy_side(pr: &CPair, x: &[V3]) -> Option<f64> {
        let [i, j, k, l] = pr.nodes;
        let (pt, q, n) = match pr.kind {
            ContactKind::VertexFace => {
                let bc = closest_barycentric(&Point3::from(x[i]), &Point3::from(x[j]), &Point3::from(x[k]), &Point3::from(x[l]));
                (x[i], x[j] * bc[0] + x[k] * bc[1] + x[l] * bc[2], (x[k] - x[j]).cross(&(x[l] - x[j])))
            }
            ContactKind::EdgeEdge => {
                let (s, u) = closest_segment_params(&Point3::from(x[i]), &Point3::from(x[j]), &Point3::from(x[k]), &Point3::from(x[l]));
                (x[i] * (1.0 - s) + x[j] * s, x[k] * (1.0 - u) + x[l] * u, (x[j] - x[i]).cross(&(x[l] - x[k])))
            }
        };
        let nn = n.norm();
        if nn < 1e-300 {
            None
        } else {
            Some((pt - q).dot(&n) / nn)
        }
    }
}

// ------------------------------------------------------------------ pista

#[derive(Clone)]
struct Frame {
    t: f64,
    x: Vec<V3>,
    /// Fotograma intermedio de un salto (iterado de la relajación, no un equilibrio).
    snap: bool,
}

#[derive(Default, Debug)]
struct BuildStats {
    solves: usize,
    iters: usize,
    retries: usize,
    snaps: Vec<(f64, f64, usize)>, // (t, salto en D, fotogramas intermedios)
    unconverged: usize,
    gmax_worst: f64,
    secs: f64,
}

/// Recorre t de `t0` a `t1` (cualquier sentido) desde `start` en equilibrio con t0.
fn build_track(m: &Model, start: Vec<V3>, cur0: Vec<f64>, t0: f64, t1: f64, contact: bool, log: &mut String) -> (Vec<Frame>, BuildStats) {
    let tm = Instant::now();
    let p = &m.p;
    let sim = m.sim;
    let mut st = BuildStats::default();
    let mut frames = vec![Frame { t: t0, x: start.clone(), snap: false }];
    let mut x = start;
    let mut cur = cur0;
    let dir = if t1 >= t0 { 1.0 } else { -1.0 };
    let mut dt = p.dt0;
    let mut t = t0;
    let mut known: HashMap<(bool, [usize; 4]), f64> = HashMap::new();
    let rdet = (p.gap + 4.0) * sim.tau;
    let mut pairs: Vec<CPair> = if contact { detect_pairs(sim, &x, rdet, &mut known) } else { Vec::new() };
    let verbose = std::env::var("VERB").is_ok();
    while (t1 - t) * dir > 1e-12 {
        let tn = if ((t1 - t) * dir) <= dt + 1e-12 { t1 } else { t + dir * dt };
        let mut xn = x.clone();
        let mut cn = cur.clone();
        let (it, gm) = m.relax(&mut xn, &mut cn, tn, &pairs, None);
        st.solves += 1;
        st.iters += it;
        let disp = xn.iter().zip(&x).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max);
        if disp > p.dmax && dt > p.dtmin * 1.0001 {
            dt *= 0.5;
            st.retries += 1;
            continue;
        }
        if gm > 1e-6 {
            st.unconverged += 1;
        }
        st.gmax_worst = st.gmax_worst.max(gm);
        if disp > p.dmax {
            // SALTO: el equilibrio no es continuo en t. Se rehace guardando los iterados y se
            // insertan como fotogramas intermedios (camino de relajación, continuo).
            let mut rec = Vec::new();
            let mut xr = x.clone();
            let mut cr = cur.clone();
            let (_it2, _) = m.relax(&mut xr, &mut cr, tn, &pairs, Some(&mut rec));
            let mut last = x.clone();
            let mut added = 0;
            for r in rec {
                let d = r.iter().zip(&last).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max);
                if d >= 0.5 * p.dmax {
                    frames.push(Frame { t: tn, x: r.clone(), snap: true });
                    last = r;
                    added += 1;
                }
            }
            st.snaps.push((tn, disp, added));
            if verbose {
                log.push_str(&format!("     salto en t={tn:.5}: {:.3}%·D, {added} intermedios\n", 100.0 * disp));
            }
        }
        x = xn;
        cur = cn;
        t = tn;
        frames.push(Frame { t, x: x.clone(), snap: false });
        if contact {
            pairs = detect_pairs(sim, &x, rdet, &mut known);
        }
        if disp < 0.35 * p.dmax {
            dt = (dt * 2.0).min(p.dt0);
        }
        if verbose && frames.len() % 20 == 0 {
            log.push_str(&format!("     t={t:.4} fotogramas {} disp {:.3}%·D it {it} g {gm:.1e}\n", frames.len(), 100.0 * disp));
        }
    }
    {
        let ev = m.eval(&x, &cur, t, &pairs, false, 0.0);
        let gm = ev.g.iter().map(|v| v.norm()).fold(0.0, f64::max);
        let mut bins = [0usize; 4];
        for (hi, h) in sim.hinges.iter().enumerate() {
            if let HKind::Crease(_) = h.kind {
                let a = (ev.th[hi] - m.target(h, t)).abs().to_degrees();
                bins[if a < 10.0 { 0 } else if a < 90.0 { 1 } else if a < 170.0 { 2 } else { 3 }] += 1;
            }
        }
        log.push_str(&format!("     final t={t:.3}: energía barras {:.3e} área {:.3e} pliegues {:.3e} caras {:.3e} contacto {:.3e}; |g| {gm:.1e}; bisagras de pliegue por |θ-θ*|: <10° {} 10-90° {} 90-170° {} >170° {}
", ev.parts[0], ev.parts[1], ev.parts[2], ev.parts[3], ev.parts[4], bins[0], bins[1], bins[2], bins[3]));
    }
    st.secs = tm.elapsed().as_secs_f64();
    (frames, st)
}

// ------------------------------------------------------------------ medidas

fn strains_of(sim: &Sim, x: &[V3], min_len: f64) -> (f64, f64, usize) {
    let mut v: Vec<(f64, usize)> = sim
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.2 >= min_len)
        .map(|(i, &(a, b, lp, _))| (((x[a] - x[b]).norm() - lp).abs() / lp, i))
        .collect();
    if v.is_empty() {
        return (0.0, 0.0, 0);
    }
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let p99 = v[((v.len() as f64 * 0.99) as usize).min(v.len() - 1)].0;
    let l = v.last().unwrap();
    (l.0, p99, l.1)
}

fn rms_aligned(x: &[V3], y: &[V3]) -> f64 {
    let n = x.len() as f64;
    let cx = x.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let cy = y.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let mut hm = Matrix3::zeros();
    for (p, q) in x.iter().zip(y) {
        hm += (p - cx) * (q - cy).transpose();
    }
    let svd = hm.svd(true, true);
    let (u, vt) = (svd.u.unwrap(), svd.v_t.unwrap());
    let mut d = Matrix3::identity();
    if (vt.transpose() * u.transpose()).determinant() < 0.0 {
        d[(2, 2)] = -1.0;
    }
    let r = vt.transpose() * d * u.transpose();
    let s: f64 = x.iter().zip(y).map(|(p, q)| (r * (p - cx) - (q - cy)).norm_squared()).sum();
    (s / n).sqrt()
}

/// `src` movido rígidamente (Kabsch, sin reflexión) para ajustarse a `dst`.
fn align_to(src: &[V3], dst: &[V3]) -> Vec<V3> {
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
    src.iter().map(|p| r * (p - cs) + cd).collect()
}

fn signs_ok(sim: &Sim, x: &[V3]) -> (usize, usize) {
    let mut ok: HashMap<usize, bool> = HashMap::new();
    for h in &sim.hinges {
        if let HKind::Crease(c) = h.kind {
            let th = dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]).map(|v| v.0).unwrap_or(0.0);
            let good = th * h.theta_fig > 0.0 && th.abs() > std::f64::consts::FRAC_PI_2;
            let e = ok.entry(c).or_insert(true);
            *e = *e && good;
        }
    }
    (ok.values().filter(|&&b| b).count(), ok.len())
}

#[derive(Default)]
struct TrackReport {
    frames: usize,
    snap_frames: usize,
    rms_end_fig: f64,
    rms_start_flat: f64,
    signs: (usize, usize),
    open0: (usize, usize, f64),
    disp_max: f64,
    disp_max_t: f64,
    disp_p99: f64,
    strain_max: f64,
    strain_max_t: f64,
    strain_max_where: Point2<f64>,
    strain_p99_max: f64,
    strain_p99_med: f64,
    strain_p99_max_t: f64,
    pen_peak: usize,
    pen_peak_t: f64,
    pen_integral: f64,
    pen_frames: usize,
    pen_first: Option<f64>,
    pen_last: Option<f64>,
    pen_end: usize,
    face_hits: BTreeMap<usize, usize>,
    pen_per_frame: Vec<Vec<usize>>,
    measure_s: f64,
}

/// Mide una pista ORDENADA de t = 0 a t = 1.
fn measure(ctx: &Ctx, sim: &Sim, fr: &[Frame]) -> TrackReport {
    let tm = Instant::now();
    let mut r = TrackReport::default();
    r.frames = fr.len();
    r.snap_frames = fr.iter().filter(|f| f.snap).count();
    let flat: Vec<V3> = sim.paper.iter().map(|p| V3::new(p.x, p.y, 0.0)).collect();
    r.rms_start_flat = rms_aligned(&fr[0].x, &flat);
    r.rms_end_fig = rms_aligned(&fr[fr.len() - 1].x, &sim.fig);
    r.signs = signs_ok(sim, &fr[fr.len() - 1].x);
    {
        let x0 = &fr[0].x;
        let mut per: HashMap<usize, f64> = HashMap::new();
        for h in &sim.hinges {
            if let HKind::Crease(c) = h.kind {
                let th = dihedral(&x0[h.c], &x0[h.d], &x0[h.a], &x0[h.b]).map(|v| v.0.abs()).unwrap_or(9.0);
                let e = per.entry(c).or_insert(0.0);
                *e = e.max(th);
            }
        }
        r.open0 = (per.values().filter(|&&v| v < 10f64.to_radians()).count(), per.len(), per.values().cloned().fold(0.0, f64::max));
    }
    let mut dmaxes = Vec::new();
    for k in 1..fr.len() {
        let d = fr[k].x.iter().zip(&fr[k - 1].x).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max);
        dmaxes.push(d);
        if d > r.disp_max {
            r.disp_max = d;
            r.disp_max_t = fr[k].t;
        }
    }
    let mut s = dmaxes.clone();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    r.disp_p99 = if s.is_empty() { 0.0 } else { s[((s.len() as f64 * 0.99) as usize).min(s.len() - 1)] };
    let mut p99s = Vec::new();
    let minl = 1e-3;
    let _ = ctx;
    for (k, f) in fr.iter().enumerate() {
        let (mx, p99, ei) = strains_of(sim, &f.x, minl);
        p99s.push(p99);
        // en vuelo: se excluye t = 1 (la figura trae su propio estirado)
        let in_flight = k + 1 < fr.len();
        if in_flight && mx > r.strain_max {
            r.strain_max = mx;
            r.strain_max_t = f.t;
            let e = sim.edges[ei];
            r.strain_max_where = Point2::from((sim.paper[e.0].coords + sim.paper[e.1].coords) * 0.5);
        }
        if in_flight && p99 > r.strain_p99_max {
            r.strain_p99_max = p99;
            r.strain_p99_max_t = f.t;
        }
        let pp = pen_pairs(&sim.tris, &p3(&f.x));
        let n = pp.len();
        let mut tl: Vec<usize> = pp.iter().flat_map(|&(a, b)| [a, b]).collect();
        tl.sort_unstable();
        tl.dedup();
        for &ti in &tl {
            *r.face_hits.entry(sim.tri_face[ti]).or_default() += 1;
        }
        r.pen_per_frame.push(tl);
        if n > 0 {
            r.pen_frames += 1;
            if r.pen_first.is_none() {
                r.pen_first = Some(f.t);
            }
            r.pen_last = Some(f.t);
        }
        if n > r.pen_peak {
            r.pen_peak = n;
            r.pen_peak_t = f.t;
        }
        if k > 0 {
            r.pen_integral += n as f64 * (f.t - fr[k - 1].t).abs();
        }
        if k + 1 == fr.len() {
            r.pen_end = n;
        }
    }
    let mut q = p99s[..p99s.len().saturating_sub(1)].to_vec();
    q.sort_by(|a, b| a.partial_cmp(b).unwrap());
    r.strain_p99_med = if q.is_empty() { 0.0 } else { q[q.len() / 2] };
    r.measure_s = tm.elapsed().as_secs_f64();
    r
}

fn report_line(name: &str, cand: &str, st: &BuildStats, r: &TrackReport, sim: &Sim, ctx: &Ctx) -> String {
    let bytes = r.frames * sim.paper.len() * 12;
    let mut top: Vec<(usize, usize)> = r.face_hits.iter().map(|(&f, &c)| (c, f)).collect();
    top.sort_by(|a, b| b.cmp(a));
    let zones: Vec<String> = top
        .iter()
        .take(6)
        .map(|&(c, f)| {
            let vs = &ctx.cpc.faces[f].vertices;
            let cxy = vs.iter().fold(Point2::origin().coords, |a, &v| a + ctx.cpc.vertices[v].position.coords) / vs.len() as f64;
            format!("cara {f} ({:.2};{:.2}) x{c}", cxy.x / ctx.d, cxy.y / ctx.d)
        })
        .collect();
    let snaps: Vec<String> = st.snaps.iter().take(8).map(|s| format!("t={:.4}:{:.2}%", s.0, 100.0 * s.1)).collect();
    format!(
        "   RESULTADO {name} [{cand}]: fotogramas {} (saltos: {} con {} intermedios {:?}); RMS final a la figura {:.3}%·D, inicial al plano {:.3}%·D; signos {}/{}; pliegues abiertos (<10°) en t=0 {}/{} (peor {:.0}°); desplazamiento máx {:.3}%·D (t={:.3}) p99 {:.3}%·D; estirado en vuelo máx {:.2}% (t={:.3}, papel ({:.2};{:.2})) p99 máx {:.2}% (t={:.3}) mediana de p99 {:.2}%; TRASPASO pico {} pares (t={:.3}), integral {:.1} pares·t, {:.1}% de fotogramas, primer t {:?}, último t {:?}, en t=1 {} pares; zonas {:?}; construir {:.2} s ({} resoluciones, {} iteraciones LM, {} reintentos, {} sin converger, |g| peor {:.1e}); medir {:.2} s; pista {} KB (f32)\n",
        r.frames,
        st.snaps.len(),
        r.snap_frames,
        snaps,
        100.0 * r.rms_end_fig,
        100.0 * r.rms_start_flat,
        r.signs.0,
        r.signs.1,
        r.open0.0,
        r.open0.1,
        r.open0.2.to_degrees(),
        100.0 * r.disp_max,
        r.disp_max_t,
        100.0 * r.disp_p99,
        100.0 * r.strain_max,
        r.strain_max_t,
        r.strain_max_where.x,
        r.strain_max_where.y,
        100.0 * r.strain_p99_max,
        r.strain_p99_max_t,
        100.0 * r.strain_p99_med,
        r.pen_peak,
        r.pen_peak_t,
        r.pen_integral,
        100.0 * r.pen_frames as f64 / r.frames as f64,
        r.pen_first.map(|v| (v * 1e3).round() / 1e3),
        r.pen_last.map(|v| (v * 1e3).round() / 1e3),
        r.pen_end,
        zones,
        st.secs,
        st.solves,
        st.iters,
        st.retries,
        st.unconverged,
        st.gmax_worst,
        r.measure_s,
        bytes / 1024
    )
}

// ------------------------------------------------------------------ dibujos

/// Tira: por fotograma, vista isométrica arriba y vista superior abajo; traspaso en rojo.
fn draw_strip(path: &str, sim: &Sim, fr: &[Frame], ts: &[f64], rep: &TrackReport) {
    let mut iso = Vec::new();
    let mut top = Vec::new();
    for &tq in ts {
        // fotograma de equilibrio más cercano a tq
        let k = (0..fr.len())
            .filter(|&k| !fr[k].snap)
            .min_by(|&a, &b| (fr[a].t - tq).abs().partial_cmp(&(fr[b].t - tq).abs()).unwrap())
            .unwrap();
        let x = &fr[k].x;
        let hl = &rep.pen_per_frame[k];
        for view in 0..2 {
            let pr = |p: &V3| {
                if view == 0 {
                    Point2::new(p.x - 0.5 * p.y, 0.35 * p.y + 0.8 * p.z + 0.2 * p.x)
                } else {
                    Point2::new(p.x, p.y)
                }
            };
            let depth = |p: &V3| if view == 0 { p.x + p.y - p.z } else { -p.z };
            let mut order: Vec<usize> = (0..sim.tris.len()).collect();
            let dz: Vec<f64> = sim.tris.iter().map(|t| t.iter().map(|&v| depth(&x[v])).sum::<f64>()).collect();
            order.sort_by(|a, b| dz[*b].partial_cmp(&dz[*a]).unwrap());
            let mut pan = Panel { fills: Vec::new(), segs: Vec::new() };
            for &ti in &order {
                let t = sim.tris[ti];
                let n = (x[t[1]] - x[t[0]]).cross(&(x[t[2]] - x[t[0]]));
                let shade = if n.norm() > 0.0 { 0.5 + 0.5 * n.normalize().z.abs() } else { 0.5 };
                let col = if hl.binary_search(&ti).is_ok() {
                    [230, 30, 30, 255]
                } else if n.z >= 0.0 {
                    [(120.0 * shade) as u8 + 60, (160.0 * shade) as u8 + 60, 255, 235]
                } else {
                    [255, (200.0 * shade) as u8 + 40, (120.0 * shade) as u8, 235]
                };
                pan.fills.push((t.iter().map(|&v| pr(&x[v])).collect(), col));
                for e in 0..3 {
                    pan.segs.push((pr(&x[t[e]]), pr(&x[t[(e + 1) % 3]]), [50, 50, 50, 50], 0.4));
                }
            }
            if view == 0 {
                iso.push(pan);
            } else {
                top.push(pan);
            }
        }
    }
    let cols = ts.len();
    iso.extend(top);
    draw_panels(path, &iso, cols, 360);
}

// ------------------------------------------------------------------ candidatos

fn describe(name: &str, ctx: &Ctx, sim: &Sim, model_ms: f64) -> String {
    let fig_pen = penetrations(&sim.tris, &p3(&sim.fig));
    // calidad: altura mínima de cada triángulo (en papel y en la figura), en unidades de D
    let hmin = |x: &dyn Fn(usize) -> V3, t: &[usize; 3]| {
        let mut h = f64::MAX;
        for e in 0..3 {
            let (a, b, c) = (x(t[e]), x(t[(e + 1) % 3]), x(t[(e + 2) % 3]));
            let l = (b - a).norm();
            if l > 0.0 {
                h = h.min((b - a).cross(&(c - a)).norm() / l);
            }
        }
        h
    };
    let pap = |i: usize| V3::new(sim.paper[i].x, sim.paper[i].y, 0.0);
    let fg = |i: usize| sim.fig[i];
    let hp: Vec<f64> = sim.tris.iter().map(|t| hmin(&pap, t)).collect();
    let hf: Vec<f64> = sim.tris.iter().map(|t| hmin(&fg, t)).collect();
    let cnt = |v: &[f64], th: f64| v.iter().filter(|&&h| h < th).count();
    let qual = format!("   calidad: altura mín en papel {:.1e}·D (< 1e-4: {}, < 1e-3: {}), en la figura {:.1e}·D (< 1e-4: {}, < 1e-3: {})
", hp.iter().cloned().fold(f64::MAX, f64::min), cnt(&hp, 1e-4), cnt(&hp, 1e-3), hf.iter().cloned().fold(f64::MAX, f64::min), cnt(&hf, 1e-4), cnt(&hf, 1e-3));
    let (smax, sp99, _) = strains_of(sim, &sim.fig, 1e-3);
    let creases = sim.hinges.iter().filter(|h| matches!(h.kind, HKind::Crease(_))).count();
    let flat_max = sim.hinges.iter().filter(|h| h.kind == HKind::Flat).map(|h| h.theta_fig.abs()).fold(0.0, f64::max);
    format!(
        "== {name}: malla {} nodos / {} tri / {} aristas; bisagras pliegue {creases}, cara {} (|θ_fig| cara máx {:.3}); signo corregido {}; triángulos degenerados en la figura {}; MÖLLER EN LA FIGURA (malla fina) {fig_pen} pares; estirado de la figura máx {:.2}% p99 {:.2}%; grosor {:.2e}·D; figura {:.0} ms, malla+modelo {:.0} ms\n",
        sim.paper.len(),
        sim.tris.len(),
        sim.edges.len(),
        sim.hinges.len() - creases,
        flat_max,
        sim.sign_fixed,
        sim.degenerate_fig,
        100.0 * smax,
        100.0 * sp99,
        sim.tau,
        ctx.figure_ms,
        model_ms
    ) + &qual
}

fn cur_of(sim: &Sim, x: &[V3], seed: impl Fn(&Hinge) -> f64) -> Vec<f64> {
    sim.hinges
        .iter()
        .map(|h| match dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) {
            Some((t, _)) => unwrap(t, seed(h)),
            None => seed(h),
        })
        .collect()
}

#[test]
#[ignore = "spike F4-T1d: barra hasta el final"]
fn spike_barra() {
    std::fs::create_dir_all(OUT).ok();
    let p = Params::from_env();
    let cands = std::env::var("CAND").unwrap_or("A,B".into());
    let tag = std::env::var("TAG").unwrap_or_default();
    println!("parámetros {p:?}");
    for (name, cp) in cases() {
        let Some(ctx) = prepare(&name, &cp) else { continue };
        let tb = Instant::now();
        let sim = build_sim(&ctx);
        let model = Model::new(&sim, p.clone());
        let model_ms = tb.elapsed().as_secs_f64() * 1e3;
        print!("{}", describe(&name, &ctx, &sim, model_ms));
        println!("   perfil Cholesky {} entradas ({} dof)", model.sky.borrow().profile(), 3 * sim.paper.len());
        let flat: Vec<V3> = sim.paper.iter().map(|q| V3::new(q.x, q.y, 0.0)).collect();
        for cand in cands.split(',') {
            let mut log = String::new();
            let contact = cand.ends_with('c');
            let (frames, st) = match cand.trim_end_matches('c') {
                "A" => {
                    let cur = vec![0.0; sim.hinges.len()];
                    build_track(&model, flat.clone(), cur, 0.0, 1.0, contact, &mut log)
                }
                "B" => {
                    let cur = cur_of(&sim, &sim.fig, |h| h.theta_fig);
                    let (mut fr, st) = build_track(&model, sim.fig.clone(), cur, 1.0, 0.0, contact, &mut log);
                    fr.reverse();
                    let amp = env_f("PERTURB", 0.0);
                    if amp > 0.0 {
                        // ¿mínimo o silla? perturbación pseudoaleatoria del estado final (t=0) y relajación larga
                        let mut seed: u64 = 0x9E3779B97F4A7C15;
                        let mut rnd = || {
                            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                            ((seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
                        };
                        let mut xp: Vec<V3> = fr[0].x.iter().map(|v| v + V3::new(rnd(), rnd(), rnd()) * amp).collect();
                        let mut cp = cur_of(&sim, &xp, |_| 0.0);
                        let mut m2 = Model::new(&sim, p.clone());
                        m2.p.iters = env_u("PITERS", 2000);
                        let (it, gm) = m2.relax(&mut xp, &mut cp, 0.0, &[], None);
                        let (r0, r1) = (rms_aligned(&fr[0].x, &flat), rms_aligned(&xp, &flat));
                        let mut per: HashMap<usize, f64> = HashMap::new();
                        for h in &sim.hinges {
                            if let HKind::Crease(c) = h.kind {
                                let th = dihedral(&xp[h.c], &xp[h.d], &xp[h.a], &xp[h.b]).map(|v| v.0.abs()).unwrap_or(9.0);
                                let e = per.entry(c).or_insert(0.0);
                                *e = e.max(th);
                            }
                        }
                        let open = per.values().filter(|&&v| v < 10f64.to_radians()).count();
                        log.push_str(&format!("     PERTURBACIÓN {amp:.1e}·D: RMS al plano {:.3}%·D -> {:.3}%·D tras {it} iteraciones (|g| {gm:.1e}); pliegues abiertos {open}/{}
", 100.0 * r0, 100.0 * r1, per.len()));
                    }
                    (fr, st)
                }
                "C" => {
                    // B y, delante, un tramo de INTERPOLACIÓN LINEAL (no física) del plano al primer
                    // fotograma de B, con pasos de a lo sumo `dmax`. Se mide como cualquier tramo.
                    let cur = cur_of(&sim, &sim.fig, |h| h.theta_fig);
                    let (mut fr, st) = build_track(&model, sim.fig.clone(), cur, 1.0, 0.0, contact, &mut log);
                    fr.reverse();
                    let x0 = fr[0].x.clone();
                    let flat = align_to(&flat, &x0);
                    let span = x0.iter().zip(&flat).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max);
                    let n = (span / p.dmax).ceil().max(1.0) as usize;
                    let tl = env_f("TLERP", 0.2);
                    let mut out: Vec<Frame> = (0..n)
                        .map(|k| {
                            let s = k as f64 / n as f64;
                            Frame { t: tl * s, x: flat.iter().zip(&x0).map(|(a, b)| a + (b - a) * s).collect(), snap: false }
                        })
                        .collect();
                    for f in fr {
                        out.push(Frame { t: tl + (1.0 - tl) * f.t, ..f });
                    }
                    log.push_str(&format!("     C: tramo lineal plano -> B(0) de {n} fotogramas (salto total {:.2}%·D), t en [0, {tl}]\n", 100.0 * span));
                    (out, st)
                }
                "none" => continue,
                other => panic!("candidato desconocido {other}"),
            };
            print!("{log}");
            let rep = measure(&ctx, &sim, &frames);
            print!("{}", report_line(&name, cand, &st, &rep, &sim, &ctx));
            let ts = [0.0, 0.25, 0.5, 0.75, 0.9, 1.0];
            draw_strip(&format!("{OUT}\\{name}_{cand}{tag}_tira.png"), &sim, &frames, &ts, &rep);
            if std::env::var("SERIE").is_ok() {
                // serie por fotograma: t, desplazamiento, estirado p99, traspaso
                let mut s = String::from("k t snap disp%D strainmax% strainp99% pen hmin3D\n");
                for (k, f) in frames.iter().enumerate() {
                    let d = if k == 0 { 0.0 } else { f.x.iter().zip(&frames[k - 1].x).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max) };
                    let (mx, p99, _) = strains_of(&sim, &f.x, 1e-3);
                    let hm = sim.tris.iter().map(|t| { let mut h = f64::MAX; for e in 0..3 { let (a, b, c) = (f.x[t[e]], f.x[t[(e + 1) % 3]], f.x[t[(e + 2) % 3]]); let l = (b - a).norm(); if l > 0.0 { h = h.min((b - a).cross(&(c - a)).norm() / l); } } h }).fold(f64::MAX, f64::min);
                    s.push_str(&format!("{k} {:.5} {} {:.4} {:.3} {:.3} {} {:.2e}\n", f.t, f.snap as u8, 100.0 * d, 100.0 * mx, 100.0 * p99, rep.pen_per_frame[k].len(), hm));
                }
                std::fs::write(format!("{OUT}\\{name}_{cand}{tag}_serie.txt"), s).ok();
            }
        }
    }
}

#[test]
fn barra_gradiente_y_cholesky() {
    // gradiente del diedro por diferencias finitas
    let pts = [V3::new(0.4, 1.0, 0.3), V3::new(0.6, -1.0, -0.2), V3::new(0.0, 0.0, 0.0), V3::new(1.0, 0.1, 0.05)];
    let (th, g) = dihedral(&pts[0], &pts[1], &pts[2], &pts[3]).unwrap();
    for i in 0..4 {
        for k in 0..3 {
            let mut q = pts;
            q[i][k] += 1e-7;
            let (t2, _) = dihedral(&q[0], &q[1], &q[2], &q[3]).unwrap();
            assert!(((t2 - th) / 1e-7 - g[i][k]).abs() < 1e-4);
        }
    }
    // Cholesky en perfil frente a un sistema denso pequeño (cadena de 4 nodos)
    let adj = vec![vec![1], vec![0, 2], vec![1, 3], vec![2]];
    let mut sky = Skyline::new(4, &adj);
    let mut dense = nalgebra::DMatrix::<f64>::zeros(12, 12);
    let blocks = [(0usize, 1usize), (1, 2), (2, 3)];
    for (u, v) in blocks {
        let m = Matrix3::new(2.0, 0.3, 0.1, 0.3, 1.5, 0.2, 0.1, 0.2, 1.8);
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
    sky.add_diag(0.1);
    for i in 0..12 {
        dense[(i, i)] += 0.1;
    }
    assert!(sky.factor());
    let b: Vec<V3> = (0..4).map(|i| V3::new(i as f64, 1.0, -0.5 * i as f64)).collect();
    let x = sky.solve(&b);
    let bd = nalgebra::DVector::from_iterator(12, b.iter().flat_map(|v| [v.x, v.y, v.z]));
    let xd = dense.cholesky().unwrap().solve(&bd);
    for i in 0..4 {
        for k in 0..3 {
            assert!((x[i][k] - xd[3 * i + k]).abs() < 1e-10, "{} vs {}", x[i][k], xd[3 * i + k]);
        }
    }
}
