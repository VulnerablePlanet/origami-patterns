//! Tests del test triángulo-triángulo de Möller (1997). Contrato de la
//! tarea 0.4 (#1): casos canónicos del paper + degenerados + estabilidad ε.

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
#[ignore = "Fase 0 (0.4): pendiente moller_intersect"]
fn disjoint_triangles() {
    let t1 = tri([0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [0.0, 1.0, 5.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Disjoint);
}

#[test]
#[ignore = "Fase 0 (0.4): pendiente moller_intersect"]
fn penetrating_triangles() {
    // Cruza el plano z=0 por el interior del triángulo base.
    let t1 = tri([0.2, 0.2, -1.0], [0.3, 0.2, 1.0], [0.2, 0.3, 1.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Penetrating);
}

#[test]
#[ignore = "Fase 0 (0.4): pendiente moller_intersect"]
fn coplanar_overlapping_triangles() {
    let t1 = tri([0.1, 0.1, 0.0], [1.1, 0.1, 0.0], [0.1, 1.1, 0.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Penetrating);
}

#[test]
#[ignore = "Fase 0 (0.4): pendiente moller_intersect"]
fn coplanar_disjoint_triangles() {
    let t1 = tri([2.0, 0.0, 0.0], [3.0, 0.0, 0.0], [2.0, 1.0, 0.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Disjoint);
}

/// Arista compartida: contacto legal entre paneles adyacentes → Touching,
/// nunca Penetrating.
#[test]
#[ignore = "Fase 0 (0.4): pendiente moller_intersect"]
fn shared_edge_is_touching() {
    let t1 = tri([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Touching);
}

#[test]
#[ignore = "Fase 0 (0.4): pendiente moller_intersect"]
fn shared_vertex_is_touching() {
    let t1 = tri([0.0, 0.0, 0.0], [-1.0, 0.0, 1.0], [0.0, -1.0, 1.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Touching);
}

/// Contacto puntual (vértice de t1 sobre el interior del triángulo base).
#[test]
#[ignore = "Fase 0 (0.4): pendiente moller_intersect"]
fn point_contact_is_touching() {
    let t1 = tri([0.2, 0.2, 0.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]);
    assert_eq!(moller_intersect(&base(), &t1, EPS), IntersectResult::Touching);
}

/// Estabilidad numérica alrededor del umbral ε: un triángulo desplazado
/// 1e-12 (< EPS) del plano no debe reportarse como penetración.
#[test]
#[ignore = "Fase 0 (0.4): pendiente moller_intersect"]
fn near_coplanar_epsilon_stability() {
    let t1 = tri([0.1, 0.1, 1e-12], [1.1, 0.1, 1e-12], [0.1, 1.1, 1e-12]);
    assert_ne!(moller_intersect(&base(), &t1, EPS), IntersectResult::Penetrating);
}
