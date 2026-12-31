//! Pliegues curvos: cadenas de tramos cortos que giran poco a poco.
//!
//! Ninguno de sus puntos pliega plano (solo tienen dos pliegues, y no en línea), y no es un error:
//! el papel se curva a los dos lados. Un quiebro suelto sí lo es, así que hacen falta varios
//! seguidos.

use crate::cp::CreasePattern;

/// Giro máximo, en radianes, entre dos tramos de una curva: el de un hexágono.
const MAX_TURN: f64 = std::f64::consts::FRAC_PI_3 + 1e-6;
/// Puntos seguidos que hacen una curva.
const MIN_POINTS: usize = 3;

/// Por cada vértice, si es un punto de un pliegue curvo.
pub fn curve_points(cp: &CreasePattern) -> Vec<bool> {
    let mut near: Vec<Vec<(usize, usize)>> = vec![Vec::new(); cp.vertices.len()];
    for (i, c) in cp.creases.iter().enumerate().filter(|(_, c)| c.assignment.is_fold()) {
        if c.v0 < near.len() && c.v1 < near.len() {
            near[c.v0].push((c.v1, i));
            near[c.v1].push((c.v0, i));
        }
    }
    let bends = |v: usize| {
        let [(a, i), (b, j)] = near[v][..] else { return false };
        let at = |k: usize| cp.vertices[k].position;
        let turn = (at(v) - at(a)).angle(&(at(b) - at(v)));
        !cp.vertices[v].is_boundary
            && cp.creases[i].assignment == cp.creases[j].assignment
            && turn <= MAX_TURN
    };
    let mut curve: Vec<bool> = (0..near.len()).map(bends).collect();
    let mut seen = vec![false; near.len()];
    for start in 0..near.len() {
        if !curve[start] || seen[start] {
            continue;
        }
        let (mut chain, mut pending) = (Vec::new(), vec![start]);
        while let Some(v) = pending.pop() {
            if curve[v] && !seen[v] {
                seen[v] = true;
                chain.push(v);
                pending.extend(near[v].iter().map(|&(k, _)| k));
            }
        }
        if chain.len() < MIN_POINTS {
            for v in chain {
                curve[v] = false;
            }
        }
    }
    curve
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planar::{planarize_with_border, Segment};

    const SHEET: [(f64, f64); 4] = [(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)];

    fn along(points: &[(f64, f64)]) -> Vec<Segment> {
        points.windows(2).map(|w| Segment::mountain(w[0], w[1])).collect()
    }

    fn count(segments: &[Segment]) -> usize {
        let cp = planarize_with_border(&SHEET, segments).unwrap();
        curve_points(&cp).into_iter().filter(|&c| c).count()
    }

    #[test]
    fn an_arc_is_a_curve() {
        assert_eq!(count(&along(&[(0.0, 2.0), (2.0, 3.0), (4.0, 3.5), (6.0, 3.0), (8.0, 2.0)])), 3);
    }

    /// Un pliegue mal alineado tiene un quiebro o dos: es un error y se sigue marcando.
    #[test]
    fn a_kink_is_not_a_curve() {
        assert_eq!(count(&along(&[(0.0, 4.0), (4.0, 4.1), (8.0, 4.0)])), 0);
        assert_eq!(count(&along(&[(0.0, 4.0), (3.0, 4.2), (5.0, 4.2), (8.0, 4.0)])), 0);
    }

    #[test]
    fn a_zigzag_and_a_crossing_are_not_a_curve() {
        assert_eq!(count(&along(&[(0.0, 2.0), (2.0, 6.0), (4.0, 2.0), (6.0, 6.0), (8.0, 2.0)])), 0);
        let mut cross = along(&[(0.0, 4.0), (8.0, 4.0)]);
        cross.extend(along(&[(4.0, 0.0), (4.0, 8.0)]));
        assert_eq!(count(&cross), 0);
    }
}
