//! Las MISMAS herramientas, sin puerto ni token, para el chat de dentro de la aplicación.

use std::time::Duration;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::bridge::{Bridge, Jobs};
use crate::tools::Tools;

/// Lo que hay que contarle al modelo de cada herramienta.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON Schema de los argumentos.
    pub schema: Value,
}

/// Lo que devuelve una llamada. Un fallo también es texto: el modelo lo lee y se corrige.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub text: String,
    pub is_error: bool,
}

impl Outcome {
    pub fn error(why: impl std::fmt::Display) -> Self {
        Outcome {
            text: json!({ "error": { "message": why.to_string() } }).to_string(),
            is_error: true,
        }
    }
}

#[derive(Clone)]
pub struct LocalTools(Tools);

impl LocalTools {
    /// `wake` despierta a la ventana cuando hay algo en la cola, como en el servidor. Hay que
    /// llamarlas dentro de un runtime de tokio.
    pub fn new(
        wake: impl Fn() + Send + Sync + 'static,
        app_timeout: Duration,
        compute_timeout: Duration,
    ) -> (LocalTools, Jobs) {
        let (bridge, jobs) = Bridge::new(Box::new(wake), app_timeout);
        (LocalTools(Tools::new(bridge, compute_timeout)), jobs)
    }

    /// Siempre en el mismo orden: la lista va al principio de cada petición y, si cambiara, se
    /// perdería la caché.
    pub fn list(&self) -> Vec<ToolSpec> {
        let mut all: Vec<ToolSpec> = self
            .0
            .list()
            .into_iter()
            .map(|t| ToolSpec {
                name: t.name.to_string(),
                description: t.description.unwrap_or_default().to_string(),
                schema: Value::Object((*t.input_schema).clone()),
            })
            .collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        all
    }

    pub async fn call(&self, name: &str, args: Value) -> Outcome {
        let t = &self.0;
        let answer = match name {
            "get_document" => with(args, |a| t.get_document(a)).await,
            "edit_document" => with(args, |a| t.edit_document(a)).await,
            "generate_pattern" => with(args, |a| t.generate_pattern(a)).await,
            "design_from_tree" => with(args, |a| t.design_from_tree(a)).await,
            "sketch_figure" => with(args, |a| t.sketch_figure(a)).await,
            "edit_tree" => with(args, |a| t.edit_tree(a)).await,
            "draw_tree" => with(args, |a| t.draw_tree(a)).await,
            "assign_folds" => with(args, |a| t.assign_folds(a)).await,
            "validate" => with(args, |a| t.validate(a)).await,
            "history" => with(args, |a| t.history(a)).await,
            "simulate_3d" => with(args, |a| t.simulate_3d(a)).await,
            other => return Outcome::error(format!("no existe la herramienta «{other}»")),
        };
        match answer {
            Ok(Ok(r)) | Ok(Err(r)) => outcome(&r),
            Err(why) => Outcome::error(format!("argumentos no válidos: {why}")),
        }
    }
}

type Answer = Result<CallToolResult, CallToolResult>;

/// Lee los argumentos y llama. Lo que no encaja con el esquema no llega a la herramienta.
async fn with<A: DeserializeOwned, F: std::future::Future<Output = Answer>>(
    args: Value,
    call: impl FnOnce(Parameters<A>) -> F,
) -> Result<Answer, serde_json::Error> {
    let args = serde_json::from_value(args)?;
    Ok(call(Parameters(args)).await)
}

fn outcome(result: &CallToolResult) -> Outcome {
    let text: Vec<&str> =
        result.content.iter().filter_map(|c| c.as_text()).map(|t| t.text.as_str()).collect();
    Outcome { text: text.join("\n"), is_error: result.is_error == Some(true) }
}
