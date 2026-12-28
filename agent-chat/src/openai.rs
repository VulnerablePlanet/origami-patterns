//! El protocolo Chat Completions de OpenAI, que hablan casi todos los servicios y los modelos
//! locales. Cada uno lo entiende a su manera: se manda lo mínimo y se lee con tolerancia.

use reqwest::header::CONTENT_TYPE;
use serde_json::{json, Value};

use crate::attach::{Attachment, Content};
use crate::conversation::{text_file, told, unseen_image, Call, Reply, Turn};
use crate::http::{body, client, lines, send, signed};
use crate::key::ApiKey;
use crate::model::Usage;
use crate::problem::{of_status, Failure, Kind};
use crate::provider::{ModelInfo, Provider};
use crate::wire::{arguments, Answer, Ask, Heard, Stop};

/// Los modelos que dice tener, sin los que no conversan.
pub(crate) async fn models(
    provider: &Provider,
    key: Option<&ApiKey>,
) -> Result<Vec<ModelInfo>, Failure> {
    let request = client(provider.is_local())?.get(format!("{}/models", provider.url));
    let response = match send(signed(request, key), of_status).await {
        // Aquí un 404 no es que falte un modelo: es que no hay lista.
        Err(f) if f.kind == Kind::NoModel => return Err(Failure::new(Kind::Broken, "HTTP 404")),
        other => other?,
    };
    let body = body(response).await?;
    let list: Value = serde_json::from_slice(&body)
        .map_err(|_| Failure::new(Kind::Broken, "la respuesta no es una lista de modelos"))?;
    let items = list["data"].as_array().or_else(|| list.as_array());
    let Some(items) = items else {
        return Err(Failure::new(Kind::Broken, "la respuesta no es una lista de modelos"));
    };
    let mut models: Vec<ModelInfo> = items.iter().filter_map(listed).collect();
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    Ok(models)
}

fn listed(item: &Value) -> Option<ModelInfo> {
    const MUTE: [&str; 12] = [
        "embed",
        "whisper",
        "tts",
        "dall-e",
        "moderation",
        "transcribe",
        "realtime",
        "-image",
        "imagen",
        "rerank",
        "sora",
        "veo-",
    ];
    let id = item["id"].as_str().filter(|id| !id.is_empty())?;
    let low = id.to_lowercase();
    if MUTE.iter().any(|m| low.contains(m)) {
        return None;
    }
    let mut model = ModelInfo::new(id);
    model.name = item["name"].as_str().unwrap_or_default().to_string();
    if let Some(input) = item["architecture"]["input_modalities"].as_array() {
        model.images = input.iter().any(|i| i == "image");
    }
    Some(model)
}

pub(crate) async fn ask(
    key: Option<&ApiKey>,
    ask: &Ask<'_>,
    heard: &(dyn Fn(Heard) + Sync),
) -> Result<Answer, Failure> {
    let provider = &ask.route.provider;
    let request = client(provider.is_local())?
        .post(format!("{}/chat/completions", provider.url))
        .header(CONTENT_TYPE, "application/json")
        .body(request(ask).to_string());
    let response = send(signed(request, key), of_status).await?;
    let kind = response.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok());
    // Los hay que no saben contestar a trozos.
    let whole = kind.is_some_and(|k| k.starts_with("application/json"));
    let mut heap = Heap::default();
    if whole {
        heap.event(&String::from_utf8_lossy(&body(response).await?), heard)?;
        heap.closed = true;
    } else {
        lines(response, |line| {
            heap.line(line, heard)?;
            Ok(heap.closed)
        })
        .await?;
    }
    heap.answer(ask)
}

fn request(ask: &Ask) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": ask.system })];
    for turn in ask.turns {
        match turn {
            Turn::User { text, files } if files.is_empty() => {
                messages.push(json!({ "role": "user", "content": text }));
            }
            Turn::User { text, files } => {
                let mut content: Vec<_> =
                    files.iter().map(|f| file(f, ask.route.model.images)).collect();
                if !text.is_empty() {
                    content.push(json!({ "type": "text", "text": text }));
                }
                messages.push(json!({ "role": "user", "content": content }));
            }
            Turn::Model(reply) => messages.push(assistant(reply, reply.origin == ask.origin)),
            Turn::Results(results) => {
                let sees = ask.route.model.images;
                messages.extend(results.iter().map(|(call, outcome)| {
                    let mark = if outcome.is_error { "ERROR: " } else { "" };
                    let text = format!("{mark}{}", told(outcome, sees));
                    json!({ "role": "tool", "tool_call_id": call.id, "content": text })
                }));
                // Aquí el resultado de una herramienta solo admite texto: las imágenes van detrás
                // de TODOS los resultados, como si las adjuntara el usuario.
                let images: Vec<_> = results.iter().flat_map(|(_, o)| &o.images).collect();
                if sees && !images.is_empty() {
                    let note = "[the pictures returned by the tools above, in order]";
                    let mut content = vec![json!({ "type": "text", "text": note })];
                    content.extend(images.iter().map(|i| image(&i.media, &i.data)));
                    messages.push(json!({ "role": "user", "content": content }));
                }
            }
        }
    }
    let tools: Vec<_> = ask
        .tools
        .iter()
        .map(|t| {
            json!({ "type": "function", "function": {
                "name": t.name, "description": t.description, "parameters": t.schema,
            }})
        })
        .collect();
    json!({
        "model": ask.route.model.id, "messages": messages, "tools": tools,
        "stream": true, "stream_options": { "include_usage": true },
    })
}

fn assistant(reply: &Reply, own: bool) -> Value {
    let mut message = json!({ "role": "assistant", "content": reply.text });
    // También sin llamadas: habiendo herramientas, DeepSeek lo exige en todas las respuestas.
    if let Some(reasoning) = reply.reasoning.as_ref().filter(|_| own) {
        message["reasoning_content"] = reasoning.as_str().into();
    }
    if reply.calls.is_empty() {
        return message;
    }
    let calls: Vec<_> = reply
        .calls
        .iter()
        .map(|c| {
            let input = c.input.as_ref().map_or_else(|_| "{}".to_string(), Value::to_string);
            let function = json!({ "name": c.name, "arguments": input });
            let mut call = json!({ "id": c.id, "type": "function", "function": function });
            if let Some(extra) = c.extra.as_ref().filter(|_| own) {
                call["extra_content"] = extra.clone();
            }
            call
        })
        .collect();
    message["tool_calls"] = calls.into();
    message
}

fn image(media: &str, data: &str) -> Value {
    let url = format!("data:{media};base64,{data}");
    json!({ "type": "image_url", "image_url": { "url": url } })
}

fn file(file: &Attachment, sees: bool) -> Value {
    let text = match &file.content {
        Content::Image { media, data } if sees => {
            return image(media, data);
        }
        Content::Image { .. } => unseen_image(&file.name),
        Content::Text(text) => text_file(&file.name, text),
    };
    json!({ "type": "text", "text": text })
}

/// Lo que se va juntando de la respuesta.
#[derive(Default)]
struct Heap {
    text: String,
    reasoning: Option<String>,
    calls: Vec<Part>,
    finish: Option<String>,
    usage: Usage,
    closed: bool,
}

#[derive(Default)]
struct Part {
    index: Option<u64>,
    /// El de ellos; hacia fuera se usa uno nuestro.
    id: String,
    name: String,
    arguments: String,
    extra: Option<Value>,
}

impl Heap {
    fn line(&mut self, line: &str, heard: &(dyn Fn(Heard) + Sync)) -> Result<(), Failure> {
        let Some(data) = line.trim_end().strip_prefix("data:").map(str::trim) else {
            return Ok(());
        };
        if data == "[DONE]" {
            self.closed = true;
            return Ok(());
        }
        self.event(data, heard)
    }

    fn event(&mut self, data: &str, heard: &(dyn Fn(Heard) + Sync)) -> Result<(), Failure> {
        if data.is_empty() {
            return Ok(());
        }
        let event: Value = serde_json::from_str(data)
            .map_err(|_| Failure::new(Kind::Broken, "un trozo de la respuesta no se entiende"))?;
        if event.get("error").is_some_and(|e| !e.is_null()) {
            let status = event["error"]["code"].as_u64().and_then(|c| u16::try_from(c).ok());
            let failure = of_status(status.filter(|s| *s >= 400).unwrap_or(500), data, None);
            return Err(failure);
        }
        self.count(&event["usage"]);
        let choice = &event["choices"][0];
        if let Some(why) = choice["finish_reason"].as_str() {
            self.finish = Some(why.to_string());
        }
        // Entera, viene en `message`.
        let delta = if choice["delta"].is_object() { &choice["delta"] } else { &choice["message"] };
        if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            self.text.push_str(text);
            heard(Heard::Text(text.to_string()));
        }
        if let Some(text) = delta["reasoning_content"].as_str() {
            self.reasoning.get_or_insert_default().push_str(text);
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            self.call(call);
        }
        Ok(())
    }

    fn call(&mut self, piece: &Value) {
        let index = piece["index"].as_u64();
        let id = piece["id"].as_str().unwrap_or_default();
        let name = piece["function"]["name"].as_str().unwrap_or_default();
        // Los hay que no numeran, o que ponen el mismo número a llamadas distintas.
        let same =
            |p: &Part| p.index == index && (name.is_empty() || (!id.is_empty() && p.id == id));
        let at = self.calls.iter().rposition(same).unwrap_or_else(|| {
            self.calls.push(Part { index, id: id.to_string(), ..Default::default() });
            self.calls.len() - 1
        });
        let part = &mut self.calls[at];
        if part.name.is_empty() {
            part.name = name.to_string();
        }
        match &piece["function"]["arguments"] {
            Value::String(more) => part.arguments.push_str(more),
            Value::Null => {}
            whole => part.arguments = whole.to_string(),
        }
        if let Some(extra) = piece.get("extra_content").filter(|e| !e.is_null()) {
            part.extra = Some(extra.clone());
        }
    }

    fn count(&mut self, usage: &Value) {
        let n = |key: &str| usage[key].as_u64().unwrap_or(0);
        let tokens = n("prompt_tokens") + n("completion_tokens");
        if tokens > 0 {
            // OpenRouter dice lo que ha cobrado.
            self.usage = Usage::counted(tokens, usage["cost"].as_f64());
        }
    }

    fn answer(self, ask: &Ask) -> Result<Answer, Failure> {
        let calls: Vec<_> = self.calls.into_iter().filter(|c| !c.name.is_empty()).collect();
        let stop = match self.finish.as_deref() {
            Some("length") => Stop::Failed(Kind::OutputLimit),
            Some("content_filter") => Stop::Refused,
            // Sin final ni cierre, puede faltar media llamada.
            None if !self.closed => return Err(Kind::Cut.into()),
            _ if !calls.is_empty() => Stop::Tools,
            _ => Stop::Done,
        };
        // Los identificadores, nuestros: hay servicios que los repiten en cada respuesta, y otros
        // que solo admiten nueve letras y números.
        let before: usize =
            ask.turns.iter().map(|t| if let Turn::Results(r) = t { r.len() } else { 0 }).sum();
        let calls = calls
            .into_iter()
            .enumerate()
            .map(|(i, part)| Call {
                id: format!("call{:05}", before + i),
                name: part.name,
                input: arguments(part.arguments),
                extra: part.extra,
            })
            .collect();
        let reply = Reply {
            origin: ask.origin.clone(),
            text: self.text,
            calls,
            blocks: Vec::new(),
            reasoning: self.reasoning,
            items: Vec::new(),
        };
        Ok(Answer { reply, stop, usage: self.usage })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problem::said;

    /// GARANTIZA que las llamadas se separan bien las numeren o no.
    #[test]
    fn las_llamadas_se_juntan_aunque_no_vengan_numeradas() {
        let piece = |index: Value, id: &str, name: &str, args: &str| json!({ "index": index, "id": id, "function": { "name": name, "arguments": args } });
        let join = |pieces: &[Value]| {
            let mut heap = Heap::default();
            pieces.iter().for_each(|p| heap.call(p));
            heap.calls.into_iter().map(|c| (c.name, c.arguments)).collect::<Vec<_>>()
        };
        let two = vec![("a".to_string(), "{}".to_string()), ("b".to_string(), "{}".to_string())];
        let by_number = [
            piece(json!(0), "x", "a", "{"),
            piece(json!(1), "y", "b", ""),
            piece(json!(0), "", "", "}"),
            piece(json!(1), "", "", "{}"),
        ];
        assert_eq!(join(&by_number), two);
        let same_number = [piece(json!(0), "x", "a", "{}"), piece(json!(0), "y", "b", "{}")];
        assert_eq!(join(&same_number), two);
        let no_number = [piece(Value::Null, "", "a", "{}"), piece(Value::Null, "", "b", "{}")];
        assert_eq!(join(&no_number), two);
    }

    #[test]
    fn el_mensaje_de_un_error_se_encuentra() {
        assert_eq!(said(r#"{"error":{"message":"no","code":"x"}}"#), "no · x");
        assert_eq!(said("tal cual"), "tal cual");
    }
}
