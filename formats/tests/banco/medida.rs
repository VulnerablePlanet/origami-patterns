//! Cuánto se parece lo leído a la referencia, y si se pliega.

use super::patrones::{Patron, Pliegue};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_fold::local_flat_foldability_check;
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use engine::planar::{planarize_with_border, PlanarError, Segment};

#[derive(Debug)]
pub struct Medida {
    /// Fracción de la longitud de la referencia que está en lo leído.
    pub hallados: f64,
    /// Fracción de la longitud leída que no está en la referencia.
    pub sobrantes: f64,
    /// De lo hallado, fracción con el mismo monte/valle.
    pub color: f64,
    /// Vértices interiores de lo leído que no pliegan planos, más los pliegues colgantes.
    /// `None` = lo leído no llega a formar un patrón y no se puede contar.
    pub nudos_mal: Option<usize>,
    /// ¿Pliega lo leído, con orden de capas? `None` = el motor no llegó a decidir.
    pub pliega: Option<bool>,
}

/// Separación entre muestras y distancia máxima para dar dos líneas por la misma, en celdas.
const PASO: f64 = 0.1;
const CERCA: f64 = 0.25;

/// El pliegue de `de` paralelo a `sobre` que pasa por `p`.
fn en<'a>(p: (f64, f64), sobre: &Pliegue, de: &'a [Pliegue]) -> Option<&'a Pliegue> {
    let dir = |q: &Pliegue| {
        let d = (q.b.0 - q.a.0, q.b.1 - q.a.1);
        let l = d.0.hypot(d.1);
        (d.0 / l, d.1 / l, l)
    };
    let (ux, uy, _) = dir(sobre);
    de.iter()
        .filter_map(|q| {
            let (vx, vy, l) = dir(q);
            let r = (p.0 - q.a.0, p.1 - q.a.1);
            let t = (r.0 * vx + r.1 * vy).clamp(0.0, l);
            let d = (r.0 - t * vx).hypot(r.1 - t * vy);
            ((ux * vy - uy * vx).abs() < 0.1 && d < CERCA).then_some((d, q))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, q)| q)
}

/// Longitud de `a` que está en `b`, la que además coincide en color, y la total.
fn cubierto(a: &[Pliegue], b: &[Pliegue]) -> (f64, f64, f64) {
    let (mut hallado, mut mismo, mut total) = (0.0, 0.0, 0.0);
    for p in a {
        let largo = (p.b.0 - p.a.0).hypot(p.b.1 - p.a.1);
        let n = (largo / PASO).ceil().max(1.0);
        for k in 0..n as usize {
            let f = (k as f64 + 0.5) / n;
            let punto = (p.a.0 + f * (p.b.0 - p.a.0), p.a.1 + f * (p.b.1 - p.a.1));
            total += largo / n;
            if let Some(q) = en(punto, p, b) {
                hallado += largo / n;
                if q.kind == p.kind {
                    mismo += largo / n;
                }
            }
        }
    }
    (hallado, mismo, total)
}

/// El patrón planarizado y cuántos pliegues colgantes hubo que quitar para poder hacerlo.
/// `None` = ni así forma un patrón (por ejemplo, una isla suelta).
fn planarizado(patron: &Patron) -> Option<(CreasePattern, usize)> {
    let l = patron.lado as f64;
    let mut pliegues = patron.pliegues.clone();
    let mut colgantes = 0;
    loop {
        let segmentos: Vec<Segment> = pliegues
            .iter()
            .map(|p| match p.kind {
                CreaseAssignment::Mountain => Segment::mountain(p.a, p.b),
                _ => Segment::valley(p.a, p.b),
            })
            .collect();
        match planarize_with_border(&[(0.0, 0.0), (l, 0.0), (l, l), (0.0, l)], &segmentos) {
            Ok(cp) => return Some((cp, colgantes)),
            Err(PlanarError::DanglingCrease { x, y }) => {
                let antes = pliegues.len();
                let toca = |p: (f64, f64)| (p.0 - x).hypot(p.1 - y) < 1e-6;
                pliegues.retain(|p| !toca(p.a) && !toca(p.b));
                if pliegues.len() == antes {
                    return None;
                }
                colgantes += 1;
            }
            Err(_) => return None,
        }
    }
}

pub fn medir(referencia: &Patron, leido: &Patron) -> Medida {
    let (hallado, mismo, total) = cubierto(&referencia.pliegues, &leido.pliegues);
    let (dentro, _, leida) = cubierto(&leido.pliegues, &referencia.pliegues);
    let cp = planarizado(leido);
    let nudos_mal = cp.as_ref().map(|(cp, colgantes)| {
        colgantes + local_flat_foldability_check(cp, 1e-6).err().map_or(0, |v| v.len())
    });
    let pliega = match cp {
        Some((cp, _)) if nudos_mal == Some(0) => {
            match solve_flat_layers(&cp, &LayerParams::default()) {
                Ok(FlatLayers::Solved(_)) => Some(true),
                Ok(FlatLayers::Unsatisfiable(_)) => Some(false),
                _ => None,
            }
        }
        _ => Some(false),
    };
    Medida {
        hallados: hallado / total,
        sobrantes: if leida > 0.0 { 1.0 - dentro / leida } else { 0.0 },
        color: if hallado > 0.0 { mismo / hallado } else { 0.0 },
        nudos_mal,
        pliega,
    }
}
