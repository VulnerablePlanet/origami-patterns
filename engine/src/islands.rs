//! Dibujos cerrados que no tocan el resto: un círculo o un óvalo en medio de la hoja.
//!
//! Dejan una cara con un agujero, y las caras del motor son un solo ciclo. Se unen a lo que los
//! rodea con dos tramos sin plegar, uno desde su punto más a la izquierda y otro desde el más a
//! la derecha, en horizontal hasta lo primero que haya. Con eso ninguna cara queda con agujeros:
//! por la izquierda siempre se llega al borde sin pasar por donde se llega por la derecha.

use crate::planar::{Segment, SegmentAssignment};

type P = (f64, f64);

/// A esta distancia, relativa a la hoja, dos trazos se tocan.
const TOUCH: f64 = 1e-10;
/// A esta distancia de un extremo, relativa a la hoja, un tramo acaba en él.
const AT_END: f64 = 1e-7;

/// Los tramos que faltan para que todo `segments` cuelgue de `border`. Vacío si no falta ninguno.
pub fn island_links(border: &[P], segments: &[Segment]) -> Vec<Segment> {
    let n = segments.len();
    let sides: Vec<(P, P)> =
        (0..border.len()).map(|i| (border[i], border[(i + 1) % border.len()])).collect();
    let size = border.iter().flat_map(|p| [p.0.abs(), p.1.abs()]).fold(0.0, f64::max);
    let touch = TOUCH * size;

    // Quién toca a quién; el borde es el grupo `n`.
    let mut group: Vec<usize> = (0..=n).collect();
    fn find(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let lines: Vec<(P, P)> = segments.iter().map(|s| (s.p1, s.p2)).collect();
    for i in 0..n {
        for j in i + 1..n {
            if find(&mut group, i) != find(&mut group, j) && touching(lines[i], lines[j], touch) {
                let (a, b) = (find(&mut group, i), find(&mut group, j));
                group[a.min(b)] = a.max(b);
            }
        }
        if sides.iter().any(|&s| touching(lines[i], s, touch)) {
            let (a, b) = (find(&mut group, i), find(&mut group, n));
            group[a.min(b)] = a.max(b);
        }
    }
    let outside = find(&mut group, n);
    let groups: Vec<usize> = (0..n).map(|i| find(&mut group, i)).collect();
    let mut islands = groups.clone();
    islands.sort_unstable();
    islands.dedup();
    islands.retain(|&g| g != outside);

    let mut links = Vec::new();
    for island in islands {
        for sign in [-1.0, 1.0] {
            let tip = (0..n)
                .filter(|&i| groups[i] == island)
                .flat_map(|i| [lines[i].0, lines[i].1])
                .max_by(|p, q| (sign * p.0).total_cmp(&(sign * q.0)).then(p.1.total_cmp(&q.1)))
                .expect("la isla tiene trazos");
            let others = (0..n).filter(|&i| groups[i] != island).map(|i| lines[i]);
            let hit = others
                .chain(sides.iter().copied())
                .filter_map(|line| first_hit(tip, sign, line, AT_END * size))
                .min_by(|p, q| (p.0 - tip.0).abs().total_cmp(&(q.0 - tip.0).abs()));
            links.extend(hit.map(|to| Segment {
                p1: tip,
                p2: to,
                assignment: SegmentAssignment::Unfolded,
            }));
        }
    }
    links
}

/// Dónde toca la semirrecta horizontal que sale de `from` hacia `sign` al tramo `line`.
fn first_hit(from: P, sign: f64, line: (P, P), at_end: f64) -> Option<P> {
    let (a, b) = line;
    let ahead = |p: &P| sign * (p.0 - from.0) > at_end;
    let (lo, hi) = (a.1.min(b.1), a.1.max(b.1));
    if from.1 < lo - at_end || from.1 > hi + at_end {
        return None;
    }
    // Un extremo a la misma altura: se acaba justo en él.
    let level = [a, b].into_iter().filter(|p| (p.1 - from.1).abs() <= at_end).filter(ahead);
    let end = level.min_by(|p, q| (p.0 - from.0).abs().total_cmp(&(q.0 - from.0).abs()));
    if end.is_some() || hi - lo <= at_end {
        return end;
    }
    let t = ((from.1 - a.1) / (b.1 - a.1)).clamp(0.0, 1.0);
    let p = (a.0 + t * (b.0 - a.0), from.1);
    let near = |e: P| (e.0 - p.0).hypot(e.1 - p.1) <= at_end;
    let p = if near(a) {
        a
    } else if near(b) {
        b
    } else {
        p
    };
    ahead(&p).then_some(p)
}

fn touching(s: (P, P), t: (P, P), tolerance: f64) -> bool {
    let apart = |a: f64, b: f64, c: f64, d: f64| {
        a.max(b) + tolerance < c.min(d) || c.max(d) + tolerance < a.min(b)
    };
    if apart(s.0 .0, s.1 .0, t.0 .0, t.1 .0) || apart(s.0 .1, s.1 .1, t.0 .1, t.1 .1) {
        return false;
    }
    let cross = |o: P, a: P, b: P| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let (d1, d2) = (cross(t.0, t.1, s.0), cross(t.0, t.1, s.1));
    let (d3, d4) = (cross(s.0, s.1, t.0), cross(s.0, s.1, t.1));
    (d1 * d2 < 0.0 && d3 * d4 < 0.0)
        || from_segment(s.0, t) <= tolerance
        || from_segment(s.1, t) <= tolerance
        || from_segment(t.0, s) <= tolerance
        || from_segment(t.1, s) <= tolerance
}

fn from_segment(p: P, (a, b): (P, P)) -> f64 {
    let d = (b.0 - a.0, b.1 - a.1);
    let l2 = d.0 * d.0 + d.1 * d.1;
    let t =
        if l2 > 0.0 { (((p.0 - a.0) * d.0 + (p.1 - a.1) * d.1) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - t * d.0).hypot(p.1 - a.1 - t * d.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cp::{CreaseAssignment, CreasePattern};
    use crate::planar::{planarize_with_border, PlanarError};

    const SHEET: [P; 4] = [(0.0, 0.0), (3.0, 0.0), (3.0, 2.0), (0.0, 2.0)];

    fn oval(center: P, half: P, sides: usize) -> Vec<Segment> {
        let at = |k: usize| {
            let a = std::f64::consts::TAU * (k % sides) as f64 / sides as f64;
            (center.0 + half.0 * a.cos(), center.1 + half.1 * a.sin())
        };
        (0..sides).map(|k| Segment::mountain(at(k), at(k + 1))).collect()
    }

    fn joined(segments: &[Segment]) -> Result<CreasePattern, PlanarError> {
        let mut all = segments.to_vec();
        all.extend(island_links(&SHEET, segments));
        planarize_with_border(&SHEET, &all)
    }

    #[test]
    fn an_oval_in_the_middle_of_the_sheet_becomes_a_pattern() {
        let ring = oval((1.5, 1.0), (1.0, 0.6), 24);
        assert!(matches!(planarize_with_border(&SHEET, &ring), Err(PlanarError::Disconnected)));
        let cp = joined(&ring).expect("con los tramos auxiliares, sí");
        // La de dentro y la de fuera partida en dos.
        assert_eq!(cp.faces.len(), 3);
        let count = |a| cp.creases.iter().filter(|c| c.assignment == a).count();
        assert_eq!((count(CreaseAssignment::Mountain), count(CreaseAssignment::Flat)), (24, 2));
    }

    #[test]
    fn what_already_hangs_from_the_border_needs_nothing() {
        let line = [Segment::valley((1.0, 0.0), (1.0, 2.0))];
        assert!(island_links(&SHEET, &line).is_empty());
        assert!(island_links(&SHEET, &[]).is_empty());
        // Un óvalo que toca un pliegue tampoco.
        let mut both = oval((1.5, 1.0), (0.5, 0.5), 16);
        both.extend(line);
        assert!(island_links(&SHEET, &both).is_empty());
    }

    #[test]
    fn nested_and_neighbouring_ovals_all_get_joined() {
        let mut rings = Vec::new();
        for k in 1..=4 {
            let k = f64::from(k) / 4.0;
            rings.extend(oval((0.8, 1.0), (0.6 * k, 0.8 * k), 16));
            rings.extend(oval((2.2, 1.0), (0.6 * k, 0.8 * k), 16));
        }
        // Y un pliegue de borde a borde entre los dos grupos, con el que tropiezan los tramos.
        rings.push(Segment::valley((1.4, 0.0), (1.6, 2.0)));
        let cp = joined(&rings).expect("todos unidos");
        assert_eq!(cp.faces.len(), 2 + 2 * (4 + 4));
    }

    /// Islas sueltas en cualquier sitio: con los tramos, siempre sale un patrón válido.
    #[test]
    fn scattered_islands_never_leave_a_broken_face() {
        let mut seed = 7u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 10_000) as f64 / 10_000.0
        };
        for round in 0..300 {
            let mut placed: Vec<(P, f64)> = Vec::new();
            let mut rings = Vec::new();
            for _ in 0..12 {
                let (c, r) = ((0.2 + 2.6 * next(), 0.2 + 1.6 * next()), 0.05 + 0.12 * next());
                if placed.iter().all(|(o, s)| (o.0 - c.0).hypot(o.1 - c.1) > r + s + 0.01) {
                    placed.push((c, r));
                    rings.extend(oval(c, (r, 0.7 * r), 3 + (next() * 9.0) as usize));
                }
            }
            let cp = joined(&rings).unwrap_or_else(|e| panic!("ronda {round}: {e}"));
            assert_eq!(cp.faces.len(), 1 + 2 * placed.len(), "ronda {round}");
        }
    }
}
