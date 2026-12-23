//! Modelo de energía CUASIESTÁTICO (estilo Origami Simulator) y su relajación reanudable.
//!
//! E(x; t) = Σ barras k_b/L·(l − L_r(t))² / 2
//!         + Σ triángulos k_a/A_r(t)·(A − A_r(t))² / 2
//!         + Σ bisagras k·le·(θ − θ*(t))² / 2
//!
//! con `θ*(t) = t·θ_fig` en TODOS los pliegues a la vez; las bisagras de cara y los largos y
//! áreas de reposo van del papel (t = 0) a la figura (t = 1) con `t⁴`, de modo que t = 1 es
//! exactamente la figura con energía 0. Las constantes son las mismas para todos los patrones.
//!
//! La relajación es Gauss-Newton con amortiguamiento de Marquardt pequeño y búsqueda lineal
//! de Armijo. [`Relax`] la parte en PASOS atómicos (una iteración = una factorización): el
//! presupuesto de trabajo y la cancelación del job se aplican entre pasos.

use super::math::{dihedral, unwrap, Skyline, V3};
use super::mesh::{HKind, Hinge, SimMesh};
use nalgebra::{Matrix3, Point2};
use std::sync::Arc;

/// Constantes del modelo y de la marcha (medidas en el spike `barra-hasta-el-final`).
#[derive(Clone, Debug)]
pub(crate) struct Params {
    /// Rigidez de barra.
    pub kb: f64,
    /// Rigidez de las bisagras de pliegue.
    pub kc: f64,
    /// Rigidez de las bisagras de cara.
    pub kf: f64,
    /// Rigidez de área (membrana).
    pub ka: f64,
    /// Potencia del calendario de largos de reposo y bisagras de cara.
    pub power: f64,
    /// Paso inicial y mínimo de `t`.
    pub dt0: f64,
    pub dtmin: f64,
    /// Desplazamiento máximo admitido entre fotogramas (unidades de D).
    pub dmax: f64,
    /// Iteraciones por relajación y tolerancia del gradiente.
    pub iters: usize,
    pub gtol: f64,
    /// Paso máximo de un nodo por iteración (unidades de D).
    pub stepcap: f64,
    /// Amortiguamiento inicial de Marquardt.
    pub mu: f64,
    /// Largo mínimo con que se calcula la rigidez `kb/L` de una barra (en la pista de una etapa
    /// 1e-6; en los tramos por etapas 1e-3: las astillas no dominan el Hessiano).
    pub lfloor: f64,
    /// Los triángulos de área de papel menor que esto no llevan membrana (0 = todos la llevan).
    pub area_floor: f64,
}

impl Params {
    /// Constantes de un TRAMO por etapas (medidas en el spike `plegado-por-etapas`): gradiente
    /// admitido 1e-6 (da el mismo empalme que 1e-7, ≤ 0,008 %·D, con 2,5x menos pasos), barras
    /// con rigidez fijada a partir de 1e-3·D y sin membrana en las agujas de área < 1e-7.
    pub fn staged() -> Params {
        Params { gtol: 1e-6, lfloor: 1e-3, area_floor: 1e-7, ..Params::default() }
    }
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
            iters: 40,
            gtol: 1e-9,
            stepcap: 0.01,
            mu: 1e-8,
            lfloor: 1e-6,
            area_floor: 0.0,
        }
    }
}

pub(crate) fn cross2(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

pub(crate) struct Model {
    pub mesh: Arc<SimMesh>,
    pub p: Params,
    /// Área en el papel, en la figura y en el estado menos plegado por triángulo.
    area: Vec<(f64, f64, f64)>,
    /// Muelle de cada nodo hacia una posición conocida, `k·|x − a|²/2` (solo en el ACERCAMIENTO
    /// al hito de un tramo por etapas; `None` en la marcha).
    pub anchor: Option<(Vec<V3>, f64)>,
    /// Lo QUIETO de un tramo por etapas atado a su trayectoria entre los dos hitos (solo en los
    /// pliegues simples; ver [`super::stage::quiet_pin`]).
    pub pin: Option<super::stage::Pin>,
    /// Nodos atados solo en una DIRECCIÓN: `k·(n·(x − g))²/2` con `(g, n)` por nodo (`n = 0` no
    /// ata). Así un nodo puede deslizar dentro del plano de su capa pero no salir de él (la franja
    /// de un pliegue simple generado, [`super::stage::Band`]).
    pub plane: Option<(Vec<(V3, V3)>, f64)>,
    pub sched: Option<Vec<[f64; 2]>>,
    pub contact: Option<std::cell::RefCell<Sides>>,
}

pub(crate) struct Eval {
    pub e: f64,
    pub g: Vec<V3>,
    /// Ángulo de cada bisagra, desenrollado respecto del de entrada.
    pub th: Vec<f64>,
}

impl Model {
    pub fn new(mesh: Arc<SimMesh>, p: Params) -> Self {
        let area = mesh
            .tris
            .iter()
            .map(|t| {
                let ap = 0.5 * cross2(mesh.paper[t[0]], mesh.paper[t[1]], mesh.paper[t[2]]).abs();
                let af = 0.5
                    * (mesh.fig[t[1]] - mesh.fig[t[0]])
                        .cross(&(mesh.fig[t[2]] - mesh.fig[t[0]]))
                        .norm();
                let al = match &mesh.lo {
                    Some(lo) => 0.5 * (lo[t[1]] - lo[t[0]]).cross(&(lo[t[2]] - lo[t[0]])).norm(),
                    None => ap,
                };
                (ap, af, al)
            })
            .collect();
        Model { mesh, p, area, anchor: None, pin: None, plane: None, sched: None, contact: None }
    }

    /// Peso `s⁴` del calendario de los largos de reposo (y de la trayectoria de lo atado).
    pub fn schedule(&self, t: f64) -> f64 {
        t.clamp(0.0, 1.0).powf(self.p.power)
    }

    /// Adyacencia por nodo del problema (aristas y alas opuestas de cada bisagra).
    pub fn adjacency(&self) -> Vec<Vec<usize>> {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); self.mesh.paper.len()];
        let mut link = |u: usize, v: usize| {
            if u != v && !adj[u].contains(&v) {
                adj[u].push(v);
                adj[v].push(u);
            }
        };
        for e in &self.mesh.edges {
            link(e.a, e.b);
        }
        for h in &self.mesh.hinges {
            link(h.c, h.d);
        }
        adj
    }

    fn rest(&self, t: f64, ll: f64, lf: f64) -> f64 {
        ll + t.max(0.0).powf(self.p.power) * (lf - ll)
    }

    pub fn target(&self, h: &Hinge, t: f64) -> f64 {
        match h.kind {
            HKind::Crease(c) => {
                let t = match &self.sched {
                    Some(w) => ((t - w[c][0]) / (w[c][1] - w[c][0])).clamp(0.0, 1.0),
                    None => t,
                };
                h.theta_lo + t * (h.theta_fig - h.theta_lo)
            }
            HKind::Flat => h.theta_lo + t.max(0.0).powf(self.p.power) * (h.theta_fig - h.theta_lo),
        }
    }

    fn kh(&self, h: &Hinge) -> f64 {
        match h.kind {
            HKind::Crease(_) => self.p.kc * h.le,
            HKind::Flat => self.p.kf * h.le,
        }
    }

    /// Energía y gradiente en `x` con objetivo `t`; si `sky` está, también el Hessiano de
    /// Gauss-Newton con Marquardt `mu`.
    pub fn eval(
        &self,
        x: &[V3],
        cur: &[f64],
        t: f64,
        mut sky: Option<(&mut Skyline, f64)>,
    ) -> Eval {
        let mesh = &*self.mesh;
        let mut e = 0.0;
        let mut g = vec![V3::zeros(); x.len()];
        if let Some((s, _)) = sky.as_mut() {
            s.zero();
        }
        for ed in &mesh.edges {
            let (a, b) = (ed.a, ed.b);
            let lr = self.rest(t, ed.ll, ed.lf);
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
            if let Some((s, _)) = sky.as_mut() {
                let nnt = n * n.transpose();
                let geo = (k * (l - lr) / l).max(0.0);
                let m = nnt * k + (Matrix3::identity() - nnt) * geo;
                s.add(a, a, &m);
                s.add(b, b, &m);
                s.add(b, a, &(-m));
            }
        }
        if self.p.ka > 0.0 {
            // membrana: área de cada triángulo (impide el colapso de triángulos alargados)
            for (ti, tr) in mesh.tris.iter().enumerate() {
                let (ap, af, al) = self.area[ti];
                // las agujas de área casi nula no llevan membrana (la rigidez ka/A explota); sus
                // aristas siguen con barras
                if ap < self.p.area_floor {
                    continue;
                }
                let a0 = al + t.max(0.0).powf(self.p.power) * (af - al);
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
                let ga = [
                    n.cross(&(xk - xj)) * 0.5,
                    n.cross(&(xi - xk)) * 0.5,
                    n.cross(&(xj - xi)) * 0.5,
                ];
                let f = k * (a - a0);
                for q in 0..3 {
                    g[tr[q]] += ga[q] * f;
                }
                if let Some((s, _)) = sky.as_mut() {
                    for p in 0..3 {
                        for q in 0..=p {
                            let m = ga[p] * ga[q].transpose() * k;
                            s.add(tr[p], tr[q], &m);
                        }
                    }
                }
            }
        }
        let mut th = cur.to_vec();
        for (hi, h) in mesh.hinges.iter().enumerate() {
            let Some((t0, gr)) = dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) else { continue };
            let tt = unwrap(t0, cur[hi]);
            th[hi] = tt;
            let w = self.kh(h) * h.wgt;
            if w == 0.0 {
                continue;
            }
            let r = tt - self.target(h, t);
            e += 0.5 * w * r * r;
            let ids = [h.c, h.d, h.a, h.b];
            for q in 0..4 {
                g[ids[q]] += gr[q] * (w * r);
            }
            if let Some((s, _)) = sky.as_mut() {
                for p in 0..4 {
                    for q in 0..=p {
                        let m = gr[p] * gr[q].transpose() * w;
                        s.add(ids[p], ids[q], &m);
                    }
                }
            }
        }
        if let Some((a, k)) = &self.anchor {
            for (i, (xi, ai)) in x.iter().zip(a).enumerate() {
                let d = xi - ai;
                e += 0.5 * k * d.norm_squared();
                g[i] += d * *k;
                if let Some((s, _)) = sky.as_mut() {
                    s.add(i, i, &(Matrix3::identity() * *k));
                }
            }
        }
        if let Some(pin) = &self.pin {
            let w = self.schedule(t);
            for (i, &k) in pin.k.iter().enumerate() {
                if k <= 0.0 {
                    continue;
                }
                let d = x[i] - pin.target(i, w);
                e += 0.5 * k * d.norm_squared();
                g[i] += d * k;
                if let Some((s, _)) = sky.as_mut() {
                    s.add(i, i, &(Matrix3::identity() * k));
                }
            }
        }
        if let Some((plane, k)) = &self.plane {
            for (i, (g0, n)) in plane.iter().enumerate() {
                if n.norm_squared() == 0.0 {
                    continue;
                }
                let r = n.dot(&(x[i] - g0));
                e += 0.5 * k * r * r;
                g[i] += n * (k * r);
                if let Some((s, _)) = sky.as_mut() {
                    s.add(i, i, &(n * n.transpose() * *k));
                }
            }
        }
        if let Some(c) = &self.contact {
            let c = c.borrow();
            for a in &c.act {
                let h: f64 = a.ids.iter().zip(&a.w).map(|(&i, w)| a.n.dot(&x[i]) * w).sum();
                let r = c.gap - h;
                if r <= 0.0 { continue; }
                e += 0.5 * c.k * r * r;
                let tot: f64 = a.w.iter().map(|w| w.abs()).sum();
                for (&i, w) in a.ids.iter().zip(&a.w) {
                    g[i] -= a.n * (w * c.k * r);
                    if let Some((s, _)) = sky.as_mut() {
                        s.add(i, i, &(a.n * a.n.transpose() * (c.k * w.abs() * tot)));
                    }
                }
            }
        }
        if let Some((s, mu)) = sky {
            s.add_marquardt(mu, 1e-9);
        }
        Eval { e, g, th }
    }
}

fn gmax_of(g: &[V3]) -> f64 {
    g.iter().map(|v| v.norm()).fold(0.0, f64::max)
}

/// Una relajación en curso: Gauss-Newton + Marquardt + Armijo, un paso por llamada.
pub(crate) struct Relax {
    pub x: Vec<V3>,
    pub cur: Vec<f64>,
    t: f64,
    ev: Eval,
    pub gmax: f64,
    it: usize,
    mu: f64,
    fails: usize,
    /// Cada iterado aceptado (el camino continuo de la relajación, para los saltos).
    pub path: Vec<Vec<V3>>,
}

impl Relax {
    /// Empieza en `x` (con los ángulos `cur`) con objetivo `t`.
    pub fn start(m: &Model, x: Vec<V3>, cur: Vec<f64>, t: f64) -> Relax {
        let ev = m.eval(&x, &cur, t, None);
        let gmax = gmax_of(&ev.g);
        Relax { x, cur, t, ev, gmax, it: 0, mu: m.p.mu, fails: 0, path: Vec::new() }
    }

    pub fn finished(&self, m: &Model) -> bool {
        !(self.it < m.p.iters && self.gmax > m.p.gtol && self.fails < 8)
    }

    /// Una pasada del bucle: refactoriza, resuelve y busca en línea. Costo acotado.
    pub fn step(&mut self, m: &Model, sky: &mut Skyline) {
        if self.finished(m) {
            return;
        }
        let (t, mu) = (self.t, self.mu);
        if let Some(c) = &m.contact {
            c.borrow_mut().refresh(&m.mesh, &self.x);
            self.ev = m.eval(&self.x, &self.cur, t, None);
        }
        let _ = m.eval(&self.x, &self.cur, t, Some((&mut *sky, mu)));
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
            let en = m.eval(&xn, &self.cur, t, None);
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
            // ni con el factor fresco baja: más amortiguamiento
            self.mu *= 10.0;
            self.fails += 1;
        }
    }
}

fn depths(mesh: &SimMesh, nc: usize) -> Vec<Option<f64>> {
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
                let z = (a.z * d1 + b.z * d2 + q.z * d0) / (d0 + d1 + d2);
                if z > p.z { up += 1 } else { down += 1 }
            }
        }
        let v = match std::env::var("T_CAL").as_deref() {
            Ok("arriba") => up as f64,
            Ok("abajo") => down as f64,
            _ => up.min(down) as f64,
        };
        sum[c].0 += h.le * v;
        sum[c].1 += h.le;
    }
    sum.into_iter().map(|(s, l)| (l > 0.0).then(|| s / l)).collect()
}

pub(crate) fn trial_windows(mesh: &SimMesh) -> Option<Vec<[f64; 2]>> {
    let kind = std::env::var("T_CAL").ok()?;
    let width: f64 = std::env::var("T_ANCHO").ok().and_then(|v| v.parse().ok()).unwrap_or(0.6);
    let nc = mesh.hinges.iter().filter_map(|h| match h.kind { HKind::Crease(c) => Some(c + 1), _ => None }).max()?;
    let key = depths(mesh, nc);
    let mut vals: Vec<f64> = key.iter().flatten().copied().collect();
    vals.sort_by(f64::total_cmp);
    let n = (vals.len().max(2) - 1) as f64;
    Some(key.iter().map(|k| {
        let r = k.map_or(0.0, |v| vals.partition_point(|&x| x < v) as f64 / n).clamp(0.0, 1.0);
        let r = if kind == "profinv" { r } else { 1.0 - r };
        let a = r * (1.0 - width);
        [a, a + width]
    }).collect())
}

/// PRUEBA: cada muestra del papel recuerda de que lado de cada triangulo esta.
pub(crate) struct Sides {
    pub k: f64,
    pub gap: f64,
    samples: Vec<(usize, usize, f64)>,
    side: Vec<i8>,
    pub act: Vec<Act>,
}
pub(crate) struct Act { ids: [usize; 5], w: [f64; 5], n: V3 }

impl Sides {
    pub fn new(mesh: &SimMesh, k: f64, gap: f64, step: f64) -> Sides {
        let mut samples: Vec<(usize, usize, f64)> = (0..mesh.paper.len()).map(|i| (i, i, 0.0)).collect();
        for e in &mesh.edges {
            let n = (e.lp / step).ceil() as usize;
            samples.extend((1..n).map(|j| (e.a, e.b, j as f64 / n as f64)));
        }
        let side = vec![0; samples.len() * mesh.tris.len()];
        Sides { k, gap, samples, side, act: Vec::new() }
    }
    pub fn refresh(&mut self, mesh: &SimMesh, x: &[V3]) {
        self.act.clear();
        let ps: Vec<V3> = self.samples.iter().map(|&(a, b, w)| x[a] * (1.0 - w) + x[b] * w).collect();
        for (ti, t) in mesh.tris.iter().enumerate() {
            let (o, u, v) = (x[t[0]], x[t[1]] - x[t[0]], x[t[2]] - x[t[0]]);
            let n = u.cross(&v);
            let nn = n.norm_squared();
            if nn < 1e-14 { continue; }
            let unit = n / nn.sqrt();
            for (si, &(a, b, w)) in self.samples.iter().enumerate() {
                if t.contains(&a) || t.contains(&b) { continue; }
                let d = ps[si] - o;
                let b1 = d.cross(&v).dot(&n) / nn;
                let b2 = u.cross(&d).dot(&n) / nn;
                let s = &mut self.side[si * mesh.tris.len() + ti];
                if b1 < 1e-6 || b2 < 1e-6 || b1 + b2 > 1.0 - 1e-6 { *s = 0; continue; }
                let h = unit.dot(&d);
                if *s == 0 { *s = if h >= 0.0 { 1 } else { -1 }; }
                let sg = f64::from(*s);
                if sg * h < 2.0 * self.gap + 0.01 {
                    self.act.push(Act {
                        ids: [a, b, t[0], t[1], t[2]],
                        w: [1.0 - w, w, -(1.0 - b1 - b2), -b1, -b2],
                        n: unit * sg,
                    });
                }
            }
        }
    }
}
