//! Detección de colisión CONTINUA (CCD) — Fase 8.5 (ADR-0007).
//!
//! Evita penetraciones a lo largo de TODO el intervalo de movimiento, no solo
//! en los extremos. Narrow-phase por **avance conservativo aditivo** (ACCD, Li
//! et al., "Codimensional IPC", SIGGRAPH 2021): en vez de resolver la cúbica de
//! coplanaridad (frágil en casos rasantes/coplanares/raíz doble — justo el
//! benchmark adversarial de Wang et al. 2021), se avanza el tiempo por pasos que
//! NUNCA cierran del todo la distancia mínima entre las dos primitivas.
//!
//! GARANTÍA (el contrato): el tiempo de impacto devuelto es una COTA INFERIOR
//! del real, así que la CCD NUNCA tiene falsos negativos (jamás se pierde una
//! colisión); a cambio puede tener falsos positivos (avisar de una colisión que
//! rozaba). Y si se agota el presupuesto de iteraciones se devuelve
//! [`CcdResult::Indeterminate`], JAMÁS [`CcdResult::Safe`] — colgarse o mentir
//! "seguro" no es una opción (doctrina del engine, como `CcdIndeterminate` vs
//! `Safe` del plan y `DegreeTooLarge` de `flat_fold`).

use crate::cp::{CreasePattern, VertexId};
use nalgebra::Point3;
use std::collections::BTreeSet;

/// Resultado de una consulta CCD sobre un par de primitivas en `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CcdResult {
    /// No hay colisión en el intervalo: la distancia se mantuvo positiva.
    Safe,
    /// Colisión en `toi ∈ [0, 1)` — cota INFERIOR del tiempo de impacto real.
    Collision { toi: f64 },
    /// Se agotó el presupuesto de iteraciones antes de concluir. NUNCA es
    /// seguro: el llamador debe frenar el paso o refinar.
    Indeterminate,
}

/// Parámetros del avance conservativo.
#[derive(Debug, Clone, Copy)]
pub struct CcdParams {
    /// Fracción de la distancia inicial que define el "contacto" (separación
    /// mínima objetivo). Garantiza terminación (evita el Zenón de pasos
    /// infinitesimales) y hace el `toi` ligeramente conservador.
    pub gap_ratio: f64,
    /// Tope de iteraciones de avance. Al superarlo → `Indeterminate`.
    pub max_iterations: usize,
}

impl Default for CcdParams {
    fn default() -> Self {
        Self {
            gap_ratio: 1e-3,
            max_iterations: 1000,
        }
    }
}

const SEG_EPS: f64 = 1e-12;

fn lerp(s: &Point3<f64>, e: &Point3<f64>, t: f64) -> Point3<f64> {
    s + (e - s) * t
}

/// CCD punto–cara (vertex–face): tiempo de impacto entre un punto y un triángulo
/// que se mueven linealmente de su posición `_0` a `_1` en `[0, 1]`.
#[allow(clippy::too_many_arguments)]
pub fn vertex_face_toi(
    p0: &Point3<f64>,
    p1: &Point3<f64>,
    a0: &Point3<f64>,
    a1: &Point3<f64>,
    b0: &Point3<f64>,
    b1: &Point3<f64>,
    c0: &Point3<f64>,
    c1: &Point3<f64>,
    params: &CcdParams,
) -> CcdResult {
    let mean = ((p1 - p0) + (a1 - a0) + (b1 - b0) + (c1 - c0)) / 4.0;
    // Cota de la velocidad de acercamiento entre el punto y CUALQUIER punto del
    // triángulo (velocidades relativas al baricentro del movimiento).
    let l = (p1 - p0 - mean).norm()
        + (a1 - a0 - mean)
            .norm()
            .max((b1 - b0 - mean).norm())
            .max((c1 - c0 - mean).norm());
    advance(l, params, |t| {
        point_triangle_distance(
            &lerp(p0, p1, t),
            &lerp(a0, a1, t),
            &lerp(b0, b1, t),
            &lerp(c0, c1, t),
        )
    })
}

/// CCD arista–arista (edge–edge): tiempo de impacto entre dos segmentos que se
/// mueven linealmente en `[0, 1]`.
#[allow(clippy::too_many_arguments)]
pub fn edge_edge_toi(
    p0: &Point3<f64>,
    p1: &Point3<f64>,
    q0: &Point3<f64>,
    q1: &Point3<f64>,
    r0: &Point3<f64>,
    r1: &Point3<f64>,
    s0: &Point3<f64>,
    s1: &Point3<f64>,
    params: &CcdParams,
) -> CcdResult {
    let mean = ((p1 - p0) + (q1 - q0) + (r1 - r0) + (s1 - s0)) / 4.0;
    let l = (p1 - p0 - mean).norm().max((q1 - q0 - mean).norm())
        + (r1 - r0 - mean).norm().max((s1 - s0 - mean).norm());
    advance(l, params, |t| {
        segment_segment_distance(
            &lerp(p0, p1, t),
            &lerp(q0, q1, t),
            &lerp(r0, r1, t),
            &lerp(s0, s1, t),
        )
    })
}

/// Fracción de la distancia-a-contacto que se cubre en cada paso de avance. Al
/// ser < 1 el paso NUNCA cierra del todo la distancia (queda margen ≥ `s·d`),
/// así que la distancia se mantiene positiva en todo el tramo recorrido —sin
/// falsos negativos— y a la vez decrece geométricamente (converge en pasos
/// logarítmicos, sin el Zenón del avance puramente aditivo).
const STEP_FRACTION: f64 = 0.8;

/// Bucle de avance conservativo compartido por VF y EE. `l` es la cota superior
/// de la velocidad de cierre; `distance_at(t)` la distancia entre las primitivas
/// en el instante `t`. Cada paso avanza `STEP_FRACTION·d/l`: como el cierre real
/// no supera `l`, la distancia baja como mucho a `(1−STEP_FRACTION)·d > 0` en el
/// tramo, y decrece geométricamente hasta el umbral de contacto.
fn advance(l: f64, params: &CcdParams, distance_at: impl Fn(f64) -> f64) -> CcdResult {
    if l == 0.0 {
        return CcdResult::Safe; // sin movimiento relativo, sin acercamiento.
    }
    let d0 = distance_at(0.0);
    let contact = params.gap_ratio * d0;
    if d0 <= contact {
        return CcdResult::Collision { toi: 0.0 }; // ya en contacto al arrancar.
    }
    let mut t = 0.0;
    for _ in 0..params.max_iterations {
        let d = distance_at(t);
        if d <= contact {
            return CcdResult::Collision { toi: t };
        }
        t += STEP_FRACTION * d / l;
        if t >= 1.0 {
            return CcdResult::Safe;
        }
    }
    CcdResult::Indeterminate
}

// ---------------------------------------------------------------------------
// Distancias geométricas (Ericson, "Real-Time Collision Detection")
// ---------------------------------------------------------------------------

/// Distancia de un punto al triángulo `abc` (0 si cae dentro/sobre él).
fn point_triangle_distance(
    p: &Point3<f64>,
    a: &Point3<f64>,
    b: &Point3<f64>,
    c: &Point3<f64>,
) -> f64 {
    (p - closest_point_on_triangle(p, a, b, c)).norm()
}

fn closest_point_on_triangle(
    p: &Point3<f64>,
    a: &Point3<f64>,
    b: &Point3<f64>,
    c: &Point3<f64>,
) -> Point3<f64> {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(&ap);
    let d2 = ac.dot(&ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return *a;
    }
    let bp = p - b;
    let d3 = ab.dot(&bp);
    let d4 = ac.dot(&bp);
    if d3 >= 0.0 && d4 <= d3 {
        return *b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return a + ab * v;
    }
    let cp = p - c;
    let d5 = ab.dot(&cp);
    let d6 = ac.dot(&cp);
    if d6 >= 0.0 && d5 <= d6 {
        return *c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return a + ac * w;
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return b + (c - b) * w;
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    a + ab * v + ac * w
}

/// Distancia mínima entre los segmentos `p→q` y `r→s`.
fn segment_segment_distance(
    p: &Point3<f64>,
    q: &Point3<f64>,
    r: &Point3<f64>,
    s: &Point3<f64>,
) -> f64 {
    let d1 = q - p; // dirección del segmento 1
    let d2 = s - r; // dirección del segmento 2
    let rr = p - r;
    let a = d1.dot(&d1);
    let e = d2.dot(&d2);
    let f = d2.dot(&rr);

    let (sc, tc);
    if a <= SEG_EPS && e <= SEG_EPS {
        return rr.norm(); // ambos son puntos
    }
    if a <= SEG_EPS {
        sc = 0.0;
        tc = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(&rr);
        if e <= SEG_EPS {
            tc = 0.0;
            sc = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(&d2);
            let denom = a * e - b * b;
            let s_param = if denom != 0.0 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let t_param = (b * s_param + f) / e;
            if t_param < 0.0 {
                tc = 0.0;
                sc = (-c / a).clamp(0.0, 1.0);
            } else if t_param > 1.0 {
                tc = 1.0;
                sc = ((b - c) / a).clamp(0.0, 1.0);
            } else {
                tc = t_param;
                sc = s_param;
            }
        }
    }
    let c1 = p + d1 * sc;
    let c2 = r + d2 * tc;
    (c1 - c2).norm()
}

/// Distancia mínima entre dos segmentos, pública para que el broad-phase y los
/// tests midan separaciones estáticas.
pub fn segment_segment_gap(
    p: &Point3<f64>,
    q: &Point3<f64>,
    r: &Point3<f64>,
    s: &Point3<f64>,
) -> f64 {
    segment_segment_distance(p, q, r, s)
}

/// Distancia mínima punto–triángulo, pública para chequeos estáticos.
pub fn point_triangle_gap(
    p: &Point3<f64>,
    a: &Point3<f64>,
    b: &Point3<f64>,
    c: &Point3<f64>,
) -> f64 {
    point_triangle_distance(p, a, b, c)
}

// ===========================================================================
// 8.5 parte 2 — Broad-phase (AABB barrido) y pipeline de malla
// ===========================================================================

/// Malla de colisión derivada del CP: triángulos (caras en abanico) y aristas
/// únicas. La entrada del pipeline CCD sobre todo el papel.
#[derive(Debug, Clone)]
pub struct CollisionMesh {
    pub triangles: Vec<[VertexId; 3]>,
    pub edges: Vec<[VertexId; 2]>,
}

/// Construye la malla de colisión triangulando cada cara en abanico y
/// recolectando las aristas únicas de los triángulos. Determinista.
pub fn collision_mesh(cp: &CreasePattern) -> CollisionMesh {
    let mut triangles = Vec::new();
    let mut edge_set: BTreeSet<(VertexId, VertexId)> = BTreeSet::new();
    for face in &cp.faces {
        let v = &face.vertices;
        for t in 1..v.len().saturating_sub(1) {
            let tri = [v[0], v[t], v[t + 1]];
            triangles.push(tri);
            for e in 0..3 {
                let (a, b) = (tri[e], tri[(e + 1) % 3]);
                if a != b {
                    edge_set.insert((a.min(b), a.max(b)));
                }
            }
        }
    }
    let edges = edge_set.into_iter().map(|(a, b)| [a, b]).collect();
    CollisionMesh { triangles, edges }
}

/// AABB barrido de un conjunto de vértices: la caja que engloba sus posiciones
/// en `x0` y en `x1`. `None` si el conjunto está vacío.
fn swept_aabb(indices: &[VertexId], x0: &[Point3<f64>], x1: &[Point3<f64>]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &i in indices {
        for pos in [&x0[i], &x1[i]] {
            for a in 0..3 {
                lo[a] = lo[a].min(pos[a]);
                hi[a] = hi[a].max(pos[a]);
            }
        }
    }
    (lo, hi)
}

/// ¿Se solapan dos AABB, inflados por `margin`? El solapamiento es NECESARIO para
/// que las primitivas se toquen durante el barrido, así que descartar los pares
/// sin solapamiento nunca pierde una colisión.
fn aabb_overlap(a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3]), margin: f64) -> bool {
    (0..3).all(|k| a.0[k] - margin <= b.1[k] && b.0[k] - margin <= a.1[k])
}

/// Primer tiempo de impacto del papel entero al moverse de `x0` a `x1`.
///
/// Broad-phase: AABB barrido por vértice/triángulo/arista descarta los pares que
/// no pueden tocarse (aquí todos-contra-todos con culling — un BVH es una
/// optimización de rendimiento para 8.8, no cambia el resultado). Narrow-phase:
/// [`vertex_face_toi`] y [`edge_edge_toi`]. Se excluyen los pares que comparten
/// vértice (adyacentes, no colisionan entre sí). Agregación CONSERVADORA:
/// cualquier `Indeterminate` domina (frenar/refinar), si no el menor `toi`.
pub fn first_time_of_impact(
    mesh: &CollisionMesh,
    x0: &[Point3<f64>],
    x1: &[Point3<f64>],
    params: &CcdParams,
) -> CcdResult {
    let margin = 0.0;
    // AABB barrido de cada triángulo y cada arista (una vez).
    let tri_boxes: Vec<_> = mesh
        .triangles
        .iter()
        .map(|t| swept_aabb(t, x0, x1))
        .collect();
    let edge_boxes: Vec<_> = mesh.edges.iter().map(|e| swept_aabb(e, x0, x1)).collect();

    let mut min_toi: Option<f64> = None;
    let mut indeterminate = false;
    let mut consider = |res: CcdResult| match res {
        CcdResult::Collision { toi } => {
            min_toi = Some(min_toi.map_or(toi, |m: f64| m.min(toi)));
        }
        CcdResult::Indeterminate => indeterminate = true,
        CcdResult::Safe => {}
    };

    // Vertex–Face: cada vértice contra cada triángulo que no lo contiene.
    let n = x0.len();
    for (ti, tri) in mesh.triangles.iter().enumerate() {
        for v in 0..n {
            if tri.contains(&v) {
                continue;
            }
            let vbox = swept_aabb(&[v], x0, x1);
            if !aabb_overlap(&vbox, &tri_boxes[ti], margin) {
                continue;
            }
            consider(vertex_face_toi(
                &x0[v], &x1[v], &x0[tri[0]], &x1[tri[0]], &x0[tri[1]], &x1[tri[1]], &x0[tri[2]],
                &x1[tri[2]], params,
            ));
        }
    }

    // Edge–Edge: pares de aristas que no comparten vértice.
    for (i, e1) in mesh.edges.iter().enumerate() {
        for (j, e2) in mesh.edges.iter().enumerate().skip(i + 1) {
            if e1.contains(&e2[0]) || e1.contains(&e2[1]) {
                continue;
            }
            if !aabb_overlap(&edge_boxes[i], &edge_boxes[j], margin) {
                continue;
            }
            consider(edge_edge_toi(
                &x0[e1[0]], &x1[e1[0]], &x0[e1[1]], &x1[e1[1]], &x0[e2[0]], &x1[e2[0]], &x0[e2[1]],
                &x1[e2[1]], params,
            ));
        }
    }

    if indeterminate {
        CcdResult::Indeterminate
    } else if let Some(toi) = min_toi {
        CcdResult::Collision { toi }
    } else {
        CcdResult::Safe
    }
}
