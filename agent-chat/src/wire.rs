//! Lo que los dos protocolos tienen en común.

use mcp_server::ToolSpec;

use crate::conversation::{Origin, Reply, Turn};
use crate::model::Usage;
use crate::problem::Kind;
use crate::provider::Route;

/// Una petición.
pub(crate) struct Ask<'a> {
    pub route: &'a Route,
    pub origin: Origin,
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
