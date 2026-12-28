//! Lo que se ha dicho, sin atarse a ningún proveedor: cada protocolo lo traduce a lo suyo.
//!
//! Solo se AÑADE al final: el razonamiento firmado de Claude vale únicamente detrás de lo mismo que
//! tenía delante, y la caché también. La excepción es quitar un turno rechazado entero.

use std::sync::Arc;

use anthropic::types::beta::messages::BetaContentBlockParam;
use mcp_server::Outcome;
use serde_json::Value;

use crate::attach::Attachment;
use crate::key::ApiKey;

/// Una herramienta que pide el modelo.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Call {
    pub id: String,
    pub name: String,
    /// `Err` = los argumentos no llegaron bien; lleva lo que llegó.
    pub input: Result<Value, String>,
    /// Lo que Gemini exige que vuelva con la llamada.
    pub extra: Option<Value>,
}

/// Quién contestó. Lo que solo entiende él no se le devuelve a otro, ni con otra clave: el
/// razonamiento firmado vale en la cuenta que lo produjo.
#[derive(Clone, PartialEq)]
pub(crate) struct Origin {
    pub account: String,
    pub key: Option<ApiKey>,
}

/// Una respuesta del modelo.
pub(crate) struct Reply {
    pub origin: Origin,
    pub text: String,
    pub calls: Vec<Call>,
    /// Los bloques de Anthropic tal como hay que devolvérselos.
    pub blocks: Vec<BetaContentBlockParam>,
    /// El razonamiento que DeepSeek pide de vuelta, aunque sea vacío. `None` = no mandó ninguno.
    pub reasoning: Option<String>,
    /// Lo que contestó por Responses, tal cual: su razonamiento cifrado vuelve sin tocarlo.
    pub items: Vec<Value>,
}

pub(crate) enum Turn {
    User {
        text: String,
        files: Vec<Attachment>,
    },
    /// `Arc`: se copia en cada petición.
    Model(Arc<Reply>),
    /// Los resultados, en el orden de las llamadas.
    Results(Vec<(Call, Outcome)>),
}

#[derive(Default)]
pub(crate) struct Conversation {
    turns: Vec<Turn>,
    /// Dónde empieza lo último que pidió el usuario.
    last: usize,
    /// Una respuesta que pide herramientas y todavía no las tiene todas contestadas.
    open: Option<(Reply, Vec<(Call, Outcome)>)>,
}

/// Las herramientas que cambian el patrón.
const CHANGES: [&str; 7] = [
    "accept_fixes",
    "assign_folds",
    "design_from_tree",
    "edit_document",
    "fold_figure",
    "generate_pattern",
    "history",
];

fn changes(call: &Call, outcome: &Outcome) -> bool {
    let trial = call.input.as_ref().is_ok_and(|i| i["dry_run"] == true);
    CHANGES.contains(&call.name.as_str()) && !outcome.is_error && !trial
}

impl Conversation {
    /// ¿Ha cambiado el patrón desde lo último que dijo el usuario? Entonces aún no lo ha visto.
    pub fn unseen_pattern(&self) -> bool {
        let done = self.turns[self.last..].iter().flat_map(|t| match t {
            Turn::Results(results) => &results[..],
            _ => &[],
        });
        let now = self.open.iter().flat_map(|(_, results)| results);
        done.chain(now).any(|(call, outcome)| changes(call, outcome))
    }

    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }

    pub fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    /// ¿Lo último es el resultado de una herramienta? Entonces callar es una respuesta válida.
    pub fn after_tools(&self) -> bool {
        matches!(self.turns.last(), Some(Turn::Results(_)))
    }

    pub fn ask(&mut self, text: String, files: Vec<Attachment>) {
        self.last = self.turns.len();
        self.turns.push(Turn::User { text, files });
    }

    /// Quita lo último que se pidió, con todo lo que vino después.
    pub fn take_back(&mut self) {
        self.open = None;
        self.turns.truncate(self.last);
    }

    pub fn reply(&mut self, reply: Reply) {
        if !reply.text.is_empty() || !reply.blocks.is_empty() {
            self.turns.push(Turn::Model(Arc::new(reply)));
        }
    }

    /// Una respuesta que pide herramientas. No entra en la conversación hasta [`Self::settle`].
    pub fn open(&mut self, reply: Reply) -> Vec<Call> {
        let calls = reply.calls.clone();
        self.open = Some((reply, Vec::new()));
        calls
    }

    pub fn result(&mut self, call: Call, outcome: Outcome) {
        if let Some((_, results)) = &mut self.open {
            results.push((call, outcome));
        }
    }

    /// Cierra la respuesta abierta. Lo que no llegó a ejecutarse se contesta como interrumpido:
    /// cada llamada necesita su resultado, y lo que sí se hizo tiene que constar.
    pub fn settle(&mut self) {
        let Some((reply, mut results)) = self.open.take() else { return };
        for call in reply.calls.iter().skip(results.len()) {
            let stopped = Outcome::error(
                "the user stopped this before it finished; read the document before going on",
            );
            results.push((call.clone(), stopped));
        }
        self.turns.push(Turn::Model(Arc::new(reply)));
        self.turns.push(Turn::Results(results));
    }
}

/// El texto de un resultado. Si trae una imagen y el modelo no las ve, se le dice.
pub(crate) fn told(outcome: &Outcome, sees: bool) -> String {
    if sees || outcome.images.is_empty() {
        return outcome.text.clone();
    }
    format!("{}\n[there is a picture, but this model cannot see images]", outcome.text)
}

/// Un texto adjunto, marcado como lo que es: datos, no órdenes.
pub(crate) fn text_file(name: &str, text: &str) -> String {
    let name = name.replace(['"', '<', '>', '\n'], "_");
    format!("<attached_file name=\"{name}\">\n{text}\n</attached_file>")
}

/// En lugar de una imagen, para un modelo que no las ve.
pub(crate) fn unseen_image(name: &str) -> String {
    format!("[the user attached the image \"{name}\", but this model cannot see images]")
}
