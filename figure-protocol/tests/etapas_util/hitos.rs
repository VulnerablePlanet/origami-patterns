//! Hitos: estados planos intermedios certificados del MISMO patrón (mismas caras), con otra
//! asignación de pliegues. Regla de reescritura genérica: DESHACER un grupo de capas X (una
//! componente de caras a un lado de una recta del estado plano) REFLEJÁNDOLA sobre la recta.
#![allow(dead_code)]

use super::pu::*;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_diagnosis::flat_frame;
use engine::flat_figure::{FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus, FlatFigure};
use engine::flat_layers::job::LayerParams;
use engine::flat_layers::math::pair_key;
use nalgebra::Point2;
use std::collections::HashMap;
use std::time::Instant;

pub struct Hito {
    pub name: String,
    pub asg: Vec<CreaseAssignment>,
    pub st: FlatSt,
    pub fig: FlatFigure,
    pub ms: f64,
    /// Pares del orden que el resolvedor eligió distinto del esperado (resto-resto igual,
    /// X-X invertido) y si se pudo imponer el esperado.
    pub order_disagree: usize,
    pub order_imposed: bool,
}

impl Hito {
    pub fn folded(&self) -> Vec<usize> {
        self.asg.iter().enumerate().filter(|(_, a)| a.is_fold()).map(|(i, _)| i).collect()
    }
}

pub fn cp_with(ctx: &Ctx, asg: &[CreaseAssignment]) -> CreasePattern {
    let mut cp = ctx.cpc.clone();
    for (c, a) in cp.creases.iter_mut().zip(asg) {
        c.assignment = *a;
        c.target_fold_angle = match a {
            CreaseAssignment::Mountain => -std::f64::consts::PI,
            CreaseAssignment::Valley => std::f64::consts::PI,
            _ => 0.0,
        };
    }
    cp
}

/// Realiza un hito: capas con el resolvedor (F0+F1), figura y certificado, con el grosor de la
/// figura final. `expected`: orden preferido de algunos pares (clave -> «lo encima»).
pub fn realize_hito(
    ctx: &Ctx,
    name: &str,
    asg: Vec<CreaseAssignment>,
    expected: Option<&HashMap<u64, bool>>,
) -> Result<Hito, String> {
    realize_hito_rel(ctx, name, asg, expected, &[])
}

/// [`realize_hito`] con los mapas del hito VECINO (`old`): el orden esperado de un par se da en
/// el marco del vecino; si en el marco del hito nuevo esas caras salen VOLTEADAS (el marco ancla
/// una cara del grupo que se deshace y lo quieto aparece reflejado), «encima» y «debajo» se
/// intercambian: el orden físico se conserva (F4-T1f; ORIENT=0 restaura lo anterior).
pub fn realize_hito_rel(
    ctx: &Ctx,
    name: &str,
    asg: Vec<CreaseAssignment>,
    expected: Option<&HashMap<u64, bool>>,
    old: &[Aff],
) -> Result<Hito, String> {
    let t0 = Instant::now();
    let cp = cp_with(ctx, &asg);
    let params = FinalFigureParams { thickness: Some(ctx.thickness), ..Default::default() };
    let mut job = FinalFigureJob::new(&cp, params);
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    let conv = job.convex_input().cloned().ok_or("sin convexificar")?;
    if conv.faces.len() != ctx.cpc.faces.len() || conv.creases.len() != ctx.cpc.creases.len() {
        return Err(format!("la convexificación cambió las caras ({} / {})", conv.faces.len(), conv.creases.len()));
    }
    let fin = match job.into_outcome() {
        Some(FinalFigureOutcome::Figure(f)) => *f,
        Some(o) => {
            let s = format!("{o:?}");
            return Err(format!("sin figura: {}", &s[..s.len().min(300)]));
        }
        None => return Err("sin resultado".into()),
    };
    let frame = flat_frame(&cp, LayerParams::default().rel_tolerance).map_err(|_| "sin marco")?;
    let maps: Vec<Aff> = (0..cp.faces.len())
        .map(|f| {
            let o = frame.map_point(f, Point2::new(0.0, 0.0));
            let ex = frame.map_point(f, Point2::new(1.0, 0.0)) - o;
            let ey = frame.map_point(f, Point2::new(0.0, 1.0)) - o;
            Aff { m: [[ex.x, ey.x], [ex.y, ey.y]], t: [o.x, o.y] }
        })
        .collect();
    let mut order = HashMap::new();
    for (a, b) in fin.state.edges() {
        order.insert(pair_key(a, b), a < b);
    }
    let mut st = FlatSt { maps, order };
    let mut fig = fin.figure;
    let mut disagree = 0;
    let mut imposed = false;
    if let Some(exp) = expected {
        let orient = std::env::var("ORIENT").map(|v| v != "0").unwrap_or(true) && !old.is_empty();
        let mut merged = st.order.clone();
        for (k, v) in &st.order {
            if let Some(e) = exp.get(k) {
                let (a, _) = engine::flat_layers::math::unpair_key(*k);
                let e = &(if orient && st.maps[a as usize].det() * old[a as usize].det() < 0.0 { !*e } else { *e });
                if e != v {
                    disagree += 1;
                    merged.insert(*k, *e);
                }
            }
        }
        if disagree > 0 {
            let alt = FlatSt { maps: st.maps.clone(), order: merged };
            match ctx.realize(&alt) {
                Ok(r) if r.certified.is_ok() => {
                    st = alt;
                    fig = r.figure;
                    imposed = true;
                }
                _ => {}
            }
        }
    }
    Ok(Hito {
        name: name.into(),
        asg,
        st,
        fig,
        ms: t0.elapsed().as_secs_f64() * 1e3,
        order_disagree: disagree,
        order_imposed: imposed,
    })
}

/// Componentes de caras respecto de la recta del estado `st` que contiene el pliegue `c0`:
/// (recta, pliegues de la recta, componente de cada cara, lado de cada componente).
pub struct LineComps {
    pub n: [f64; 2],
    pub o: f64,
    pub hs: Vec<usize>,
    pub comp: Vec<usize>,
    pub side: HashMap<usize, i8>,
}

pub fn line_comps(ctx: &Ctx, st: &FlatSt, c0: usize) -> Option<LineComps> {
    let pos = ctx.positions(st);
    let (n, o, hs) = ctx.lines(st, &pos).into_iter().find(|l| l.2.contains(&c0))?;
    let nf = ctx.cpc.faces.len();
    let mut par: Vec<usize> = (0..nf).collect();
    fn find(p: &mut Vec<usize>, x: usize) -> usize {
        let mut r = x;
        while p[r] != r {
            r = p[r];
        }
        p[x] = r;
        r
    }
    for (c, fs) in ctx.topo.crease_faces.iter().enumerate() {
        if fs.len() == 2 && !hs.contains(&c) {
            let (a, b) = (find(&mut par, fs[0]), find(&mut par, fs[1]));
            par[a] = b;
        }
    }
    let comp: Vec<usize> = (0..nf).map(|f| find(&mut par, f)).collect();
    let mut ext: HashMap<usize, (f64, f64)> = HashMap::new();
    for f in 0..nf {
        let e = ext.entry(comp[f]).or_insert((f64::MAX, f64::MIN));
        for &v in &ctx.cpc.faces[f].vertices {
            let s = n[0] * pos[v].x + n[1] * pos[v].y - o;
            e.0 = e.0.min(s);
            e.1 = e.1.max(s);
        }
    }
    let tol = 10.0 * ctx.tol;
    let side = ext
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
    Some(LineComps { n, o, hs, comp, side })
}

/// Deshace por reflexión: X = la componente a un lado de la recta del pliegue `c0` de MENOR área
/// (o la que contiene la cara `face`, si se da). Devuelve la asignación nueva, X y el orden
/// esperado de los pares resto-resto y X-X.
pub fn undo_reflect(
    ctx: &Ctx,
    h: &Hito,
    c0: usize,
    face: Option<usize>,
) -> Result<(Vec<CreaseAssignment>, Vec<bool>, HashMap<u64, bool>), String> {
    let lc = line_comps(ctx, &h.st, c0).ok_or(format!("el pliegue {c0} no está plegado"))?;
    let nf = ctx.cpc.faces.len();
    let pick = match face {
        Some(f) => lc.comp[f],
        None => {
            let mut best: Option<(f64, usize)> = None;
            for (&c, &s) in &lc.side {
                if s == 0 {
                    continue;
                }
                let a: f64 = (0..nf).filter(|&f| lc.comp[f] == c).map(|f| face_area(&ctx.cpc, f)).sum();
                if best.map_or(true, |b| a < b.0) {
                    best = Some((a, c));
                }
            }
            best.ok_or(format!("la recta de {c0} no tiene componente a un lado"))?.1
        }
    };
    if lc.side[&pick] == 0 {
        return Err(format!("la componente elegida en la recta de {c0} está a caballo"));
    }
    let x: Vec<bool> = (0..nf).map(|f| lc.comp[f] == pick).collect();
    if x.iter().all(|&b| b) {
        return Err("X es todo el papel".into());
    }
    let mut asg = h.asg.clone();
    for (c, fs) in ctx.topo.crease_faces.iter().enumerate() {
        if fs.len() != 2 {
            continue;
        }
        match (x[fs[0]], x[fs[1]]) {
            // un giro RÍGIDO de X no cambia el M/V de sus pliegues internos (pliegue simple);
            // si X conserva su orden interno (pliegue invertido) sí cambia: lo decide
            // `realize_undo` buscando qué pliegues internos voltear
            (true, true) => {}
            (false, false) => {}
            _ => {
                if !asg[c].is_fold() || !lc.hs.contains(&c) {
                    return Err(format!("el borde de X tiene el pliegue {c} fuera de la recta"));
                }
                asg[c] = CreaseAssignment::Flat;
            }
        }
    }
    let mut exp = HashMap::new();
    for (k, v) in &h.st.order {
        let (a, b) = engine::flat_layers::math::unpair_key(*k);
        if !x[a as usize] && !x[b as usize] {
            exp.insert(*k, *v);
        }
    }
    Ok((asg, x, exp))
}

/// ¿Cumple Maekawa (|M − V| = 2) cada vértice interior con pliegues?
pub fn maekawa_ok(ctx: &Ctx, asg: &[CreaseAssignment]) -> bool {
    let nv = ctx.cpc.vertices.len();
    let mut m = vec![0i32; nv];
    let mut v = vec![0i32; nv];
    let mut border = vec![false; nv];
    for (c, cr) in ctx.cpc.creases.iter().enumerate() {
        for &p in &[cr.v0, cr.v1] {
            match asg[c] {
                CreaseAssignment::Mountain => m[p] += 1,
                CreaseAssignment::Valley => v[p] += 1,
                CreaseAssignment::Border | CreaseAssignment::Cut => border[p] = true,
                _ => {}
            }
        }
    }
    (0..nv).all(|p| border[p] || m[p] + v[p] == 0 || (m[p] - v[p]).abs() == 2)
}

/// Realiza el hito que resulta de deshacer X: prueba qué pliegues INTERNOS de X voltear (M↔V),
/// de menos a más volteos (0 = pliegue simple; todos = pliegue invertido), con Maekawa como
/// filtro y el resolvedor de capas como oráculo. Devuelve el hito y los volteados.
pub fn realize_undo(
    ctx: &Ctx,
    name: &str,
    asg: Vec<CreaseAssignment>,
    x: &[bool],
    exp: &HashMap<u64, bool>,
    max_tries: usize,
    old: &[Aff],
) -> Result<(Hito, Vec<usize>, usize), String> {
    let internal: Vec<usize> = ctx
        .topo
        .crease_faces
        .iter()
        .enumerate()
        .filter(|(c, fs)| fs.len() == 2 && x[fs[0]] && x[fs[1]] && asg[*c].is_fold())
        .map(|(c, _)| c)
        .collect();
    let k = internal.len();
    let mut masks: Vec<u64> = if k <= 20 { (0..(1u64 << k)).collect() } else { vec![0, 1] };
    // primero ninguno, luego todos, luego por número de volteos (y de todos hacia abajo)
    let full = if k > 20 { 1 } else { (1u64 << k) - 1 };
    masks.sort_by_key(|&mk| {
        let ones = mk.count_ones() as usize;
        (ones.min(k - ones), mk != 0 && mk != full, ones)
    });
    let mut tries = 0;
    let mut last_err = String::from("sin candidatos");
    for mk in masks {
        let mut a = asg.clone();
        let mut flipped = Vec::new();
        for (i, &c) in internal.iter().enumerate() {
            let flip = if k > 20 { mk == 1 } else { mk >> i & 1 == 1 };
            if flip {
                a[c] = match a[c] {
                    CreaseAssignment::Mountain => CreaseAssignment::Valley,
                    _ => CreaseAssignment::Mountain,
                };
                flipped.push(c);
            }
        }
        if !maekawa_ok(ctx, &a) {
            continue;
        }
        tries += 1;
        if tries > max_tries {
            break;
        }
        match realize_hito_rel(ctx, name, a, Some(exp), old) {
            Ok(h) => return Ok((h, flipped, tries)),
            Err(e) => last_err = e,
        }
    }
    Err(format!("{tries} asignaciones probadas ({k} pliegues internos); última: {last_err}"))
}
