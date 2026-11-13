//! SPIKE F4-T1c del cambio `estado-plano-con-capas`: FIGURA CON GROSOR REAL SIN PELLIZCOS.
//!
//! La figura de `flat_figure` (zfield) no se atraviesa, pero está PELLIZCADA: en el contorno
//! plegado todas las capas comparten altura (el pliegue que envuelve una capa cierra un ciclo en
//! el grafo «abajo → arriba» del punto y se colapsa) y se tocan a distancia 0. Aquí se construye
//! otra figura:
//!
//! 1. ALTURAS POR CARA (`build_flat_figure_split`, experimental en `engine`): en cada punto del
//!    overlay las dos caras de un pliegue PLEGADO tienen nodos distintos, así que el ciclo del
//!    pliegue desaparece y cada cara recibe la altura de su capa también en el contorno.
//! 2. BANDAS DE PLIEGUE: cada pliegue plegado es una «caja»: las dos caras siguen planas a su
//!    altura hasta una pared vertical, retranqueada `r` hacia dentro del contorno, donde el papel
//!    baja de una capa a la otra (la arista del pliegue queda a media altura). El papel de la
//!    pared es la franja de ancho `δ = Δz/2` a cada lado del pliegue (isométrica). Una arista
//!    (pliegue o borde) ENVUELTA por otro pliegue en la misma recta se retranquea `G` más que su
//!    envolvente; la franja `[δ, w]` absorbe el retranqueo (compresión).
//! 3. VÉRTICES: cada nodo se desplaza en el plano la MEDIA, entre sus caras, del desplazamiento
//!    que pide cada cara (mínimos cuadrados con las franjas activas: la esquina retranqueada).
//!
//! Arnés de medición (`#[ignore]`), no código de producción.
#![allow(clippy::all, dead_code, unused)]

#[path = "spike_contacto.rs"]
#[allow(dead_code)]
mod contacto;

use contacto::pasos::*;
use engine::ccd::{active_contacts, point_triangle_gap, segment_segment_gap, CollisionMesh, ContactKind};
use engine::flat_figure::{build_flat_figure_split, FigureOptions, FlatFigure};
use nalgebra::{Point2, Point3, Vector2, Vector3};
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

pub const OUT: &str = r"C:\Users\sergi\AppData\Local\Temp\claude\f62c9a953e9d15cb\a824bb85-d622-4c5a-8251-0554ba1582c6\scratchpad\figura";

fn env_f(k: &str, d: f64) -> f64 {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d)
}
fn env_u(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d)
}

fn cross2(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn bary(t: &[Point2<f64>; 3], p: Point2<f64>) -> [f64; 3] {
    let d = cross2(t[0], t[1], t[2]);
    let l0 = cross2(p, t[1], t[2]) / d;
    let l1 = cross2(t[0], p, t[2]) / d;
    [l0, l1, 1.0 - l0 - l1]
}

fn lin(a: &Aff, v: Vector2<f64>) -> Vector2<f64> {
    Vector2::new(a.m[0][0] * v.x + a.m[0][1] * v.y, a.m[1][0] * v.x + a.m[1][1] * v.y)
}

/// Altura de cada cara en un punto de PAPEL: interpolación en sus triángulos de la figura
/// explotada.
pub struct Heights {
    pub by_face: Vec<Vec<([Point2<f64>; 3], [Point3<f64>; 3])>>,
}

impl Heights {
    pub fn h(&self, f: usize, x: Point2<f64>) -> f64 {
        let mut best: Option<(f64, usize)> = None;
        for (i, t) in self.by_face[f].iter().enumerate() {
            let l = bary(&t.0, x);
            let m = l[0].min(l[1]).min(l[2]);
            if m >= -1e-9 {
                return t.1[0].z * l[0] + t.1[1].z * l[1] + t.1[2].z * l[2];
            }
            if best.map_or(true, |(b, _)| m > b) {
                best = Some((m, i));
            }
        }
        let (_, i) = best.expect("cara sin triángulos");
        let t = &self.by_face[f][i];
        let l = bary(&t.0, x).map(|v| v.max(0.0));
        let s = l[0] + l[1] + l[2];
        (t.1[0].z * l[0] + t.1[1].z * l[1] + t.1[2].z * l[2]) / s
    }
    /// Posición 3D (interpolada) de la cara `f` en el punto de papel `x`.
    pub fn pos(&self, f: usize, x: Point2<f64>) -> Point3<f64> {
        let mut best: Option<(f64, usize)> = None;
        for (i, t) in self.by_face[f].iter().enumerate() {
            let l = bary(&t.0, x);
            let m = l[0].min(l[1]).min(l[2]);
            if best.map_or(true, |(b, _)| m > b) {
                best = Some((m, i));
            }
            if m >= -1e-9 {
                break;
            }
        }
        let (_, i) = best.expect("cara sin triángulos");
        let t = &self.by_face[f][i];
        let l = bary(&t.0, x);
        Point3::from(t.1[0].coords * l[0] + t.1[1].coords * l[1] + t.1[2].coords * l[2])
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EKind {
    Fold,
    Border,
}

/// Una arista con banda: un pliegue PLEGADO (dos caras) o un borde del papel (una cara).
#[derive(Clone, Debug)]
pub struct Band {
    pub crease: usize,
    pub kind: EKind,
    pub faces: Vec<usize>,
    /// Imagen plegada del segmento.
    pub seg: [Point2<f64>; 2],
    /// Normal hacia dentro (hacia las caras) en el plano plegado.
    pub n_in: Vector2<f64>,
    pub dz_max: f64,
    pub delta: f64,
    /// Extremos del pliegue en papel y ancho de pared en cada uno.
    pub c0: Point2<f64>,
    pub c1: Point2<f64>,
    pub dl: [f64; 2],
    /// Retranqueo que exigen las envolventes (0 si ninguna).
    pub r_enc: f64,
    pub r: f64,
    pub w: f64,
    pub base: f64,
    pub enclosed_by: Vec<usize>,
    pub clamped: bool,
}

impl Band {
    /// Ancho de la pared (papel) en el punto de papel `p` (proyectado al pliegue).
    pub fn delta_at(&self, p: Point2<f64>) -> f64 {
        if self.kind != EKind::Fold {
            return 0.0;
        }
        let l = ((p - self.c0).dot(&(self.c1 - self.c0)) / (self.c1 - self.c0).norm_squared()).clamp(0.0, 1.0);
        self.dl[0] + (self.dl[1] - self.dl[0]) * l
    }
    /// Posición de la pared (hacia dentro) en `p`.
    pub fn wall_at(&self, p: Point2<f64>) -> f64 {
        match self.kind {
            EKind::Fold => self.r_enc.max(self.delta_at(p)),
            EKind::Border => self.r_enc,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Opts {
    /// Holgura horizontal entre una arista envuelta y su envolvente, en grosores.
    pub g: f64,
    /// Retranqueo base de un borde libre, en grosores.
    pub border: f64,
    /// Ancho de la franja de compresión además del retranqueo, en grosores.
    pub wb: f64,
    /// Ancho de franja mínimo como múltiplo del retranqueo neto |r − δ| (gradiente ≤ 1/kw).
    pub kw: f64,
    /// Radio del cono de un vértice como múltiplo del ancho de franja.
    pub rv: f64,
    /// Umbral de la puerta: distancia mínima exigida, en grosores.
    pub c: f64,
}

impl Opts {
    pub fn from_env() -> Self {
        Opts { g: env_f("G", 1.0), border: env_f("BORDER", 0.5), wb: env_f("WB", 6.0), kw: env_f("KW", 4.0), rv: env_f("RV", 1.0), c: env_f("CGATE", 0.5) }
    }
}

/// La figura con grosor: malla en papel (deduplicada) y posiciones 3D.
pub struct Thick {
    pub paper: Vec<Point2<f64>>,
    pub tris: Vec<[usize; 3]>,
    pub tri_face: Vec<usize>,
    pub node_faces: Vec<Vec<usize>>,
    pub x: Vec<Point3<f64>>,
    /// Posición de la figura ACTUAL (zfield) en el mismo punto de papel.
    pub x_old: Vec<Point3<f64>>,
    pub bands: Vec<Band>,
    pub node_kind: Vec<u8>, // 0 interior, 1 franja, 2 pliegue, 3 vértice
    pub log: String,
    pub split_stats: String,
    pub build_ms: f64,
    pub nonmanifold: usize,
    pub failed_cells: usize,
}

/// Recorta el polígono convexo `poly` por la recta `(x - a)·n = d`: (lado ≥, lado ≤).
fn split_poly(poly: &[Point2<f64>], a: Point2<f64>, n: Vector2<f64>, d: f64) -> (Vec<Point2<f64>>, Vec<Point2<f64>>) {
    let s: Vec<f64> = poly.iter().map(|p| (p - a).dot(&n) - d).collect();
    let (mut pos, mut neg) = (Vec::new(), Vec::new());
    for k in 0..poly.len() {
        let (p, q) = (poly[k], poly[(k + 1) % poly.len()]);
        let (sp, sq) = (s[k], s[(k + 1) % poly.len()]);
        if sp >= 0.0 {
            pos.push(p);
        }
        if sp <= 0.0 {
            neg.push(p);
        }
        if (sp > 0.0 && sq < 0.0) || (sp < 0.0 && sq > 0.0) {
            let t = sp / (sp - sq);
            let m = p + (q - p) * t;
            pos.push(m);
            neg.push(m);
        }
    }
    (pos, neg)
}

fn poly_area(p: &[Point2<f64>]) -> f64 {
    let mut a = 0.0;
    for k in 0..p.len() {
        let (u, v) = (p[k], p[(k + 1) % p.len()]);
        a += u.x * v.y - v.x * u.y;
    }
    0.5 * a
}

/// Polígono de papel de la cara `f`, antihorario.
fn face_poly(ctx: &Ctx, f: usize) -> Vec<usize> {
    let vs = ctx.cpc.faces[f].vertices.clone();
    let p: Vec<Point2<f64>> = vs.iter().map(|&v| ctx.cpc.vertices[v].position).collect();
    if poly_area(&p) < 0.0 {
        vs.into_iter().rev().collect()
    } else {
        vs
    }
}

pub fn build_thick(ctx: &Ctx, o: &Opts) -> Option<Thick> {
    let t0 = Instant::now();
    let tau = ctx.thickness;
    let q = 1e-9 * ctx.d;
    let mut log = String::new();
    let real = match ctx.realize(&ctx.final_state) {
        Ok(r) => r,
        Err(e) => {
            println!("{}: realize falla {e}", ctx.name);
            return None;
        }
    };
    let ex: FlatFigure = match build_flat_figure_split(
        &real.input,
        &real.graph,
        &real.state,
        FigureOptions { thickness: tau, steiner: true },
    ) {
        Ok(f) => f,
        Err(e) => {
            println!("{}: figura explotada falla {e:?}", ctx.name);
            return None;
        }
    };
    let st = &ex.stats;
    let split_stats = format!(
        "explotada: {} nodos, {} tri, Steiner {}, puntos con ciclo (SCC) {}, nodos fundidos {}, k máx {} (actual: k máx {}, Steiner {}, SCC {}, fundidos {})",
        st.nodes,
        st.triangles,
        st.steiner,
        st.pinch_points,
        st.merged_nodes,
        st.max_k,
        ctx.final_fig.stats.max_k,
        ctx.final_fig.stats.steiner,
        ctx.final_fig.stats.pinch_points,
        ctx.final_fig.stats.merged_nodes
    );
    let a = paper_tris(ctx, &ctx.final_state, &ex);
    let hts = Heights { by_face: a.by_face.clone() };
    let old = Heights { by_face: paper_tris(ctx, &ctx.final_state, &ctx.final_fig).by_face };
    let maps = &ctx.final_state.maps;

    // ------------------------------------------------------------ bandas
    let mut crease_of: HashMap<(usize, usize), usize> = HashMap::new();
    for (i, c) in ctx.cpc.creases.iter().enumerate() {
        crease_of.insert((c.v0.min(c.v1), c.v0.max(c.v1)), i);
    }
    let mut bands: Vec<Band> = Vec::new();
    let mut band_of: HashMap<usize, usize> = HashMap::new();
    for c in 0..ctx.cpc.creases.len() {
        let fs = ctx.topo.crease_faces[c].clone();
        let kind = if fs.len() == 1 {
            EKind::Border
        } else if fs.len() == 2 && ctx.is_folded(&ctx.final_state, c) {
            EKind::Fold
        } else {
            continue;
        };
        let f = fs[0];
        let cr = &ctx.cpc.creases[c];
        // orientación de la arista dentro del polígono antihorario de f
        let poly = face_poly(ctx, f);
        let k = (0..poly.len())
            .find(|&k| {
                let (u, v) = (poly[k], poly[(k + 1) % poly.len()]);
                (u == cr.v0 && v == cr.v1) || (u == cr.v1 && v == cr.v0)
            })
            .expect("arista en su cara");
        let (pa, pb) = (ctx.cpc.vertices[poly[k]].position, ctx.cpc.vertices[poly[(k + 1) % poly.len()]].position);
        let dir = (pb - pa).normalize();
        let n_paper = Vector2::new(-dir.y, dir.x);
        let n_in = lin(&maps[f], n_paper).normalize();
        let seg = [maps[f].apply(pa), maps[f].apply(pb)];
        let mut dz_max: f64 = 0.0;
        let (c0, c1) = (ctx.cpc.vertices[cr.v0].position, ctx.cpc.vertices[cr.v1].position);
        let mut dl = [0.0, 0.0];
        if kind == EKind::Fold {
            let (fa, fb) = (fs[0], fs[1]);
            let len = (pb - pa).norm();
            let mut samples = vec![pa, pb];
            for t in &hts.by_face[fa] {
                for p in t.0 {
                    if (cross2(pa, pb, p) / len).abs() < 1e3 * q {
                        samples.push(p);
                    }
                }
            }
            // Δz(λ) a lo largo del pliegue: recta por mínimos cuadrados (la pared de papel
            // δ(λ) = Δz(λ)/2 es isométrica donde el ajuste es exacto).
            let (mut s1, mut sl, mut sll, mut sz, mut slz) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for p in samples {
                let dz = (hts.h(fa, p) - hts.h(fb, p)).abs();
                dz_max = dz_max.max(dz);
                let l = ((p - c0).dot(&(c1 - c0)) / (c1 - c0).norm_squared()).clamp(0.0, 1.0);
                s1 += 1.0;
                sl += l;
                sll += l * l;
                sz += dz;
                slz += l * dz;
            }
            let det = s1 * sll - sl * sl;
            let (z0, z1) = if det.abs() > 1e-12 {
                let b = (s1 * slz - sl * sz) / det;
                let a = (sz - b * sl) / s1;
                (a, a + b)
            } else {
                (sz / s1, sz / s1)
            };
            dl = [(0.5 * z0).max(0.5 * tau), (0.5 * z1).max(0.5 * tau)];
        }
        let base = match kind {
            EKind::Fold => dl[0].max(dl[1]),
            EKind::Border => o.border * tau,
        };
        let delta = if kind == EKind::Fold { dl[0].max(dl[1]) } else { 0.0 };
        band_of.insert(c, bands.len());
        bands.push(Band {
            crease: c,
            kind,
            faces: fs,
            seg,
            n_in,
            dz_max,
            delta,
            c0,
            c1,
            dl,
            r_enc: 0.0,
            r: base,
            w: 0.0,
            base,
            enclosed_by: Vec::new(),
            clamped: false,
        });
    }
    // envolventes: pliegue j en la MISMA recta, del mismo lado, solapando, con las caras de i
    // estrictamente entre sus dos caras.
    let tol = 1e-7 * ctx.d;
    let nb = bands.len();
    let mut n_encl = 0;
    for i in 0..nb {
        for j in 0..nb {
            if i == j || bands[j].kind != EKind::Fold {
                continue;
            }
            let (bi, bj) = (&bands[i], &bands[j]);
            if bi.faces.iter().any(|f| bj.faces.contains(f)) {
                continue;
            }
            if bi.n_in.dot(&bj.n_in) < 0.999 {
                continue;
            }
            let dj = bj.seg[1] - bj.seg[0];
            let lj = dj.norm();
            let uj = dj / lj;
            let off = |p: Point2<f64>| (p - bj.seg[0]).dot(&bj.n_in);
            if off(bi.seg[0]).abs() > tol || off(bi.seg[1]).abs() > tol {
                continue;
            }
            let (s0, s1) = ((bi.seg[0] - bj.seg[0]).dot(&uj), (bi.seg[1] - bj.seg[0]).dot(&uj));
            let lo = s0.min(s1).max(0.0);
            let hi = s0.max(s1).min(lj);
            if hi - lo < tol {
                continue;
            }
            let m = bj.seg[0] + uj * (0.5 * (lo + hi));
            let hz = |f: usize| hts.h(f, maps[f].inverse().apply(m));
            let (ha, hb) = (hz(bj.faces[0]), hz(bj.faces[1]));
            let (zl, zh) = (ha.min(hb), ha.max(hb));
            if bi.faces.iter().all(|&f| {
                let z = hz(f);
                z > zl + 0.25 * tau && z < zh - 0.25 * tau
            }) {
                bands[i].enclosed_by.push(j);
                n_encl += 1;
            }
        }
    }
    for _ in 0..nb + 1 {
        let mut changed = false;
        for i in 0..nb {
            let need = bands[i].enclosed_by.iter().map(|&j| bands[j].r + o.g * tau).fold(bands[i].base, f64::max);
            if need > bands[i].r + 1e-15 {
                bands[i].r = need;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for i in 0..nb {
        let e = bands[i].enclosed_by.iter().map(|&j| bands[j].r + o.g * tau).fold(0.0, f64::max);
        bands[i].r_enc = if bands[i].kind == EKind::Border { e.max(bands[i].base) } else { e };
    }
    // ancho de franja, acotado por la cara
    let mut n_clamped = 0;
    let set_widths = |bands: &mut Vec<Band>, n_clamped: &mut usize| {
        *n_clamped = 0;
        for b in bands.iter_mut() {
            let net = match b.kind {
                EKind::Fold => (b.r_enc - b.dl[0].min(b.dl[1])).max(0.0),
                EKind::Border => b.r_enc,
            };
            let mut w = b.delta.max(b.r_enc) + (o.wb * tau).max(o.kw * net);
            let c = &ctx.cpc.creases[b.crease];
            let (pa, pb) = (ctx.cpc.vertices[c.v0].position, ctx.cpc.vertices[c.v1].position);
            let len = (pb - pa).norm();
            b.clamped = false;
            for &f in &b.faces {
                let hmax = ctx.cpc.faces[f]
                    .vertices
                    .iter()
                    .map(|&v| (cross2(pa, pb, ctx.cpc.vertices[v].position) / len).abs())
                    .fold(0.0, f64::max);
                if w > 0.45 * hmax {
                    w = 0.45 * hmax;
                    b.clamped = true;
                }
            }
            if b.clamped {
                *n_clamped += 1;
                b.delta = b.delta.min(0.5 * w);
                b.dl = [b.dl[0].min(0.5 * w), b.dl[1].min(0.5 * w)];
            }
            b.w = w;
        }
    };
    set_widths(&mut bands, &mut n_clamped);

    // ----------------------------------------- envoltura por PUNTO (conos de los vértices)
    // Un vértice cuyas caras abarcan las alturas [lo, hi] en su punto P es un CONO: todas sus
    // caras convergen a un único nodo. Lo que haya en P con TODAS sus alturas dentro de (lo, hi)
    // (otro vértice que cae en P, o un pliegue/borde que pasa por P) está envuelto por el cono y
    // se retranquea L + G (L = radio del cono).
    let nv = ctx.cpc.vertices.len();
    let mut vfaces: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for (f, fc) in ctx.cpc.faces.iter().enumerate() {
        for &v in &fc.vertices {
            vfaces[v].push(f);
        }
    }
    let corner_l = |bands: &Vec<Band>, f: usize, v: usize| -> (f64, Vector2<f64>) {
        let poly = face_poly(ctx, f);
        let np = poly.len();
        let k = poly.iter().position(|&u| u == v).unwrap();
        let pts: Vec<Point2<f64>> = poly.iter().map(|&u| ctx.cpc.vertices[u].position).collect();
        let (kp, kn) = ((k + np - 1) % np, k);
        let band_k = |k: usize| {
            let (u, w) = (poly[k], poly[(k + 1) % np]);
            crease_of.get(&(u.min(w), u.max(w))).and_then(|c| band_of.get(c)).copied()
        };
        let wmax = [band_k(kp), band_k(kn)].iter().flatten().map(|&bi| bands[bi].w).fold(0.0, f64::max);
        let el = |k: usize| (pts[(k + 1) % np] - pts[k]).norm();
        let l = if wmax > 0.0 && o.rv > 0.0 { (2.0 * o.rv * wmax).min(0.4 * el(kp)).min(0.4 * el(kn)) } else { 0.0 };
        let pv = pts[k];
        let bis = ((pts[kp] - pv).normalize() + (pts[(k + 1) % np] - pv).normalize()).normalize();
        (l, lin(&maps[f], bis))
    };
    let vpos: Vec<Option<Point2<f64>>> =
        (0..nv).map(|v| vfaces[v].first().map(|&f| maps[f].apply(ctx.cpc.vertices[v].position))).collect();
    let mut vreq: Vec<(f64, Vector2<f64>)> = vec![(0.0, Vector2::zeros()); nv];
    let (mut n_pt_v, mut n_pt_e, mut n_pt_conf) = (0usize, 0usize, 0usize);
    for v in 0..nv {
        let Some(pv) = vpos[v] else { continue };
        let hv: Vec<f64> = vfaces[v].iter().map(|&f| hts.h(f, ctx.cpc.vertices[v].position)).collect();
        let lo = hv.iter().cloned().fold(f64::INFINITY, f64::min);
        let hi = hv.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        if hi - lo < 1.5 * tau {
            continue;
        }
        let lv = vfaces[v].iter().map(|&f| corner_l(&bands, f, v).0).fold(0.0, f64::max);
        let inside = |z: f64| z > lo + 0.25 * tau && z < hi - 0.25 * tau;
        let outside = |z: f64| z < lo - 0.25 * tau || z > hi + 0.25 * tau;
        for u in 0..nv {
            if u == v {
                continue;
            }
            let Some(pu) = vpos[u] else { continue };
            if (pu - pv).norm() > tol || vfaces[u].iter().any(|f| vfaces[v].contains(f)) {
                continue;
            }
            let hu: Vec<f64> = vfaces[u].iter().map(|&f| hts.h(f, ctx.cpc.vertices[u].position)).collect();
            if hu.iter().all(|&z| inside(z)) {
                let dir = vfaces[u].iter().map(|&f| corner_l(&bands, f, u).1).fold(Vector2::zeros(), |a, b| a + b);
                if dir.norm() < 1e-6 {
                    n_pt_conf += 1;
                    continue;
                }
                let need = lv + o.g * tau;
                if need > vreq[u].0 {
                    vreq[u] = (need, dir.normalize());
                }
                n_pt_v += 1;
            } else if !hu.iter().all(|&z| outside(z)) {
                n_pt_conf += 1;
            }
        }
        for b in bands.iter_mut() {
            if b.faces.iter().any(|f| vfaces[v].contains(f)) {
                continue;
            }
            let dj = b.seg[1] - b.seg[0];
            let lj = dj.norm();
            let lam = (pv - b.seg[0]).dot(&(dj / lj));
            if ((pv - b.seg[0]).dot(&b.n_in)).abs() > tol || lam < tol || lam > lj - tol {
                continue;
            }
            let hb: Vec<f64> = b.faces.iter().map(|&f| hts.h(f, maps[f].inverse().apply(pv))).collect();
            if hb.iter().all(|&z| inside(z)) {
                b.r_enc = b.r_enc.max(lv + o.g * tau);
                n_pt_e += 1;
            } else if !hb.iter().all(|&z| outside(z)) {
                n_pt_conf += 1;
            }
        }
    }
    set_widths(&mut bands, &mut n_clamped);

    // --------------------------------------------- descomposición en franjas (papel)
    let mut by_face_b: Vec<Vec<([Point2<f64>; 3], [Point3<f64>; 3])>> = vec![Vec::new(); ctx.cpc.faces.len()];
    // por cara: (banda, a en papel, normal hacia dentro en papel, dirección, largo)
    let mut face_edges: Vec<Vec<(usize, Point2<f64>, Vector2<f64>, Vector2<f64>, f64)>> = vec![Vec::new(); ctx.cpc.faces.len()];
    // por cara y esquina: radio del cono (0 = sin cono)
    let mut corner_len: Vec<Vec<f64>> = vec![Vec::new(); ctx.cpc.faces.len()];
    let mut n_corner_pieces = 0;
    for f in 0..ctx.cpc.faces.len() {
        let poly = face_poly(ctx, f);
        let np = poly.len();
        let pts: Vec<Point2<f64>> = poly.iter().map(|&v| ctx.cpc.vertices[v].position).collect();
        let mut edge_band: Vec<Option<usize>> = vec![None; np];
        for k in 0..np {
            let (u, v) = (poly[k], poly[(k + 1) % np]);
            let Some(&c) = crease_of.get(&(u.min(v), u.max(v))) else { continue };
            let Some(&bi) = band_of.get(&c) else { continue };
            let (pa, pb) = (pts[k], pts[(k + 1) % np]);
            let len = (pb - pa).norm();
            let dir = (pb - pa) / len;
            let n = Vector2::new(-dir.y, dir.x);
            face_edges[f].push((bi, pa, n, dir, len));
            edge_band[k] = Some(bi);
        }
        // CONO de cada esquina: se corta la esquina por la cuerda a distancia L por cada arista;
        // dentro no entran las rectas de las franjas (todos sus triángulos tocan el vértice).
        let elen = |k: usize| (pts[(k + 1) % np] - pts[k]).norm();
        let mut pieces = vec![pts.clone()];
        let mut corners_done = Vec::new();
        for k in 0..np {
            let (kp, kn) = ((k + np - 1) % np, k);
            let wmax = [edge_band[kp], edge_band[kn]].iter().flatten().map(|&bi| bands[bi].w).fold(0.0, f64::max);
            let l = (2.0 * o.rv * wmax).min(0.4 * elen(kp)).min(0.4 * elen(kn));
            corner_len[f].push(if wmax > 0.0 && o.rv > 0.0 { l } else { 0.0 });
            if wmax <= 0.0 || o.rv <= 0.0 {
                continue;
            }
            let pv = pts[k];
            let a = pv + (pts[kp] - pv).normalize() * l;
            let b = pv + (pts[(k + 1) % np] - pv).normalize() * l;
            let ch = (b - a).normalize();
            let mut nn = Vector2::new(-ch.y, ch.x);
            if (pv - a).dot(&nn) > 0.0 {
                nn = -nn;
            }
            let mut next = Vec::new();
            for pc in pieces {
                let (p1, p2) = split_poly(&pc, a, nn, 0.0);
                if p1.len() >= 3 && poly_area(&p1).abs() > 1e-16 * ctx.d * ctx.d {
                    next.push(p1);
                }
                if p2.len() >= 3 && poly_area(&p2).abs() > 1e-16 * ctx.d * ctx.d {
                    corners_done.push(p2);
                    n_corner_pieces += 1;
                }
            }
            pieces = next;
        }
        for &(bi, pa, n, dir, len) in &face_edges[f] {
            let b = &bands[bi];
            let pb = pa + dir * len;
            // la recta de la pared, oblicua: a δ(λ) del pliegue en cada extremo
            let (qa, qb) = (pa + n * b.delta_at(pa), pb + n * b.delta_at(pb));
            let qd = (qb - qa).normalize();
            let mut qn = Vector2::new(-qd.y, qd.x);
            if qn.dot(&n) < 0.0 {
                qn = -qn;
            }
            for (k, d) in [b.delta, b.w].into_iter().enumerate() {
                if d <= 0.0 {
                    continue;
                }
                let (la, ln, ld) = if k == 0 { (qa, qn, 0.0) } else { (pa, n, d) };
                let mut next = Vec::new();
                for pc in pieces {
                    let (p1, p2) = split_poly(&pc, la, ln, ld);
                    for x in [p1, p2] {
                        if x.len() >= 3 && poly_area(&x).abs() > 1e-16 * ctx.d * ctx.d {
                            next.push(x);
                        }
                    }
                }
                pieces = next;
            }
        }
        pieces.extend(corners_done);
        for pc in pieces {
            for k in 1..pc.len() - 1 {
                let t = [pc[0], pc[k], pc[k + 1]];
                if cross2(t[0], t[1], t[2]).abs() < 1e-16 * ctx.d * ctx.d {
                    continue;
                }
                let z = [Point3::origin(); 3];
                by_face_b[f].push((t, z));
            }
        }
    }
    let b = PaperTris { by_face: by_face_b };
    let m = common_mesh(ctx, &a, &b);
    let mut tris = m.tris.clone();
    for t in tris.iter_mut() {
        if cross2(m.paper[t[0]], m.paper[t[1]], m.paper[t[2]]) < 0.0 {
            t.swap(1, 2);
        }
    }

    // ------------------------------------------------------------ posiciones
    // vértices del patrón
    let mut vgrid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell = 1e-6 * ctx.d;
    let key = |p: Point2<f64>| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
    for (v, vx) in ctx.cpc.vertices.iter().enumerate() {
        vgrid.entry(key(vx.position)).or_default().push(v);
    }
    let vertex_at = |p: Point2<f64>| -> Option<usize> {
        let (kx, ky) = key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(l) = vgrid.get(&(kx + dx, ky + dy)) {
                    if let Some(&v) = l.iter().find(|&&v| (ctx.cpc.vertices[v].position - p).norm() < 10.0 * q) {
                        return Some(v);
                    }
                }
            }
        }
        None
    };
    let is_vertex = |p: Point2<f64>| vertex_at(p).is_some();
    // Desplazamiento de cada VÉRTICE: cero, salvo que su imagen caiga sobre un pliegue que
    // envuelve a todas sus caras (la esquina de una capa metida en un pliegue): entonces se
    // retranquea como una arista envuelta (r_envolvente + G).
    let mut vdisp = vec![Vector2::zeros(); nv];
    let mut n_vencl = 0;
    for v in 0..nv {
        let fs = &vfaces[v];
        if fs.is_empty() {
            continue;
        }
        let pv = ctx.cpc.vertices[v].position;
        let pf = maps[fs[0]].apply(pv);
        let hv: Vec<f64> = fs.iter().map(|&f| hts.h(f, pv)).collect();
        let mut rows: Vec<(Vector2<f64>, f64)> = Vec::new();
        for bj in bands.iter().filter(|b| b.kind == EKind::Fold) {
            if bj.faces.iter().any(|f| fs.contains(f)) {
                continue;
            }
            let dj = bj.seg[1] - bj.seg[0];
            let lj = dj.norm();
            let lam = (pf - bj.seg[0]).dot(&(dj / lj));
            if ((pf - bj.seg[0]).dot(&bj.n_in)).abs() > tol || lam < -tol || lam > lj + tol {
                continue;
            }
            let hz = |f: usize| hts.h(f, maps[f].inverse().apply(pf));
            let (ha, hb) = (hz(bj.faces[0]), hz(bj.faces[1]));
            let (zl, zh) = (ha.min(hb), ha.max(hb));
            if hv.iter().all(|&z| z > zl + 0.25 * tau && z < zh - 0.25 * tau) {
                rows.push((bj.n_in, bj.r + o.g * tau));
            }
        }
        if !rows.is_empty() {
            n_vencl += 1;
            let mut ata = nalgebra::Matrix2::<f64>::identity() * 1e-6;
            let mut atb = Vector2::zeros();
            for (nn, s) in &rows {
                ata += nn * nn.transpose();
                atb += nn * *s;
            }
            vdisp[v] = ata.try_inverse().map(|inv| inv * atb).unwrap_or(Vector2::zeros());
        }
        if vreq[v].0 > vdisp[v].norm() {
            vdisp[v] = vreq[v].1 * vreq[v].0;
        }
    }
    // esquinas de cada cara (vértice, posición en papel, radio del cono)
    let face_corners: Vec<Vec<(usize, Point2<f64>, f64)>> = (0..ctx.cpc.faces.len())
        .map(|f| {
            let poly = face_poly(ctx, f);
            (0..poly.len())
                .map(|k| {
                    let v = poly[k];
                    (v, ctx.cpc.vertices[v].position, corner_len[f][k])
                })
                .collect()
        })
        .collect();
    let n = m.paper.len();
    let mut x = vec![Point3::origin(); n];
    let mut x_old = vec![Point3::origin(); n];
    let mut node_kind = vec![0u8; n];
    for i in 0..n {
        let p = m.paper[i];
        let fs = &m.node_faces[i];
        x_old[i] = old.pos(fs[0], p);
        // desplazamiento que pide cada cara
        let mut disp = Vector2::zeros();
        let mut on_fold: Option<usize> = None;
        let mut wall: Option<(f64, usize, usize)> = None; // (t/δ, banda, cara)
        let mut in_band = false;
        for &f in fs {
            // franjas activas de f: (normal plegada, desplazamiento pedido)
            let mut rows: Vec<(Vector2<f64>, f64)> = Vec::new();
            for &(bi, pa, nrm, dir, len) in &face_edges[f] {
                let bnd = &bands[bi];
                let t = (p - pa).dot(&nrm);
                let lam = (p - pa).dot(&dir);
                if t >= bnd.w || lam < -10.0 * q || lam > len + 10.0 * q {
                    continue;
                }
                let t = t.max(0.0);
                in_band = true;
                if t < 10.0 * q && bnd.kind == EKind::Fold {
                    on_fold = Some(bi);
                }
                let dl = bnd.delta_at(p - nrm * t);
                let uc = bnd.wall_at(p - nrm * t);
                if bnd.kind == EKind::Fold && t < dl {
                    let rr = t / dl;
                    if wall.map_or(true, |(w0, _, _)| rr < w0) {
                        wall = Some((rr, bi, f));
                    }
                }
                let s = if t <= dl {
                    uc - t
                } else {
                    (uc - dl) * (bnd.w - t) / (bnd.w - dl)
                };
                rows.push((lin(&maps[f], nrm).normalize(), s));
            }
            // mínimos cuadrados 2x2 (regularizado)
            let mut ata = nalgebra::Matrix2::<f64>::zeros();
            let mut atb = Vector2::zeros();
            for (nn, s) in &rows {
                ata += nn * nn.transpose();
                atb += nn * *s;
            }
            let d = if rows.is_empty() {
                Vector2::zeros()
            } else {
                let reg = 1e-6;
                let mm = ata + nalgebra::Matrix2::identity() * reg;
                let mut d = mm.try_inverse().map(|inv| inv * atb).unwrap_or(Vector2::zeros());
                let smax = rows.iter().map(|r| r.1.abs()).fold(0.0, f64::max);
                if d.norm() > 3.0 * smax {
                    d *= 3.0 * smax / d.norm();
                }
                d
            };
            // cono del vértice: cerca de una esquina de f, el desplazamiento tiende al de su
            // vértice (todas las caras del vértice convergen al mismo nodo).
            let (cv, rho, rad) = face_corners[f]
                .iter()
                .map(|&(v, pv, rad)| (v, (p - pv).norm(), rad))
                .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
                .unwrap();
            let wt = if rad > 0.0 { (rho / rad).min(1.0) } else { 1.0 };
            let d = vdisp[cv] + (d - vdisp[cv]) * wt;
            disp += d;
        }
        disp /= fs.len() as f64;
        let f0 = fs[0];
        let xy = maps[f0].apply(p) + disp;
        let z = if is_vertex(p) {
            node_kind[i] = 3;
            fs.iter().map(|&f| hts.h(f, p)).sum::<f64>() / fs.len() as f64
        } else if let Some(bi) = on_fold {
            node_kind[i] = 2;
            let bf = &bands[bi].faces;
            0.5 * (hts.h(bf[0], p) + hts.h(bf[1], p))
        } else if let Some((rr, bi, f)) = wall {
            node_kind[i] = 1;
            let bnd = &bands[bi];
            // proyección al pliegue
            let (bi2, pa, nrm, _, _) = face_edges[f].iter().copied().find(|e| e.0 == bi).unwrap();
            let t = (p - pa).dot(&nrm).max(0.0);
            let pp = p - nrm * t;
            let zm = 0.5 * (hts.h(bnd.faces[0], pp) + hts.h(bnd.faces[1], pp));
            zm + (hts.h(f, p) - zm) * rr
        } else {
            if in_band {
                node_kind[i] = 1;
            }
            hts.h(f0, p)
        };
        x[i] = Point3::new(xy.x, xy.y, z);
    }
    let build_ms = t0.elapsed().as_secs_f64() * 1e3;
    let folds = bands.iter().filter(|b| b.kind == EKind::Fold).count();
    let rmax = bands.iter().map(|b| b.r).fold(0.0, f64::max);
    let depth_max = bands.iter().map(|b| b.enclosed_by.len()).max().unwrap_or(0);
    log.push_str(&format!(
        "   bandas: {} pliegues plegados, {} bordes; relaciones de envoltura {}, envolventes máx por arista {}; retranqueo máx {:.1}τ; Δz máx de pliegue {:.1}τ; franjas acotadas por la cara {}; vértices metidos en un pliegue {}; envueltos por un cono: vértices {}, aristas {}, conflictos {}\n",
        folds,
        nb - folds,
        n_encl,
        depth_max,
        rmax / tau,
        bands.iter().map(|b| b.dz_max).fold(0.0, f64::max) / tau,
        n_clamped,
        n_vencl,
        n_pt_v,
        n_pt_e,
        n_pt_conf
    ));
    Some(Thick {
        paper: m.paper.clone(),
        tris,
        tri_face: m.tri_face.clone(),
        node_faces: m.node_faces.clone(),
        x,
        x_old,
        bands,
        node_kind,
        log,
        split_stats,
        build_ms,
        nonmanifold: m.nonmanifold_edges,
        failed_cells: m.failed_cells,
    })
}

// ------------------------------------------------------------------ medidas

pub struct Gate {
    pub close_raw: usize,
    pub close_paper: usize,
    pub close: usize,
    pub close_pairs: Vec<engine::ccd::Contact>,
    pub moller: usize,
    pub moller_pairs: Vec<(usize, usize)>,
    pub coincident: usize,
    pub min_gap: f64,
    pub strain_all: (f64, f64, f64),
    pub strain_big: (f64, f64, f64),
    pub rms_old: f64,
    pub dmax_old: f64,
    pub height: f64,
    pub height_old: f64,
}

fn p3(p: Point2<f64>) -> Point3<f64> {
    Point3::new(p.x, p.y, 0.0)
}

fn contact_dist(kind: ContactKind, n: [usize; 4], x: &[Point3<f64>]) -> f64 {
    let [i, j, k, l] = n;
    match kind {
        ContactKind::VertexFace => point_triangle_gap(&x[i], &x[j], &x[k], &x[l]),
        ContactKind::EdgeEdge => segment_segment_gap(&x[i], &x[j], &x[k], &x[l]),
    }
}

fn strain_stats(edges: &[(usize, usize, f64)], x: &[Point3<f64>], min_len: f64) -> (f64, f64, f64) {
    let mut v: Vec<f64> = edges
        .iter()
        .filter(|e| e.2 >= min_len)
        .map(|&(a, b, lp)| ((x[a] - x[b]).norm() - lp).abs() / lp)
        .collect();
    if v.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let p99 = v[((v.len() as f64 * 0.99) as usize).min(v.len() - 1)];
    let frac = v.iter().filter(|&&s| s > 0.005).count() as f64 / v.len() as f64;
    (*v.last().unwrap(), p99, frac)
}

pub fn edges_of(tris: &[[usize; 3]], paper: &[Point2<f64>]) -> Vec<(usize, usize, f64)> {
    let mut em: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for t in tris {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            em.insert((a.min(b), a.max(b)), (paper[a] - paper[b]).norm());
        }
    }
    em.into_iter().map(|((a, b), l)| (a, b, l)).collect()
}

pub fn measure(ctx: &Ctx, th: &Thick, c: f64) -> Gate {
    let tau = ctx.thickness;
    let reference: Vec<Point3<f64>> = th.paper.iter().map(|&p| p3(p)).collect();
    let cm = CollisionMesh::from_triangles(th.tris.clone(), &reference);
    let x = &th.x;
    let raw = active_contacts(&cm, x, c * tau);
    let close_raw = raw.len();
    let close_paper = raw.iter().filter(|ct| contact_dist(ct.kind, ct.nodes, &reference) >= c * tau).count();
    // Fuera los pares que están a menos de c·τ TAMBIÉN en el papel: vecinos por la superficie,
    // no pueden separarse más de lo que distan en el papel.
    let close_pairs: Vec<_> = raw
        .into_iter()
        .filter(|ct| { let dp = contact_dist(ct.kind, ct.nodes, &reference); dp >= c * tau && contact_dist(ct.kind, ct.nodes, x) < 0.5 * dp })
        .collect();
    let close = close_pairs.len();
    let wide = active_contacts(&cm, x, 4.0 * tau);
    let min_gap = wide
        .iter()
        .filter(|ct| { let dp = contact_dist(ct.kind, ct.nodes, &reference); dp >= c * tau && contact_dist(ct.kind, ct.nodes, x) < 0.5 * dp })
        .map(|ct| contact_dist(ct.kind, ct.nodes, x))
        .fold(f64::INFINITY, f64::min);
    let moller_pairs = pen_pairs(&th.tris, x);
    let moller = moller_pairs.len();
    let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    let cs = 1e-9 * ctx.d;
    let mut coincident = 0;
    for (i, p) in x.iter().enumerate() {
        let k = ((p.x / cs).floor() as i64, (p.y / cs).floor() as i64, (p.z / cs).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(l) = grid.get(&(k.0 + dx, k.1 + dy, k.2 + dz)) {
                        coincident += l.iter().filter(|&&j| (x[j] - p).norm() < cs).count();
                    }
                }
            }
        }
        grid.entry(k).or_default().push(i);
    }
    let edges = edges_of(&th.tris, &th.paper);
    let strain_all = strain_stats(&edges, x, 0.0);
    let strain_big = strain_stats(&edges, x, 1e-3 * ctx.d);
    let n = x.len() as f64;
    let rms_old = (x.iter().zip(&th.x_old).map(|(a, b)| (a - b).norm_squared()).sum::<f64>() / n).sqrt() / ctx.d;
    let dmax_old = x.iter().zip(&th.x_old).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max) / tau;
    let zr = |v: &[Point3<f64>]| {
        let lo = v.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        let hi = v.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
        (hi - lo) / tau
    };
    Gate {
        close_raw,
        close_paper,
        close,
        close_pairs,
        moller,
        moller_pairs,
        coincident,
        min_gap: min_gap / tau,
        strain_all,
        strain_big,
        rms_old,
        dmax_old,
        height: zr(x),
        height_old: zr(&th.x_old),
    }
}

/// Clase de un par culpable según sus nodos: vértice > pliegue > franja > interior.
fn classify(th: &Thick, n: [usize; 4]) -> usize {
    let k = n.iter().map(|&v| th.node_kind[v]).max().unwrap();
    k as usize
}

fn report(name: &str, ctx: &Ctx, th: &Thick, g: &Gate, c: f64, log: &mut String) {
    let nan = th.x.iter().filter(|p| !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite())).count();
    if nan > 0 {
        log.push_str(&format!("   AVISO: {nan} nodos con posición NO finita (se cuentan como estirado NaN)
"));
    }
    let mut cls = [0usize; 4];
    for ct in &g.close_pairs {
        cls[classify(th, ct.nodes)] += 1;
    }
    log.push_str(&format!(
        "   PUERTA {name} (c={c}): pares < c·τ {} (sin filtrar {}, solo papel ≥ c·τ {}; por clase: interior {}, franja {}, pliegue {}, vértice {}); Möller {}; nodos coincidentes {}; distancia mínima {:.3}τ; estirado todas máx {:.2}% p99 {:.2}% (>0,5%: {:.1}%), aristas ≥1e-3·D máx {:.2}% p99 {:.2}% (>0,5%: {:.1}%); desviación a la figura actual RMS {:.4}%·D, máx {:.1}τ; altura de la pila {:.1}τ (actual {:.1}τ); {} nodos / {} tri (actual {} nodos / {} tri); no conformes {}, celdas fallidas {}; construir {:.0} ms\n",
        g.close,
        g.close_raw,
        g.close_paper,
        cls[0],
        cls[1],
        cls[2],
        cls[3],
        g.moller,
        g.coincident,
        g.min_gap,
        100.0 * g.strain_all.0,
        100.0 * g.strain_all.1,
        100.0 * g.strain_all.2,
        100.0 * g.strain_big.0,
        100.0 * g.strain_big.1,
        100.0 * g.strain_big.2,
        100.0 * g.rms_old,
        g.dmax_old,
        g.height,
        g.height_old,
        th.x.len(),
        th.tris.len(),
        ctx.final_fig.stats.nodes,
        ctx.final_fig.stats.triangles,
        th.nonmanifold,
        th.failed_cells,
        th.build_ms
    ));
}

/// Tres paneles: vista superior de la figura, patrón (papel) y vista isométrica; triángulos de
/// pares culpables (cerca o Möller) en rojo.
fn draw(path: &str, th: &Thick, g: &Gate) {
    let mut hot = std::collections::BTreeSet::new();
    let mut hot_nodes = std::collections::BTreeSet::new();
    for ct in &g.close_pairs {
        for &v in &ct.nodes {
            hot_nodes.insert(v);
        }
    }
    for &(a, b) in &g.moller_pairs {
        hot.insert(a);
        hot.insert(b);
    }
    for (ti, t) in th.tris.iter().enumerate() {
        if t.iter().filter(|v| hot_nodes.contains(v)).count() >= 2 {
            hot.insert(ti);
        }
    }
    let x = &th.x;
    let mut panels = Vec::new();
    let views: [Box<dyn Fn(usize) -> Point2<f64>>; 3] = [
        Box::new(|v| Point2::new(x[v].x, x[v].y)),
        Box::new(|v| th.paper[v]),
        Box::new(|v| Point2::new(x[v].x - 0.5 * x[v].y, 0.35 * x[v].y + 0.8 * x[v].z * 30.0 + 0.2 * x[v].x)),
    ];
    for (k, view) in views.iter().enumerate() {
        let mut order: Vec<usize> = (0..th.tris.len()).collect();
        if k != 1 {
            let zz: Vec<f64> = th.tris.iter().map(|t| t.iter().map(|&v| x[v].z).sum::<f64>()).collect();
            order.sort_by(|a, b| zz[*a].partial_cmp(&zz[*b]).unwrap());
        }
        let mut pan = Panel { fills: Vec::new(), segs: Vec::new() };
        for &ti in &order {
            let t = th.tris[ti];
            let col = if hot.contains(&ti) {
                [230, 30, 30, 255]
            } else {
                let s = (th.tri_face[ti] * 37 % 100) as u8;
                [150 + s / 2, 180 + s / 3, 230, 255]
            };
            pan.fills.push((t.iter().map(|&v| view(v)).collect(), col));
        }
        for &ti in &order {
            let t = th.tris[ti];
            for e in 0..3 {
                pan.segs.push((view(t[e]), view(t[(e + 1) % 3]), [40, 40, 40, 70], 0.4));
            }
        }
        panels.push(pan);
    }
    draw_panels(path, &panels, 3, 700);
}

#[test]
#[ignore = "spike F4-T1c: figura sin pellizcos"]
fn spike_figura_sin_pellizcos() {
    std::fs::create_dir_all(OUT).ok();
    let o = Opts::from_env();
    for (name, cp) in cases() {
        let mut log = String::new();
        let Some(ctx) = prepare(&name, &cp) else { continue };
        log.push_str(&format!("== {name}: D={:.4}, τ={:.3e} ({:.2e}·D); opciones {o:?}\n", ctx.d, ctx.thickness, ctx.thickness / ctx.d));
        let Some(th) = build_thick(&ctx, &o) else { continue };
        log.push_str(&format!("   {}\n", th.split_stats));
        log.push_str(&th.log);
        let g = measure(&ctx, &th, o.c);
        report(&name, &ctx, &th, &g, o.c, &mut log);
        if std::env::var("SHOW").is_ok() {
            for ct in g.close_pairs.iter().step_by((g.close_pairs.len() / 12).max(1)).take(12) {
                let f = |v: usize| format!("n{v}[k{} {:?} papel {:.4},{:.4} z {:.2}τ]", th.node_kind[v], th.node_faces[v], th.paper[v].x, th.paper[v].y, th.x[v].z / ctx.thickness);
                let [i, j, k, l] = ct.nodes;
                log.push_str(&format!("     cerca {:?} d={:.3}τ: {} | {} {} {}\n", ct.kind, contact_dist(ct.kind, ct.nodes, &th.x) / ctx.thickness, f(i), f(j), f(k), f(l)));
            }
        }
        if std::env::var("DIAG").is_ok() {
            let tau = ctx.thickness;
            let f = |v: usize| format!("n{v}[k{} {:?} papel {:.4},{:.4} xyz {:.4},{:.4},{:.2}τ]", th.node_kind[v], th.node_faces[v], th.paper[v].x, th.paper[v].y, th.x[v].x, th.x[v].y, th.x[v].z / tau);
            let mut mc = [0usize; 4];
            for &(a, b) in &g.moller_pairs {
                let k = th.tris[a].iter().chain(th.tris[b].iter()).map(|&v| th.node_kind[v]).max().unwrap();
                mc[k as usize] += 1;
            }
            log.push_str(&format!("   Möller por clase (máx de los 6 nodos): interior {}, franja {}, pliegue {}, vértice {}\n", mc[0], mc[1], mc[2], mc[3]));
            for &(a, b) in g.moller_pairs.iter().step_by((g.moller_pairs.len() / 8).max(1)).take(8) {
                let (ta, tb) = (th.tris[a], th.tris[b]);
                log.push_str(&format!("     Möller cara {} vs {}: {} {} {} | {} {} {}\n", th.tri_face[a], th.tri_face[b], f(ta[0]), f(ta[1]), f(ta[2]), f(tb[0]), f(tb[1]), f(tb[2])));
            }
            let edges = edges_of(&th.tris, &th.paper);
            let mut es: Vec<(f64, usize, usize, f64)> = edges
                .iter()
                .filter(|e| e.2 >= 1e-3 * ctx.d)
                .map(|&(a, b, lp)| (((th.x[a] - th.x[b]).norm() - lp) / lp, a, b, lp))
                .collect();
            es.sort_by(|p, q| q.0.abs().partial_cmp(&p.0.abs()).unwrap());
            for &(s, a, b, lp) in es.iter().take(8) {
                log.push_str(&format!("     estirado {:+.2}% largo {:.1}τ: {} — {}\n", 100.0 * s, lp / tau, f(a), f(b)));
            }
        }
        print!("{log}");
        let tag = std::env::var("TAG").unwrap_or("figura".into());
        draw(&format!("{OUT}\\{name}_{tag}.png"), &th, &g);
    }
}
