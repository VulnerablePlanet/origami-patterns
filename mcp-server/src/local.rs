//! Las MISMAS herramientas, sin puerto ni token, para el chat de dentro de la aplicación.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::bridge::{Bridge, Jobs};
use crate::tools::{Tools, SHOWS};

/// Lo que hay que contarle al modelo de cada herramienta.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON Schema de los argumentos.
    pub schema: Value,
    /// Contesta con una imagen: solo sirve a un modelo que las vea.
    pub shows: bool,
}

/// Una imagen que acompaña a un resultado.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub media: String,
    /// En base64. `Arc`: va en cada petición mientras dure la conversación.
    pub data: Arc<str>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}, {} bytes)", self.media, self.data.len())
    }
}

/// Lo que devuelve una llamada. Un fallo también es texto: el modelo lo lee y se corrige.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub text: String,
    pub images: Vec<Image>,
    pub is_error: bool,
}

impl Outcome {
    pub fn error(why: impl std::fmt::Display) -> Self {
        Outcome {
            text: json!({ "error": { "message": why.to_string() } }).to_string(),
            images: Vec::new(),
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
                shows: t.name == SHOWS,
                name: t.name.to_string(),
                description: t.description.unwrap_or_default().to_string(),
                schema: slim(Value::Object((*t.input_schema).clone()), &mut HashSet::new()),
            })
            .collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        all
    }

    pub async fn call(&self, name: &str, args: Value) -> Outcome {
        let t = &self.0;
        let answer = match name {
            "get_document" => with(args, |a| t.get_document(a)).await,
            "view_picture" => with(args, |a| t.view_picture(a)).await,
            "edit_document" => with(args, |a| t.edit_document(a)).await,
            "generate_pattern" => with(args, |a| t.generate_pattern(a)).await,
            "design_from_tree" => with(args, |a| t.design_from_tree(a)).await,
            "sketch_figure" => with(args, |a| t.sketch_figure(a)).await,
            "edit_tree" => with(args, |a| t.edit_tree(a)).await,
            "draw_tree" => with(args, |a| t.draw_tree(a)).await,
            "assign_folds" => with(args, |a| t.assign_folds(a)).await,
            "validate" => with(args, |a| t.validate(a)).await,
            "suggest_fixes" => with(args, |a| t.suggest_fixes(a)).await,
            "accept_fixes" => with(args, |a| t.accept_fixes(a)).await,
            "read_figure" => with(args, |a| t.read_figure(a)).await,
            "fold_figure" => with(args, |a| t.fold_figure(a)).await,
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

/// El esquema sin lo que a un modelo no le dice nada: va en CADA petición. Un texto repetido (qué es un
/// punto) se queda solo la primera vez. Lo que se quita lo sigue comprobando la herramienta al leer.
fn slim(schema: Value, told: &mut HashSet<String>) -> Value {
    match schema {
        Value::Object(fields) => {
            // Dentro de `properties` las claves son nombres de argumentos, no palabras del esquema.
            let keep = |(key, value): (String, Value)| {
                let noise = match (key.as_str(), &value) {
                    ("$schema" | "format", Value::String(_)) => true,
                    ("additionalProperties", Value::Bool(false)) => true,
                    ("minimum", Value::Number(n)) => n.as_f64() == Some(0.0),
                    ("description", Value::String(text)) => !told.insert(text.clone()),
                    _ => false,
                };
                (!noise).then(|| (key, slim(value, told)))
            };
            Value::Object(fields.into_iter().filter_map(keep).collect())
        }
        Value::Array(items) => items.into_iter().map(|v| slim(v, told)).collect(),
        other => other,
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
    let images = result
        .content
        .iter()
        .filter_map(|c| c.as_image())
        .map(|i| Image { media: i.mime_type.clone(), data: i.data.as_str().into() });
    Outcome {
        text: text.join("\n"),
        images: images.collect(),
        is_error: result.is_error == Some(true),
    }
}
