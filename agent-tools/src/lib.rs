//! Contrato de herramientas para AGENTES externos (ADR-0017).
//!
//! Un agente (Claude Code, Codex, Antigravity…) no ve ni la pantalla ni los tipos internos: ve
//! este contrato. Aquí viven los DTO con su esquema JSON, la aplicación de operaciones sobre un
//! [`EditorDocument`](editor_core::document::EditorDocument) y las consultas resumidas.
//!
//! Tres reglas:
//!
//! 1. **Todo o nada.** Un lote que falla a la mitad no deja rastro ([`edit::apply_edits`]
//!    trabaja sobre una copia).
//! 2. **Nada en silencio.** El documento recorta e ignora por comodidad del ratón; un agente
//!    necesita saberlo, así que aquí un id inexistente o un punto fuera del papel es un ERROR.
//! 3. **La revisión manda.** Cada estado tiene una huella ([`view::revision`]) y toda escritura
//!    puede exigir la que el agente leyó.
//!
//! El transporte (MCP) está en `mcp-server`; quién aplica el resultado, en `client`.

pub mod compute;
pub mod constrain;
pub mod edit;
pub mod error;
pub mod figure;
pub mod fold;
pub mod motion;
pub mod picture;
pub mod problem;
pub mod repair;
pub mod tree;
pub mod view;

pub use error::{ErrorCode, ToolError};
