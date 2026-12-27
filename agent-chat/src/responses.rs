//! La API Responses de OpenAI con el plan de ChatGPT del usuario (ADR-0020).
//!
//! No guarda nada en su lado (`store: false`): cada petición lleva la conversación entera, y lo que
//! contestó el modelo vuelve tal cual, con su razonamiento cifrado.

use reqwest::header::CONTENT_TYPE;
use serde_json::{json, Value};

use crate::attach::{Attachment, Content};
use crate::conversation::{text_file, told, unseen_image, Call, Reply, Turn};
use crate::http::{body, client, lines, send, signed};
use crate::key::ApiKey;
use crate::model::Usage;
use crate::problem::{of_plan, Failure, Kind};
use crate::provider::ModelInfo;
use crate::wire::{arguments, Answer, Ask, Heard, Stop};

/// Con el plan, las herramientas solo se admiten agrupadas.
const GROUP: &str = "editor";

pub(crate) async fn models(api: &str, key: &ApiKey) -> Result<Vec<ModelInfo>, Failure> {
    let request = signed(client(false)?.get(format!("{api}/models")), Some(key));
    let body = body(send(request, of_plan).await?).await?;
    let list: Value = serde_json::from_slice(&body).unwrap_or_default();
    let Some(items) = list["models"].as_array() else {
        return Err(Failure::new(Kind::Broken, "la respuesta no es una lista de modelos"));
    };
    let listed = items.iter().filter(|m| m["visibility"] == "list").filter_map(|m| {
        let mut model = ModelInfo::new(m["slug"].as_str().filter(|s| !s.is_empty())?);
        model.name = m["display_name"].as_str().unwrap_or_default().to_string();
        model.images = match m["input_modalities"].as_array() {
            Some(input) => input.iter().any(|i| i == "image"),
            None => true,
        };
        Some(model)
    });
    Ok(listed.collect())
}

pub(crate) async fn ask(
    api: &str,
    key: Option<&ApiKey>,
    ask: &Ask<'_>,
    heard: &(dyn Fn(Heard) + Sync),
) -> Result<Answer, Failure> {
    let request = client(false)?
        .post(format!("{api}/responses"))
        .header(CONTENT_TYPE, "application/json")
        .body(request(ask).to_string());
    let response = send(signed(request, key), of_plan).await?;
    let mut heap = Heap::default();
    lines(response, |line| {
        if let Some(data) = line.trim_end().strip_prefix("data:").map(str::trim) {
            heap.event(data, heard)?;
        }
        Ok(heap.stop.is_some())
    })
    .await?;
    heap.answer(ask)
}

fn request(ask: &Ask) -> Value {
    let mut input = Vec::new();
    // Los identificadores de las últimas llamadas, si volvieron tal como los puso el modelo.
    let mut theirs: Vec<Value> = Vec::new();
    for turn in ask.turns {
        match turn {
            Turn::User { text, files } => {
                let mut content: Vec<_> =
                    files.iter().map(|f| file(f, ask.route.model.images)).collect();
                if !text.is_empty() {
                    content.push(json!({ "type": "input_text", "text": text }));
                }
                input.push(json!({ "role": "user", "content": content }));
            }
            Turn::Model(reply) if reply.origin == ask.origin && !reply.items.is_empty() => {
                theirs = calls(&reply.items).map(|c| c["call_id"].clone()).collect();
                input.extend(reply.items.iter().cloned());
            }
            Turn::Model(reply) => {
                theirs.clear();
                if !reply.text.is_empty() {
                    input.push(json!({ "role": "assistant", "content": reply.text }));
                }
                input.extend(reply.calls.iter().map(|c| {
                    let args = c.input.as_ref().map_or_else(|_| "{}".into(), Value::to_string);
                    json!({
                        "type": "function_call", "call_id": c.id, "namespace": GROUP,
                        "name": c.name, "arguments": args,
                    })
                }));
            }
            Turn::Results(results) => {
                let sees = ask.route.model.images;
                for (i, (call, outcome)) in results.iter().enumerate() {
                    let id = theirs.get(i).cloned().unwrap_or_else(|| call.id.as_str().into());
                    let mark = if outcome.is_error { "ERROR: " } else { "" };
                    let text = format!("{mark}{}", told(outcome, sees));
                    let output = if sees && !outcome.images.is_empty() {
                        let shown = outcome.images.iter().map(|i| image(&i.media, &i.data));
                        std::iter::once(json!({ "type": "input_text", "text": text }))
                            .chain(shown)
                            .collect()
                    } else {
                        json!(text)
                    };
                    input.push(json!({
                        "type": "function_call_output", "call_id": id, "output": output,
                    }));
                }
            }
        }
    }
    let tools: Vec<_> = ask
        .tools
        .iter()
        .map(|t| {
            // Sin `strict: false` se exigirían todos los campos, también los opcionales.
            json!({
                "type": "function", "name": t.name, "description": t.description,
                "parameters": t.schema, "strict": false,
            })
        })
        .collect();
    json!({
        "model": ask.route.model.id, "instructions": ask.system, "input": input,
        "tools": [{
            "type": "namespace", "name": GROUP, "tools": tools,
            "description": "Read, draw, design, check and fold the open crease pattern.",
        }],
        "store": false, "stream": true,
    })
}

fn image(media: &str, data: &str) -> Value {
    json!({ "type": "input_image", "image_url": format!("data:{media};base64,{data}") })
}

fn file(file: &Attachment, sees: bool) -> Value {
    let text = match &file.content {
        Content::Image { media, data } if sees => {
            return image(media, data);
        }
        Content::Image { .. } => unseen_image(&file.name),
        Content::Text(text) => text_file(&file.name, text),
    };
    json!({ "type": "input_text", "text": text })
}

fn calls(items: &[Value]) -> impl Iterator<Item = &Value> {
    items.iter().filter(|i| i["type"] == "function_call")
}

/// Lo que se va juntando de la respuesta.
#[derive(Default)]
struct Heap {
    text: String,
    items: Vec<Value>,
    usage: Usage,
    refused: bool,
    /// Ha terminado. Sin esto está cortada, aunque parezca entera.
    stop: Option<Stop>,
}

impl Heap {
    fn event(&mut self, data: &str, heard: &(dyn Fn(Heard) + Sync)) -> Result<(), Failure> {
        if data.is_empty() || data == "[DONE]" {
            return Ok(());
        }
        let mut event: Value = serde_json::from_str(data)
            .map_err(|_| Failure::new(Kind::Broken, "un trozo de la respuesta no se entiende"))?;
        let kind = event["type"].as_str().unwrap_or_default().to_string();
        match kind.as_str() {
            "response.output_text.delta" => {
                if let Some(text) = event["delta"].as_str().filter(|t| !t.is_empty()) {
                    self.text.push_str(text);
                    heard(Heard::Text(text.to_string()));
                }
            }
            "response.refusal.delta" => self.refused = true,
            "response.output_item.done" => self.items.push(event["item"].take()),
            "response.completed" => {
                self.count(&event["response"]["usage"]);
                if let (true, Value::Array(all)) =
                    (self.items.is_empty(), event["response"]["output"].take())
                {
                    self.items = all;
                }
                self.stop = Some(if self.refused {
                    Stop::Refused
                } else if calls(&self.items).next().is_some() {
                    Stop::Tools
                } else {
                    Stop::Done
                });
            }
            "response.incomplete" => {
                self.count(&event["response"]["usage"]);
                let why = event["response"]["incomplete_details"]["reason"].as_str();
                self.stop = Some(match why {
                    Some("content_filter") => Stop::Refused,
                    _ => Stop::Failed(Kind::OutputLimit),
                });
            }
            "response.failed" => {
                let error = json!({ "error": event["response"]["error"].take() });
                return Err(of_plan(500, &error.to_string(), None));
            }
            "error" => {
                let error = if event["error"].is_object() { event["error"].take() } else { event };
                return Err(of_plan(500, &json!({ "error": error }).to_string(), None));
            }
            _ => {}
        }
        Ok(())
    }

    fn count(&mut self, usage: &Value) {
        let n = |key: &str| usage[key].as_u64().unwrap_or(0);
        self.usage = Usage::counted(n("input_tokens") + n("output_tokens"), None);
    }

    fn answer(self, ask: &Ask) -> Result<Answer, Failure> {
        let stop = self.stop.ok_or(Kind::Cut)?;
        let before: usize =
            ask.turns.iter().map(|t| if let Turn::Results(r) = t { r.len() } else { 0 }).sum();
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let calls = calls(&self.items)
            .enumerate()
            .map(|(i, item)| Call {
                // Nuestro, por si luego contesta otro servicio.
                id: format!("call{:05}", before + i),
                name: text(&item["name"]),
                input: arguments(text(&item["arguments"])),
                extra: None,
            })
            .collect();
        let reply = Reply {
            origin: ask.origin.clone(),
            text: self.text,
            calls,
            blocks: Vec::new(),
            reasoning: None,
            items: self.items,
        };
        Ok(Answer { reply, stop, usage: self.usage })
    }
}
