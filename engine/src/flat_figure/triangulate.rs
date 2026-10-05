//! Triangulación conforme y determinista de una celda del overlay (2A.2).
//!
//! Una celda es un polígono cuyo borde recorre TODOS los puntos del overlay que caen sobre él,
//! también los colineales (el punto donde una celda vecina tiene un vértice). Para que la malla
//! no tenga T-junctions, el borde de la triangulación tiene que pasar por todos esos puntos.
//! El algoritmo, en tres pasos:
//!
//! 1. El recorrido se parte en lazos simples (un espolón dentro de la celda y un pellizco en un
//!    vértice son recorridos que repiten un punto). El espolón no entra en la malla; los lóbulos
//!    de un pellizco se triangulan por separado; un agujero unido por un puente no se soporta
//!    ([`TriangulationError::HoleInCell`]) y no se inventa una malla.
//! 2. En cada lazo se quitan los puntos colineales (a menos de `eps` de la recta de sus vecinos
//!    y entre ellos) y se recortan orejas del polígono que queda, que no tiene colineales.
//! 3. Cada triángulo cuyo lado original llevaba puntos colineales se parte en abanico desde el
//!    vértice opuesto, lado a lado, hasta que ningún lado lleva puntos.
//!
//! Todo orden es determinista: la primera oreja en el orden del lazo, nada de `sort_by` con
//! coma flotante, y solo `+ − × ÷ √`.

use crate::flat_layers::math::Pt;

/// Por qué una celda no se triangula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriangulationError {
    /// Un índice de punto fuera de rango.
    BadIndex,
    /// Una coordenada no es finita.
    NonFinite,
    /// La celda tiene un agujero unido por un puente (no soportado: no se inventa malla).
    HoleInCell,
    /// El recorte de orejas no encontró ninguna (entrada numéricamente degenerada).
    NoEar,
}

fn cross(a: Pt, b: Pt, c: Pt) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Doble del área con signo del lazo (positivo = antihorario).
fn loop_area2(points: &[Pt], lp: &[usize]) -> f64 {
    let mut s = 0.0;
    for i in 0..lp.len() {
        let (a, b) = (points[lp[i]], points[lp[(i + 1) % lp.len()]]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s
}

fn loop_perimeter(points: &[Pt], lp: &[usize]) -> f64 {
    let mut s = 0.0;
    for i in 0..lp.len() {
        let (a, b) = (points[lp[i]], points[lp[(i + 1) % lp.len()]]);
        s += ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
    }
    s
}

/// Parte el recorrido en lazos simples: cada vez que un punto reaparece, lo recorrido desde su
/// primera aparición es un lazo. Un espolón `a, t, a` da el lazo `[a, t]` (de dos puntos, sin
/// área) y un pellizco da un lazo por lóbulo.
fn split_walk(cycle: &[usize]) -> Vec<Vec<usize>> {
    let mut stack: Vec<usize> = Vec::new();
    let mut loops: Vec<Vec<usize>> = Vec::new();
    for &x in cycle {
        if stack.last() == Some(&x) {
            continue;
        }
        match stack.iter().position(|&y| y == x) {
            Some(j) => {
                loops.push(stack[j..].to_vec());
                stack.truncate(j + 1);
            }
            None => stack.push(x),
        }
    }
    loops.push(stack);
    loops
}

/// ¿`q` está sobre el segmento `a`-`b` (a menos de `eps` de su recta y entre los extremos)?
fn collinear_between(points: &[Pt], a: usize, q: usize, b: usize, eps: f64) -> bool {
    let (pa, pq, pb) = (points[a], points[q], points[b]);
    let ab = [pb[0] - pa[0], pb[1] - pa[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    if len2 <= 0.0 {
        return false;
    }
    let aq = [pq[0] - pa[0], pq[1] - pa[1]];
    let c = aq[0] * ab[1] - aq[1] * ab[0];
    let t = aq[0] * ab[0] + aq[1] * ab[1];
    c.abs() / len2.sqrt() <= eps && t > 0.0 && t < len2
}

/// Un triángulo con los puntos colineales que lleva cada uno de sus tres lados
/// (`pts[i]` entre `v[i]` y `v[(i + 1) % 3]`, en ese orden).
struct SideTri {
    v: [usize; 3],
    pts: [Vec<usize>; 3],
}

/// Parte un triángulo con lados subdivididos en abanico desde el vértice opuesto, lado a lado.
fn split_sides(t: SideTri, out: &mut Vec<[usize; 3]>) {
    let Some(i) = (0..3).find(|&i| !t.pts[i].is_empty()) else {
        out.push(t.v);
        return;
    };
    let (a, b, c) = (t.v[i], t.v[(i + 1) % 3], t.v[(i + 2) % 3]);
    let mut chain = Vec::with_capacity(t.pts[i].len() + 2);
    chain.push(a);
    chain.extend_from_slice(&t.pts[i]);
    chain.push(b);
    let last = chain.len() - 2;
    for (j, w) in chain.windows(2).enumerate() {
        // (w0, w1, c): lados w0->w1 (sin puntos), w1->c y c->w0.
        let side_bc = if j == last { t.pts[(i + 1) % 3].clone() } else { Vec::new() };
        let side_ca = if j == 0 { t.pts[(i + 2) % 3].clone() } else { Vec::new() };
        split_sides(SideTri { v: [w[0], w[1], c], pts: [Vec::new(), side_bc, side_ca] }, out);
    }
}

/// Triangula un lazo simple y antihorario. No añade nada si, quitados los colineales, no queda
/// polígono (una astilla dentro de `eps`).
fn triangulate_loop(
    points: &[Pt],
    lp: &[usize],
    eps: f64,
    out: &mut Vec<[usize; 3]>,
) -> Result<(), TriangulationError> {
    // 1. Quitar los colineales, acumulando sus puntos en el lado que pasa a ser de sus vecinos.
    let mut idx: Vec<usize> = lp.to_vec();
    let mut between: Vec<Vec<usize>> = vec![Vec::new(); idx.len()];
    loop {
        let mut changed = false;
        let mut k = 0;
        while idx.len() >= 3 && k < idx.len() {
            let n = idx.len();
            if collinear_between(points, idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n], eps) {
                let q = idx.remove(k);
                let after = between.remove(k);
                let prev = if k == 0 { between.len() - 1 } else { k - 1 };
                between[prev].push(q);
                between[prev].extend(after);
                changed = true;
            } else {
                k += 1;
            }
        }
        if !changed {
            break;
        }
    }
    let n0 = idx.len();
    if n0 < 3 {
        return Ok(());
    }

    // 2. Recorte de orejas sobre los vértices que quedan.
    let mut ring: Vec<usize> = (0..n0).collect(); // posiciones en `idx`
    let mut tris: Vec<[usize; 3]> = Vec::with_capacity(n0 - 2); // posiciones en `idx`
    while ring.len() > 3 {
        let m = ring.len();
        let mut found = None;
        for k in 0..m {
            let (a, b, c) = (ring[(k + m - 1) % m], ring[k], ring[(k + 1) % m]);
            let (pa, pb, pc) = (points[idx[a]], points[idx[b]], points[idx[c]]);
            if cross(pa, pb, pc) <= 0.0 {
                continue;
            }
            let blocked = ring.iter().any(|&r| {
                if r == a || r == b || r == c {
                    return false;
                }
                let p = points[idx[r]];
                cross(pa, pb, p) >= 0.0 && cross(pb, pc, p) >= 0.0 && cross(pc, pa, p) >= 0.0
            });
            if !blocked {
                found = Some(k);
                break;
            }
        }
        let k = found.ok_or(TriangulationError::NoEar)?;
        tris.push([ring[(k + m - 1) % m], ring[k], ring[(k + 1) % m]]);
        ring.remove(k);
    }
    let t = [ring[0], ring[1], ring[2]];
    if cross(points[idx[t[0]]], points[idx[t[1]]], points[idx[t[2]]]) > 0.0 {
        tris.push(t);
    }

    // 3. Repartir los puntos colineales de los lados originales (`pos -> pos + 1`).
    for t in tris {
        let side = |u: usize, v: usize| -> Vec<usize> {
            if v == (u + 1) % n0 {
                between[u].clone()
            } else {
                Vec::new()
            }
        };
        let st = SideTri {
            v: [idx[t[0]], idx[t[1]], idx[t[2]]],
            pts: [side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0])],
        };
        split_sides(st, out);
    }
    Ok(())
}

/// Triangula la celda `cycle` (puntos del overlay, en el orden del recorrido de su borde).
///
/// Devuelve triángulos antihorarios con índices de `points`. El borde de la malla es EXACTAMENTE
/// el de la celda (con todos sus puntos), sin triángulos de área 0. Una celda sin área (astilla
/// dentro de `eps`) da una lista vacía. Nunca entra en pánico.
pub fn triangulate_cell(
    points: &[Pt],
    cycle: &[usize],
    eps: f64,
) -> Result<Vec<[usize; 3]>, TriangulationError> {
    if cycle.iter().any(|&i| i >= points.len()) {
        return Err(TriangulationError::BadIndex);
    }
    if cycle.iter().any(|&i| !points[i][0].is_finite() || !points[i][1].is_finite()) {
        return Err(TriangulationError::NonFinite);
    }
    let loops: Vec<Vec<usize>> = split_walk(cycle).into_iter().filter(|l| l.len() >= 3).collect();
    let total: f64 = loops.iter().map(|l| loop_area2(points, l)).sum();
    let mut out = Vec::new();
    if total == 0.0 {
        return Ok(out);
    }
    let sign = if total > 0.0 { 1.0 } else { -1.0 };
    for lp in &loops {
        // Un lazo con ancho medio menor que `eps` es una astilla: no tiene área.
        let a = loop_area2(points, lp);
        if a.abs() <= eps * loop_perimeter(points, lp) {
            continue;
        }
        if a * sign < 0.0 {
            return Err(TriangulationError::HoleInCell);
        }
        let mut ccw = lp.clone();
        if sign < 0.0 {
            ccw.reverse();
        }
        triangulate_loop(points, &ccw, eps, &mut out)?;
    }
    Ok(out)
}
