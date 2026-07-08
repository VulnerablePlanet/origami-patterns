//! Test de intersección triángulo-triángulo (Möller, 1997).
//!
//! Se evalúa entre pares de paneles NO adyacentes en cada frame de la
//! trayectoria de plegado (colisiones intermedias invalidan el plegado aunque
//! el estado final sea limpio). Implementación propia, sin dependencias.
//!
//! Semántica de la clasificación (con tolerancia `epsilon`):
//! - `Disjoint`: sin punto común (más allá de epsilon).
//! - `Touching`: contacto en punto, arista o borde, sin solape de interiores
//!   (legal entre paneles; los pares adyacentes se excluyen aguas arriba).
//! - `Penetrating`: los interiores se intersectan. Incluye el caso coplanar
//!   con solape de área: dos paneles ocupando el mismo plano con interiores
//!   solapados se reporta como penetración (el orden de capas de estados
//!   plano-plegados queda fuera del alcance de Fase 0).
//!
//! Consistencia con epsilon: toda configuración a distancia < epsilon de la
//! coplanaridad clasifica IGUAL que la coplanar exacta. Nota práctica: los
//! predicados 2D comparan `epsilon` contra orientaciones (escala de área);
//! válido para geometrías O(1) como los CPs normalizados del proyecto.
//!
//! Triángulos degenerados (área ~0) se reportan como `Penetrating`:
//! fail-safe conservador, un CP con paneles degenerados nunca debe validarse.

use nalgebra::{Point3, Vector2, Vector3};

pub type Triangle3 = [Point3<f64>; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntersectResult {
    Disjoint,
    /// Contacto en punto/arista compartida: legal entre paneles adyacentes.
    Touching,
    Penetrating,
}

/// Test de Möller (1997) con manejo del caso coplanar y `epsilon` configurable
/// para robustez numérica cerca del umbral.
pub fn moller_intersect(t0: &Triangle3, t1: &Triangle3, epsilon: f64) -> IntersectResult {
    let (n0, n1) = match (unit_normal(t0), unit_normal(t1)) {
        (Some(a), Some(b)) => (a, b),
        // Panel degenerado: fail-safe conservador (nunca validar el CP).
        _ => return IntersectResult::Penetrating,
    };
    // Distancias con signo de cada triángulo al plano del otro (geométricas,
    // porque las normales son unitarias).
    let d1 = plane_distances(t1, &t0[0], &n0);
    let d0 = plane_distances(t0, &t1[0], &n1);
    let c1 = side_class(&d1, epsilon);
    let c0 = side_class(&d0, epsilon);

    use SideClass::*;
    if matches!(c1, StrictlyPositive | StrictlyNegative)
        || matches!(c0, StrictlyPositive | StrictlyNegative)
    {
        return IntersectResult::Disjoint;
    }
    if matches!(c1, Coplanar) || matches!(c0, Coplanar) {
        return coplanar_case(t0, t1, &n0, epsilon);
    }
    // Contacto sin cruce: un triángulo toca el plano del otro sin atravesarlo.
    if matches!(c1, TouchPositive | TouchNegative) {
        return touch_case(t1, &d1, t0, &n0, epsilon);
    }
    if matches!(c0, TouchPositive | TouchNegative) {
        return touch_case(t0, &d0, t1, &n1, epsilon);
    }
    // Ambos triángulos atraviesan el plano del otro: intervalos sobre la
    // línea de intersección de los dos planos.
    straddle_case(t0, &d0, t1, &d1, &n0, &n1, epsilon)
}

// ---------------------------------------------------------------------------
// Clasificación de lado respecto a un plano
// ---------------------------------------------------------------------------

enum SideClass {
    StrictlyPositive,
    StrictlyNegative,
    /// Todo en el lado positivo, con algún vértice sobre el plano.
    TouchPositive,
    /// Todo en el lado negativo, con algún vértice sobre el plano.
    TouchNegative,
    /// Los tres vértices dentro de la banda |d| <= epsilon.
    Coplanar,
    /// Vértices a ambos lados del plano (cruce real).
    Straddle,
}

fn side_class(d: &[f64; 3], eps: f64) -> SideClass {
    let pos = d.iter().any(|&x| x > eps);
    let neg = d.iter().any(|&x| x < -eps);
    let zero = d.iter().any(|&x| x.abs() <= eps);
    match (pos, neg) {
        (true, true) => SideClass::Straddle,
        (true, false) if zero => SideClass::TouchPositive,
        (true, false) => SideClass::StrictlyPositive,
        (false, true) if zero => SideClass::TouchNegative,
        (false, true) => SideClass::StrictlyNegative,
        (false, false) => SideClass::Coplanar,
    }
}

fn unit_normal(t: &Triangle3) -> Option<Vector3<f64>> {
    let n = (t[1] - t[0]).cross(&(t[2] - t[0]));
    let len = n.norm();
    if len == 0.0 {
        None
    } else {
        Some(n / len)
    }
}

fn plane_distances(t: &Triangle3, origin: &Point3<f64>, unit_n: &Vector3<f64>) -> [f64; 3] {
    [
        unit_n.dot(&(t[0] - origin)),
        unit_n.dot(&(t[1] - origin)),
        unit_n.dot(&(t[2] - origin)),
    ]
}

// ---------------------------------------------------------------------------
// Caso general: ambos triángulos cruzan el plano del otro
// ---------------------------------------------------------------------------

fn straddle_case(
    t0: &Triangle3,
    d0: &[f64; 3],
    t1: &Triangle3,
    d1: &[f64; 3],
    n0: &Vector3<f64>,
    n1: &Vector3<f64>,
    eps: f64,
) -> IntersectResult {
    let dir = n0.cross(n1);
    let len = dir.norm();
    if len <= eps {
        // Planos casi paralelos que escaparon a la banda coplanar: degradar
        // al caso coplanar para mantener consistencia con epsilon.
        return coplanar_case(t0, t1, n0, eps);
    }
    let dhat = dir / len;
    let (lo0, hi0) = line_interval(t0, d0, &dhat, eps);
    let (lo1, hi1) = line_interval(t1, d1, &dhat, eps);
    let overlap = hi0.min(hi1) - lo0.max(lo1);
    if overlap < -eps {
        IntersectResult::Disjoint
    } else if overlap <= eps {
        IntersectResult::Touching
    } else {
        IntersectResult::Penetrating
    }
}

/// Intervalo (coordenadas a lo largo de `dhat`) donde el triángulo corta la
/// línea de intersección: cortes estrictos de aristas + vértices sobre el plano.
fn line_interval(tri: &Triangle3, d: &[f64; 3], dhat: &Vector3<f64>, eps: f64) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut push = |t: f64| {
        lo = lo.min(t);
        hi = hi.max(t);
    };
    for i in 0..3 {
        if d[i].abs() <= eps {
            push(dhat.dot(&tri[i].coords));
        }
        let j = (i + 1) % 3;
        if (d[i] > eps && d[j] < -eps) || (d[i] < -eps && d[j] > eps) {
            let t = d[i] / (d[i] - d[j]);
            let p = tri[i].coords + (tri[j].coords - tri[i].coords) * t;
            push(dhat.dot(&p));
        }
    }
    (lo, hi)
}

// ---------------------------------------------------------------------------
// Caso de contacto: `toucher` toca el plano de `other` sin atravesarlo
// ---------------------------------------------------------------------------

fn touch_case(
    toucher: &Triangle3,
    d: &[f64; 3],
    other: &Triangle3,
    n_other: &Vector3<f64>,
    eps: f64,
) -> IntersectResult {
    let axis = dominant_axis(n_other);
    let tri2 = project_ccw(other, axis);
    let contacts: Vec<Vector2<f64>> = (0..3)
        .filter(|&i| d[i].abs() <= eps)
        .map(|i| project_point(&toucher[i], axis))
        .collect();
    let touching = match contacts.len() {
        1 => point_in_tri_closed(&contacts[0], &tri2, eps),
        2 => {
            point_in_tri_closed(&contacts[0], &tri2, eps)
                || point_in_tri_closed(&contacts[1], &tri2, eps)
                || (0..3).any(|j| {
                    seg_int_closed(&contacts[0], &contacts[1], &tri2[j], &tri2[(j + 1) % 3], eps)
                })
        }
        _ => false, // 0 es imposible en Touch*; 3 habría clasificado Coplanar
    };
    if touching {
        IntersectResult::Touching
    } else {
        IntersectResult::Disjoint
    }
}

// ---------------------------------------------------------------------------
// Caso coplanar (proyección 2D sobre el eje dominante de la normal)
// ---------------------------------------------------------------------------

fn coplanar_case(
    t0: &Triangle3,
    t1: &Triangle3,
    n0: &Vector3<f64>,
    eps: f64,
) -> IntersectResult {
    let axis = dominant_axis(n0);
    let a = project_ccw(t0, axis);
    let b = project_ccw(t1, axis);
    // 1. Cruce PROPIO de aristas: los interiores se solapan.
    for i in 0..3 {
        for j in 0..3 {
            if seg_cross_proper(&a[i], &a[(i + 1) % 3], &b[j], &b[(j + 1) % 3], eps) {
                return IntersectResult::Penetrating;
            }
        }
    }
    // 2. Vértice estrictamente interior (cubre también contención total).
    if b.iter().any(|p| point_in_tri_strict(p, &a, eps))
        || a.iter().any(|p| point_in_tri_strict(p, &b, eps))
    {
        return IntersectResult::Penetrating;
    }
    // 3. Contacto cerrado (vértices en el borde, aristas colineales solapadas).
    for i in 0..3 {
        for j in 0..3 {
            if seg_int_closed(&a[i], &a[(i + 1) % 3], &b[j], &b[(j + 1) % 3], eps) {
                return IntersectResult::Touching;
            }
        }
    }
    if b.iter().any(|p| point_in_tri_closed(p, &a, eps))
        || a.iter().any(|p| point_in_tri_closed(p, &b, eps))
    {
        return IntersectResult::Touching;
    }
    IntersectResult::Disjoint
}

// ---------------------------------------------------------------------------
// Predicados 2D
// ---------------------------------------------------------------------------

fn dominant_axis(n: &Vector3<f64>) -> usize {
    let (x, y, z) = (n.x.abs(), n.y.abs(), n.z.abs());
    if x >= y && x >= z {
        0
    } else if y >= z {
        1
    } else {
        2
    }
}

fn project_point(p: &Point3<f64>, axis: usize) -> Vector2<f64> {
    match axis {
        0 => Vector2::new(p.y, p.z),
        1 => Vector2::new(p.z, p.x),
        _ => Vector2::new(p.x, p.y),
    }
}

/// Proyecta a 2D garantizando orientación antihoraria (necesaria para que
/// los predicados de orientación tengan signo consistente).
fn project_ccw(t: &Triangle3, axis: usize) -> [Vector2<f64>; 3] {
    let mut q = [
        project_point(&t[0], axis),
        project_point(&t[1], axis),
        project_point(&t[2], axis),
    ];
    if orient(&q[0], &q[1], &q[2]) < 0.0 {
        q.swap(1, 2);
    }
    q
}

fn orient(a: &Vector2<f64>, b: &Vector2<f64>, c: &Vector2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn point_in_tri_closed(p: &Vector2<f64>, t: &[Vector2<f64>; 3], eps: f64) -> bool {
    (0..3).all(|i| orient(&t[i], &t[(i + 1) % 3], p) >= -eps)
}

fn point_in_tri_strict(p: &Vector2<f64>, t: &[Vector2<f64>; 3], eps: f64) -> bool {
    (0..3).all(|i| orient(&t[i], &t[(i + 1) % 3], p) > eps)
}

/// Cruce propio: los segmentos se atraviesan estrictamente (interiores).
fn seg_cross_proper(
    a: &Vector2<f64>,
    b: &Vector2<f64>,
    c: &Vector2<f64>,
    d: &Vector2<f64>,
    eps: f64,
) -> bool {
    let d1 = orient(c, d, a);
    let d2 = orient(c, d, b);
    let d3 = orient(a, b, c);
    let d4 = orient(a, b, d);
    ((d1 > eps && d2 < -eps) || (d1 < -eps && d2 > eps))
        && ((d3 > eps && d4 < -eps) || (d3 < -eps && d4 > eps))
}

/// Intersección cerrada de segmentos (incluye extremos y solape colineal).
fn seg_int_closed(
    a: &Vector2<f64>,
    b: &Vector2<f64>,
    c: &Vector2<f64>,
    d: &Vector2<f64>,
    eps: f64,
) -> bool {
    if seg_cross_proper(a, b, c, d, eps) {
        return true;
    }
    let d1 = orient(c, d, a);
    let d2 = orient(c, d, b);
    let d3 = orient(a, b, c);
    let d4 = orient(a, b, d);
    (d1.abs() <= eps && in_box(c, d, a, eps))
        || (d2.abs() <= eps && in_box(c, d, b, eps))
        || (d3.abs() <= eps && in_box(a, b, c, eps))
        || (d4.abs() <= eps && in_box(a, b, d, eps))
}

fn in_box(a: &Vector2<f64>, b: &Vector2<f64>, p: &Vector2<f64>, eps: f64) -> bool {
    p.x >= a.x.min(b.x) - eps
        && p.x <= a.x.max(b.x) + eps
        && p.y >= a.y.min(b.y) - eps
        && p.y <= a.y.max(b.y) + eps
}
