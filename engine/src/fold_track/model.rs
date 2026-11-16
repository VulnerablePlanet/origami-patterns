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
    /// Contacto UNILATERAL con lado conocido: cada restricción `r = Σ c·n·x + c0 ≥ 0` penaliza
    /// `k·r²/2` solo si se viola (con la rigidez `k`).
    pub contact: Option<(Vec<Contact>, f64)>,
}

/// Una restricción de contacto unilateral lineal: `r(x) = Σ coef·(n·x[nodo]) + c0 ≥ 0`.
#[derive(Clone, Debug)]
pub(crate) struct Contact {
    pub terms: Vec<(usize, f64)>,
    pub n: V3,
    pub c0: f64,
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
        Model { mesh, p, area, anchor: None, pin: None, plane: None, contact: None }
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
            HKind::Crease(_) => h.theta_lo + t * (h.theta_fig - h.theta_lo),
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
        if let Some((cs, k)) = &self.contact {
            for c in cs {
                let r: f64 = c.terms.iter().map(|&(l, w)| w * c.n.dot(&x[l])).sum::<f64>() + c.c0;
                if r >= 0.0 {
                    continue;
                }
                e += 0.5 * k * r * r;
                for &(l, w) in &c.terms {
                    g[l] += c.n * (k * r * w);
                    if let Some((s, _)) = sky.as_mut() {
                        s.add(l, l, &(c.n * c.n.transpose() * (k * w * w)));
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
