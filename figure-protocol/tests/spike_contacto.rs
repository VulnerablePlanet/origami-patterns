//! SPIKE F4-T1b del cambio `estado-plano-con-capas`: SOLVER DE CONTACTO con el lado conocido.
//!
//! Hipótesis: partiendo de la figura final certificada (todos los contactos conocidos, el lado
//! de cada par lo da el orden de capas), DESPLEGAR con un solver cuasiestático tipo PBD en la
//! malla fina —aristas casi inextensibles, bisagras con ángulo objetivo en rampa, flexión blanda
//! en las caras y contacto LOCAL por par con lado conocido— y reproducir la pista al revés. Cada
//! fotograma se valida con Möller y cada tramo con la CCD del motor; si un tramo no es `Safe` se
//! parte en dos (hasta un tope) y, si sigue sin serlo, la pista se PARA ahí (se reporta).
//!
//! Arnés de medición (`#[ignore]`), no código de producción. Reutiliza el arnés de
//! `spike_pasos.rs` (malla común, punto de papel canónico, Möller, dibujos).
#![allow(clippy::all)]

#[path = "spike_pasos.rs"]
#[allow(dead_code)]
pub(crate) mod pasos;

use engine::ccd::{
    active_contacts, closest_barycentric, closest_segment_params, first_time_of_impact, CcdParams,
    CcdResult, CollisionMesh, ContactKind,
};
use engine::cp::CreaseAssignment;
use nalgebra::{Point2, Point3, Vector3};
use pasos::*;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

const OUT: &str = r"C:\Users\sergi\AppData\Local\Temp\claude\f62c9a953e9d15cb\a824bb85-d622-4c5a-8251-0554ba1582c6\scratchpad\contacto";

fn env_f(k: &str, d: f64) -> f64 {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d)
}
fn env_u(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d)
}

// ------------------------------------------------------------------ malla y bisagras

#[derive(Clone, Copy, Debug, PartialEq)]
enum HKind {
    /// Arista sobre un pliegue M/V del patrón (índice del pliegue).
    Crease(usize),
    /// Arista interior de una cara (flexión).
    Flat,
}

#[derive(Clone, Debug)]
struct Hinge {
    /// Bridson: x3 = a, x4 = b (la arista), x1 = c (ala de T1, (a,b,c) antihorario en papel),
    /// x2 = d (ala de T2).
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    kind: HKind,
    theta_fig: f64,
    /// Ángulo continuo (desenrollado) de la última evaluación.
    cur: f64,
}

struct Sim {
    paper: Vec<Point2<f64>>,
    tris: Vec<[usize; 3]>,
    tri_face: Vec<usize>,
    node_faces: Vec<Vec<usize>>,
    edges: Vec<(usize, usize, f64, f64)>, // a, b, largo en papel, largo en la figura
    hinges: Vec<Hinge>,
    cm: CollisionMesh,
    fig: Vec<Point3<f64>>,
    nonmanifold: usize,
    failed_cells: usize,
}

fn cross2(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Ángulo diedro firmado (0 = plano) y su gradiente respecto de (x1, x2, x3, x4) de Bridson.
fn dihedral(x1: &Point3<f64>, x2: &Point3<f64>, x3: &Point3<f64>, x4: &Point3<f64>) -> Option<(f64, [Vector3<f64>; 4])> {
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
    let mut tris = m.tris.clone();
    for t in tris.iter_mut() {
        if cross2(m.paper[t[0]], m.paper[t[1]], m.paper[t[2]]) < 0.0 {
            t.swap(1, 2);
        }
    }
    // aristas -> (tri, opuesto, a->b antihorario en tri)
    let mut em: BTreeMap<(usize, usize), Vec<(usize, usize, bool)>> = BTreeMap::new();
    for (ti, t) in tris.iter().enumerate() {
        for e in 0..3 {
            let (a, b, o) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            em.entry((a.min(b), a.max(b))).or_default().push((ti, o, a < b));
        }
    }
    let fig = m.p0.clone();
    let mut edges = Vec::new();
    let mut hinges = Vec::new();
    for (&(a, b), l) in &em {
        edges.push((a, b, (m.paper[a] - m.paper[b]).norm(), (fig[a] - fig[b]).norm()));
        if l.len() != 2 {
            continue;
        }
        // T1: el que recorre a->b (con a<b) en sentido antihorario.
        let (t1, t2) = if l[0].2 { (l[0], l[1]) } else { (l[1], l[0]) };
        if t1.2 == t2.2 {
            continue; // orientación incoherente: no debería pasar
        }
        let (f1, f2) = (m.tri_face[t1.0], m.tri_face[t2.0]);
        let kind = if f1 == f2 {
            HKind::Flat
        } else {
            let c = ctx.topo.face_creases[f1]
                .iter()
                .copied()
                .find(|c| ctx.topo.face_creases[f2].contains(c));
            match c {
                Some(c) if ctx.cpc.creases[c].assignment.is_fold() => HKind::Crease(c),
                _ => HKind::Flat,
            }
        };
        let mut h = Hinge { a, b, c: t1.1, d: t2.1, kind, theta_fig: 0.0, cur: 0.0 };
        if let Some((th, _)) = dihedral(&fig[h.c], &fig[h.d], &fig[h.a], &fig[h.b]) {
            h.theta_fig = th;
            h.cur = th;
        }
        hinges.push(h);
    }
    let reference: Vec<Point3<f64>> = m.paper.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect();
    let cm = CollisionMesh::from_triangles(tris.clone(), &reference);
    Sim {
        paper: m.paper.clone(),
        tri_face: m.tri_face.clone(),
        node_faces: m.node_faces.clone(),
        tris,
        edges,
        hinges,
        cm,
        fig,
        nonmanifold: m.nonmanifold_edges,
        failed_cells: m.failed_cells,
    }
}

// ------------------------------------------------------------------ solver

#[derive(Clone, Debug)]
struct Params {
    iters: usize,
    k_len: f64,
    k_crease: f64,
    k_flat: f64,
    /// Separación de contacto en vuelo, en grosores (holgura). En s = 1 vale 1.
    slack: f64,
    /// Radio de detección de candidatos, en grosores, además de la separación.
    detect: f64,
    frames: usize,
    max_split: usize,
    settle: usize,
    gap_ccd: f64,
    lsweeps: usize,
    polish: usize,
    lenfig: bool,
    redetect: usize,
}

impl Params {
    fn from_env() -> Self {
        Params {
            iters: env_u("ITERS", 60),
            k_len: env_f("KLEN", 1.0),
            k_crease: env_f("KCREASE", 0.2),
            k_flat: env_f("KFLAT", 0.05),
            slack: env_f("SLACK", 1.0),
            detect: env_f("DETECT", 4.0),
            frames: env_u("FRAMES", 200),
            max_split: env_u("SPLIT", 5),
            settle: env_u("SETTLE", 40),
            gap_ccd: env_f("GAP", 0.25),
            lsweeps: env_u("LSWEEPS", 10),
            polish: env_u("POLISH", 40),
            lenfig: env_u("LENFIG", 1) == 1,
            redetect: env_u("REDETECT", 5),
        }
    }
}

#[derive(Clone, Copy)]
struct Pair {
    kind: ContactKind,
    nodes: [usize; 4],
    side: f64,
    floor: f64,
}

/// Distancia y dirección «buena» (lado conocido) de un par.
fn pair_geom(p: &Pair, x: &[Point3<f64>]) -> (f64, Vector3<f64>, [f64; 4]) {
    let [i, j, k, l] = p.nodes;
    match p.kind {
        ContactKind::VertexFace => {
            let bc = closest_barycentric(&x[i], &x[j], &x[k], &x[l]);
            let q = Point3::from(x[j].coords * bc[0] + x[k].coords * bc[1] + x[l].coords * bc[2]);
            let interior = bc.iter().all(|&w| w > 1e-6);
            let nrm = (x[k] - x[j]).cross(&(x[l] - x[j]));
            let u = x[i] - q;
            let (d, n) = if interior && nrm.norm() > 1e-300 {
                let nh = nrm.normalize() * p.side;
                (u.dot(&nh), nh)
            } else {
                let d = u.norm();
                if d > 1e-300 {
                    (d, u / d)
                } else {
                    (0.0, nrm.normalize() * p.side)
                }
            };
            (d, n, [1.0, -bc[0], -bc[1], -bc[2]])
        }
        ContactKind::EdgeEdge => {
            let (s, t) = closest_segment_params(&x[i], &x[j], &x[k], &x[l]);
            let pp = x[i] + (x[j] - x[i]) * s;
            let qq = x[k] + (x[l] - x[k]) * t;
            let cr = (x[j] - x[i]).cross(&(x[l] - x[k]));
            let interior = s > 1e-6 && s < 1.0 - 1e-6 && t > 1e-6 && t < 1.0 - 1e-6;
            let u = pp - qq;
            let (d, n) = if interior && cr.norm() > EE_SIN * (x[j] - x[i]).norm() * (x[l] - x[k]).norm() {
                let nh = cr.normalize() * p.side;
                (u.dot(&nh), nh)
            } else {
                let d = u.norm();
                if d > 1e-300 {
                    (d, u / d)
                } else {
                    (0.0, Vector3::z() * p.side)
                }
            };
            (d, n, [1.0 - s, s, -(1.0 - t), -t])
        }
    }
}

/// Seno mínimo entre dos aristas para fiarse de su normal común (si son casi paralelas, la
/// normal `d1×d2` es ruido y el lado no significa nada).
const EE_SIN: f64 = 0.05;

fn side_of(kind: ContactKind, nodes: [usize; 4], x: &[Point3<f64>]) -> f64 {
    let [i, j, k, l] = nodes;
    let v = match kind {
        ContactKind::VertexFace => (x[i] - x[j]).dot(&(x[k] - x[j]).cross(&(x[l] - x[j]))),
        ContactKind::EdgeEdge => {
            let (s, t) = closest_segment_params(&x[i], &x[j], &x[k], &x[l]);
            let pp = x[i] + (x[j] - x[i]) * s;
            let qq = x[k] + (x[l] - x[k]) * t;
            (pp - qq).dot(&(x[j] - x[i]).cross(&(x[l] - x[k])))
        }
    };
    if v >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

struct Solver<'a> {
    sim: &'a Sim,
    p: Params,
    thick: f64,
    /// Objetivo de ángulo por bisagra en función del avance s ∈ [0,1] (1 = figura).
    target: Box<dyn Fn(&Hinge, f64) -> (f64, f64) + 'a>,
    /// Suelo de separación de cada par, fijado la PRIMERA vez que se ve (no decae).
    floors: std::cell::RefCell<HashMap<(bool, [usize; 4]), f64>>,
}

impl<'a> Solver<'a> {
    fn project(&self, x: &mut [Point3<f64>], hinges: &mut [Hinge], s: f64, pairs0: &[Pair], h: f64) {
        let p = &self.p;
        let mut pairs: Vec<Pair> = pairs0.to_vec();
        let dbg = std::env::var("DBG").is_ok();
        let x_in: Vec<Point3<f64>> = if dbg { x.to_vec() } else { Vec::new() };
        let dmax = |x: &[Point3<f64>]| x.iter().zip(&x_in).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max);
        for it in 0..p.iters {
            if dbg && it < 6 {
                println!("      it {it}: desplazamiento {:.3e} pen {}", dmax(x), penetrations(&self.sim.tris, x));
            }
            if p.redetect > 0 && it > 0 && it % p.redetect == 0 {
                // nuevos pares con el lado del iterado actual; los ya conocidos CONSERVAN su lado
                let old: HashMap<(bool, [usize; 4]), Pair> =
                    pairs.iter().map(|q| ((q.kind == ContactKind::VertexFace, q.nodes), *q)).collect();
                pairs = self
                    .detect(x, h)
                    .into_iter()
                    .map(|q| old.get(&(q.kind == ContactKind::VertexFace, q.nodes)).copied().unwrap_or(q))
                    .collect();
            }
            // aristas
            for &(a, b, lp, lf) in &self.sim.edges {
                let rest = if self.p.lenfig { lp + (lf - lp) * s } else { lp };
                let d = x[b] - x[a];
                let l = d.norm();
                if l < 1e-300 {
                    continue;
                }
                let c = (l - rest) * 0.5 * p.k_len;
                let n = d / l;
                x[a] += n * c;
                x[b] -= n * c;
            }
            // bisagras
            for hg in hinges.iter_mut() {
                let Some((th, g)) = dihedral(&x[hg.c], &x[hg.d], &x[hg.a], &x[hg.b]) else { continue };
                let th = unwrap(th, hg.cur);
                hg.cur = th;
                let k = match hg.kind {
                    HKind::Crease(_) => p.k_crease,
                    HKind::Flat => p.k_flat,
                };
                let (lo, hi) = (self.target)(hg, s);
                let c = if th < lo { th - lo } else if th > hi { th - hi } else { continue };
                let c = c.clamp(-0.2, 0.2);
                let den: f64 = g.iter().map(|v| v.norm_squared()).sum();
                if den < 1e-300 {
                    continue;
                }
                let lam = -k * c / den;
                x[hg.c] += g[0] * lam;
                x[hg.d] += g[1] * lam;
                x[hg.a] += g[2] * lam;
                x[hg.b] += g[3] * lam;
            }
            self.contacts(x, &pairs, h);
            for _ in 1..p.lsweeps {
                self.lengths(x, s);
                self.contacts(x, &pairs, h);
            }
        }
        for _ in 0..p.polish {
            self.lengths(x, s);
            self.contacts(x, &pairs, h);
        }
        for _ in 0..4 {
            self.contacts(x, &pairs, h);
        }
    }

    fn lengths(&self, x: &mut [Point3<f64>], s: f64) {
        for &(a, b, lp, lf) in &self.sim.edges {
            let rest = if self.p.lenfig { lp + (lf - lp) * s } else { lp };
            let d = x[b] - x[a];
            let l = d.norm();
            if l < 1e-300 {
                continue;
            }
            let c = (l - rest) * 0.5 * self.p.k_len;
            let n = d / l;
            x[a] += n * c;
            x[b] -= n * c;
        }
    }

    fn contacts(&self, x: &mut [Point3<f64>], pairs: &[Pair], h: f64) {
        for pr in pairs {
            let want = h.min(pr.floor);
            let (d, n, w) = pair_geom(pr, x);
            if d >= want {
                continue;
            }
            let den: f64 = w.iter().map(|v| v * v).sum();
            let lam = (want - d) / den;
            for (k, &node) in pr.nodes.iter().enumerate() {
                x[node] += n * (lam * w[k]);
            }
        }
    }

    fn detect(&self, x: &[Point3<f64>], h: f64) -> Vec<Pair> {
        let r = h + self.p.detect * self.thick;
        active_contacts(&self.sim.cm, x, r)
            .into_iter()
            .map(|c| {
                let pr0 = Pair { kind: c.kind, nodes: c.nodes, side: side_of(c.kind, c.nodes, x), floor: f64::MAX };
                let (d, _, _) = pair_geom(&pr0, x);
                let fl = *self
                    .floors
                    .borrow_mut()
                    .entry((c.kind == ContactKind::VertexFace, c.nodes))
                    .or_insert((0.9 * d.abs()).min(h));
                Pair { floor: fl, ..pr0 }
            })
            .collect()
    }
}

/// Caras de cada lado de un par: VF = caras del vértice / cara del triángulo; EE = caras que
/// comparten cada arista.
fn pair_faces(sim: &Sim, kind: ContactKind, n: [usize; 4]) -> (Vec<usize>, Vec<usize>) {
    let inter = |a: usize, b: usize| -> Vec<usize> {
        sim.node_faces[a].iter().copied().filter(|f| sim.node_faces[b].contains(f)).collect()
    };
    match kind {
        ContactKind::VertexFace => {
            let tf: Vec<usize> = {
                let mut v = inter(n[1], n[2]);
                v.retain(|f| sim.node_faces[n[3]].contains(f));
                v
            };
            (sim.node_faces[n[0]].clone(), tf)
        }
        ContactKind::EdgeEdge => (inter(n[0], n[1]), inter(n[2], n[3])),
    }
}

/// Lado (+1: el lado A va ENCIMA en z de la figura) según el orden de capas de la figura.
/// `Err(1)` = órdenes contradictorios entre las caras de los dos lados; `Err(2)` = sin orden.
fn order_side(ctx: &Ctx, sim: &Sim, kind: ContactKind, n: [usize; 4]) -> Result<f64, usize> {
    let (fa, fb) = pair_faces(sim, kind, n);
    let mut got: Option<bool> = None;
    for &f in &fa {
        for &g in &fb {
            if f == g {
                continue;
            }
            let k = engine::flat_layers::math::pair_key(f as u32, g as u32);
            if let Some(&lo_above) = ctx.final_state.order.get(&k) {
                let a_above = if f < g { lo_above } else { !lo_above };
                match got {
                    None => got = Some(a_above),
                    Some(x) if x != a_above => return Err(1),
                    _ => {}
                }
            }
        }
    }
    got.map(|a| if a { 1.0 } else { -1.0 }).ok_or(2)
}

/// «Asentado» de la figura (v2): cada par que se TOCA (distancia < eps/2) se separa con el
/// lado que dice el ORDEN DE CAPAS: si las caras de los dos lados tienen un orden coherente, en
/// vertical (+z = encima); si un lado ENVUELVE al otro (orden contradictorio: tiene caras encima
/// y debajo del otro lado: un pliegue que abraza una capa que llega a su borde), se mete hacia
/// dentro de su papel (en horizontal) SOLO el lado envuelto; sin orden (a tope, lado a lado), los
/// dos hacia dentro. Desplazamiento por nodo y ronda acotado por `eps`.
fn relax_figure(ctx: &Ctx, sim: &Sim, x: &mut [Point3<f64>], eps: f64, rounds: usize) -> (usize, [usize; 4]) {
    let mut node_tris: Vec<Vec<usize>> = vec![Vec::new(); x.len()];
    for (ti, t) in sim.tris.iter().enumerate() {
        for &v in t {
            node_tris[v].push(ti);
        }
    }
    let mut moved = std::collections::BTreeSet::new();
    let mut cls = [0usize; 4]; // vertical, envuelto, a tope, ambos envuelven
    for round in 0..rounds {
        let touch = active_contacts(&sim.cm, x, 0.5 * eps);
        if touch.is_empty() {
            break;
        }
        let y = x.to_vec();
        let inset = |v: usize| -> Vector3<f64> {
            let ts = &node_tris[v];
            let c = ts.iter().fold(Vector3::zeros(), |a, &t| {
                a + (y[sim.tris[t][0]].coords + y[sim.tris[t][1]].coords + y[sim.tris[t][2]].coords) / 3.0
            }) / ts.len().max(1) as f64;
            let mut dir = c - y[v].coords;
            dir.z = 0.0;
            if dir.norm() > 1e-300 {
                dir.normalize()
            } else {
                Vector3::zeros()
            }
        };
        let mut acc: Vec<Vector3<f64>> = vec![Vector3::zeros(); x.len()];
        for t in &touch {
            let (fa, fb) = pair_faces(sim, t.kind, t.nodes);
            let (mut a_up, mut a_dn) = (false, false);
            let (mut b_up_rel, mut b_dn_rel) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
            for &f in &fa {
                for &g in &fb {
                    if f == g {
                        continue;
                    }
                    if let Some(&lo_above) = ctx.final_state.order.get(&engine::flat_layers::math::pair_key(f as u32, g as u32)) {
                        let f_above = if f < g { lo_above } else { !lo_above };
                        if f_above {
                            a_up = true;
                            b_dn_rel.insert(g);
                        } else {
                            a_dn = true;
                            b_up_rel.insert(g);
                        }
                    }
                }
            }
            let (na, nb): (Vec<usize>, Vec<usize>) = match t.kind {
                ContactKind::VertexFace => (vec![t.nodes[0]], t.nodes[1..].to_vec()),
                ContactKind::EdgeEdge => (t.nodes[..2].to_vec(), t.nodes[2..].to_vec()),
            };
            // nodos de un lado CERCA del otro lado (los que se tocan de verdad)
            let near = |ns: &[usize], other: &[usize]| -> Vec<usize> {
                ns.iter()
                    .copied()
                    .filter(|&v| other.iter().any(|&o| (y[v] - y[o]).norm() < 4.0 * eps) || ns.len() == 1)
                    .collect()
            };
            // ¿B envuelve a A? (A tiene caras encima Y debajo de B) — mirado desde A
            let a_wrapped_by_b = a_up && a_dn; // A queda encima de unas caras de B y debajo de otras
            if a_up != a_dn {
                cls[0] += 1;
                let s = if a_up { 1.0 } else { -1.0 } * env_f("RELAX_V", 1.0);
                for &v in &na {
                    acc[v] += Vector3::z() * (0.5 * s);
                }
                for &v in &nb {
                    acc[v] -= Vector3::z() * (0.5 * s);
                }
            } else if a_wrapped_by_b {
                // A está entre caras de B: A es el envuelto si sus caras son pocas (una capa)
                // y B tiene caras a los dos lados. Se mete A hacia dentro.
                let b_wraps = !b_up_rel.is_empty() && !b_dn_rel.is_empty();
                if b_wraps {
                    cls[1] += 1;
                    for v in near(&na, &nb) {
                        acc[v] += inset(v);
                    }
                } else {
                    cls[3] += 1;
                    for v in near(&nb, &na) {
                        acc[v] += inset(v);
                    }
                }
            } else {
                cls[2] += 1;
                for v in near(&na, &nb).into_iter().chain(near(&nb, &na)) {
                    acc[v] += inset(v);
                }
            }
        }
        let _ = round;
        for (v, a) in acc.iter().enumerate() {
            if a.norm() > 1e-300 {
                x[v] += a.normalize() * eps;
                moved.insert(v);
            }
        }
    }
    (moved.len(), cls)
}

/// Distancia mínima entre primitivas no adyacentes (de las que están a menos de `r`).
fn min_gap(sim: &Sim, x: &[Point3<f64>], r: f64) -> (f64, usize) {
    let cs = active_contacts(&sim.cm, x, r);
    let mut m = f64::MAX;
    for c in &cs {
        let [i, j, k, l] = c.nodes;
        let d = match c.kind {
            ContactKind::VertexFace => engine::ccd::point_triangle_gap(&x[i], &x[j], &x[k], &x[l]),
            ContactKind::EdgeEdge => engine::ccd::segment_segment_gap(&x[i], &x[j], &x[k], &x[l]),
        };
        m = m.min(d);
    }
    (m, cs.len())
}

/// Punto de partida: la figura, o la figura ASENTADA si `RELAX` > 0 (en grosores por ronda).
fn settled_start(ctx: &Ctx, sim: &Sim, log: &mut String) -> Vec<Point3<f64>> {
    let mut x = sim.fig.clone();
    let relax = env_f("RELAX", 0.0);
    if relax > 0.0 {
        let rounds = env_u("RELAX_ROUNDS", 4);
        let t0 = Instant::now();
        let (moved, cls) = relax_figure(ctx, sim, &mut x, relax * ctx.thickness, rounds);
        let rms = (x.iter().zip(&sim.fig).map(|(a, b)| (a - b).norm_squared()).sum::<f64>() / x.len() as f64).sqrt();
        let dmax = x.iter().zip(&sim.fig).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max);
        let (g, n) = min_gap(sim, &x, 0.5 * ctx.thickness);
        let touch = active_contacts(&sim.cm, &x, 1e-9 * ctx.d).len();
        let (smax, sp99) = strains(sim, &x, 1e-3 * ctx.d);
        log.push_str(&format!(
            "   ASENTADO ({relax}·grosor x {rounds} rondas): {moved} nodos movidos (pares: vertical {}, envuelto {}, a tope {}, ambiguo {}), máx {:.2} grosores; RMS a la figura {:.2e}·D; pares que se tocan {touch}; pares a < 0,5 grosor {n}, distancia mínima {:.3} grosores; Möller {} pares; estirado máx {:.2}% p99 {:.2}%; {:.0} ms\n",
            cls[0], cls[1], cls[2], cls[3],
            dmax / ctx.thickness,
            rms / ctx.d,
            g / ctx.thickness,
            penetrations(&sim.tris, &x),
            100.0 * smax,
            100.0 * sp99,
            t0.elapsed().as_secs_f64() * 1e3
        ));
    }
    x
}

// ------------------------------------------------------------------ medidas

fn strains(sim: &Sim, x: &[Point3<f64>], min_len: f64) -> (f64, f64) {
    let mut v: Vec<f64> = sim
        .edges
        .iter()
        .filter(|e| e.2 >= min_len)
        .map(|&(a, b, lp, _)| ((x[a] - x[b]).norm() - lp).abs() / lp)
        .collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if v.is_empty() {
        return (0.0, 0.0);
    }
    let p99 = v[((v.len() as f64 * 0.99) as usize).min(v.len() - 1)];
    (*v.last().unwrap(), p99)
}

/// RMS (tras alinear rígidamente, Kabsch) de `x` frente a `y`.
fn rms_aligned(x: &[Point3<f64>], y: &[Point3<f64>]) -> f64 {
    let n = x.len() as f64;
    let cx = x.iter().fold(Vector3::zeros(), |a, p| a + p.coords) / n;
    let cy = y.iter().fold(Vector3::zeros(), |a, p| a + p.coords) / n;
    let mut hm = nalgebra::Matrix3::zeros();
    for (p, q) in x.iter().zip(y) {
        hm += (p.coords - cx) * (q.coords - cy).transpose();
    }
    let svd = hm.svd(true, true);
    let (u, vt) = (svd.u.unwrap(), svd.v_t.unwrap());
    let mut d = nalgebra::Matrix3::identity();
    if (vt.transpose() * u.transpose()).determinant() < 0.0 {
        d[(2, 2)] = -1.0;
    }
    let r = vt.transpose() * d * u.transpose();
    let s: f64 = x
        .iter()
        .zip(y)
        .map(|(p, q)| (r * (p.coords - cx) - (q.coords - cy)).norm_squared())
        .sum();
    (s / n).sqrt()
}

#[derive(Default, Debug)]
struct Report {
    frames: usize,
    s_reached: f64,
    stopped: Option<String>,
    ccd_safe: usize,
    ccd_coll: usize,
    ccd_indet: usize,
    pen_frames: usize,
    strain_max: f64,
    strain_p99: f64,
    strain_end: f64,
    disp_max: f64,
    build_s: f64,
    cert_s: f64,
    splits: usize,
    pairs_max: usize,
}

/// Recorre s de 1 a 0 (y `settle` fotogramas en s=0). Devuelve fotogramas y el informe.
fn run(solver: &Solver, ctx: &Ctx, start: &[Point3<f64>], log: &mut String) -> (Vec<Vec<Point3<f64>>>, Vec<f64>, Report) {
    let sim = solver.sim;
    let p = &solver.p;
    let tau = solver.thick;
    let params = CcdParams { contact_gap: p.gap_ccd * tau, max_iterations: 1000 };
    let mut rep = Report::default();
    let t0 = Instant::now();
    let mut cert = 0.0f64;
    let mut x = start.to_vec();
    let mut hinges = sim.hinges.clone();
    let mut frames = vec![x.clone()];
    let fwd = std::env::var("DIR").map(|v| v == "fwd").unwrap_or(false);
    let s_end = if fwd { 1.0 } else { 0.0 };
    let mut ss = vec![if fwd { 0.0 } else { 1.0 }];
    let mut s = ss[0];
    for h in hinges.iter_mut() {
        if let Some((th, _)) = dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) {
            h.cur = unwrap(th, if fwd { 0.0 } else { h.theta_fig });
        }
    }
    let ds0 = 1.0 / p.frames as f64;
    let ds_min = ds0 / (1u64 << p.max_split) as f64;
    let mut ds = ds0;
    let mut settle_left = p.settle;
    // Holgura: separación de contacto τ en la figura, `slack·τ` en cuanto se sale de ella.
    let hsep = |s: f64| tau * (1.0 + (p.slack - 1.0) * (4.0 * (1.0 - s)).min(1.0));
    let mut next_log = 0.1;
    loop {
        if s == s_end {
            if settle_left == 0 {
                break;
            }
            settle_left -= 1;
        }
        let s1 = if fwd { (s + ds).min(1.0) } else { (s - ds).max(0.0) };
        let h = hsep(s1);
        let pairs = solver.detect(&x, h);
        rep.pairs_max = rep.pairs_max.max(pairs.len());
        let mut y = x.clone();
        let mut hg = hinges.clone();
        solver.project(&mut y, &mut hg, s1, &pairs, h);
        let tc = Instant::now();
        let pen = penetrations(&sim.tris, &y);
        let r = if pen == 0 { first_time_of_impact(&sim.cm, &x, &y, &params) } else { CcdResult::Collision { toi: 0.0 } };
        cert += tc.elapsed().as_secs_f64();
        if r == CcdResult::Safe {
            rep.ccd_safe += 1;
            let disp = x.iter().zip(&y).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max);
            rep.disp_max = rep.disp_max.max(disp / ctx.d);
            let (smax, sp99) = strains(sim, &y, 1e-3 * ctx.d);
            rep.strain_max = rep.strain_max.max(smax);
            rep.strain_p99 = rep.strain_p99.max(sp99);
            x = y;
            hinges = hg;
            s = s1;
            frames.push(x.clone());
            ss.push(s);
            ds = (ds * 2.0).min(ds0);
            if std::env::var("TRACE").is_ok() {
                let mx = hinges.iter().filter(|h| matches!(h.kind, HKind::Crease(_))).map(|h| h.cur.abs()).fold(0.0, f64::max);
                let mn = hinges.iter().filter(|h| matches!(h.kind, HKind::Crease(_))).map(|h| h.cur.abs()).fold(9.0, f64::min);
                let fl = hinges.iter().filter(|h| h.kind == HKind::Flat).map(|h| h.cur.abs()).fold(0.0, f64::max);
                log.push_str(&format!("      s={s:.4} |θ| pliegues {mn:.3}..{mx:.3}, caras máx {fl:.3}, desplazamiento {:.2e}·D\n", rep.disp_max));
            }
            if (if fwd { s } else { 1.0 - s }) > next_log {
                log.push_str(&format!(
                    "   s={s:.3}: fotogramas {}, pares {}, estirado {:.2}%\n",
                    frames.len(),
                    pairs.len(),
                    100.0 * smax
                ));
                next_log += 0.1;
            }
            continue;
        }
        if ds <= ds_min * 1.0000001 {
            let why = format!(
                "s={:.4}: tramo no certificado con ds={:.2e}: Möller {} pares, CCD {:?}",
                s1, ds, pen, r
            );
            match r {
                CcdResult::Indeterminate => rep.ccd_indet += 1,
                _ => rep.ccd_coll += 1,
            }
            if pen > 0 {
                rep.pen_frames += 1;
            }
            rep.stopped = Some(why);
            {
                use engine::ccd::{broad_phase_candidates, edge_edge_toi, point_triangle_gap, segment_segment_gap, vertex_face_toi};
                let (vf, ee) = broad_phase_candidates(&sim.cm, &x, &y);
                let mut shown = 0;
                for (v, ti) in vf {
                    let t = sim.cm.triangles[ti];
                    let r = vertex_face_toi(&x[v], &y[v], &x[t[0]], &y[t[0]], &x[t[1]], &y[t[1]], &x[t[2]], &y[t[2]], &params);
                    if r != CcdResult::Safe && shown < 4 {
                        shown += 1;
                        log.push_str(&format!("     CCD VF n{v} (caras {:?}) vs tri {:?} (cara {}): {r:?}, d0 {:.3}τ d1 {:.3}τ; papel {:.4},{:.4}\n", sim.node_faces[v], t, sim.tri_face[ti], point_triangle_gap(&x[v], &x[t[0]], &x[t[1]], &x[t[2]]) / tau, point_triangle_gap(&y[v], &y[t[0]], &y[t[1]], &y[t[2]]) / tau, sim.paper[v].x, sim.paper[v].y));
                    }
                }
                for (i, j) in ee {
                    let (e1, e2) = (sim.cm.edges[i], sim.cm.edges[j]);
                    let r = edge_edge_toi(&x[e1[0]], &y[e1[0]], &x[e1[1]], &y[e1[1]], &x[e2[0]], &y[e2[0]], &x[e2[1]], &y[e2[1]], &params);
                    if r != CcdResult::Safe && shown < 8 {
                        shown += 1;
                        log.push_str(&format!("     CCD EE {:?} vs {:?}: {r:?}, d0 {:.3}τ d1 {:.3}τ; papel {:.4},{:.4} / {:.4},{:.4}\n", e1, e2, segment_segment_gap(&x[e1[0]], &x[e1[1]], &x[e2[0]], &x[e2[1]]) / tau, segment_segment_gap(&y[e1[0]], &y[e1[1]], &y[e2[0]], &y[e2[1]]) / tau, sim.paper[e1[0]].x, sim.paper[e1[0]].y, sim.paper[e2[0]].x, sim.paper[e2[0]].y));
                    }
                }
            }
            let pp = pen_pairs(&sim.tris, &y);
            let area = |t: [usize; 3], z: &[Point3<f64>]| 0.5 * (z[t[1]] - z[t[0]]).cross(&(z[t[2]] - z[t[0]])).norm();
            let parea = |t: [usize; 3]| 0.5 * cross2(sim.paper[t[0]], sim.paper[t[1]], sim.paper[t[2]]).abs();
            for &(a, b) in pp.iter().take(6) {
                let (ta, tb) = (sim.tris[a], sim.tris[b]);
                log.push_str(&format!(
                    "     par {a}-{b}: caras {}-{}, área papel {:.2e}/{:.2e}, área ahora {:.2e}/{:.2e}, nodos {:?} {:?}\n",
                    sim.tri_face[a], sim.tri_face[b], parea(ta), parea(tb), area(ta, &y), area(tb, &y), ta, tb
                ));
            }
            frames.push(y); // el fotograma que falla, para dibujarlo (no es parte de la pista)
            break;
        }
        ds *= 0.5;
        rep.splits += 1;
        if s == s_end {
            settle_left += 1;
        }
    }
    rep.build_s = t0.elapsed().as_secs_f64() - cert;
    rep.cert_s = cert;
    rep.frames = ss.len();
    rep.s_reached = s;
    rep.strain_end = strains(sim, &frames[ss.len() - 1], 1e-3 * ctx.d).0;
    (frames, ss, rep)
}

// ------------------------------------------------------------------ comprobaciones

#[test]
fn gradiente_del_diedro() {
    // diferencias finitas del gradiente de Bridson frente al ángulo firmado.
    let pts = [
        Point3::new(0.4, 1.0, 0.3),
        Point3::new(0.6, -1.0, -0.2),
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1.0, 0.1, 0.05),
    ];
    let (th, g) = dihedral(&pts[0], &pts[1], &pts[2], &pts[3]).unwrap();
    for i in 0..4 {
        for k in 0..3 {
            let mut q = pts;
            q[i][k] += 1e-7;
            let (t2, _) = dihedral(&q[0], &q[1], &q[2], &q[3]).unwrap();
            let fd = (t2 - th) / 1e-7;
            assert!((fd - g[i][k]).abs() < 1e-4, "i={i} k={k} fd={fd} g={}", g[i][k]);
        }
    }
    // levantar x1 por encima del plano aumenta el ángulo
    let flat = [Point3::new(0.5, 1.0, 0.0), Point3::new(0.5, -1.0, 0.0), Point3::origin(), Point3::new(1.0, 0.0, 0.0)];
    assert!(dihedral(&flat[0], &flat[1], &flat[2], &flat[3]).unwrap().0.abs() < 1e-12);
    let up = [Point3::new(0.5, 1.0, 0.3), flat[1], flat[2], flat[3]];
    assert!(dihedral(&up[0], &up[1], &up[2], &up[3]).unwrap().0 > 0.0);
}

fn describe(name: &str, ctx: &Ctx, sim: &Sim, log: &mut String) {
    let mut agree = (0, 0, 0);
    let mut near_pi = 0;
    for h in &sim.hinges {
        if let HKind::Crease(c) = h.kind {
            let a = ctx.cpc.creases[c].assignment;
            let sgn = match a {
                CreaseAssignment::Valley => 1.0,
                CreaseAssignment::Mountain => -1.0,
                _ => 0.0,
            };
            if h.theta_fig.abs() < 0.5 {
                agree.2 += 1;
            } else if h.theta_fig * sgn > 0.0 {
                agree.0 += 1;
            } else {
                agree.1 += 1;
            }
            if h.theta_fig.abs() > std::f64::consts::PI - 1e-3 {
                near_pi += 1;
            }
        }
    }
    // Pares NO adyacentes que en la figura se tocan (distancia < 1e-9·D): la CCD no puede
    // certificar ningún tramo que los mueva entre sí (d0 = 0 => Collision en toi 0).
    let touch = active_contacts(&sim.cm, &sim.fig, 1e-9 * ctx.d);
    let tvf = touch.iter().filter(|c| c.kind == ContactKind::VertexFace).count();
    if std::env::var("SHOWTOUCH").is_ok() {
        let fmt = |v: usize| format!("n{v}[{:.4},{:.4},{:.1}τ]", sim.fig[v].x, sim.fig[v].y, sim.fig[v].z / ctx.thickness);
        for t in touch.iter().filter(|c| c.kind == ContactKind::VertexFace).step_by(97).take(8) {
            let [i, j, k, l] = t.nodes;
            log.push_str(&format!("     toca: {} caras {:?} vs tri {} {} {} caras {:?}; lado {:?}\n", fmt(i), sim.node_faces[i], fmt(j), fmt(k), fmt(l), pair_faces(sim, t.kind, t.nodes).1, order_side(ctx, sim, t.kind, t.nodes)));
        }
    }
    let tnodes: std::collections::BTreeSet<usize> = touch.iter().flat_map(|c| c.nodes).collect();
    let coinc = {
        let mut n = 0;
        for i in 0..sim.fig.len() {
            for j in i + 1..sim.fig.len() {
                if (sim.fig[i] - sim.fig[j]).norm() < 1e-9 * ctx.d {
                    n += 1;
                }
            }
        }
        n
    };
    // ¿«encima» en el orden = +z en la figura? Pares VF a 0,5..1,5 grosores con proyección interior.
    let (mut ok, mut bad) = (0, 0);
    for t in active_contacts(&sim.cm, &sim.fig, 1.5 * ctx.thickness) {
        if t.kind != ContactKind::VertexFace {
            continue;
        }
        let x = &sim.fig;
        let [i, j, k, l] = t.nodes;
        let bc = closest_barycentric(&x[i], &x[j], &x[k], &x[l]);
        if !bc.iter().all(|&w| w > 1e-6) {
            continue;
        }
        let q = x[j].coords * bc[0] + x[k].coords * bc[1] + x[l].coords * bc[2];
        let dz = x[i].z - q.z;
        if dz.abs() < 0.5 * ctx.thickness {
            continue;
        }
        if let Ok(s) = order_side(ctx, sim, t.kind, t.nodes) {
            if s * dz > 0.0 {
                ok += 1;
            } else {
                bad += 1;
            }
        }
    }
    log.push_str(&format!("   comprobación «encima = +z»: {ok} pares de acuerdo, {bad} al revés\n"));
    let mut cls = [0usize; 3];
    for t in &touch {
        cls[order_side(ctx, sim, t.kind, t.nodes).map(|_| 0).unwrap_or_else(|e| e)] += 1;
    }
    log.push_str(&format!("   de ellos: con lado por el orden de capas {}, orden contradictorio {}, sin orden (a tope, lado a lado) {}\n", cls[0], cls[1], cls[2]));
    log.push_str(&format!(
        "   pares que se TOCAN en la figura (<1e-9·D): {} (VF {}, EE {}), {} nodos implicados; pares de nodos distintos en el mismo punto 3D: {}\n",
        touch.len(),
        tvf,
        touch.len() - tvf,
        tnodes.len(),
        coinc
    ));
    let fl: Vec<f64> = sim.hinges.iter().filter(|h| h.kind == HKind::Flat).map(|h| h.theta_fig.abs()).collect();
    let (smax, sp99) = strains(sim, &sim.fig, 1e-3 * ctx.d);
    log.push_str(&format!(
        "== {name}: D={:.4}, grosor {:.3e} ({:.2e}·D); malla {} nodos/{} tri/{} aristas (no conformes {}, celdas fallidas {}); bisagras de pliegue {} (V=+: {} de acuerdo, {} al revés, {} casi planas; {} a menos de 1e-3 de π); bisagras de cara {} (|θ| máx {:.3} rad); estirado de la figura máx {:.2}% p99 {:.2}%\n",
        ctx.d,
        ctx.thickness,
        ctx.thickness / ctx.d,
        sim.paper.len(),
        sim.tris.len(),
        sim.edges.len(),
        sim.nonmanifold,
        sim.failed_cells,
        agree.0 + agree.1 + agree.2,
        agree.0,
        agree.1,
        agree.2,
        near_pi,
        fl.len(),
        fl.iter().cloned().fold(0.0, f64::max),
        100.0 * smax,
        100.0 * sp99
    ));
}

fn summarize(name: &str, ctx: &Ctx, sim: &Sim, frames: &[Vec<Point3<f64>>], rep: &Report, hinges_end: Option<&[Hinge]>, log: &mut String) {
    let last = &frames[rep.frames - 1];
    let flat: Vec<Point3<f64>> = sim.paper.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect();
    let rms_flat = rms_aligned(last, &flat) / ctx.d;
    let rms_fig = rms_aligned(last, &sim.fig) / ctx.d;
    let mut sign_ok: HashMap<usize, bool> = HashMap::new();
    for h in &sim.hinges {
        if let HKind::Crease(c) = h.kind {
            let th = dihedral(&last[h.c], &last[h.d], &last[h.a], &last[h.b]).map(|v| v.0).unwrap_or(0.0);
            let good = th * h.theta_fig > 0.0 && th.abs() > std::f64::consts::FRAC_PI_2;
            let e = sign_ok.entry(c).or_insert(true);
            *e = *e && good;
        }
    }
    let signs = sign_ok.values().filter(|&&b| b).count();
    // pliegues del patrón desplegados (todas sus aristas con |θ| < 10°) al final
    let mut per: HashMap<usize, f64> = HashMap::new();
    for h in &sim.hinges {
        if let HKind::Crease(c) = h.kind {
            let th = dihedral(&last[h.c], &last[h.d], &last[h.a], &last[h.b]).map(|v| v.0.abs()).unwrap_or(9.0);
            let e = per.entry(c).or_insert(0.0);
            *e = e.max(th);
        }
    }
    let open = per.values().filter(|&&v| v < 10f64.to_radians()).count();
    let worst = per.values().cloned().fold(0.0, f64::max);
    let _ = hinges_end;
    let bytes = frames.len() * sim.paper.len() * 12 + sim.tris.len() * 12;
    log.push_str(&format!(
        "   RESULTADO {name}: s alcanzado {:.4} ({}); fotogramas {}, particiones {}; CCD Safe {} / Collision {} / Indeterminate {}; fotogramas con penetración {}; estirado máx en vuelo {:.2}% p99 {:.2}%, al final {:.2}%; desplazamiento máx/fotograma {:.3}%·D; pares de contacto máx {}; RMS del último fotograma al papel plano {:.3}%·D, a la figura {:.3}%·D; pliegues con el signo de la figura y >90° {}/{}; pliegues del patrón desplegados (<10°) {}/{} (peor {:.1}°); construir {:.2} s, certificar {:.2} s; pista {} KB (f32)\n",
        rep.s_reached,
        rep.stopped.clone().unwrap_or("completa".into()),
        rep.frames,
        rep.splits,
        rep.ccd_safe,
        rep.ccd_coll,
        rep.ccd_indet,
        rep.pen_frames,
        100.0 * rep.strain_max,
        100.0 * rep.strain_p99,
        100.0 * rep.strain_end,
        100.0 * rep.disp_max,
        rep.pairs_max,
        100.0 * rms_flat,
        100.0 * rms_fig,
        signs,
        sign_ok.len(),
        open,
        per.len(),
        worst.to_degrees(),
        rep.build_s,
        rep.cert_s,
        bytes / 1024,
    ));
}

/// Vista lateral/isométrica de unos fotogramas (triángulos rellenos por profundidad).
fn draw_frames(path: &str, sim: &Sim, frames: &[Vec<Point3<f64>>], picks: &[usize], hl: &[usize]) {
    let mut panels = Vec::new();
    for &k in picks {
        let x = &frames[k.min(frames.len() - 1)];
        // proyección isométrica
        let pr = |p: &Point3<f64>| Point2::new(p.x - 0.5 * p.y, 0.35 * p.y + 0.8 * p.z + 0.2 * p.x);
        let depth = |p: &Point3<f64>| p.x + p.y - p.z;
        let mut order: Vec<usize> = (0..sim.tris.len()).collect();
        let dz: Vec<f64> = sim.tris.iter().map(|t| t.iter().map(|&v| depth(&x[v])).sum::<f64>()).collect();
        order.sort_by(|a, b| dz[*b].partial_cmp(&dz[*a]).unwrap());
        let mut pan = Panel { fills: Vec::new(), segs: Vec::new() };
        for &ti in &order {
            let t = sim.tris[ti];
            let n = (x[t[1]] - x[t[0]]).cross(&(x[t[2]] - x[t[0]]));
            let shade = if n.norm() > 0.0 { 0.5 + 0.5 * n.normalize().z.abs() } else { 0.5 };
            let hot = hl.contains(&ti);
            let col = if hot {
                [230, 40, 40, 255]
            } else if n.z >= 0.0 {
                [(120.0 * shade) as u8 + 60, (160.0 * shade) as u8 + 60, 255, 255]
            } else {
                [255, (200.0 * shade) as u8 + 40, (120.0 * shade) as u8, 255]
            };
            pan.fills.push((t.iter().map(|&v| pr(&x[v])).collect(), col));
            for e in 0..3 {
                pan.segs.push((pr(&x[t[e]]), pr(&x[t[(e + 1) % 3]]), [60, 60, 60, 60], 0.5));
            }
        }
        panels.push(pan);
    }
    draw_panels(path, &panels, picks.len().min(4), 420);
}

fn picks(n: usize, k: usize) -> Vec<usize> {
    (0..k).map(|i| i * (n - 1) / (k - 1).max(1)).collect()
}

/// Intervalo objetivo del ángulo de una bisagra en el avance `s`. Pliegues en modo unilateral:
/// `|θ| ≤ s·|θ_fig|` sin cambiar de signo (la rampa es un TOPE, la cinemática elige el resto);
/// bisagras de cara: igualdad blanda a `s·θ_fig`.
fn bounds(h: &Hinge, s: f64, unilateral: bool) -> (f64, f64) {
    let t = h.theta_fig * s;
    match h.kind {
        HKind::Crease(_) if unilateral => {
            if h.theta_fig >= 0.0 {
                (0.0, t)
            } else {
                (t, 0.0)
            }
        }
        _ => (t, t),
    }
}

/// Hacia delante: la rampa es un SUELO (|θ| ≥ s·|θ_fig|, sin pasar de |θ_fig|).
fn bounds_fwd(h: &Hinge, s: f64, unilateral: bool) -> (f64, f64) {
    let t = h.theta_fig * s;
    match h.kind {
        HKind::Crease(_) if unilateral => {
            if h.theta_fig >= 0.0 {
                (t, h.theta_fig)
            } else {
                (h.theta_fig, t)
            }
        }
        _ => (t, t),
    }
}

// ------------------------------------------------------------------ peldaños

/// Peldaños 1, 2, 4 y 5: desplegar TODO el patrón desde la figura.
#[test]
#[ignore = "spike F4-T1b: solver de contacto"]
fn spike_contacto_desplegar() {
    std::fs::create_dir_all(OUT).ok();
    let p = Params::from_env();
    for (name, cp) in cases() {
        let mut log = String::new();
        let Some(ctx) = prepare(&name, &cp) else { continue };
        let tb = Instant::now();
        let sim = build_sim(&ctx);
        let mesh_ms = tb.elapsed().as_secs_f64() * 1e3;
        describe(&name, &ctx, &sim, &mut log);
        log.push_str(&format!("   parámetros {p:?}; figura {:.0} ms, malla {:.0} ms\n", ctx.figure_ms, mesh_ms));
        print!("{log}");
        log.clear();
        let fwd = std::env::var("DIR").map(|v| v == "fwd").unwrap_or(false);
        let unilateral = std::env::var("HMODE").map(|v| v != "eq").unwrap_or(true);
        let solver = Solver {
            sim: &sim,
            p: p.clone(),
            thick: ctx.thickness,
            floors: Default::default(),
            target: Box::new(move |h: &Hinge, s: f64| if fwd { bounds_fwd(h, s, unilateral) } else { bounds(h, s, unilateral) }),
        };
        let start = if fwd { sim.paper.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect() } else { settled_start(&ctx, &sim, &mut log) };
        let (frames, _ss, rep) = run(&solver, &ctx, &start, &mut log);
        summarize(&name, &ctx, &sim, &frames, &rep, None, &mut log);
        print!("{log}");
        let k = frames.len().saturating_sub(1);
        let mut pk = picks(frames.len(), 8);
        pk.push(k);
        let hl: Vec<usize> = pen_pairs(&sim.tris, &frames[k]).into_iter().flat_map(|(a, b)| [a, b]).collect();
        let tag = std::env::var("TAG").unwrap_or(if fwd { "plegar".into() } else { "desplegar".into() });
        draw_frames(&format!("{OUT}\\{name}_{tag}.png"), &sim, &frames, &pk, &hl);
    }
}
