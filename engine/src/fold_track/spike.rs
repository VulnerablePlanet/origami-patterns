//! SPIKE `tope-por-etapa` (NO se fusiona): topes configurables por entorno y diario de la marcha.
//!
//! * `SPIKE_TOPE_X`: multiplica el tope por etapa (`stage_units_cap`). Por defecto 1.
//! * `SPIKE_TOTAL_X`: multiplica el tope total de la pista por etapas (no el de los hitos).
//! * `SPIKE_SIN_CORTE=1`: apaga el corte temprano (`cut::Watch`).
//! * `SPIKE_DIARIO=archivo`: una línea JSON por equilibrio aceptado y por suceso de etapa.
//!
//! Sin variables, el motor hace EXACTAMENTE lo mismo que la base.

use super::math::V3;
use super::mesh::HKind;
use super::model::Model;
use std::io::Write;
use std::sync::{Mutex, OnceLock};

fn num(name: &str) -> f64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(1.0)
}

pub(super) fn stage_x() -> f64 {
    static V: OnceLock<f64> = OnceLock::new();
    *V.get_or_init(|| num("SPIKE_TOPE_X"))
}

pub(super) fn total_x() -> f64 {
    static V: OnceLock<f64> = OnceLock::new();
    *V.get_or_init(|| num("SPIKE_TOTAL_X"))
}

pub(super) fn no_cut() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var_os("SPIKE_SIN_CORTE").is_some())
}

fn file() -> Option<&'static Mutex<std::fs::File>> {
    static F: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
    F.get_or_init(|| {
        let p = std::env::var_os("SPIKE_DIARIO")?;
        Some(Mutex::new(std::fs::File::create(p).expect("SPIKE_DIARIO")))
    })
    .as_ref()
}

pub(super) fn logging() -> bool {
    file().is_some()
}

pub(super) fn log(line: &str) {
    if let Some(f) = file() {
        let _ = writeln!(f.lock().expect("diario"), "{line}");
    }
}

/// Energía por término en `x`: barras, membrana, pliegues y caras.
pub(super) fn energies(m: &Model, x: &[V3], cur: &[f64], t: f64) -> [f64; 4] {
    let w = t.max(0.0).powf(m.p.power);
    let mut e = [0.0; 4];
    for ed in &m.mesh.edges {
        let lr = ed.ll + w * (ed.lf - ed.ll);
        let l = (x[ed.b] - x[ed.a]).norm();
        e[0] += 0.5 * m.p.kb / ed.lp.max(m.p.lfloor) * (l - lr) * (l - lr);
    }
    for (h, &c) in m.mesh.hinges.iter().zip(cur) {
        let r = c - m.target(h, t);
        let k = match h.kind {
            HKind::Crease(_) => 2,
            HKind::Flat => 3,
        };
        let kh = if k == 2 { m.p.kc } else { m.p.kf };
        e[k] += 0.5 * kh * h.le * h.wgt * r * r;
    }
    e[1] = m.eval(x, cur, t, None).e - e[0] - e[2] - e[3];
    e
}

/// Los pliegues peor seguidos en `t`: (pliegue, error máximo en rad), de mayor a menor, y cuántos
/// pasan de 0,6 rad, 1,5 rad y el total de pliegues que se mueven en el tramo.
pub(super) fn worst_creases(
    m: &Model,
    cur: &[f64],
    t: f64,
    k: usize,
) -> (Vec<(usize, f64)>, [usize; 3]) {
    let mut by: std::collections::BTreeMap<usize, (f64, bool)> = Default::default();
    for (h, &c) in m.mesh.hinges.iter().zip(cur) {
        if let HKind::Crease(i) = h.kind {
            let e = (c - m.target(h, t)).abs();
            let v = by.entry(i).or_insert((0.0, false));
            v.0 = v.0.max(e);
            v.1 |= (h.theta_fig - h.theta_lo).abs() > 0.1;
        }
    }
    let n = [
        by.values().filter(|v| v.0 > 0.6).count(),
        by.values().filter(|v| v.0 > 1.5).count(),
        by.values().filter(|v| v.1).count(),
    ];
    let mut v: Vec<(usize, f64)> = by.into_iter().map(|(i, v)| (i, v.0)).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.truncate(k);
    (v, n)
}

// ---------------------------------------------------------------- seguimiento de los pliegues

/// Reparto de los pliegues QUE SE MUEVEN en el tramo según qué parte del giro pedido hicieron:
/// (recorrido real)/(recorrido pedido) ponderado por el largo. Cuenta de pliegues con < 10 %,
/// 10–50 %, 50–90 % y ≥ 90 %, y el largo (fracción del total que se mueve) de los de < 10 %.
pub(super) fn follow(m: &Model, cur: &[f64], t: f64) -> ([usize; 4], f64) {
    let mut by: std::collections::BTreeMap<usize, (f64, f64)> = Default::default();
    for (h, &c) in m.mesh.hinges.iter().zip(cur) {
        let HKind::Crease(i) = h.kind else { continue };
        let want = h.theta_fig - m.target(h, t);
        if (h.theta_fig - h.theta_lo).abs() < 0.1 || want.abs() < 1e-3 {
            continue;
        }
        let v = by.entry(i).or_insert((0.0, 0.0));
        v.0 += h.le * (h.theta_fig - c) / want;
        v.1 += h.le;
    }
    let mut n = [0; 4];
    let (mut stuck, mut total) = (0.0, 0.0);
    for (s, l) in by.values() {
        let r = s / l;
        total += l;
        let k = if r < 0.1 {
            stuck += l;
            0
        } else if r < 0.5 {
            1
        } else if r < 0.9 {
            2
        } else {
            3
        };
        n[k] += 1;
    }
    (n, if total > 0.0 { stuck / total } else { 0.0 })
}

// ---------------------------------------------------------------- precedencia en los vértices

use crate::cp::{CreaseAssignment, CreasePattern};

/// Análisis ESTÁTICO de un colapso (papel → todos los pliegues de `asg` a ±π) con caras rígidas.
///
/// En un vértice interior de grado 4 con un par de pliegues ALINEADOS de igual M/V, el par se
/// dobla PRIMERO (el otro a 0) y solo con él a ±π se puede doblar el otro par (doblar por la mitad
/// y volver a doblar): no hay configuración rígida con los dos pares a medias. En los demás
/// vértices de grado 4 los cuatro pliegues se mueven A LA VEZ. Grado 2 alineado: a la vez.
/// Grado ≥ 6: no se impone nada (tienen más libertad; el análisis es optimista).
pub(super) struct Precedence {
    pub deg4: usize,
    pub deg4_seq: usize,
    pub more: usize,
    /// Clase de cada pliegue (los que se mueven a la vez) y nivel de la clase (0 = se dobla antes).
    pub level: Vec<Option<usize>>,
    pub levels: usize,
    pub classes: usize,
    /// Vértices que piden orden entre pliegues de la MISMA clase (contradicción: sin camino rígido).
    pub self_conflict: usize,
    /// Clases y pliegues en un ciclo de precedencias (o con contradicción propia).
    pub cyc_classes: usize,
    pub cyc_creases: usize,
    pub folded: usize,
}

pub(super) fn precedence(cp: &CreasePattern, asg: &[CreaseAssignment]) -> Precedence {
    let nc = cp.creases.len();
    let mut uf: Vec<usize> = (0..nc).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut star: Vec<Vec<(f64, usize)>> = vec![Vec::new(); cp.vertices.len()];
    for (c, cr) in cp.creases.iter().enumerate() {
        if asg[c].is_fold() {
            for (v, w) in [(cr.v0, cr.v1), (cr.v1, cr.v0)] {
                let d = cp.vertices[w].position - cp.vertices[v].position;
                star[v].push((d.y.atan2(d.x), c));
            }
        }
    }
    let pi = std::f64::consts::PI;
    let straight = |a: f64, b: f64| {
        let d = (a - b).abs();
        (d - pi).abs() < 1e-5
    };
    let mut before: Vec<(usize, usize)> = Vec::new();
    let (mut deg4, mut deg4_seq, mut more) = (0, 0, 0);
    for (v, s) in star.iter_mut().enumerate() {
        if cp.vertices[v].is_boundary {
            continue;
        }
        s.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut tie = |a: usize, b: usize| {
            let (a, b) = (root(&mut uf, a), root(&mut uf, b));
            uf[a.max(b)] = a.min(b);
        };
        match s.len() {
            2 if straight(s[0].0, s[1].0) => tie(s[0].1, s[1].1),
            4 => {
                deg4 += 1;
                let same =
                    |i: usize| straight(s[i].0, s[i + 2].0) && asg[s[i].1] == asg[s[i + 2].1];
                let first = if same(0) {
                    Some(0)
                } else if same(1) {
                    Some(1)
                } else {
                    None
                };
                match first {
                    Some(i) => {
                        deg4_seq += 1;
                        tie(s[i].1, s[i + 2].1);
                        tie(s[1 - i].1, s[3 - i].1);
                        before.push((s[i].1, s[1 - i].1));
                    }
                    None => {
                        for k in 1..4 {
                            tie(s[0].1, s[k].1);
                        }
                    }
                }
            }
            n if n > 4 => more += 1,
            _ => {}
        }
    }
    // grafo de clases
    let class: Vec<usize> = (0..nc).map(|c| root(&mut uf, c)).collect();
    let mut next: std::collections::BTreeMap<usize, std::collections::BTreeSet<usize>> =
        Default::default();
    let mut nodes: std::collections::BTreeSet<usize> = Default::default();
    for c in (0..nc).filter(|&c| asg[c].is_fold()) {
        nodes.insert(class[c]);
    }
    let mut self_conflict = 0;
    for &(a, b) in &before {
        let (a, b) = (class[a], class[b]);
        if a == b {
            self_conflict += 1;
        }
        next.entry(a).or_default().insert(b);
    }
    // alcance por clase: en un ciclo, la clase se alcanza a sí misma
    let empty = Default::default();
    let mut cyclic: std::collections::BTreeSet<usize> = Default::default();
    for &n0 in &nodes {
        let mut seen: std::collections::BTreeSet<usize> = Default::default();
        let mut stack: Vec<usize> = next.get(&n0).unwrap_or(&empty).iter().copied().collect();
        while let Some(x) = stack.pop() {
            if seen.insert(x) {
                stack.extend(next.get(&x).unwrap_or(&empty).iter().copied());
            }
        }
        if seen.contains(&n0) {
            cyclic.insert(n0);
        }
    }
    // niveles: camino más largo, sin contar las aristas dentro de los ciclos
    let mut lev: std::collections::BTreeMap<usize, usize> = nodes.iter().map(|&n| (n, 0)).collect();
    for _ in 0..nodes.len().min(400) {
        let mut moved = false;
        for (a, bs) in &next {
            for b in bs {
                if cyclic.contains(a) && cyclic.contains(b) {
                    continue;
                }
                if lev[b] < lev[a] + 1 {
                    let l = lev[a] + 1;
                    lev.insert(*b, l);
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    let level: Vec<Option<usize>> =
        (0..nc).map(|c| asg[c].is_fold().then(|| lev[&class[c]])).collect();
    Precedence {
        deg4,
        deg4_seq,
        more,
        levels: lev.values().copied().max().map_or(0, |m| m + 1),
        classes: nodes.len(),
        self_conflict,
        cyc_classes: cyclic.len(),
        cyc_creases: (0..nc).filter(|&c| asg[c].is_fold() && cyclic.contains(&class[c])).count(),
        folded: level.iter().flatten().count(),
        level,
    }
}

// ---------------------------------------------------------------- calendario del colapso

/// Capas por encima y por debajo del punto medio de cada pliegue en la figura: la menor de las
/// dos es su PROFUNDIDAD (0 = capa exterior).
pub(super) fn depths(m: &Model, nc: usize) -> Vec<Option<f64>> {
    let mesh = &*m.mesh;
    let mut sum = vec![(0.0, 0.0); nc];
    for h in &mesh.hinges {
        let HKind::Crease(c) = h.kind else { continue };
        let p = (mesh.fig[h.a] + mesh.fig[h.b]) * 0.5;
        let (mut up, mut down) = (0usize, 0usize);
        for t in &mesh.tris {
            let (a, b, q) = (mesh.fig[t[0]], mesh.fig[t[1]], mesh.fig[t[2]]);
            let cr = |u: &V3, v: &V3| (v.x - u.x) * (p.y - u.y) - (v.y - u.y) * (p.x - u.x);
            let (d0, d1, d2) = (cr(&a, &b), cr(&b, &q), cr(&q, &a));
            if (d0 > 0.0 && d1 > 0.0 && d2 > 0.0) || (d0 < 0.0 && d1 < 0.0 && d2 < 0.0) {
                let s = d0 + d1 + d2;
                let z = (a.z * d1 + b.z * d2 + q.z * d0) / s;
                if z > p.z {
                    up += 1;
                } else {
                    down += 1;
                }
            }
        }
        sum[c].0 += h.le * up.min(down) as f64;
        sum[c].1 += h.le;
    }
    sum.into_iter().map(|(s, l)| (l > 0.0).then(|| s / l)).collect()
}

/// Calendario pedido por `SPIKE_CAL` (`prec`, `precinv`, `prof`, `profinv`, `azar`) con ventanas de
/// ancho `SPIKE_ANCHO` (fracción de `t`, 0,3 por defecto): por pliegue, `(t0, t1)`; a `t ≤ t0` está
/// abierto y a `t ≥ t1` cerrado. Rango 0 = se dobla antes.
pub(super) fn calendar(
    m: &Model,
    cp: &CreasePattern,
    asg: &[CreaseAssignment],
) -> Option<Vec<[f64; 2]>> {
    let kind = std::env::var("SPIKE_CAL").ok()?;
    let width = std::env::var("SPIKE_ANCHO").ok().and_then(|v| v.parse().ok()).unwrap_or(0.3f64);
    let nc = cp.creases.len();
    let key: Vec<Option<f64>> = match kind.as_str() {
        "prec" | "precinv" => {
            precedence(cp, asg).level.into_iter().map(|l| l.map(|l| l as f64)).collect()
        }
        "prof" | "profinv" => depths(m, nc),
        "azar" => (0..nc)
            .map(|c| Some(((c as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f64))
            .collect(),
        _ => return None,
    };
    // rango por valor distinto (los empates van juntos)
    let mut vals: Vec<f64> = (0..nc).filter(|&c| asg[c].is_fold()).filter_map(|c| key[c]).collect();
    vals.sort_by(f64::total_cmp);
    let n = vals.len().max(2) as f64;
    let by_level = kind.starts_with("prec");
    let top = vals.last().copied().unwrap_or(0.0).max(1.0);
    let rank = |v: f64| {
        if by_level {
            v / top
        } else {
            vals.partition_point(|&x| x < v) as f64 / (n - 1.0)
        }
    };
    // `prof`: la capa exterior se dobla la ÚLTIMA (se abre la primera)
    let flip = matches!(kind.as_str(), "precinv" | "prof");
    let width = if by_level { width.min(1.0).max(1.0 / (top + 1.0)) } else { width };
    Some(
        (0..nc)
            .map(|c| {
                let r = key[c].map_or(0.0, rank).clamp(0.0, 1.0);
                let r = if flip { 1.0 - r } else { r };
                let a = r * (1.0 - width);
                [a, a + width]
            })
            .collect(),
    )
}

/// Una fase de la pista entera, con el reloj de pared desde la primera llamada.
pub(super) fn phase(fields: &str) {
    static T0: OnceLock<std::time::Instant> = OnceLock::new();
    let t = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
    log(&format!("{{{fields},\"fase\":true,\"reloj\":{t:.2}}}"));
}

/// `SPIKE_MUELLE_EN`: cuándo empieza el muelle (`fin`, como en la base; `corte`; `inicio`).
pub(super) fn spring_at() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| std::env::var("SPIKE_MUELLE_EN").unwrap_or_else(|_| "fin".into()))
}

/// `SPIKE_MUELLE`: estirado p99 hasta el que un tramo acabado con muelle vale como APROXIMADO.
pub(super) fn spring_strain() -> f64 {
    static V: OnceLock<f64> = OnceLock::new();
    *V.get_or_init(|| {
        std::env::var("SPIKE_MUELLE").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0)
    })
}

// ---------------------------------------------------------------- prueba corta de M (pares y cotas)

fn pairs_file() -> Option<&'static Mutex<std::fs::File>> {
    static F: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
    F.get_or_init(|| {
        let p = std::env::var_os("SPIKE_PARES")?;
        Some(Mutex::new(std::fs::File::create(p).expect("SPIKE_PARES")))
    })
    .as_ref()
}

/// `SPIKE_PARES=archivo`: una línea JSON por fotograma medido con sus pares MARCADOS.
pub(super) fn pairs_on() -> bool {
    pairs_file().is_some()
}

pub(super) fn pairs_log(line: &str) {
    if let Some(f) = pairs_file() {
        let _ = writeln!(f.lock().expect("pares"), "{line}");
    }
}

/// Lo que se hunde un cruce: de cada triángulo, lo que asoma por el lado MENOR del plano del otro;
/// la menor de las dos (un pellizco en una esquina da ~0; una solapa que atraviesa otra, su tamaño).
pub(super) fn cross_depth(ta: [usize; 3], tb: [usize; 3], x: &[V3]) -> f64 {
    let side = |t: [usize; 3], s: [usize; 3]| {
        let n = (x[s[1]] - x[s[0]]).cross(&(x[s[2]] - x[s[0]]));
        let nn = n.norm();
        if nn < 1e-300 {
            return 0.0;
        }
        let n = n / nn;
        let d: Vec<f64> = t.iter().map(|&v| (x[v] - x[s[0]]).dot(&n)).collect();
        let pos = d.iter().copied().fold(0.0, f64::max);
        let neg = d.iter().copied().fold(0.0, |a: f64, b| a.max(-b));
        pos.min(neg)
    };
    side(ta, tb).min(side(tb, ta))
}

/// Separación de capas (valor absoluto, unidades de `y`) de dos triángulos en un estado PLANO; 0 si
/// se cruzan; `None` si no se solapan en planta.
pub(super) fn layer_gap(ta: [usize; 3], tb: [usize; 3], y: &[V3]) -> Option<f64> {
    super::measure::pair_gap(ta, tb, y).map(|(lo, hi)| {
        if lo > 0.0 {
            lo
        } else if hi < 0.0 {
            -hi
        } else {
            0.0
        }
    })
}

fn opt_num(name: &str) -> Option<f64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

/// `SPIKE_MUELLE_ITERS`: iteraciones por escalón del muelle del RESCATE (40 en la base).
pub(super) fn spring_iters() -> Option<usize> {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_MUELLE_ITERS")).map(|v| v as usize)
}

/// `SPIKE_MUELLE_SALTO`: escalones que avanza el muelle del RESCATE cada vez (1 = ×√10).
pub(super) fn spring_step() -> usize {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_MUELLE_SALTO")).map_or(1, |v| (v as usize).max(1))
}

/// `SPIKE_MUELLE_DESDE`: escalón en que empieza el muelle del RESCATE (0 = 1e-8).
pub(super) fn spring_from() -> usize {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_MUELLE_DESDE")).map_or(0, |v| v as usize)
}

/// `SPIKE_MUELLE_TOPE`: unidades que puede gastar el RESCATE antes de volver a la interpolación
/// (0 = sin tope, como en la prueba corta).
pub(super) fn spring_cap() -> u64 {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_MUELLE_TOPE")).map_or(0, |v| v as u64)
}

// ---------------------------------------------------------------- prueba M con contacto ligero

/// `SPIKE_CONTACTO_K`: rigidez de la resistencia entre capas en el muelle del RESCATE (0 = sin).
pub(super) fn contact_k() -> f64 {
    static V: OnceLock<f64> = OnceLock::new();
    *V.get_or_init(|| opt_num("SPIKE_CONTACTO_K").unwrap_or(0.0))
}

/// `SPIKE_CONTACTO_D0`: hundimiento admitido antes de penalizar, en GROSORES (2 por defecto).
pub(super) fn contact_d0_tau() -> f64 {
    static V: OnceLock<f64> = OnceLock::new();
    *V.get_or_init(|| opt_num("SPIKE_CONTACTO_D0").unwrap_or(2.0))
}

/// `SPIKE_CONTACTO_MODO`: `todos` (por defecto) o `apilados` (solo pares que se solapan en
/// planta en el hito de llegada).
pub(super) fn contact_stacked() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var("SPIKE_CONTACTO_MODO").is_ok_and(|v| v == "apilados"))
}

// ---------------------------------------------------------------- prueba: rescate ORDENADO

/// `SPIKE_ORDEN`: clave del orden del muelle del RESCATE (`prof`, `profinv`, `prec`). Sin ella, el
/// rescate es M tal cual (todos los pliegues a su hito a la vez).
pub(super) fn order_key() -> Option<&'static str> {
    static V: OnceLock<Option<String>> = OnceLock::new();
    V.get_or_init(|| std::env::var("SPIKE_ORDEN").ok().filter(|v| !v.is_empty())).as_deref()
}

/// `SPIKE_ORDEN_PASOS`: subobjetivos del rescate ordenado antes del muelle (4 por defecto).
pub(super) fn order_steps() -> usize {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_ORDEN_PASOS")).map_or(4, |v| (v as usize).max(1))
}

/// `SPIKE_ORDEN_ANCHO`: ancho de la ventana de cada pliegue (fracción de `t`). Estrecho (0,02) =
/// grupos que se abren uno tras otro; ancho (0,5) = rampa que se solapa.
pub(super) fn order_width() -> f64 {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_ORDEN_ANCHO")).unwrap_or(0.02).clamp(1e-3, 1.0)
}

/// `SPIKE_ORDEN_ITERS`: iteraciones de cada subobjetivo (las del escalón del muelle por defecto).
pub(super) fn order_iters() -> Option<usize> {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_ORDEN_ITERS")).map(|v| v as usize)
}

/// Ventanas `(t0, t1)` del rescate ordenado. Solo se ordenan los pliegues que SE MUEVEN en la
/// etapa (su bisagra cambia más de 0,1 rad entre los dos hitos); los demás llevan `[0, 1]` (su
/// objetivo no cambia). Rango por valor de la clave (empates juntos), 1 = se abre el PRIMERO en la
/// marcha (de la figura al hito de partida), es decir, se cierra el ÚLTIMO al reproducir.
/// * `prof`: la capa exterior (profundidad menor en la figura) se abre la primera, como el
///   calendario (b) que plegó GM16.
/// * `profinv`: al revés (control).
/// * `prec`: niveles de precedencia de los vértices de grado 4 con los ciclos rotos (`precedence`):
///   el nivel 0 se dobla antes al reproducir, así que se abre el último.
pub(super) fn order_windows(
    m: &Model,
    cp: &CreasePattern,
    asg: &[CreaseAssignment],
    key: &str,
    width: f64,
) -> Option<Vec<[f64; 2]>> {
    let nc = cp.creases.len();
    let mut moving = vec![false; nc];
    for h in &m.mesh.hinges {
        if let HKind::Crease(c) = h.kind {
            if c < nc && (h.theta_fig - h.theta_lo).abs() > 0.1 {
                moving[c] = true;
            }
        }
    }
    let raw: Vec<Option<f64>> = match key {
        "prof" | "profinv" => depths(m, nc),
        "prec" => precedence(cp, asg).level.into_iter().map(|l| l.map(|l| l as f64)).collect(),
        _ => return None,
    };
    // `prof`: profundidad MENOR = se abre antes (rango alto)
    let flip = key == "prof";
    let val: Vec<Option<f64>> =
        (0..nc).map(|c| if moving[c] { raw.get(c).copied().flatten() } else { None }).collect();
    let mut vals: Vec<f64> = val.iter().flatten().copied().collect();
    if vals.is_empty() {
        return None;
    }
    vals.sort_by(f64::total_cmp);
    let n = vals.len().max(2) as f64;
    let rank = |v: f64| vals.partition_point(|&x| x < v) as f64 / (n - 1.0);
    Some(
        (0..nc)
            .map(|c| match val[c] {
                None => [0.0, 1.0],
                Some(v) => {
                    let r = rank(v).clamp(0.0, 1.0);
                    let r = if flip { 1.0 - r } else { r };
                    let a = r * (1.0 - width);
                    [a, a + width]
                }
            })
            .collect(),
    )
}

/// `SPIKE_ORDEN_MODO`: `sub` (subobjetivos de ángulo sin muelle, por defecto) o `ancla` (el muelle
/// hacia el hito con la rigidez de cada nodo RETRASADA según el orden de sus pliegues).
pub(super) fn order_mode() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| std::env::var("SPIKE_ORDEN_MODO").unwrap_or_else(|_| "sub".into()))
}

/// `SPIKE_ORDEN_RETRASO`: escalones del muelle (×√10 cada uno) que espera el nodo que se abre el
/// ÚLTIMO respecto del que se abre el primero (6 por defecto = un factor 1 000 de rigidez).
pub(super) fn order_lag() -> f64 {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_ORDEN_RETRASO")).unwrap_or(6.0).max(0.0)
}

/// Retraso (en escalones del muelle) de cada nodo: `lag·(1 − r)`, con `r` el mayor rango de los
/// pliegues que se mueven en las bisagras que lo tocan (1 = se abre el primero). Un nodo que no
/// toca ningún pliegue que se mueva lleva el retraso medio.
pub(super) fn node_lags(m: &Model, w: &[[f64; 2]], lag: f64) -> Vec<f64> {
    let mut r = vec![f64::NAN; m.mesh.paper.len()];
    for h in &m.mesh.hinges {
        let HKind::Crease(c) = h.kind else { continue };
        let Some(win) = w.get(c) else { continue };
        let width = win[1] - win[0];
        if width >= 1.0 || (h.theta_fig - h.theta_lo).abs() <= 0.1 {
            continue;
        }
        let rc = (win[0] / (1.0 - width)).clamp(0.0, 1.0);
        for v in [h.a, h.b, h.c, h.d] {
            if r[v].is_nan() || rc > r[v] {
                r[v] = rc;
            }
        }
    }
    r.into_iter().map(|r| lag * (1.0 - if r.is_nan() { 0.5 } else { r })).collect()
}

/// Rigidez del muelle de un nodo con retraso `lag` en el escalón `level` (la de `approach_k`
/// llevada a escalones reales y con el mismo techo, 1e2).
pub(super) fn lagged_k(level: f64, lag: f64) -> f64 {
    1e-8 * 10f64.powf((level - lag).min(20.0) / 2.0)
}

// ------------------------------------------------- spike `posturas-intermedias` (no se fusiona)

/// `SPIKE_POSTURAS=seguir`: la etapa que hoy sale APROXIMADA no se queda con la interpolación
/// geométrica: el papel la SIGUE con un muelle blando hacia cada fotograma de la interpolación
/// (las barras mandan: el papel no se estira para alcanzarla) y se relaja en cada uno. Sin la
/// variable, la base.
pub(super) fn postures_on() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var("SPIKE_POSTURAS").is_ok_and(|v| v == "seguir"))
}

/// `SPIKE_POSTURAS_K`: rigidez del muelle de seguimiento (1e-3 por defecto; barras `kb/L` ≥ 1).
pub(super) fn postures_k() -> f64 {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_POSTURAS_K")).unwrap_or(1e-3)
}

/// `SPIKE_POSTURAS_PASO`: un fotograma clave cada vez que la interpolación se aleja esto (en
/// `dmax`, el paso de la marcha) del clave anterior (1 por defecto).
pub(super) fn postures_step() -> f64 {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_POSTURAS_PASO")).unwrap_or(1.0)
}

/// `SPIKE_POSTURAS_ITERS`: iteraciones de Gauss-Newton por fotograma clave (20 por defecto).
pub(super) fn postures_iters() -> usize {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_POSTURAS_ITERS")).map_or(20, |v| (v as usize).max(1))
}

/// `SPIKE_POSTURAS_KF`: multiplica la rigidez de las bisagras de CARA en el seguimiento (1 = la de
/// siempre, igual que la de pliegue).
pub(super) fn postures_kf() -> f64 {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_POSTURAS_KF")).unwrap_or(1.0)
}

/// `SPIKE_POSTURAS_PRED=0`: sin predictor (cada fotograma clave arranca donde quedó el anterior).
pub(super) fn postures_pred() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var("SPIKE_POSTURAS_PRED").map_or(true, |v| v != "0"))
}

/// `SPIKE_MUELLE_KF`: multiplica la rigidez de las bisagras de CARA en el rescate con muelle (M).
pub(super) fn spring_kf() -> f64 {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_MUELLE_KF")).unwrap_or(1.0)
}

/// `SPIKE_MARCHA_KF`: multiplica la rigidez de las bisagras de CARA en `Params::staged()` (la marcha
/// normal, el afinado, el acercamiento y, encima de sus propios multiplicadores, P y M).
pub(super) fn march_kf() -> f64 {
    static V: OnceLock<Option<f64>> = OnceLock::new();
    V.get_or_init(|| opt_num("SPIKE_MARCHA_KF")).unwrap_or(1.0)
}
