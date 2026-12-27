//! El protocolo de Anthropic, con su SDK.

use anthropic::types::beta::messages::{
    BetaCacheControl, BetaCacheControlEphemeral, BetaContentBlock, BetaEffortLevel,
    BetaFallbacksParam, BetaMessage, BetaMessageParam, BetaOutputConfig, BetaStopReason, BetaTool,
    BetaToolInputSchema, BetaToolUnion, MessageCreateParams,
};
use anthropic::types::beta::AnthropicBeta;
use anthropic::types::models::ModelListParams;
use anthropic::{Client, Error};
use mcp_server::ToolSpec;
use serde_json::{json, Value};

use crate::attach::{Attachment, Content};
use crate::conversation::{text_file, told, unseen_image, Call, Origin, Reply, Turn};
use crate::model::{Model, Usage};
use crate::problem::{Failure, Kind};
use crate::provider::{ModelInfo, Route};
use crate::wire::{Answer, Ask, Heard, Stop};

const MAX_TOKENS: i64 = 64_000;
/// Otros servicios con este protocolo suelen admitir menos.
const MAX_TOKENS_ELSEWHERE: i64 = 16_000;
/// Donde el SDK deja los argumentos que no llegaron enteros.
const INVALID_JSON: &str = "INVALID_JSON";

pub(crate) async fn models(client: &Client) -> Result<Vec<ModelInfo>, Failure> {
    let page = client.models().list(ModelListParams::default()).await.map_err(Error::from)?;
    let named = |m: &anthropic::types::models::ModelInfo| ModelInfo {
        name: m.display_name.clone(),
        ..ModelInfo::new(&m.id)
    };
    Ok(page.data.iter().map(named).collect())
}

pub(crate) async fn ask(
    client: &Client,
    ask: &Ask<'_>,
    heard: &(dyn Fn(Heard) + Sync),
) -> Result<Answer, Failure> {
    let mut stream = client
        .beta()
        .messages()
        .create_stream(request(ask))
        .accumulate()
        .await
        .map_err(Error::from)?;
    while let Some(event) = stream.try_next().await.map_err(Error::from)? {
        if let Some(text) = event.text_delta() {
            heard(Heard::Text(text.to_string()));
        }
    }
    let message = stream.final_message().await.map_err(Error::from)?;
    for block in &message.content {
        if let BetaContentBlock::Fallback(relay) = block {
            heard(Heard::Relay(relay.to.model.to_string()));
        }
    }
    let known = ask.route.provider.official().then(|| Model::from_id(&ask.route.model.id));
    let usage = Usage::of(known.flatten(), &message.usage);
    let stop = match &message.stop_reason {
        Some(BetaStopReason::EndTurn | BetaStopReason::StopSequence) => Stop::Done,
        Some(BetaStopReason::ToolUse) => Stop::Tools,
        Some(BetaStopReason::Refusal) => Stop::Refused,
        Some(BetaStopReason::ModelContextWindowExceeded) => Stop::Failed(Kind::TooLong),
        Some(BetaStopReason::MaxTokens) => Stop::Failed(Kind::OutputLimit),
        _ => Stop::Failed(Kind::Cut),
    };
    Ok(Answer { reply: reply(ask.origin.clone(), message), stop, usage })
}

fn reply(origin: Origin, message: BetaMessage) -> Reply {
    let calls = message
        .tool_uses()
        .map(|call| Call {
            id: call.id.clone(),
            name: call.name.clone(),
            input: match call.input.get(INVALID_JSON) {
                Some(broken) => Err(broken.to_string()),
                None => Ok(call.input.clone()),
            },
            extra: None,
        })
        .collect();
    let text = message
        .content
        .iter()
        .filter_map(
            |b| if let BetaContentBlock::Text(t) = b { Some(t.text.as_str()) } else { None },
        )
        .collect();
    // Como hay que devolvérsela. La API no admite textos vacíos ni, si otro modelo tomó el relevo,
    // el razonamiento y las llamadas del que se negó.
    let relay = message.content.iter().rposition(|b| matches!(b, BetaContentBlock::Fallback(_)));
    let blocks = message
        .content
        .into_iter()
        .enumerate()
        .filter(|(i, block)| match block {
            BetaContentBlock::Text(t) => !t.text.is_empty(),
            BetaContentBlock::Fallback(_) => true,
            _ => relay.is_none_or(|relay| *i > relay),
        })
        .map(|(_, block)| block.into())
        .collect();
    Reply { origin, text, calls, blocks, reasoning: None, items: Vec::new() }
}

fn request(ask: &Ask) -> MessageCreateParams {
    let Route { provider, model } = ask.route;
    let official = provider.official();
    let tools: Vec<BetaToolUnion> = ask.tools.iter().map(|t| tool(t, official)).collect();
    let limit = if official { MAX_TOKENS } else { MAX_TOKENS_ELSEWHERE };
    let mut params = MessageCreateParams::new(model.id.as_str(), messages(ask), limit)
        .system(ask.system)
        .tools(tools);
    // Lo que no es de todos los servicios que hablan este protocolo.
    if !official {
        return params;
    }
    params = params.cache_control(BetaCacheControl::from(BetaCacheControlEphemeral::new()));
    // Uno que ha añadido el usuario puede no admitir lo demás.
    let Some(known) = Model::from_id(&model.id) else { return params };
    params = params.output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Medium));
    if known.has_fallback() {
        params = params
            .fallbacks(BetaFallbacksParam::Default)
            .add_beta(AnthropicBeta::ServerSideFallback2026_07_01);
    }
    params
}

fn tool(t: &ToolSpec, official: bool) -> BetaToolUnion {
    let tool = BetaTool::new(t.name.clone(), BetaToolInputSchema::from_raw(t.schema.clone()))
        .description(t.description.clone());
    if official { tool.eager_input_streaming(true) } else { tool }.into()
}

fn messages(ask: &Ask) -> Vec<BetaMessageParam> {
    ask.turns
        .iter()
        .map(|turn| match turn {
            Turn::User { text, files } if files.is_empty() => BetaMessageParam::user(text.as_str()),
            Turn::User { text, files } => {
                let mut content: Vec<_> =
                    files.iter().map(|f| file(f, ask.route.model.images)).collect();
                if !text.is_empty() {
                    content.push(json!({ "type": "text", "text": text }));
                }
                raw("user", content)
            }
            Turn::Model(reply) if reply.origin == ask.origin && !reply.blocks.is_empty() => {
                BetaMessageParam::assistant(reply.blocks.clone())
            }
            // De otro proveedor, o de otra cuenta: lo dicho y lo hecho, sin su razonamiento.
            Turn::Model(reply) => {
                let mut content = Vec::new();
                if !reply.text.trim().is_empty() {
                    content.push(json!({ "type": "text", "text": reply.text }));
                }
                content.extend(reply.calls.iter().map(|c| {
                    let input = c.input.clone().unwrap_or_else(|_| json!({}));
                    json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": input })
                }));
                raw("assistant", content)
            }
            Turn::Results(results) => {
                let sees = ask.route.model.images;
                let content = results.iter().map(|(call, outcome)| {
                    let text = told(outcome, sees);
                    let content = if sees && !outcome.images.is_empty() {
                        let shown = outcome.images.iter().map(|i| image(&i.media, &i.data));
                        std::iter::once(json!({ "type": "text", "text": text }))
                            .chain(shown)
                            .collect()
                    } else {
                        json!(text)
                    };
                    json!({
                        "type": "tool_result", "tool_use_id": call.id,
                        "content": content, "is_error": outcome.is_error,
                    })
                });
                raw("user", content.collect())
            }
        })
        .collect()
}

fn raw(role: &str, content: Vec<Value>) -> BetaMessageParam {
    BetaMessageParam::from_raw(json!({ "role": role, "content": content }))
}

fn image(media: &str, data: &str) -> Value {
    json!({
        "type": "image",
        "source": { "type": "base64", "media_type": media, "data": data },
    })
}

fn file(file: &Attachment, sees: bool) -> Value {
    match &file.content {
        Content::Image { media, data } if sees => image(media, data),
        Content::Image { .. } => json!({ "type": "text", "text": unseen_image(&file.name) }),
        Content::Text(text) => json!({ "type": "text", "text": text_file(&file.name, text) }),
    }
}
