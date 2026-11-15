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

/// Ancho medio (área / perímetro), relativo al perímetro, por debajo del cual un lazo es una
/// astilla sin área: la precisión de los puntos (la misma escala que la deduplicación de nodos de
/// `fold_track`, 1e-9).
const DEGENERATE_WIDTH: f64 = 1e-9;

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

/// Triangula un lazo simple y antihorario. Los colineales (a menos de `eps`) se quitan mientras
/// quede un triángulo; el último triángulo solo se descarta si su abanico sale vuelto (una
/// astilla de verdad).
///
/// Los colineales se quitan DURANTE el recorte, no solo al principio: al cortar una oreja, un
/// vértice puede quedar entre sus nuevos vecinos sobre una recta (un triángulo de área casi 0
/// que Möller trata como coplanar). Sus puntos pasan al lado que ahora lo atraviesa y el
/// abanico del último paso los reparte, así que la malla sigue siendo conforme.
fn triangulate_loop(
    points: &[Pt],
    lp: &[usize],
    eps: f64,
    out: &mut Vec<[usize; 3]>,
) -> Result<(), TriangulationError> {
    let idx: Vec<usize> = lp.to_vec();
    // `bd[i]`: puntos colineales entre el vértice `i` y su siguiente en el anillo.
    let mut bd: Vec<Vec<usize>> = vec![Vec::new(); idx.len()];
    let mut ring: Vec<usize> = (0..idx.len()).collect(); // posiciones en `idx`
    let pt = |i: usize| points[idx[i]];
    loop {
        // 1. Quitar los colineales, acumulando sus puntos en el lado que pasa a ser de sus vecinos.
        // Nunca por debajo de un triángulo: un triángulo FINO (altura del orden de `eps`) es una
        // celda del overlay, no una astilla, y quitarle la punta lo dejaría sin malla.
        let mut k = 0;
        while ring.len() > 3 && k < ring.len() {
            let m = ring.len();
            let (pi, qi, ni) = (ring[(k + m - 1) % m], ring[k], ring[(k + 1) % m]);
            if collinear_between(points, idx[pi], idx[qi], idx[ni], eps) {
                let after = std::mem::take(&mut bd[qi]);
                bd[pi].push(idx[qi]);
                bd[pi].extend(after);
                ring.remove(k);
                k = k.saturating_sub(1);
            } else {
                k += 1;
            }
        }
        let m = ring.len();
        if m < 3 {
            return Ok(());
        }
        if m == 3 {
            let (a, b, c) = (ring[0], ring[1], ring[2]);
            if cross(pt(a), pt(b), pt(c)) > 0.0 {
                let st = SideTri {
                    v: [idx[a], idx[b], idx[c]],
                    pts: [bd[a].clone(), bd[b].clone(), bd[c].clone()],
                };
                let mut fan = Vec::new();
                split_sides(st, &mut fan);
                // el abanico de un triángulo cuya punta está a menos de `eps` de su base puede
                // salir con algún triángulo vuelto: entonces es una astilla de verdad
                if fan.iter().all(|t| cross(points[t[0]], points[t[1]], points[t[2]]) > 0.0) {
                    out.extend(fan);
                }
            }
            return Ok(());
        }
        // 2. Primera oreja: convexa y sin otro vértice dentro. Un vértice a menos de `eps` del
        // borde de la oreja cuenta como dentro (el redondeo de un punto que está EXACTAMENTE en la
        // diagonal lo deja a un lado u otro: cortar esa oreja deja un polígono que se toca a sí
        // mismo y acaba en triángulos de área 0). Si así no hay ninguna, se prueba sin margen.
        let find_ear = |margin: f64| -> Option<usize> {
            for k in 0..m {
                let (a, b, c) = (ring[(k + m - 1) % m], ring[k], ring[(k + 1) % m]);
                let (pa, pb, pc) = (pt(a), pt(b), pt(c));
                if cross(pa, pb, pc) <= 0.0 {
                    continue;
                }
                let side = |u: Pt, v: Pt, p: Pt| -> bool {
                    let len =
                        ((v[0] - u[0]) * (v[0] - u[0]) + (v[1] - u[1]) * (v[1] - u[1])).sqrt();
                    cross(u, v, p) >= -margin * len
                };
                let blocked = ring.iter().any(|&r| {
                    if r == a || r == b || r == c {
                        return false;
                    }
                    let p = pt(r);
                    side(pa, pb, p) && side(pb, pc, p) && side(pc, pa, p)
                });
                if !blocked {
                    return Some(k);
                }
            }
            None
        };
        let found = find_ear(eps).or_else(|| find_ear(0.0));
        let k = found.ok_or(TriangulationError::NoEar)?;
        let (a, b, c) = (ring[(k + m - 1) % m], ring[k], ring[(k + 1) % m]);
        // El lado `c -> a` es una diagonal: sin puntos.
        let st = SideTri {
            v: [idx[a], idx[b], idx[c]],
            pts: [bd[a].clone(), bd[b].clone(), Vec::new()],
        };
        split_sides(st, out);
        bd[a].clear();
        ring.remove(k);
    }
}

/// Triangula la celda `cycle` (puntos del overlay, en el orden del recorrido de su borde).
///
/// Devuelve triángulos antihorarios con índices de `points`. El borde de la malla es EXACTAMENTE
/// el de la celda (con todos sus puntos), sin triángulos de área 0. Una celda sin área (astilla
/// de ancho medio por debajo de la precisión de los puntos, [`DEGENERATE_WIDTH`], o de `eps` si
/// es menor) da una lista vacía; una celda FINA pero con área se cubre entera. Nunca entra en
/// pánico.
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
        // Un lazo sin ancho es una astilla: no tiene área. El ancho se mide con la precisión de
        // los puntos, NO con el `eps` del overlay: ese `eps` es la tolerancia con que el barrido
        // FUNDE puntos, se elige por rachas y cambia con la numeración del patrón (medido en la
        // grulla: 3,2e-4, 6,4e-4 o 1,3e-3 según el orden), y una celda auténtica de ancho medio
        // 5,5e-4 se descartaba como astilla y dejaba un agujero en 31 caras de la figura.
        let a = loop_area2(points, lp);
        let per = loop_perimeter(points, lp);
        if a.abs() <= eps.min(DEGENERATE_WIDTH * per) * per {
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
