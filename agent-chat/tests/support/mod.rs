//! El almacén, la ventana y Anthropic de mentira: aquí no se gasta nada.
#![allow(dead_code)] // cada archivo de pruebas usa una parte

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_chat::{
    ApiKey, Chat, Command, End, Endpoints, Event, KeyState, KeyStore, ModelInfo, Parts, Protocol,
    Provider, Route,
};
use agent_tools::ToolError;
use anthropic::transport::mock::MockHttpClient;
use anthropic::types::beta::messages::BetaMessage;
use anthropic::RequestOptions;
use editor_core::document::EditorDocument;
use mcp_server::{BuildState, Jobs, LocalTools, Request, Session, Snapshot, View};
use serde_json::{json, Value};

#[derive(Default)]
pub struct Memory {
    pub keys: Mutex<HashMap<String, ApiKey>>,
    pub broken: bool,
}

impl KeyStore for Memory {
    fn load(&self, account: &str) -> Result<Option<ApiKey>, String> {
        Ok(self.keys.lock().unwrap().get(account).cloned())
    }
    fn save(&self, account: &str, key: &ApiKey) -> Result<(), String> {
        if self.broken {
            return Err("no hay almacén".into());
        }
        self.keys.lock().unwrap().insert(account.into(), key.clone());
        Ok(())
    }
    fn forget(&self, account: &str) -> Result<(), String> {
        self.keys.lock().unwrap().remove(account);
        Ok(())
    }
}

pub struct Rig {
    pub chat: Chat,
    pub mock: MockHttpClient,
    pub jobs: Jobs,
    pub doc: EditorDocument,
    pub store: Arc<Memory>,
}

pub fn key() -> ApiKey {
    ApiKey::new("sk-prueba").unwrap()
}

pub fn rig(store: Memory) -> Rig {
    rig_at(store, Endpoints::default())
}

/// Con un ChatGPT de mentira.
pub fn rig_at(store: Memory, chatgpt: Endpoints) -> Rig {
    let mock = MockHttpClient::new();
    let (tools, jobs) = LocalTools::new(|| {}, Duration::from_secs(20), Duration::from_secs(20));
    let store = Arc::new(store);
    let http = mock.clone();
    let connect = Arc::new(move |_: &Provider, _: Option<&ApiKey>| {
        let quiet = RequestOptions::new().max_retries(0);
        Ok(http.client().with_options(quiet))
    });
    let pause = Duration::from_millis(5);
    let parts = Parts { tools, store: store.clone(), connect, chatgpt, pause };
    let chat = Chat::start(parts, || {}).unwrap();
    Rig { chat, mock, jobs, doc: EditorDocument::default(), store }
}

/// Con la clave de Claude ya guardada.
pub fn ready() -> Rig {
    let store = Memory::default();
    store.keys.lock().unwrap().insert(Provider::anthropic().account(), key());
    rig(store)
}

/// Un modelo de Claude.
pub fn claude(id: &str) -> Route {
    Route { provider: Provider::anthropic(), model: ModelInfo::new(id) }
}

/// Un servicio compatible con OpenAI.
pub fn other(url: &str) -> Route {
    let model = ModelInfo { images: true, ..ModelInfo::new("modelo") };
    let provider = Provider {
        id: "otro".into(),
        name: "Otro".into(),
        protocol: Protocol::OpenAi,
        url: url.into(),
        models: vec![model.clone()],
    };
    Route { provider, model }
}

impl Rig {
    /// El siguiente aviso, atendiendo entretanto lo que pidan las herramientas.
    pub fn event(&mut self) -> Event {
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

    pub fn serve(&mut self) {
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
                    tree_picture: None,
                    fold: None,
                    selected: Vec::new(),
                },
            })
        });
    }

    pub fn send(&self, text: &str) {
        self.send_to(text, claude("claude-opus-5-6"));
    }

    pub fn send_to(&self, text: &str, route: Route) {
        self.chat.send(Command::Send { text: text.into(), files: vec![], route });
    }

    /// Cómo queda la clave.
    pub fn key_state(&mut self) -> KeyState {
        match self.event() {
            Event::Key { state, .. } => state,
            other => panic!("{other:?}"),
        }
    }

    /// Los avisos hasta que acaba el turno.
    pub fn finish(&mut self) -> (Vec<Event>, End) {
        let mut seen = Vec::new();
        loop {
            match self.event() {
                Event::Ended(end) => return (seen, end),
                event => seen.push(event),
            }
        }
    }

    pub fn body(&self, request: usize) -> Value {
        self.mock.requests()[request].json()
    }
}

pub fn text(seen: &[Event]) -> String {
    seen.iter()
        .filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None })
        .collect()
}

pub fn message(content: Value, stop: &str) -> BetaMessage {
    serde_json::from_value(json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
        "content": content, "stop_reason": stop, "stop_sequence": null,
        "usage": { "input_tokens": 100, "output_tokens": 10 },
    }))
    .unwrap()
}

pub fn call(id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "tool_use", "id": id, "name": name, "input": input })
}

pub fn miura() -> Value {
    json!({ "pattern": { "type": "miura", "columns": 3, "rows": 3 } })
}
