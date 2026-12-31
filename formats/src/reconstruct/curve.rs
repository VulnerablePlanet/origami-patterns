//! Pliegues curvos: óvalos, círculos y arcos.
//!
//! El seguidor de rectas deja una curva hecha trocitos. Desde cada trocito se avanza por la tinta
//! ajustando la dirección y la curvatura con lo último recorrido; si el camino gira de verdad, es
//! una curva y se queda con todos los trocitos que tiene debajo.

use super::evidence::Ink;
use super::sheet::{from_segment, simplify_between};
use super::trace::{along, center, cross, dist, dot, fitted, normal, sub, Stroke, P};
use std::f64::consts::{PI, TAU};

/// Lados con los que se dibuja un óvalo entero.
const SIDES: usize = 48;
/// Avance, en píxeles.
const STEP: f64 = 2.0;
/// Giro mínimo, en radianes, para que un camino sea una curva y no una recta mal seguida.
const TURN: f64 = 0.6;

/// Lo que se puede apartar una curva de sus tramos, en píxeles.
const SMOOTH: f64 = 0.45;
/// Giro por largo, en radianes por píxel, a partir del cual un vértice es una esquina. En un arco
/// simplificado con error `e` no pasa de `8e`.
const CORNER: f64 = 5.0;

pub(super) struct Curve {
    /// Los vértices, en orden; si es cerrada, el primero no se repite al final.
    pub points: Vec<P>,
    pub closed: bool,
}

impl Curve {
    pub fn sides(&self) -> impl Iterator<Item = (P, P)> + '_ {
        let n = self.points.len();
        let last = if self.closed { n } else { n.saturating_sub(1) };
        (0..last).map(move |i| (self.points[i], self.points[(i + 1) % n]))
    }

    /// ¿Gira por igual en todas partes? Saltando de raya en raya es fácil doblar una esquina
    /// entre dos rectas sin notarlo: quedan tramos rectos mucho más largos que los de un arco.
    fn is_even(&self) -> bool {
        let length: f64 = self.sides().map(|(a, b)| dist(a, b)).sum();
        let longest = self.sides().map(|(a, b)| dist(a, b)).fold(0.0, f64::max);
        let turn = if self.closed { TAU } else { swept(&self.points) };
        longest <= 2.2 * (8.0 * SMOOTH * length / turn.max(1e-9)).sqrt()
    }

    pub fn distance(&self, p: P) -> f64 {
        self.sides().map(|(a, b)| from_segment(p, a, b)).fold(f64::INFINITY, f64::min)
    }
}

/// Hueco que se salta en una línea continua.
const SOLID_GAP: f64 = 2.5;

/// Las curvas del dibujo. Quita de `strokes` los trocitos que eran suyos.
pub(super) fn find(ink: &Ink, strokes: &mut Vec<Stroke>, width: f64) -> Vec<Curve> {
    let mut curves: Vec<Curve> = Vec::new();
    let mut sides: Vec<Stroke> = Vec::new();
    strokes.sort_by(|a, b| b.len().total_cmp(&a.len()));
    // Primero las continuas; si quedan muchos trozos cortos, puede haberlas a rayas.
    for gap in [SOLID_GAP, 2.5 * width + 6.0] {
        let short = strokes.iter().filter(|s| s.len() < 6.0 * width + 8.0).count();
        if gap > SOLID_GAP && short < 12 {
            break;
        }
        // Con pocos trocitos no se distingue un arco de dos o tres rectas seguidas.
        let enough = if gap > SOLID_GAP { 8 } else { 4 };
        let mut tried = vec![false; strokes.len()];
        let mut gone = vec![false; strokes.len()];
        for i in 0..strokes.len() {
            let s = &strokes[i];
            if tried[i] || s.len() < width + 3.0 || curves.iter().any(|c| covers(c, s, width)) {
                continue;
            }
            let Some((path, closed)) = walk(ink, s, width, gap) else {
                continue;
            };
            let Some(curve) = shape(&path, closed) else { continue };
            let own: Vec<usize> =
                (0..strokes.len()).filter(|&j| covers(&curve, &strokes[j], width)).collect();
            for &j in &own {
                tried[j] = true;
            }
            // Con pocos trocitos debajo, el camino se ha salido de una recta. Y a rayas, la tinta
            // tiene que cubrir la mitad.
            let inked: f64 = own.iter().map(|&j| strokes[j].len()).sum();
            let length: f64 = curve.sides().map(|(a, b)| dist(a, b)).sum();
            if own.len() < enough || inked <= 0.45 * length {
                continue;
            }
            let uneven = gap > SOLID_GAP && !curve.is_even();
            if uneven && !curve.closed {
                continue;
            }
            let others = (0..strokes.len()).filter(|j| !own.contains(j)).map(|j| &strokes[j]);
            if let Some(straight) = facets(ink, &curve, others, width) {
                sides.extend(straight);
                own.iter().for_each(|&j| gone[j] = true);
                continue;
            }
            if uneven {
                continue;
            }
            // De dos caminos por la misma tinta se queda el más largo.
            let shared = |a: &Curve, b: &Curve| {
                let near = a.points.iter().filter(|p| b.distance(**p) <= width / 2.0 + 2.2).count();
                near as f64 / a.points.len() as f64
            };
            curves.retain(|c| shared(c, &curve) < 0.7);
            if curves.iter().all(|c| shared(&curve, c) < 0.5) {
                curves.push(curve);
            }
        }
        let mut gone = gone.into_iter();
        strokes.retain(|s| {
            !gone.next().unwrap_or(false) && !curves.iter().any(|c| covers(c, s, width))
        });
    }
    strokes.extend(sides);
    curves
}

/// Los lados rectos de lo que parecía una curva y es un polígono con un vértice en cada línea que
/// lo cruza, como los anillos de un patrón de radios. `None` = es una curva de verdad.
fn facets<'a>(
    ink: &Ink,
    curve: &Curve,
    others: impl Iterator<Item = &'a Stroke>,
    width: f64,
) -> Option<Vec<Stroke>> {
    // Dónde la cruza algo, en orden.
    let long: Vec<&'a Stroke> = others.filter(|s| s.len() >= 4.0 * width + 8.0).collect();
    let mut cuts: Vec<(f64, Knot<'a>)> = Vec::new();
    for (i, (a, b)) in curve.sides().enumerate() {
        let d = sub(b, a);
        for &s in &long {
            let sine = cross(d, s.dir);
            if sine.abs() < 0.3 * d.0.hypot(d.1) {
                continue;
            }
            let r = sub(s.at, a);
            let (t, u) = (cross(r, s.dir) / sine, cross(r, d) / sine);
            let slack = 2.0 * width + 3.0;
            if (0.0..1.0).contains(&t) && u >= s.from - slack && u <= s.to + slack {
                cuts.push((i as f64 + t, (along(a, d, t), Some(s))));
            }
        }
    }
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut knots: Vec<Knot<'a>> = cuts.into_iter().map(|c| c.1).collect();
    if let (false, Some(&tip), Some(&end)) =
        (curve.closed, curve.points.first(), curve.points.last())
    {
        knots.insert(0, (tip, None));
        knots.push((end, None));
    }
    knots.dedup_by(|a, b| dist(a.0, b.0) <= 3.0);
    if curve.closed && knots.len() > 1 && dist(knots[0].0, knots[knots.len() - 1].0) <= 3.0 {
        knots.pop();
    }
    let m = knots.len();
    if m < 3 {
        return None;
    }
    let chords: Vec<(P, P)> = (0..if curve.closed { m } else { m - 1 })
        .map(|i| (knots[i].0, knots[(i + 1) % m].0))
        .collect();
    let n = chords.len();
    let turn = |i: usize, j: usize| {
        let (u, v) = (sub(chords[i].1, chords[i].0), sub(chords[j].1, chords[j].0));
        cross(u, v).atan2(dot(u, v)).abs()
    };
    let (mut straight, mut round) = (0, 0);
    let mut lines: Vec<Stroke> = Vec::new();
    for (i, &(p, q)) in chords.iter().enumerate() {
        let l = dist(p, q);
        let u = ((q.0 - p.0) / l, (q.1 - p.1) / l);
        // Lo que se abombaría un arco que gira lo mismo.
        let around = [i.checked_sub(1).or(curve.closed.then_some(n - 1)), Some((i + 1) % n)];
        let around = around.into_iter().flatten().filter(|&j| curve.closed || j.abs_diff(i) == 1);
        let bends: Vec<f64> = around.map(|j| turn(i, j)).collect();
        let bulge = l * bends.iter().sum::<f64>() / bends.len().max(1) as f64 / 8.0;
        let trim = (width / 2.0 + 1.5).min(0.25 * l);
        let steps = (l - 2.0 * trim).ceil().max(4.0) as usize;
        let seen: Vec<P> = (0..=steps)
            .filter_map(|k| {
                let at = along(p, u, trim + (l - 2.0 * trim) * k as f64 / steps as f64);
                match center(ink, width, at, normal(u)) {
                    Some((d, true)) => Some(along(at, normal(u), d)),
                    _ => None,
                }
            })
            .collect();
        let middle = along(p, u, l / 2.0);
        let in_middle = seen.iter().filter(|s| dist(**s, middle) < l / 5.0).count();
        if bulge >= CLEAR_BULGE {
            let bent = parabola(&seen, middle, u).map(|(_, _, c)| c.abs() * l * l / 4.0);
            let flat = in_middle > 0 && bent.is_some_and(|b| b < 0.4 * bulge);
            *(if flat { &mut straight } else { &mut round }) += 1;
        }
        let (at, dir) = if seen.len() >= 4 { fitted(&seen, u) } else { (middle, u) };
        lines.push(Stroke { at, dir, from: -l / 2.0, to: l / 2.0 });
    }
    if straight < 4 * round {
        return None;
    }
    // Los dos lados de un vértice y la línea que lo cruza pasan por el mismo punto.
    let corner = |k: usize| {
        let (p, across) = knots[k];
        let before = k.checked_sub(1).or(curve.closed.then_some(m - 1));
        let beside = [before, Some(k)].into_iter().flatten().filter_map(|i| lines.get(i));
        let at: Vec<P> = beside
            .filter_map(|side| match across {
                Some(s) => crossing(side, s),
                None => Some(side.point(side.locate(p).0)),
            })
            .filter(|&q| dist(q, p) <= width + 4.0)
            .collect();
        let sum = at.iter().fold((0.0, 0.0), |s, q| (s.0 + q.0, s.1 + q.1));
        let n = at.len() as f64;
        if at.is_empty() {
            p
        } else {
            (sum.0 / n, sum.1 / n)
        }
    };
    let corners: Vec<P> = (0..m).map(corner).collect();
    let side = |i: usize| {
        let (a, b) = (corners[i], corners[(i + 1) % m]);
        let l = dist(a, b);
        (l > 1.0).then(|| Stroke {
            at: a,
            dir: ((b.0 - a.0) / l, (b.1 - a.1) / l),
            from: 0.0,
            to: l,
        })
    };
    Some((0..n).filter_map(side).collect())
}

/// Un vértice de un polígono: dónde está y la línea que lo cruza.
type Knot<'a> = (P, Option<&'a Stroke>);

/// Donde se cortan las rectas de dos trazos.
fn crossing(s: &Stroke, o: &Stroke) -> Option<P> {
    let sine = cross(s.dir, o.dir);
    (sine.abs() > 0.1).then(|| s.point(cross(sub(o.at, s.at), o.dir) / sine))
}

/// Lo que tiene que abombarse un arco, en píxeles, para distinguirlo de una recta.
const CLEAR_BULGE: f64 = 0.6;

/// ¿Va el trazo por la curva de punta a punta? Un trocito recto se aparta de ella hasta salirse de
/// la tinta.
fn covers(curve: &Curve, s: &Stroke, width: f64) -> bool {
    [0.0, 0.25, 0.5, 0.75, 1.0]
        .iter()
        .all(|f| curve.distance(s.point(s.from + f * s.len())) <= width / 2.0 + 2.2)
}

/// El camino de la tinta que pasa por el trazo, y si vuelve al principio. `None` si va recto.
fn walk(ink: &Ink, s: &Stroke, width: f64, gap: f64) -> Option<(Vec<P>, bool)> {
    let middle = s.point(0.5 * (s.from + s.to));
    let (mut path, closed) = march(ink, middle, s, 1.0, width, gap);
    if !closed {
        let (back, _) = march(ink, middle, s, -1.0, width, gap);
        path = back.into_iter().rev().chain(path).collect();
    }
    (turning(&path) >= TURN).then_some((path, closed))
}

/// Cuánto cambia la dirección del camino, mirando de lejos para que el temblor no cuente.
fn turning(path: &[P]) -> f64 {
    let far: Vec<P> = path.iter().copied().step_by(6).collect();
    let (mut heading, mut low, mut high) = (0.0f64, 0.0f64, 0.0f64);
    for w in far.windows(3) {
        let (u, v) = (sub(w[1], w[0]), sub(w[2], w[1]));
        heading += cross(u, v).atan2(dot(u, v));
        (low, high) = (low.min(heading), high.max(heading));
    }
    high - low
}

/// Avanza desde `start` en el sentido `sign` del trazo. `true` = ha vuelto al principio.
fn march(ink: &Ink, start: P, s: &Stroke, sign: f64, width: f64, gap: f64) -> (Vec<P>, bool) {
    let mut u = (s.dir.0 * sign, s.dir.1 * sign);
    let mut p = start;
    let mut bend = 0.0f64;
    let mut seen: Vec<P> = Vec::new();
    let mut path = Vec::new();
    let (mut hole, mut blind) = (0.0, 0.0);
    let limit = 4 * (ink.width + ink.height);
    for k in 0..limit {
        let turn = bend * STEP;
        let ahead = along(along(p, u, STEP), normal(u), 0.5 * STEP * turn);
        let v = rotated(u, turn);
        match center(ink, width, ahead, normal(v)) {
            Some((d, true)) if d.abs() <= 1.2 => {
                (hole, blind) = (0.0, 0.0);
                seen.push(along(ahead, normal(v), d));
            }
            // Un cruce: se sigue como se iba.
            Some(_) => blind += STEP,
            None => hole += STEP,
        }
        if hole > gap || blind > 4.0 * width + 12.0 {
            break;
        }
        (p, u) = (ahead, v);
        // La dirección y la curvatura, de lo último recorrido.
        let window = if bend.abs() > 1e-6 { (0.7 / bend.abs()).clamp(10.0, 30.0) } else { 30.0 };
        let recent: Vec<P> =
            (seen.iter().rev().take_while(|q| dist(**q, p) <= window)).copied().collect();
        if recent.len() >= 4 && hole == 0.0 && blind == 0.0 {
            if let Some((off, slope, c)) = parabola(&recent, p, u) {
                p = along(p, normal(u), off);
                u = rotated(u, slope.atan());
                bend = 2.0 * c;
            }
        }
        // Una esquina no es una curva.
        if bend.abs() > 1.0 / (1.5 * width + 3.0) {
            break;
        }
        path.push(p);
        if k as f64 * STEP > 24.0 && dist(p, start) <= STEP && dot(u, s.dir) * sign > 0.8 {
            return (path, true);
        }
    }
    (path, false)
}

fn rotated(u: P, a: f64) -> P {
    let (s, c) = a.sin_cos();
    (u.0 * c - u.1 * s, u.0 * s + u.1 * c)
}

/// `y = a + b·x + c·x²` por mínimos cuadrados, con el origen en `p` y las `x` hacia `u`.
fn parabola(points: &[P], p: P, u: P) -> Option<(f64, f64, f64)> {
    let mut m = [[0.0f64; 4]; 3];
    let reach = points.iter().map(|q| dist(*q, p)).fold(1.0, f64::max);
    for q in points {
        let d = sub(*q, p);
        let (x, y) = (dot(d, u) / reach, cross(u, d));
        let row = [1.0, x, x * x];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            m[i][3] += row[i] * y;
        }
    }
    let [a, b, c] = solved(m)?;
    Some((a, b / reach, c / (reach * reach)))
}

/// Sistema lineal de `N` ecuaciones, con pivote. `M = N + 1`.
fn solved<const N: usize, const M: usize>(mut m: [[f64; M]; N]) -> Option<[f64; N]> {
    let size = m.iter().flatten().fold(0.0f64, |s, v| s.max(v.abs()));
    for i in 0..N {
        let best = (i..N).max_by(|&a, &b| m[a][i].abs().total_cmp(&m[b][i].abs()))?;
        m.swap(i, best);
        if m[i][i].abs() <= 1e-12 * size {
            return None;
        }
        let pivot = m[i];
        for (_, row) in m.iter_mut().enumerate().filter(|(r, _)| *r != i) {
            let f = row[i] / pivot[i];
            for (v, p) in row.iter_mut().zip(pivot) {
                *v -= f * p;
            }
        }
    }
    Some(std::array::from_fn(|i| m[i][N] / m[i][i]))
}

/// Del camino, temblón y con cientos de puntos, a los vértices de la curva.
fn shape(path: &[P], closed: bool) -> Option<Curve> {
    if path.len() < 8 {
        return None;
    }
    if closed || turning(path) > 0.8 * TAU {
        if let Some(oval) = Oval::fit(path) {
            let points = (0..SIDES).map(|k| oval.at(TAU * k as f64 / SIDES as f64)).collect();
            return Some(Curve { points, closed: true });
        }
    }
    // Suavizado, y solo los puntos que hacen falta.
    let n = path.len();
    let smooth: Vec<P> = (0..n)
        .map(|i| {
            let r = 2.min(if closed { 2 } else { i.min(n - 1 - i) });
            let around = (0..=2 * r).map(|k| path[(i + n + k - r) % n]);
            let sum = around.fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
            let m = (2 * r + 1) as f64;
            (sum.0 / m, sum.1 / m)
        })
        .collect();
    let mut keep = vec![0];
    if closed {
        // Un corte cualquiera, y el punto más lejano a él.
        let far = (0..n)
            .max_by(|&a, &b| dist(smooth[a], smooth[0]).total_cmp(&dist(smooth[b], smooth[0])))?;
        simplify_between(&smooth, 0, far, SMOOTH, &mut keep);
        keep.push(far);
        simplify_between(&smooth, far, n - 1, SMOOTH, &mut keep);
    } else {
        simplify_between(&smooth, 0, n - 1, SMOOTH, &mut keep);
        keep.push(n - 1);
    }
    let points: Vec<P> = keep.into_iter().map(|i| smooth[i]).collect();
    // En una curva el giro va repartido. Un vértice con mucho giro entre dos tramos largos es una
    // esquina entre dos rectas: la curva, si la hay, está a un lado u otro.
    let corner = |a: P, b: P, c: P| {
        let (u, v) = (sub(b, a), sub(c, b));
        cross(u, v).atan2(dot(u, v)).abs() * dist(a, b).min(dist(b, c)) > CORNER
    };
    let m = points.len();
    if closed && (0..m).all(|i| !corner(points[i], points[(i + 1) % m], points[(i + 2) % m])) {
        return (m >= 4).then_some(Curve { points, closed });
    }
    let mut cuts = vec![0];
    cuts.extend(
        (1..m.saturating_sub(1)).filter(|&i| corner(points[i - 1], points[i], points[i + 1])),
    );
    cuts.push(m - 1);
    let sweep = |w: &[usize]| swept(&points[w[0]..=w[1]]);
    let best = cuts.windows(2).max_by(|a, b| sweep(a).total_cmp(&sweep(b)))?;
    (best[1] - best[0] >= 3 && sweep(best) >= TURN)
        .then(|| Curve { points: points[best[0]..=best[1]].to_vec(), closed: false })
}

/// Lo que gira la línea en total, sin descontar los giros contrarios.
fn swept(points: &[P]) -> f64 {
    (points.windows(3))
        .map(|w| {
            let (u, v) = (sub(w[1], w[0]), sub(w[2], w[1]));
            cross(u, v).atan2(dot(u, v)).abs()
        })
        .sum()
}

/// Una elipse: centro, semiejes y el giro del primero.
struct Oval {
    center: P,
    radii: P,
    angle: f64,
}

impl Oval {
    fn at(&self, t: f64) -> P {
        let (s, c) = t.sin_cos();
        let q = rotated((self.radii.0 * c, self.radii.1 * s), self.angle);
        (self.center.0 + q.0, self.center.1 + q.1)
    }

    /// La que pasa por todos los puntos, si la hay.
    fn fit(points: &[P]) -> Option<Oval> {
        let n = points.len() as f64;
        let mean = points.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
        let size = points.iter().map(|p| dist(*p, mean)).fold(0.0, f64::max);
        // a·x² + b·xy + c·y² + d·x + e·y = 1, con las medidas a escala.
        let mut m = [[0.0f64; 6]; 5];
        for p in points {
            let (x, y) = ((p.0 - mean.0) / size, (p.1 - mean.1) / size);
            let row = [x * x, x * y, y * y, x, y];
            for i in 0..5 {
                for j in 0..5 {
                    m[i][j] += row[i] * row[j];
                }
                m[i][5] += row[i];
            }
        }
        let [a, b, c, d, e] = solved(m)?;
        let det = 4.0 * a * c - b * b;
        if det <= 1e-9 {
            return None;
        }
        let (x, y) = ((b * e - 2.0 * c * d) / det, (b * d - 2.0 * a * e) / det);
        let level = 1.0 + a * x * x + b * x * y + c * y * y;
        let mut angle = 0.5 * b.atan2(a - c);
        let along_axis = |t: f64| {
            let (s, co) = t.sin_cos();
            size * (level / (a * co * co + b * s * co + c * s * s)).sqrt()
        };
        let mut radii = (along_axis(angle), along_axis(angle + PI / 2.0));
        if !(radii.0.is_finite() && radii.1.is_finite()) || radii.0.min(radii.1) < 3.0 {
            return None;
        }
        // Casi un círculo es un círculo; casi derecho, derecho.
        if (radii.0 - radii.1).abs() <= 0.8 + 0.004 * radii.0 {
            let r = (radii.0 + radii.1) / 2.0;
            (radii, angle) = ((r, r), 0.0);
        } else {
            let level = (angle / (PI / 2.0)).round() * (PI / 2.0);
            if (angle - level).abs() < 0.02 {
                angle = level;
            }
        }
        let oval = Oval { center: (mean.0 + size * x, mean.1 + size * y), radii, angle };
        let outline = Curve {
            points: (0..96).map(|k| oval.at(TAU * f64::from(k) / 96.0)).collect(),
            closed: true,
        };
        let worst = points.iter().map(|p| outline.distance(*p)).fold(0.0, f64::max);
        (worst <= 1.2 + 0.003 * size).then_some(oval)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oval_through_its_own_points() {
        let wanted = Oval { center: (120.0, 80.0), radii: (90.0, 40.0), angle: 0.4 };
        let points: Vec<P> = (0..200).map(|k| wanted.at(TAU * f64::from(k) / 200.0)).collect();
        let found = Oval::fit(&points).unwrap();
        assert!(dist(found.center, wanted.center) < 1e-6);
        assert!((found.radii.0.max(found.radii.1) - 90.0).abs() < 1e-6);
        assert!((found.radii.0.min(found.radii.1) - 40.0).abs() < 1e-6);
    }

    #[test]
    fn a_square_is_not_an_oval() {
        let side = |a: P, b: P| (0..50).map(move |k| along(a, sub(b, a), f64::from(k) / 50.0));
        let c = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        let points: Vec<P> = (0..4).flat_map(|i| side(c[i], c[(i + 1) % 4])).collect();
        assert!(Oval::fit(&points).is_none());
    }
}
