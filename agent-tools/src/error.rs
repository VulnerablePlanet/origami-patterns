//! El error que recibe el agente: un código estable, qué pasó y si reintentar tiene sentido.

use serde::Serialize;

use crate::problem::Problem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Argumentos sin sentido (punto fuera del papel, trazo de longitud cero…).
    InvalidInput,
    /// Un id que no existe en el documento.
    NotFound,
    /// El elemento está en una capa bloqueada u oculta.
    Locked,
    /// El documento cambió desde la revisión que el agente leyó.
    Conflict,
    /// El usuario está en mitad de un gesto o la cola está llena.
    Busy,
    /// El proyecto está abierto en solo lectura.
    ReadOnly,
    /// No hay ningún proyecto abierto en el editor.
    NoProject,
    /// El editor o el cálculo no terminaron a tiempo; no se aplicó nada.
    Timeout,
    /// La geometría no admite lo pedido (no es un fallo del programa).
    Unsolvable,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolError {
    pub code: ErrorCode,
    pub message: String,
    /// `true`: la misma llamada (o tras releer el documento) puede funcionar.
    pub retryable: bool,
    /// Dónde está el fallo en el patrón y con qué datos se corrige.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

impl ToolError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        let retryable = matches!(code, ErrorCode::Conflict | ErrorCode::Busy | ErrorCode::Timeout);
        ToolError { code, message: message.into(), retryable, problems: Vec::new() }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
    }

    pub fn conflict(current: &str) -> Self {
        Self::new(
            ErrorCode::Conflict,
            format!(
                "El documento cambió: la revisión actual es {current}. No se aplicó nada; vuelve \
                 a leerlo con get_document y repite la operación."
            ),
        )
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for ToolError {}
