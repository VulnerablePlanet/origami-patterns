//! Servidor MCP LOCAL del editor (ADR-0017).
//!
//! Cualquier agente que hable MCP (Claude Code, Codex, Antigravity…) maneja el proyecto abierto.
//! Este crate pone el transporte y las herramientas; NO conoce Bevy: habla con la aplicación por
//! una cola de [`bridge::Job`] que esta vacía entre fotogramas. El chat de dentro de la aplicación
//! usa las mismas herramientas sin pasar por la red ([`LocalTools`]).
//!
//! Hilos: el de la ventana solo copia, compara y sustituye el documento. Leer JSON, calcular,
//! validar y serializar ocurre aquí, en el runtime propio de [`server::McpServer`].

pub mod bridge;
pub mod local;
pub mod server;
mod states;
mod tools;

pub use bridge::{
    BuildState, Commit, FoldReport, FoldState, Job, Jobs, Motion, Place, Request, Session,
    Snapshot, View, MAX_PLACES,
};
pub use local::{Image, LocalTools, Outcome, ToolSpec};
pub use server::{Config, McpServer, StartError, PATH};
pub use tools::INSTRUCTIONS;
