//! SPIKE F4-T1 (opción D del cambio `estado-plano-con-capas`): plegado POR PASOS como una
//! secuencia de ESTADOS PLANOS certificados, obtenida HACIA ATRÁS desde la figura final
//! deshaciendo pliegues simples (un grupo de capas que gira 180° alrededor de una recta).
//!
//! Es un arnés de medición (`#[ignore]`), no código de producción. Vive en `figure-protocol`
//! porque es el crate que ya tiene `engine` + `formats` + `editor-core` en el mismo grafo.
//! Ver engram `sdd/estado-plano-con-capas/spike-pasos`.
#![allow(clippy::all)]

use editor_core::generators;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_diagnosis::flat_frame;
use engine::flat_figure::{
    build_flat_figure, certify_figure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams,
    FinalStatus, FlatFigure,
};
use engine::flat_layers::math::{pair_key, unpair_key};
use engine::flat_layers::state::LayerState;
use engine::flat_layers::variables::variables_of;
use engine::flat_layers::{build_overlay, FlatInput, OverlayGraph};
use nalgebra::Point2;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Instant;

pub const CRANE_DEFAULT: &str = r"C:\Users\sergi\AppData\Local\Temp\claude\f62c9a953e9d15cb\a824bb85-d622-4c5a-8251-0554ba1582c6\scratchpad\crane\crane.fold";
pub const FOLD_DIR_DEFAULT: &str = r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0";

fn gen(
    doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
) -> CreasePattern {
    doc.unwrap().to_crease_pattern().unwrap()
}

fn fold_file(path: &str) -> Option<CreasePattern> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(formats::fold::from_fold(&text).ok()?.cp)
}

pub fn cases() -> Vec<(String, CreasePattern)> {
    let only = std::env::var("CASES").unwrap_or_default();
    let keep = |n: &str| only.is_empty() || only.split(',').any(|o| o == n);
    let mut v: Vec<(String, CreasePattern)> = Vec::new();
    let crane = std::env::var("CRANE").unwrap_or(CRANE_DEFAULT.into());
    if keep("crane") {
        if let Some(cp) = fold_file(&crane) {
            v.push(("crane".into(), cp));
        }
    }
    if keep("miura_4x4") {
        v.push(("miura_4x4".into(), gen(generators::miura(4, 4, 0.9, 0.6, 0.5))));
    }
    if keep("waterbomb_3") {
        v.push(("waterbomb_3".into(), gen(generators::waterbomb(3, 1.0))));
    }
    if keep("waterbomb_5") {
        v.push(("waterbomb_5".into(), gen(generators::waterbomb(5, 1.0))));
    }
    let dir = std::env::var("ORIGAMI_FOLD_DIR").unwrap_or(FOLD_DIR_DEFAULT.into());
    for n in ["genericman16", "bookman"] {
        if keep(n) {
            if let Some(cp) = fold_file(&format!("{dir}\\{n}.fold")) {
                v.push((n.into(), cp));
            }
        }
    }
    v
}

// ------------------------------------------------------------------ geometría plana

/// Isometría afín del papel al plano plegado: `x' = m·x + t`.
#[derive(Clone, Copy, Debug)]
pub struct Aff {
    pub m: [[f64; 2]; 2],
    pub t: [f64; 2],
}

impl Aff {
    pub fn apply(&self, p: Point2<f64>) -> Point2<f64> {
        Point2::new(
            self.m[0][0] * p.x + self.m[0][1] * p.y + self.t[0],
            self.m[1][0] * p.x + self.m[1][1] * p.y + self.t[1],
        )
    }
    pub fn det(&self) -> f64 {
        self.m[0][0] * self.m[1][1] - self.m[0][1] * self.m[1][0]
    }
    pub fn inverse(&self) -> Aff {
        let d = self.det();
        let m = [
            [self.m[1][1] / d, -self.m[0][1] / d],
            [-self.m[1][0] / d, self.m[0][0] / d],
        ];
        let t = [
            -(m[0][0] * self.t[0] + m[0][1] * self.t[1]),
            -(m[1][0] * self.t[0] + m[1][1] * self.t[1]),
        ];
        Aff { m, t }
    }
    /// `self ∘ o`.
    pub fn compose(&self, o: &Aff) -> Aff {
        let mut m = [[0.0; 2]; 2];
        for i in 0..2 {
            for j in 0..2 {
                m[i][j] = self.m[i][0] * o.m[0][j] + self.m[i][1] * o.m[1][j];
            }
        }
        let t = self.apply(Point2::new(o.t[0], o.t[1]));
        Aff { m, t: [t.x, t.y] }
    }
    /// Reflexión respecto de la recta `n·x = o` (normal unitaria).
    pub fn reflection(n: [f64; 2], o: f64) -> Aff {
        let m = [
            [1.0 - 2.0 * n[0] * n[0], -2.0 * n[0] * n[1]],
            [-2.0 * n[0] * n[1], 1.0 - 2.0 * n[1] * n[1]],
        ];
        Aff { m, t: [2.0 * o * n[0], 2.0 * o * n[1]] }
    }
}

pub struct Topo {
    pub crease_faces: Vec<Vec<usize>>,
    pub face_creases: Vec<Vec<usize>>,
}

pub fn topo(cp: &CreasePattern) -> Topo {
    let mut by_pair: HashMap<(usize, usize), usize> = HashMap::new();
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
    Topo { crease_faces, face_creases }
}

pub fn face_area(cp: &CreasePattern, f: usize) -> f64 {
    let vs = &cp.faces[f].vertices;
    let mut a = 0.0;
    for k in 0..vs.len() {
        let p = cp.vertices[vs[k]].position;
        let q = cp.vertices[vs[(k + 1) % vs.len()]].position;
        a += p.x * q.y - q.x * p.y;
    }
    0.5 * a.abs()
}

/// Un estado plano: isometría de cada cara y orden por pares de las caras que se solapan.
#[derive(Clone)]
pub struct FlatSt {
    pub maps: Vec<Aff>,
    /// `pair_key(lo, hi)` -> `lo` encima de `hi`.
    pub order: HashMap<u64, bool>,
}

/// Lo calculado de un estado: overlay, variables, capas y figura certificada.
pub struct Realized {
    pub input: FlatInput,
    pub graph: OverlayGraph,
    pub bf: Vec<u64>,
    pub state: LayerState,
    pub figure: FlatFigure,
    pub certified: Result<(), String>,
    pub ms: f64,
}

pub struct Ctx {
    pub name: String,
    pub cpc: CreasePattern,
    pub topo: Topo,
    pub d: f64,
    pub tol: f64,
    pub thickness: f64,
    pub final_fig: FlatFigure,
    pub final_state: FlatSt,
    pub figure_ms: f64,
}

pub fn prepare(name: &str, cp: &CreasePattern) -> Option<Ctx> {
    let t0 = Instant::now();
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    let figure_ms = t0.elapsed().as_secs_f64() * 1e3;
    let cpc = job.convex_input()?.clone();
    let fig = match job.into_outcome()? {
        FinalFigureOutcome::Figure(f) => *f,
        o => {
            let s = format!("{o:?}");
            println!("{name}: SIN FIGURA {}", &s[..s.len().min(200)]);
            return None;
        }
    };
    let frame = flat_frame(&cpc, 1.94e-7).ok()?;
    let maps: Vec<Aff> = (0..cpc.faces.len())
        .map(|f| {
            let o = frame.map_point(f, Point2::new(0.0, 0.0));
            let ex = frame.map_point(f, Point2::new(1.0, 0.0)) - o;
            let ey = frame.map_point(f, Point2::new(0.0, 1.0)) - o;
            Aff { m: [[ex.x, ey.x], [ex.y, ey.y]], t: [o.x, o.y] }
        })
        .collect();
    let mut order = HashMap::new();
    for (a, b) in fig.state.edges() {
        order.insert(pair_key(a, b), a < b);
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for v in &cpc.vertices {
        lo = [lo[0].min(v.position.x), lo[1].min(v.position.y)];
        hi = [hi[0].max(v.position.x), hi[1].max(v.position.y)];
    }
    let d = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2)).sqrt();
    let topo = topo(&cpc);
    Some(Ctx {
        name: name.into(),
        topo,
        d,
        tol: 1e-7 * d,
        thickness: fig.figure.thickness,
        final_fig: fig.figure.clone(),
        final_state: FlatSt { maps, order },
        figure_ms,
        cpc,
    })
}

impl Ctx {
    pub fn positions(&self, st: &FlatSt) -> Vec<Point2<f64>> {
        let mut pos = vec![Point2::new(f64::NAN, f64::NAN); self.cpc.vertices.len()];
        for (f, face) in self.cpc.faces.iter().enumerate() {
            for &v in &face.vertices {
                if pos[v].x.is_nan() {
                    pos[v] = st.maps[f].apply(self.cpc.vertices[v].position);
                }
            }
        }
        for (v, p) in pos.iter_mut().enumerate() {
            if p.x.is_nan() {
                *p = self.cpc.vertices[v].position;
            }
        }
        pos
    }

    pub fn is_folded(&self, st: &FlatSt, c: usize) -> bool {
        let fs = &self.topo.crease_faces[c];
        fs.len() == 2 && st.maps[fs[0]].det() * st.maps[fs[1]].det() < 0.0
    }

    pub fn folded(&self, st: &FlatSt) -> Vec<usize> {
        (0..self.cpc.creases.len()).filter(|&c| self.is_folded(st, c)).collect()
    }

    pub fn input(&self, st: &FlatSt) -> FlatInput {
        FlatInput {
            positions: self.positions(st).iter().map(|p| [p.x, p.y]).collect(),
            edges: self.cpc.creases.iter().map(|c| [c.v0, c.v1]).collect(),
            faces: self.cpc.faces.iter().map(|f| f.vertices.clone()).collect(),
        }
    }

    /// Overlay + capas (del orden guardado) + figura + certificación. `Err` si el orden
    /// guardado no cubre un par que se solapa o no es un orden total por celda.
    pub fn realize(&self, st: &FlatSt) -> Result<Realized, String> {
        let t0 = Instant::now();
        let input = self.input(st);
        let graph = build_overlay(&input).map_err(|e| format!("overlay {e:?}"))?;
        let bf = variables_of(&graph);
        let mut asg = Vec::with_capacity(bf.len());
        for &k in &bf {
            match st.order.get(&k) {
                Some(&lo_above) => asg.push(if lo_above { 1u8 } else { 2u8 }),
                None => {
                    let (a, b) = unpair_key(k);
                    return Err(format!("par sin orden {a}-{b}"));
                }
            }
        }
        let state = LayerState::from_assignment(&graph, &bf, &asg)
            .map_err(|e| format!("estado {e:?}"))?;
        let figure = build_flat_figure(&input, &graph, &state, self.thickness)
            .map_err(|e| format!("figura {e:?}"))?;
        let certified = certify_figure(&figure, &state).map_err(|e| format!("{e:?}"));
        Ok(Realized {
            input,
            graph,
            bf,
            state,
            figure,
            certified,
            ms: t0.elapsed().as_secs_f64() * 1e3,
        })
    }
}

// ------------------------------------------------------------------ pasos simples

/// Un paso simple hacia atrás: las caras `x` giran 180° alrededor de la recta `n·p = o`,
/// por ENCIMA (`up`) o por debajo de todo lo demás, y despliegan las bisagras `hinges`.
#[derive(Clone, Debug)]
pub struct Move {
    pub n: [f64; 2],
    pub o: f64,
    pub x: Vec<bool>,
    pub up: bool,
    pub hinges: Vec<usize>,
    pub area: f64,
    pub nx: usize,
}

/// Por qué una recta no da paso simple (para localizar el atasco).
#[derive(Debug, Default, Clone)]
pub struct LineBlock {
    pub creases: Vec<usize>,
    pub comps_pos: usize,
    pub comps_neg: usize,
    pub comps_straddle: usize,
    /// Cara que bloquea (otro lado o a caballo de la recta) y cuántas veces.
    pub blockers: BTreeMap<usize, usize>,
    /// Componentes a un solo lado de la recta: (lado, caras).
    pub sided: Vec<(i8, Vec<usize>)>,
    pub n: [f64; 2],
    pub o: f64,
}

fn find(p: &mut Vec<usize>, x: usize) -> usize {
    let mut r = x;
    while p[r] != r {
        r = p[r];
    }
    let mut y = x;
    while p[y] != r {
        let n = p[y];
        p[y] = r;
        y = n;
    }
    r
}

impl Ctx {
    /// Rectas de los pliegues plegados: (normal, offset, creases).
    pub fn lines(&self, st: &FlatSt, pos: &[Point2<f64>]) -> Vec<([f64; 2], f64, Vec<usize>)> {
        let mut out: Vec<([f64; 2], f64, Vec<usize>)> = Vec::new();
        for c in self.folded(st) {
            let cr = &self.cpc.creases[c];
            let (p0, p1) = (pos[cr.v0], pos[cr.v1]);
            let mut u = p1 - p0;
            let len = u.norm();
            if len < self.tol {
                continue;
            }
            u /= len;
            if u.x < -1e-12 || (u.x.abs() <= 1e-12 && u.y < 0.0) {
                u = -u;
            }
            let n = [-u.y, u.x];
            let o = n[0] * p0.x + n[1] * p0.y;
            match out.iter_mut().find(|(m, oo, _)| {
                (m[0] * n[1] - m[1] * n[0]).abs() < 1e-9 && (oo - o).abs() < 10.0 * self.tol
            }) {
                Some(l) => l.2.push(c),
                None => out.push((n, o, vec![c])),
            }
        }
        out
    }

    pub fn candidates(
        &self,
        st: &FlatSt,
        bf: &[u64],
        blocks: Option<&mut Vec<LineBlock>>,
    ) -> Vec<Move> {
        let nf = self.cpc.faces.len();
        let pos = self.positions(st);
        let mut overlaps: Vec<Vec<usize>> = vec![Vec::new(); nf];
        for &k in bf {
            let (a, b) = unpair_key(k);
            overlaps[a as usize].push(b as usize);
            overlaps[b as usize].push(a as usize);
        }
        let above = |a: usize, b: usize| -> bool {
            let lo_above = st.order[&pair_key(a as u32, b as u32)];
            if a < b {
                lo_above
            } else {
                !lo_above
            }
        };
        let mut moves: Vec<Move> = Vec::new();
        let mut seen: BTreeSet<(Vec<bool>, bool)> = BTreeSet::new();
        let mut blocks_out: Vec<LineBlock> = Vec::new();
        for (n, o, hs) in self.lines(st, &pos) {
            let hset: BTreeSet<usize> = hs.iter().copied().collect();
            let mut par: Vec<usize> = (0..nf).collect();
            for (c, fs) in self.topo.crease_faces.iter().enumerate() {
                if fs.len() == 2 && !hset.contains(&c) {
                    let (a, b) = (find(&mut par, fs[0]), find(&mut par, fs[1]));
                    par[a] = b;
                }
            }
            let comp: Vec<usize> = (0..nf).map(|f| find(&mut par, f)).collect();
            // Lado de cada componente: +1, -1, 0 (a caballo).
            let mut ext: HashMap<usize, (f64, f64)> = HashMap::new();
            for f in 0..nf {
                let e = ext.entry(comp[f]).or_insert((f64::MAX, f64::MIN));
                for &v in &self.cpc.faces[f].vertices {
                    let s = n[0] * pos[v].x + n[1] * pos[v].y - o;
                    e.0 = e.0.min(s);
                    e.1 = e.1.max(s);
                }
            }
            let tol = 10.0 * self.tol;
            let side: HashMap<usize, i8> = ext
                .iter()
                .map(|(&c, &(mn, mx))| {
                    let s = if mn > -tol && mx > tol {
                        1
                    } else if mx < tol && mn < -tol {
                        -1
                    } else {
                        0
                    };
                    (c, s)
                })
                .collect();
            let mut blk = LineBlock { creases: hs.clone(), ..Default::default() };
            for &s in side.values() {
                match s {
                    1 => blk.comps_pos += 1,
                    -1 => blk.comps_neg += 1,
                    _ => blk.comps_straddle += 1,
                }
            }
            let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
            for f in 0..nf {
                members.entry(comp[f]).or_default().push(f);
            }
            let mut roots: Vec<usize> = side.keys().copied().collect();
            blk.n = n;
            blk.o = o;
            for (&c, &s) in &side {
                if s != 0 {
                    blk.sided.push((s, members[&c].clone()));
                }
            }
            roots.sort_unstable();
            for &c0 in &roots {
                let s0 = side[&c0];
                if s0 == 0 {
                    continue;
                }
                for up in [true, false] {
                    let mut inx = vec![false; nf];
                    let mut comps_in: BTreeSet<usize> = BTreeSet::new();
                    let mut queue = vec![c0];
                    let mut ok = true;
                    while let Some(c) = queue.pop() {
                        if !comps_in.insert(c) {
                            continue;
                        }
                        for &f in &members[&c] {
                            inx[f] = true;
                        }
                        for &f in &members[&c] {
                            for &g in &overlaps[f] {
                                if inx[g] || comps_in.contains(&comp[g]) {
                                    continue;
                                }
                                let bad = if up { above(g, f) } else { above(f, g) };
                                if bad {
                                    if side[&comp[g]] == s0 {
                                        queue.push(comp[g]);
                                    } else {
                                        *blk.blockers.entry(g).or_default() += 1;
                                        ok = false;
                                    }
                                }
                            }
                        }
                        if !ok {
                            break;
                        }
                    }
                    if !ok || comps_in.len() == side.len() {
                        continue;
                    }
                    // Re-verificación completa (la cola puede haber añadido caras tarde).
                    let mut fine = true;
                    for f in 0..nf {
                        if !inx[f] {
                            continue;
                        }
                        for &g in &overlaps[f] {
                            if !inx[g] && (if up { above(g, f) } else { above(f, g) }) {
                                fine = false;
                            }
                        }
                    }
                    if !fine {
                        continue;
                    }
                    let hinges: Vec<usize> = hs
                        .iter()
                        .copied()
                        .filter(|&c| {
                            let fs = &self.topo.crease_faces[c];
                            inx[fs[0]] != inx[fs[1]]
                        })
                        .collect();
                    if hinges.is_empty() {
                        continue;
                    }
                    if !seen.insert((inx.clone(), up)) {
                        continue;
                    }
                    let area = (0..nf).filter(|&f| inx[f]).map(|f| face_area(&self.cpc, f)).sum();
                    let nx = inx.iter().filter(|b| **b).count();
                    moves.push(Move { n, o, x: inx, up, hinges, area, nx });
                }
            }
            blocks_out.push(blk);
        }
        if let Some(b) = blocks {
            *b = blocks_out;
        }
        moves.sort_by(|a, b| {
            a.area.partial_cmp(&b.area).unwrap().then(a.nx.cmp(&b.nx)).then(b.up.cmp(&a.up))
        });
        moves
    }

    /// Aplica el paso: refleja las caras de `x` y recoloca el orden. Devuelve el estado
    /// siguiente (el orden de los pares nuevos lo fija `realize`).
    pub fn apply(&self, st: &FlatSt, mv: &Move) -> Result<(FlatSt, Realized), String> {
        let refl = Aff::reflection(mv.n, mv.o);
        let mut next = st.clone();
        for f in 0..self.cpc.faces.len() {
            if mv.x[f] {
                next.maps[f] = refl.compose(&st.maps[f]);
            }
        }
        // Orden: resto-resto igual, X-X invertido, X-resto = X encima (up) o debajo.
        let input = self.input(&next);
        let graph = build_overlay(&input).map_err(|e| format!("overlay {e:?}"))?;
        let bf = variables_of(&graph);
        let mut order = HashMap::with_capacity(bf.len());
        for &k in &bf {
            let (a, b) = unpair_key(k);
            let (xa, xb) = (mv.x[a as usize], mv.x[b as usize]);
            let lo_above = match (xa, xb) {
                (false, false) => *st.order.get(&k).ok_or(format!("resto {a}-{b} sin orden"))?,
                (true, true) => !*st.order.get(&k).ok_or(format!("X {a}-{b} sin orden"))?,
                (true, false) => mv.up,
                (false, true) => !mv.up,
            };
            order.insert(k, lo_above);
        }
        next.order = order;
        let r = self.realize(&next)?;
        Ok((next, r))
    }
}

pub struct Step {
    pub mv: Move,
    pub state_after: FlatSt,
}

/// Descompone hacia atrás con pasos simples. Devuelve los pasos (de la figura hacia el papel)
/// y, si se atasca, las rectas que lo bloquean.
pub fn decompose(ctx: &Ctx, verbose: bool) -> (Vec<Step>, Vec<Realized>, Option<Vec<LineBlock>>) {
    let mut st = ctx.final_state.clone();
    let mut real = vec![ctx.realize(&st).expect("la figura final se realiza")];
    let mut steps: Vec<Step> = Vec::new();
    loop {
        let folded = ctx.folded(&st);
        if folded.is_empty() {
            return (steps, real, None);
        }
        let mut blocks = Vec::new();
        let cands = ctx.candidates(&st, &real.last().unwrap().bf, Some(&mut blocks));
        let mut done = false;
        for mv in cands.iter() {
            match ctx.apply(&st, mv) {
                Ok((next, r)) => {
                    if verbose {
                        let asg: Vec<String> = mv
                            .hinges
                            .iter()
                            .map(|&c| format!("{c}{}", short(ctx.cpc.creases[c].assignment)))
                            .collect();
                        println!(
                            "   paso {:>2}: {} caras ({:.1}% del papel) giran {} sobre la recta n=({:.3},{:.3}) o={:.4}; despliega {} pliegues [{}]; quedan {} plegados; estado: celdas {}, pila max {}, figura {} nodos/{} tri, certificada {:?} ({:.1} ms)",
                            steps.len() + 1,
                            mv.nx,
                            100.0 * mv.area / ctx.paper_area(),
                            if mv.up { "por ENCIMA" } else { "por DEBAJO" },
                            mv.n[0],
                            mv.n[1],
                            mv.o,
                            mv.hinges.len(),
                            asg.join(" "),
                            ctx.folded(&next).len(),
                            r.graph.cells_points.len(),
                            r.figure.stats.max_stack,
                            r.figure.nodes.len(),
                            r.figure.triangles.len(),
                            r.certified,
                            r.ms
                        );
                    }
                    st = next.clone();
                    steps.push(Step { mv: mv.clone(), state_after: next });
                    real.push(r);
                    done = true;
                    break;
                }
                Err(e) => {
                    if verbose {
                        println!("     (candidato descartado al realizar: {e})");
                    }
                }
            }
        }
        if !done {
            return (steps, real, Some(blocks));
        }
    }
}

pub fn short(a: CreaseAssignment) -> &'static str {
    match a {
        CreaseAssignment::Mountain => "M",
        CreaseAssignment::Valley => "V",
        CreaseAssignment::Border => "B",
        CreaseAssignment::Flat => "F",
        _ => "?",
    }
}

impl Ctx {
    pub fn paper_area(&self) -> f64 {
        (0..self.cpc.faces.len()).map(|f| face_area(&self.cpc, f)).sum()
    }
}

#[test]
#[ignore = "spike F4-T1: medición"]
fn spike_descomposicion() {
    for (name, cp) in cases() {
        let Some(ctx) = prepare(&name, &cp) else { continue };
        let folded0 = ctx.folded(&ctx.final_state);
        let mv_total = ctx.cpc.creases.iter().filter(|c| c.assignment.is_fold()).count();
        println!(
            "== {name}: CP convexificado {}v/{}c ({} M/V)/{}f; plegados en la figura {}; figura {} nodos/{} tri ({:.1} ms)",
            ctx.cpc.vertices.len(),
            ctx.cpc.creases.len(),
            mv_total,
            ctx.cpc.faces.len(),
            folded0.len(),
            ctx.final_fig.nodes.len(),
            ctx.final_fig.triangles.len(),
            ctx.figure_ms
        );
        let t0 = Instant::now();
        let (steps, real, stuck) = decompose(&ctx, true);
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        let unfolded: usize = steps.iter().map(|s| s.mv.hinges.len()).sum();
        let cert = real.iter().filter(|r| r.certified.is_ok()).count();
        println!(
            "   => {} pasos simples, {} de {} pliegues desplegados ({:.0}%), estados certificados {}/{}, {:.0} ms",
            steps.len(),
            unfolded,
            folded0.len(),
            100.0 * unfolded as f64 / folded0.len().max(1) as f64,
            cert,
            real.len(),
            ms
        );
        if let Some(blocks) = stuck {
            let st = steps.last().map(|s| s.state_after.clone()).unwrap_or(ctx.final_state.clone());
            let rem = ctx.folded(&st);
            let rem_s: Vec<String> =
                rem.iter().map(|&c| format!("{c}{}", short(ctx.cpc.creases[c].assignment))).collect();
            let mut faces: BTreeSet<usize> = BTreeSet::new();
            for &c in &rem {
                faces.extend(ctx.topo.crease_faces[c].iter().copied());
            }
            println!(
                "   ATASCO: quedan {} pliegues plegados [{}] en {} caras; {} rectas:",
                rem.len(),
                rem_s.join(" "),
                faces.len(),
                blocks.len()
            );
            for b in &blocks {
                println!(
                    "     recta con {} pliegues {:?}: componentes +{} -{} a caballo {}; caras que bloquean {:?}",
                    b.creases.len(),
                    b.creases,
                    b.comps_pos,
                    b.comps_neg,
                    b.comps_straddle,
                    b.blockers
                );
            }
        }
    }
}

// ------------------------------------------------------------------ dibujos de diagnóstico

pub struct Panel {
    /// Polígonos rellenos (puntos, rgba).
    pub fills: Vec<(Vec<Point2<f64>>, [u8; 4])>,
    /// Segmentos (a, b, rgba, ancho).
    pub segs: Vec<(Point2<f64>, Point2<f64>, [u8; 4], f32)>,
}

/// Rejilla de paneles en un PNG. Cada panel se encaja en su caja.
pub fn draw_panels(path: &str, panels: &[Panel], cols: usize, size: u32) {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
    let rows = (panels.len() + cols - 1) / cols;
    let mut pm = Pixmap::new(size * cols as u32, size * rows.max(1) as u32).unwrap();
    pm.fill(Color::WHITE);
    for (i, p) in panels.iter().enumerate() {
        let (cx, cy) = ((i % cols) as f32 * size as f32, (i / cols) as f32 * size as f32);
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (poly, _) in &p.fills {
            for q in poly {
                lo = [lo[0].min(q.x), lo[1].min(q.y)];
                hi = [hi[0].max(q.x), hi[1].max(q.y)];
            }
        }
        for (a, b, _, _) in &p.segs {
            for q in [a, b] {
                lo = [lo[0].min(q.x), lo[1].min(q.y)];
                hi = [hi[0].max(q.x), hi[1].max(q.y)];
            }
        }
        let s = (size as f64 - 16.0) / (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
        let tr = |q: &Point2<f64>| {
            (cx + 8.0 + ((q.x - lo[0]) * s) as f32, cy + size as f32 - 8.0 - ((q.y - lo[1]) * s) as f32)
        };
        let mut paint = Paint::default();
        paint.anti_alias = true;
        for (poly, c) in &p.fills {
            let mut pb = PathBuilder::new();
            for (k, q) in poly.iter().enumerate() {
                let (x, y) = tr(q);
                if k == 0 {
                    pb.move_to(x, y)
                } else {
                    pb.line_to(x, y)
                }
            }
            pb.close();
            if let Some(path) = pb.finish() {
                paint.set_color_rgba8(c[0], c[1], c[2], c[3]);
                pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        for (a, b, c, w) in &p.segs {
            let mut pb = PathBuilder::new();
            let (x0, y0) = tr(a);
            let (x1, y1) = tr(b);
            pb.move_to(x0, y0);
            pb.line_to(x1, y1);
            if let Some(path) = pb.finish() {
                paint.set_color_rgba8(c[0], c[1], c[2], c[3]);
                let st = Stroke { width: *w, ..Stroke::default() };
                pm.stroke_path(&path, &paint, &st, Transform::identity(), None);
            }
        }
        // marco
        let mut pb = PathBuilder::new();
        pb.move_to(cx, cy);
        pb.line_to(cx + size as f32, cy);
        pb.line_to(cx + size as f32, cy + size as f32);
        pb.line_to(cx, cy + size as f32);
        pb.close();
        paint.set_color_rgba8(200, 200, 200, 255);
        pm.stroke_path(&pb.finish().unwrap(), &paint, &Stroke::default(), Transform::identity(), None);
    }
    pm.save_png(path).unwrap();
}

impl Ctx {
    /// Panel del patrón: caras `fill` (color por cara) y pliegues `hl` resaltados; el resto
    /// de pliegues en gris (plegados) o muy claros (desplegados en `st`).
    pub fn cp_panel(
        &self,
        st: &FlatSt,
        fill: &[(usize, [u8; 4])],
        hl: &[usize],
        folded_view: bool,
    ) -> Panel {
        let pos = if folded_view {
            self.positions(st)
        } else {
            self.cpc.vertices.iter().map(|v| v.position).collect()
        };
        let mut p = Panel { fills: Vec::new(), segs: Vec::new() };
        for &(f, c) in fill {
            p.fills.push((self.cpc.faces[f].vertices.iter().map(|&v| pos[v]).collect(), c));
        }
        for (i, c) in self.cpc.creases.iter().enumerate() {
            let col = if hl.contains(&i) {
                match c.assignment {
                    CreaseAssignment::Mountain => [220, 0, 0, 255],
                    CreaseAssignment::Valley => [0, 0, 230, 255],
                    _ => [0, 0, 0, 255],
                }
            } else if c.assignment == CreaseAssignment::Border {
                [0, 0, 0, 255]
            } else if self.is_folded(st, i) {
                [150, 150, 150, 255]
            } else {
                [225, 225, 225, 255]
            };
            let w = if hl.contains(&i) { 3.0 } else { 1.0 };
            p.segs.push((pos[c.v0], pos[c.v1], col, w));
        }
        p
    }
}

/// Dibuja la descomposición de un caso: paso a paso (caras que giran) y, si se atasca, cada
/// recta del atasco con sus componentes y las caras que bloquean.
#[test]
#[ignore = "spike F4-T1: dibujos"]
fn spike_dibujos() {
    let out = std::env::var("OUT").expect("OUT = carpeta de salida");
    for (name, cp) in cases() {
        let Some(ctx) = prepare(&name, &cp) else { continue };
        let (steps, _real, stuck) = decompose(&ctx, false);
        let mut panels = Vec::new();
        let mut st = ctx.final_state.clone();
        panels.push(ctx.cp_panel(&st, &[], &[], false));
        panels.push(ctx.cp_panel(&st, &[], &[], true));
        for s in &steps {
            let fill: Vec<(usize, [u8; 4])> = (0..ctx.cpc.faces.len())
                .filter(|&f| s.mv.x[f])
                .map(|f| (f, [255, 200, 0, 160]))
                .collect();
            panels.push(ctx.cp_panel(&st, &fill, &s.mv.hinges, false));
            st = s.state_after.clone();
        }
        panels.push(ctx.cp_panel(&st, &[], &[], true));
        println!("{name}: paneles 0 = CP, 1 = figura plegada, 2..{} = pasos, {} = estado del atasco plegado", 1 + steps.len(), 2 + steps.len());
        if let Some(blocks) = stuck {
            for (i, b) in blocks.iter().enumerate() {
                let fill: Vec<(usize, [u8; 4])> =
                    b.blockers.keys().map(|&f| (f, [255, 120, 0, 140])).collect();
                panels.push(ctx.cp_panel(&st, &fill, &b.creases, false));
                println!("   panel {}: recta {i} pliegues {:?} (naranja = caras que bloquean)", panels.len() - 1, b.creases);
            }
        }
        draw_panels(&format!("{out}/{name}_pasos.png"), &panels, 6, 260);
    }
}

/// Grulla: el ala ESPEJO del paso 1 (simetría x,y -> 1-y,1-x): ¿por qué no es un paso simple?
#[test]
#[ignore = "spike F4-T1: diagnóstico"]
fn spike_grulla_ala_espejo() {
    let cp = fold_file(&std::env::var("CRANE").unwrap_or(CRANE_DEFAULT.into())).unwrap();
    let ctx = prepare("crane", &cp).unwrap();
    let (steps, real, _) = decompose(&ctx, false);
    let s1 = &steps[0];
    let mirror = |p: Point2<f64>| Point2::new(1.0 - p.y, 1.0 - p.x);
    let cen = |f: usize| {
        let vs = &ctx.cpc.faces[f].vertices;
        let mut c = Point2::new(0.0, 0.0);
        for &v in vs {
            c.coords += ctx.cpc.vertices[v].position.coords;
        }
        c / vs.len() as f64
    };
    let nf = ctx.cpc.faces.len();
    let find_face = |p: Point2<f64>| (0..nf).min_by(|&a, &b| (cen(a) - p).norm().partial_cmp(&(cen(b) - p).norm()).unwrap()).unwrap();
    let xm: Vec<usize> = (0..nf).filter(|&f| s1.mv.x[f]).map(|f| find_face(mirror(cen(f)))).collect();
    let mid = |c: usize| {
        let cr = &ctx.cpc.creases[c];
        Point2::from((ctx.cpc.vertices[cr.v0].position.coords + ctx.cpc.vertices[cr.v1].position.coords) / 2.0)
    };
    let hm: Vec<usize> = s1
        .mv
        .hinges
        .iter()
        .map(|&c| {
            let q = mirror(mid(c));
            (0..ctx.cpc.creases.len()).min_by(|&a, &b| (mid(a) - q).norm().partial_cmp(&(mid(b) - q).norm()).unwrap()).unwrap()
        })
        .collect();
    let st = &s1.state_after;
    let pos = ctx.positions(st);
    println!("X espejo caras {xm:?}; bisagras espejo {hm:?} (asignación {:?})", hm.iter().map(|&c| short(ctx.cpc.creases[c].assignment)).collect::<Vec<_>>());
    for &c in &hm {
        let cr = &ctx.cpc.creases[c];
        println!("  bisagra {c}: plegada {} ; plano {:?} -> {:?}", ctx.is_folded(st, c), pos[cr.v0], pos[cr.v1]);
    }
    // ¿Quién se solapa con las caras del ala espejo, por encima y por debajo?
    let bf = &real[1].bf;
    let inx: BTreeSet<usize> = xm.iter().copied().collect();
    let mut above: BTreeSet<usize> = BTreeSet::new();
    let mut below: BTreeSet<usize> = BTreeSet::new();
    for &k in bf.iter() {
        let (a, b) = unpair_key(k);
        let (a, b) = (a as usize, b as usize);
        let lo_above = st.order[&k];
        for (f, g) in [(a, b), (b, a)] {
            if inx.contains(&f) && !inx.contains(&g) {
                let f_above = if f < g { lo_above } else { !lo_above };
                if f_above { below.insert(g); } else { above.insert(g); }
            }
        }
    }
    println!("  caras ajenas ENCIMA del ala espejo: {above:?}");
    println!("  caras ajenas DEBAJO del ala espejo: {below:?}");
    let mut panels = Vec::new();
    let fa: Vec<(usize, [u8; 4])> = xm.iter().map(|&f| (f, [255, 200, 0, 160])).chain(above.iter().map(|&f| (f, [255, 0, 0, 90]))).collect();
    panels.push(ctx.cp_panel(st, &fa, &hm, false));
    let fb: Vec<(usize, [u8; 4])> = xm.iter().map(|&f| (f, [255, 200, 0, 160])).chain(below.iter().map(|&f| (f, [0, 0, 255, 90]))).collect();
    panels.push(ctx.cp_panel(st, &fb, &hm, false));
    panels.push(ctx.cp_panel(st, &xm.iter().map(|&f| (f, [255, 200, 0, 160])).collect::<Vec<_>>(), &hm, true));
    if let Ok(out) = std::env::var("OUT") {
        draw_panels(&format!("{out}/crane_ala_espejo.png"), &panels, 3, 400);
    }
}

// ================================================================ pista 3D certificada

use engine::ccd::{first_time_of_impact, CcdParams, CcdResult, CollisionMesh};
use engine::collision::{moller_intersect, IntersectResult};
use engine::flat_figure::triangulate::triangulate_cell;
use nalgebra::{Point3, Vector3};

/// Triángulos de una figura realizada, por cara, en coordenadas de PAPEL, con la posición 3D
/// de sus esquinas.
pub struct PaperTris {
    /// Por cara: (esquinas en papel, esquinas en 3D).
    pub by_face: Vec<Vec<([Point2<f64>; 3], [Point3<f64>; 3])>>,
}

pub fn paper_tris(ctx: &Ctx, st: &FlatSt, fig: &FlatFigure) -> PaperTris {
    let inv: Vec<Aff> = st.maps.iter().map(|m| m.inverse()).collect();
    let pos3 = fig.positions_3d();
    let mut by_face = vec![Vec::new(); ctx.cpc.faces.len()];
    for t in &fig.triangles {
        let f = t.face as usize;
        let mut pp = [Point2::origin(); 3];
        let mut p3 = [Point3::origin(); 3];
        for i in 0..3 {
            let n = t.nodes[i] as usize;
            let q = fig.points[fig.nodes[n].point as usize];
            // Punto de papel CANÓNICO: el mismo venga de la cara que venga (los puntos del
            // overlay llevan el error de su `eps`, y una arista compartida se rompería).
            let raw = inv[f].apply(Point2::new(q[0], q[1]));
            pp[i] = match fig.nodes[n].paper {
                engine::flat_figure::PaperRef::Vertex(v) => ctx.cpc.vertices[v].position,
                engine::flat_figure::PaperRef::Crease { crease } => {
                    let c = &ctx.cpc.creases[crease];
                    let (a, b) = (ctx.cpc.vertices[c.v0].position, ctx.cpc.vertices[c.v1].position);
                    let t = ((raw - a).dot(&(b - a)) / (b - a).norm_squared()).clamp(0.0, 1.0);
                    a + (b - a) * t
                }
                _ => raw,
            };
            p3[i] = pos3[n];
        }
        by_face[f].push((pp, p3));
    }
    PaperTris { by_face }
}

fn cross2(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn ccw(t: [Point2<f64>; 3]) -> [Point2<f64>; 3] {
    if cross2(t[0], t[1], t[2]) < 0.0 {
        [t[0], t[2], t[1]]
    } else {
        t
    }
}

/// Sutherland–Hodgman: `subject` recortado por el triángulo convexo antihorario `clip`.
fn clip_poly(subject: &[Point2<f64>], clip: [Point2<f64>; 3]) -> Vec<Point2<f64>> {
    let mut out = subject.to_vec();
    for i in 0..3 {
        let (a, b) = (clip[i], clip[(i + 1) % 3]);
        let inp = out;
        out = Vec::new();
        if inp.is_empty() {
            break;
        }
        let side = |p: Point2<f64>| cross2(a, b, p);
        for k in 0..inp.len() {
            let (p, q) = (inp[k], inp[(k + 1) % inp.len()]);
            let (sp, sq) = (side(p), side(q));
            if sp >= 0.0 {
                out.push(p);
            }
            if (sp >= 0.0) != (sq >= 0.0) {
                let t = sp / (sp - sq);
                out.push(p + (q - p) * t);
            }
        }
    }
    out
}

fn bary(t: &[Point2<f64>; 3], p: Point2<f64>) -> [f64; 3] {
    let d = cross2(t[0], t[1], t[2]);
    let l0 = cross2(p, t[1], t[2]) / d;
    let l1 = cross2(t[0], p, t[2]) / d;
    [l0, l1, 1.0 - l0 - l1]
}

fn interp(t: &([Point2<f64>; 3], [Point3<f64>; 3]), p: Point2<f64>) -> Point3<f64> {
    let l = bary(&t.0, p);
    Point3::from(t.1[0].coords * l[0] + t.1[1].coords * l[1] + t.1[2].coords * l[2])
}

fn bbox(t: &[Point2<f64>; 3]) -> (Point2<f64>, Point2<f64>) {
    let lo = Point2::new(t[0].x.min(t[1].x).min(t[2].x), t[0].y.min(t[1].y).min(t[2].y));
    let hi = Point2::new(t[0].x.max(t[1].x).max(t[2].x), t[0].y.max(t[1].y).max(t[2].y));
    (lo, hi)
}

/// Malla común (en papel) de dos figuras del mismo patrón: refina las dos triangulaciones.
pub struct SegMesh {
    pub paper: Vec<Point2<f64>>,
    pub node_faces: Vec<Vec<usize>>,
    pub tris: Vec<[usize; 3]>,
    pub tri_face: Vec<usize>,
    pub p0: Vec<Point3<f64>>,
    pub p1: Vec<Point3<f64>>,
    pub nonmanifold_edges: usize,
    pub failed_cells: usize,
}

struct NodeGrid {
    q: f64,
    grid: HashMap<(i64, i64), Vec<usize>>,
}

impl NodeGrid {
    fn key(&self, p: Point2<f64>) -> (i64, i64) {
        ((p.x / (4.0 * self.q)).floor() as i64, (p.y / (4.0 * self.q)).floor() as i64)
    }
}

pub fn common_mesh(ctx: &Ctx, a: &PaperTris, b: &PaperTris) -> SegMesh {
    let q = 1e-9 * ctx.d;
    let mut g = NodeGrid { q, grid: HashMap::new() };
    let mut paper: Vec<Point2<f64>> = Vec::new();
    let mut p0: Vec<Point3<f64>> = Vec::new();
    let mut p1: Vec<Point3<f64>> = Vec::new();
    let mut node_faces: Vec<Vec<usize>> = Vec::new();
    let mut cells: Vec<(usize, Vec<usize>)> = Vec::new();
    for f in 0..ctx.cpc.faces.len() {
        for ta in &a.by_face[f] {
            let ca = ccw(ta.0);
            let (alo, ahi) = bbox(&ca);
            for tb in &b.by_face[f] {
                let cb = ccw(tb.0);
                let (blo, bhi) = bbox(&cb);
                if blo.x > ahi.x + q || alo.x > bhi.x + q || blo.y > ahi.y + q || alo.y > bhi.y + q
                {
                    continue;
                }
                let poly = clip_poly(&ca, cb);
                if poly.len() < 3 {
                    continue;
                }
                let mut area = 0.0;
                for k in 1..poly.len() - 1 {
                    area += cross2(poly[0], poly[k], poly[k + 1]);
                }
                if area.abs() < 1e-14 * ctx.d * ctx.d {
                    continue;
                }
                let mut ids: Vec<usize> = Vec::new();
                for &p in &poly {
                    let (kx, ky) = g.key(p);
                    let mut found = None;
                    'o: for dx in -1..=1 {
                        for dy in -1..=1 {
                            if let Some(l) = g.grid.get(&(kx + dx, ky + dy)) {
                                for &n in l {
                                    if (paper[n] - p).norm() < q {
                                        found = Some(n);
                                        break 'o;
                                    }
                                }
                            }
                        }
                    }
                    let n = match found {
                        Some(n) => n,
                        None => {
                            let n = paper.len();
                            paper.push(p);
                            p0.push(interp(ta, p));
                            p1.push(interp(tb, p));
                            node_faces.push(Vec::new());
                            g.grid.entry((kx, ky)).or_default().push(n);
                            n
                        }
                    };
                    if !node_faces[n].contains(&f) {
                        node_faces[n].push(f);
                    }
                    if ids.last() != Some(&n) && ids.first() != Some(&n) {
                        ids.push(n);
                    }
                }
                if ids.len() >= 3 {
                    cells.push((f, ids));
                }
            }
        }
    }
    let mut face_nodes: Vec<Vec<usize>> = vec![Vec::new(); ctx.cpc.faces.len()];
    for (n, fs) in node_faces.iter().enumerate() {
        for &f in fs {
            face_nodes[f].push(n);
        }
    }
    // Un nodo de una cara vecina que cae en el borde de esta cara también cuenta.
    for f in 0..ctx.cpc.faces.len() {
        let vs = &ctx.cpc.faces[f].vertices;
        let poly: Vec<Point2<f64>> = vs.iter().map(|&v| ctx.cpc.vertices[v].position).collect();
        let mut extra = Vec::new();
        for &c in &ctx.topo.face_creases[f] {
            for &g2 in &ctx.topo.crease_faces[c] {
                if g2 == f {
                    continue;
                }
                for &n in &face_nodes[g2] {
                    let p = paper[n];
                    let on = (0..poly.len()).any(|k| {
                        let (u, v) = (poly[k], poly[(k + 1) % poly.len()]);
                        let len = (v - u).norm();
                        (cross2(u, v, p) / len).abs() < q && (p - u).dot(&(v - u)) >= -q * len && (p - v).dot(&(u - v)) >= -q * len
                    });
                    if on && !face_nodes[f].contains(&n) {
                        extra.push(n);
                    }
                }
            }
        }
        for n in extra {
            if !face_nodes[f].contains(&n) {
                face_nodes[f].push(n);
                node_faces[n].push(f);
            }
        }
    }
    let pts: Vec<[f64; 2]> = paper.iter().map(|p| [p.x, p.y]).collect();
    let mut tris = Vec::new();
    let mut tri_face = Vec::new();
    let mut failed_cells = 0;
    for (f, ids) in &cells {
        let mut cyc: Vec<usize> = Vec::new();
        for k in 0..ids.len() {
            let (u, v) = (ids[k], ids[(k + 1) % ids.len()]);
            cyc.push(u);
            let (pu, pv) = (paper[u], paper[v]);
            let len = (pv - pu).norm();
            let mut on: Vec<(f64, usize)> = Vec::new();
            for &w in &face_nodes[*f] {
                if w == u || w == v {
                    continue;
                }
                let pw = paper[w];
                let t = (pw - pu).dot(&(pv - pu)) / (len * len);
                if t <= 1e-9 || t >= 1.0 - 1e-9 {
                    continue;
                }
                if (cross2(pu, pv, pw) / len).abs() < q {
                    on.push((t, w));
                }
            }
            on.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            cyc.extend(on.into_iter().map(|(_, w)| w));
        }
        match triangulate_cell(&pts, &cyc, q) {
            Ok(ts) => {
                for t in ts {
                    tris.push(t);
                    tri_face.push(*f);
                }
            }
            Err(_) => failed_cells += 1,
        }
    }
    let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
    for t in &tris {
        for e in 0..3 {
            let (x, y) = (t[e], t[(e + 1) % 3]);
            *edges.entry((x.min(y), x.max(y))).or_default() += 1;
        }
    }
    let nonmanifold_edges = edges.values().filter(|&&c| c > 2).count();
    SegMesh { paper, node_faces, tris, tri_face, p0, p1, nonmanifold_edges, failed_cells }
}

/// Pares de triángulos NO adyacentes que se atraviesan (Möller, eps 1e-12), rejilla 3D.
pub fn penetrations(tris: &[[usize; 3]], pos: &[Point3<f64>]) -> usize {
    pen_pairs(tris, pos).len()
}

pub fn pen_pairs(tris: &[[usize; 3]], pos: &[Point3<f64>]) -> Vec<(usize, usize)> {
    let n = tris.len();
    if n == 0 {
        return Vec::new();
    }
    let bx: Vec<[f64; 6]> = tris
        .iter()
        .map(|t| {
            let mut b = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
            for &v in t {
                let p = pos[v];
                for i in 0..3 {
                    b[i] = b[i].min(p[i]);
                    b[i + 3] = b[i + 3].max(p[i]);
                }
            }
            b
        })
        .collect();
    let mut ext = 0.0;
    for b in &bx {
        ext += (b[3] - b[0]).max(b[4] - b[1]).max(b[5] - b[2]);
    }
    let cell = (ext / n as f64).max(1e-9);
    let key = |x: f64| (x / cell).floor() as i64;
    let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, b) in bx.iter().enumerate() {
        for gx in key(b[0])..=key(b[3]) {
            for gy in key(b[1])..=key(b[4]) {
                for gz in key(b[2])..=key(b[5]) {
                    grid.entry((gx, gy, gz)).or_default().push(i);
                }
            }
        }
    }
    let mut count: Vec<(usize, usize)> = Vec::new();
    for (&(gx, gy, gz), list) in &grid {
        for i in 0..list.len() {
            for j in i + 1..list.len() {
                let (a, b) = (list[i], list[j]);
                let (ba, bb) = (&bx[a], &bx[b]);
                if bb[0] > ba[3]
                    || ba[0] > bb[3]
                    || bb[1] > ba[4]
                    || ba[1] > bb[4]
                    || bb[2] > ba[5]
                    || ba[2] > bb[5]
                {
                    continue;
                }
                if (key(ba[0].max(bb[0])), key(ba[1].max(bb[1])), key(ba[2].max(bb[2])))
                    != (gx, gy, gz)
                {
                    continue;
                }
                let (ta, tb) = (tris[a], tris[b]);
                if ta.iter().any(|v| tb.contains(v)) {
                    continue;
                }
                let t0 = [pos[ta[0]], pos[ta[1]], pos[ta[2]]];
                let t1 = [pos[tb[0]], pos[tb[1]], pos[tb[2]]];
                if moller_intersect(&t0, &t1, 1e-12) == IntersectResult::Penetrating {
                    count.push((a.min(b), a.max(b)));
                }
            }
        }
    }
    count.sort_unstable();
    count
}

/// Estirado máximo de arista frente al papel, ignorando aristas de papel < `min_len`.
fn strain(m: &SegMesh, pos: &[Point3<f64>], min_len: f64) -> f64 {
    let mut s: f64 = 0.0;
    for t in &m.tris {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            let l0 = (m.paper[a] - m.paper[b]).norm();
            if l0 < min_len {
                continue;
            }
            s = s.max(((pos[a] - pos[b]).norm() - l0).abs() / l0);
        }
    }
    s
}

#[derive(Debug, Default)]
pub struct SegReport {
    pub nodes: usize,
    pub tris: usize,
    pub nonmanifold: usize,
    pub failed_cells: usize,
    pub frames: usize,
    pub pen_frames: usize,
    pub pen_max: usize,
    pub ccd_bad: usize,
    pub ccd_indet: usize,
    pub strain_max: f64,
    pub strain_big: f64,
    pub static0: String,
    pub static1: String,
    pub build_ms: f64,
    pub cert_ms: f64,
    pub bytes: usize,
}

/// Construye y certifica el tramo de un paso hacia atrás `ra` -> `rb`: las caras X giran 180°
/// alrededor de la recta del paso (por encima si `up`), el resto va en línea recta.
#[allow(clippy::too_many_arguments)]
pub fn segment(
    ctx: &Ctx,
    sta: &FlatSt,
    ra: &Realized,
    stb: &FlatSt,
    rb: &Realized,
    mv: &Move,
    base: usize,
    gap: f64,
) -> SegReport {
    let t0 = Instant::now();
    let pa = paper_tris(ctx, sta, &ra.figure);
    let pb = paper_tris(ctx, stb, &rb.figure);
    let m = common_mesh(ctx, &pa, &pb);
    let nn = m.paper.len();
    // Clase de cada nodo: 1 = X, 0 = resto, 2 = bisagra.
    let class: Vec<u8> = m
        .node_faces
        .iter()
        .map(|fs| {
            let x = fs.iter().filter(|&&f| mv.x[f]).count();
            if x == fs.len() {
                1
            } else if x == 0 {
                0
            } else {
                2
            }
        })
        .collect();
    let pos_a = ctx.positions(sta);
    let mut sigma: f64 = 0.0;
    for f in 0..ctx.cpc.faces.len() {
        if mv.x[f] {
            for &v in &ctx.cpc.faces[f].vertices {
                let s = mv.n[0] * pos_a[v].x + mv.n[1] * pos_a[v].y - mv.o;
                if s.abs() > sigma.abs() {
                    sigma = s;
                }
            }
        }
    }
    let sigma = sigma.signum();
    let mu = if mv.up { 1.0 } else { -1.0 };
    let axis = std::env::var("AXIS").unwrap_or("min".into());
    let hinge_rot = std::env::var("HINGE").map(|v| v == "rot").unwrap_or(false);
    let rigid = std::env::var("CORR").map(|v| v == "rigid").unwrap_or(false);
    let moving = |k: usize| class[k] == 1 || (hinge_rot && class[k] == 2);
    // Altura del eje. "min": la corrección final de X lo ALEJA del resto; "hinge": la media
    // de los nodos de bisagra; "top": por encima (o debajo) de todo.
    let za = match axis.as_str() {
        "hinge" => {
            let hz: Vec<f64> = (0..nn).filter(|&k| class[k] == 2).map(|k| m.p0[k].z).collect();
            hz.iter().sum::<f64>() / hz.len().max(1) as f64
        }
        "top" => {
            let all = m.p0.iter().chain(m.p1.iter()).map(|p| p.z);
            if mv.up {
                all.fold(f64::MIN, f64::max) + ctx.thickness
            } else {
                all.fold(f64::MAX, f64::min) - ctx.thickness
            }
        }
        _ => {
            let mut za = if mv.up { f64::MAX } else { f64::MIN };
            for k in 0..nn {
                if class[k] == 1 {
                    let mid = 0.5 * (m.p0[k].z + m.p1[k].z);
                    za = if mv.up { za.min(mid) } else { za.max(mid) };
                }
            }
            za
        }
    };
    let n3 = Vector3::new(mv.n[0], mv.n[1], 0.0);
    let rot = |q: &Point3<f64>, phi: f64| -> Point3<f64> {
        let s = mv.n[0] * q.x + mv.n[1] * q.y - mv.o;
        let along = Vector3::new(q.x, q.y, 0.0) - n3 * s;
        let h = q.z - za;
        let (c, sn) = (phi.cos(), phi.sin());
        let s2 = s * c - h * sn;
        let h2 = s * sn + h * c;
        Point3::from(along + n3 * s2 + Vector3::new(0.0, 0.0, za + h2))
    };
    let pi = std::f64::consts::PI;
    let corr: Vec<Vector3<f64>> =
        (0..nn).map(|k| m.p1[k] - rot(&m.p0[k], sigma * mu * pi)).collect();
    let xs: Vec<usize> = (0..nn).filter(|&k| moving(k)).collect();
    let cbar: Vector3<f64> =
        xs.iter().fold(Vector3::zeros(), |a, &k| a + corr[k]) / xs.len().max(1) as f64;
    let (cmin, cmax) = xs.iter().fold((f64::MAX, f64::MIN), |(a, b), &k| (a.min(corr[k].z), b.max(corr[k].z)));
    println!(
        "     cinemática: eje {axis} (z={za:.3e}), bisagra {}, corrección {}: z de la corrección de X {cmin:.3e}..{cmax:.3e} ({:.1}..{:.1} grosores), xy máx {:.1e}",
        if hinge_rot { "gira" } else { "lineal" },
        if rigid { "rígida + asentado" } else { "por nodo" },
        cmin / ctx.thickness,
        cmax / ctx.thickness,
        xs.iter().map(|&k| (corr[k] - Vector3::new(0.0, 0.0, corr[k].z)).norm()).fold(0.0, f64::max)
    );
    let settle = if rigid { pi / 4.0 } else { 0.0 };
    let frame_at = |theta: f64| -> Vec<Point3<f64>> {
        let w = (2.0 * theta / pi).min(1.0);
        let lin = (theta / pi).min(1.0);
        let u = if settle > 0.0 { ((theta - pi) / settle).clamp(0.0, 1.0) } else { 0.0 };
        (0..nn)
            .map(|k| {
                if moving(k) {
                    let th = theta.min(pi);
                    if rigid {
                        rot(&m.p0[k], sigma * mu * th) + cbar * w + (corr[k] - cbar) * u
                    } else {
                        rot(&m.p0[k], sigma * mu * th) + corr[k] * w
                    }
                } else {
                    m.p0[k] + (m.p1[k] - m.p0[k]) * lin
                }
            })
            .collect()
    };
    let build_ms = t0.elapsed().as_secs_f64() * 1e3;
    let tc = Instant::now();
    let reference: Vec<Point3<f64>> = m.paper.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect();
    let cm = CollisionMesh::from_triangles(m.tris.clone(), &reference);
    let params = CcdParams { contact_gap: gap, max_iterations: 1000 };
    let stat = |p: &[Point3<f64>]| format!("{:?}", first_time_of_impact(&cm, p, p, &params));
    let static0 = stat(&m.p0);
    let static1 = stat(&m.p1);
    println!("     malla {} nodos/{} tri, no conformes {}, celdas fallidas {}; CCD estática {static0} / {static1}; construir {:.0} ms", nn, m.tris.len(), m.nonmanifold_edges, m.failed_cells, build_ms);
    let mut ccd_calls = 0usize;
    let mut thetas: Vec<f64> = (0..=base).map(|k| pi * k as f64 / base as f64).collect();
    if settle > 0.0 {
        let ns = (base / 4).max(2);
        thetas.extend((1..=ns).map(|k| pi + settle * k as f64 / ns as f64));
    }
    let mut i = 0;
    let (mut ccd_bad, mut ccd_indet) = (0, 0);
    let mut frames: Vec<Vec<Point3<f64>>> = vec![frame_at(thetas[0])];
    while i + 1 < thetas.len() {
        let next = frame_at(thetas[i + 1]);
        let r = first_time_of_impact(&cm, &frames[i], &next, &params);
        let width = thetas[i + 1] - thetas[i];
        let refine: f64 = std::env::var("REFINE").ok().and_then(|s| s.parse().ok()).unwrap_or(8.0);
        ccd_calls += 1;
        if r != CcdResult::Safe && width > pi / (base as f64 * refine) {
            thetas.insert(i + 1, 0.5 * (thetas[i] + thetas[i + 1]));
            continue;
        }
        if r != CcdResult::Safe && ccd_bad + ccd_indet < 4 {
            println!(
                "       tramo dudoso θ {:.4}..{:.4} rad: {r:?}",
                thetas[i],
                thetas[i + 1]
            );
        }
        match r {
            CcdResult::Safe => {}
            CcdResult::Indeterminate => ccd_indet += 1,
            CcdResult::Collision { .. } => ccd_bad += 1,
        }
        frames.push(next);
        i += 1;
    }
    println!("     CCD: {ccd_calls} consultas en {:.0} ms; tramos finales {}", tc.elapsed().as_secs_f64() * 1e3, frames.len() - 1);
    let mut rep = SegReport {
        nodes: nn,
        tris: m.tris.len(),
        nonmanifold: m.nonmanifold_edges,
        failed_cells: m.failed_cells,
        frames: frames.len(),
        ccd_bad,
        ccd_indet,
        static0,
        static1,
        build_ms,
        ..Default::default()
    };
    // Diagnóstico: la figura de partida tal cual, triángulos degenerados de la malla común, y
    // pares por fotograma clasificados (X-X, X-resto, resto-resto; con nodos de bisagra = h).
    let ra_tris: Vec<[usize; 3]> = ra
        .figure
        .triangles
        .iter()
        .map(|t| [t.nodes[0] as usize, t.nodes[1] as usize, t.nodes[2] as usize])
        .collect();
    let deg = m
        .tris
        .iter()
        .filter(|t| {
            let p = &frames[0];
            (p[t[1]] - p[t[0]]).cross(&(p[t[2]] - p[t[0]])).norm() == 0.0
        })
        .count();
    let tri_cls = |t: usize| -> u8 {
        let fs = m.tri_face[t];
        let hinge = m.tris[t].iter().any(|&v| class[v] == 2);
        (if mv.x[fs] { 1 } else { 0 }) + if hinge { 2 } else { 0 }
    };
    let mut line = String::new();
    for (k, f) in frames.iter().enumerate() {
        let pp = pen_pairs(&m.tris, f);
        let mut cls: BTreeMap<String, usize> = BTreeMap::new();
        for &(a, b) in &pp {
            let (x, y) = (tri_cls(a), tri_cls(b));
            let nm = |c: u8| match c {
                0 => "R",
                1 => "X",
                2 => "Rh",
                _ => "Xh",
            };
            let key = if x <= y {
                format!("{}-{}", nm(x), nm(y))
            } else {
                format!("{}-{}", nm(y), nm(x))
            };
            *cls.entry(key).or_default() += 1;
        }
        if k == 0 || k + 1 == frames.len() || (!pp.is_empty() && k % 3 == 0) {
            line.push_str(&format!(" [{k}]{}:{cls:?}", pp.len()));
        }
    }
    println!(
        "     figura de partida tal cual: {} pares; degenerados en la malla común {deg}; por fotograma:{line}",
        penetrations(&ra_tris, &ra.figure.positions_3d())
    );
    for f in &frames {
        let p = penetrations(&m.tris, f);
        if p > 0 {
            rep.pen_frames += 1;
        }
        rep.pen_max = rep.pen_max.max(p);
        rep.strain_max = rep.strain_max.max(strain(&m, f, 1e-3 * ctx.d));
        rep.strain_big = rep.strain_big.max(strain(&m, f, 1e-2 * ctx.d));
    }
    rep.cert_ms = tc.elapsed().as_secs_f64() * 1e3;
    rep.bytes = frames.len() * nn * 12 + m.tris.len() * 12;
    rep
}

#[test]
#[ignore = "spike F4-T1: pista 3D"]
fn spike_pista_simple() {
    let base: usize = std::env::var("FRAMES").ok().and_then(|s| s.parse().ok()).unwrap_or(16);
    let gap_rel: f64 = std::env::var("GAP").ok().and_then(|s| s.parse().ok()).unwrap_or(0.25);
    for (name, cp) in cases() {
        let Some(ctx) = prepare(&name, &cp) else { continue };
        let (steps, real, _) = decompose(&ctx, false);
        println!(
            "== {name}: {} pasos simples; grosor {:.3e}; gap CCD {gap_rel}·grosor",
            steps.len(),
            ctx.thickness
        );
        let mut sta = ctx.final_state.clone();
        for (i, s) in steps.iter().enumerate() {
            let r = segment(
                &ctx,
                &sta,
                &real[i],
                &s.state_after,
                &real[i + 1],
                &s.mv,
                base,
                gap_rel * ctx.thickness,
            );
            println!(
                "   tramo {}: malla común {} nodos/{} tri (aristas no conformes {}, celdas sin triangular {}), {} fotogramas; fotogramas con penetración {} (máx {} pares); tramos CCD no seguros {} (+{} indeterminados); estirado máx {:.2}% (aristas ≥0,1%·D), {:.2}% (≥1%·D); CCD estática inicio {} fin {}; construir {:.0} ms, certificar {:.0} ms; {} KB",
                i + 1,
                r.nodes,
                r.tris,
                r.nonmanifold,
                r.failed_cells,
                r.frames,
                r.pen_frames,
                r.pen_max,
                r.ccd_bad,
                r.ccd_indet,
                100.0 * r.strain_max,
                100.0 * r.strain_big,
                r.static0,
                r.static1,
                r.build_ms,
                r.cert_ms,
                r.bytes / 1024
            );
            sta = s.state_after.clone();
        }
    }
}

// ================================================================ pasos NO simples (Q2)

/// Q2 (a): ¿el solver rígido converge en el patrón SIN los pasos simples ya deshechos (el
/// subpatrón que queda por plegar en el atasco)? Referencia: el patrón entero.
#[test]
#[ignore = "spike F4-T1: Q2 rígido"]
fn spike_q2_rigido() {
    use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
    for (name, cp) in cases() {
        let Some(ctx) = prepare(&name, &cp) else { continue };
        let (steps, _, _) = decompose(&ctx, false);
        let undone: BTreeSet<usize> = steps.iter().flat_map(|s| s.mv.hinges.iter().copied()).collect();
        for (label, skip) in [("patrón entero", BTreeSet::new()), ("sin los pasos simples", undone.clone())] {
            let mut c = ctx.cpc.clone();
            for (i, cr) in c.creases.iter_mut().enumerate() {
                if skip.contains(&i) {
                    cr.assignment = CreaseAssignment::Flat;
                    cr.target_fold_angle = 0.0;
                } else {
                    cr.target_fold_angle = match cr.assignment {
                        CreaseAssignment::Mountain => -0.99 * std::f64::consts::PI,
                        CreaseAssignment::Valley => 0.99 * std::f64::consts::PI,
                        _ => 0.0,
                    };
                }
            }
            let t0 = Instant::now();
            let r = bar_hinge_solve(&c, &BarHingeConfig::default());
            println!(
                "== {name} [{label}] ({} pliegues M/V activos): bar_hinge_solve -> {} en {:.0} ms",
                c.creases.iter().filter(|x| x.assignment.is_fold()).count(),
                match &r {
                    Ok(t) => format!("OK dof={} {} fotogramas", t.dof, t.frames.len()),
                    Err(e) => format!("Err({e})"),
                },
                t0.elapsed().as_secs_f64() * 1e3
            );
        }
    }
}

/// Q2 (b): en el atasco, girar RÍGIDAMENTE la componente emparedada de cada recta (el
/// candidato a pliegue invertido) unos grados, hacia arriba y hacia abajo: pares que se
/// atraviesan en la malla fina del estado.
#[test]
#[ignore = "spike F4-T1: Q2 emparedado"]
fn spike_q2_emparedado() {
    for (name, cp) in cases() {
        let Some(ctx) = prepare(&name, &cp) else { continue };
        let (steps, real, stuck) = decompose(&ctx, false);
        let Some(blocks) = stuck else { continue };
        let st = steps.last().map(|s| s.state_after.clone()).unwrap_or(ctx.final_state.clone());
        let r = real.last().unwrap();
        let fig = &r.figure;
        let pos = fig.positions_3d();
        let tris: Vec<[usize; 3]> =
            fig.triangles.iter().map(|t| [t.nodes[0] as usize, t.nodes[1] as usize, t.nodes[2] as usize]).collect();
        let mut node_faces: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); pos.len()];
        for t in &fig.triangles {
            for &n in &t.nodes {
                node_faces[n as usize].insert(t.face as usize);
            }
        }
        let p0 = penetrations(&tris, &pos);
        println!("== {name}: atasco tras {} pasos; figura del atasco {} nodos/{} tri, {} pares que se atraviesan", steps.len(), pos.len(), tris.len(), p0);
        let _ = st;
        for (li, b) in blocks.iter().enumerate() {
            if b.blockers.is_empty() {
                continue;
            }
            for (side, faces) in &b.sided {
                let xs: BTreeSet<usize> = faces.iter().copied().collect();
                if xs.len() == ctx.cpc.faces.len() {
                    continue;
                }
                let class: Vec<u8> = node_faces
                    .iter()
                    .map(|fs| {
                        let x = fs.iter().filter(|f| xs.contains(f)).count();
                        if x == fs.len() { 1 } else if x == 0 { 0 } else { 2 }
                    })
                    .collect();
                let hinge_z: Vec<f64> = (0..pos.len()).filter(|&k| class[k] == 2).map(|k| pos[k].z).collect();
                let za = hinge_z.iter().sum::<f64>() / hinge_z.len().max(1) as f64;
                let mut line = String::new();
                for up in [true, false] {
                    for deg in [1.0f64, 5.0, 30.0, 90.0] {
                        let phi = (*side as f64) * if up { 1.0 } else { -1.0 } * deg.to_radians();
                        let moved: Vec<Point3<f64>> = (0..pos.len())
                            .map(|k| {
                                if class[k] != 1 {
                                    return pos[k];
                                }
                                let q = pos[k];
                                let s = b.n[0] * q.x + b.n[1] * q.y - b.o;
                                let along = Vector3::new(q.x, q.y, 0.0) - Vector3::new(b.n[0], b.n[1], 0.0) * s;
                                let h = q.z - za;
                                let (c, sn) = (phi.cos(), phi.sin());
                                Point3::from(along + Vector3::new(b.n[0], b.n[1], 0.0) * (s * c - h * sn) + Vector3::new(0.0, 0.0, za + s * sn + h * c))
                            })
                            .collect();
                        line.push_str(&format!(" {}{deg:.0}°:{}", if up { "↑" } else { "↓" }, penetrations(&tris, &moved)));
                    }
                }
                println!(
                    "   recta {li} (pliegues {:?}): componente lado {side} de {} caras {:?}; pares que se atraviesan al girarla rígida:{line}",
                    b.creases,
                    faces.len(),
                    faces
                );
            }
        }
    }
}
