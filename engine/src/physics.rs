//! Estado dinámico del papel para la simulación física (Fase 8).
//!
//! ADR-0007: modelo **Barra-Bisagra Compliant Proyectado**. Esta subfase (8.0)
//! construye SOLO el estado dinámico sobre la topología que el `CreasePattern`
//! ya define — sin integración ni energías todavía. Los cimientos: posiciones,
//! velocidades, masa por nodo (área dual) y la longitud de referencia de cada
//! barra. Las energías (8.1) y el integrador XPBD (8.2) se apoyan aquí.
//!
//! El modelo barra-bisagra del solver rígido (`bar_hinge`) es IMPLÍCITO: no
//! mantiene una lista de barras, parametriza por ángulos diédricos y reconstruye
//! posiciones por reflexiones. Aquí la topología de barras se DERIVA de las
//! aristas de las caras del CP — la derivación determinista natural —, sin
//! reimplementar geometría.

use crate::cp::{CreasePattern, VertexId};
use nalgebra::{Point3, Vector3};
use std::collections::BTreeSet;
use thiserror::Error;

/// Barra del modelo: arista no dirigida entre dos nodos con su longitud de
/// reposo (la del estado plano).
///
/// Las barras son las aristas de las caras del CP —creases (M/V/Flat) y bordes
/// por igual—; una arista compartida por dos caras es UNA sola barra. Los labios
/// de un corte kirigami NO se funden: la cirugía de `planar` (ADR-0003) les da
/// vértices distintos, así que quedan como barras separadas (el papel está
/// separado ahí). Las diagonales de triangulación de panel NO entran aquí: son
/// una decisión del modelo de flexión de panel y llegan en 8.1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    /// Extremo menor. Invariante: `i < j`.
    pub i: VertexId,
    /// Extremo mayor.
    pub j: VertexId,
    /// Longitud de la barra en el estado plano de referencia.
    pub rest_length: f64,
}

/// Parámetros físicos del material. Se separan del estado para que 8.1 los
/// extienda (rigideces de estiramiento/flexión) sin romper la firma de
/// construcción.
#[derive(Debug, Clone, Copy)]
pub struct PhysicsParams {
    /// Masa por unidad de área del papel (densidad superficial).
    pub surface_density: f64,
}

impl Default for PhysicsParams {
    fn default() -> Self {
        Self {
            surface_density: 1.0,
        }
    }
}

/// Error de construcción. Doctrina del engine: nunca aprobación silenciosa —
/// cada variante nombra la causa estructural.
#[derive(Debug, Error)]
pub enum PhysicsError {
    #[error("vértice fuera de rango: {vertex}")]
    VertexOutOfRange { vertex: VertexId },
    #[error("cara degenerada {face}: menos de 3 vértices")]
    DegenerateFace { face: usize },
    #[error("densidad superficial no finita o no positiva: {value}")]
    InvalidDensity { value: f64 },
}

/// Estado dinámico del papel: posiciones, velocidades, masas nodales y barras.
///
/// El orden de `positions`/`velocities`/`masses` es el de
/// `CreasePattern::vertices`. En reposo las posiciones son el estado plano
/// `(x, y, 0)` y las velocidades son nulas.
#[derive(Debug, Clone)]
pub struct PhysicsState {
    /// Posiciones 3D actuales. En reposo = estado plano `(x, y, 0)`.
    pub positions: Vec<Point3<f64>>,
    /// Velocidades por nodo. En reposo = `0`.
    pub velocities: Vec<Vector3<f64>>,
    /// Masa por nodo, repartida por ÁREA DUAL: cada cara reparte su área a
    /// partes iguales entre sus vértices. La suma = densidad × área total.
    pub masses: Vec<f64>,
    /// Barras del modelo (aristas de cara únicas), ordenadas por `(i, j)`.
    pub bars: Vec<Bar>,
}

impl PhysicsState {
    /// Construye el estado de REPOSO desde el CP: posiciones planas, velocidad
    /// nula, masa por área dual y longitudes de barra de referencia.
    ///
    /// Determinista: barras y masas son función solo del conjunto geométrico y
    /// del orden de caras/vértices del CP (mismo CP → resultado bit a bit
    /// idéntico). No se afirma invariancia bajo permutación de la entrada (la
    /// suma en f64 no es asociativa); esa garantía más fuerte no la pide 8.0.
    pub fn rest_from_pattern(
        cp: &CreasePattern,
        params: &PhysicsParams,
    ) -> Result<Self, PhysicsError> {
        if !params.surface_density.is_finite() || params.surface_density <= 0.0 {
            return Err(PhysicsError::InvalidDensity {
                value: params.surface_density,
            });
        }
        let n = cp.vertices.len();
        for (fi, face) in cp.faces.iter().enumerate() {
            if face.vertices.len() < 3 {
                return Err(PhysicsError::DegenerateFace { face: fi });
            }
            if let Some(&v) = face.vertices.iter().find(|&&v| v >= n) {
                return Err(PhysicsError::VertexOutOfRange { vertex: v });
            }
        }

        // Posiciones de reposo = estado plano (z = 0); velocidad nula.
        let positions: Vec<Point3<f64>> = cp
            .vertices
            .iter()
            .map(|v| Point3::new(v.position.x, v.position.y, 0.0))
            .collect();
        let velocities = vec![Vector3::zeros(); n];

        // Masa por área dual: cada cara reparte su área (shoelace) a partes
        // iguales entre sus vértices. La suma es densidad × área total.
        let mut masses = vec![0.0_f64; n];
        for face in &cp.faces {
            let share =
                params.surface_density * polygon_area(cp, &face.vertices) / face.vertices.len() as f64;
            for &v in &face.vertices {
                masses[v] += share;
            }
        }

        // Barras = aristas de cara únicas (i < j), en orden determinista.
        let mut edges: BTreeSet<(VertexId, VertexId)> = BTreeSet::new();
        for face in &cp.faces {
            let vs = &face.vertices;
            for k in 0..vs.len() {
                let (a, b) = (vs[k], vs[(k + 1) % vs.len()]);
                if a != b {
                    edges.insert((a.min(b), a.max(b)));
                }
            }
        }
        let bars: Vec<Bar> = edges
            .into_iter()
            .map(|(i, j)| Bar {
                i,
                j,
                rest_length: (positions[j] - positions[i]).norm(),
            })
            .collect();

        Ok(PhysicsState {
            positions,
            velocities,
            masses,
            bars,
        })
    }

    /// Masa total del papel (suma de las masas nodales).
    pub fn total_mass(&self) -> f64 {
        self.masses.iter().sum()
    }
}

/// Área del polígono de la cara sobre las coordenadas planas del CP (shoelace,
/// en valor absoluto para ser robusta a la orientación CW/CCW). Es el peso que
/// el reparto de masa por área dual distribuye entre los vértices de la cara.
fn polygon_area(cp: &CreasePattern, vertices: &[VertexId]) -> f64 {
    let m = vertices.len();
    let mut a = 0.0;
    for k in 0..m {
        let p = cp.vertices[vertices[k]].position;
        let q = cp.vertices[vertices[(k + 1) % m]].position;
        a += p.x * q.y - q.x * p.y;
    }
    0.5 * a.abs()
}
