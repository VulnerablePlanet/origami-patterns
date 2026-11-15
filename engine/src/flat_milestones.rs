//! Hitos de plegado: la cadena de ESTADOS PLANOS certificados que va del papel a la figura
//! (cambio `estado-plano-con-capas`, lote «motor por etapas»).
//!
//! Un patrón complejo (la grulla) no se despliega de golpe: el movimiento cuasiestático se
//! bloquea en un mínimo local. Se parte entonces en TRAMOS entre estados planos intermedios
//! (los hitos): cada hito es el mismo patrón, con las mismas caras, plegado plano con OTRA
//! asignación de pliegues, y tiene su propia figura certificada (0 pares Möller).
//!
//! # Cómo se encadenan (medido en el spike `plegado-por-etapas`)
//!
//! Desde la figura y hacia atrás. Regla genérica, sin conocimiento de ningún patrón: un GRUPO de
//! caras `X` (una componente conexa que queda a un lado de una recta del estado plano) se
//! REFLEJA sobre esa recta:
//!
//! * los pliegues de la recta pasan a no plegados;
//! * los pliegues internos de `X` conservan su M/V (pliegue SIMPLE: `X` gira rígido) o se
//!   voltean (pliegue INVERTIDO); lo decide Maekawa y, como juez, el resolvedor de capas;
//! * el orden de capas de lo que no se mueve se impone igual al del hito vecino.
//!
//! Política: deshacer primero el grupo MENOR (por área) que dé un estado certificado; los empates
//! (grupos simétricos) se deciden por la posición de sus caras en el papel, nunca por un índice,
//! para que la cadena no dependa de la numeración del patrón. Cuando ya
//! no queda ningún grupo, lo que queda plegado es un COLAPSO que se despliega al papel de una
//! vez (en la grulla, la base pájaro).
//!
//! # Trabajo acotado y cancelación
//!
//! [`MilestoneJob::step`] avanza una cantidad de UNIDADES de trabajo y la unidad atómica es UNA
//! realización de un hito candidato ([`REALIZE_UNITS`]). El resultado es determinista y no
//! depende del troceo.

use crate::cp::{CreaseAssignment, CreasePattern};
use crate::flat_diagnosis::flat_frame;
use crate::flat_figure::{
    build_flat_figure, certify_figure, FinalFigure, FinalFigureJob, FinalFigureOutcome,
    FinalFigureParams, FinalStatus, FlatFigure,
};
use crate::flat_layers::job::LayerParams;
use crate::flat_layers::math::{pair_key, unpair_key};
use crate::flat_layers::state::LayerState;
use crate::flat_layers::variables::variables_of;
use crate::flat_layers::{build_overlay, FlatInput};
use nalgebra::Point2;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Unidades de trabajo (las de `fold_track`: 1 ≈ 0,4 ms) por realización de un hito candidato.
/// Medido en la grulla: 4–18 ms por hito, es decir 10–45 unidades; se declara 20.
pub const REALIZE_UNITS: u64 = 20;
/// Tope de asignaciones (que pasan Maekawa) probadas por cada grupo candidato.
pub const MAX_TRIES_PER_CANDIDATE: usize = 256;
/// Tope de hitos de una cadena (corta ciclos patológicos).
pub const MAX_MILESTONES: usize = 200;
/// Con más pliegues internos que esto solo se prueba «ninguno» y «todos» volteados.
const MAX_FLIP_BITS: usize = 20;

/// Isometría afín del papel al plano plegado: `x' = m·x + t`.
#[derive(Clone, Copy, Debug, PartialEq)]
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
        let m = [[self.m[1][1] / d, -self.m[0][1] / d], [-self.m[1][0] / d, self.m[0][0] / d]];
        let t = [
            -(m[0][0] * self.t[0] + m[0][1] * self.t[1]),
            -(m[1][0] * self.t[0] + m[1][1] * self.t[1]),
        ];
        Aff { m, t }
    }

    /// `self ∘ b`: primero `b`, luego `self`.
    pub fn compose(&self, b: &Aff) -> Aff {
        let a = self;
        let m = [
            [
                a.m[0][0] * b.m[0][0] + a.m[0][1] * b.m[1][0],
                a.m[0][0] * b.m[0][1] + a.m[0][1] * b.m[1][1],
            ],
            [
                a.m[1][0] * b.m[0][0] + a.m[1][1] * b.m[1][0],
                a.m[1][0] * b.m[0][1] + a.m[1][1] * b.m[1][1],
            ],
        ];
        let p = a.apply(Point2::new(b.t[0], b.t[1]));
        Aff { m, t: [p.x, p.y] }
    }
}

/// Un estado plano: isometría de cada cara y orden por pares de las caras que se solapan.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatState {
    /// Papel → plano plegado, por cara.
    pub maps: Vec<Aff>,
    /// `pair_key(lo, hi)` → `true` si `lo` está encima de `hi`.
    pub order: BTreeMap<u64, bool>,
}

/// Qué operación separa un hito del siguiente (más plegado).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OperationKind {
    /// Un grupo de caras gira rígido alrededor de una recta: sus pliegues internos no cambian.
    Simple,
    /// El grupo se refleja con su orden interno: algunos de sus pliegues cambian de M a V.
    Inverted,
    /// Lo que no se pudo descomponer más: se despliega al papel de una vez.
    Collapse,
}

/// La operación que lleva de un hito al SIGUIENTE (más plegado). Todos los índices son del patrón
/// CONVEXIFICADO sobre el que se hizo la figura.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    pub kind: OperationKind,
    /// Pliegue representante de la recta (el menor de los plegados que la forman). Para el
    /// colapso, el menor de los que quedan plegados.
    pub crease: usize,
    /// Pliegues que se despliegan (la recta; en el colapso, todos los que quedan plegados).
    pub creases: Vec<usize>,
    /// Caras del grupo `X` que se mueve (vacío en el colapso).
    pub faces: Vec<usize>,
    /// Pliegues internos de `X` que cambian de M a V.
    pub flipped: Vec<usize>,
    /// Recta en el plano plegado del hito MÁS plegado: `n·p = o`, `n` unitaria.
    pub n: [f64; 2],
    pub o: f64,
}

/// Un estado plano certificado con su figura.
#[derive(Clone, Debug)]
pub struct Milestone {
    /// Asignación de pliegues de este hito (índices del patrón convexificado).
    pub assignment: Vec<CreaseAssignment>,
    pub state: FlatState,
    /// La figura certificada (0 pares Möller).
    pub figure: FlatFigure,
    /// Operación que lleva de este hito al siguiente (más plegado); `None` en el último.
    pub op: Option<Operation>,
    /// Pares del orden de capas que el resolvedor eligió distinto del esperado, y si se pudo
    /// imponer el esperado.
    pub order_disagree: usize,
    pub order_imposed: bool,
}

impl Milestone {
    /// Pliegues plegados en este hito.
    pub fn folded(&self) -> Vec<usize> {
        self.assignment.iter().enumerate().filter(|(_, a)| a.is_fold()).map(|(i, _)| i).collect()
    }
}

/// Cómo terminó la cadena.
#[derive(Clone, Debug, PartialEq)]
pub enum ChainEnd {
    /// Todos los pliegues se deshicieron grupo a grupo: el primer hito es el papel.
    Paper,
    /// Quedó un colapso que se despliega al papel de una vez; `folded` son sus pliegues.
    Collapse { folded: Vec<usize> },
    /// No se pudo seguir: el primer hito es el MÁS desplegado que se alcanzó y `folded` sus
    /// pliegues, los que quedan sin explicar.
    Stopped { folded: Vec<usize>, reason: StopReason },
}

/// Por qué se paró una cadena.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// Se agotó el presupuesto de trabajo.
    Budget,
    /// El papel plano no se pudo realizar (el motivo del resolvedor).
    FlatPaper(String),
    /// Demasiados hitos.
    TooLong,
}

/// La cadena: hitos ORDENADOS del más desplegado (papel, o el más desplegado que se alcanzó) a
/// la figura.
#[derive(Clone, Debug)]
pub struct MilestoneChain {
    pub milestones: Vec<Milestone>,
    pub end: ChainEnd,
    /// Realizaciones intentadas y unidades gastadas.
    pub realizations: u64,
    pub units: u64,
}

/// Contexto del patrón: lo que no cambia de un hito a otro.
#[allow(dead_code)]
pub(crate) struct Ctx {
    pub cp: CreasePattern,
    pub crease_faces: Vec<Vec<usize>>,
    pub face_creases: Vec<Vec<usize>>,
    pub d: f64,
    pub tol: f64,
    pub thickness: f64,
    pub rel_tolerance: f64,
    /// Posición en el papel de cada cara (centroide de sus vértices) y de cada pliegue (sus
    /// extremos, ordenados), a la precisión de los puntos (`1e-9·D`): claves de desempate que no
    /// dependen de la numeración.
    pub face_key: Vec<(i64, i64)>,
    pub crease_key: Vec<((i64, i64), (i64, i64))>,
}

fn topology(cp: &CreasePattern) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let mut by_pair: BTreeMap<(usize, usize), usize> = BTreeMap::new();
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
    (crease_faces, face_creases)
}

pub(crate) fn face_area(cp: &CreasePattern, f: usize) -> f64 {
    let vs = &cp.faces[f].vertices;
    let mut a = 0.0;
    for k in 0..vs.len() {
        let p = cp.vertices[vs[k]].position;
        let q = cp.vertices[vs[(k + 1) % vs.len()]].position;
        a += p.x * q.y - q.x * p.y;
    }
    0.5 * a.abs()
}

/// Copia del patrón con la asignación (y el ángulo objetivo) de un hito.
pub(crate) fn cp_with(cp: &CreasePattern, asg: &[CreaseAssignment]) -> CreasePattern {
    let mut out = cp.clone();
    for (c, a) in out.creases.iter_mut().zip(asg) {
        c.assignment = *a;
        c.target_fold_angle = match a {
            CreaseAssignment::Mountain => -std::f64::consts::PI,
            CreaseAssignment::Valley => std::f64::consts::PI,
            _ => 0.0,
        };
    }
    out
}

/// La asignación del papel plano: lo plegable pasa a no plegado; bordes y cortes se conservan.
pub fn flat_assignment(asg: &[CreaseAssignment]) -> Vec<CreaseAssignment> {
    asg.iter()
        .map(|a| match a {
            CreaseAssignment::Border | CreaseAssignment::Cut => *a,
            _ => CreaseAssignment::Flat,
        })
        .collect()
}

impl Ctx {
    pub(crate) fn new(cp: &CreasePattern, thickness: f64, rel_tolerance: f64) -> Ctx {
        let (crease_faces, face_creases) = topology(cp);
        let d = crate::fold_track::paper_diagonal_of(cp);
        let q = 1e-9 * d;
        let key = |p: Point2<f64>| ((p.x / q).round() as i64, (p.y / q).round() as i64);
        let face_key = cp
            .faces
            .iter()
            .map(|f| {
                let n = f.vertices.len().max(1) as f64;
                let s = f.vertices.iter().fold(Point2::new(0.0, 0.0), |s, &v| {
                    Point2::new(s.x + cp.vertices[v].position.x, s.y + cp.vertices[v].position.y)
                });
                key(Point2::new(s.x / n, s.y / n))
            })
            .collect();
        let crease_key = cp
            .creases
            .iter()
            .map(|c| {
                let (a, b) = (key(cp.vertices[c.v0].position), key(cp.vertices[c.v1].position));
                (a.min(b), a.max(b))
            })
            .collect();
        Ctx {
            cp: cp.clone(),
            crease_faces,
            face_creases,
            d,
            tol: 1e-7 * d,
            thickness,
            rel_tolerance,
            face_key,
            crease_key,
        }
    }

    /// Isometrías de las caras para la asignación `asg` (el desarrollo plano).
    fn maps_of(&self, cp: &CreasePattern) -> Result<Vec<Aff>, String> {
        let frame =
            flat_frame(cp, self.rel_tolerance).map_err(|_| "sin marco plano".to_string())?;
        Ok((0..cp.faces.len())
            .map(|f| {
                let o = frame.map_point(f, Point2::new(0.0, 0.0));
                let ex = frame.map_point(f, Point2::new(1.0, 0.0)) - o;
                let ey = frame.map_point(f, Point2::new(0.0, 1.0)) - o;
                Aff { m: [[ex.x, ey.x], [ex.y, ey.y]], t: [o.x, o.y] }
            })
            .collect())
    }

    pub(crate) fn positions(&self, st: &FlatState) -> Vec<Point2<f64>> {
        let mut pos = vec![Point2::new(f64::NAN, f64::NAN); self.cp.vertices.len()];
        for (f, face) in self.cp.faces.iter().enumerate() {
            for &v in &face.vertices {
                if pos[v].x.is_nan() {
                    pos[v] = st.maps[f].apply(self.cp.vertices[v].position);
                }
            }
        }
        for (v, p) in pos.iter_mut().enumerate() {
            if p.x.is_nan() {
                *p = self.cp.vertices[v].position;
            }
        }
        pos
    }

    fn is_folded(&self, st: &FlatState, c: usize) -> bool {
        let fs = &self.crease_faces[c];
        fs.len() == 2 && st.maps[fs[0]].det() * st.maps[fs[1]].det() < 0.0
    }

    fn folded_creases(&self, st: &FlatState) -> Vec<usize> {
        (0..self.cp.creases.len()).filter(|&c| self.is_folded(st, c)).collect()
    }

    fn flat_input(&self, st: &FlatState) -> FlatInput {
        FlatInput {
            positions: self.positions(st).iter().map(|p| [p.x, p.y]).collect(),
            edges: self.cp.creases.iter().map(|c| [c.v0, c.v1]).collect(),
            faces: self.cp.faces.iter().map(|f| f.vertices.clone()).collect(),
        }
    }

    /// Overlay + capas (del orden guardado) + figura certificada. `Err` si el orden guardado no
    /// cubre un par que se solapa, no es un orden total por celda o la figura no se certifica.
    fn realize_order(&self, st: &FlatState) -> Result<FlatFigure, String> {
        let input = self.flat_input(st);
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
        let state =
            LayerState::from_assignment(&graph, &bf, &asg).map_err(|e| format!("estado {e:?}"))?;
        let figure = build_flat_figure(&input, &graph, &state, self.thickness)
            .map_err(|e| format!("figura {e:?}"))?;
        certify_figure(&figure, &state).map_err(|e| format!("{e:?}"))?;
        Ok(figure)
    }

    /// Realiza un hito: capas con el resolvedor, figura y certificado, con el grosor de la
    /// figura final. `expected`: orden preferido de algunos pares (clave → «lo encima») en el
    /// marco del hito vecino, cuyos mapas son `frame_of`.
    ///
    /// El orden esperado es FÍSICO: si en el marco de este hito una cara del par sale volteada
    /// respecto del vecino (el marco plano ancla una cara del grupo que se deshace y lo quieto
    /// aparece girado π), «encima» y «debajo» se intercambian. MEDIDO en el spike
    /// `traspaso-por-etapas`: sin esto, en un estrechado de la grulla 144 pares que no se mueven
    /// cambiaban de orden físico y la interpolación entre los dos hitos ya cruzaba capas.
    pub(crate) fn realize_milestone(
        &self,
        asg: Vec<CreaseAssignment>,
        expected: Option<&BTreeMap<u64, bool>>,
        frame_of: Option<&[Aff]>,
    ) -> Result<Milestone, String> {
        let cp = cp_with(&self.cp, &asg);
        let params = FinalFigureParams {
            thickness: Some(self.thickness),
            layers: LayerParams { rel_tolerance: self.rel_tolerance, ..LayerParams::default() },
        };
        let mut job = FinalFigureJob::new(&cp, params);
        while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
        let conv = job.convex_input().ok_or("sin convexificar")?;
        if conv.faces.len() != self.cp.faces.len() || conv.creases.len() != self.cp.creases.len() {
            return Err("la convexificación cambió las caras".into());
        }
        let fin = match job.into_outcome() {
            Some(FinalFigureOutcome::Figure(f)) => *f,
            Some(o) => {
                let s = format!("{o:?}");
                return Err(format!("sin figura: {}", &s[..s.len().min(200)]));
            }
            None => return Err("sin resultado".into()),
        };
        let maps = self.maps_of(&cp)?;
        let order: BTreeMap<u64, bool> =
            fin.state.edges().into_iter().map(|(a, b)| (pair_key(a, b), a < b)).collect();
        let mut st = FlatState { maps, order };
        let mut fig = fin.figure;
        let (mut disagree, mut imposed) = (0, false);
        if let Some(exp) = expected {
            let mut merged = st.order.clone();
            for (k, v) in &st.order {
                if let Some(&e) = exp.get(k) {
                    let (a, _) = unpair_key(*k);
                    let a = a as usize;
                    let flipped = frame_of.is_some_and(|old| {
                        old.get(a).is_some_and(|m| st.maps[a].det() * m.det() < 0.0)
                    });
                    let e = e != flipped;
                    if e != *v {
                        disagree += 1;
                        merged.insert(*k, e);
                    }
                }
            }
            if disagree > 0 {
                let alt = FlatState { maps: st.maps.clone(), order: merged };
                if let Ok(f) = self.realize_order(&alt) {
                    st = alt;
                    fig = f;
                    imposed = true;
                }
            }
        }
        Ok(Milestone {
            assignment: asg,
            state: st,
            figure: fig,
            op: None,
            order_disagree: disagree,
            order_imposed: imposed,
        })
    }

    /// El hito de la figura ya certificada (sin volver a resolver las capas).
    pub(crate) fn figure_milestone(&self, fin: &FinalFigure) -> Result<Milestone, String> {
        let asg: Vec<CreaseAssignment> = self.cp.creases.iter().map(|c| c.assignment).collect();
        let maps = self.maps_of(&self.cp)?;
        let order: BTreeMap<u64, bool> =
            fin.state.edges().into_iter().map(|(a, b)| (pair_key(a, b), a < b)).collect();
        Ok(Milestone {
            assignment: asg,
            state: FlatState { maps, order },
            figure: fin.figure.clone(),
            op: None,
            order_disagree: 0,
            order_imposed: false,
        })
    }
}

/// Rectas de los pliegues plegados: (normal, offset, pliegues).
type Line = ([f64; 2], f64, Vec<usize>);

impl Ctx {
    fn lines(&self, st: &FlatState, pos: &[Point2<f64>]) -> Vec<Line> {
        let mut out: Vec<Line> = Vec::new();
        for c in self.folded_creases(st) {
            let cr = &self.cp.creases[c];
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
}

/// Componentes de caras respecto de la recta del estado que contiene el pliegue `c0`.
pub(crate) struct LineComps {
    pub n: [f64; 2],
    pub o: f64,
    /// Pliegues de la recta.
    pub hs: Vec<usize>,
    /// Componente de cada cara (raíz de la unión).
    pub comp: Vec<usize>,
    /// Lado de cada componente: +1, −1 o 0 (a caballo).
    pub side: BTreeMap<usize, i8>,
}

fn find(p: &mut [usize], x: usize) -> usize {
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
    pub(crate) fn line_comps(&self, st: &FlatState, c0: usize) -> Option<LineComps> {
        let pos = self.positions(st);
        let (n, o, hs) = self.lines(st, &pos).into_iter().find(|l| l.2.contains(&c0))?;
        let nf = self.cp.faces.len();
        let mut par: Vec<usize> = (0..nf).collect();
        for (c, fs) in self.crease_faces.iter().enumerate() {
            if fs.len() == 2 && !hs.contains(&c) {
                let (a, b) = (find(&mut par, fs[0]), find(&mut par, fs[1]));
                par[a] = b;
            }
        }
        let comp: Vec<usize> = (0..nf).map(|f| find(&mut par, f)).collect();
        let mut ext: BTreeMap<usize, (f64, f64)> = BTreeMap::new();
        for (f, &cf) in comp.iter().enumerate() {
            let e = ext.entry(cf).or_insert((f64::MAX, f64::MIN));
            for &v in &self.cp.faces[f].vertices {
                let s = n[0] * pos[v].x + n[1] * pos[v].y - o;
                e.0 = e.0.min(s);
                e.1 = e.1.max(s);
            }
        }
        let tol = 10.0 * self.tol;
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

    /// Deshace por reflexión: `X` = la componente a un lado de la recta del pliegue `c0` que
    /// contiene la cara `face` (o la de menor área si no se da). Devuelve la asignación nueva, la
    /// operación (sin `flipped`) y el orden esperado de los pares resto-resto.
    #[allow(clippy::type_complexity)]
    pub(crate) fn undo_reflect(
        &self,
        h: &Milestone,
        c0: usize,
        face: Option<usize>,
    ) -> Result<(Vec<CreaseAssignment>, Vec<bool>, BTreeMap<u64, bool>, LineComps), String> {
        let lc = self.line_comps(&h.state, c0).ok_or(format!("el pliegue {c0} no está plegado"))?;
        let nf = self.cp.faces.len();
        let pick = match face {
            Some(f) => lc.comp[f],
            None => {
                let mut best: Option<(f64, usize)> = None;
                for (&c, &s) in &lc.side {
                    if s == 0 {
                        continue;
                    }
                    let a: f64 =
                        (0..nf).filter(|&f| lc.comp[f] == c).map(|f| face_area(&self.cp, f)).sum();
                    if best.is_none_or(|b| a < b.0) {
                        best = Some((a, c));
                    }
                }
                best.ok_or(format!("la recta de {c0} no tiene componente a un lado"))?.1
            }
        };
        if lc.side.get(&pick).copied().unwrap_or(0) == 0 {
            return Err(format!("la componente elegida en la recta de {c0} está a caballo"));
        }
        let x: Vec<bool> = (0..nf).map(|f| lc.comp[f] == pick).collect();
        if x.iter().all(|&b| b) {
            return Err("X es todo el papel".into());
        }
        let mut asg = h.assignment.clone();
        for (c, fs) in self.crease_faces.iter().enumerate() {
            if fs.len() != 2 {
                continue;
            }
            if x[fs[0]] != x[fs[1]] {
                if !asg[c].is_fold() || !lc.hs.contains(&c) {
                    return Err(format!("el borde de X tiene el pliegue {c} fuera de la recta"));
                }
                asg[c] = CreaseAssignment::Flat;
            }
        }
        let mut exp = BTreeMap::new();
        for (k, v) in &h.state.order {
            let (a, b) = unpair_key(*k);
            if !x[a as usize] && !x[b as usize] {
                exp.insert(*k, *v);
            }
        }
        Ok((asg, x, exp, lc))
    }

    /// Vértices tocados por los pliegues dados, con la cuenta M−V y si son de borde.
    fn maekawa_ok(&self, asg: &[CreaseAssignment], touched: &[usize]) -> bool {
        let mut diff: BTreeMap<usize, i32> = BTreeMap::new();
        let mut count: BTreeMap<usize, i32> = BTreeMap::new();
        let mut border: BTreeSet<usize> = BTreeSet::new();
        for &v in touched {
            diff.insert(v, 0);
            count.insert(v, 0);
        }
        for cr in self.cp.creases.iter().enumerate() {
            let (c, cr) = cr;
            for p in [cr.v0, cr.v1] {
                if !diff.contains_key(&p) {
                    continue;
                }
                match asg[c] {
                    CreaseAssignment::Mountain => {
                        *diff.get_mut(&p).unwrap() += 1;
                        *count.get_mut(&p).unwrap() += 1;
                    }
                    CreaseAssignment::Valley => {
                        *diff.get_mut(&p).unwrap() -= 1;
                        *count.get_mut(&p).unwrap() += 1;
                    }
                    CreaseAssignment::Border | CreaseAssignment::Cut => {
                        border.insert(p);
                    }
                    _ => {}
                }
            }
        }
        touched.iter().all(|p| border.contains(p) || count[p] == 0 || diff[p].abs() == 2)
    }
}

/// Máscaras de volteo de `k` pliegues en el orden de prueba: ninguno, todos, y luego por número
/// de volteos (menos primero, y de todos hacia abajo). Con `k` > [`MAX_FLIP_BITS`], solo ninguno
/// y todos.
struct MaskIter {
    k: usize,
    big: bool,
    // (w, clase dentro de w, máscara actual)
    w: usize,
    class: u8,
    cur: Option<u64>,
    big_i: u8,
}

impl MaskIter {
    fn new(k: usize) -> MaskIter {
        MaskIter { k, big: k > MAX_FLIP_BITS, w: 0, class: 0, cur: None, big_i: 0 }
    }

    fn first_of(ones: usize) -> u64 {
        if ones == 0 {
            0
        } else {
            (1u64 << ones) - 1
        }
    }

    fn next_gosper(&self, m: u64, ones: usize) -> Option<u64> {
        if ones == 0 {
            return None;
        }
        let c = m & m.wrapping_neg();
        let r = m + c;
        let n = (((r ^ m) >> 2) / c) | r;
        if n >> self.k != 0 {
            None
        } else {
            Some(n)
        }
    }
}

impl Iterator for MaskIter {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.big {
            self.big_i += 1;
            return match self.big_i {
                1 => Some(0),
                2 => Some(1),
                _ => None,
            };
        }
        loop {
            if self.w > self.k / 2 {
                return None;
            }
            let ones = if self.class == 0 { self.w } else { self.k - self.w };
            if self.class == 1 && self.k - self.w == self.w {
                self.class = 0;
                self.w += 1;
                self.cur = None;
                continue;
            }
            let m = match self.cur {
                None => Some(Self::first_of(ones)),
                Some(m) => self.next_gosper(m, ones),
            };
            match m {
                Some(m) => {
                    self.cur = Some(m);
                    return Some(m);
                }
                None => {
                    self.cur = None;
                    if self.class == 0 {
                        self.class = 1;
                    } else {
                        self.class = 0;
                        self.w += 1;
                    }
                }
            }
        }
    }
}

/// Búsqueda de qué pliegues internos de `X` voltear tras deshacer una recta.
struct UndoSearch {
    base: Vec<CreaseAssignment>,
    internal: Vec<usize>,
    touched: Vec<usize>,
    masks: MaskIter,
    exp: BTreeMap<u64, bool>,
    tries: usize,
    line: LineComps,
    x: Vec<bool>,
    /// Pliegue de la recta que se eligió como representante.
    crease: usize,
}

impl UndoSearch {
    /// La próxima asignación candidata que pasa Maekawa, con los pliegues que voltea.
    fn next_candidate(&mut self, ctx: &Ctx) -> Option<(Vec<CreaseAssignment>, Vec<usize>)> {
        for mk in self.masks.by_ref() {
            let mut a = self.base.clone();
            let mut flipped = Vec::new();
            let big = self.internal.len() > MAX_FLIP_BITS;
            for (i, &c) in self.internal.iter().enumerate() {
                let flip = if big { mk == 1 } else { (mk >> i) & 1 == 1 };
                if flip {
                    a[c] = match a[c] {
                        CreaseAssignment::Mountain => CreaseAssignment::Valley,
                        _ => CreaseAssignment::Mountain,
                    };
                    flipped.push(c);
                }
            }
            if !ctx.maekawa_ok(&a, &self.touched) {
                continue;
            }
            return Some((a, flipped));
        }
        None
    }
}

/// Candidato a deshacer: (área a la precisión de los puntos, posición en el papel de sus caras,
/// pliegue de la recta, una cara del grupo).
type Candidate = (i64, Vec<(i64, i64)>, usize, usize);

/// Estado del job.
enum Phase {
    /// Elegir candidatos para deshacer desde el último hito de la cadena.
    Candidates,
    /// Probando asignaciones de un candidato.
    Search(Box<UndoSearch>),
    /// Ya no quedan grupos: hacer el hito del papel.
    Paper,
    Finished,
}

/// Parámetros de [`MilestoneJob`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MilestoneParams {
    /// Tope de unidades de trabajo.
    pub work_cap: u64,
    pub max_tries: usize,
}

impl Default for MilestoneParams {
    fn default() -> Self {
        MilestoneParams { work_cap: 20_000, max_tries: MAX_TRIES_PER_CANDIDATE }
    }
}

/// Estado de [`MilestoneJob::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MilestoneStep {
    /// Quedan realizaciones; `milestones` hitos hechos hasta ahora.
    Running {
        units_done: u64,
        milestones: usize,
    },
    Done,
}

/// Generador de la cadena de hitos, reanudable y con presupuesto.
pub struct MilestoneJob {
    ctx: Ctx,
    params: MilestoneParams,
    /// Del más plegado (la figura) al más desplegado.
    chain: Vec<Milestone>,
    /// Candidatos pendientes del último hito, ordenados.
    cands: Vec<Candidate>,
    cursor: usize,
    phase: Phase,
    units: u64,
    realizations: u64,
    outcome: Option<MilestoneChain>,
}

impl MilestoneJob {
    /// `cp` es el patrón CONVEXIFICADO sobre el que se hizo `fig`. Falla si no se puede rehacer
    /// el desarrollo plano.
    pub fn new(
        cp: &CreasePattern,
        fig: &FinalFigure,
        params: MilestoneParams,
    ) -> Result<MilestoneJob, String> {
        let rel = LayerParams::default().rel_tolerance;
        let ctx = Ctx::new(cp, fig.figure.thickness, rel);
        let first = ctx.figure_milestone(fig)?;
        let mut job = MilestoneJob {
            ctx,
            params,
            chain: vec![first],
            cands: Vec::new(),
            cursor: 0,
            phase: Phase::Candidates,
            units: 0,
            realizations: 0,
            outcome: None,
        };
        job.prepare_candidates();
        Ok(job)
    }

    pub fn units_done(&self) -> u64 {
        self.units
    }

    /// Pliegues plegados en el hito más desplegado que se ha alcanzado hasta ahora.
    pub fn reached_folded(&self) -> Vec<usize> {
        self.chain.last().map(Milestone::folded).unwrap_or_default()
    }

    pub fn outcome(&self) -> Option<&MilestoneChain> {
        self.outcome.as_ref()
    }

    pub fn into_outcome(self) -> Option<MilestoneChain> {
        self.outcome
    }

    /// Candidatos a deshacer en el último hito: cada recta de pliegues plegados y cada componente
    /// a un lado que no sea todo el papel, por área creciente (y pliegue).
    fn prepare_candidates(&mut self) {
        let h = self.chain.last().expect("la cadena nunca está vacía");
        let nf = self.ctx.cp.faces.len();
        let mut seen: BTreeSet<Vec<usize>> = BTreeSet::new();
        let mut out = Vec::new();
        for c in h.folded() {
            let Some(lc) = self.ctx.line_comps(&h.state, c) else { continue };
            let mut hs = lc.hs.clone();
            hs.sort_unstable();
            if !seen.insert(hs) {
                continue;
            }
            for (&comp, &s) in &lc.side {
                if s == 0 {
                    continue;
                }
                let faces: Vec<usize> = (0..nf).filter(|&f| lc.comp[f] == comp).collect();
                if faces.len() == nf {
                    continue;
                }
                let a: f64 = faces.iter().map(|&f| face_area(&self.ctx.cp, f)).sum();
                out.push((a, c, faces));
            }
        }
        // Empates por GEOMETRÍA, no por índice: el mismo patrón con otra numeración da la misma
        // cadena. Las áreas se comparan a la precisión de los puntos (las de dos grupos simétricos,
        // las dos alas, solo difieren en el redondeo de sumarlas en otro orden) y, empatadas, decide
        // la posición de las caras del grupo en el papel.
        let qa = 1e-9 * self.ctx.d * self.ctx.d;
        let mut keyed: Vec<Candidate> = out
            .into_iter()
            .map(|(a, c, faces)| {
                let mut key: Vec<(i64, i64)> =
                    faces.iter().map(|&f| self.ctx.face_key[f]).collect();
                key.sort_unstable();
                ((a / qa).round() as i64, key, c, faces[0])
            })
            .collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        self.cands = keyed;
        self.cursor = 0;
        self.phase = if self.cands.is_empty() { Phase::Paper } else { Phase::Candidates };
    }

    fn finish(&mut self, end: ChainEnd) {
        let mut milestones = std::mem::take(&mut self.chain);
        milestones.reverse();
        self.phase = Phase::Finished;
        self.outcome = Some(MilestoneChain {
            milestones,
            end,
            realizations: self.realizations,
            units: self.units,
        });
    }

    fn stop(&mut self, reason: StopReason) {
        let folded = self.chain.last().map(|h| h.folded()).unwrap_or_default();
        self.finish(ChainEnd::Stopped { folded, reason });
    }

    /// Avanza hasta `max_units` unidades (mínimo una realización).
    pub fn step(&mut self, max_units: u64) -> MilestoneStep {
        let mut budget = max_units.max(1);
        loop {
            if self.outcome.is_some() {
                return MilestoneStep::Done;
            }
            if self.units >= self.params.work_cap {
                self.stop(StopReason::Budget);
                return MilestoneStep::Done;
            }
            let cost = self.advance();
            self.units += cost;
            budget = budget.saturating_sub(cost);
            if self.outcome.is_some() {
                return MilestoneStep::Done;
            }
            if budget == 0 {
                return MilestoneStep::Running {
                    units_done: self.units,
                    milestones: self.chain.len(),
                };
            }
        }
    }

    /// Un paso atómico; devuelve su coste.
    fn advance(&mut self) -> u64 {
        match std::mem::replace(&mut self.phase, Phase::Finished) {
            Phase::Candidates => {
                if self.chain.len() >= MAX_MILESTONES {
                    self.stop(StopReason::TooLong);
                    return 0;
                }
                if self.cursor >= self.cands.len() {
                    self.phase = Phase::Paper;
                    return 0;
                }
                let (c, f) = (self.cands[self.cursor].2, self.cands[self.cursor].3);
                self.cursor += 1;
                let h = self.chain.last().expect("cadena");
                match self.ctx.undo_reflect(h, c, Some(f)) {
                    Ok((asg, x, exp, line)) => {
                        let mut internal: Vec<usize> = self
                            .ctx
                            .crease_faces
                            .iter()
                            .enumerate()
                            .filter(|(c, fs)| {
                                fs.len() == 2 && x[fs[0]] && x[fs[1]] && asg[*c].is_fold()
                            })
                            .map(|(c, _)| c)
                            .collect();
                        // los volteos se prueban en un orden que no depende de la numeración
                        internal.sort_by_key(|&c| self.ctx.crease_key[c]);
                        let mut touched: Vec<usize> = internal
                            .iter()
                            .flat_map(|&c| [self.ctx.cp.creases[c].v0, self.ctx.cp.creases[c].v1])
                            .collect();
                        touched.sort_unstable();
                        touched.dedup();
                        let k = internal.len();
                        let crease = line.hs.iter().copied().min().unwrap_or(c);
                        self.phase = Phase::Search(Box::new(UndoSearch {
                            base: asg,
                            internal,
                            touched,
                            masks: MaskIter::new(k),
                            exp,
                            tries: 0,
                            line,
                            x,
                            crease,
                        }));
                    }
                    Err(_) => self.phase = Phase::Candidates,
                }
                0
            }
            Phase::Search(mut s) => {
                if s.tries >= self.params.max_tries {
                    self.phase = Phase::Candidates;
                    return 0;
                }
                let Some((asg, flipped)) = s.next_candidate(&self.ctx) else {
                    self.phase = Phase::Candidates;
                    return 0;
                };
                s.tries += 1;
                self.realizations += 1;
                let old = &self.chain.last().expect("cadena").state.maps;
                match self.ctx.realize_milestone(asg, Some(&s.exp), Some(old)) {
                    Ok(next) => {
                        let faces: Vec<usize> = (0..s.x.len()).filter(|&f| s.x[f]).collect();
                        // solo los pliegues de la recta que de verdad se despliegan (los
                        // colineales que quedan plegados dentro de X o del resto no cuentan)
                        let before = self.chain.last().expect("cadena");
                        let creases: Vec<usize> = s
                            .line
                            .hs
                            .iter()
                            .copied()
                            .filter(|&c| {
                                before.assignment[c].is_fold() && !next.assignment[c].is_fold()
                            })
                            .collect();
                        let op = Operation {
                            kind: if flipped.is_empty() {
                                OperationKind::Simple
                            } else {
                                OperationKind::Inverted
                            },
                            crease: creases.iter().copied().min().unwrap_or(s.crease),
                            creases,
                            faces,
                            flipped,
                            n: s.line.n,
                            o: s.line.o,
                        };
                        // la operación vive en el hito MENOS plegado (el nuevo): lo lleva al
                        // siguiente, el que era el último de la cadena
                        let mut next = next;
                        next.op = Some(op);
                        self.chain.push(next);
                        self.prepare_candidates();
                    }
                    Err(_) => self.phase = Phase::Search(s),
                }
                REALIZE_UNITS
            }
            Phase::Paper => {
                let last = self.chain.last().expect("cadena");
                let folded = last.folded();
                if folded.is_empty() {
                    self.finish(ChainEnd::Paper);
                    return 0;
                }
                self.realizations += 1;
                let flat = flat_assignment(&last.assignment);
                match self.ctx.realize_milestone(flat, None, None) {
                    Ok(mut paper) => {
                        let creases = folded.clone();
                        paper.op = Some(Operation {
                            kind: OperationKind::Collapse,
                            crease: creases.iter().copied().min().unwrap_or(0),
                            creases,
                            faces: Vec::new(),
                            flipped: Vec::new(),
                            n: [0.0, 0.0],
                            o: 0.0,
                        });
                        self.chain.push(paper);
                        self.finish(ChainEnd::Collapse { folded });
                    }
                    Err(e) => self.stop(StopReason::FlatPaper(e)),
                }
                REALIZE_UNITS
            }
            Phase::Finished => 0,
        }
    }
}

impl MilestoneChain {
    /// Hito `k` → `k + 1`: la operación (que vive en el hito menos plegado, `k`).
    pub fn operation(&self, k: usize) -> Option<&Operation> {
        self.milestones.get(k).and_then(|m| m.op.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_mascaras_van_ninguno_todos_y_luego_por_numero_de_volteos() {
        assert_eq!(MaskIter::new(0).collect::<Vec<_>>(), vec![0]);
        assert_eq!(MaskIter::new(1).collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(MaskIter::new(3).collect::<Vec<_>>(), vec![0, 7, 1, 2, 4, 3, 5, 6]);
        assert_eq!(
            MaskIter::new(4).collect::<Vec<_>>(),
            vec![0, 15, 1, 2, 4, 8, 7, 11, 13, 14, 3, 5, 6, 9, 10, 12]
        );
    }

    #[test]
    fn las_mascaras_son_todas_y_sin_repetir() {
        for k in 0..=12usize {
            let v: Vec<u64> = MaskIter::new(k).collect();
            let set: BTreeSet<u64> = v.iter().copied().collect();
            assert_eq!(v.len(), 1 << k, "k = {k}");
            assert_eq!(set.len(), 1 << k, "k = {k}");
            assert!(set.iter().all(|&m| m < (1u64 << k)));
        }
    }

    #[test]
    fn con_muchos_pliegues_solo_se_prueban_ninguno_y_todos() {
        assert_eq!(MaskIter::new(MAX_FLIP_BITS + 1).collect::<Vec<_>>(), vec![0, 1]);
    }
}
