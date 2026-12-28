//! Lo que los dos protocolos tienen en común.

use mcp_server::ToolSpec;
use serde_json::{json, Value};

use crate::conversation::{Origin, Reply, Turn};
use crate::key::ApiKey;
use crate::model::Usage;
use crate::problem::Kind;
use crate::provider::Route;

/// Una petición.
pub(crate) struct Ask<'a> {
    pub route: &'a Route,
    pub origin: Origin,
    /// Con qué se firma.
    pub key: Option<&'a ApiKey>,
    pub system: &'a str,
    pub tools: &'a [ToolSpec],
    pub turns: &'a [Turn],
}

/// Lo que va llegando.
pub(crate) enum Heard {
    Text(String),
    /// Contesta otro modelo.
    Relay(String),
}

pub(crate) struct Answer {
    pub reply: Reply,
    pub stop: Stop,
    pub usage: Usage,
}

pub(crate) enum Stop {
    Done,
    Tools,
    Refused,
    Failed(Kind),
}

/// Los argumentos de una llamada, que llegan como texto. `Err` = no se entienden.
pub(crate) fn arguments(text: String) -> Result<Value, String> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    match serde_json::from_str(&text) {
        Ok(value @ Value::Object(_)) => Ok(value),
        _ => Err(text),
    }
}
