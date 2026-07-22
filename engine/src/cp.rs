//! Tipos núcleo del crease pattern y utilidades geométricas básicas.
//!
//! Convención de signo del ángulo de pliegue (`target_fold_angle`):
//! valle positivo, montaña negativo. Ver `docs/cp-format.md`.

use nalgebra::Point2;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Identificador de vértice dentro de un `CreasePattern`.
pub type VertexId = usize;
/// Identificador de crease (arista) dentro de un `CreasePattern`.
pub type CreaseId = usize;
/// Identificador de cara (panel) dentro de un `CreasePattern`.
pub type FaceId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreaseAssignment {
    Mountain,
    Valley,
    Border,
    /// Arista auxiliar de triangulación: no es un pliegue real.
    Flat,
    /// Corte kirigami (Fase 6.2): frontera LIBRE interior — el papel se
    /// separa físicamente a lo largo de la arista. No es pliegue (no cuenta
    /// para Maekawa) y sus vértices son de frontera (Kawasaki y el cierre de
    /// lazos no aplican ahí). En la salida de `planar::planarize*` cada
    /// corte aparece como DOS creases coincidentes — un labio por cara
    /// adyacente, cada labio con UNA sola cara — resultado de la cirugía de
    /// duplicación de vértices (ADR-0003): así el solver barra-bisagra no
    /// propaga ninguna restricción a través del corte sin necesitar ningún
    /// caso especial.
    Cut,
}

impl CreaseAssignment {
    /// Indica si la arista es un pliegue real (cuenta para Maekawa).
    pub fn is_fold(self) -> bool {
        matches!(self, CreaseAssignment::Mountain | CreaseAssignment::Valley)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vertex {
    /// Posición en el papel sin plegar (estado plano de referencia).
    pub position: Point2<f64>,
    /// Los vértices de borde quedan excluidos de Kawasaki/Maekawa.
    pub is_boundary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Crease {
    pub v0: VertexId,
    pub v1: VertexId,
    pub assignment: CreaseAssignment,
    /// Ángulo diédrico objetivo en radianes, con signo (valle +, montaña −).
    /// 0.0 para aristas `Border`/`Flat`.
    #[serde(default)]
    pub target_fold_angle: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Face {
    /// Vértices del polígono en orden antihorario (CCW). La triangulación
    /// para barra-bisagra y Möller es interna al engine.
    pub vertices: Vec<VertexId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreasePattern {
    pub vertices: Vec<Vertex>,
    pub creases: Vec<Crease>,
    pub faces: Vec<Face>,
}

#[derive(Debug, Error)]
pub enum CpError {
    #[error("JSON inválido: {0}")]
    Json(#[from] serde_json::Error),
    #[error("índice de vértice fuera de rango en crease {crease}: {vertex}")]
    VertexOutOfRange { crease: CreaseId, vertex: VertexId },
    #[error("crease degenerada (v0 == v1) en índice {0}")]
    DegenerateCrease(CreaseId),
}

impl CreasePattern {
    /// Deserializa y valida la integridad estructural (índices en rango,
    /// aristas no degeneradas). Esta es la puerta de entrada de cualquier
    /// candidato serializado (incluidos los del ai-service).
    pub fn from_json_str(json: &str) -> Result<Self, CpError> {
        let cp: CreasePattern = serde_json::from_str(json)?;
        cp.check_integrity()?;
        Ok(cp)
    }

    fn check_integrity(&self) -> Result<(), CpError> {
        let n = self.vertices.len();
        for (i, c) in self.creases.iter().enumerate() {
            if c.v0 >= n {
                return Err(CpError::VertexOutOfRange { crease: i, vertex: c.v0 });
            }
            if c.v1 >= n {
                return Err(CpError::VertexOutOfRange { crease: i, vertex: c.v1 });
            }
            if c.v0 == c.v1 {
                return Err(CpError::DegenerateCrease(i));
            }
        }
        Ok(())
    }

    /// Vértices interiores: donde aplican Kawasaki y Maekawa.
    pub fn interior_vertices(&self) -> impl Iterator<Item = VertexId> + '_ {
        self.vertices
            .iter()
            .enumerate()
            .filter(|(_, v)| !v.is_boundary)
            .map(|(i, _)| i)
    }

    /// Creases incidentes a `v`, ordenadas por ángulo polar de su dirección saliente.
    pub fn vertex_star(&self, v: VertexId) -> Vec<CreaseId> {
        let mut star: Vec<(f64, CreaseId)> = self
            .creases
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let other = if c.v0 == v {
                    Some(c.v1)
                } else if c.v1 == v {
                    Some(c.v0)
                } else {
                    None
                }?;
                let d = self.vertices[other].position - self.vertices[v].position;
                Some((d.y.atan2(d.x), i))
            })
            .collect();
        star.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        star.into_iter().map(|(_, i)| i).collect()
    }

    /// Ángulos sectoriales alrededor de `v` (entre creases consecutivas, en
    /// radianes), considerando TODAS las aristas incidentes.
    pub fn sector_angles(&self, v: VertexId) -> Vec<f64> {
        self.sector_angles_where(v, |_| true)
    }

    /// Ángulos sectoriales alrededor de `v` ignorando aristas `Flat` de
    /// triangulación: una arista auxiliar no divide un sector real. Es la
    /// entrada correcta para Kawasaki.
    pub fn fold_sector_angles(&self, v: VertexId) -> Vec<f64> {
        self.sector_angles_where(v, |c| c.assignment != CreaseAssignment::Flat)
    }

    fn sector_angles_where(
        &self,
        v: VertexId,
        include: impl Fn(&Crease) -> bool,
    ) -> Vec<f64> {
        use std::f64::consts::TAU;
        let mut angles: Vec<f64> = self
            .creases
            .iter()
            .filter(|c| include(c))
            .filter_map(|c| {
                let other = if c.v0 == v {
                    Some(c.v1)
                } else if c.v1 == v {
                    Some(c.v0)
                } else {
                    None
                }?;
                let d = self.vertices[other].position - self.vertices[v].position;
                Some(d.y.atan2(d.x))
            })
            .collect();
        angles.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = angles.len();
        (0..n)
            .map(|i| {
                let a = angles[i];
                let b = angles[(i + 1) % n];
                let mut s = b - a;
                if s <= 0.0 {
                    s += TAU;
                }
                s
            })
            .collect()
    }
}
