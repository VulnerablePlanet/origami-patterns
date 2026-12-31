//! Trazos rectos en cualquier dirección: seguir la tinta con una recta que se va afinando.
//!
//! De cada píxel de tinta se sabe hacia dónde corre (el tensor de estructura de su entorno). Desde
//! los más claros se tiende una recta corta y se alarga por los dos lados mientras haya tinta
//! debajo, ajustándola con lo que recorre. Los cruces no la paran: ahí sigue habiendo tinta. Lo
//! recorrido queda explicado y no vuelve a servir de salida.

use super::evidence::{Ink, INK};

pub(super) type P = (f64, f64);

pub(super) fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}

pub(super) fn along(a: P, u: P, t: f64) -> P {
    (a.0 + t * u.0, a.1 + t * u.1)
}

pub(super) fn dot(a: P, b: P) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

pub(super) fn cross(a: P, b: P) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

pub(super) fn dist(a: P, b: P) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Un trazo de `at + from·dir` a `at + to·dir`, en píxeles.
#[derive(Debug, Clone, Copy)]
pub(super) struct Stroke {
    pub at: P,
    pub dir: P,
    pub from: f64,
    pub to: f64,
}

impl Stroke {
    pub fn point(&self, t: f64) -> P {
        along(self.at, self.dir, t)
    }

    pub fn len(&self) -> f64 {
        self.to - self.from
    }

    /// Dónde cae `p` a lo largo del trazo, y a qué distancia de su recta (con signo).
    pub fn locate(&self, p: P) -> (f64, f64) {
        let d = sub(p, self.at);
        (dot(d, self.dir), cross(self.dir, d))
    }
}

/// Recta por mínimos cuadrados, con las sumas al día.
#[derive(Default, Clone, Copy)]
struct Fit {
    n: f64,
    x: f64,
    y: f64,
    xx: f64,
    xy: f64,
    yy: f64,
}

impl Fit {
    fn add(&mut self, p: P) {
        self.n += 1.0;
        self.x += p.0;
        self.y += p.1;
        self.xx += p.0 * p.0;
        self.xy += p.0 * p.1;
        self.yy += p.1 * p.1;
    }

    /// Centro y dirección, esta en el sentido de `like`.
    fn line(&self, like: P) -> (P, P) {
        let c = (self.x / self.n, self.y / self.n);
        let (xx, yy) = (self.xx / self.n - c.0 * c.0, self.yy / self.n - c.1 * c.1);
        let xy = self.xy / self.n - c.0 * c.1;
        let a = 0.5 * (2.0 * xy).atan2(xx - yy);
        let u = (a.cos(), a.sin());
        (c, if dot(u, like) < 0.0 { (-u.0, -u.1) } else { u })
    }
}

/// La recta que mejor pasa por los puntos, en el sentido de `like`.
pub(super) fn fitted(points: &[P], like: P) -> (P, P) {
    let mut fit = Fit::default();
    points.iter().for_each(|&p| fit.add(p));
    fit.line(like)
}

enum Stage {
    /// Mirando hacia dónde corre la tinta, fila a fila.
    Orient(usize),
    /// Siguiendo trazos, de la salida número tal en adelante.
    Follow(usize),
    Done,
}

pub(super) struct Tracer {
    stage: Stage,
    /// Píxel y dirección de cada salida, con lo clara que es.
    seeds: Vec<(f32, u32, f32)>,
    explained: Vec<bool>,
    pub strokes: Vec<Stroke>,
    /// Grosor de la línea, en píxeles.
    pub width: f64,
}

/// Hueco que se salta sin dejar de seguir: el que deja el suavizado de una línea fina.
const GAP: f64 = 2.5;

impl Tracer {
    pub fn new(ink: &Ink) -> Tracer {
        Tracer {
            stage: Stage::Orient(0),
            seeds: Vec::new(),
            explained: vec![false; ink.width * ink.height],
            strokes: Vec::new(),
            width: stroke_width(ink),
        }
    }

    pub fn progress(&self) -> (usize, usize) {
        match self.stage {
            Stage::Orient(_) => (0, 1),
            Stage::Follow(i) => (i, self.seeds.len().max(1)),
            Stage::Done => (1, 1),
        }
    }

    /// Avanza `max_units` (una fila de la imagen o una salida); `true` al terminar.
    pub fn step(&mut self, ink: &Ink, max_units: u64) -> bool {
        for _ in 0..max_units {
            match self.stage {
                Stage::Orient(y) if y >= ink.height => {
                    // Las más claras primero; a igualdad, en el orden de la imagen.
                    self.seeds.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
                    self.stage = Stage::Follow(0);
                }
                Stage::Orient(y) => {
                    self.orient_row(ink, y);
                    self.stage = Stage::Orient(y + 1);
                }
                Stage::Follow(i) if i >= self.seeds.len() => self.stage = Stage::Done,
                Stage::Follow(i) => {
                    // Las salidas ya explicadas no cuestan nada: se pasan de golpe.
                    let mut i = i;
                    while i < self.seeds.len() && self.explained[self.seeds[i].1 as usize] {
                        i += 1;
                    }
                    if let Some(&(_, pixel, angle)) = self.seeds.get(i) {
                        self.follow(ink, pixel as usize, angle as f64);
                    }
                    self.stage = Stage::Follow(i + 1);
                }
                Stage::Done => return true,
            }
        }
        matches!(self.stage, Stage::Done)
    }

    fn orient_row(&mut self, ink: &Ink, y: usize) {
        let r = (self.width.ceil() as usize + 1).clamp(2, 5);
        if y < r + 1 || y + r + 1 >= ink.height {
            return;
        }
        for x in r + 1..ink.width - r - 1 {
            if ink.at(x, y) <= INK {
                continue;
            }
            let (mut xx, mut xy, mut yy) = (0.0f32, 0.0f32, 0.0f32);
            for j in y - r..=y + r {
                for i in x - r..=x + r {
                    let gx = ink.at(i + 1, j) as f32 - ink.at(i - 1, j) as f32;
                    let gy = ink.at(i, j + 1) as f32 - ink.at(i, j - 1) as f32;
                    xx += gx * gx;
                    xy += gx * gy;
                    yy += gy * gy;
                }
            }
            let sum = xx + yy;
            if sum <= 0.0 {
                continue;
            }
            let clear = (xx - yy).hypot(2.0 * xy) / sum;
            // El gradiente cruza la línea; la línea corre a 90 grados de él.
            let angle = 0.5 * (2.0 * xy).atan2(xx - yy) + std::f32::consts::FRAC_PI_2;
            if clear > 0.25 {
                let clear = (clear * 32.0).round() / 32.0;
                self.seeds.push((clear, (y * ink.width + x) as u32, angle));
            }
        }
    }

    fn follow(&mut self, ink: &Ink, pixel: usize, angle: f64) {
        let start = ((pixel % ink.width) as f64, (pixel / ink.width) as f64);
        let mut line = (start, (angle.cos(), angle.sin()));
        // La salida: un tramo corto que se ajusta dos veces antes de fiarse de él.
        let reach = (1.5 * self.width).max(4.0);
        let mut fit = Fit::default();
        for _ in 0..2 {
            fit = Fit::default();
            let mut seen = 0;
            let n = reach.round() as i32;
            for k in -n..=n {
                let p = along(line.0, line.1, k as f64);
                if let Some((d, clean)) = center(ink, self.width, p, normal(line.1)) {
                    seen += 1;
                    if clean && d.abs() <= 1.5 {
                        fit.add(along(p, normal(line.1), d));
                    }
                }
            }
            if fit.n < 0.4 * f64::from(2 * n + 1) || seen < (3 * n) / 2 {
                self.explained[pixel] = true;
                return;
            }
            line = fit.line(line.1);
        }
        // Se alarga por turnos a los dos lados, reajustando cada vez que crece un cuarto.
        let mut ends = [-reach, reach];
        let mut open = [true, true];
        // Al reajustar, un extremo puede retroceder lo que acaba de avanzar: si entre los dos no
        // alargan el trazo, se acabó.
        let mut length = 0.0;
        while (open[0] || open[1]) && ends[1] - ends[0] > length + 0.5 {
            length = ends[1] - ends[0];
            for side in 0..2 {
                if !open[side] {
                    continue;
                }
                let sign = if side == 0 { -1.0 } else { 1.0 };
                let burst = (0.25 * (ends[1] - ends[0])).max(3.0);
                let (added, reached, stopped) = self.advance(ink, line, ends[side], sign, burst);
                open[side] = !stopped;
                for p in added {
                    fit.add(p);
                }
                let at = along(line.0, line.1, reached);
                let other = along(line.0, line.1, ends[1 - side]);
                line = fit.line(line.1);
                ends[side] = dot(sub(at, line.0), line.1);
                ends[1 - side] = dot(sub(other, line.0), line.1);
            }
        }
        // Con la recta ya fija, sus extremos de verdad: hasta donde hay tinta justo debajo.
        let middle = 0.5 * (ends[0] + ends[1]);
        let under = |t: f64| {
            let p = along(line.0, line.1, t);
            let n = normal(line.1);
            [-0.7, 0.0, 0.7].iter().any(|&d| ink.strength_at(along(p, n, d)) > INK as f64)
        };
        let end = |sign: f64| {
            let (mut last, mut t) = (middle, middle);
            while (t - last).abs() <= GAP {
                if under(t) {
                    last = t;
                }
                t += 0.5 * sign;
            }
            last
        };
        let stroke = Stroke { at: line.0, dir: line.1, from: end(-1.0), to: end(1.0) };
        self.explain(ink, &stroke);
        self.explained[pixel] = true;
        if stroke.len() >= (1.5 * self.width).max(4.0) {
            self.strokes.push(stroke);
        }
    }

    /// Alarga la recta hasta `burst` píxeles más allá de `from`. Devuelve los centros limpios que
    /// encuentra, hasta dónde llega y si ya no hay más.
    fn advance(
        &self,
        ink: &Ink,
        line: (P, P),
        from: f64,
        sign: f64,
        burst: f64,
    ) -> (Vec<P>, f64, bool) {
        let n = normal(line.1);
        let (mut added, mut last, mut off) = (Vec::new(), from, 0);
        let mut k = 1.0;
        while k <= burst {
            let t = from + sign * k;
            let p = along(line.0, line.1, t);
            match center(ink, self.width, p, n) {
                Some((d, clean)) => {
                    // La tinta se desvía de la recta: aquí empieza otro trazo.
                    if clean && d.abs() > 0.9 {
                        off += 1;
                        if off >= 4 {
                            let keep = added.len().saturating_sub(2);
                            added.truncate(keep);
                            return (added, last, true);
                        }
                    } else {
                        if clean {
                            off = 0;
                            added.push(along(p, n, d));
                        }
                        last = t;
                    }
                }
                None if (t - last).abs() > GAP => return (added, last, true),
                None => {}
            }
            k += 1.0;
        }
        // Sin avanzar nada tampoco se avanzaría en el turno siguiente.
        (added, last, last == from)
    }

    /// Lo que queda bajo el trazo ya no hace falta mirarlo.
    pub fn explain(&mut self, ink: &Ink, stroke: &Stroke) {
        let half = self.width / 2.0 + 1.0;
        let (w, h) = (ink.width as f64, ink.height as f64);
        let mut t = stroke.from - 0.5;
        while t <= stroke.to + 0.5 {
            let p = stroke.point(t);
            let mut d = -half;
            while d <= half {
                let q = along(p, normal(stroke.dir), d);
                if q.0 >= 0.0 && q.1 >= 0.0 && q.0 <= w - 1.0 && q.1 <= h - 1.0 {
                    self.explained[q.1.round() as usize * ink.width + q.0.round() as usize] = true;
                }
                d += 0.5;
            }
            t += 0.5;
        }
    }
}

/// El centro de la línea que cruza la perpendicular en `p`: cuánto se aparta, y si está sola
/// (sin otra pegada que falsee el centro). `None` si ahí no hay tinta.
pub(super) fn center(ink: &Ink, width: f64, p: P, normal: P) -> Option<(f64, bool)> {
    let half = width / 2.0 + 1.5;
    let n = (2.0 * half / 0.5).round() as i32;
    let (mut sum, mut moment, mut peak) = (0.0, 0.0, 0.0f64);
    let mut middle = 0.0f64;
    let mut edges = 0.0f64;
    for k in 0..=n {
        let d = -half + k as f64 * 2.0 * half / n as f64;
        let s = ink.strength_at(along(p, normal, d));
        sum += s;
        moment += s * d;
        peak = peak.max(s);
        if d.abs() <= 1.0 {
            middle = middle.max(s);
        }
        if k == 0 || k == n {
            edges = edges.max(s);
        }
    }
    (middle > INK as f64).then(|| (moment / sum, edges < 0.35 * peak))
}

pub(super) fn normal(u: P) -> P {
    (-u.1, u.0)
}

/// El grosor habitual: la mediana de cuánto ocupa la tinta en horizontal o en vertical, lo menor.
fn stroke_width(ink: &Ink) -> f64 {
    let runs = |n: usize, m: usize, at: &dyn Fn(usize, usize) -> bool| {
        let mut out = vec![0u16; n * m];
        for j in 0..m {
            let mut i = 0;
            while i < n {
                let first = i;
                while i < n && at(i, j) {
                    i += 1;
                }
                out[j * n + first..j * n + i].fill((i - first).min(999) as u16);
                i += 1;
            }
        }
        out
    };
    let (w, h) = (ink.width, ink.height);
    let rows = runs(w, h, &|x, y| ink.at(x, y) > INK);
    let columns = runs(h, w, &|y, x| ink.at(x, y) > INK);
    let mut all: Vec<u16> =
        (0..w * h).map(|i| rows[i].min(columns[(i % w) * h + i / w])).filter(|&r| r > 0).collect();
    if all.is_empty() {
        return 1.0;
    }
    all.sort_unstable();
    f64::from(all[all.len() / 2]).clamp(1.0, 12.0)
}
