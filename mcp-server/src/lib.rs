//! Servidor MCP LOCAL del editor (ADR-0017).
//!
//! Cualquier agente que hable MCP (Claude Code, Codex, Antigravity…) maneja el proyecto abierto.
//! Este crate pone el transporte y las herramientas; NO conoce Bevy: habla con la aplicación por
//! una cola de [`bridge::Job`] que esta vacía entre fotogramas.
//!
//! Hilos: el de la ventana solo copia, compara y sustituye el documento. Leer JSON, calcular,
//! validar y serializar ocurre aquí, en el runtime propio de [`server::McpServer`].

pub mod bridge;
pub mod server;
mod tools;

pub use bridge::{BuildState, Commit, Job, Jobs, Request, Session, Snapshot, View};
pub use server::{Config, McpServer, StartError, PATH};
