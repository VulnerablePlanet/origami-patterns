//! El chat entero, con Anthropic y la ventana de mentira: aquí no se gasta nada.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_chat::{ApiKey, Chat, Command, End, Event, KeyState, KeyStore, Model, Parts};
use agent_tools::ToolError;
use anthropic::transport::mock::MockHttpClient;
use anthropic::types::beta::messages::BetaMessage;
use anthropic::types::shared::ErrorType;
use anthropic::Client;
use editor_core::document::EditorDocument;
use mcp_server::{BuildState, Jobs, LocalTools, Request, Session, Snapshot, View};
use serde_json::{json, Value};

#[derive(Default)]
struct Memory {
    key: Mutex<Option<ApiKey>>,
    broken: bool,
}

impl KeyStore for Memory {
    fn load(&self) -> Result<Option<ApiKey>, String> {
        Ok(self.key.lock().unwrap().clone())
    }
    fn save(&self, key: &ApiKey) -> Result<(), String> {
        if self.broken {
            return Err("no hay almacén".into());
        }
        *self.key.lock().unwrap() = Some(key.clone());
        Ok(())
    }
    fn forget(&self) -> Result<(), String> {
        *self.key.lock().unwrap() = None;
        Ok(())
    }
}

struct Rig {
    chat: Chat,
    mock: MockHttpClient,
    jobs: Jobs,
    doc: EditorDocument,
    store: Arc<Memory>,
}

fn key() -> ApiKey {
    ApiKey::new("sk-prueba").unwrap()
}

fn rig(store: Memory, client: fn(&MockHttpClient) -> Client) -> Rig {
    let mock = MockHttpClient::new();
    let (tools, jobs) = LocalTools::new(|| {}, Duration::from_secs(20), Duration::from_secs(20));
    let store = Arc::new(store);
    let http = mock.clone();
    let parts =
        Parts { tools, store: store.clone(), connect: Box::new(move |_| Ok(client(&http))) };
    let chat = Chat::start(parts, || {}).unwrap();
    Rig { chat, mock, jobs, doc: EditorDocument::default(), store }
}

/// Con la clave ya guardada y leída.
fn ready() -> Rig {
    let store = Memory { key: Mutex::new(Some(key())), broken: false };
    let mut rig = rig(store, |m| m.client());
    assert_eq!(rig.event(), Event::Key(KeyState::Ready { unsaved: None }));
    rig
}

impl Rig {
    /// El siguiente aviso, atendiendo entretanto lo que pidan las herramientas.
    fn event(&mut self) -> Event {
        let limit = Instant::now() + Duration::from_secs(20);
        while Instant::now() < limit {
            if let Some(event) = self.chat.next_event() {
                return event;
            }
            self.serve();
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("el chat no contesta");
    }

    fn serve(&mut self) {
        let Some(job) = self.jobs.next() else { return };
        let doc = &mut self.doc;
        job.answer(|request| {
            if let Request::Commit(c) = request {
                if *doc != c.base {
                    return Err(ToolError::conflict("otra"));
                }
                *doc = c.next;
            }
            Ok(Snapshot {
                document: doc.clone(),
                session: Session {
                    project: "Prueba".into(),
                    read_only: false,
                    can_undo: false,
                    can_redo: false,
                    view: View::Flat,
                    simulation: BuildState::Idle,
                },
            })
        });
    }

    fn send(&self, text: &str) {
        self.chat.send(Command::Send { text: text.into(), model: Model::Opus });
    }

    /// Los avisos hasta que acaba el turno.
    fn finish(&mut self) -> (Vec<Event>, End) {
        let mut seen = Vec::new();
        loop {
            match self.event() {
                Event::Ended(end) => return (seen, end),
                event => seen.push(event),
            }
        }
    }

    fn body(&self, request: usize) -> Value {
        self.mock.requests()[request].json()
    }
}

fn text(seen: &[Event]) -> String {
    seen.iter()
        .filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None })
        .collect()
}

fn message(content: Value, stop: &str) -> BetaMessage {
    serde_json::from_value(json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
        "content": content, "stop_reason": stop, "stop_sequence": null,
        "usage": { "input_tokens": 100, "output_tokens": 10 },
    }))
    .unwrap()
}

fn call(id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "tool_use", "id": id, "name": name, "input": input })
}

fn miura() -> Value {
    json!({ "pattern": { "type": "miura", "columns": 3, "rows": 3 } })
}

/// GARANTIZA el ciclo entero: pide, la herramienta cambia el patrón, el resultado vuelve y el
/// modelo contesta. Y que cada petición lleva lo acordado.
#[test]
fn dibuja_con_las_herramientas_y_contesta() {
    let mut rig = ready();
    let before = rig.doc.clone();
    rig.mock.push_message_stream(message(
        json!([
            { "type": "thinking", "thinking": "", "signature": "firma" },
            { "type": "text", "text": "Voy." },
            call("t1", "generate_pattern", miura()),
        ]),
        "tool_use",
    ));
    rig.mock.push_message_stream(message(
        json!([{ "type": "text", "text": "Ya está hecho." }]),
        "end_turn",
    ));
    rig.send("Haz un miura");
    let (seen, end) = rig.finish();
    assert_eq!(end, End::Done);
    assert_eq!(text(&seen), "Voy.Ya está hecho.");
    assert!(seen.contains(&Event::ToolStarted { name: "generate_pattern".into() }));
    assert!(seen.contains(&Event::ToolFinished { ok: true }));
    assert_ne!(rig.doc, before);

    let (first, second) = (rig.body(0), rig.body(1));
    assert_eq!(first["model"], "claude-opus-5-6");
    assert_eq!(first["output_config"]["effort"], "medium");
    assert_eq!(first["fallbacks"], "default");
    assert_eq!(first["cache_control"]["type"], "ephemeral");
    assert_eq!(first["stream"], true);
    assert_eq!(first["tools"].as_array().unwrap().len(), 8);
    assert!(first["tools"][0]["input_schema"]["properties"].is_object());
    // Solo se añade: lo anterior va idéntico, con su razonamiento firmado.
    for same in ["system", "tools"] {
        assert_eq!(first[same], second[same]);
    }
    assert_eq!(second["messages"][0], first["messages"][0]);
    assert_eq!(second["messages"][1]["content"][0]["signature"], "firma");
    let result = &second["messages"][2]["content"][0];
    assert_eq!(result["tool_use_id"], "t1");
    assert_ne!(result["is_error"], true);
}

/// GARANTIZA que unos argumentos rotos o de una herramienta que no existe vuelven al modelo como
/// error, sin tocar el patrón.
#[test]
fn los_argumentos_malos_vuelven_como_error() {
    let mut rig = ready();
    let before = rig.doc.clone();
    rig.mock.push_message_stream(message(
        json!([
            call("t1", "generate_pattern", json!({ "INVALID_JSON": "{\"pat" })),
            call("t2", "edit_document", json!({ "nada": 1 })),
            call("t3", "borrar", json!({})),
        ]),
        "tool_use",
    ));
    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "Vaya." }]), "end_turn"));
    rig.send("x");
    let (seen, end) = rig.finish();
    assert_eq!(end, End::Done);
    assert_eq!(seen.iter().filter(|e| **e == Event::ToolFinished { ok: false }).count(), 3);
    let results = rig.body(1)["messages"][2]["content"].clone();
    assert!(results.as_array().unwrap().iter().all(|r| r["is_error"] == true), "{results}");
    assert_eq!(rig.doc, before);
}

/// GARANTIZA que detener a mitad de una herramienta deja la conversación bien formada: cada
/// llamada con su resultado, y lo que sí se hizo consta.
#[test]
fn detener_a_mitad_cierra_las_llamadas() {
    let mut rig = ready();
    rig.mock.push_message_stream(message(
        json!([call("t1", "generate_pattern", miura()), call("t2", "get_document", json!({}))]),
        "tool_use",
    ));
    rig.send("x");
    // La primera se atiende; la segunda se queda esperando a la ventana.
    while rig.event() != (Event::ToolFinished { ok: true }) {}
    while rig.chat.next_event() != Some(Event::ToolStarted { name: "get_document".into() }) {}
    rig.chat.send(Command::Stop);
    while rig.chat.next_event() != Some(Event::Ended(End::Stopped)) {}
    let after = rig.doc.clone();
    rig.serve();
    assert_eq!(rig.doc, after, "lo abandonado no se aplica tarde");

    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "Sigo." }]), "end_turn"));
    rig.send("sigue");
    assert_eq!(rig.finish().1, End::Done);
    let messages = rig.body(1)["messages"].clone();
    let results = &messages[2]["content"];
    assert_ne!(results[0]["is_error"], true);
    assert_eq!(results[1]["tool_use_id"], "t2");
    assert_eq!(results[1]["is_error"], true);
    assert_eq!(messages[3]["content"], "sigue");
}

/// GARANTIZA que un fallo se explica, y que reintentar manda la MISMA pregunta una sola vez.
#[test]
fn un_fallo_se_explica_y_se_reintenta() {
    let mut rig = ready();
    let said = "Your credit balance is too low to access the Anthropic API.";
    rig.mock.push_api_error(400, ErrorType::InvalidRequest, said);
    rig.send("hola");
    let End::Failed(why) = rig.finish().1 else { panic!() };
    assert!(why.contains("saldo"), "{why}");
    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "Hola." }]), "end_turn"));
    rig.chat.send(Command::Retry { model: Model::Haiku });
    assert_eq!(rig.finish().1, End::Done);
    let body = rig.body(1);
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(body["model"], "claude-haiku-5-5");
    assert!(body.get("fallbacks").is_none(), "Haiku no admite relevo");
}

/// GARANTIZA que lo rechazado no vuelve a mandarse: envenenaría el resto de la conversación.
#[test]
fn un_rechazo_sale_de_la_conversacion() {
    let mut rig = ready();
    rig.mock.push_message_stream(message(json!([]), "refusal"));
    rig.send("prohibido");
    assert_eq!(rig.finish().1, End::Refused);
    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "Hola." }]), "end_turn"));
    rig.send("hola");
    assert_eq!(rig.finish().1, End::Done);
    assert!(!rig.body(1).to_string().contains("prohibido"));
}

/// GARANTIZA que al tomar otro modelo el relevo se avisa, y que del que se negó solo vuelve el
/// texto (la API rechaza lo demás).
#[test]
fn el_relevo_se_avisa_y_se_devuelve_bien() {
    let mut rig = ready();
    let info = |m: &str| json!({ "model": m });
    let relay = json!({
        "type": "fallback", "from": info("claude-opus-5-6"), "to": info("claude-opus-4-8"),
        "trigger": { "type": "refusal", "category": "cyber" },
    });
    rig.mock.push_message_stream(message(
        json!([
            { "type": "thinking", "thinking": "", "signature": "del-primero" },
            { "type": "text", "text": "Em" },
            relay,
            { "type": "text", "text": "pieza." },
        ]),
        "end_turn",
    ));
    rig.send("a");
    let (seen, end) = rig.finish();
    assert_eq!(end, End::Done);
    assert!(seen.contains(&Event::Relay { model: "claude-opus-4-8".into() }));
    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "b" }]), "end_turn"));
    rig.send("b");
    rig.finish();
    let sent = rig.body(1)["messages"][1]["content"].clone();
    let kinds: Vec<_> = sent.as_array().unwrap().iter().map(|b| b["type"].clone()).collect();
    assert_eq!(kinds, ["text", "fallback", "text"]);
}

/// GARANTIZA que al cambiar de proyecto nada de la conversación anterior llega a la nueva.
#[test]
fn reiniciar_olvida_y_descarta_lo_anterior() {
    let mut rig = ready();
    rig.mock
        .push_message_stream(message(json!([call("t1", "generate_pattern", miura())]), "tool_use"));
    rig.send("viejo");
    while rig.chat.next_event() != Some(Event::ToolStarted { name: "generate_pattern".into() }) {}
    rig.chat.reset();
    assert!(!rig.chat.settled());
    let limit = Instant::now() + Duration::from_secs(10);
    while !rig.chat.settled() && Instant::now() < limit {
        assert_eq!(rig.chat.next_event(), None, "un aviso de la conversación anterior");
    }
    assert!(rig.chat.settled());
    let before = rig.doc.clone();
    rig.serve();
    assert_eq!(rig.doc, before);
    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "Hola." }]), "end_turn"));
    rig.send("nuevo");
    assert_eq!(rig.finish().1, End::Done);
    assert!(!rig.body(1).to_string().contains("viejo"));
}

/// GARANTIZA que una clave que Anthropic no reconoce no se guarda, y que sin red sí se acepta.
#[test]
fn la_clave_se_comprueba_antes_de_guardarla() {
    let mut rig = rig(Memory::default(), |m| m.client());
    assert_eq!(rig.event(), Event::Key(KeyState::Missing));
    rig.mock.push_api_error(401, ErrorType::Authentication, "invalid x-api-key");
    rig.chat.send(Command::SaveKey(key()));
    assert_eq!(rig.event(), Event::Key(KeyState::Checking));
    assert!(matches!(rig.event(), Event::Key(KeyState::Rejected(_))));
    assert_eq!(*rig.store.key.lock().unwrap(), None);

    rig.send("sin clave");
    assert!(matches!(rig.finish().1, End::Failed(_)));

    rig.mock.push_json(
        200,
        json!({ "data": [], "has_more": false, "first_id": null, "last_id": null }),
    );
    rig.chat.send(Command::SaveKey(key()));
    assert_eq!(rig.event(), Event::Key(KeyState::Checking));
    assert_eq!(rig.event(), Event::Key(KeyState::Ready { unsaved: None }));
    assert_eq!(*rig.store.key.lock().unwrap(), Some(key()));

    rig.chat.send(Command::ForgetKey);
    assert_eq!(rig.event(), Event::Key(KeyState::Missing));
    assert_eq!(*rig.store.key.lock().unwrap(), None);
}

/// GARANTIZA que sin almacén de credenciales la clave vale para esta sesión y se dice.
#[test]
fn sin_almacen_la_clave_vale_solo_para_la_sesion() {
    let mut rig = rig(Memory { broken: true, ..Default::default() }, |m| m.client());
    rig.event();
    rig.mock.push_json(
        200,
        json!({ "data": [], "has_more": false, "first_id": null, "last_id": null }),
    );
    rig.chat.send(Command::SaveKey(key()));
    rig.event();
    let why = Some("no hay almacén".to_string());
    assert_eq!(rig.event(), Event::Key(KeyState::Ready { unsaved: why }));
}

/// GARANTIZA que el gasto por petición tiene techo.
#[test]
fn no_da_vueltas_para_siempre() {
    let mut rig = ready();
    for _ in 0..40 {
        rig.mock.push_message_stream(message(
            json!([call("t", "get_document", json!({ "elements": false }))]),
            "tool_use",
        ));
    }
    rig.send("x");
    let End::Failed(why) = rig.finish().1 else { panic!() };
    assert!(why.contains("40"), "{why}");
}
