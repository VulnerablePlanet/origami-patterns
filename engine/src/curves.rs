//! Pliegues curvos: cadenas de tramos cortos que giran poco a poco.
//!
//! Ninguno de sus puntos pliega plano (solo tienen dos pliegues, y no en línea), y no es un error:
//! el papel se curva a los dos lados. Un quiebro suelto sí lo es, así que hacen falta varios
//! seguidos.

use crate::cp::{CreaseAssignment, CreasePattern};

/// Giro máximo, en radianes, entre dos tramos de una curva: el de un hexágono.
const MAX_TURN: f64 = std::f64::consts::FRAC_PI_3 + 1e-6;
/// Con menos giro, en radianes, es una recta partida en trozos.
const MIN_TURN: f64 = 1e-3;
/// Puntos que giran, seguidos, que hacen una curva.
const MIN_POINTS: usize = 3;

/// Por cada vértice, si es un punto de un pliegue curvo o un cruce suyo con otros pliegues al que
/// solo le pueden fallar los ángulos. Los ángulos de un cruce dependen de en cuántos tramos se
/// partió la curva; un pliegue de menos o los colores cambiados, no.
pub fn curve_points(cp: &CreasePattern) -> Vec<bool> {
    let mut near: Vec<Vec<(usize, usize)>> = vec![Vec::new(); cp.vertices.len()];
    for (i, c) in cp.creases.iter().enumerate().filter(|(_, c)| c.assignment.is_fold()) {
        if c.v0 < near.len() && c.v1 < near.len() {
            near[c.v0].push((c.v1, i));
            near[c.v1].push((c.v0, i));
        }
    }
    let turn = |v: usize| {
        let [(a, _), (b, _)] = near[v][..] else { return 0.0 };
        let at = |k: usize| cp.vertices[k].position;
        (at(v) - at(a)).angle(&(at(b) - at(v)))
    };
    let passes = |v: usize| {
        let [(_, i), (_, j)] = near[v][..] else { return false };
        !cp.vertices[v].is_boundary
            && cp.creases[i].assignment == cp.creases[j].assignment
            && turn(v) <= MAX_TURN
    };
    let mut curve: Vec<bool> = (0..near.len()).map(passes).collect();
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
        if chain.iter().filter(|&&v| turn(v) >= MIN_TURN).count() < MIN_POINTS {
            for v in chain {
                curve[v] = false;
            }
        }
    }
    let crossed: Vec<usize> = (0..near.len())
        .filter(|&v| {
            let folds = near[v].len();
            let mountains = (near[v].iter())
                .filter(|&&(_, i)| cp.creases[i].assignment == CreaseAssignment::Mountain)
                .count();
            folds >= 4
                && !cp.vertices[v].is_boundary
                && (2 * mountains).abs_diff(folds) == 2
                && near[v].iter().filter(|&&(k, _)| curve[k]).count() >= 2
        })
        .collect();
    let mut on_crossing = vec![false; near.len()];
    for v in crossed {
        curve[v] = true;
        on_crossing[v] = true;
    }
    // Donde se juntan pliegues que van todos a cruces con curvas (el centro de un dibujo que las
    // repite) el papel tampoco queda plano. Un pliegue puede venir partido en trozos.
    let reaches_crossing = |from: usize, first: usize| {
        let (mut last, mut v) = (from, first);
        for _ in 0..near.len() {
            if on_crossing[v] || !passes(v) {
                break;
            }
            let [(a, _), (b, _)] = near[v][..] else { break };
            (last, v) = (v, if a == last { b } else { a });
        }
        on_crossing[v]
    };
    for v in 0..near.len() {
        let inside = !cp.vertices[v].is_boundary && near[v].len() >= 3;
        curve[v] |= inside && near[v].iter().all(|&(k, _)| reaches_crossing(v, k));
    }
    curve
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planar::{planarize_with_border, Segment};

    const SHEET: [(f64, f64); 4] = [(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)];

    /// GARANTIZA que donde un pliegue recto cruza uno curvo el vértice es de la curva: sus ángulos
    /// dependen de cómo se partió. Con los colores mal, o un pliegue de menos, el error sigue.
    #[test]
    fn a_crossing_belongs_to_the_curve_when_only_its_angles_fail() {
        let arc: Vec<(f64, f64)> =
            (0..=8).map(f64::from).map(|x| (x, 3.5 - (x - 4.0).powi(2) / 16.0)).collect();
        let marked = |spoke: &[Segment]| {
            let mut all = along(&arc);
            all.extend_from_slice(spoke);
            let cp = planarize_with_border(&SHEET, &all).unwrap();
            let at = |v: usize| (cp.vertices[v].position - nalgebra::Point2::new(4.0, 3.5)).norm();
            let v = (0..cp.vertices.len()).find(|&v| at(v) < 1e-9).expect("el cruce");
            curve_points(&cp)[v]
        };
        let (top, bottom) = ((4.0, 8.0), (4.0, 0.0));
        let cross = (4.0, 3.5);
        assert!(marked(&[Segment::mountain(bottom, cross), Segment::valley(cross, top)]));
        assert!(!marked(&[Segment::mountain(bottom, cross), Segment::mountain(cross, top)]));
        assert!(!marked(&[Segment::mountain(bottom, cross)]));
    }

    /// El centro de los radios que cruzan una curva cerrada no se marca; sin la curva, sí.
    #[test]
    fn the_hub_of_a_curved_pattern_is_not_an_error() {
        let at = |r: f64, k: usize| {
            let a = std::f64::consts::TAU * (k % 24) as f64 / 24.0;
            (4.0 + r * a.sin(), 4.0 + r * a.cos())
        };
        let ring: Vec<(f64, f64)> = (0..=24).map(|k| at(2.0, k)).collect();
        let hub = |ring: &[Segment], pieces: usize| {
            let mut all = ring.to_vec();
            for k in [0, 6, 12, 18] {
                let on = |i: usize| at(2.0 * i as f64 / pieces as f64, k);
                all.extend((0..pieces).map(|i| Segment::mountain(on(i), on(i + 1))));
                all.push(Segment::valley(at(2.0, k), at(4.0, k)));
            }
            let cp = planarize_with_border(&SHEET, &all).unwrap();
            let near =
                |v: usize| (cp.vertices[v].position - nalgebra::Point2::new(4.0, 4.0)).norm();
            let v = (0..cp.vertices.len()).find(|&v| near(v) < 1e-9).expect("el centro");
            curve_points(&cp)[v]
        };
        assert!(!hub(&[], 1));
        assert!(hub(&along(&ring), 1));
        assert!(hub(&along(&ring), 4), "con los radios partidos en trozos");
    }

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

    /// GARANTIZA que un pliegue recto partido en trozos, como los que se leen de una rejilla, no
    /// es una curva.
    #[test]
    fn a_straight_crease_in_pieces_is_not_a_curve() {
        let pieces: Vec<Segment> = (0..8)
            .map(|k| Segment::mountain((3.0, f64::from(k)), (3.0, f64::from(k + 1))))
            .collect();
        let cp = planarize_with_border(&SHEET, &pieces).expect("planariza");
        assert_eq!(cp.vertices.iter().filter(|v| !v.is_boundary).count(), 7);
        assert!(!curve_points(&cp).contains(&true));
        // Ni aunque tenga un quiebro, que sigue siendo un error.
        let kinked: Vec<(f64, f64)> =
            (0..9).map(|k| (3.0 + if k > 4 { 0.1 } else { 0.0 }, f64::from(k))).collect();
        assert_eq!(count(&along(&kinked)), 0);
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
