//! SPIKE `solapa-desplegada` (MEDIDA, no producción): la etapa de un pliegue INVERTIDO partida en
//! dos tramos por un hito intermedio NO plano, la SOLAPA ABIERTA.
//!
//! Hipótesis: en un pliegue invertido el papel se atraviesa porque el resolvedor va directo de un
//! hito plano al siguiente y la punta cruza las capas de la solapa. En el papel real la solapa se
//! abre (sus dos mitades se separan), la punta se invierte y la solapa se cierra. En el vértice de
//! grado 4 del lomo, el pliegue invertido RÍGIDO solo pasa por el estado desplegado del vértice:
//! las dos ramas de su espacio de configuraciones (la solapa sin invertir y la invertida) se
//! cruzan en el plano. Se parte la etapa en
//!
//! * tramo B: hito MÁS plegado (`hi`) → `O` (la solapa abierta);
//! * tramo A: `O` → hito MENOS plegado (`lo`);
//!
//! con `O` = `lo` con el LOMO de la solapa (los pliegues de `X` que se invierten y su
//! continuación colineal fuera de `X`) a `(1 − open)·θ_lo` y lo demás en sus ángulos de `lo`. `O`
//! se CALCULA marchando cuasiestáticamente desde `lo` (el tramo A recorrido al revés).

use super::math::{self, Skyline, V3};
use super::measure;
use super::mesh::{HKind, Hinge, SimMesh};
use super::model::{Model, Params, Relax};
use super::stage::{build_stage_mesh, strain_motion_p99};
use super::{FoldTrack, FLAT_RMS_MAX};
use crate::cp::CreasePattern;
use crate::flat_figure::FinalFigure;
use crate::flat_layers::job::LayerParams;
use crate::flat_milestones::{Ctx, Milestone, MilestoneChain, Operation, OperationKind};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Instant;

const POLISH_STEPS: u32 = 400;
const APPROACH_FROM: f64 = 0.5;
const APPROACH_LEVELS: usize = 21;
const APPROACH_ITERS: usize = 40;

fn approach_k(level: usize) -> f64 {
    1e-8 * 10f64.powf(level as f64 / 2.0)
}

/// Qué es el «lomo» que se abre en `O`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpineMode {
    /// Solo los pliegues de `X` que se invierten (`op.flipped`).
    Flipped,
    /// Los invertidos y su continuación colineal fuera de `X` en los vértices de la recta (un
    /// pliegue por vértice).
    FlippedAndNext,
    /// Los invertidos y TODA la cadena colineal de su continuación fuera de `X`, mientras siga
    /// plegada en `lo` y con la misma asignación.
    FlippedAndChain,
    /// ESTRELLA de la recta: todo pliegue plegado en `lo` que toca un vértice de la recta (dentro
    /// y fuera de `X`): cada vértice de la recta pasa por su estado desplegado y las capas de la
    /// solapa se abren en abanico.
    LineStar,
}

/// Largo del segmento en que se cortan dos triángulos (0 si no se cortan).
fn cut_length(t0: [V3; 3], t1: [V3; 3]) -> f64 {
    let n0 = (t0[1] - t0[0]).cross(&(t0[2] - t0[0]));
    let n1 = (t1[1] - t1[0]).cross(&(t1[2] - t1[0]));
    let d = n0.cross(&n1);
    if d.norm() < 1e-300 {
        return 0.0;
    }
    // intervalo (en la dirección d) del triángulo `t` cortado por el plano (n, p)
    let span = |t: &[V3; 3], n: &V3, p: &V3| -> Option<(f64, f64)> {
        let s: Vec<f64> = t.iter().map(|q| n.dot(&(q - p))).collect();
        let mut pts: Vec<f64> = Vec::new();
        for i in 0..3 {
            let j = (i + 1) % 3;
            if s[i] == 0.0 {
                pts.push(d.dot(&t[i]));
            }
            if (s[i] < 0.0 && s[j] > 0.0) || (s[i] > 0.0 && s[j] < 0.0) {
                let w = s[i] / (s[i] - s[j]);
                pts.push(d.dot(&(t[i] + (t[j] - t[i]) * w)));
            }
        }
        if pts.len() < 2 {
            return None;
        }
        let lo = pts.iter().copied().fold(f64::MAX, f64::min);
        let hi = pts.iter().copied().fold(f64::MIN, f64::max);
        Some((lo, hi))
    };
    let (Some(a), Some(b)) = (span(&t0, &n1, &t1[0]), span(&t1, &n0, &t0[0])) else { return 0.0 };
    ((a.1.min(b.1) - a.0.max(b.0)) / d.norm()).max(0.0)
}

/// Triángulos distintos en pares que se atraviesan con corte > `tau`.
fn deep_triangles(tris: &[[usize; 3]], x: &[V3], tau: f64) -> usize {
    let mut v: Vec<usize> = measure::penetrating_pairs(tris, x)
        .into_iter()
        .filter(|&(a, b)| {
            let (ta, tb) = (tris[a], tris[b]);
            cut_length([x[ta[0]], x[ta[1]], x[ta[2]]], [x[tb[0]], x[tb[1]], x[tb[2]]]) > tau
        })
        .flat_map(|(a, b)| [a, b])
        .collect();
    v.sort_unstable();
    v.dedup();
    v.len()
}

/// Opciones de la medida.
#[derive(Clone, Copy, Debug)]
pub struct OpenFlapOpts {
    /// Fracción de apertura del lomo: 1 = lomo a 0 (cada mitad gira π/2), 0,5 = lomo a ±π/2.
    pub open: f64,
    pub spine: SpineMode,
    /// Variante del tramo B: los objetivos de `O` son los ángulos MEDIDOS en `O` (incluidas las
    /// bisagras de cara) si `true`; si `false`, los objetivos nominales (lomo a `(1−open)·θ_lo`, el
    /// resto `θ_lo`).
    pub measured_targets: bool,
}

/// Lo medido en un tramo.
#[derive(Clone, Debug, Default)]
pub struct SegReport {
    pub name: String,
    pub frames: usize,
    /// RMS (fracción de D) del final del tramo a su destino, tras alinear.
    pub rms_end: f64,
    /// Si hubo acercamiento, a qué distancia empezó.
    pub approached: Option<f64>,
    pub pen_frames: usize,
    pub pen_peak: usize,
    pub pen_end: usize,
    pub pen_start: usize,
    /// Lo mismo contando solo los pares con corte > τ (grosor / D).
    pub deep_frames: usize,
    pub deep_peak: usize,
    pub deep_end: usize,
    /// Máximo sobre fotogramas del p99 del estirado propio del movimiento.
    pub strain_p99: f64,
    pub disp_max: f64,
    pub secs: f64,
    pub lm_steps: u64,
    pub unconverged: u32,
}

impl SegReport {
    pub fn line(&self) -> String {
        format!(
            "{:<14} fot {:>4} | rms fin {:.2e} {} | trasp {:>4}/{:<4} ({:>5.1} %) pico {:>4} ini {:>3} fin {:>3} | prof {:>4} ({:>5.1} %) pico {:>4} fin {:>3} | estir p99 {:.2e} | salto {:.2e} | {:>6.1} s | pasos {} sinconv {}",
            self.name,
            self.frames,
            self.rms_end,
            if self.rms_end <= FLAT_RMS_MAX { "LLEGA" } else { "NO   " },
            self.pen_frames,
            self.frames,
            100.0 * self.pen_frames as f64 / self.frames.max(1) as f64,
            self.pen_peak,
            self.pen_start,
            self.pen_end,
            self.deep_frames,
            100.0 * self.deep_frames as f64 / self.frames.max(1) as f64,
            self.deep_peak,
            self.deep_end,
            self.strain_p99,
            self.disp_max,
            self.secs,
            self.lm_steps,
            self.unconverged,
        ) + &match self.approached {
            Some(a) => format!(" | acerc. desde {a:.2e}"),
            None => String::new(),
        }
    }
}

/// Resultado de una etapa: el directo (como la producción) y los tramos con `O`.
#[derive(Clone, Debug, Default)]
pub struct OpenFlapReport {
    pub describe: String,
    pub direct: Option<SegReport>,
    pub seg_a: Option<SegReport>,
    pub seg_b: Option<SegReport>,
    /// Los dos tramos unidos (hi → O → lo).
    pub total: Option<SegReport>,
    /// Pares que se atraviesan en `O`, y su RMS a `lo`.
    pub o_pen: usize,
    pub o_rms_lo: f64,
    pub o_deep: usize,
    pub tau: f64,
    pub spine_creases: Vec<usize>,
    /// Bisagras del lomo y su |θ| medio en `lo`, objetivo en `O` y alcanzado en `O` (rad).
    pub spine_angles: (usize, f64, f64, f64),
}

fn clone_mesh(m: &SimMesh) -> SimMesh {
    SimMesh {
        d: m.d,
        paper: m.paper.clone(),
        tris: m.tris.clone(),
        tri_face: m.tri_face.clone(),
        edges: m.edges.clone(),
        hinges: m.hinges.clone(),
        fig: m.fig.clone(),
        lo: m.lo.clone(),
        nonmanifold_edges: m.nonmanifold_edges,
    }
}

struct Marched {
    frames: Vec<(f64, Vec<V3>)>,
    steps: u64,
    unconv: u32,
    approached: Option<f64>,
}

fn angles_near(mesh: &SimMesh, x: &[V3], refa: impl Fn(&Hinge) -> f64) -> Vec<f64> {
    mesh.hinges
        .iter()
        .map(|h| match math::dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) {
            Some((t, _)) => math::unwrap(t, refa(h)),
            None => refa(h),
        })
        .collect()
}

/// Marcha cuasiestática de `t = 1` (`mesh.fig`) a `t = 0` con la política de la producción
/// (paso adaptativo, iterados como fotogramas en los saltos), afinado final y, si `target` y el
/// afinado se queda lejos, acercamiento con muelle.
fn march(mesh: Arc<SimMesh>, target: Option<&[V3]>) -> Marched {
    let mut model = Model::new(Arc::clone(&mesh), Params::staged());
    let mut sky = Skyline::new(mesh.paper.len(), &model.adjacency());
    let (dmax, dtmin, dt0) = (model.p.dmax, model.p.dtmin, model.p.dt0);
    let mut x = mesh.fig.clone();
    let mut cur = angles_near(&mesh, &x, |h| h.theta_fig);
    let mut frames = vec![(1.0, x.clone())];
    let (mut t, mut dt) = (1.0f64, dt0);
    let (mut steps, mut unconv) = (0u64, 0u32);
    while t > 1e-12 {
        let tn = if t <= dt + 1e-12 { 0.0 } else { t - dt };
        let mut r = Relax::start(&model, x.clone(), cur.clone(), tn);
        while !r.finished(&model) {
            r.step(&model, &mut sky);
            steps += 1;
        }
        let disp = measure::max_displacement(&r.x, &x);
        if disp > dmax && dt > dtmin * 1.0001 {
            dt *= 0.5;
            continue;
        }
        if r.gmax > 1e-6 {
            unconv += 1;
        }
        if disp > dmax {
            let mut last = x.clone();
            for p in &r.path {
                if measure::max_displacement(p, &last) >= 0.5 * dmax {
                    frames.push((tn, p.clone()));
                    last = p.clone();
                }
            }
        }
        x = r.x;
        cur = r.cur;
        t = tn;
        frames.push((tn, x.clone()));
        if disp < 0.35 * dmax {
            dt = (dt * 2.0).min(dt0);
        }
    }
    // afinado en la rama del destino
    let mut path: Vec<Vec<V3>> = Vec::new();
    let polish = |model: &Model, sky: &mut Skyline, x: Vec<V3>, steps: &mut u64, path: &mut Vec<Vec<V3>>| {
        let cur = angles_near(&model.mesh, &x, |h| model.target(h, 0.0));
        let mut r = Relax::start(model, x, cur, 0.0);
        let mut extra = 0u32;
        loop {
            let go = !r.finished(model) || (r.gmax > model.p.gtol && extra < POLISH_STEPS);
            if !go {
                break;
            }
            if r.finished(model) {
                path.append(&mut r.path);
                r = Relax::start(model, r.x.clone(), r.cur.clone(), 0.0);
            }
            r.step(model, sky);
            *steps += 1;
            extra += 1;
            if extra > POLISH_STEPS {
                break;
            }
        }
        path.append(&mut r.path);
        r.x
    };
    let mut xe = polish(&model, &mut sky, x.clone(), &mut steps, &mut path);
    let mut approached = None;
    if let Some(tg) = target {
        let off = measure::rms_aligned(&xe, tg);
        if off > APPROACH_FROM * FLAT_RMS_MAX {
            if let Some((rot, tr)) = measure::kabsch(tg, &xe) {
                approached = Some(off);
                let anchor: Vec<V3> = tg.iter().map(|p| rot * p + tr).collect();
                model.p.iters = APPROACH_ITERS;
                for level in 0..APPROACH_LEVELS {
                    model.anchor = Some((anchor.clone(), approach_k(level)));
                    let cur = angles_near(&mesh, &xe, |h| model.target(h, 0.0));
                    let mut r = Relax::start(&model, xe.clone(), cur, 0.0);
                    while !r.finished(&model) {
                        r.step(&model, &mut sky);
                        steps += 1;
                    }
                    path.append(&mut r.path);
                    xe = r.x;
                }
                model.anchor = None;
                model.p.iters = Params::staged().iters;
                xe = polish(&model, &mut sky, xe, &mut steps, &mut path);
            }
        }
    }
    if measure::max_displacement(&xe, &x) > 1e-9 {
        let mut last = x.clone();
        for p in &path {
            if measure::max_displacement(p, &last) >= 0.5 * dmax {
                frames.push((0.0, p.clone()));
                last = p.clone();
            }
        }
        frames.push((0.0, xe));
    }
    Marched { frames, steps, unconv, approached }
}

/// Medidas de un tramo (fotogramas en orden de cálculo, `t` de 1 a 0).
fn report(name: &str, mesh: &SimMesh, m: &Marched, dest: &[V3], secs: f64, tau: f64) -> SegReport {
    let power = Params::staged().power;
    let mut r = SegReport { name: name.into(), frames: m.frames.len(), secs, ..Default::default() };
    for (k, (t, x)) in m.frames.iter().enumerate() {
        let pen = measure::penetrating_triangles(&mesh.tris, x).len();
        if pen > 0 {
            r.pen_frames += 1;
            let deep = deep_triangles(&mesh.tris, x, tau);
            if deep > 0 {
                r.deep_frames += 1;
            }
            r.deep_peak = r.deep_peak.max(deep);
            if k + 1 == m.frames.len() {
                r.deep_end = deep;
            }
        }
        r.pen_peak = r.pen_peak.max(pen);
        if k == 0 {
            r.pen_start = pen;
        }
        if k + 1 == m.frames.len() {
            r.pen_end = pen;
        }
        if k > 0 && k + 1 < m.frames.len() {
            r.strain_p99 = r.strain_p99.max(strain_motion_p99(mesh, x, *t, power, 1e-3));
        }
        if k > 0 {
            r.disp_max = r.disp_max.max(measure::max_displacement(x, &m.frames[k - 1].1));
        }
    }
    r.rms_end = measure::rms_aligned(&m.frames.last().expect("fotogramas").1, dest);
    r.approached = m.approached;
    r.lm_steps = m.steps;
    r.unconverged = m.unconv;
    r
}

fn collinear_next(ctx: &Ctx, v: usize, from: usize, xface: &[bool], lo: &Milestone) -> Option<usize> {
    let cp = &ctx.cp;
    let other = |c: usize| if cp.creases[c].v0 == v { cp.creases[c].v1 } else { cp.creases[c].v0 };
    let pv = cp.vertices[v].position;
    let df = (cp.vertices[other(from)].position - pv).normalize();
    let mut best: Option<(f64, usize)> = None;
    for (c, cr) in cp.creases.iter().enumerate() {
        if c == from || (cr.v0 != v && cr.v1 != v) || !lo.assignment[c].is_fold() {
            continue;
        }
        if ctx.crease_faces[c].iter().any(|&f| xface[f]) {
            continue;
        }
        let dg = (cp.vertices[other(c)].position - pv).normalize();
        let cos = df.dot(&dg);
        if cos < -1.0 + 1e-6 && best.is_none_or(|b| cos < b.0) {
            best = Some((cos, c));
        }
    }
    best.map(|b| b.1)
}

/// El lomo que se abre en `O`.
fn spine_of(ctx: &Ctx, lo: &Milestone, op: &Operation, mode: SpineMode) -> BTreeSet<usize> {
    let cp = &ctx.cp;
    let nf = cp.faces.len();
    let mut xface = vec![false; nf];
    for &f in &op.faces {
        xface[f] = true;
    }
    let line_v: BTreeSet<usize> =
        op.creases.iter().flat_map(|&c| [cp.creases[c].v0, cp.creases[c].v1]).collect();
    let mut s: BTreeSet<usize> = op.flipped.iter().copied().collect();
    if mode == SpineMode::Flipped {
        return s;
    }
    if mode == SpineMode::LineStar {
        for (c, cr) in cp.creases.iter().enumerate() {
            if lo.assignment[c].is_fold() && (line_v.contains(&cr.v0) || line_v.contains(&cr.v1)) {
                s.insert(c);
            }
        }
        return s;
    }
    for &f in &op.flipped {
        for v in [cp.creases[f].v0, cp.creases[f].v1] {
            if !line_v.contains(&v) {
                continue;
            }
            let Some(g) = collinear_next(ctx, v, f, &xface, lo) else { continue };
            s.insert(g);
            if mode == SpineMode::FlippedAndChain {
                let (mut prev, mut at) = (g, if cp.creases[g].v0 == v { cp.creases[g].v1 } else { cp.creases[g].v0 });
                while let Some(n) = collinear_next(ctx, at, prev, &xface, lo) {
                    if lo.assignment[n] != lo.assignment[g] || !s.insert(n) {
                        break;
                    }
                    at = if cp.creases[n].v0 == at { cp.creases[n].v1 } else { cp.creases[n].v0 };
                    prev = n;
                }
            }
        }
    }
    s
}

/// Descripción de la operación invertida (para elegir el lomo).
fn describe(ctx: &Ctx, lo: &Milestone, hi: &Milestone, op: &Operation) -> String {
    let cp = &ctx.cp;
    let mut out = String::new();
    let p = |v: usize| cp.vertices[v].position;
    let _ = writeln!(
        out,
        "op {:?}: recta {:?}, |X| = {} caras de {}, invertidos {:?}",
        op.kind,
        op.creases,
        op.faces.len(),
        cp.faces.len(),
        op.flipped
    );
    let xs: BTreeSet<usize> = op.faces.iter().copied().collect();
    for &c in op.flipped.iter().chain(&op.creases) {
        let cr = &cp.creases[c];
        let _ = writeln!(
            out,
            "  pliegue {c}: ({:.4},{:.4})-({:.4},{:.4}) lo {:?} hi {:?} caras {:?} enX {:?}",
            p(cr.v0).x,
            p(cr.v0).y,
            p(cr.v1).x,
            p(cr.v1).y,
            lo.assignment[c],
            hi.assignment[c],
            ctx.crease_faces[c],
            ctx.crease_faces[c].iter().map(|f| xs.contains(f)).collect::<Vec<_>>()
        );
    }
    for mode in [SpineMode::FlippedAndNext, SpineMode::FlippedAndChain] {
        let s = spine_of(ctx, lo, op, mode);
        let _ = writeln!(out, "  lomo {mode:?}: {s:?}");
    }
    out
}

/// Describe las operaciones invertidas de una cadena.
pub fn describe_chain(cp: &CreasePattern, fig: &FinalFigure, chain: &MilestoneChain) -> String {
    let ctx = Ctx::new(cp, fig.figure.thickness, LayerParams::default().rel_tolerance);
    let mut out = String::new();
    for i in 0..chain.milestones.len().saturating_sub(1) {
        let (lo, hi) = (&chain.milestones[i], &chain.milestones[i + 1]);
        let Some(op) = lo.op.as_ref() else { continue };
        let _ = writeln!(
            out,
            "etapa {} (barra; i = {i}): {} -> {} plegados, {:?}",
            i + 1,
            lo.folded().len(),
            hi.folded().len(),
            op.kind
        );
        if op.kind == OperationKind::Inverted {
            out += &describe(&ctx, lo, hi, op);
        }
    }
    out
}

/// Traspaso de una pista: (fotogramas con traspaso, pico de triángulos, final).
pub fn track_penetration(track: &FoldTrack) -> (usize, usize, usize) {
    let tris: Vec<[usize; 3]> =
        track.triangles.iter().map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect();
    let (mut n, mut peak, mut last) = (0, 0, 0);
    for k in 0..track.frame_count() {
        let f = track.frame(k);
        let x: Vec<V3> = f
            .chunks(3)
            .map(|c| V3::new(f64::from(c[0]), f64::from(c[1]), f64::from(c[2])))
            .collect();
        let p = measure::penetrating_triangles(&tris, &x).len();
        if p > 0 {
            n += 1;
        }
        peak = peak.max(p);
        last = p;
    }
    (n, peak, last)
}

/// Mide la etapa `i` de la cadena (de `hi = i + 1` a `lo = i`): el directo y, si es invertida,
/// los dos tramos con la solapa abierta.
pub fn probe_open_flap(
    cp: &CreasePattern,
    fig: &FinalFigure,
    chain: &MilestoneChain,
    i: usize,
    opts: OpenFlapOpts,
    with_direct: bool,
) -> OpenFlapReport {
    let ctx = Ctx::new(cp, fig.figure.thickness, LayerParams::default().rel_tolerance);
    let (hi, lo) = (&chain.milestones[i + 1], &chain.milestones[i]);
    let mut rep = OpenFlapReport::default();
    let Some(op) = lo.op.as_ref() else { return rep };
    rep.describe = describe(&ctx, lo, hi, op);
    let mesh = Arc::new(build_stage_mesh(&ctx, hi, lo).expect("malla de etapa"));
    let x_lo = mesh.lo.clone().expect("lo");
    let tau = fig.figure.thickness / mesh.d;
    rep.tau = tau;
    if with_direct {
        let t0 = Instant::now();
        let m = march(Arc::clone(&mesh), Some(&x_lo));
        rep.direct = Some(report("directo", &mesh, &m, &x_lo, t0.elapsed().as_secs_f64(), tau));
    }
    // el lomo
    let spine = spine_of(&ctx, lo, op, opts.spine);
    rep.spine_creases = spine.iter().copied().collect();
    let theta_o = |h: &Hinge| match h.kind {
        HKind::Crease(c) if spine.contains(&c) => (1.0 - opts.open) * h.theta_lo,
        _ => h.theta_lo,
    };
    // tramo A al revés: de lo (t = 1) a O (t = 0)
    let t0 = Instant::now();
    let mut ma = clone_mesh(&mesh);
    ma.fig = x_lo.clone();
    ma.lo = Some(x_lo.clone());
    for e in ma.edges.iter_mut() {
        e.lf = e.ll;
    }
    for h in ma.hinges.iter_mut() {
        let tl = h.theta_lo;
        h.theta_lo = theta_o(h);
        h.theta_fig = tl;
    }
    let ma = Arc::new(ma);
    let m_a = march(Arc::clone(&ma), None);
    let x_o = m_a.frames.last().expect("O").1.clone();
    rep.o_pen = measure::penetrating_triangles(&mesh.tris, &x_o).len();
    rep.o_deep = deep_triangles(&mesh.tris, &x_o, tau);
    rep.o_rms_lo = measure::rms_aligned(&x_o, &x_lo);
    // ángulo medio del lomo: en lo, objetivo en O y alcanzado en O
    let (mut n, mut a_lo, mut a_tg, mut a_o) = (0usize, 0.0, 0.0, 0.0);
    let ang_o = angles_near(&mesh, &x_o, |h| theta_o(h));
    for (k, h) in mesh.hinges.iter().enumerate() {
        if let HKind::Crease(c) = h.kind {
            if spine.contains(&c) && h.wgt > 0.0 {
                n += 1;
                a_lo += h.theta_lo.abs();
                a_tg += theta_o(h).abs();
                a_o += ang_o[k].abs();
            }
        }
    }
    let nn = n.max(1) as f64;
    rep.spine_angles = (n, a_lo / nn, a_tg / nn, a_o / nn);
    let mut sa = report("A lo->O", &ma, &m_a, &x_o, t0.elapsed().as_secs_f64(), tau);
    sa.rms_end = measure::rms_aligned(&m_a.frames[0].1, &x_lo); // arranca en lo: 0
    // tramo B: de hi (t = 1) a O (t = 0)
    let t0 = Instant::now();
    let mut mb = clone_mesh(&mesh);
    mb.lo = Some(x_o.clone());
    let measured = angles_near(&mesh, &x_o, |h| theta_o(h));
    for (k, h) in mb.hinges.iter_mut().enumerate() {
        h.theta_lo = if opts.measured_targets { measured[k] } else { theta_o(h) };
    }
    if opts.measured_targets {
        for e in mb.edges.iter_mut() {
            e.ll = (x_o[e.a] - x_o[e.b]).norm();
        }
    }
    let mb = Arc::new(mb);
    let m_b = march(Arc::clone(&mb), Some(&x_o));
    let sb = report("B hi->O", &mb, &m_b, &x_o, t0.elapsed().as_secs_f64(), tau);
    // los dos unidos, en orden de cálculo (hi -> O -> lo): B y A al revés
    let mut frames: Vec<(f64, Vec<V3>)> = m_b.frames.iter().map(|(t, x)| (0.5 + 0.5 * t, x.clone())).collect();
    // A al revés, llevado rígidamente a donde acabó B
    let end_b = &m_b.frames.last().expect("B").1;
    let (r, tr) = measure::kabsch(&x_o, end_b).expect("kabsch");
    for (t, x) in m_a.frames.iter().rev() {
        frames.push((0.5 * (1.0 - t), x.iter().map(|p| r * p + tr).collect()));
    }
    let joined = Marched { frames, steps: m_a.steps + m_b.steps, unconv: m_a.unconv + m_b.unconv, approached: m_b.approached };
    let mut tot = report("B+A hi->lo", &mesh, &joined, &x_lo, sa.secs + sb.secs, tau);
    // el estirado propio del total no tiene un calendario único: el máximo de los dos tramos
    tot.strain_p99 = sa.strain_p99.max(sb.strain_p99);
    rep.seg_a = Some(sa);
    rep.seg_b = Some(sb);
    rep.total = Some(tot);
    rep
}
