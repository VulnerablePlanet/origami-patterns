//! CHAT integrado (ADR-0018): el usuario pide en su idioma y el modelo dibuja, diseña y comprueba el
//! patrón abierto con las mismas herramientas que ven los agentes externos.
//!
//! El bucle es nuestro: se pide una respuesta, se ejecutan las herramientas que pide y se repite
//! hasta que termina. Todo ocurre en el hilo de [`Chat`]; la ventana manda [`Command`] y recoge
//! [`Event`] entre fotogramas. Este crate NO conoce Bevy.
//!
//! El modelo lo pone el usuario (ADR-0019): un proveedor del catálogo, cualquier servicio compatible con OpenAI o con
//! Anthropic, o uno que corra en su equipo. [`provider`] dice con quién se habla y los módulos
//! `claude` y `openai`, cómo.
//!
//! También puede usar su plan de ChatGPT, entrando con el navegador (ADR-0020, `session`).
//!
//! Las claves son del usuario y solo viven en el almacén de credenciales del sistema ([`key`]):
//! nunca en un archivo, en un proyecto ni en el registro.

mod attach;
mod chat;
mod claude;
mod conversation;
mod http;
pub mod key;
mod model;
mod openai;
mod problem;
pub mod provider;
mod responses;
mod session;
mod wire;

pub use attach::{Attachment, EXTENSIONS, MAX_FILES};
pub use chat::{Chat, Command, End, Event, KeyState, Parts};
pub(crate) use chat::{MAX_FAILURES, MAX_STEPS};
pub use key::{ApiKey, KeyStore, SystemStore};
pub use model::Usage;
pub use problem::{Fix, Problem};
pub use provider::{ModelInfo, ModelRef, Protocol, Provider, Providers, Route};
pub use session::Endpoints;
