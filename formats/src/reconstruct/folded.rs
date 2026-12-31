//! La hoja doblada, para saber qué cae sobre qué.
//!
//! Cada cara se lleva a su sitio reflejándola por los pliegues que la separan de una cara fija.
//! Lo que el autor dobló junto cae junto; con el error de la imagen queda a décimas de píxel, y
//! eso para el orden de capas es un choque. [`Folded::coincidences`] encuentra esos casi, y
//! [`Folded::pull`] dice cómo mover los vértices para que dejen de ser casi.

use super::trace::{along, cross, dist, dot, normal, sub, P};
use engine::cp::CreasePattern;
use std::collections::{BTreeMap, VecDeque};

pub(super) struct Folded {
    /// Pliegues que cruza cada cara desde la fija, el más cercano a la fija primero.
    chains: Vec<Vec<(usize, usize)>>,
    /// Una cara de cada vértice, la más cercana a la fija.
    face_of: Vec<usize>,
    edges: Vec<(usize, usize)>,
}

/// El vértice `v` cae en la recta del tramo `a`–`b`, con la hoja doblada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Coincidence {
    pub v: usize,
    pub a: usize,
    pub b: usize,
}

impl Folded {
    /// `cp` trae sus caras. `None` si no son una sola hoja.
    pub fn new(cp: &CreasePattern) -> Option<Folded> {
        let mut sides: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (f, face) in cp.faces.iter().enumerate() {
            let n = face.vertices.len();
            for i in 0..n {
                let (a, b) = (face.vertices[i], face.vertices[(i + 1) % n]);
                sides.entry((a.min(b), a.max(b))).or_default().push(f);
            }
        }
        let edges: Vec<(usize, usize)> = cp.creases.iter().map(|c| (c.v0, c.v1)).collect();
        let mut near: Vec<Vec<(usize, (usize, usize))>> = vec![Vec::new(); cp.faces.len()];
        for c in cp.creases.iter().filter(|c| c.assignment.is_fold()) {
            if let Some([f, g]) = sides.get(&(c.v0.min(c.v1), c.v0.max(c.v1))).map(|v| &v[..]) {
                near[*f].push((*g, (c.v0, c.v1)));
                near[*g].push((*f, (c.v0, c.v1)));
            }
        }
        // La cara con más vecinas hace de centro: las cadenas salen más cortas.
        let root = (0..near.len()).max_by_key(|&f| (near[f].len(), usize::MAX - f))?;
        let mut chains: Vec<Option<Vec<(usize, usize)>>> = vec![None; near.len()];
        let mut face_of = vec![usize::MAX; cp.vertices.len()];
        chains[root] = Some(Vec::new());
        let mut pending = VecDeque::from([root]);
        while let Some(f) = pending.pop_front() {
            for &v in &cp.faces[f].vertices {
                if face_of[v] == usize::MAX {
                    face_of[v] = f;
                }
            }
            for &(g, crease) in &near[f] {
                if chains[g].is_none() {
                    let mut chain = chains[f].clone().expect("ya visitada");
                    chain.push(crease);
                    chains[g] = Some(chain);
                    pending.push_back(g);
                }
            }
        }
        let chains = chains.into_iter().collect::<Option<Vec<_>>>()?;
        (!face_of.contains(&usize::MAX)).then_some(Folded { chains, face_of, edges })
    }

    /// Dónde cae cada vértice.
    pub fn positions(&self, at: &[P]) -> Vec<P> {
        (0..self.face_of.len()).map(|v| self.track(at, v).pop().expect("al menos él")).collect()
    }

    /// El vértice y sus reflejos sucesivos, hasta su sitio en la hoja doblada.
    fn track(&self, at: &[P], v: usize) -> Vec<P> {
        let mut out = vec![at[v]];
        for &(p, q) in self.chains[self.face_of[v]].iter().rev() {
            let (n, _) = line(at, p, q);
            let x = *out.last().expect("al menos él");
            out.push(along(x, n, -2.0 * dot(n, sub(x, at[p]))));
        }
        out
    }

    /// Los vértices que caen a menos de `reach` de un tramo del que no son punta.
    pub fn coincidences(&self, at: &[P], reach: f64) -> Vec<Coincidence> {
        let place = self.positions(at);
        let mut order: Vec<usize> = (0..self.edges.len()).collect();
        let length = |e: usize| dist(place[self.edges[e].0], place[self.edges[e].1]);
        order.sort_by(|&e, &f| length(f).total_cmp(&length(e)).then(e.cmp(&f)));
        let mut by_x: Vec<usize> = (0..place.len()).collect();
        by_x.sort_by(|&v, &w| place[v].0.total_cmp(&place[w].0));
        let mut covered = vec![false; self.edges.len()];
        let mut edges_at: Vec<Vec<usize>> = vec![Vec::new(); place.len()];
        for (i, &(a, b)) in self.edges.iter().enumerate() {
            edges_at[a].push(i);
            edges_at[b].push(i);
        }
        let mut out = Vec::new();
        for e in order {
            let (a, b) = self.edges[e];
            let (p, q) = (place[a], place[b]);
            let l = dist(p, q);
            if covered[e] || l <= 2.0 * reach {
                continue;
            }
            let u = ((q.0 - p.0) / l, (q.1 - p.1) / l);
            let (lo, hi) = (p.0.min(q.0) - reach, p.0.max(q.0) + reach);
            let first = by_x.partition_point(|&v| place[v].0 < lo);
            let mut here = Vec::new();
            for &v in by_x[first..].iter().take_while(|&&v| place[v].0 <= hi) {
                let d = sub(place[v], p);
                let t = dot(d, u);
                if cross(u, d).abs() <= reach && t >= -reach && t <= l + reach {
                    here.push(v);
                }
            }
            // Un tramo con las dos puntas en este ya queda en su misma recta.
            let mut touched: Vec<usize> =
                here.iter().flat_map(|&v| edges_at[v].iter().copied()).collect();
            touched.sort_unstable();
            for w in touched.windows(2) {
                if w[0] == w[1] {
                    covered[w[0]] = true;
                }
            }
            out.extend(here.into_iter().filter(|&v| v != a && v != b).map(|v| Coincidence {
                v,
                a,
                b,
            }));
        }
        out
    }

    /// A qué distancia cae `c.v` de la recta de `c.a`–`c.b`, y lo que cambia al mover cada vértice.
    pub fn pull(&self, at: &[P], c: Coincidence, slopes: Option<&mut Vec<(usize, P)>>) -> f64 {
        let tracks = [c.v, c.a, c.b].map(|v| self.track(at, v));
        let [v, a, b] = [0, 1, 2].map(|i| *tracks[i].last().expect("al menos él"));
        let l = dist(a, b).max(1e-9);
        let u = ((b.0 - a.0) / l, (b.1 - a.1) / l);
        let n = normal(u);
        let off = dot(n, sub(v, a));
        let Some(out) = slopes else { return off };
        let t = dot(u, sub(v, a)) / l;
        let mut sum: BTreeMap<usize, P> = BTreeMap::new();
        let mut add = |k: usize, g: P| {
            let s = sum.entry(k).or_insert((0.0, 0.0));
            *s = (s.0 + g.0, s.1 + g.1);
        };
        for ((vertex, weight), track) in
            [(c.v, 1.0), (c.a, t - 1.0), (c.b, -t)].into_iter().zip(&tracks)
        {
            // Hacia atrás: de la hoja doblada a la extendida, pliegue a pliegue.
            let mut w = (weight * n.0, weight * n.1);
            for (i, &(p, q)) in self.chains[self.face_of[vertex]].iter().enumerate() {
                let x = track[track.len() - 2 - i];
                let (m, l) = line(at, p, q);
                let along_line = (m.1, -m.0);
                let d = sub(x, at[p]);
                let (high, s) = (dot(m, d), dot(along_line, d) / l);
                let (wn, wu) = (2.0 * dot(w, m), 2.0 * high * dot(w, along_line) / l);
                let (gp, gq) = ((1.0 - s) * wn - wu, s * wn + wu);
                add(p, (gp * m.0, gp * m.1));
                add(q, (gq * m.0, gq * m.1));
                w = along(w, m, -wn);
            }
            add(vertex, w);
        }
        out.clear();
        out.extend(sum);
        off
    }
}

/// Normal unitaria del pliegue `p`–`q`, y su largo.
fn line(at: &[P], p: usize, q: usize) -> (P, f64) {
    let d = sub(at[q], at[p]);
    let l = d.0.hypot(d.1).max(1e-9);
    (normal((d.0 / l, d.1 / l)), l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::planar::{planarize_with_border, Segment};

    /// Una hoja de 100 doblada en cuatro por líneas que no se cruzan en ángulo recto del todo.
    fn sheet() -> (Folded, Vec<P>) {
        let border = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        let lines = [
            Segment::mountain((0.0, 30.0), (100.0, 45.0)),
            Segment::mountain((40.0, 0.0), (35.0, 100.0)),
            Segment::mountain((0.0, 70.0), (60.0, 100.0)),
        ];
        let cp = planarize_with_border(&border, &lines).unwrap();
        let at = cp.vertices.iter().map(|v| (v.position.x, v.position.y)).collect();
        (Folded::new(&cp).unwrap(), at)
    }

    #[test]
    fn the_slopes_match_finite_differences() {
        let (folded, at) = sheet();
        let n = at.len();
        let mut checked = 0;
        for v in 0..n {
            for &(a, b) in &folded.edges {
                if v == a || v == b {
                    continue;
                }
                let c = Coincidence { v, a, b };
                let mut slopes = Vec::new();
                folded.pull(&at, c, Some(&mut slopes));
                let slopes: BTreeMap<usize, P> = slopes.into_iter().collect();
                for k in 0..n {
                    let g = slopes.get(&k).copied().unwrap_or((0.0, 0.0));
                    for (axis, expected) in [(0, g.0), (1, g.1)] {
                        let moved = |h: f64| {
                            let mut at = at.clone();
                            if axis == 0 {
                                at[k].0 += h;
                            } else {
                                at[k].1 += h;
                            }
                            folded.pull(&at, c, None)
                        };
                        let measured = (moved(1e-5) - moved(-1e-5)) / 2e-5;
                        assert!(
                            (measured - expected).abs() < 1e-5 * (1.0 + expected.abs()),
                            "{c:?}, vértice {k}, eje {axis}: {measured} y no {expected}"
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 1000);
    }

    /// En un libro doblado por la mitad las esquinas caen unas sobre otras.
    #[test]
    fn what_folds_together_is_found() {
        let border = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        let lines = [Segment::mountain((50.2, 0.0), (50.0, 100.0))];
        let cp = planarize_with_border(&border, &lines).unwrap();
        let at: Vec<P> = cp.vertices.iter().map(|v| (v.position.x, v.position.y)).collect();
        let folded = Folded::new(&cp).unwrap();
        let place = folded.positions(&at);
        let corner = |p: P| at.iter().position(|&q| q == p).unwrap();
        let (a, b) = (corner((0.0, 0.0)), corner((100.0, 0.0)));
        assert!(dist(place[a], place[b]) < 1.0, "{place:?}");
        let found = folded.coincidences(&at, 1.0);
        assert!(!found.is_empty());
        assert!(found.iter().all(|c| folded.pull(&at, *c, None).abs() <= 1.0));
    }
}
