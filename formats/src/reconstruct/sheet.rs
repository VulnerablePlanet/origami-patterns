//! El contorno del papel, tenga la forma que tenga.

use super::evidence::{Ink, INK};
use super::trace::{along, cross, dist, dot, normal, sub, Stroke, P};

/// Separación, en píxeles, por debajo de la cual un trazo va por el borde.
pub(super) const ON_BORDER: f64 = 2.5;

pub(super) struct Sheet {
    /// Esquinas en píxeles.
    pub corners: Vec<P>,
    pub round: bool,
    /// Un contorno cualquiera: las esquinas tienen el error de lo medido. Las de un rectángulo o un
    /// polígono regular son exactas.
    pub loose: bool,
}

impl Sheet {
    /// `None` = no hay tinta que rodear.
    pub fn detect(ink: &Ink, strokes: &[Stroke], width: f64) -> Option<Sheet> {
        let hull = hull(ink)?;
        let (lo, hi) = bounds(&hull);
        let size = (hi.0 - lo.0).max(hi.1 - lo.1);
        if size < 16.0 || (hi.0 - lo.0).min(hi.1 - lo.1) < 16.0 {
            return None;
        }
        // El casco va por fuera de la línea del borde: hasta su centro hay medio grosor.
        let inset = if ink.filled { 0.0 } else { width / 2.0 - 0.5 };
        let center = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
        let radius = hull.iter().map(|&p| dist(center, p)).sum::<f64>() / hull.len() as f64;
        let round = hull.len() >= 16
            && hull.iter().all(|&p| (dist(center, p) - radius).abs() <= 1.5 + 0.004 * radius)
            // Un polígono de pocos lados también cabe entre dos círculos si es pequeño.
            && longest_side(&hull) < 0.35 * radius;
        if round {
            let r = radius - inset;
            let corners = editor_core::round::circle_outline(2.0 * r)
                .into_iter()
                .map(|p| (center.0 - r + p.0, center.1 + r - p.1))
                .collect();
            return Some(Sheet { corners, round: true, loose: false });
        }
        let mut corners = simplify(&hull, (0.004 * size).max(1.5));
        // Un papel con entrantes: el contorno tal cual, si se ve dónde acaba.
        let notched = ink.outlined()
            && (signed_area(&hull).abs() - inside_area(ink))
                > 0.6 * width * size + 0.004 * size * size;
        if notched {
            corners = contour(ink, width + 1.0)?;
        }
        // Cada lado, por la línea que se dibujó, si la hay; si no, por el casco metido hacia dentro.
        let n = corners.len();
        let turn = signed_area(&corners).signum();
        let sides: Vec<(P, P)> = (0..n)
            .map(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % n]);
                let l = dist(a, b);
                let u = ((b.0 - a.0) / l, (b.1 - a.1) / l);
                let drawn = strokes
                    .iter()
                    .filter(|s| cross(s.dir, u).abs() < 0.03 && s.len() > 0.2 * l)
                    .filter(|s| {
                        let (t, d) = s.locate(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
                        d.abs() < 1.5 * width + 3.0 && t > s.from - l && t < s.to + l
                    })
                    .max_by(|p, q| p.len().total_cmp(&q.len()));
                match drawn {
                    Some(s) => (s.at, s.dir),
                    None => (along(a, normal(u), turn * inset), u),
                }
            })
            .collect();
        let corners: Vec<P> = (0..n)
            .map(|i| {
                let ((a, u), (b, v)) = (sides[(i + n - 1) % n], sides[i]);
                let k = cross(u, v);
                if k.abs() < 0.05 {
                    return corners[i];
                }
                along(a, u, cross(sub(b, a), v) / k)
            })
            .collect();
        let exact = if notched { None } else { squared(&corners).or_else(|| regular(&corners)) };
        let loose = exact.is_none();
        Some(Sheet { corners: exact.unwrap_or(corners), round: false, loose })
    }

    pub fn sides(&self) -> impl Iterator<Item = (P, P)> + '_ {
        let n = self.corners.len();
        (0..n).map(move |i| (self.corners[i], self.corners[(i + 1) % n]))
    }

    /// ¿El trazo va por el borde?
    pub fn along_border(&self, s: &Stroke, width: f64) -> bool {
        // Por un círculo, un trozo recto se aparta hasta salirse de la tinta.
        let near = if self.round { width / 2.0 + 2.7 } else { ON_BORDER };
        [0.05, 0.275, 0.5, 0.725, 0.95].iter().all(|f| {
            let p = s.point(s.from + f * s.len());
            self.sides().any(|(a, b)| from_segment(p, a, b) <= near)
        })
    }
}

pub(super) fn from_segment(p: P, a: P, b: P) -> f64 {
    let d = sub(b, a);
    let t = (dot(sub(p, a), d) / dot(d, d).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
    dist(p, along(a, d, t))
}

pub(super) fn bounds(points: &[P]) -> (P, P) {
    points.iter().fold(
        ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY)),
        |(lo, hi), p| ((lo.0.min(p.0), lo.1.min(p.1)), (hi.0.max(p.0), hi.1.max(p.1))),
    )
}

fn longest_side(points: &[P]) -> f64 {
    (0..points.len()).map(|i| dist(points[i], points[(i + 1) % points.len()])).fold(0.0, f64::max)
}

/// El casco convexo de la hoja: de la tinta, o de la hoja misma si tiene color propio.
fn hull(ink: &Ink) -> Option<Vec<P>> {
    let mut points: Vec<P> = Vec::new();
    for y in 0..ink.height {
        let inked = |&x: &usize| if ink.outlined() { ink.inside(x, y) } else { ink.at(x, y) > INK };
        let first = (0..ink.width).find(inked);
        let last = (0..ink.width).rev().find(inked);
        points.extend(first.into_iter().chain(last).map(|x| (x as f64, y as f64)));
    }
    if points.len() < 3 {
        return None;
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup();
    let half = |points: &mut dyn Iterator<Item = P>| {
        let mut chain: Vec<P> = Vec::new();
        for p in points {
            while chain.len() >= 2 {
                let (a, b) = (chain[chain.len() - 2], chain[chain.len() - 1]);
                if cross(sub(b, a), sub(p, a)) > 0.0 {
                    break;
                }
                chain.pop();
            }
            chain.push(p);
        }
        chain.pop();
        chain
    };
    let mut out = half(&mut points.iter().copied());
    out.extend(half(&mut points.iter().rev().copied()));
    (out.len() >= 3).then_some(out)
}

fn inside_area(ink: &Ink) -> f64 {
    (0..ink.height).map(|y| (0..ink.width).filter(|&x| ink.inside(x, y)).count()).sum::<usize>()
        as f64
}

/// El contorno de la hoja, siguiendo las juntas entre píxeles con la hoja a la derecha.
fn contour(ink: &Ink, tolerance: f64) -> Option<Vec<P>> {
    let (w, h) = (ink.width as isize, ink.height as isize);
    let inside = |x: isize, y: isize| {
        x >= 0 && y >= 0 && x < w && y < h && ink.inside(x as usize, y as usize)
    };
    let start = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).find(|&(x, y)| inside(x, y))?;
    let (mut at, mut dir) = (start, (1isize, 0isize));
    let mut path: Vec<P> = Vec::new();
    loop {
        path.push((at.0 as f64 - 0.5, at.1 as f64 - 0.5));
        at = (at.0 + dir.0, at.1 + dir.1);
        // Los dos píxeles de delante, a izquierda y derecha de la marcha.
        let ahead = |side: isize| {
            let x = 2 * at.0 + dir.0 - side * dir.1;
            let y = 2 * at.1 + dir.1 + side * dir.0;
            inside((x - 1).div_euclid(2), (y - 1).div_euclid(2))
        };
        dir = match (ahead(-1), ahead(1)) {
            (true, _) => (dir.1, -dir.0),
            (false, true) => dir,
            (false, false) => (-dir.1, dir.0),
        };
        if at == start || path.len() > 8 * (w * h) as usize {
            break;
        }
    }
    // Se empieza en un punto que seguro es una esquina: el más lejano del centro.
    let n = path.len();
    let c = path.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 / n as f64, s.1 + p.1 / n as f64));
    let farthest = |from: P, path: &[P]| {
        (0..n).max_by(|&a, &b| dist(path[a], from).total_cmp(&dist(path[b], from)))
    };
    let first = farthest(c, &path)?;
    path.rotate_left(first);
    let far = farthest(path[0], &path)?;
    let mut keep = vec![0];
    simplify_between(&path, 0, far, tolerance, &mut keep);
    keep.push(far);
    path.push(path[0]);
    simplify_between(&path, far, n, tolerance, &mut keep);
    (3..=400).contains(&keep.len()).then(|| keep.into_iter().map(|i| path[i]).collect())
}

/// Douglas-Peucker entre `a` y `b`, sin incluirlos.
pub(super) fn simplify_between(
    points: &[P],
    a: usize,
    b: usize,
    tolerance: f64,
    keep: &mut Vec<usize>,
) {
    if b <= a + 1 {
        return;
    }
    let (i, d) = (a + 1..b)
        .map(|i| (i, from_segment(points[i], points[a], points[b])))
        .max_by(|p, q| p.1.total_cmp(&q.1))
        .expect("hay puntos entre medias");
    if d > tolerance {
        simplify_between(points, a, i, tolerance, keep);
        keep.push(i);
        simplify_between(points, i, b, tolerance, keep);
    }
}

/// Quita del casco los vértices que apenas sobresalen, empezando por el que menos.
fn simplify(hull: &[P], tolerance: f64) -> Vec<P> {
    let mut out = hull.to_vec();
    while out.len() > 3 {
        let n = out.len();
        let (i, d) = (0..n)
            .map(|i| (i, from_segment(out[i], out[(i + n - 1) % n], out[(i + 1) % n])))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("hay vértices");
        if d > tolerance {
            break;
        }
        out.remove(i);
    }
    out
}

/// Un polígono casi regular se deja regular.
fn regular(corners: &[P]) -> Option<Vec<P>> {
    let n = corners.len();
    let mean = |f: &dyn Fn(P) -> f64| corners.iter().map(|&p| f(p)).sum::<f64>() / n as f64;
    let c = (mean(&|p| p.0), mean(&|p| p.1));
    let radius = mean(&|p| dist(p, c));
    let step = std::f64::consts::TAU / n as f64;
    let turn = if signed_area(corners) > 0.0 { step } else { -step };
    // El giro medio respecto a uno con la primera esquina a la derecha.
    let (mut x, mut y) = (0.0, 0.0);
    for (k, p) in corners.iter().enumerate() {
        let (s, co) = (turn * k as f64).sin_cos();
        let d = sub(*p, c);
        x += d.0 * co + d.1 * s;
        y += d.1 * co - d.0 * s;
    }
    let first = y.atan2(x);
    // Casi derecho, derecho: que un lado vaya justo en horizontal o en vertical.
    let quarter = step / 4.0;
    let level = (first / quarter).round() * quarter;
    let first = if (first - level).abs() < 0.006 { level } else { first };
    let exact: Vec<P> = (0..n)
        .map(|k| {
            let (s, co) = (first + turn * k as f64).sin_cos();
            (c.0 + radius * co, c.1 + radius * s)
        })
        .collect();
    let off = corners.iter().zip(&exact).map(|(p, q)| dist(*p, *q)).fold(0.0, f64::max);
    (off <= 0.008 * radius).then_some(exact)
}

fn signed_area(points: &[P]) -> f64 {
    (0..points.len()).map(|i| cross(points[i], points[(i + 1) % points.len()])).sum::<f64>() / 2.0
}

/// Un rectángulo casi derecho se deja derecho, y cuadrado si casi lo es.
fn squared(corners: &[P]) -> Option<Vec<P>> {
    let n = corners.len();
    let straight = |i: usize| {
        let d = sub(corners[(i + 1) % n], corners[i]);
        d.0.abs().min(d.1.abs()) <= 0.012 * d.0.abs().max(d.1.abs())
    };
    if n != 4 || !(0..4).all(straight) {
        return None;
    }
    let mut xs = [corners[0].0, corners[1].0, corners[2].0, corners[3].0];
    let mut ys = [corners[0].1, corners[1].1, corners[2].1, corners[3].1];
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    let (x0, x1) = ((xs[0] + xs[1]) / 2.0, (xs[2] + xs[3]) / 2.0);
    let (mut y0, mut y1) = ((ys[0] + ys[1]) / 2.0, (ys[2] + ys[3]) / 2.0);
    let (w, h) = (x1 - x0, y1 - y0);
    if (w - h).abs() <= 0.006 * w.max(h) {
        let c = (y0 + y1) / 2.0;
        (y0, y1) = (c - w / 2.0, c + w / 2.0);
    }
    Some(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
}
