// Port a Rust de Flat-Folder (https://github.com/origamimagiro/flat-folder), commit
// d50004815fb738d009e5b87b2307fbaefa717ef0. Origen: math.js
// Copyright (c) 2022 Jason S. Ku (origamimagiro). Licencia MIT; ver THIRD_PARTY_NOTICES.md.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Matemática del port: pseudo-ángulo, longitudes, áreas, caja y orden de caras.
//!
//! Todo con `+ − × ÷ √` y comparaciones: la única trascendente de Flat-Folder
//! (`Math.atan2` en `M.angle`) se sustituye por un pseudo-ángulo monótono. Las
//! operaciones vectoriales conservan el ORDEN de operaciones del original (p. ej.
//! `div(v, s) = v·(1/s)`), porque de él depende el último bit de cada coordenada y, con
//! él, qué `eps` adaptativo sale del barrido.

use std::cmp::Ordering;

/// Punto (o vector) del plano.
pub type Pt = [f64; 2];

/// Épsilon de coma flotante de Flat-Folder (`M.FLOAT_EPS`).
pub const FLOAT_EPS: f64 = 1e-16;

/// `M.near_zero`.
pub fn near_zero(a: f64) -> bool {
    a.abs() < FLOAT_EPS
}

/// Pseudo-ángulo monótono de la dirección `(dx, dy)`, en `[0, 4]` (un ángulo a menos de
/// 1e-16 por debajo de +x redondea a 4, igual que `atan2 + 2π` redondea a 2π).
///
/// Sustituye a `atan2` (`M.angle`): crece con el ángulo antihorario desde +x, vale 0 en
/// +x, 1 en +y, 2 en −x y 3 en −y, y es invariante a la escala positiva. Solo sirve para
/// ORDENAR direcciones, que es todo lo que Flat-Folder hace con el ángulo. El vector nulo
/// da 0.
pub fn pseudo_angle(dx: f64, dy: f64) -> f64 {
    if dy >= 0.0 {
        if dx >= 0.0 {
            let s = dx + dy;
            if s == 0.0 {
                0.0
            } else {
                dy / s
            }
        } else {
            1.0 - dx / (dy - dx)
        }
    } else if dx < 0.0 {
        2.0 - dy / (-dx - dy)
    } else {
        3.0 + dx / (dx - dy)
    }
}

pub fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

/// `M.mul`: escala por `s`.
pub fn mul(v: Pt, s: f64) -> Pt {
    [s * v[0], s * v[1]]
}

/// `M.div`: multiplica por el RECÍPROCO (como el original), no divide.
pub fn div(v: Pt, s: f64) -> Pt {
    mul(v, 1.0 / s)
}

pub fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn magsq(v: Pt) -> f64 {
    dot(v, v)
}

pub fn mag(v: Pt) -> f64 {
    magsq(v).sqrt()
}

/// `M.unit`: `v · (1/|v|)`.
pub fn unit(v: Pt) -> Pt {
    mul(v, 1.0 / mag(v))
}

/// `M.perp`: gira −90°.
pub fn perp(v: Pt) -> Pt {
    [v[1], -v[0]]
}

pub fn distsq(a: Pt, b: Pt) -> f64 {
    magsq(sub(b, a))
}

/// `M.close`: coordenada a coordenada, con `eps`.
pub fn close(a: Pt, b: Pt, eps: f64) -> bool {
    (a[0] - b[0]).abs() < eps && (a[1] - b[1]).abs() < eps
}

/// `M.centroid` (media de los puntos).
pub fn centroid(p: &[Pt]) -> Pt {
    let mut c = [0.0, 0.0];
    for q in p {
        c = add(c, *q);
    }
    div(c, p.len() as f64)
}

/// `M.min_line_length`: longitud del segmento más corto (`inf` si no hay ninguno).
pub fn min_line_length(lines: &[[Pt; 2]]) -> f64 {
    let mut min_lensq = f64::INFINITY;
    for [p, q] in lines {
        let lensq = distsq(*p, *q);
        min_lensq = min_lensq.min(lensq);
    }
    min_lensq.sqrt()
}

/// `M.polygon_area2`: dos veces el área con signo (positiva si es antihorario).
pub fn polygon_area2(p: &[Pt]) -> f64 {
    let mut area = 0.0;
    let Some(&last) = p.last() else {
        return area;
    };
    let mut p1 = last;
    for &p2 in p {
        area += (p1[0] + p2[0]) * (p2[1] - p1[1]);
        p1 = p2;
    }
    area
}

/// `M.bounding_box`: `(mínimo, máximo)`. Sin puntos, `(+inf, -inf)` como el original.
pub fn bounding_box(p: &[Pt]) -> (Pt, Pt) {
    let (mut x_min, mut x_max) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut y_min, mut y_max) = (f64::INFINITY, f64::NEG_INFINITY);
    for &[x, y] in p {
        if x < x_min {
            x_min = x;
        }
        if x > x_max {
            x_max = x;
        }
        if y < y_min {
            y_min = y;
        }
        if y > y_max {
            y_max = y;
        }
    }
    ([x_min, y_min], [x_max, y_max])
}

/// `M.sort_faces`: ordena las caras por 2·área con signo DECRECIENTE (la cara exterior,
/// de área negativa, queda al final). Estable. Un área no finita se trata como `-inf`
/// para que el comparador sea siempre un orden total (nunca entra en pánico).
pub fn sort_faces(fv: &mut [Vec<usize>], v: &[Pt]) {
    let key = |f: &Vec<usize>| -> f64 {
        let poly: Vec<Pt> = f.iter().map(|&i| v[i]).collect();
        let a = polygon_area2(&poly);
        if a.is_finite() {
            a
        } else {
            f64::NEG_INFINITY
        }
    };
    let mut keyed: Vec<(f64, Vec<usize>)> = fv.iter().map(|f| (key(f), f.clone())).collect();
    keyed.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal));
    for (slot, (_, f)) in fv.iter_mut().zip(keyed) {
        *slot = f;
    }
}

/// El par con sus componentes en orden NUMÉRICO creciente.
pub fn order_pair(a: u32, b: u32) -> (u32, u32) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Clave `u64` del par NO ordenado `{a, b}`: `(menor << 32) | mayor`. Ordenar claves es
/// ordenar pares numéricamente (el original los ordena como cadenas).
pub fn pair_key(a: u32, b: u32) -> u64 {
    let (lo, hi) = order_pair(a, b);
    ((lo as u64) << 32) | hi as u64
}

/// Inversa de [`pair_key`].
pub fn unpair_key(k: u64) -> (u32, u32) {
    ((k >> 32) as u32, (k & 0xFFFF_FFFF) as u32)
}
