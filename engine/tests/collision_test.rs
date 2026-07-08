//! Tests del test triángulo-triángulo de Möller (1997), tarea 0.4 de #1:
//! casos canónicos del paper + degenerados + estabilidad epsilon.
//!
//! NOTA sobre el contrato: el esqueleto original tenía expectativas
//! contradictorias (coplanar exacto solapado → Penetrating, pero offset
//! 1e-12 < epsilon solapado → no-Penetrating). Ningún clasificador
//! consistente con epsilon puede satisfacer ambas: dos configuraciones dentro
//! de la misma tolerancia deben clasificar igual. Contrato corregido:
//! por debajo de epsilon se comporta como coplanar exacto; por encima, como
//! geometría separada.

use engine::collision::{moller_intersect, IntersectResult, Triangle3};
use nalgebra::Point3;

const EPS: f64 = 1e-9;

fn tri(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Triangle3 {
    [Point3::from(a), Point3::from(b), Point3::from(c)]
}

fn base() -> Triangle3 {
    tri([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
}

#[test]
fn disjoint_triangles() {
    let t1 = tri([0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [0.0, 1.0, 5.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Disjoint);
}

#[test]
fn penetrating_triangles() {
    // Cruza el plano z=0 por el interior del triángulo base.
    let t1 = tri([0.2, 0.2, -1.0], [0.3, 0.2, 1.0], [0.2, 0.3, 1.0]);
    assert_eq!(
        moller_intersect(&base(), &t1, EPS),
        IntersectResult::Penetrating
    );
}

/// Coplanar con interiores solapados: penetración (ver doc de collision.rs;
/// el orden de capas de estados plano-plegados es fuera de alcance en Fase 0).
#[test]
fn coplanar_overlapping_triangles() {
    let t1 = tri([0.1, 0.1, 0.0], [1.1, 0.1, 0.0], [0.1, 1.1, 0.0]);
    assert_eq!(
        moller_intersect(&base(), &t1, EPS),
        IntersectResult::Penetrating
    );
}

#[test]
fn coplanar_disjoint_triangles() {
    let t1 = tri([2.0, 0.0, 0.0], [3.0, 0.0, 0.0], [2.0, 1.0, 0.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Disjoint);
}

/// Coplanares compartiendo una arista con interiores disjuntos: el caso de
/// dos paneles adyacentes de un CP plano → Touching, nunca Penetrating.
#[test]
fn coplanar_shared_edge_is_touching() {
    let t1 = tri([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Touching);
}

/// Arista compartida en 3D: contacto legal entre paneles adyacentes →
/// Touching, nunca Penetrating.
#[test]
fn shared_edge_is_touching() {
    let t1 = tri([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Touching);
}

#[test]
fn shared_vertex_is_touching() {
    let t1 = tri([0.0, 0.0, 0.0], [-1.0, 0.0, 1.0], [0.0, -1.0, 1.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Touching);
}

/// Contacto puntual (vértice de t1 sobre el interior del triángulo base).
#[test]
fn point_contact_is_touching() {
    let t1 = tri([0.2, 0.2, 0.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Touching);
}

/// Estabilidad epsilon (lado inferior): offset 1e-12 < EPS con solape → se
/// comporta EXACTAMENTE como el caso coplanar solapado (Penetrating).
#[test]
fn below_epsilon_offset_behaves_as_coplanar() {
    let t1 = tri([0.1, 0.1, 1e-12], [1.1, 0.1, 1e-12], [0.1, 1.1, 1e-12]);
    let exact = tri([0.1, 0.1, 0.0], [1.1, 0.1, 0.0], [0.1, 1.1, 0.0]);
    let result = moller_intersect(&base(), &t1, EPS);
    assert_eq!(result, moller_intersect(&base(), &exact, EPS));
    assert_eq!(result, IntersectResult::Penetrating);
}

/// Estabilidad epsilon (lado superior): offset 1e-6 > EPS → separación real,
/// Disjoint aunque las proyecciones solapen.
#[test]
fn above_epsilon_offset_is_disjoint() {
    let t1 = tri([0.1, 0.1, 1e-6], [1.1, 0.1, 1e-6], [0.1, 1.1, 1e-6]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Disjoint);
}

/// Triángulo degenerado (área 0): fail-safe conservador → Penetrating,
/// para que un CP con paneles degenerados nunca se valide.
#[test]
fn degenerate_triangle_is_rejected_conservatively() {
    let t1 = tri([0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [2.0, 0.0, 5.0]);
    assert_eq!(
        moller_intersect(&base(), &t1, EPS),
        IntersectResult::Penetrating
    );
}
