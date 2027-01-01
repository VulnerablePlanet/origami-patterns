//! Plegar un patrón con pliegues CURVOS como lo haría el papel: curvando las caras, sin estirarlas.
//!
//! Un pliegue curvo no llega nunca a plano, así que no hay figura final a la que ir: se cierran
//! todos los pliegues a la vez, poco a poco, hasta que el papel se toca consigo mismo, habría que
//! estirarlo o no queda nada que cerrar. Ese último momento es el final del plegado.

mod delaunay;
mod paper;
mod sheet;

use crate::cp::CreasePattern;
use crate::fold_track::math::V3;
use crate::fold_track::measure::{max_displacement, penetrating_pairs};
use crate::fold_track::{FoldTrack, MeshKind, TrackLimit, TrackMetrics, TrackStatus};
use paper::Paper;
use serde::{Deserialize, Serialize};
use sheet::{Sheet, DIAGONAL};

/// Nodos que se reparten por el papel, además de los que pidan los trazos.
const NODES: usize = 900;
/// Con más nodos que estos, por lo fino del dibujo, el cálculo tardaría minutos.
const MOST_NODES: usize = 6000;
/// Lo que se aprieta cada pliegue de un fotograma al siguiente, en fracciones de su ángulo.
const STEP: f64 = 1.0 / 36.0;
/// Apretando hasta el doble de su ángulo, lo que no se haya cerrado ya no se cierra.
const HARDEST: f64 = 2.0;
/// Antes de darse por acabado se vuelve atrás y se prueba con la mitad, estas veces.
const HALVINGS: u32 = 2;
/// Vueltas del resolvedor por fotograma.
const ROUNDS: usize = 100;
/// Estirado (percentil 99) que el papel de verdad ya no aguanta sin arrugarse ni romperse.
const MOST_STRETCH: f64 = 0.02;
/// Con los pliegues a este ángulo medio, en radianes, ya están cerrados.
const CLOSED: f64 = 170.0 * std::f64::consts::PI / 180.0;

/// Por qué acaba ahí el plegado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurvedStop {
    /// El papel se toca consigo mismo.
    Touches,
    /// Para seguir habría que estirar el papel.
    Stretches,
    /// Los pliegues están cerrados, o no ceden más.
    Folded,
}

/// Cómo ha quedado el papel de un patrón con pliegues curvos.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvedFold {
    /// Ángulo medio de los pliegues al final, en grados (180 = del todo cerrados).
    pub degrees: f64,
    pub stop: CurvedStop,
    /// Mayor estirado medio del papel en todo el movimiento (fracción).
    pub stretch: f64,
}

/// El plegado de `cp`, del papel plano hasta donde da. `progress` recibe lo avanzado, de 0 a 1.
/// Devuelve `None` si `keep_going` pidió parar.
pub fn curved_track(
    cp: &CreasePattern,
    keep_going: &dyn Fn() -> bool,
    mut progress: impl FnMut(f64),
) -> Option<FoldTrack> {
    let none = |reason| {
        let status = TrackStatus::Unavailable { reason };
        Some(FoldTrack::empty(status, TrackMetrics::default(), 0.0))
    };
    let Some(sheet) = Sheet::new(cp, NODES) else {
        return none(TrackLimit::BadMesh(MeshKind::Empty));
    };
    if sheet.paper.len() > MOST_NODES {
        let projected_units = sheet.paper.len() as u64;
        return none(TrackLimit::TooExpensive { t_reached: 0.0, projected_units });
    }
    let Some(paper) = Paper::new(&sheet) else {
        return none(TrackLimit::BadMesh(MeshKind::Empty));
    };
    let flat: Vec<V3> = sheet.paper.iter().map(|p| V3::new(p.x, p.y, 0.0)).collect();
    // En una hoja perfectamente plana nada dice hacia qué lado curvarse: se arruga una pizca.
    let mut now: Vec<V3> = (flat.iter().enumerate())
        .map(|(i, p)| p + V3::z() * (1e-4 * ((i * 7919 % 1000) as f64 - 500.0)))
        .collect();
    let mut frames = vec![flat];
    let (mut push, mut step, mut damp) = (0.0, STEP, 1e-4);
    let (mut before, mut metrics) = (None::<(Vec<V3>, f64)>, TrackMetrics::default());
    let (mut worst, mut angle, mut halvings) = (0.0f64, 0.0, 0);
    let stop = loop {
        if !keep_going() {
            return None;
        }
        if push >= HARDEST - 1e-9 {
            break CurvedStop::Folded;
        }
        let next = (push + step).min(HARDEST);
        // Se empieza siguiendo el movimiento que llevaba; si eso no vale, desde donde estaba.
        let ahead = before.as_ref().map(|(x, by)| {
            now.iter().zip(x).map(|(n, b)| n + (n - b) * ((next - push) / by)).collect()
        });
        let mut found = None;
        for start in [ahead, Some(now.clone())].into_iter().flatten() {
            let mut x: Vec<V3> = start;
            let rounds = paper.relax(&mut x, next, ROUNDS, &mut damp, keep_going);
            if !keep_going() {
                return None;
            }
            let Some(rounds) = rounds else { continue };
            metrics.solves += 1;
            metrics.lm_steps += rounds as u64;
            let mut stretch = paper.stretch(&x);
            let mean = stretch.iter().sum::<f64>() / stretch.len() as f64;
            stretch.sort_by(f64::total_cmp);
            let p99 = stretch[stretch.len() * 99 / 100];
            let bad = if !penetrating_pairs(&sheet.tris, &x).is_empty() {
                Some(CurvedStop::Touches)
            } else {
                (p99 > MOST_STRETCH).then_some(CurvedStop::Stretches)
            };
            let better = found.as_ref().is_none_or(|f: &(_, _, _, Option<_>)| f.3.is_some());
            if better {
                found = Some((x, mean, p99, bad));
            }
            if bad.is_none() {
                break;
            }
        }
        let (x, mean, p99) = match found {
            Some((x, mean, p99, None)) => (x, mean, p99),
            other => {
                if halvings == HALVINGS {
                    break other.and_then(|f| f.3).unwrap_or(CurvedStop::Folded);
                }
                halvings += 1;
                step *= 0.5;
                continue;
            }
        };
        worst = worst.max(mean);
        if p99 > metrics.strain_p99_max {
            metrics.strain_p99_max = p99;
            metrics.strain_p99_max_t = frames.len() as f32;
        }
        before = Some((std::mem::replace(&mut now, x), next - push));
        push = next;
        angle = paper.angle(&now);
        frames.push(now.clone());
        progress((angle / CLOSED).clamp(0.0, 1.0));
        if angle >= CLOSED {
            break CurvedStop::Folded;
        }
    };
    metrics.curved = Some(CurvedFold { degrees: angle.to_degrees(), stop, stretch: worst });
    Some(build(&sheet, &frames, metrics))
}

/// La pista que recorre la barra: el camino se reparte por lo que se mueve el papel.
fn build(sheet: &Sheet, frames: &[Vec<V3>], mut m: TrackMetrics) -> FoldTrack {
    let mut arc = vec![0.0f64];
    for w in frames.windows(2) {
        let d = max_displacement(&w[0], &w[1]) / DIAGONAL;
        if d > m.disp_max {
            (m.disp_max, m.disp_max_t) = (d, arc.len() as f32);
        }
        arc.push(arc[arc.len() - 1] + d);
    }
    let (all, last) = (arc[arc.len() - 1].max(1e-300), (frames.len() - 1).max(1) as f32);
    m.nodes = sheet.paper.len() as u32;
    m.triangles = sheet.tris.len() as u32;
    m.frames = frames.len() as u32;
    m.pen_measured = true;
    m.strain_motion_p99_max = m.strain_p99_max;
    m.strain_p99_max_t /= last;
    m.disp_max_t /= last;
    let unit = |v: f64| (v / sheet.scale) as f32;
    FoldTrack {
        paper: sheet.paper.iter().map(|p| [unit(p.x), unit(p.y)]).collect(),
        triangles: sheet.tris.iter().map(|t| t.map(|i| i as u32)).collect(),
        tri_face: sheet.face.iter().map(|&f| f as u32).collect(),
        // La pista lleva la altura del revés que el visor, que la endereza al pintar.
        frames: frames.iter().flatten().flat_map(|p| [p.x, p.y, -p.z]).map(unit).collect(),
        fold_t: (0..frames.len()).map(|k| k as f32 / last).collect(),
        arc: arc.iter().map(|a| (a / all) as f32).collect(),
        pen_offsets: vec![0; frames.len() + 1],
        ..FoldTrack::empty(TrackStatus::Complete, m, DIAGONAL / sheet.scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold_track::strict_penetrating;
    use crate::planar::{planarize, planarize_with_border, Segment, SegmentAssignment};
    use std::f64::consts::TAU;

    fn seg(p1: (f64, f64), p2: (f64, f64), assignment: SegmentAssignment) -> Segment {
        Segment { p1, p2, assignment }
    }

    /// El radio, en la dirección `a`, de la hoja de tres lóbulos del patrón de referencia.
    fn lobe(a: f64) -> f64 {
        let c = [0.84, 0.143, 0.015, 0.003, -0.001];
        c.iter().enumerate().map(|(k, c)| c * (3.0 * k as f64 * a).cos()).sum()
    }

    /// El patrón de referencia: borde curvo de tres lóbulos, la misma curva repetida dos veces
    /// hacia dentro en monte y valle, y tres radios que alternan. `n` puntos por cada sexto.
    pub(super) fn lobes(n: usize) -> CreasePattern {
        let ring = |size: f64| -> Vec<(f64, f64)> {
            (0..6 * n)
                .map(|i| {
                    let a = TAU * i as f64 / (6 * n) as f64;
                    (size * lobe(a) * a.cos(), size * lobe(a) * a.sin())
                })
                .collect()
        };
        let (m, v) = (SegmentAssignment::Mountain, SegmentAssignment::Valley);
        let (outer, second, third) = (ring(1.0), ring(2.0 / 3.0), ring(1.0 / 3.0));
        let mut all = Vec::new();
        for (r, pen) in [(&second, v), (&third, m)] {
            all.extend((0..6 * n).map(|i| seg(r[i], r[(i + 1) % (6 * n)], pen)));
        }
        for k in [n, 3 * n, 5 * n] {
            all.push(seg((0.0, 0.0), third[k], m));
            all.push(seg(third[k], second[k], v));
            all.push(seg(second[k], outer[k], m));
        }
        planarize_with_border(&outer, &all).unwrap()
    }

    /// Una hoja cuadrada con un arco de lado a lado.
    fn arc(pen: SegmentAssignment) -> CreasePattern {
        let at = |i: i32| {
            let x = f64::from(i) / 4.0;
            (x, 2.0 + 0.5 * (1.0 - (x / 2.0 - 1.0).powi(2)))
        };
        planarize(4.0, &(0..16).map(|i| seg(at(i), at(i + 1), pen)).collect::<Vec<_>>()).unwrap()
    }

    fn fold(cp: &CreasePattern) -> FoldTrack {
        let t = curved_track(cp, &|| true, |_| {}).unwrap();
        println!("{:?} {:?}", t.status, t.metrics);
        assert_eq!(t.status, TrackStatus::Complete);
        t
    }

    /// GARANTIZA que el patrón de referencia se pliega mucho sin estirar el papel ni atravesarlo,
    /// empezando en la hoja plana y sin saltos.
    #[test]
    fn el_patron_de_lobulos_pliega_sin_estirar_el_papel() {
        let t = fold(&lobes(16));
        let c = t.metrics.curved.unwrap();
        assert!(c.degrees > 85.0, "{c:?}");
        assert!(c.stretch < 0.002 && t.metrics.strain_p99_max < MOST_STRETCH, "{c:?}");
        assert_eq!(c.stop, CurvedStop::Touches);
        assert!((0..t.frame_count()).all(|k| strict_penetrating(&t, k).is_empty()));
        assert!((0..t.node_count()).all(|i| t.frame(0)[3 * i] == t.paper[i][0]));
        assert!((0..t.node_count()).all(|i| t.frame(0)[3 * i + 2] == 0.0));
        assert!(t.metrics.disp_max < 0.1, "{}", t.metrics.disp_max);
        assert!(t.arc.windows(2).all(|w| w[0] < w[1]) && t.arc.last() == Some(&1.0));
    }

    /// GARANTIZA el sentido: en valle el papel sube a los dos lados del pliegue; en monte, baja. (La
    /// pista lleva la altura del revés.)
    #[test]
    fn valle_sube_y_monte_baja() {
        for (pen, sign) in [(SegmentAssignment::Valley, -1.0), (SegmentAssignment::Mountain, 1.0)] {
            let t = fold(&arc(pen));
            let x = t.frame(t.frame_count() / 2);
            let mean = |on: &dyn Fn(f32) -> bool| {
                let z: Vec<f32> = (0..t.node_count())
                    .filter(|&i| (t.paper[i][0] - 2.0).abs() < 0.3 && on(t.paper[i][1]))
                    .map(|i| x[3 * i + 2])
                    .collect();
                z.iter().sum::<f32>() / z.len() as f32
            };
            let crease = mean(&|y| (y - 2.5).abs() < 0.1);
            assert!(sign * (mean(&|y| y < 0.3) - crease) > 0.2);
            assert!(sign * (mean(&|y| y > 3.7) - crease) > 0.2);
        }
    }

    /// GARANTIZA que cancelar corta el cálculo, también a mitad, y que repetirlo da lo mismo.
    #[test]
    fn se_cancela_y_se_repite_igual() {
        let cp = arc(SegmentAssignment::Valley);
        assert!(curved_track(&cp, &|| false, |_| {}).is_none());
        let asked = std::cell::Cell::new(0);
        let few = || {
            asked.set(asked.get() + 1);
            asked.get() < 40
        };
        assert!(curved_track(&cp, &few, |_| {}).is_none());
        assert_eq!(asked.get(), 41, "para en cuanto se le dice");
        assert_eq!(fold(&cp), fold(&cp));
    }
}
