//! Las líneas discontinuas que llegan hechas trozos: muchos programas, al guardar, sustituyen el
//! guion por cada raya dibujada aparte. Aquí vuelven a ser una línea, recta o curva.
//!
//! No basta con que dos trazos seguidos dejen un hueco: unos pliegues cortos en fila lo dejan
//! también. Un dibujo está hecho de rayas cuando las hay a montones, los huecos miden todos lo
//! mismo, son más cortos que la raya y en ellos no hay nada dibujado.

use std::collections::HashMap;

use crate::curves::{bounds, dist, from_segment, meet, sub, Drawn, P};

/// Lo mayor que puede ser una raya, relativo al dibujo.
const LONGEST_DASH: f64 = 0.04;
/// Lo mayor que puede ser un hueco respecto de la raya.
const WIDEST_GAP: f64 = 0.8;
/// Lo que puede torcerse la línea en un hueco: coseno de 15°.
const STRAIGHT: f64 = 0.966;
/// Con menos uniones no se puede hablar de una línea a rayas.
const FEWEST: usize = 12;
/// Lo que se aparta del dibujo la línea unida, relativo al dibujo: no se ve.
const SMOOTH: f64 = 1e-4;

/// Un trazo y cómo está pintado.
#[derive(Debug, Clone)]
pub(crate) struct Stroke<S> {
    pub drawn: Drawn,
    pub style: S,
}

/// Una raya, o varias ya unidas.
type Piece = Vec<P>;

/// Une las rayas sueltas de cada estilo. Devuelve cuántas líneas han salido.
pub(crate) fn join<S: Copy + PartialEq>(strokes: &mut Vec<Stroke<S>>) -> usize {
    let (lo, hi) = bounds(strokes.iter().flat_map(|s| s.drawn.points()));
    let extent = (hi.0 - lo.0).max(hi.1 - lo.1);
    if !extent.is_finite() || extent <= 0.0 {
        return 0;
    }
    let mut styles: Vec<S> = Vec::new();
    for s in strokes.iter() {
        if !styles.contains(&s.style) {
            styles.push(s.style);
        }
    }
    let mut joined: Vec<(Piece, S)> = Vec::new();
    let mut gap = 0.0f64;
    for style in styles {
        // Las rayas de este estilo, y lo que es demasiado largo para serlo.
        let mut dashes: Vec<Piece> = Vec::new();
        let mut rest: Vec<Drawn> = Vec::new();
        for s in strokes.iter().filter(|s| s.style == style) {
            let (short, long) = s.drawn.split_short(LONGEST_DASH * extent);
            dashes.extend(short);
            rest.push(long);
        }
        let others: Vec<(P, P)> = (strokes.iter().filter(|s| s.style != style))
            .flat_map(|s| s.drawn.lines.iter().copied())
            .collect();
        let Some((lines, width)) = chain(dashes, &others, extent) else { continue };
        gap = gap.max(width);
        joined.extend(lines.into_iter().map(|l| (simplify(&l, SMOOTH * extent), style)));
        let mut rest = rest.into_iter();
        for s in strokes.iter_mut().filter(|s| s.style == style) {
            s.drawn = rest.next().unwrap_or_default();
        }
    }
    if joined.is_empty() {
        return 0;
    }
    close_ends(&mut joined, strokes, gap);
    let count = joined.len();
    strokes.extend(joined.into_iter().map(|(l, style)| Stroke {
        drawn: Drawn { lines: l.windows(2).map(|w| (w[0], w[1])).collect(), curves: Vec::new() },
        style,
    }));
    count
}

fn length(p: &[P]) -> f64 {
    p.windows(2).map(|w| dist(w[0], w[1])).sum()
}

fn unit(v: P) -> P {
    let l = v.0.hypot(v.1);
    if l > 0.0 {
        (v.0 / l, v.1 / l)
    } else {
        v
    }
}

fn dot(a: P, b: P) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

/// Una punta: dónde está y hacia dónde saldría la línea si siguiera.
fn tip(piece: &[P], end: usize) -> (P, P) {
    let n = piece.len();
    let (at, before) = if end == 0 { (piece[0], piece[1]) } else { (piece[n - 1], piece[n - 2]) };
    (at, unit(sub(at, before)))
}

/// Casillas del tamaño de la búsqueda, para no comparar todas las puntas con todas.
struct Nearby {
    cell: f64,
    map: HashMap<(i64, i64), Vec<usize>>,
}

impl Nearby {
    fn new(points: impl Iterator<Item = P>, cell: f64) -> Nearby {
        let mut map: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, p) in points.enumerate() {
            map.entry(Self::key(p, cell)).or_default().push(i);
        }
        Nearby { cell, map }
    }
    fn key(p: P, cell: f64) -> (i64, i64) {
        ((p.0 / cell).floor() as i64, (p.1 / cell).floor() as i64)
    }
    /// Los que pueden estar a una casilla o menos.
    fn around(&self, p: P) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = Self::key(p, self.cell);
        (x - 1..=x + 1)
            .flat_map(move |i| (y - 1..=y + 1).map(move |j| (i, j)))
            .filter_map(|k| self.map.get(&k))
            .flatten()
            .copied()
    }
}

/// Las líneas que salen de encadenar las rayas, y lo que mide el hueco. `None` = no son rayas.
fn chain(dashes: Vec<Piece>, others: &[(P, P)], extent: f64) -> Option<(Vec<Piece>, f64)> {
    // La punta `t` es el final `t % 2` de la raya `t / 2`.
    let tips: Vec<(P, P)> = dashes.iter().flat_map(|d| [tip(d, 0), tip(d, 1)]).collect();
    let lengths: Vec<f64> = dashes.iter().map(|d| length(d)).collect();
    let reach = WIDEST_GAP * LONGEST_DASH * extent;
    let nearby = Nearby::new(tips.iter().map(|t| t.0), reach);
    let touch = 1e-5 * extent;
    let mut best: Vec<Option<(f64, usize)>> = vec![None; tips.len()];
    for (i, &(p, out)) in tips.iter().enumerate() {
        for j in nearby.around(p).filter(|j| j / 2 != i / 2) {
            let (q, back) = tips[j];
            let gap = dist(p, q);
            let across = unit(sub(q, p));
            let fits = gap > touch
                && gap <= WIDEST_GAP * lengths[i / 2].max(lengths[j / 2])
                && dot(out, across) >= STRAIGHT
                && dot(back, across) <= -STRAIGHT;
            if fits && best[i].is_none_or(|b| (gap, j) < b) {
                best[i] = Some((gap, j));
            }
        }
    }
    let mut links: Vec<(f64, usize, usize)> = (0..tips.len())
        .filter_map(|i| best[i].map(|(gap, j)| (gap, i, j)))
        .filter(|&(_, i, j)| i < j && best[j].is_some_and(|b| b.1 == i))
        .collect();
    if links.len() < FEWEST {
        return None;
    }
    links.sort_by(|a, b| a.0.total_cmp(&b.0));
    let gap = links[links.len() / 2].0;
    let total = links.len();
    links.retain(|l| (l.0 - gap).abs() <= 0.25 * gap);
    let empty = |&(_, i, j): &(f64, usize, usize)| {
        let (p, q) = (tips[i].0, tips[j].0);
        let mid = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
        let way = unit(sub(q, p));
        !others.iter().any(|&(a, b)| {
            dot(unit(sub(b, a)), way).abs() >= STRAIGHT && from_segment(mid, a, b).0 <= 0.1 * gap
        })
    };
    // Regulares, vacíos y mayoría: la mitad de las rayas, al menos, sigue en otra.
    let regular = links.len() * 4 >= total * 3;
    links.retain(empty);
    if !regular || links.len() < FEWEST || links.len() * 2 < dashes.len() {
        return None;
    }

    let mut next: Vec<Option<usize>> = vec![None; tips.len()];
    for &(_, i, j) in &links {
        (next[i], next[j]) = (Some(j), Some(i));
    }
    let mut used = vec![false; dashes.len()];
    let mut lines = Vec::new();
    // Primero las que tienen una punta libre; lo que quede son líneas cerradas.
    let starts = (0..tips.len()).filter(|&t| next[t].is_none()).chain(0..tips.len());
    for start in starts.collect::<Vec<_>>() {
        if used[start / 2] {
            continue;
        }
        let (mut line, mut enter) = (Piece::new(), start);
        loop {
            used[enter / 2] = true;
            let dash = &dashes[enter / 2];
            if enter % 2 == 0 {
                line.extend(dash.iter().copied());
            } else {
                line.extend(dash.iter().rev().copied());
            }
            match next[enter ^ 1] {
                Some(t) if !used[t / 2] => enter = t,
                Some(t) if t == start => {
                    line.push(line[0]);
                    break;
                }
                _ => break,
            }
        }
        // El resto de raya que sobra en una esquina no es una línea.
        if length(&line) > 1.25 * gap {
            lines.push(line);
        }
    }
    Some((lines, gap))
}

/// Una línea a rayas puede acabar en hueco, y entonces se queda corta: llega hasta lo que tiene
/// delante, si está a un hueco. Primero las que están más cerca, que son a su vez el sitio al que
/// llegan las demás.
fn close_ends<S>(joined: &mut [(Piece, S)], strokes: &[Stroke<S>], gap: f64) {
    let fixed: Vec<(P, P)> = strokes.iter().flat_map(|s| s.drawn.lines.iter().copied()).collect();
    // Las puntas que ya coinciden van juntas. Dos solas pueden quedarse cortas a la vez; tres o
    // más son un vértice.
    let same = 0.05 * gap;
    let tips = |joined: &[(Piece, S)]| -> Vec<(usize, usize, P)> {
        (0..joined.len())
            .flat_map(|i| [(i, 0, tip(&joined[i].0, 0).0), (i, 1, tip(&joined[i].0, 1).0)])
            .collect()
    };
    let together = |joined: &[(Piece, S)], p: P, reach: f64| -> Vec<(usize, usize, P)> {
        tips(joined).into_iter().filter(|t| dist(t.2, p) <= reach).collect()
    };
    let put = |joined: &mut [(Piece, S)], i: usize, end: usize, q: P| {
        let line = &mut joined[i].0;
        let at = if end == 0 { 0 } else { line.len() - 1 };
        line[at] = q;
    };
    let mut closed = vec![[false; 2]; joined.len()];
    for (i, end, p) in tips(joined) {
        closed[i][end] = together(joined, p, same).len() > 2;
    }
    for reach in [0.05, 0.35, 0.7, 1.0, 1.3].map(|k| k * gap) {
        for i in 0..joined.len() {
            for end in 0..2 {
                if closed[i][end] {
                    continue;
                }
                let p = tip(&joined[i].0, end).0;
                let mates = together(joined, p, same);
                if let Some(q) = reached(joined, (i, end), &fixed, reach, same) {
                    for (j, e, _) in mates {
                        put(joined, j, e, q);
                        closed[j][e] = true;
                    }
                }
            }
        }
    }
    // Lo que queda a menos de medio hueco de un vértice es ese vértice: el de más puntas.
    for (i, end, p) in tips(joined) {
        let alone = together(joined, p, 1e-3 * gap).len();
        let busier = (together(joined, p, 0.5 * gap).into_iter())
            .map(|t| (together(joined, t.2, 1e-3 * gap).len(), t.2))
            .filter(|t| t.0 > alone)
            .max_by_key(|t| t.0);
        if let Some((_, q)) = busier {
            put(joined, i, end, q);
        }
    }
}

/// Adónde llega la punta `end` de la línea `i` sin alargarse más de `reach`. Las líneas que
/// acaban donde ella, a menos de `same`, no le sirven de destino.
fn reached<S>(
    joined: &[(Piece, S)],
    (i, end): (usize, usize),
    fixed: &[(P, P)],
    reach: f64,
    same: f64,
) -> Option<P> {
    let (p, out) = tip(&joined[i].0, end);
    let rest = || joined.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, l)| &l.0);
    let near = |a: P, b: P| meet(bounds([a, b]), (p, p), reach);
    let lines = || {
        (rest().flat_map(|l| l.windows(2).map(|w| (w[0], w[1]))))
            .chain(fixed.iter().copied())
            .filter(|l| near(l.0, l.1))
    };
    // Una punta vecina que le cae delante; si no, la línea contra la que choca.
    let ahead = |q: P| {
        let d = dist(p, q);
        d > same && d <= reach && dot(out, unit(sub(q, p))) >= 0.9
    };
    let corner = (lines().flat_map(|l| [l.0, l.1]))
        .filter(|q| ahead(*q))
        .min_by(|a, b| dist(p, *a).total_cmp(&dist(p, *b)));
    if corner.is_some() {
        return corner;
    }
    let wall = (lines().filter_map(|(a, b)| ray(p, out, a, b)))
        .filter(|d| *d > same)
        .min_by(f64::total_cmp);
    // Dos líneas que se quedan cortas en la misma esquina se ven la una a la otra.
    let meeting = || {
        rest()
            .flat_map(|l| [tip(l, 0), tip(l, 1)])
            .filter(|(q, _)| dist(p, *q) > same && dist(p, *q) <= 2.0 * reach)
            .filter_map(|(q, way)| ray(p, out, q, (q.0 + reach * way.0, q.1 + reach * way.1)))
            .min_by(f64::total_cmp)
    };
    (wall.filter(|d| *d <= reach))
        .or_else(|| meeting().filter(|d| *d <= reach))
        .map(|d| (p.0 + d * out.0, p.1 + d * out.1))
}

/// A qué distancia de `p`, yendo hacia `way`, está el segmento `ab`.
pub(crate) fn ray(p: P, way: P, a: P, b: P) -> Option<f64> {
    let (v, w) = (sub(b, a), sub(a, p));
    let k = way.0 * v.1 - way.1 * v.0;
    if k.abs() <= 1e-9 * v.0.hypot(v.1) {
        return None;
    }
    let (d, s) = ((w.0 * v.1 - w.1 * v.0) / k, (w.0 * way.1 - w.1 * way.0) / k);
    (d >= 0.0 && (-1e-9..=1.0 + 1e-9).contains(&s)).then_some(d)
}

/// La línea sin los puntos que sobran (Douglas-Peucker).
fn simplify(line: &[P], tol: f64) -> Piece {
    let mut keep = vec![false; line.len()];
    let last = line.len() - 1;
    (keep[0], keep[last]) = (true, true);
    let mut pending = vec![(0, last)];
    while let Some((a, b)) = pending.pop() {
        let far = (a + 1..b)
            .map(|i| (from_segment(line[i], line[a], line[b]).0, i))
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, i)) = far.filter(|f| f.0 > tol) {
            keep[i] = true;
            pending.extend([(a, i), (i, b)]);
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}
