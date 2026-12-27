//! «Continuar con ChatGPT» de punta a punta, con un OpenAI de mentira en este equipo.

mod support;

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agent_chat::provider::CATALOG;
use agent_chat::{
    Command, End, Endpoints, Event, Fix, KeyState, KeyStore, ModelInfo, Provider, Route,
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::Url;
use ring::rand::SystemRandom;
use ring::signature::{KeyPair, RsaKeyPair, RSA_PKCS1_SHA256};
use serde_json::{json, Value};
use support::*;

const ALL: &str = "openid email offline_access resource.invoke chatgpt.tokens.use.direct";

/// Cómo se porta OpenAI, y lo que ha recibido.
struct World {
    nonce: String,
    client: String,
    subject: String,
    scope: String,
    seconds: u64,
    /// Lo que contesta al renovar, si no es que sí.
    renewal: Option<(u16, &'static str)>,
    slow: Duration,
    turns: usize,
    answers: VecDeque<(u16, String)>,
    heard: Vec<(String, String)>,
}

#[derive(Clone)]
struct OpenAi {
    url: String,
    world: Arc<Mutex<World>>,
}

fn sign(claims: &Value) -> String {
    let key = RsaKeyPair::from_pkcs8(include_bytes!("support/firma-de-prueba.der")).unwrap();
    let part = |v: &Value| URL_SAFE_NO_PAD.encode(v.to_string());
    let text = format!("{}.{}", part(&json!({ "alg": "RS256", "kid": "k1" })), part(claims));
    let mut signature = vec![0; key.public().modulus_len()];
    key.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), text.as_bytes(), &mut signature).unwrap();
    format!("{text}.{}", URL_SAFE_NO_PAD.encode(signature))
}

fn openai() -> OpenAi {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let world = World {
        nonce: String::new(),
        client: "oaiapp_1".into(),
        subject: "ana".into(),
        scope: ALL.into(),
        seconds: 3600,
        renewal: None,
        slow: Duration::ZERO,
        turns: 0,
        answers: VecDeque::new(),
        heard: Vec::new(),
    };
    let it = OpenAi { url, world: Arc::new(Mutex::new(world)) };
    let me = it.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let me = me.clone();
            std::thread::spawn(move || me.serve(stream));
        }
    });
    it
}

impl OpenAi {
    fn at(&self) -> Endpoints {
        let at = |path: &str| format!("{}{path}", self.url);
        Endpoints {
            issuer: self.url.clone(),
            authorize: at("/authorize"),
            token: at("/token"),
            revoke: at("/revoke"),
            keys: at("/keys"),
            api: at("/v1"),
        }
    }

    fn set(&self, change: impl FnOnce(&mut World)) {
        change(&mut self.world.lock().unwrap());
    }

    /// Lo que ha llegado a una ruta: la cabecera y el cuerpo.
    fn heard(&self, path: &str) -> Vec<(String, String)> {
        let world = self.world.lock().unwrap();
        world.heard.iter().filter(|(h, _)| h.contains(&format!(" {path} "))).cloned().collect()
    }

    fn body(&self, i: usize) -> Value {
        serde_json::from_str(&self.heard("/v1/responses")[i].1).unwrap()
    }

    fn serve(&self, mut stream: TcpStream) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut head = String::new();
        while reader.read_line(&mut head).unwrap_or(0) > 2 {}
        let size = head
            .to_lowercase()
            .lines()
            .find_map(|l| l.strip_prefix("content-length: ").map(|n| n.parse().unwrap()))
            .unwrap_or(0);
        let mut body = vec![0; size];
        reader.read_exact(&mut body).unwrap();
        let body = String::from_utf8(body).unwrap();
        let path = head.split(' ').nth(1).unwrap_or_default().to_string();
        let (answer, slow) = {
            let mut world = self.world.lock().unwrap();
            world.heard.push((head, body.clone()));
            let slow = if path == "/token" { world.slow } else { Duration::ZERO };
            (self.answer(&mut world, &path, &body), slow)
        };
        std::thread::sleep(slow);
        let (status, text) = answer;
        let kind = if text.starts_with("data:") { "text/event-stream" } else { "application/json" };
        let _ = write!(
            stream,
            "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\nconnection: close\r\n\r\n{text}"
        );
    }

    fn answer(&self, world: &mut World, path: &str, body: &str) -> (u16, String) {
        match path {
            "/keys" => {
                let key = include_bytes!("support/firma-de-prueba.der");
                let key = RsaKeyPair::from_pkcs8(key).unwrap();
                let key: ring::signature::RsaPublicKeyComponents<Vec<u8>> = key.public_key().into();
                let part = |b: &[u8]| URL_SAFE_NO_PAD.encode(b);
                let key = json!({ "kid": "k1", "n": part(&key.n), "e": part(&key.e) });
                (200, json!({ "keys": [key] }).to_string())
            }
            "/token" => {
                if let Some((status, error)) =
                    world.renewal.filter(|_| body.contains("grant_type=refresh_token"))
                {
                    return (status, json!({ "error": error }).to_string());
                }
                world.turns += 1;
                let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
                let id = sign(&json!({
                    "iss": self.url, "aud": world.client, "sub": world.subject,
                    "email": "ana@ejemplo.com", "nonce": world.nonce, "exp": now + 600,
                }));
                let answer = json!({
                    "access_token": format!("permiso-{}", world.turns),
                    "refresh_token": format!("renovar-{}", world.turns),
                    "id_token": id, "expires_in": world.seconds, "scope": world.scope,
                });
                (200, answer.to_string())
            }
            "/v1/models" => {
                let model = |slug: &str, see: &str| json!({ "slug": slug, "display_name": slug.to_uppercase(), "visibility": see });
                let models = [model("gpt-b", "list"), model("oculto", "hide")];
                (200, json!({ "models": models }).to_string())
            }
            "/v1/responses" => world.answers.pop_front().expect("no se esperaba otra petición"),
            _ => (200, String::new()),
        }
    }
}

fn stream(events: &[Value]) -> (u16, String) {
    (200, events.iter().map(|e| format!("data: {e}\n\n")).collect())
}

fn says(text: &str) -> (u16, String) {
    stream(&[
        json!({ "type": "response.output_text.delta", "delta": text }),
        json!({ "type": "response.output_item.done", "item": { "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }] } }),
        json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 90, "output_tokens": 10 } } }),
    ])
}

fn draws() -> (u16, String) {
    stream(&[
        json!({ "type": "response.output_item.done", "item": { "type": "reasoning", "encrypted_content": "cifrado", "summary": [] } }),
        json!({ "type": "response.output_item.done", "item": {
            "type": "function_call", "call_id": "suyo", "namespace": "editor",
            "name": "generate_pattern", "arguments": miura().to_string(),
        } }),
        json!({ "type": "response.completed", "response": {} }),
    ])
}

fn chatgpt() -> Provider {
    CATALOG.iter().find(|p| p.id == "chatgpt").unwrap().provider()
}

fn route() -> Route {
    Route { provider: chatgpt(), model: ModelInfo::new("gpt-b") }
}

/// Hace de navegador: devuelve lo que pedía la página y con qué dirección se vuelve.
fn browser(rig: &mut Rig, ai: &OpenAi) -> (Vec<(String, String)>, String) {
    let url = loop {
        if let Event::SignInPage { url, .. } = rig.event() {
            break Url::parse(&url).unwrap();
        }
    };
    let asked: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let nonce = value(&asked, "nonce");
    ai.set(|w| w.nonce = nonce);
    let back = value(&asked, "redirect_uri");
    (asked, back)
}

fn value(query: &[(String, String)], name: &str) -> String {
    query.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()).unwrap_or_default()
}

fn visit(url: &str, query: &str) -> String {
    let url = Url::parse(&format!("{url}?{query}")).unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", url.port().unwrap())).unwrap();
    write!(stream, "GET {}?{query} HTTP/1.1\r\nhost: x\r\n\r\n", url.path()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

fn enter(rig: &mut Rig, ai: &OpenAi, other: bool) -> (Vec<(String, String)>, KeyState, Vec<Event>) {
    rig.chat.send(Command::SignIn { provider: chatgpt(), other });
    let (asked, back) = browser(rig, ai);
    let client = ai.world.lock().unwrap().client.clone();
    visit(&back, &format!("code=c&state={}&client_id={client}", value(&asked, "state")));
    let mut seen = Vec::new();
    loop {
        match rig.event() {
            Event::Key { state, .. } => return (asked, state, seen),
            event => seen.push(event),
        }
    }
}

fn ready_state() -> KeyState {
    KeyState::Ready { unsaved: None }
}

fn kept(rig: &Rig) -> String {
    let key = rig.store.load(&chatgpt().account()).unwrap().expect("no hay nada guardado");
    let text = key.expose();
    String::from_utf8(URL_SAFE_NO_PAD.decode(text).unwrap()).unwrap()
}

/// GARANTIZA el camino entero: se entra, se ven los modelos, se dibuja con las herramientas y lo
/// que contestó el modelo le vuelve tal cual.
#[test]
fn se_entra_y_se_dibuja_con_el_plan() {
    let ai = openai();
    let mut rig = rig_at(Memory::default(), ai.at());
    let (asked, state, seen) = enter(&mut rig, &ai, false);
    assert_eq!(state, ready_state());
    let email = Some("ana@ejemplo.com".to_string());
    assert!(matches!(&seen[..], [Event::Signed { email: e, first: true, .. }] if *e == email));
    assert_eq!(value(&asked, "client_id"), "dynamic_agent_client");
    assert_eq!(value(&asked, "agent_name_hint"), "Origami Patterns");
    assert_eq!(value(&asked, "code_challenge_method"), "S256");
    assert!(value(&asked, "scope").contains("chatgpt.tokens.use.direct"));
    assert!(value(&asked, "ext_agent_host_id").starts_with("urn:uuid:"));
    assert!(value(&asked, "redirect_uri").starts_with("http://127.0.0.1:"));

    rig.chat.send(Command::Discover { provider: chatgpt(), key: None });
    let Event::Models { found: Ok(models), .. } = rig.event() else { panic!() };
    assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["gpt-b"]);

    ai.set(|w| w.answers.extend([draws(), says("Hecho.")]));
    let before = rig.doc.clone();
    rig.send_to("Haz un miura", route());
    let (seen, end) = rig.finish();
    assert_eq!((end, text(&seen).as_str()), (End::Done, "Hecho."));
    assert_ne!(rig.doc, before);
    let first = ai.body(0);
    assert_eq!((&first["store"], &first["stream"]), (&json!(false), &json!(true)));
    assert_eq!(first["tools"][0]["type"], "namespace");
    assert_eq!(first["tools"][0]["tools"].as_array().unwrap().len(), 11);
    let second = ai.body(1)["input"].clone();
    assert_eq!(second[1]["encrypted_content"], "cifrado");
    assert_eq!(second[2]["call_id"], "suyo");
    assert_eq!(second[3]["call_id"], "suyo", "el resultado es de esa llamada");
    let head = &ai.heard("/v1/responses")[0].0.to_lowercase();
    assert!(head.contains("authorization: bearer permiso-1"));

    let kept = kept(&rig);
    assert!(kept.contains("renovar-1") && !kept.contains("permiso-1"), "solo lo de renovar");
}

/// GARANTIZA que lo dicho con el plan sigue en otro servicio, sin lo que solo entiende ChatGPT, y
/// que lo dicho en otro llega a ChatGPT.
#[test]
fn se_cambia_de_proveedor_a_mitad() {
    let ai = openai();
    let store = Memory::default();
    store.keys.lock().unwrap().insert(Provider::anthropic().account(), key());
    let mut rig = rig_at(store, ai.at());
    enter(&mut rig, &ai, false);
    ai.set(|w| w.answers.extend([draws(), says("Hecho."), says("Hola.")]));
    rig.send_to("Haz un miura", route());
    rig.finish();
    rig.mock.push_message_stream(message(
        json!([
            { "type": "thinking", "thinking": "", "signature": "de-claude" },
            call("toolu_1", "validate", json!({})),
        ]),
        "tool_use",
    ));
    rig.mock
        .push_message_stream(message(json!([{ "type": "text", "text": "Lo veo." }]), "end_turn"));
    rig.send("¿Qué tal?");
    assert_eq!(rig.finish().1, End::Done);
    assert!(!rig.body(0)["messages"].to_string().contains("cifrado"));

    rig.send_to("¿Y ahora?", route());
    assert_eq!(rig.finish().1, End::Done);
    let back = ai.body(2)["input"].as_array().unwrap().clone();
    let text = Value::from(back.clone()).to_string();
    assert!(text.contains("Lo veo.") && text.contains("cifrado") && !text.contains("de-claude"));
    let of = |kind: &str| -> Vec<Value> {
        back.iter().filter(|i| i["type"] == kind).map(|i| i["call_id"].clone()).collect()
    };
    assert_eq!(of("function_call"), of("function_call_output"), "cada llamada con su resultado");
}

/// GARANTIZA que el permiso se renueva solo y se guarda el nuevo, que un fallo pasajero no cierra
/// la sesión y que, cuando de verdad ha caducado, se pide entrar otra vez.
#[test]
fn el_permiso_se_renueva() {
    let ai = openai();
    let mut rig = rig_at(Memory::default(), ai.at());
    // Caduca enseguida: hay que renovarlo en cada petición.
    ai.set(|w| w.seconds = 1);
    enter(&mut rig, &ai, false);
    ai.set(|w| w.answers.extend([says("Uno."), says("Dos.")]));
    rig.send_to("a", route());
    assert_eq!(rig.finish().1, End::Done);
    let renewals = ai.heard("/token");
    assert!(renewals[1].1.contains("refresh_token=renovar-1"), "{renewals:?}");
    assert!(kept(&rig).contains("renovar-2"));

    ai.set(|w| w.renewal = Some((503, "temporarily_unavailable")));
    rig.send_to("b", route());
    let (_, end) = rig.finish();
    assert!(matches!(end, End::Failed(p) if p.fix == Fix::Retry));
    assert!(kept(&rig).contains("renovar-2"), "sigue dentro");
    ai.set(|w| w.renewal = None);
    rig.chat.send(Command::Retry { route: route() });
    assert_eq!(rig.finish().1, End::Done);

    ai.set(|w| w.renewal = Some((400, "invalid_grant")));
    rig.send_to("c", route());
    let (seen, end) = rig.finish();
    assert!(matches!(end, End::Failed(p) if p.fix == Fix::Settings));
    assert!(seen.iter().any(|e| matches!(e, Event::Key { state: KeyState::Missing, .. })));
    assert!(!kept(&rig).contains("renovar"));
    // Al volver a entrar no se da de alta otra vez.
    ai.set(|w| (w.renewal, w.seconds) = (None, 3600));
    let (asked, state, seen) = enter(&mut rig, &ai, false);
    assert_eq!((value(&asked, "client_id").as_str(), state), ("oaiapp_1", ready_state()));
    assert_eq!(value(&asked, "agent_name_hint"), "");
    assert!(matches!(seen[..], [Event::Signed { first: false, .. }]));
}

/// GARANTIZA que detener la respuesta mientras se renueva no pierde el permiso nuevo: el viejo ya
/// no vale y habría que entrar otra vez.
#[test]
fn detener_a_mitad_de_renovar_no_cierra_la_sesion() {
    let ai = openai();
    let mut rig = rig_at(Memory::default(), ai.at());
    ai.set(|w| w.seconds = 1);
    enter(&mut rig, &ai, false);
    ai.set(|w| w.slow = Duration::from_millis(300));
    rig.send_to("a", route());
    while ai.heard("/token").len() < 2 {
        std::thread::sleep(Duration::from_millis(5));
    }
    rig.chat.send(Command::Stop);
    assert_eq!(rig.finish().1, End::Stopped);
    std::thread::sleep(Duration::from_millis(600));
    assert!(kept(&rig).contains("renovar-2"));
}

/// GARANTIZA que un permiso anulado antes de su hora se renueva una vez, sin molestar.
#[test]
fn un_permiso_anulado_se_renueva_una_vez() {
    let ai = openai();
    let mut rig = rig_at(Memory::default(), ai.at());
    enter(&mut rig, &ai, false);
    let no = || (401, json!({ "detail": "no" }).to_string());
    ai.set(|w| w.answers.extend([no(), says("Hola."), no(), no()]));
    rig.send_to("a", route());
    assert_eq!(rig.finish().1, End::Done);
    rig.send_to("b", route());
    assert!(matches!(rig.finish().1, End::Failed(p) if p.fix == Fix::Settings));
}

/// GARANTIZA que el límite del plan se dice, sin insistir ni gastar de otro sitio.
#[test]
fn el_limite_del_plan_se_explica() {
    let ai = openai();
    let mut rig = rig_at(Memory::default(), ai.at());
    enter(&mut rig, &ai, false);
    let error = json!({ "code": "subscription_sharing_usage_limit_exceeded", "message": "x" });
    let failed = json!({ "type": "response.failed", "response": { "error": error } });
    ai.set(|w| w.answers.push_back(stream(&[failed])));
    rig.send_to("a", route());
    let (seen, end) = rig.finish();
    assert!(matches!(end, End::Failed(p) if p.fix == Fix::Usage));
    assert!(!seen.iter().any(|e| matches!(e, Event::Retrying { .. })));
}

/// GARANTIZA que una respuesta que no es la nuestra no entra: ni de otra página, ni firmada para
/// otro intento, ni de otra cuenta.
#[test]
fn no_se_acepta_una_respuesta_ajena() {
    let ai = openai();
    let mut rig = rig_at(Memory::default(), ai.at());
    rig.chat.send(Command::SignIn { provider: chatgpt(), other: false });
    let (asked, back) = browser(&mut rig, &ai);
    let state = value(&asked, "state");
    // Otra página del navegador prueba suerte: se ignora y se sigue esperando.
    assert!(visit(&back, "code=robado&state=otro").starts_with("HTTP/1.1 404"));
    assert!(ai.heard("/token").is_empty());
    ai.set(|w| w.nonce = "de-otro-intento".into());
    visit(&back, &format!("code=c&state={state}&client_id=oaiapp_1"));
    assert!(matches!(rig.key_state(), KeyState::Rejected(_)));

    assert_eq!(enter(&mut rig, &ai, false).1, ready_state());
    rig.chat.send(Command::SignOut(chatgpt()));
    assert_eq!(rig.key_state(), KeyState::Missing);
    ai.set(|w| w.subject = "luis".into());
    let KeyState::Rejected(why) = enter(&mut rig, &ai, false).1 else { panic!() };
    assert!(why.contains("otra cuenta"), "{why}");
    let (asked, state, _) = enter(&mut rig, &ai, true);
    assert_eq!(
        (value(&asked, "client_id").as_str(), state),
        ("dynamic_agent_client", ready_state())
    );
}

/// GARANTIZA que decir que no se respeta y se explica, y que se puede cambiar de idea.
#[test]
fn se_puede_decir_que_no() {
    let ai = openai();
    let mut rig = rig_at(Memory::default(), ai.at());
    rig.chat.send(Command::SignIn { provider: chatgpt(), other: false });
    let (asked, back) = browser(&mut rig, &ai);
    visit(&back, &format!("error=access_denied&state={}", value(&asked, "state")));
    assert!(matches!(rig.key_state(), KeyState::Rejected(_)));

    ai.set(|w| w.scope = "openid email offline_access".into());
    assert!(matches!(enter(&mut rig, &ai, false).1, KeyState::Rejected(_)));
    assert!(!kept(&rig).contains("renovar"));
    ai.set(|w| w.scope = ALL.into());
    let (asked, state, _) = enter(&mut rig, &ai, false);
    assert_eq!((value(&asked, "prompt").as_str(), state), ("consent", ready_state()));
}

/// GARANTIZA que cancelar deja lo que había, que salir avisa a OpenAI y que eliminar olvida la
/// cuenta.
#[test]
fn se_cancela_se_sale_y_se_olvida() {
    let ai = openai();
    let mut rig = rig_at(Memory::default(), ai.at());
    rig.chat.send(Command::SignIn { provider: chatgpt(), other: false });
    browser(&mut rig, &ai);
    rig.chat.send(Command::CancelSignIn(chatgpt()));
    assert_eq!(rig.key_state(), KeyState::Missing);

    enter(&mut rig, &ai, false);
    rig.chat.send(Command::SignOut(chatgpt()));
    assert_eq!(rig.key_state(), KeyState::Missing);
    assert!(ai.heard("/revoke")[0].1.contains("token=renovar-1"));
    assert!(kept(&rig).contains("ana@") && !kept(&rig).contains("renovar"));
    rig.send_to("a", route());
    assert!(matches!(rig.finish().1, End::Failed(p) if p.fix == Fix::Settings));

    rig.chat.send(Command::ForgetKey(chatgpt()));
    assert_eq!(rig.key_state(), KeyState::Missing);
    assert!(!kept(&rig).contains("ana") && kept(&rig).contains("urn:uuid:"));
}

/// GARANTIZA que con el plan de ChatGPT el dibujo va dentro del resultado de su llamada.
#[test]
fn chatgpt_ve_el_dibujo() {
    let ai = openai();
    let mut rig = rig_at(Memory::default(), ai.at());
    enter(&mut rig, &ai, false);
    let looks = stream(&[
        json!({ "type": "response.output_item.done", "item": {
            "type": "function_call", "call_id": "suyo", "namespace": "editor",
            "name": "view_picture", "arguments": "{}",
        } }),
        json!({ "type": "response.completed", "response": {} }),
    ]);
    ai.set(|w| w.answers.extend([looks, says("Ya.")]));
    let mut route = route();
    route.model.images = true;
    rig.send_to("¿Cómo ha quedado?", route);
    assert_eq!(rig.finish().1, End::Done);
    let result = ai.body(1)["input"][2].clone();
    assert_eq!(
        (&result["type"], &result["call_id"]),
        (&json!("function_call_output"), &json!("suyo"))
    );
    assert_eq!(result["output"][0]["type"], "input_text");
    assert_eq!(result["output"][1]["type"], "input_image");
    let url = result["output"][1]["image_url"].as_str().unwrap();
    assert!(url.starts_with("data:image/png;base64,iVBORw0KGgo"));
}
