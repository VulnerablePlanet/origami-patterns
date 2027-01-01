//! Las curvas de un dibujo vectorial ([`crate::svg_import`], [`crate::pdf_import`]) como cadenas
//! de tramos rectos cortos, que es como el editor y el motor llevan un pliegue curvo.
//!
//! Todo llega como cúbicas de Bézier. Cada curva se parte donde la toca o la cruza otra línea, de
//! modo que ahí haya un vértice y ningún pliegue quede colgando, y entre medias en tramos que
//! giran lo mismo.
//!
//! No toda curva es un pliegue: las diminutas (la marca de un vértice) y las negras sueltas (un
//! logotipo, una firma) se dejan fuera, y quien importa lo dice.

use std::f64::consts::TAU;

pub(crate) type P = (f64, f64);
pub(crate) type Cubic = [P; 4];

/// Giro de cada tramo: 48 por vuelta.
const PIECE: f64 = TAU / 48.0;
/// En el contorno del papel, los mismos que el papel redondo del editor.
const OUTLINE_PIECE: f64 = TAU / editor_core::round::CIRCLE_SIDES as f64;
/// Giro de los pasos con que se sigue la curva antes de partirla.
const DENSE: f64 = TAU / 720.0;
/// Giro de golpe que es una esquina.
const CORNER: f64 = TAU / 36.0;
/// Distancia, relativa al dibujo, a la que un extremo toca una curva.
const TOUCH: f64 = 1e-3;
/// Una curva menor que esta parte del dibujo es una marca.
const MARK: f64 = 0.02;
/// Una negra suelta menor que esta parte del dibujo es un adorno.
const ORNAMENT: f64 = 0.1;
/// Tramos seguidos que comparten caja, para descartar deprisa.
const BLOCK: usize = 16;

/// Lo que dibuja un trazo: rectas y cadenas de cúbicas seguidas.
#[derive(Debug, Default, Clone)]
pub(crate) struct Drawn {
    pub lines: Vec<(P, P)>,
    pub curves: Vec<Vec<Cubic>>,
}

impl Drawn {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.curves.is_empty()
    }

    /// Añade una cúbica. Con los controles en la recta entre los extremos, es una recta.
    pub fn cubic(&mut self, c: Cubic) {
        let [a, p, q, b] = c;
        let l = dist(a, b);
        let off = [p, q].map(|p| from_segment(p, a, b).0);
        if l > 0.0 && off.iter().all(|d| *d <= 1e-4 * l) {
            self.lines.push((a, b));
        } else if let Some(chain) = self.curves.last_mut().filter(|c| c[c.len() - 1][3] == a) {
            chain.push(c);
        } else {
            self.curves.push(vec![c]);
        }
    }

    pub fn points(&self) -> impl Iterator<Item = P> + '_ {
        let curves = self.curves.iter().flatten().flatten().copied();
        self.lines.iter().flat_map(|l| [l.0, l.1]).chain(curves)
    }

    /// Los trozos sueltos que miden `limit` o menos, punto a punto, y lo demás como estaba.
    pub fn split_short(&self, limit: f64) -> (Vec<Vec<P>>, Drawn) {
        let (mut short, mut long) = (Vec::new(), Drawn::default());
        let mut from = 0;
        for i in 1..=self.lines.len() {
            if i < self.lines.len() && self.lines[i].0 == self.lines[i - 1].1 {
                continue;
            }
            let run = &self.lines[from..i];
            let whole: f64 = run.iter().map(|l| dist(l.0, l.1)).sum();
            if whole > limit {
                long.lines.extend(run);
            } else if whole > 0.0 {
                short.push(std::iter::once(run[0].0).chain(run.iter().map(|l| l.1)).collect());
            }
            from = i;
        }
        for chain in &self.curves {
            let steps = chain.iter().flat_map(|c| (1..=8).map(|k| bezier(c, k as f64 / 8.0)));
            let points: Vec<P> = std::iter::once(chain[0][0]).chain(steps).collect();
            if points.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() <= limit {
                short.push(points);
            } else {
                long.curves.push(chain.clone());
            }
        }
        (short, long)
    }

    pub fn map(&self, f: impl Fn(P) -> P) -> Drawn {
        Drawn {
            lines: self.lines.iter().map(|&(a, b)| (f(a), f(b))).collect(),
            curves: self.curves.iter().map(|c| c.iter().map(|c| c.map(&f)).collect()).collect(),
        }
    }
}

/// Una elipse entera.
pub(crate) fn ellipse(center: P, rx: f64, ry: f64) -> Vec<Cubic> {
    let mut chain = swept(center, (rx, ry), 0.0, 0.0, TAU);
    if let Some(&[start, ..]) = chain.first() {
        chain.last_mut().expect("tiene primera")[3] = start;
    }
    chain
}

/// El arco `A` de SVG, de extremo a extremo (SVG 1.1, apéndice F.6).
pub(crate) fn arc(from: P, r: P, degrees: f64, large: bool, sweep: bool, to: P) -> Vec<Cubic> {
    let (mut rx, mut ry) = (r.0.abs(), r.1.abs());
    if from == to {
        return Vec::new();
    }
    if rx == 0.0 || ry == 0.0 {
        return vec![[from, from, to, to]];
    }
    let (s, c) = degrees.to_radians().sin_cos();
    let half = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (x, y) = (c * half.0 + s * half.1, -s * half.0 + c * half.1);
    // Unos radios que no llegan se agrandan lo justo.
    let grow = ((x / rx).powi(2) + (y / ry).powi(2)).sqrt().max(1.0);
    (rx, ry) = (rx * grow, ry * grow);
    let d = (rx * y).powi(2) + (ry * x).powi(2);
    let k = (((rx * ry).powi(2) - d).max(0.0) / d).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
    let center = (c * cx - s * cy + (from.0 + to.0) / 2.0, s * cx + c * cy + (from.1 + to.1) / 2.0);
    let start = ((y - cy) / ry).atan2((x - cx) / rx);
    let end = ((-y - cy) / ry).atan2((-x - cx) / rx);
    let mut turn = (end - start).rem_euclid(TAU);
    if !sweep {
        turn -= TAU;
    }
    let mut chain = swept(center, (rx, ry), degrees.to_radians(), start, turn);
    let last = chain.len() - 1;
    chain[0][0] = from;
    chain[last][3] = to;
    chain
}

/// Un trozo de elipse en cúbicas de 1/16 de vuelta: se apartan de ella menos de una millonésima.
fn swept(center: P, r: P, tilt: f64, start: f64, turn: f64) -> Vec<Cubic> {
    let n = (turn.abs() / (TAU / 16.0)).ceil().max(1.0) as usize;
    let step = turn / n as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let (s, c) = tilt.sin_cos();
    let at = |x: f64, y: f64| (center.0 + c * x - s * y, center.1 + s * x + c * y);
    let mut from = None;
    (0..n)
        .map(|i| {
            let (u, v) = (start + i as f64 * step, start + (i + 1) as f64 * step);
            let ((su, cu), (sv, cv)) = (u.sin_cos(), v.sin_cos());
            let a = from.unwrap_or(at(r.0 * cu, r.1 * su));
            let b = at(r.0 * cv, r.1 * sv);
            from = Some(b);
            [
                a,
                at(r.0 * (cu - k * su), r.1 * (su + k * cu)),
                at(r.0 * (cv + k * sv), r.1 * (sv - k * cv)),
                b,
            ]
        })
        .collect()
}

/// Una curva seguida paso a paso.
struct Path {
    points: Vec<P>,
    closed: bool,
    /// Giro acumulado hasta cada punto.
    turned: Vec<f64>,
    corners: Vec<usize>,
    /// Las cajas de cada [`BLOCK`] tramos.
    boxes: Vec<(P, P)>,
}

impl Path {
    fn new(chain: &[Cubic]) -> Path {
        let mut points = vec![chain[0][0]];
        let mut joins = Vec::new();
        for c in chain {
            let arms: Vec<P> =
                c.windows(2).map(|w| sub(w[1], w[0])).filter(|v| v.0.hypot(v.1) > 0.0).collect();
            let turn: f64 = arms.windows(2).map(|w| angle(w[0], w[1])).sum();
            let n = (turn / DENSE).ceil().clamp(1.0, 2000.0) as usize;
            for i in 1..=n {
                let p = if i == n { c[3] } else { bezier(c, i as f64 / n as f64) };
                if p != points[points.len() - 1] {
                    points.push(p);
                }
            }
            joins.push(points.len() - 1);
        }
        let last = points.len() - 1;
        let closed = last > 2 && dist(points[0], points[last]) <= 1e-6 * size([&points[..]]);
        let bend = |i: usize| -> f64 {
            let before = if i > 0 { i - 1 } else { last - 1 };
            let after = if i < last { i + 1 } else { 1 };
            angle(sub(points[i], points[before]), sub(points[after], points[i]))
        };
        let corners =
            (joins.into_iter()).filter(|&i| (i < last || closed) && bend(i) > CORNER).collect();
        // Cada paso gira la mitad de lo que se tuerce en cada punta.
        let half = |i: usize| if (0 < i && i < last) || closed { bend(i) / 2.0 } else { 0.0 };
        let mut turned = vec![0.0];
        for i in 0..last {
            turned.push(turned[i] + half(i) + half(i + 1));
        }
        let boxes = (0..last)
            .step_by(BLOCK)
            .map(|i| bounds(points[i..=(i + BLOCK).min(last)].iter().copied()))
            .collect();
        Path { points, closed, turned, corners, boxes }
    }

    /// Los pasos que pasan a `reach` o menos de la caja `area`.
    fn near(&self, area: (P, P), reach: f64) -> impl Iterator<Item = usize> + '_ {
        let last = self.points.len() - 1;
        self.boxes
            .iter()
            .enumerate()
            .filter(move |(_, b)| meet(**b, area, reach))
            .flat_map(move |(k, _)| k * BLOCK..((k + 1) * BLOCK).min(last))
    }

    /// Dónde queda `p`, si está a `reach` o menos.
    fn locate(&self, p: P, reach: f64) -> Option<f64> {
        self.near((p, p), reach)
            .map(|i| {
                let (d, t) = from_segment(p, self.points[i], self.points[i + 1]);
                (d, i as f64 + t)
            })
            .filter(|x| x.0 <= reach)
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|x| x.1)
    }

    /// Dónde la cruza la recta de `a` a `b`.
    fn crossings(&self, a: P, b: P) -> Vec<(f64, P)> {
        self.near(bounds([a, b]), 0.0)
            .filter_map(|i| {
                let (t, _, x) = cross_at(self.points[i], self.points[i + 1], a, b)?;
                Some((i as f64 + t, x))
            })
            .collect()
    }

    fn turned_at(&self, t: f64) -> f64 {
        let i = (t as usize).min(self.points.len() - 2);
        self.turned[i] + (self.turned[i + 1] - self.turned[i]) * (t - i as f64)
    }

    fn at(&self, t: f64) -> P {
        let i = (t as usize).min(self.points.len() - 2);
        let (a, d) = (self.points[i], sub(self.points[i + 1], self.points[i]));
        let f = t - i as f64;
        (a.0 + f * d.0, a.1 + f * d.1)
    }

    /// Los tramos entre dos sitios, sin contar las puntas, que giran lo mismo. `to` puede pasar
    /// del final si es cerrada.
    fn between(&self, from: f64, to: f64, piece: f64) -> Vec<P> {
        let last = (self.points.len() - 1) as f64;
        let whole = self.turned[self.points.len() - 1];
        let (start, end) = (
            self.turned_at(from),
            if to > last { whole + self.turned_at(to - last) } else { self.turned_at(to) },
        );
        let n = ((end - start) / piece - 1e-6).ceil().max(1.0) as usize;
        (1..n)
            .map(|k| {
                let mut goal = start + (end - start) * k as f64 / n as f64;
                if goal > whole {
                    goal -= whole;
                }
                let i = self.turned.partition_point(|t| *t < goal).max(1) - 1;
                let rise = self.turned[i + 1] - self.turned[i];
                self.at(i as f64 + if rise > 0.0 { (goal - self.turned[i]) / rise } else { 0.0 })
            })
            .collect()
    }
}

/// Las curvas de un dibujo, en el orden dado y cada una en sus tramos. `None` = no es un pliegue.
/// `lines` son las rectas del mismo dibujo, y `black` dice qué curvas son negras continuas.
pub(crate) fn straighten(
    curves: &[(&[Cubic], bool)],
    lines: &[(P, P)],
) -> Vec<Option<Vec<(P, P)>>> {
    if curves.is_empty() {
        return Vec::new();
    }
    let paths: Vec<Path> = curves.iter().map(|(c, _)| Path::new(c)).collect();
    let ends = lines.iter().flat_map(|l| [l.0, l.1]);
    let whole = bounds(ends.clone().chain(paths.iter().flat_map(|p| p.points.iter().copied())));
    let extent = (whole.1 .0 - whole.0 .0).max(whole.1 .1 - whole.0 .1);
    let tol = TOUCH * extent;
    let is_crease: Vec<bool> = paths
        .iter()
        .map(|p| p.points.len() > 1 && size([&p.points[..]]) >= MARK * extent)
        .collect();

    // Los puntos que las curvas tienen que respetar: los extremos y, según salen, los cruces.
    let mut joints: Vec<P> = ends.collect();
    for (p, _) in paths.iter().zip(&is_crease).filter(|(p, ok)| !p.closed && **ok) {
        joints.extend([p.points[0], p.points[p.points.len() - 1]]);
    }
    joints.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    joints.dedup();
    let mut breaks: Vec<Vec<(f64, P)>> = vec![Vec::new(); paths.len()];
    let taken = |b: &[(f64, P)], x: P| b.iter().map(|b| b.1).find(|p| dist(*p, x) <= tol);
    for (p, b) in paths.iter().zip(&mut breaks) {
        b.extend(joints.iter().filter_map(|&j| Some((p.locate(j, tol)?, j))));
        for &(a, c) in lines {
            for (t, x) in p.crossings(a, c) {
                if taken(b, x).is_none() {
                    b.push((t, x));
                    joints.push(x);
                }
            }
        }
    }
    for i in 0..paths.len() {
        for j in i + 1..paths.len() {
            for (t, u, x) in crossings(&paths[i], &paths[j]) {
                let (a, b) = (taken(&breaks[i], x), taken(&breaks[j], x));
                let x = a.or(b).unwrap_or(x);
                if a.is_none() {
                    breaks[i].push((t, x));
                }
                if b.is_none() {
                    breaks[j].push((u, x));
                }
            }
        }
    }

    (paths.iter().zip(breaks).zip(curves).zip(is_crease))
        .map(|(((p, breaks), &(_, black)), is_crease)| {
            let (lo, hi) = bounds(p.points.iter().copied());
            let fills = |a: f64, b: f64, lo: f64, hi: f64| b - a >= 0.95 * (hi - lo);
            let outline = black
                && p.closed
                && fills(lo.0, hi.0, whole.0 .0, whole.1 .0)
                && fills(lo.1, hi.1, whole.0 .1, whole.1 .1);
            // Sus propias puntas solo cuentan si ahí acaba otra línea.
            let tips =
                if p.closed { &[][..] } else { &[p.points[0], p.points[p.points.len() - 1]] };
            let met = |x: P| lines.iter().any(|l| dist(l.0, x) <= tol || dist(l.1, x) <= tol);
            let held = |x: P| !tips.iter().any(|t| dist(*t, x) <= tol) || met(x);
            let anchored = size([&p.points[..]]) >= ORNAMENT * extent
                || breaks.iter().filter(|b| held(b.1)).count() >= 2;
            if !is_crease || (black && !anchored) {
                return None;
            }
            Some(pieces(p, breaks, tol, if outline { OUTLINE_PIECE } else { PIECE }))
        })
        .collect()
}

/// La curva entera en tramos, con un vértice en cada corte y en cada esquina.
fn pieces(p: &Path, mut breaks: Vec<(f64, P)>, tol: f64, piece: f64) -> Vec<(P, P)> {
    let last = p.points.len() - 1;
    let mut wanted = p.corners.clone();
    if !p.closed {
        wanted.extend([0, last]);
    } else if breaks.is_empty() && wanted.is_empty() {
        wanted.push(0);
    }
    for t in wanted {
        let x = p.points[t];
        if !breaks.iter().any(|b| dist(b.1, x) <= tol) {
            breaks.push((t as f64, x));
        }
    }
    breaks.sort_by(|a, b| a.0.total_cmp(&b.0));
    if p.closed {
        let (t, x) = breaks[0];
        breaks.push((t + last as f64, x));
    }
    let mut chain = vec![breaks[0].1];
    for w in breaks.windows(2) {
        chain.extend(p.between(w[0].0, w[1].0, piece));
        chain.push(w[1].1);
    }
    chain.windows(2).filter(|w| w[0] != w[1]).map(|w| (w[0], w[1])).collect()
}

/// Los cruces de dos curvas: el sitio en cada una y el punto.
fn crossings(p: &Path, q: &Path) -> Vec<(f64, f64, P)> {
    let mut out = Vec::new();
    for (k, area) in p.boxes.iter().enumerate() {
        for j in q.near(*area, 0.0) {
            for i in k * BLOCK..((k + 1) * BLOCK).min(p.points.len() - 1) {
                let at = cross_at(p.points[i], p.points[i + 1], q.points[j], q.points[j + 1]);
                if let Some((t, u, x)) = at {
                    out.push((i as f64 + t, j as f64 + u, x));
                }
            }
        }
    }
    out
}

/// Dónde se cruzan `ab` y `cd`: la fracción de cada uno y el punto, sobre `cd`.
pub(crate) fn cross_at(a: P, b: P, c: P, d: P) -> Option<(f64, f64, P)> {
    let (u, v, w) = (sub(b, a), sub(d, c), sub(c, a));
    let k = u.0 * v.1 - u.1 * v.0;
    if k == 0.0 {
        return None;
    }
    let t = (w.0 * v.1 - w.1 * v.0) / k;
    let s = (w.0 * u.1 - w.1 * u.0) / k;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s)).then_some((
        t,
        s,
        (c.0 + s * v.0, c.1 + s * v.1),
    ))
}

fn bezier(c: &Cubic, t: f64) -> P {
    let s = 1.0 - t;
    let w = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    let sum = |f: fn(&P) -> f64| c.iter().zip(w).map(|(p, w)| f(p) * w).sum();
    (sum(|p| p.0), sum(|p| p.1))
}

pub(crate) fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}

pub(crate) fn dist(a: P, b: P) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn angle(u: P, v: P) -> f64 {
    (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1).abs()
}

/// Distancia de `p` al segmento `ab`, y en qué fracción.
pub(crate) fn from_segment(p: P, a: P, b: P) -> (f64, f64) {
    let d = sub(b, a);
    let l2 = d.0 * d.0 + d.1 * d.1;
    let w = sub(p, a);
    let t = if l2 > 0.0 { ((w.0 * d.0 + w.1 * d.1) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (dist(p, (a.0 + t * d.0, a.1 + t * d.1)), t)
}

pub(crate) fn bounds(points: impl IntoIterator<Item = P>) -> (P, P) {
    points.into_iter().fold(
        ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY)),
        |(lo, hi), p| ((lo.0.min(p.0), lo.1.min(p.1)), (hi.0.max(p.0), hi.1.max(p.1))),
    )
}

/// El lado mayor de la caja.
fn size<const N: usize>(points: [&[P]; N]) -> f64 {
    let (lo, hi) = bounds(points.into_iter().flatten().copied());
    (hi.0 - lo.0).max(hi.1 - lo.1)
}

pub(crate) fn meet(a: (P, P), b: (P, P), reach: f64) -> bool {
    a.0 .0 <= b.1 .0 + reach
        && b.0 .0 <= a.1 .0 + reach
        && a.0 .1 <= b.1 .1 + reach
        && b.0 .1 <= a.1 .1 + reach
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_circle(p: P, r: f64) -> bool {
        (p.0.hypot(p.1) - r).abs() < 1e-4 * r
    }

    /// GARANTIZA que tres circunferencias que se cruzan en un punto, y una recta que pasa por él,
    /// comparten UN vértice.
    #[test]
    fn varias_curvas_por_un_punto_comparten_el_vertice() {
        let circles: Vec<Vec<Cubic>> = (0..3)
            .map(|k| {
                let a = 1.0 + k as f64 * TAU / 3.0;
                ellipse((10.0 * a.cos(), 10.0 * a.sin()), 10.0, 10.0)
            })
            .collect();
        let curves: Vec<_> = circles.iter().map(|c| (&c[..], false)).collect();
        for lines in [vec![], vec![((-30.0, -13.0), (30.0, 13.0))]] {
            let out = straighten(&curves, &lines);
            let center: Vec<P> = (out.iter().flatten().flatten())
                .flat_map(|s| [s.0, s.1])
                .filter(|p| p.0.hypot(p.1) < 0.3)
                .collect();
            assert_eq!(center.len(), 6, "dos tramos por circunferencia");
            assert!(center.iter().all(|p| *p == center[0]), "{center:?}");
        }
    }

    /// GARANTIZA que una circunferencia sola es un polígono regular, y que con cortes sigue
    /// cerrada, en la circunferencia y sin tramos minúsculos.
    #[test]
    fn una_circunferencia_se_parte_por_igual() {
        let circle = ellipse((0.0, 0.0), 5.0, 5.0);
        let alone = straighten(&[(&circle, false)], &[]).remove(0).unwrap();
        assert_eq!(alone.len(), 48);
        let side = dist(alone[0].0, alone[0].1);
        for (i, s) in alone.iter().enumerate() {
            assert_eq!(s.1, alone[(i + 1) % 48].0, "cerrada");
            assert!(on_circle(s.0, 5.0) && (dist(s.0, s.1) - side).abs() < 1e-3 * side);
        }
        let lines: Vec<(P, P)> = [0.0, 0.7, 0.75, 2.0, 5.9]
            .iter()
            .map(|a: &f64| ((0.0, 0.0), (5.0 * a.cos(), 5.0 * a.sin())))
            .collect();
        let cut = straighten(&[(&circle, false)], &lines).remove(0).unwrap();
        for l in &lines {
            assert_eq!(cut.iter().filter(|s| s.0 == l.1).count(), 1, "un vértice en {:?}", l.1);
        }
        assert!((48..=53).contains(&cut.len()), "{}", cut.len());
        assert!(cut.iter().all(|s| on_circle(s.0, 5.0) && dist(s.0, s.1) > 0.3 * side));
    }
}
