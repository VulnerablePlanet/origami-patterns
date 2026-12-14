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
