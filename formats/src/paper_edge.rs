//! El borde del papel de un dibujo que no lo trae marcado: su silueta.
//!
//! Un pliegue llega siempre al borde, así que en un dibujo al que le falta el papel quedan puntas
//! sueltas por fuera. Si no queda ninguna y las líneas de fuera cierran una vuelta, esa vuelta es
//! el papel, la haya pintado el autor como la haya pintado.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::curves::{bounds, cross_at, dist, from_segment, meet, sub, P};

/// La vuelta de fuera de unos segmentos.
pub(crate) struct Silhouette {
    /// Las esquinas en orden, sin repetir la primera.
    pub corners: Vec<P>,
    /// El segmento que dibuja cada lado: el que va de la esquina `i` a la siguiente.
    pub drawn_by: Vec<usize>,
    /// Lo que queda de cada segmento sin sus lados de fuera.
    pub inside: Vec<Vec<(P, P)>>,
}

/// Los puntos del dibujo; dos a menos de `tol` son el mismo.
struct Nodes {
    tol: f64,
    at: Vec<P>,
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl Nodes {
    fn id(&mut self, p: P) -> usize {
        let (x, y) = ((p.0 / self.tol).floor() as i64, (p.1 / self.tol).floor() as i64);
        let around = (x - 1..=x + 1).flat_map(|i| (y - 1..=y + 1).map(move |j| (i, j)));
        let near = (around.filter_map(|c| self.cells.get(&c)).flatten().copied())
            .filter(|&i| dist(self.at[i], p) <= self.tol)
            .min_by(|&a, &b| dist(self.at[a], p).total_cmp(&dist(self.at[b], p)));
        near.unwrap_or_else(|| {
            self.at.push(p);
            self.cells.entry((x, y)).or_default().push(self.at.len() - 1);
            self.at.len() - 1
        })
    }
}

/// Las parejas de segmentos que pueden tocarse.
fn close_pairs(segments: &[(P, P)], tol: f64) -> Vec<(usize, usize)> {
    let boxes: Vec<(P, P)> = segments.iter().map(|s| bounds([s.0, s.1])).collect();
    let mut order: Vec<usize> = (0..segments.len()).collect();
    order.sort_by(|&a, &b| boxes[a].0 .0.total_cmp(&boxes[b].0 .0));
    let mut out = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        for &j in &order[k + 1..] {
            if boxes[j].0 .0 > boxes[i].1 .0 + tol {
                break;
            }
            if meet(boxes[i], boxes[j], tol) {
                out.push((i, j));
            }
        }
    }
    out
}

/// ¿Se tocan?
fn touch(a: (P, P), b: (P, P), tol: f64) -> bool {
    cross_at(a.0, a.1, b.0, b.1).is_some()
        || [a.0, a.1].iter().any(|p| from_segment(*p, b.0, b.1).0 <= tol)
        || [b.0, b.1].iter().any(|p| from_segment(*p, a.0, a.1).0 <= tol)
}

/// A qué pieza suelta del dibujo pertenece cada segmento.
pub(crate) fn components(segments: &[(P, P)], tol: f64) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..segments.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (i, j) in close_pairs(segments, tol) {
        if touch(segments[i], segments[j], tol) {
            let (a, b) = (root(&mut parent, i), root(&mut parent, j));
            parent[a.max(b)] = a.min(b);
        }
    }
    (0..segments.len()).map(|i| root(&mut parent, i)).collect()
}

/// La silueta de la pieza mayor del dibujo. `None` si no es una vuelta simple: queda alguna punta
/// suelta por fuera o dos partes solo se tocan en un punto. Un lado dibujado varias veces es del
/// segmento que diga `first`.
pub(crate) fn silhouette(
    segments: &[(P, P)],
    tol: f64,
    first: impl Fn(usize) -> bool,
) -> Option<Silhouette> {
    let mut nodes = Nodes { tol, at: Vec::new(), cells: HashMap::new() };
    // Dónde se parte cada segmento, por su fracción.
    let mut stops: Vec<Vec<(f64, usize)>> =
        segments.iter().map(|s| vec![(0.0, nodes.id(s.0)), (1.0, nodes.id(s.1))]).collect();
    for (i, j) in close_pairs(segments, tol) {
        let (a, b) = (segments[i], segments[j]);
        let mut met = false;
        for (k, other, line) in [(i, b, a), (j, a, b)] {
            for p in [other.0, other.1] {
                let (d, t) = from_segment(p, line.0, line.1);
                if d <= tol {
                    stops[k].push((t, nodes.id(p)));
                    met = true;
                }
            }
        }
        if let Some((t, s, x)) = cross_at(a.0, a.1, b.0, b.1).filter(|_| !met) {
            let n = nodes.id(x);
            stops[i].push((t, n));
            stops[j].push((s, n));
        }
    }
    let mut pieces: Vec<Vec<(usize, usize)>> = Vec::with_capacity(segments.len());
    let mut edges: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (i, mut at) in stops.into_iter().enumerate() {
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        at.dedup_by_key(|s| s.1);
        let run: Vec<(usize, usize)> = at.windows(2).map(|w| (w[0].1, w[1].1)).collect();
        for &(a, b) in &run {
            let owner = edges.entry((a.min(b), a.max(b))).or_insert(i);
            if first(i) && !first(*owner) {
                *owner = i;
            }
        }
        pieces.push(run);
    }
    let mut next_to: Vec<Vec<usize>> = vec![Vec::new(); nodes.at.len()];
    for &(a, b) in edges.keys() {
        next_to[a].push(b);
        next_to[b].push(a);
    }

    let path = walk(&nodes.at, &next_to, largest(&nodes.at, &next_to)?)?;
    let sides: Vec<(usize, usize)> =
        (0..path.len()).map(|i| (path[i], path[(i + 1) % path.len()])).collect();
    let key = |&(a, b): &(usize, usize)| (a.min(b), a.max(b));
    let outer: HashSet<(usize, usize)> = sides.iter().map(key).collect();
    let inside = pieces
        .iter()
        .map(|run| {
            let mut kept: Vec<(usize, usize)> = Vec::new();
            for piece in run.iter().filter(|p| !outer.contains(&key(p))) {
                match kept.last_mut() {
                    Some(last) if last.1 == piece.0 => last.1 = piece.1,
                    _ => kept.push(*piece),
                }
            }
            kept.into_iter().map(|(a, b)| (nodes.at[a], nodes.at[b])).collect()
        })
        .collect();
    Some(Silhouette {
        corners: path.iter().map(|&n| nodes.at[n]).collect(),
        drawn_by: sides.iter().map(|s| edges[&key(s)]).collect(),
        inside,
    })
}

/// El punto más a la izquierda de la pieza más grande.
fn largest(at: &[P], next_to: &[Vec<usize>]) -> Option<usize> {
    let mut seen = vec![false; at.len()];
    let mut best: Option<(f64, usize)> = None;
    for start in 0..at.len() {
        if seen[start] || next_to[start].is_empty() {
            continue;
        }
        let (mut piece, mut i) = (vec![start], 0);
        seen[start] = true;
        while let Some(&n) = piece.get(i) {
            for &m in &next_to[n] {
                if !seen[m] {
                    seen[m] = true;
                    piece.push(m);
                }
            }
            i += 1;
        }
        let (lo, hi) = bounds(piece.iter().map(|&n| at[n]));
        let size = dist(lo, hi);
        let left = piece
            .into_iter()
            .min_by(|&a, &b| at[a].0.total_cmp(&at[b].0).then(at[a].1.total_cmp(&at[b].1)))?;
        if best.is_none_or(|b| size > b.0) {
            best = Some((size, left));
        }
    }
    best.map(|b| b.1)
}

/// La vuelta por fuera desde `start`, el punto más a la izquierda.
fn walk(at: &[P], next_to: &[Vec<usize>], start: usize) -> Option<Vec<usize>> {
    // Desde donde se viene, girando siempre al mismo lado, la primera salida es la de más afuera.
    let turn = |from: P, n: usize| {
        let back = from.1.atan2(from.0);
        (next_to[n].iter().copied()).min_by(|&a, &b| {
            let angle = |m: usize| {
                let v = sub(at[m], at[n]);
                let t = (v.1.atan2(v.0) - back).rem_euclid(std::f64::consts::TAU);
                if t <= 1e-12 {
                    std::f64::consts::TAU
                } else {
                    t
                }
            };
            angle(a).total_cmp(&angle(b)).then(a.cmp(&b))
        })
    };
    let (mut path, mut seen) = (vec![start], HashSet::from([start]));
    let mut n = turn((-1.0, 0.0), start)?;
    let mut last = start;
    while n != start {
        if !seen.insert(n) {
            return None;
        }
        path.push(n);
        let next = turn(sub(at[last], at[n]), n)?;
        (last, n) = (n, next);
    }
    (path.len() > 2).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [(P, P); 4] = [
        ((0.0, 0.0), (10.0, 0.0)),
        ((10.0, 0.0), (10.0, 10.0)),
        ((10.0, 10.0), (0.0, 10.0)),
        ((0.0, 10.0), (0.0, 0.0)),
    ];

    /// GARANTIZA que la silueta da la vuelta entera, con una esquina donde llega cada línea, y
    /// que lo de dentro no cambia.
    #[test]
    fn la_silueta_de_un_cuadrado_partido() {
        let mut lines = SQUARE.to_vec();
        lines.push(((4.0, 0.0), (4.0, 10.0)));
        lines.push(((0.0, 5.0), (10.0, 5.0)));
        let s = silhouette(&lines, 1e-3, |_| false).expect("cierra");
        assert_eq!(s.corners.len(), 8);
        assert_eq!(s.inside[4], vec![((4.0, 0.0), (4.0, 10.0))], "entera aunque la crucen");
        assert!(s.inside[..4].iter().all(Vec::is_empty));
        assert!(s.drawn_by.iter().all(|&i| i < 4));
    }

    /// GARANTIZA que con una punta suelta por fuera no se inventa un papel, y que una por dentro
    /// o un dibujo aparte no estorban.
    #[test]
    fn una_punta_por_fuera_no_deja_silueta() {
        let with = |l: (P, P)| silhouette(&[&SQUARE[..], &[l]].concat(), 1e-3, |_| false).is_some();
        assert!(!with(((5.0, 5.0), (15.0, 5.0))));
        assert!(with(((5.0, 5.0), (10.0, 5.0))));
        assert!(with(((20.0, 0.0), (21.0, 3.0))));
    }
}
