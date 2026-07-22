//! I/O del editor profesional (Fase 6.5), PURO (sin Bevy, sin filesystem:
//! este crate convierte ENTRE representaciones — string ↔ tipos; leer y
//! escribir archivos/localStorage es del adaptador de `client`).
//!
//! - [`fold`] — el formato FOLD (Demaine/Ku/Lang), el estándar de facto de
//!   intercambio (ORIPA, Rabbit Ear, Origami Simulator). Export siempre
//!   bien formado; import TOLERANTE con variantes laxas reales (coordenadas
//!   3D, `edges_assignment` en minúscula, sin caras, "U" de no-asignada).
//! - [`svg`] — export del patrón como SVG autocontenido (colores por
//!   asignación, mismo convenio visual que el editor).
//! - [`project`] — el archivo de proyecto `.origami`: documento completo
//!   (capas/grupos/guías/referencias) + metadatos + preferencias de vista.
//!   La carga re-valida SIEMPRE la integridad (`check_integrity`): un
//!   archivo editado a mano jamás cuela invariantes rotos.

pub mod fold;
pub mod project;
pub mod svg;
