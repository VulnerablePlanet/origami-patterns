//! Estado de plegado: vector de ángulos de pliegue con signo por crease.
//!
//! El undo/redo del cliente (Fase 2) opera sobre `FoldState`, nunca sobre
//! transforms de Bevy: el historial solo contiene estados físicamente válidos.

use nalgebra::Point3;

#[derive(Debug, Clone, PartialEq)]
pub struct FoldState {
    /// Ángulo de pliegue por crease (mismo orden que `CreasePattern::creases`).
    /// Valle positivo, montaña negativo; `Border`/`Flat` siempre 0.
    pub fold_angles: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct FoldFrame {
    pub state: FoldState,
    /// Posiciones 3D de los vértices en este fotograma (mismo orden que
    /// `CreasePattern::vertices`). Insumo directo para Möller y para la
    /// animación en el cliente Bevy.
    pub positions: Vec<Point3<f64>>,
}
