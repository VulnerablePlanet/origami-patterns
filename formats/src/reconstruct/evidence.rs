//! Qué tramos de la rejilla tienen tinta, y de qué color.

use super::grid::Grid;
use crate::raster_import::Image;
use engine::cp::CreaseAssignment;

/// Diferencia con el papel (0–255) a partir de la cual un píxel es tinta.
pub(super) const INK: u8 = 40;
/// Predominio de rojo sobre azul (o al revés) por debajo del cual el color no dice nada, y por
/// debajo del cual lo que dice es dudoso.
const NO_COLOR: f64 = 10.0;
const WEAK_COLOR: f64 = 20.0;

/// La imagen vista como «cuánto se distingue del papel».
pub(super) struct Ink {
    pub width: usize,
    pub height: usize,
    image: Image,
    paper: [u8; 3],
    strength: Vec<u8>,
}

impl Ink {
    pub fn new(image: Image) -> Ink {
        // El papel es el valor más común de cada canal: ocupa casi toda la imagen.
        let paper = [0, 1, 2].map(|c| {
            let mut cuenta = [0usize; 256];
            for p in image.rgba.chunks_exact(4) {
                cuenta[p[c] as usize] += 1;
            }
            (0..=255u8).max_by_key(|&v| cuenta[v as usize]).unwrap_or(255)
        });
        let strength = image
            .rgba
            .chunks_exact(4)
            .map(|p| (0..3).map(|c| p[c].abs_diff(paper[c])).max().unwrap_or(0))
            .collect();
        Ink { width: image.width, height: image.height, image, paper, strength }
    }

    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.strength[y * self.width + x]
    }

    /// Fuerza de la tinta en un punto cualquiera (bilineal) y cuánto tira a rojo frente a azul.
    fn sample(&self, x: f64, y: f64) -> (f64, f64) {
        let x = x.clamp(0.0, (self.width - 1) as f64);
        let y = y.clamp(0.0, (self.height - 1) as f64);
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let (mut fuerza, mut tono) = (0.0, 0.0);
        for (dx, dy, w) in [
            (0, 0, (1.0 - fx) * (1.0 - fy)),
            (1, 0, fx * (1.0 - fy)),
            (0, 1, (1.0 - fx) * fy),
            (1, 1, fx * fy),
        ] {
            let (x, y) = ((x0 + dx).min(self.width - 1), (y0 + dy).min(self.height - 1));
            let p = self.image.pixel(x, y);
            fuerza += w * self.at(x, y) as f64;
            let rojo = p.0 as f64 - self.paper[0] as f64;
            let azul = p.2 as f64 - self.paper[2] as f64;
            tono += w * (rojo - azul);
        }
        (fuerza, tono)
    }
}

/// Un nudo en medias celdas desde la esquina inferior izquierda.
type Node = (i32, i32);

#[derive(Clone, Copy)]
pub(super) struct Segment {
    pub a: Node,
    pub b: Node,
    /// `None` = el color no dice si es monte o valle.
    pub kind: Option<CreaseAssignment>,
    pub weak: bool,
}

pub(super) struct Evidence {
    /// Los tramos posibles: rectos de una celda y medias diagonales (esquina → centro).
    candidates: Vec<(Node, Node)>,
    found: Vec<Segment>,
    next: usize,
}

impl Evidence {
    pub fn new(grid: &Grid) -> Evidence {
        let (nx, ny) = (2 * grid.nx as i32, 2 * grid.ny as i32);
        let mut candidates = Vec::new();
        for y in (0..=ny).step_by(2) {
            for x in (0..=nx).step_by(2) {
                if x < nx && y > 0 && y < ny {
                    candidates.push(((x, y), (x + 2, y)));
                }
                if y < ny && x > 0 && x < nx {
                    candidates.push(((x, y), (x, y + 2)));
                }
                if x < nx && y < ny {
                    let centro = (x + 1, y + 1);
                    for esquina in [(x, y), (x + 2, y), (x + 2, y + 2), (x, y + 2)] {
                        candidates.push((esquina, centro));
                    }
                }
            }
        }
        Evidence { candidates, found: Vec::new(), next: 0 }
    }

    /// Lee como mucho `max_units` tramos; `true` al terminar.
    pub fn step(&mut self, ink: &Ink, grid: &Grid, max_units: u64) -> bool {
        let quedan = self.candidates.len() - self.next;
        let ahora = quedan.min(usize::try_from(max_units).unwrap_or(usize::MAX));
        for &(a, b) in &self.candidates[self.next..self.next + ahora] {
            self.found.extend(read(ink, grid, a, b));
        }
        self.next += ahora;
        self.next == self.candidates.len()
    }

    pub fn progress(&self) -> (usize, usize) {
        (self.next, self.candidates.len())
    }

    /// Lo hallado, con las dos mitades iguales de una diagonal unidas en una.
    pub fn segments(&self) -> Vec<Segment> {
        use std::collections::BTreeMap;
        let mut medias: BTreeMap<(Node, bool), Vec<Segment>> = BTreeMap::new();
        let mut out = Vec::new();
        for &s in &self.found {
            if s.b.0 % 2 == 0 {
                out.push(s);
            } else {
                let sube = (s.b.0 - s.a.0) == (s.b.1 - s.a.1);
                medias.entry((s.b, sube)).or_default().push(s);
            }
        }
        for trozos in medias.into_values() {
            match trozos[..] {
                [p, q] if p.kind == q.kind => {
                    out.push(Segment { a: p.a, b: q.a, weak: p.weak || q.weak, ..p })
                }
                _ => out.extend(trozos),
            }
        }
        out
    }
}

/// Parte de la tinta del papel que queda lejos de todos los tramos hallados y del contorno.
pub(super) fn unexplained(ink: &Ink, grid: &Grid, segments: &[Segment]) -> f64 {
    let mut cerca = vec![false; ink.width * ink.height];
    let mut marcar = |a: (f64, f64), b: (f64, f64)| {
        let n = (2.0 * (b.0 - a.0).hypot(b.1 - a.1)).ceil().max(1.0);
        for k in 0..=n as usize {
            let t = k as f64 / n;
            let (x, y) = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
            let (x, y) = (x.round() as isize, y.round() as isize);
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let (x, y) = (x + dx, y + dy);
                    if x >= 0 && y >= 0 && (x as usize) < ink.width && (y as usize) < ink.height {
                        cerca[y as usize * ink.width + x as usize] = true;
                    }
                }
            }
        }
    };
    for s in segments {
        marcar(to_px(grid, s.a), to_px(grid, s.b));
    }
    let (w, h) = (2 * grid.nx as i32, 2 * grid.ny as i32);
    for (a, b) in [((0, 0), (w, 0)), ((w, 0), (w, h)), ((w, h), (0, h)), ((0, h), (0, 0))] {
        marcar(to_px(grid, a), to_px(grid, b));
    }
    let (mut tinta, mut lejos) = (0usize, 0usize);
    for y in 0..ink.height {
        for x in 0..ink.width {
            if ink.at(x, y) > INK {
                tinta += 1;
                lejos += usize::from(!cerca[y * ink.width + x]);
            }
        }
    }
    lejos as f64 / tinta.max(1) as f64
}

fn to_px(grid: &Grid, p: Node) -> (f64, f64) {
    (grid.left + p.0 as f64 * grid.step / 2.0, grid.bottom - p.1 as f64 * grid.step / 2.0)
}

/// ¿Hay una línea de `a` a `b`?
fn read(ink: &Ink, grid: &Grid, a: Node, b: Node) -> Option<Segment> {
    let (pa, pb) = (to_px(grid, a), to_px(grid, b));
    let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
    let largo = dx.hypot(dy);
    let normal = (-dy / largo, dx / largo);
    // Cerca de las esquinas pasan otras líneas. Una media diagonal se mira del lado del centro
    // (`b`), que está lejos de las rectas de la rejilla.
    let (desde, hasta) = if b.0 % 2 == 0 { (0.15, 0.85) } else { (0.45, 0.95) };
    let n = (largo.ceil() as usize).max(8);
    let mut muestras: Vec<(f64, f64)> = (0..n)
        .map(|k| {
            let t = desde + (hasta - desde) * (k as f64 + 0.5) / n as f64;
            let (x, y) = (pa.0 + t * dx, pa.1 + t * dy);
            // La línea puede caer un píxel a un lado: se toma lo más marcado a su alrededor.
            (-2..=2)
                .map(|d| {
                    let d = d as f64 * 0.5;
                    ink.sample(x + d * normal.0, y + d * normal.1)
                })
                .max_by(|p, q| p.0.total_cmp(&q.0))
                .expect("cinco muestras")
        })
        .collect();
    muestras.sort_by(|p, q| p.0.total_cmp(&q.0));
    // Casi todo el tramo tiene que tener tinta (percentil 20).
    if muestras[n / 5].0 <= INK as f64 {
        return None;
    }
    let tono = muestras.iter().map(|m| m.1).sum::<f64>() / n as f64;
    let color = if tono > 0.0 { CreaseAssignment::Mountain } else { CreaseAssignment::Valley };
    let kind = (tono.abs() >= NO_COLOR).then_some(color);
    Some(Segment { a, b, kind, weak: tono.abs() < WEAK_COLOR })
}
