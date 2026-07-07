//! Proyección de movimientos de usuario al subespacio de configuraciones
//! válidas (constraint-based dragging, precondición 2.0 de la Fase 2, ver #3).
//!
//! PRINCIPIO DE DISEÑO NO NEGOCIABLE: el arrastre de mouse NUNCA mueve un
//! vértice libremente en 3D. El delta deseado se proyecta, vía mínimos
//! cuadrados sobre el Jacobiano de cierre de lazos, a la configuración de
//! ángulos diédricos más cercana que siga siendo geométricamente válida.

use crate::cp::{CreasePattern, FaceId, VertexId};
use crate::fold_state::FoldState;
use nalgebra::Vector3;
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct DragRequest {
    /// Vértice arrastrado por el usuario.
    pub vertex: VertexId,
    /// Desplazamiento 3D deseado (coordenadas del mundo).
    pub desired_delta: Vector3<f64>,
}

#[derive(Debug, Clone)]
pub struct ProjectionConfig {
    /// Distancia a la que empieza el frenado suave por proximidad de colisión.
    pub collision_soft_margin: f64,
    /// Tolerancia del residuo de cierre de lazos tras la proyección.
    pub loop_residual_tolerance: f64,
}

impl Default for ProjectionConfig {
    fn default() -> Self {
        Self {
            collision_soft_margin: 1e-2,
            loop_residual_tolerance: 1e-9,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CollisionWarning {
    /// Caras involucradas en la colisión inminente (para resaltado en la UI).
    pub faces: (FaceId, FaceId),
    /// Distancia restante hasta el contacto.
    pub distance: f64,
}

#[derive(Debug, Clone)]
pub struct ProjectionResult {
    /// Nuevo estado, garantizado válido (cierre de lazos + longitudes de barra).
    pub state: FoldState,
    /// Norma del residuo de cierre de lazos tras la proyección.
    pub loop_residual: f64,
    /// Fracción del delta deseado efectivamente lograda, en [0, 1]
    /// (< 1 cuando hay frenado suave o el delta es infactible).
    pub achieved_ratio: f64,
    /// Presente si el movimiento fue frenado por colisión inminente (Möller).
    pub collision_warning: Option<CollisionWarning>,
}

#[derive(Debug, Error)]
pub enum ProjectionError {
    #[error("estado de partida inválido: residuo de lazo {residual}")]
    InvalidStartState { residual: f64 },
    #[error("Jacobiano singular; no hay dirección factible")]
    SingularJacobian,
}

/// Proyecta el movimiento deseado al subespacio factible del mecanismo.
///
/// Algoritmo previsto (TODO Fase 2.0, bloqueado por bar_hinge de Fase 0):
/// 1. Linealizar las restricciones de lazo en `current` (Jacobiano J).
/// 2. Mínimos cuadrados: δθ que minimiza |P(v)·δθ − desired_delta| sujeto a
///    δθ ∈ núcleo(J).
/// 3. Reproyección de Newton a la variedad exacta (corrección no lineal).
/// 4. Barrido de colisiones (Möller) con frenado suave dentro de
///    `collision_soft_margin`.
///
/// El contrato de tests vive en `tests/projection_test.rs`; ningún gizmo/UI
/// de Fase 2 se implementa antes de que esos tests pasen.
pub fn project_to_valid_configuration(
    cp: &CreasePattern,
    current: &FoldState,
    drag: &DragRequest,
    config: &ProjectionConfig,
) -> Result<ProjectionResult, ProjectionError> {
    let _ = (cp, current, drag, config);
    todo!("Fase 2.0: project_to_valid_configuration pendiente; ver tests/projection_test.rs")
}
