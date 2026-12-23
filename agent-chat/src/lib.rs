//! CHAT integrado (ADR-0018): el usuario pide en su idioma y Claude dibuja, diseña y comprueba el
//! patrón abierto con las mismas herramientas que ven los agentes externos.
//!
//! El bucle es nuestro: se pide una respuesta, se ejecutan las herramientas que pide y se repite
//! hasta que termina. Todo ocurre en el hilo de [`Chat`]; la ventana manda [`Command`] y recoge
//! [`Event`] entre fotogramas. Este crate NO conoce Bevy.
//!
//! La clave es del usuario y solo vive en el almacén de credenciales del sistema ([`key`]): nunca
//! en un archivo, en un proyecto ni en el registro.

mod chat;
mod conversation;
pub mod key;
mod model;
mod problem;

pub use chat::{Chat, Command, End, Event, KeyState, Parts};
pub use key::{ApiKey, KeyStore, SystemStore};
pub use model::{Model, Usage};
