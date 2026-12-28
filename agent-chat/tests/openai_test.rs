//! El chat entero con un servicio compatible con OpenAI: uno de mentira, en este equipo.

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use agent_chat::{Attachment, Command, End, Event, Fix, KeyState};
use serde_json::{json, Value};
use support::*;

struct Heard {
    head: String,
    body: Value,
}

/// Contesta lo que se le diga, por orden, y apunta lo que recibe.
struct Service {
    url: String,
    heard: Arc<Mutex<Vec<Heard>>>,
}

fn service(answers: Vec<String>) -> Service {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let heard = Arc::new(Mutex::new(Vec::new()));
    let notes = heard.clone();
    std::thread::spawn(move || {
        for answer in answers {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            while reader.read_line(&mut head).unwrap() > 2 {}
            let size = head
                .to_lowercase()
                .lines()
                .find_map(|l| l.strip_prefix("content-length: ").map(|n| n.parse().unwrap()))
                .unwrap_or(0);
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            let body = serde_json::from_slice(&body).unwrap_or_default();
            notes.lock().unwrap().push(Heard { head, body });
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    Service { url, heard }
}

fn http(status: &str, kind: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\ncontent-type: {kind}\r\nconnection: close\r\n\r\n{body}")
}

fn stream(events: &[Value]) -> String {
    let lines: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    http("200 OK", "text/event-stream", &format!(": hola\n\n{lines}data: [DONE]\n\n"))
}

fn says(text: &str) -> String {
    stream(&[json!({ "choices": [{ "delta": { "content": text }, "finish_reason": "stop" }] })])
}

/// Pide un miura, en trozos, como lo hacen DeepSeek y Gemini.
fn draws() -> String {
    let args = miura().to_string();
    let (a, b) = args.split_at(9);
    let delta = |d: Value| json!({ "choices": [{ "delta": d }] });
    stream(&[
        delta(json!({ "reasoning_content": "pienso" })),
        delta(json!({ "content": "Voy." })),
        delta(json!({ "tool_calls": [{
            "index": 0, "id": "suyo", "type": "function",
            "function": { "name": "generate_pattern", "arguments": a },
            "extra_content": { "google": { "thought_signature": "firma" } },
        }] })),
        delta(json!({ "tool_calls": [{ "index": 0, "function": { "arguments": b } }] })),
        json!({ "choices": [{ "delta": {}, "finish_reason": "tool_calls" }] }),
        json!({ "choices": [], "usage": { "prompt_tokens": 100, "completion_tokens": 5 } }),
    ])
}

impl Service {
    fn body(&self, i: usize) -> Value {
        self.heard.lock().unwrap()[i].body.clone()
    }
}

/// GARANTIZA el ciclo entero con herramientas, y que vuelve lo que cada servicio exige de vuelta.
#[test]
fn dibuja_con_un_servicio_compatible() {
    let service = service(vec![draws(), says("Hecho.")]);
    let mut rig = ready();
    let before = rig.doc.clone();
    rig.send_to("Haz un miura", other(&service.url));
    let (seen, end) = rig.finish();
    assert_eq!(end, End::Done);
    assert_eq!(text(&seen), "Voy.Hecho.");
    assert!(seen.contains(&Event::ToolFinished { ok: true }));
    assert_ne!(rig.doc, before);

    let first = service.body(0);
    assert_eq!((&first["model"], &first["stream"]), (&json!("modelo"), &json!(true)));
    assert_eq!(first["tools"].as_array().unwrap().len(), 15);
    let second = service.body(1)["messages"].clone();
    assert_eq!(second[2]["reasoning_content"], "pienso");
    let call = &second[2]["tool_calls"][0];
    assert_eq!(call["extra_content"]["google"]["thought_signature"], "firma");
    assert_eq!(second[3]["tool_call_id"], call["id"]);
    let head = service.heard.lock().unwrap()[0].head.to_lowercase();
    assert!(!head.contains("authorization"), "la clave de Claude no es de este servicio");
}

/// GARANTIZA que el razonamiento vuelve entero aunque la respuesta no pidiera herramientas, o
/// viniera vacío: DeepSeek rechaza la conversación si falta en alguna. A quien no razona no se le
/// manda el campo.
#[test]
fn el_razonamiento_vuelve_en_todas_las_respuestas() {
    let thinks = |thought: Value, text: &str| {
        stream(&[
            json!({ "choices": [{ "delta": { "reasoning_content": thought } }] }),
            json!({ "choices": [{
                "delta": { "content": text, "reasoning_content": null }, "finish_reason": "stop",
            }] }),
        ])
    };
    let service = service(vec![
        thinks(json!("repaso"), "Uno."),
        thinks(json!(""), "Dos."),
        thinks(Value::Null, "Tres."),
        says("Cuatro."),
    ]);
    let mut rig = ready();
    for ask in ["a", "b", "c", "d"] {
        rig.send_to(ask, other(&service.url));
        assert_eq!(rig.finish().1, End::Done);
    }
    let sent = service.body(3)["messages"].clone();
    assert_eq!(sent[2]["reasoning_content"], "repaso");
    assert_eq!(sent[4]["reasoning_content"], "");
    assert!(sent[6].get("reasoning_content").is_none());
}

/// GARANTIZA que se puede cambiar de proveedor a mitad: llega lo dicho y lo hecho, y no lo que
/// solo entiende el anterior.
#[test]
fn se_cambia_de_proveedor_a_mitad() {
    let service = service(vec![draws(), says("Hecho."), says("Hola.")]);
    let mut rig = ready();
    rig.send_to("Haz un miura", other(&service.url));
    rig.finish();
    rig.mock.push_message_stream(message(
        json!([
            { "type": "thinking", "thinking": "", "signature": "de-claude" },
            { "type": "text", "text": "Lo veo." },
        ]),
        "end_turn",
    ));
    rig.send_to("¿Qué tal?", claude("claude-opus-5-6"));
    assert_eq!(rig.finish().1, End::Done);
    let sent = rig.body(0)["messages"].clone();
    assert_eq!(sent[1]["content"][1]["type"], "tool_use");
    assert_eq!(sent[1]["content"][1]["id"], sent[2]["content"][0]["tool_use_id"]);
    assert!(!sent.to_string().contains("pienso") && !sent.to_string().contains("firma"));

    rig.send_to("¿Y ahora?", other(&service.url));
    assert_eq!(rig.finish().1, End::Done);
    let back = service.body(2)["messages"].to_string();
    assert!(back.contains("Lo veo.") && !back.contains("de-claude"));
}

/// GARANTIZA que un corte a mitad no se da por bueno, y que un fallo del servicio se lee.
#[test]
fn los_fallos_se_repiten_o_se_explican() {
    let cut = "data: {\"choices\":[{\"delta\":{\"content\":\"a med\"}}]}\n\n";
    let service = service(vec![
        http("200 OK", "text/event-stream", cut),
        http("503 Service Unavailable", "text/html", "<html>"),
        says("Entera."),
        http("400 Bad Request", "application/json", r#"{"error":"modelo does not support tools"}"#),
    ]);
    let mut rig = ready();
    rig.send_to("a", other(&service.url));
    let (seen, end) = rig.finish();
    assert_eq!(end, End::Done);
    assert_eq!(seen.iter().filter(|e| matches!(e, Event::Retrying { .. })).count(), 2);
    assert_eq!(service.body(2)["messages"].as_array().unwrap().len(), 2, "lo cortado no vuelve");

    rig.send_to("b", other(&service.url));
    let End::Failed(why) = rig.finish().1 else { panic!() };
    assert_eq!(why.fix, Fix::OtherModel);
    assert_eq!(why.detail.as_deref(), Some("modelo does not support tools"));
}

/// GARANTIZA que se pregunta por los modelos antes de guardar nada, con la clave del formulario.
#[test]
fn se_buscan_los_modelos() {
    let list = json!({ "data": [
        { "id": "z-vision" }, { "id": "a", "name": "La A" }, { "id": "text-embedding-3" },
    ]});
    let service = service(vec![
        http("200 OK", "application/json", &list.to_string()),
        http("404 Not Found", "text/plain", "no"),
        http("302 Found\r\nlocation: https://example.com/", "text/plain", ""),
    ]);
    let mut rig = ready();
    let provider = other(&service.url).provider;
    let ask = Command::Discover { provider: provider.clone(), key: Some(key()) };
    rig.chat.send(ask.clone());
    let Event::Models { account, found } = rig.event() else { panic!() };
    assert_eq!(account, provider.account());
    let found = found.unwrap();
    let names: Vec<_> = found.iter().map(|m| (m.label(), m.images)).collect();
    assert_eq!(names, [("La A", false), ("z-vision", true)]);
    let head = service.heard.lock().unwrap()[0].head.to_lowercase();
    assert!(head.contains("authorization: bearer sk-prueba"), "{head}");
    for _ in 0..2 {
        rig.chat.send(ask.clone());
        let Event::Models { found, .. } = rig.event() else { panic!() };
        assert!(found.is_err(), "ni lista ni seguir a otro sitio con la clave");
    }
    // Sin lista de modelos la clave se acepta igual: no todos la tienen.
    rig.chat.send(Command::SaveKey { provider, key: key() });
    assert_eq!(rig.key_state(), KeyState::Checking);
    assert_eq!(rig.key_state(), KeyState::Ready { unsaved: None });
}

/// GARANTIZA que lo adjunto llega en los dos protocolos, y que a quien no ve imágenes se le dice.
#[test]
fn los_adjuntos_llegan() {
    let service = service(vec![says("Veo."), says("No veo.")]);
    let mut rig = ready();
    let files = vec![
        Attachment::read("g.png", b"\x89PNG\r\n\x1a\n").unwrap(),
        Attachment::read("a.cp", b"1 0 0 1 1").unwrap(),
    ];
    let mut route = other(&service.url);
    let send = |route| Command::Send { text: "¿Qué es?".into(), files: files.clone(), route };
    rig.chat.send(send(route.clone()));
    rig.finish();
    let sent = service.body(0)["messages"][1]["content"].clone();
    let url = sent[0]["image_url"]["url"].as_str().unwrap();
    assert!(url.starts_with("data:image/png;base64,iVBOR"), "{url}");
    assert!(sent[1]["text"].as_str().unwrap().contains("1 0 0 1 1"));
    assert_eq!(sent[2]["text"], "¿Qué es?");

    route.model.images = false;
    rig.chat.send(send(route));
    rig.finish();
    assert!(!service.body(1).to_string().contains("base64"));

    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "a" }]), "end_turn"));
    rig.send("b");
    rig.finish();
    let sent = rig.body(0)["messages"][0]["content"].clone();
    assert_eq!(sent[0]["source"]["media_type"], "image/png");
}

/// Pide mirar el dibujo y validar, en la misma respuesta.
fn looks() -> String {
    let call = |i: usize, name: &str| {
        json!({
            "index": i, "id": format!("c{i}"), "type": "function",
            "function": { "name": name, "arguments": "{}" },
        })
    };
    let calls = [call(0, "view_picture"), call(1, "validate")];
    let delta = json!({ "tool_calls": calls });
    stream(&[json!({ "choices": [{ "delta": delta, "finish_reason": "tool_calls" }] })])
}

/// GARANTIZA que el dibujo va detrás de TODOS los resultados, que es donde este protocolo admite
/// imágenes, y que a un modelo que no ve ni se le ofrece ni se le manda, tampoco lo ya mirado.
#[test]
fn el_dibujo_solo_va_a_quien_lo_ve() {
    let service = service(vec![looks(), says("Ya."), says("No veo.")]);
    let mut rig = ready();
    let seeing = other(&service.url);
    rig.send_to("¿Cómo ha quedado?", seeing.clone());
    assert_eq!(rig.finish().1, End::Done);
    let sent = service.body(1)["messages"].as_array().unwrap().clone();
    let roles: Vec<_> = sent.iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user", "assistant", "tool", "tool", "user"]);
    assert!(sent[3]["content"].as_str().unwrap().contains("legend"));
    let url = sent[5]["content"][1]["image_url"]["url"].as_str().unwrap();
    assert!(url.starts_with("data:image/png;base64,iVBORw0KGgo"));

    let mut blind = seeing;
    blind.model.images = false;
    rig.send_to("¿Y ahora?", blind);
    assert_eq!(rig.finish().1, End::Done);
    let last = service.body(2);
    assert_eq!(last["tools"].as_array().unwrap().len(), 14);
    let named = |t: &Value| t["function"]["name"] == "view_picture";
    assert!(!last["tools"].as_array().unwrap().iter().any(named));
    let sent = last["messages"].to_string();
    assert!(!sent.contains("base64") && sent.contains("cannot see images"));
}
