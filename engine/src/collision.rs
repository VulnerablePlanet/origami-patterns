//! Test de intersección triángulo-triángulo (Möller, 1997).
//!
//! Se evalúa entre pares de paneles NO adyacentes en cada frame de la
//! trayectoria de plegado (colisiones intermedias invalidan el plegado aunque
//! el estado final sea limpio). Implementación propia, sin dependencias.

use nalgebra::Point3;

pub type Triangle3 = [Point3<f64>; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntersectResult {
    Disjoint,
    /// Contacto en punto o arista compartida: legal entre paneles adyacentes.
    Touching,
    Penetrating,
}

/// Test de Möller (1997) con manejo del caso coplanar y `epsilon` configurable
/// para robustez numérica cerca del umbral.
///
/// TODO(Fase 0, tarea 0.4 de #1): implementar; los casos canónicos y
/// degenerados están definidos en `tests/collision_test.rs`.
pub fn moller_intersect(t0: &Triangle3, t1: &Triangle3, epsilon: f64) -> IntersectResult {
    let _ = (t0, t1, epsilon);
    todo!("Fase 0: moller_intersect pendiente de implementación")
}
