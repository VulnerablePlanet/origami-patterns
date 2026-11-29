//! MEDIDA del FACETADO de una pista (tests y diagnóstico): cuánto se DOBLA el papel por aristas de
//! la malla que NO son pliegues.
//!
//! La malla de la pista triangula las caras del patrón (y las celdas del overlay de la figura):
//! casi todas sus aristas son interiores a una cara, que en origami es rígida y plana. Si en un
//! fotograma el diedro de una de esas aristas no es nulo, la cara se ve doblada por una línea que no
//! está en el patrón: un «pliegue fantasma». Aquí se mide ese diedro, arista a arista.

use super::FoldTrack;
use crate::cp::CreasePattern;
use std::collections::{BTreeMap, BTreeSet};

type V3 = nalgebra::Vector3<f64>;

/// Holgura (fracción de la diagonal) con la que un nodo cuenta como «sobre» un pliegue.
const ON_CREASE_TOL: f64 = 2e-4;

/// Las aristas de la malla de `track` (pares de nodos, menor primero) que caen sobre un pliegue
/// PLEGABLE (montaña o valle) de `cp`, casadas por geometría: dos nodos consecutivos sobre el
/// segmento del pliegue.
pub fn fold_edge_set(track: &FoldTrack, cp: &CreasePattern) -> BTreeSet<(u32, u32)> {
    let tol = ON_CREASE_TOL * track.diagonal.max(f64::MIN_POSITIVE);
    let mut out = BTreeSet::new();
    for crease in cp.creases.iter().filter(|c| c.assignment.is_fold()) {
        let (Some(v0), Some(v1)) = (cp.vertices.get(crease.v0), cp.vertices.get(crease.v1)) else {
            continue;
        };
        let (p, d) = (v0.position, v1.position - v0.position);
        let len2 = d.norm_squared();
        if len2 <= 0.0 {
            continue;
        }
        let slack = tol / len2.sqrt();
        let mut on: Vec<(f64, u32)> = Vec::new();
        for (i, n) in track.paper.iter().enumerate() {
            let q = nalgebra::Point2::new(f64::from(n[0]), f64::from(n[1]));
            let t = (q - p).dot(&d) / len2;
            if (-slack..=1.0 + slack).contains(&t) && (p + d * t - q).norm() <= tol {
                on.push((t, i as u32));
            }
        }
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        for pair in on.windows(2) {
            out.insert((pair[0].1.min(pair[1].1), pair[0].1.max(pair[1].1)));
        }
    }
    out
}

/// Las aristas INTERIORES de la malla que no son pliegue: los dos triángulos de cada una.
pub struct FlatEdges {
    pairs: Vec<(u32, u32)>,
}

/// Resumen de los diedros (en grados, valor absoluto) de las aristas que no son pliegue en un
/// fotograma.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FacetStats {
    /// Aristas medidas (las de triángulos degenerados no cuentan).
    pub edges: usize,
    pub over_1: usize,
    pub over_5: usize,
    pub over_15: usize,
    pub p50: f64,
    pub p99: f64,
    pub max: f64,
    /// FLECHA de cada arista: distancia (fracción de la diagonal) del vértice opuesto de un
    /// triángulo al plano del otro, la mayor de las dos. El ángulo exagera en triángulos aguja (un
    /// desnivel del grosor de una capa da muchos grados); la flecha dice cuánto se VE la doblez.
    /// Aristas con flecha mayor que 1e-3 y 1e-2, y la mayor.
    pub sag_over_3: usize,
    pub sag_over_2: usize,
    pub sag_max: f64,
}

impl FacetStats {
    /// Fracción de las aristas medidas con diedro mayor que 1°, 5° y 15°.
    pub fn fractions(&self) -> [f64; 3] {
        let n = self.edges.max(1) as f64;
        [self.over_1 as f64 / n, self.over_5 as f64 / n, self.over_15 as f64 / n]
    }
}

impl FlatEdges {
    /// Las aristas interiores de `track` que no están en `folds` (ver [`fold_edge_set`]).
    pub fn new(track: &FoldTrack, folds: &BTreeSet<(u32, u32)>) -> FlatEdges {
        let mut by_edge: BTreeMap<(u32, u32), Vec<u32>> = BTreeMap::new();
        for (t, tri) in track.triangles.iter().enumerate() {
            for e in 0..3 {
                let (a, b) = (tri[e], tri[(e + 1) % 3]);
                by_edge.entry((a.min(b), a.max(b))).or_default().push(t as u32);
            }
        }
        let pairs = by_edge
            .into_iter()
            .filter(|(e, ts)| ts.len() == 2 && !folds.contains(e))
            .map(|(_, ts)| (ts[0], ts[1]))
            .collect();
        FlatEdges { pairs }
    }

    /// Número de aristas interiores que no son pliegue.
    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    /// ¿No hay ninguna?
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Flecha (fracción de la diagonal) de cada arista con las posiciones `x`: ver
    /// [`FacetStats::sag_max`]. Las de un triángulo degenerado se saltan.
    pub fn sags_at(&self, track: &FoldTrack, x: &[V3]) -> Vec<f64> {
        let diag = track.diagonal.max(f64::MIN_POSITIVE);
        let plane = |t: u32| {
            let [a, b, c] = track.triangles[t as usize].map(|i| x[i as usize]);
            let n = (b - a).cross(&(c - a));
            let scale = (b - a).norm_squared().max((c - a).norm_squared());
            (n.norm() > 1e-9 * scale && scale > 0.0).then(|| (a, n.normalize()))
        };
        let off = |t: u32, (a, n): (V3, V3)| {
            track.triangles[t as usize]
                .iter()
                .map(|&i| (x[i as usize] - a).dot(&n).abs())
                .fold(0.0f64, f64::max)
        };
        self.pairs
            .iter()
            .filter_map(|&(s, t)| {
                let (ps, pt) = (plane(s)?, plane(t)?);
                Some(off(t, ps).max(off(s, pt)) / diag)
            })
            .collect()
    }

    /// Diedro (grados, valor absoluto) de cada arista con las posiciones `x` (una por nodo): el
    /// ángulo entre las normales de sus dos triángulos. Las de un triángulo degenerado se saltan.
    pub fn angles_at(&self, track: &FoldTrack, x: &[V3]) -> Vec<f64> {
        let normal = |t: u32| {
            let [a, b, c] = track.triangles[t as usize].map(|i| x[i as usize]);
            let n = (b - a).cross(&(c - a));
            let scale = (b - a).norm_squared().max((c - a).norm_squared());
            (n.norm() > 1e-9 * scale && scale > 0.0).then(|| n.normalize())
        };
        self.pairs
            .iter()
            .filter_map(|&(s, t)| {
                let (n, m) = (normal(s)?, normal(t)?);
                Some(n.cross(&m).norm().atan2(n.dot(&m)).to_degrees())
            })
            .collect()
    }

    fn positions(track: &FoldTrack, k: usize) -> Vec<V3> {
        let f = track.frame(k);
        (0..track.node_count())
            .map(|i| V3::new(f64::from(f[3 * i]), f64::from(f[3 * i + 1]), f64::from(f[3 * i + 2])))
            .collect()
    }

    /// Los diedros del fotograma `k` de la pista.
    pub fn angles(&self, track: &FoldTrack, k: usize) -> Vec<f64> {
        self.angles_at(track, &Self::positions(track, k))
    }

    /// El resumen del fotograma `k` (diedros y flechas).
    pub fn stats(&self, track: &FoldTrack, k: usize) -> FacetStats {
        let x = Self::positions(track, k);
        let mut s = summarize(self.angles_at(track, &x));
        let sags = self.sags_at(track, &x);
        s.sag_over_3 = sags.iter().filter(|h| **h > 1e-3).count();
        s.sag_over_2 = sags.iter().filter(|h| **h > 1e-2).count();
        s.sag_max = sags.iter().copied().fold(0.0, f64::max);
        s
    }
}

/// Resumen de una lista de diedros (grados).
pub fn summarize(mut angles: Vec<f64>) -> FacetStats {
    if angles.is_empty() {
        return FacetStats::default();
    }
    angles.sort_by(|a, b| a.total_cmp(b));
    let n = angles.len();
    let at = |q: f64| angles[((n - 1) as f64 * q).round() as usize];
    FacetStats {
        edges: n,
        over_1: angles.iter().filter(|a| **a > 1.0).count(),
        over_5: angles.iter().filter(|a| **a > 5.0).count(),
        over_15: angles.iter().filter(|a| **a > 15.0).count(),
        p50: at(0.5),
        p99: at(0.99),
        max: angles[n - 1],
        ..FacetStats::default()
    }
}
