// Port a Rust de Flat-Folder (https://github.com/origamimagiro/flat-folder), commit
// d50004815fb738d009e5b87b2307fbaefa717ef0. Origen: conversion.js (L_2_V_EV_EL, L_eps_2_V_EV_EL, V_EV_2_VV_FV, EV_FV_2_EF_FE)
// Copyright (c) 2022 Jason S. Ku (origamimagiro). Licencia MIT; ver THIRD_PARTY_NOTICES.md.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Grafo de solapamiento: puntos, segmentos y celdas del estado plano.
//!
//! Dado el estado plano (cada arista del CP como un segmento en su posición PLEGADA), un
//! barrido por la línea que sube calcula los PUNTOS distintos (`P`), los SEGMENTOS que
//! unen puntos sin cruzarse (`SP`) con las aristas que caen sobre cada uno (`SE`) y, de
//! ahí, las CELDAS (`CP`) en que el plegado parte el plano. Port fiel de `L_2_V_EV_EL` /
//! `L_eps_2_V_EV_EL`, `V_EV_2_VV_FV` y `EV_FV_2_EF_FE` de Flat-Folder.
//!
//! # El `eps` adaptativo
//!
//! El barrido decide que dos puntos son el mismo si distan menos de `eps`. Flat-Folder
//! prueba `eps = d/2^i` para `i = 3..27` (`d` = la línea más corta) hasta que el número de
//! puntos y de segmentos se repite `k = 3` veces seguidas y toma el primer `i` de esa
//! racha: `eps_i`. Es la cifra que publica el CSV del oráculo.
//!
//! # Desviaciones
//!
//! `atan2` se sustituye por el pseudo-ángulo (solo se usa para ORDENAR); los comparadores
//! del barrido son los mismos, pero el estado del barrido es una lista ordenada
//! ([`SweepStatus`]). Nunca entra en pánico: una entrada no finita o sin grafo estable es
//! un [`OverlayError`].
//!
//! DESVIACIÓN en el `eps` adaptativo (tarea 2.0 de `interpretar-y-asignar-pliegues`): la
//! racha exige el MISMO grafo (número de puntos y líneas de cada segmento), no solo los
//! mismos conteos, y un barrido cuyo grafo no cubre cada línea de punta a punta o no es plano
//! (un punto en el interior de un segmento) cuenta como un barrido que no cierra. Medido en
//! abanicos plegados: un `eps` grueso fundía dos cuerdas a 5° con los MISMOS conteos que el
//! grafo bueno; tres `eps` seguidos perdían el último tramo de un pliegue casi horizontal; y
//! otros tres dejaban sin partir el segmento de dos pliegues colineales de distinta longitud
//! (grafos equivocados, pero estables). El resolvedor de capas se quedaba sin restricciones
//! (`Solved` falso) o con un par que no es variable (`MissingVariable`), según el giro del
//! papel. Ver [`PointsSegmentsBuilder`].
//!
//! AMPLIADA en la tarea 2.0b (desviación nº 10 en `flat_layers`): tampoco cierra un barrido
//! con líneas NO colineales en un mismo segmento ([`lines_collinear_on_segments`]) ni con dos
//! segmentos que se cruzan sin punto ([`segments_cross`]). Medido en abanicos plegados todo
//! valle: tres `eps` seguidos daban el MISMO grafo con pliegues a 10° en un segmento corto junto
//! al vértice, o con un cruce que el barrido no vio; las restricciones salían con una cara
//! repetida o un par que no es variable (`MissingVariable`).

use std::collections::{BTreeMap, BTreeSet};

use crate::flat_layers::math::{
    add, bounding_box, distsq, dot, mag, min_line_length, mul, perp, pseudo_angle, sort_faces, sub,
    unit, Pt, FLOAT_EPS,
};
use crate::flat_layers::sweep_status::SweepStatus;

/// Marca de «sin valor» en los vectores de índices (el `undefined` del original).
const NONE: usize = usize::MAX;

/// Por qué no hay grafo de solapamiento.
#[derive(Debug, Clone, PartialEq)]
pub enum OverlayError {
    /// No hay ninguna línea.
    Empty,
    /// Alguna coordenada no es finita.
    NonFinite,
    /// Ningún `eps` da un grafo estable («Precision Error» de Flat-Folder): p. ej. un
    /// extremo suelto, una línea de longitud 0 o un barrido que no cierra.
    Unstable,
    /// Una cara recorre una arista que no está en la lista de aristas.
    MissingEdge { face: usize, v1: usize, v2: usize },
    /// Un índice de vértice o de arista fuera de rango.
    BadIndex,
    /// Ningún segmento tiene una sola celda: no hay por dónde empezar el recorrido de caras.
    NoBorderSegment,
    /// Se pidió otro paso a un constructor troceado que ya había terminado.
    Finished,
}

/// Resultado de `L_2_V_EV_EL`: puntos, segmentos, líneas por segmento y `eps_i`.
#[derive(Debug, Clone, PartialEq)]
pub struct PointsSegments {
    /// `P`: puntos distintos del estado plegado.
    pub points: Vec<Pt>,
    /// `SP`: cada segmento como par de puntos (menor índice primero), orden lexicográfico.
    pub segments_points: Vec<[usize; 2]>,
    /// `SE`: las líneas de entrada que caen sobre cada segmento (ascendentes). Más de una
    /// = aristas plegadas una sobre otra.
    pub segments_edges: Vec<Vec<usize>>,
    /// Exponente del `eps` elegido: `eps = d / 2^eps_i`.
    pub eps_i: u32,
}

/// `(P, SP, SE)` sin `eps_i`.
pub type RawOverlay = (Vec<Pt>, Vec<[usize; 2]>, Vec<Vec<usize>>);

fn all_finite(lines: &[[Pt; 2]]) -> bool {
    lines.iter().all(|l| l.iter().all(|p| p[0].is_finite() && p[1].is_finite()))
}

/// `L_2_V_EV_EL`: puntos y segmentos con el `eps` adaptativo.
pub fn lines_to_points_segments(lines: &[[Pt; 2]]) -> Result<PointsSegments, OverlayError> {
    let mut b = PointsSegmentsBuilder::new(lines.to_vec())?;
    loop {
        if let Some(ps) = b.step()? {
            return Ok(ps);
        }
    }
}

/// Repeticiones del número de rasgos que fijan el `eps` (el `k` de Flat-Folder).
const EPS_REPEATS: usize = 3;
/// Exponentes de `eps` que se prueban como máximo (el `n` de Flat-Folder).
const EPS_TRIES: u32 = 25;

/// Fase de [`PointsSegmentsBuilder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EpsStage {
    /// Probando exponentes de `eps` (un barrido completo por paso).
    Attempts,
    /// `eps` fijado: falta el barrido que da el resultado.
    Final,
    Done,
}

/// `L_2_V_EV_EL` TROCEADO: cada [`step`](PointsSegmentsBuilder::step) hace UN barrido
/// (`lines_eps_to_points_segments`) y devuelve el control; el resultado es EXACTAMENTE el de
/// [`lines_to_points_segments`] (que es este mismo constructor llevado hasta el final), porque
/// los barridos y su orden son los mismos. Un barrido en un patrón de 1400 caras cuesta ~10 ms;
/// el conjunto, ~40 ms.
///
/// DESVIACIÓN de Flat-Folder (que compara solo los CONTEOS de puntos y segmentos): la racha
/// de `k = 3` barridos tiene que dar el MISMO grafo ([`GraphPrint`]) y cada barrido tiene que
/// CUBRIR sus líneas ([`covers_lines`]), llevar en cada segmento solo líneas COLINEALES
/// ([`lines_collinear_on_segments`], tarea 2.0b) y ser PLANO ([`point_inside_segment`] y
/// [`segments_cross`], tarea 2.0b); un barrido
/// que no lo cumple cuenta como uno que no cierra. El `eps` final es el primero de la mejor racha, luego un barrido ya validado (el
/// barrido es determinista); solo si NINGÚN barrido fue válido queda el respaldo original
/// (`eps_i = 2`), como en Flat-Folder.
#[derive(Debug, Clone)]
pub struct PointsSegmentsBuilder {
    lines: Vec<[Pt; 2]>,
    d: f64,
    /// Próximo exponente a probar.
    i: u32,
    /// Mayor racha de repeticiones vista y el exponente en que se vio.
    k_: usize,
    i_: u32,
    /// Huella del último barrido válido (`None` tras uno que no cierra).
    last: Option<GraphPrint>,
    count: usize,
    stage: EpsStage,
}

/// Huella de un barrido para decidir si dos `eps` dan el MISMO grafo: el número de puntos y
/// el multiconjunto de las listas de líneas de cada segmento (que no depende de cómo se
/// numeren los puntos). Dos `eps` con los mismos conteos pueden dar grafos distintos.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GraphPrint {
    points: usize,
    segment_lines: Vec<Vec<usize>>,
}

impl GraphPrint {
    fn of(points: &[Pt], segments_edges: &[Vec<usize>]) -> GraphPrint {
        let mut segment_lines = segments_edges.to_vec();
        segment_lines.sort_unstable();
        GraphPrint { points: points.len(), segment_lines }
    }
}

/// Fracción de `eps` a la que un punto cuenta como DENTRO de un segmento ([`point_inside_segment`]).
/// Lo medido son puntos sobre la recta del segmento (3e-16 y 5e-16); `eps/1024` deja fuera
/// cualquier cercanía de la escala del propio `eps`, que el barrido decide a su manera.
const T_JUNCTION_FRACTION: f64 = 1.0 / 1024.0;

/// ¿Cae algún punto del grafo en el INTERIOR de un segmento (a menos de `tol` de su recta y
/// a más de `tol` de sus extremos)? Un grafo así no es plano: el barrido dejó un cruce, o el
/// extremo de una línea colineal más corta, sin partir el segmento. Busca los candidatos por
/// el eje en que el segmento es más estrecho (puntos ordenados por `x` y por `y`).
fn point_inside_segment(points: &[Pt], segments_points: &[[usize; 2]], tol: f64) -> bool {
    let sorted_by = |k: usize| {
        let mut order: Vec<usize> = (0..points.len()).collect();
        order.sort_by(|&a, &b| points[a][k].total_cmp(&points[b][k]));
        order
    };
    let by_axis = [sorted_by(0), sorted_by(1)];
    segments_points.iter().any(|&[a, b]| {
        let (Some(&p), Some(&q)) = (points.get(a), points.get(b)) else { return true };
        let d = sub(q, p);
        let (len, u) = (mag(d), unit(d));
        let k = if d[0].abs() <= d[1].abs() { 0 } else { 1 };
        let (lo, hi) = (p[k].min(q[k]) - tol, p[k].max(q[k]) + tol);
        let order = &by_axis[k];
        let start = order.partition_point(|&c| points[c][k] < lo);
        order[start..].iter().take_while(|&&c| points[c][k] <= hi).any(|&c| {
            let r = sub(points[c], p);
            let t = dot(r, u);
            c != a && c != b && t > tol && t < len - tol && dot(r, perp(u)).abs() < tol
        })
    })
}

/// ¿Son COLINEALES las líneas que viajan en un mismo segmento? Para cada par, los extremos de
/// la más corta tienen que quedar a menos de `tol` de la recta de la más larga (se mide contra
/// la larga para no amplificar el ruido de dirección de una línea corta). En un grafo fiel dos
/// líneas solo comparten un tramo si son la misma recta (medido: ~1e-15). Cerca de un vértice
/// donde se juntan pliegues a pocos grados, un `eps` grueso puede poner en un segmento corto
/// líneas que solo están a menos de `eps` en ese tramo y luego se separan (tarea 2.0b: líneas a
/// 10° entre sí, 0,11-0,34 de separación en su otro extremo, 15-162 `eps`).
fn lines_collinear_on_segments(lines: &[[Pt; 2]], segments_edges: &[Vec<usize>], tol: f64) -> bool {
    segments_edges.iter().all(|edges| {
        let Some(&first) = edges.first() else { return true };
        let Some(&[a0, b0]) = lines.get(first) else { return false };
        edges[1..].iter().all(|&li| {
            let Some(&[a1, b1]) = lines.get(li) else { return false };
            let (long, short) = if distsq(a0, b0) >= distsq(a1, b1) {
                ([a0, b0], [a1, b1])
            } else {
                ([a1, b1], [a0, b0])
            };
            let n = perp(unit(sub(long[1], long[0])));
            short.iter().all(|&p| dot(sub(p, long[0]), n).abs() <= tol)
        })
    })
}

/// ¿Se CRUZAN dos segmentos por su interior (cada uno con sus dos extremos a más de `tol` de la
/// recta del otro, a lados opuestos)? Un grafo así no es plano: el barrido no vio un cruce
/// (tarea 2.0b: un cruce a 3,5e-4 y 1,3e-3 de los puntos más cercanos, más que `eps`, sin
/// punto). Los que comparten un extremo no cuentan; un extremo que roza el otro segmento lo ve
/// [`point_inside_segment`]. Barrido por `x`: solo se comparan segmentos cuyos intervalos en `x`
/// se solapan.
fn segments_cross(points: &[Pt], segments_points: &[[usize; 2]], tol: f64) -> bool {
    let mut boxes: Vec<(f64, f64, usize)> = Vec::with_capacity(segments_points.len());
    for (s, &[a, b]) in segments_points.iter().enumerate() {
        let (Some(p), Some(q)) = (points.get(a), points.get(b)) else { return true };
        boxes.push((p[0].min(q[0]), p[0].max(q[0]), s));
    }
    boxes.sort_by(|x, y| x.0.total_cmp(&y.0));
    let side = |p: Pt, q: Pt, r: Pt| dot(sub(r, p), perp(unit(sub(q, p))));
    let strictly_apart = |x: f64, y: f64| x.abs() > tol && y.abs() > tol && (x > 0.0) != (y > 0.0);
    boxes.iter().enumerate().any(|(k, &(_, hi, s))| {
        let [a, b] = segments_points[s];
        let (p, q) = (points[a], points[b]);
        boxes[k + 1..].iter().take_while(|&&(lo, _, _)| lo <= hi).any(|&(_, _, t)| {
            let [c, d] = segments_points[t];
            if a == c || a == d || b == c || b == d {
                return false;
            }
            let (r, w) = (points[c], points[d]);
            strictly_apart(side(p, q, r), side(p, q, w))
                && strictly_apart(side(r, w, p), side(r, w, q))
        })
    })
}

/// ¿Cubren los segmentos de cada línea toda la línea? Proyecta los extremos de cada segmento
/// sobre su línea y exige que los intervalos cubran `[0, longitud]` sin huecos de más de
/// `tol`. El barrido funde un punto con otro a menos de `eps` en cada coordenada, así que en
/// un grafo bueno los extremos quedan a menos de `√2·eps` de los de la línea; `tol = 2·eps`.
/// Un segmento puede pasar del extremo de la línea (dos líneas colineales encadenadas viajan
/// en un solo segmento): eso no es un fallo.
fn covers_lines(
    lines: &[[Pt; 2]],
    points: &[Pt],
    segments_points: &[[usize; 2]],
    segments_edges: &[Vec<usize>],
    tol: f64,
) -> bool {
    let mut spans: Vec<Vec<(f64, f64)>> = vec![Vec::new(); lines.len()];
    for (pair, edges) in segments_points.iter().zip(segments_edges) {
        let (Some(&p), Some(&q)) = (points.get(pair[0]), points.get(pair[1])) else {
            return false;
        };
        for &li in edges {
            let Some(&[a, b]) = lines.get(li) else { return false };
            let u = unit(sub(b, a));
            let (tp, tq) = (dot(sub(p, a), u), dot(sub(q, a), u));
            spans[li].push((tp.min(tq), tp.max(tq)));
        }
    }
    spans.iter_mut().zip(lines).all(|(s, &[a, b])| {
        s.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut reach = tol;
        for &(from, to) in s.iter() {
            if from > reach {
                return false;
            }
            reach = reach.max(to + tol);
        }
        reach >= distsq(a, b).sqrt()
    })
}

impl PointsSegmentsBuilder {
    /// Falla de entrada si no hay líneas o alguna coordenada no es finita.
    pub fn new(lines: Vec<[Pt; 2]>) -> Result<PointsSegmentsBuilder, OverlayError> {
        if lines.is_empty() {
            return Err(OverlayError::Empty);
        }
        if !all_finite(&lines) {
            return Err(OverlayError::NonFinite);
        }
        let d = min_line_length(&lines);
        Ok(PointsSegmentsBuilder {
            lines,
            d,
            i: 3,
            k_: 0,
            i_: 1,
            last: None,
            count: 0,
            stage: EpsStage::Attempts,
        })
    }

    /// Un barrido. `Ok(None)` = sigue; `Ok(Some(..))` = terminó (más pasos dan
    /// [`OverlayError::Finished`]).
    pub fn step(&mut self) -> Result<Option<PointsSegments>, OverlayError> {
        match self.stage {
            EpsStage::Done => Err(OverlayError::Finished),
            EpsStage::Final => self.finish().map(Some),
            EpsStage::Attempts => {
                let i = self.i;
                let eps = self.d / (1u64 << i.min(63)) as f64;
                if i >= EPS_TRIES + 3 || eps < FLOAT_EPS {
                    return self.finish().map(Some);
                }
                self.i += 1;
                let Some((v, _, se)) =
                    lines_eps_to_points_segments(&self.lines, eps).filter(|(v, sp, se)| {
                        covers_lines(&self.lines, v, sp, se, 2.0 * eps)
                            && lines_collinear_on_segments(&self.lines, se, 2.0 * eps)
                            && !point_inside_segment(v, sp, eps * T_JUNCTION_FRACTION)
                            && !segments_cross(v, sp, eps * T_JUNCTION_FRACTION)
                    })
                else {
                    self.last = None;
                    self.count = 0;
                    return Ok(None);
                };
                let print = GraphPrint::of(&v, &se);
                self.count = if self.last.as_ref() == Some(&print) { self.count + 1 } else { 1 };
                self.last = Some(print);
                if self.count > self.k_ {
                    self.k_ = self.count;
                    self.i_ = i;
                    if self.k_ == EPS_REPEATS {
                        self.stage = EpsStage::Final;
                    }
                }
                Ok(None)
            }
        }
    }

    fn finish(&mut self) -> Result<PointsSegments, OverlayError> {
        self.stage = EpsStage::Done;
        let eps_i = (self.i_ + 1).saturating_sub(self.k_ as u32);
        let eps = self.d / (1u64 << eps_i.min(63)) as f64;
        match lines_eps_to_points_segments(&self.lines, eps) {
            Some((points, segments_points, segments_edges)) => {
                Ok(PointsSegments { points, segments_points, segments_edges, eps_i })
            }
            None => Err(OverlayError::Unstable),
        }
    }
}

/// `point_comp`: orden por `y` y luego por `x`, con tolerancia `eps`.
fn point_comp(a: Pt, b: Pt, eps: f64) -> i32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    if dy.abs() > eps {
        if dy < 0.0 {
            -1
        } else {
            1
        }
    } else if dx.abs() > eps {
        if dx < 0.0 {
            -1
        } else {
            1
        }
    } else {
        0
    }
}

/// `line_intersect`: cruce de las RECTAS por (p1,p2) y (p3,p4) (no de los segmentos).
fn line_intersect(p1: Pt, p2: Pt, p3: Pt, p4: Pt, eps: f64) -> Option<Pt> {
    let (x1, y1) = (p1[0], p1[1]);
    let (x2, y2) = (p2[0], p2[1]);
    let (x3, y3) = (p3[0], p3[1]);
    let (x4, y4) = (p4[0], p4[1]);
    let dx12 = x1 - x2;
    let dx34 = x3 - x4;
    let dy12 = y1 - y2;
    let dy34 = y3 - y4;
    let denom = dx12 * dy34 - dx34 * dy12;
    if denom.abs() < eps * eps {
        return None;
    }
    let x = ((x1 * y2 - y1 * x2) * dx34 - (x3 * y4 - y3 * x4) * dx12) / denom;
    let y = ((x1 * y2 - y1 * x2) * dy34 - (x3 * y4 - y3 * x4) * dy12) / denom;
    Some([x, y])
}

/// Los segmentos en construcción, en arrays paralelos (índice 0 = centinela).
struct Segs {
    /// Extremos: `[inicio, fin]` (`NONE` mientras el segmento está abierto).
    sv: Vec<[usize; 2]>,
    /// Vector unitario a lo largo del segmento.
    su: Vec<Pt>,
    /// Pseudo-ángulo.
    sa: Vec<f64>,
    /// Distancia al origen de la recta.
    sd: Vec<f64>,
    /// Líneas de entrada solapadas sobre el segmento.
    sl: Vec<Vec<usize>>,
}

impl Segs {
    fn point_seg_dist(&self, v: &[Pt], vi: usize, si: usize) -> f64 {
        self.sd[si] - dot(perp(self.su[si]), v[vi])
    }

    fn on_line(&self, v: &[Pt], eps: f64, vi: usize, si: usize) -> bool {
        self.point_seg_dist(v, vi, si).abs() < eps
    }

    /// `seg_comp(si, sj)`: dónde queda la sonda `si` respecto de `sj`, válido SOLO cerca
    /// del vértice en curso `curr` (por eso el comparador es contextual).
    fn comp(&self, v: &[Pt], eps: f64, curr: usize, si: usize, sj: usize) -> i32 {
        let dj = self.point_seg_dist(v, curr, sj);
        if dj.abs() < eps {
            let pi = self.sv[si][1];
            if pi != NONE && self.on_line(v, eps, pi, sj) {
                return 0;
            }
            return if self.sa[sj] - self.sa[si] > 0.0 { 1 } else { -1 };
        }
        if (-dj) > 0.0 {
            1
        } else {
            -1
        }
    }
}

/// `L_eps_2_V_EV_EL`: puntos y segmentos para un `eps` dado. `None` si el barrido no cierra
/// (el original devuelve tres listas vacías).
pub fn lines_eps_to_points_segments(lines: &[[Pt; 2]], eps: f64) -> Option<RawOverlay> {
    if lines.is_empty() || !(eps.is_finite() && eps > 0.0) || !all_finite(lines) {
        return None;
    }
    // Centinela en el índice 0.
    let mut v: Vec<Pt> = vec![[f64::NEG_INFINITY, f64::NEG_INFINITY]];
    let mut vl: Vec<Vec<usize>> = vec![Vec::new()]; // líneas que arrancan en el vértice
    let mut lv: Vec<[usize; 2]> = Vec::new();
    let mut lu: Vec<Pt> = Vec::new();
    let mut la: Vec<f64> = Vec::new();
    let mut ld: Vec<f64> = Vec::new();
    let mut q: SweepStatus<usize> = SweepStatus::new();
    for (li, l) in lines.iter().enumerate() {
        let (mut p, mut qq) = (l[0], l[1]);
        if point_comp(p, qq, eps) > 0 {
            std::mem::swap(&mut p, &mut qq);
        }
        let mut ends = [0usize; 2];
        for (slot, pt) in ends.iter_mut().zip([p, qq]) {
            let vn = v.len();
            v.push(pt);
            vl.push(Vec::new());
            *slot = match q.insert(vn, |&e| point_comp(v[vn], v[e], eps)) {
                None => vn,
                Some(j) => {
                    v.pop();
                    vl.pop();
                    j
                }
            };
        }
        let [vi, vj] = ends;
        lv.push([vi, vj]);
        let dd = sub(v[vj], v[vi]);
        let u = unit(dd);
        lu.push(u);
        la.push(if dd[1] < eps { 0.0 } else { pseudo_angle(dd[0], dd[1]) });
        ld.push(dot(perp(u), v[vj]));
        vl[vi].push(li);
    }
    let (lo, hi) = bounding_box(&v[1..]);
    let height = hi[1] - lo[1];
    let width = hi[0] - lo[0];
    let scale = if height < width { width } else { height };

    let mut segs = Segs {
        sv: vec![[NONE, NONE]],
        su: vec![[-1.0, 0.0]],
        sa: vec![f64::INFINITY],
        sd: vec![0.0],
        sl: vec![Vec::new()],
    };
    let mut t: SweepStatus<usize> = SweepStatus::new();
    let mut vp: Vec<usize> = Vec::new();
    let mut p_out: Vec<Pt> = Vec::new();
    // Tope de seguridad: cada punto se procesa una vez y los puntos son O(n²).
    let n_lines = lines.len();
    let max_steps = 8usize.saturating_mul(n_lines).saturating_mul(n_lines).saturating_add(4096);
    let mut steps = 0usize;
    while !q.is_empty() {
        steps += 1;
        if steps > max_steps {
            return None;
        }
        let Some(vi) = q.remove_next(|&e| point_comp(v[0], v[e], eps)) else {
            break;
        };
        let curr = vi;
        let vv = v[vi];
        let mut s1: Vec<usize> = Vec::new();
        segs.sv[0][0] = vi;
        segs.sd[0] = dot(perp(segs.su[0]), vv);
        if let Some(sp) = t.prev(|&e| segs.comp(&v, eps, curr, 0, e)) {
            if segs.sa[sp] == 0.0 {
                if let Some(x) = t.remove_prev(|&e| segs.comp(&v, eps, curr, 0, e)) {
                    s1.push(x); // segmento horizontal que llega
                }
            }
        }
        while let Some(si) = t.next(|&e| segs.comp(&v, eps, curr, 0, e)) {
            if !segs.on_line(&v, eps, curr, si) {
                break;
            }
            if let Some(x) = t.remove_next(|&e| segs.comp(&v, eps, curr, 0, e)) {
                s1.push(x); // otros segmentos que llegan
            }
        }
        if vl[vi].is_empty() && s1.len() < 2 {
            if s1.is_empty() {
                continue; // vértice sin uso
            }
            let si = s1[0];
            let mut ends = false;
            for &li in &segs.sl[si] {
                if point_comp(v[lv[li][1]], v[vi], eps) <= 0 {
                    ends = true; // vértice usado (termina algún segmento)
                    break;
                }
            }
            if !ends {
                // vértice sin uso (un segmento que pasa)
                t.insert(si, |&e| segs.comp(&v, eps, curr, si, e));
                continue;
            }
        }
        if s1.len() == 1 {
            let s0 = s1[0];
            let all_parallel = vl[vi].iter().all(|&ll| segs.on_line(&v, eps, lv[ll][1], s0));
            if all_parallel {
                // vértice sin uso (un segmento que pasa)
                t.insert(s0, |&e| segs.comp(&v, eps, curr, s0, e));
                let extra = vl[vi].clone();
                segs.sl[s0].extend(extra);
                continue;
            }
        }
        if vp.len() <= vi {
            vp.resize(vi + 1, NONE);
        }
        vp[vi] = p_out.len();
        p_out.push(vv);
        for &si in &s1 {
            // cierra los segmentos que llegan
            segs.sv[si][1] = vi;
            for &li in &segs.sl[si] {
                if point_comp(v[lv[li][1]], v[vi], eps) <= 0 {
                    continue;
                }
                vl[vi].push(li); // añade las líneas que pasan de largo
            }
        }
        // Las líneas se procesan por distancia a `vi`: la más lejana primero y, a igual
        // distancia, por índice.
        let mut order: Vec<(f64, usize)> =
            vl[vi].iter().map(|&li| (distsq(vv, v[lv[li][1]]), li)).collect();
        order.sort_by(|a, b| {
            if a.0 == b.0 {
                a.1.cmp(&b.1)
            } else if b.0 < a.0 {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        });
        vl[vi] = order.into_iter().map(|(_, li)| li).collect();
        let lines_here = vl[vi].clone();
        for li in lines_here {
            // añade las líneas a segmentos nuevos
            let si = segs.sv.len();
            segs.sv.push([vi, lv[li][1]]); // extremo para las comparaciones
            segs.su.push(lu[li]);
            segs.sa.push(la[li]);
            segs.sd.push(ld[li]);
            segs.sl.push(vec![li]);
            match t.insert(si, |&e| segs.comp(&v, eps, curr, si, e)) {
                Some(sj) => {
                    // segmento existente
                    segs.sv.pop();
                    segs.su.pop();
                    segs.sa.pop();
                    segs.sd.pop();
                    segs.sl.pop();
                    segs.sl[sj].push(li);
                }
                None => segs.sv[si][1] = NONE, // segmento nuevo: borra el extremo
            }
        }
        // Pares adyacentes de la lista.
        let mut pairs: Vec<(Option<usize>, Option<usize>)> = Vec::with_capacity(2);
        segs.sa[0] = -1.0;
        pairs.push((
            t.prev(|&e| segs.comp(&v, eps, curr, 0, e)),
            t.next(|&e| segs.comp(&v, eps, curr, 0, e)),
        ));
        segs.sa[0] = f64::INFINITY;
        pairs.push((
            t.prev(|&e| segs.comp(&v, eps, curr, 0, e)),
            t.next(|&e| segs.comp(&v, eps, curr, 0, e)),
        ));
        for (l, r) in pairs {
            let (Some(l), Some(r)) = (l, r) else {
                continue; // par incompleto
            };
            let vl_ = segs.sv[l][0];
            let vr_ = segs.sv[r][0];
            let x = line_intersect(
                v[vl_],
                add(v[vl_], mul(segs.su[l], scale)),
                v[vr_],
                add(v[vr_], mul(segs.su[r], scale)),
                eps,
            );
            let Some(x) = x else {
                continue; // ninguno
            };
            let c = point_comp(x, vv, eps);
            if c == 0 {
                continue; // x es p
            }
            if c < 0 && (x[1] - vv[1]) < eps {
                continue; // x queda detrás de p
            }
            let vx = v.len();
            v.push(x); // añade el punto
            if q.insert(vx, |&e| point_comp(v[vx], v[e], eps)).is_some() {
                v.pop(); // punto cerca de uno existente
            } else {
                vl.push(Vec::new());
            }
        }
    }
    if !t.is_empty() {
        return None;
    }
    // Combina los segmentos redundantes (mismos puntos) y ordena lexicográficamente.
    let mut merged: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for si in 1..segs.sv.len() {
        let [a, b] = segs.sv[si];
        if a == NONE || b == NONE || a >= vp.len() || b >= vp.len() {
            return None;
        }
        let (mut pa, mut pb) = (vp[a], vp[b]);
        if pa == NONE || pb == NONE {
            return None;
        }
        if pb < pa {
            std::mem::swap(&mut pa, &mut pb);
        }
        merged.entry((pa, pb)).or_default().extend(segs.sl[si].iter().copied());
    }
    let mut sp = Vec::with_capacity(merged.len());
    let mut se = Vec::with_capacity(merged.len());
    for ((a, b), mut ls) in merged {
        ls.sort_unstable();
        sp.push([a, b]);
        se.push(ls);
    }
    Some((p_out, sp, se))
}

/// `previous_in_list`: el elemento anterior a `x` en la lista circular `a`.
fn previous_in_list(a: &[usize], x: usize) -> Option<usize> {
    let i = a.iter().position(|&y| y == x)?;
    Some(if i == 0 { a[a.len() - 1] } else { a[i - 1] })
}

/// `V_EV_2_VV_FV`: adyacencia de cada punto ordenada por ángulo (`VV`) y las caras del
/// grafo (`FV`, sin la exterior).
pub fn points_segments_to_faces(p: &[Pt], ev: &[[usize; 2]]) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); p.len()];
    for &[a, b] in ev {
        if a < p.len() && b < p.len() {
            adj[a].push(b);
            adj[b].push(a);
        }
    }
    let mut vv: Vec<Vec<usize>> = Vec::with_capacity(p.len());
    for (i, v0) in p.iter().enumerate() {
        let mut a: Vec<(usize, f64)> = adj[i]
            .iter()
            .map(|&vi| {
                let d = sub(p[vi], *v0);
                (vi, pseudo_angle(d[0], d[1]))
            })
            .collect();
        a.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal));
        vv.push(a.into_iter().map(|(v, _)| v).collect());
    }
    let mut fv: Vec<Vec<usize>> = Vec::new();
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    let cap = 2 * ev.len() + 2;
    for (v1, a) in vv.iter().enumerate() {
        for &v2 in a {
            if seen.contains(&(v1, v2)) {
                continue;
            }
            seen.insert((v1, v2));
            let mut f = vec![v1];
            let (mut i, mut j) = (v1, v2);
            let mut steps = 0usize;
            while j != v1 {
                f.push(j);
                let Some(nxt) = previous_in_list(&vv[j], i) else {
                    break;
                };
                i = j;
                j = nxt;
                seen.insert((i, j));
                steps += 1;
                if steps > cap {
                    break;
                }
            }
            if f.len() > 2 {
                fv.push(f);
            }
        }
    }
    sort_faces(&mut fv, p);
    fv.pop(); // quita la cara exterior
    (vv, fv)
}

/// `EV_FV_2_EF_FE`: caras de cada arista (`EF`: una o dos; la posición la fija el sentido
/// del recorrido) y aristas de cada cara (`FE`).
#[allow(clippy::type_complexity)]
pub fn edges_faces_to_ef_fe(
    ev: &[[usize; 2]],
    fv: &[Vec<usize>],
) -> Result<(Vec<Vec<usize>>, Vec<Vec<usize>>), OverlayError> {
    let mut ev_map: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (i, &[a, b]) in ev.iter().enumerate() {
        let key = if a < b { (a, b) } else { (b, a) };
        ev_map.insert(key, i);
    }
    let edge_of = |face: usize, v1: usize, v2: usize| -> Result<usize, OverlayError> {
        let key = if v1 < v2 { (v1, v2) } else { (v2, v1) };
        ev_map.get(&key).copied().ok_or(OverlayError::MissingEdge { face, v1, v2 })
    };
    let mut ef2: Vec<[usize; 2]> = vec![[NONE, NONE]; ev.len()];
    for (i, f) in fv.iter().enumerate() {
        for (j, &v1) in f.iter().enumerate() {
            let v2 = f[(j + 1) % f.len()];
            let ei = edge_of(i, v1, v2)?;
            let c = if v2 < v1 { 0 } else { 1 };
            ef2[ei][c] = i;
        }
    }
    let ef: Vec<Vec<usize>> = ef2
        .into_iter()
        .map(|[a, b]| match (a == NONE, b == NONE) {
            (false, false) => vec![a, b],
            (true, false) => vec![b],
            (false, true) => vec![a],
            (true, true) => Vec::new(),
        })
        .collect();
    let mut fe: Vec<Vec<usize>> = Vec::with_capacity(fv.len());
    for (i, f) in fv.iter().enumerate() {
        if f.is_empty() {
            fe.push(Vec::new());
            continue;
        }
        let mut e = Vec::with_capacity(f.len());
        let mut v1 = f[0];
        for &v2 in &f[1..] {
            e.push(edge_of(i, v1, v2)?);
            v1 = v2;
        }
        e.push(edge_of(i, v1, f[0])?);
        fe.push(e);
    }
    Ok((ef, fe))
}

/// `(CF, FC)`: caras de cada celda y celdas de cada cara.
pub type CellFaces = (Vec<Vec<usize>>, Vec<Vec<usize>>);

/// `EF_FV_P_SP_SE_CP_SC_2_CF_FC`: las caras que cubren cada celda (`CF`) y las celdas que
/// cubre cada cara (`FC`).
///
/// Se parte de un segmento del borde del grafo (el más largo con una sola celda): la celda
/// de ese lado está cubierta por todas las caras que acotan el segmento. Después, un
/// recorrido en anchura cruza de celda en celda y, al cruzar un segmento, cada cara que lo
/// acota entra o sale del conjunto (diferencia simétrica). Las listas de `CF` quedan
/// ordenadas ascendentemente.
///
/// El recorrido es el del original, incluido el reordenado de la cola por longitud del
/// segmento que se cruza (una inserción que no es un orden total: se porta tal cual para
/// que el orden de visita, y con él `CF`, sea el mismo).
pub fn cells_faces(
    ef: &[Vec<usize>],
    num_faces: usize,
    p: &[Pt],
    sp: &[[usize; 2]],
    se: &[Vec<usize>],
    cp: &[Vec<usize>],
    sc: &[Vec<usize>],
) -> Result<CellFaces, OverlayError> {
    if sp.len() != se.len() || sp.len() != sc.len() {
        return Err(OverlayError::BadIndex);
    }
    // Caras que acotan cada segmento (por clave de par numérico).
    let mut sf_map: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (i, pair) in sp.iter().enumerate() {
        let mut sf = Vec::new();
        // DESVIACIÓN del original: de varias aristas de un segmento que separan las MISMAS
        // caras (trozos colineales de un pliegue, partido por vértices rectos de grado 2) solo
        // cuenta una. Flat-Folder las suma todas, y entonces la diferencia simétrica de la
        // travesía las cancela o las repite (celdas con caras duplicadas) y el solver revienta.
        let mut seen: Vec<Vec<usize>> = Vec::new();
        for &ei in &se[i] {
            let faces = ef.get(ei).ok_or(OverlayError::BadIndex)?;
            let mut key = faces.clone();
            key.sort_unstable();
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            sf.extend(faces.iter().copied());
        }
        let key = if pair[0] < pair[1] { (pair[0], pair[1]) } else { (pair[1], pair[0]) };
        sf_map.insert(key, sf);
    }
    // Celda a cada lado de un segmento dirigido: `(p2, p1)` -> celda que lo recorre p1 -> p2.
    let mut sc_map: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (i, cell) in cp.iter().enumerate() {
        let Some(&last) = cell.last() else {
            continue;
        };
        let mut p1 = last;
        for &p2 in cell {
            sc_map.insert((p2, p1), i);
            p1 = p2;
        }
    }
    let dist = |a: usize, b: usize| -> Result<f64, OverlayError> {
        match (p.get(a), p.get(b)) {
            (Some(&pa), Some(&pb)) => Ok(distsq(pa, pb)),
            _ => Err(OverlayError::BadIndex),
        }
    };
    let mut cf: Vec<Vec<usize>> = vec![Vec::new(); cp.len()];
    let mut queue: Vec<(usize, f64)> = Vec::new();
    {
        // Segmento del borde del grafo con que arrancar la búsqueda.
        let mut best: Option<(usize, usize, f64)> = None;
        let mut d = -1.0;
        for (i, cells) in sc.iter().enumerate() {
            if cells.len() == 1 {
                let d_ = dist(sp[i][0], sp[i][1])?;
                if d_ > d {
                    best = Some((i, cells[0], d_));
                    d = d_;
                }
            }
        }
        let Some((si, ci, d)) = best else {
            return Err(OverlayError::NoBorderSegment);
        };
        let key =
            if sp[si][0] < sp[si][1] { (sp[si][0], sp[si][1]) } else { (sp[si][1], sp[si][0]) };
        *cf.get_mut(ci).ok_or(OverlayError::BadIndex)? =
            sf_map.get(&key).cloned().unwrap_or_default();
        queue.push((ci, d));
    }
    let mut next = 0usize;
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    while next < queue.len() {
        let ci = queue[next].0;
        next += 1;
        if !seen.insert(ci) {
            continue;
        }
        let cell = &cp[ci];
        let Some(&last) = cell.last() else {
            continue;
        };
        let mut p1 = last;
        for &p2 in cell {
            if let Some(&cj) = sc_map.get(&(p1, p2)) {
                if !seen.contains(&cj) {
                    let d = dist(p1, p2)?;
                    queue.push((cj, d));
                    // Reordenado literal del original: `for (i = len-2; i > next; --i)`.
                    let mut i = queue.len() - 2;
                    while i > next {
                        if queue[i].1 < d {
                            queue.swap(i + 1, i);
                        }
                        i -= 1;
                    }
                    let mut c_f: BTreeSet<usize> = cf[ci].iter().copied().collect();
                    let key = if p1 < p2 { (p1, p2) } else { (p2, p1) };
                    if let Some(faces) = sf_map.get(&key) {
                        for &f in faces {
                            if !c_f.remove(&f) {
                                c_f.insert(f);
                            }
                        }
                    }
                    cf[cj] = c_f.into_iter().collect();
                }
            }
            p1 = p2;
        }
    }
    let mut fc: Vec<Vec<usize>> = vec![Vec::new(); num_faces];
    for (ci, c_f) in cf.iter_mut().enumerate() {
        c_f.sort_unstable();
        for &f in c_f.iter() {
            if let Some(cells) = fc.get_mut(f) {
                cells.push(ci);
            }
        }
    }
    Ok((cf, fc))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La línea `[0,3]` del eje `x` con puntos en 0, 1, 2 y 3.
    const PUNTOS: [Pt; 4] = [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]];
    const LINEA: [[Pt; 2]; 1] = [[[0.0, 0.0], [3.0, 0.0]]];

    #[test]
    fn cobertura_exige_toda_la_linea_sin_huecos() {
        let todo =
            covers_lines(&LINEA, &PUNTOS, &[[0, 1], [1, 2], [2, 3]], &vec![vec![0]; 3], 1e-9);
        assert!(todo);
        // Los dos extremos cubiertos, pero falta el tramo del medio.
        assert!(!covers_lines(&LINEA, &PUNTOS, &[[0, 1], [2, 3]], &vec![vec![0]; 2], 1e-9));
        // Falta el último tramo.
        assert!(!covers_lines(&LINEA, &PUNTOS, &[[0, 1], [1, 2]], &vec![vec![0]; 2], 1e-9));
    }

    #[test]
    fn la_huella_distingue_el_numero_de_puntos() {
        let se = vec![vec![0], vec![1]];
        assert_eq!(GraphPrint::of(&PUNTOS[..3], &se), GraphPrint::of(&PUNTOS[1..], &se));
        assert_ne!(GraphPrint::of(&PUNTOS[..3], &se), GraphPrint::of(&PUNTOS, &se));
    }
}
