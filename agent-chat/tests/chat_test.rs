//! El chat entero, con Claude.

mod support;

use std::time::{Duration, Instant};

use agent_chat::{Command, End, Event, Fix, KeyState, Provider};
use anthropic::types::shared::ErrorType;
use serde_json::{json, Value};
use support::*;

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
    assert_eq!(first["tools"].as_array().unwrap().len(), 16);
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
    assert!(why.text.contains("saldo"), "{why:?}");
    assert_eq!(why.detail.as_deref(), Some(said));
    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "Hola." }]), "end_turn"));
    rig.chat.send(Command::Retry { route: claude("claude-haiku-5-5") });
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

fn no_models() -> Value {
    json!({ "data": [], "has_more": false, "first_id": null, "last_id": null })
}

/// GARANTIZA que una clave que Anthropic no reconoce no se guarda, y que la buena sí.
#[test]
fn la_clave_se_comprueba_antes_de_guardarla() {
    let mut rig = rig(Memory::default());
    let provider = Provider::anthropic();
    rig.chat.send(Command::Watch(vec![provider.clone()]));
    assert_eq!(rig.key_state(), KeyState::Missing);
    let save = Command::SaveKey { provider: provider.clone(), key: key() };
    rig.mock.push_api_error(401, ErrorType::Authentication, "invalid x-api-key");
    rig.chat.send(save.clone());
    assert_eq!(rig.key_state(), KeyState::Checking);
    assert!(matches!(rig.key_state(), KeyState::Rejected(_)));
    assert!(rig.store.keys.lock().unwrap().is_empty());

    rig.send("sin clave");
    let End::Failed(why) = rig.finish().1 else { panic!() };
    assert_eq!(why.fix, Fix::Settings);

    rig.mock.push_json(200, no_models());
    rig.chat.send(save);
    assert_eq!(rig.key_state(), KeyState::Checking);
    assert_eq!(rig.key_state(), KeyState::Ready { unsaved: None });
    assert_eq!(rig.store.keys.lock().unwrap()[&provider.account()], key());

    rig.chat.send(Command::ForgetKey(provider));
    assert_eq!(rig.key_state(), KeyState::Missing);
    assert!(rig.store.keys.lock().unwrap().is_empty());
}

/// GARANTIZA que sin almacén de credenciales la clave vale para esta sesión y se dice.
#[test]
fn sin_almacen_la_clave_vale_solo_para_la_sesion() {
    let mut rig = rig(Memory { broken: true, ..Default::default() });
    rig.mock.push_json(200, no_models());
    rig.chat.send(Command::SaveKey { provider: Provider::anthropic(), key: key() });
    rig.key_state();
    let unsaved = Some("no hay almacén".to_string());
    assert_eq!(rig.key_state(), KeyState::Ready { unsaved });
}

/// GARANTIZA que lo pasajero se repite solo, avisando, y que un saldo agotado no.
#[test]
fn lo_pasajero_se_repite_solo() {
    let mut rig = ready();
    rig.mock.push_api_error(529, ErrorType::Overloaded, "Overloaded");
    rig.mock.push_message_stream(message(json!([]), "end_turn"));
    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "Hola." }]), "end_turn"));
    rig.send("hola");
    let (seen, end) = rig.finish();
    assert_eq!(end, End::Done);
    let tries: Vec<_> = seen
        .iter()
        .filter_map(|e| if let Event::Retrying { attempt, .. } = e { Some(*attempt) } else { None })
        .collect();
    assert_eq!(tries, [1, 2], "saturado y en blanco");
    assert_eq!(rig.body(2)["messages"].as_array().unwrap().len(), 1);
}

/// GARANTIZA que un modelo que ha añadido el usuario no recibe opciones que quizá no admita.
#[test]
fn un_modelo_desconocido_va_sin_extras() {
    let mut rig = ready();
    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "a" }]), "end_turn"));
    rig.send_to("a", claude("claude-nuevo"));
    let (seen, _) = rig.finish();
    let body = rig.body(0);
    assert!(body.get("output_config").is_none() && body.get("fallbacks").is_none());
    let Some(Event::Spent(spent)) = seen.last() else { panic!() };
    assert_eq!((spent.tokens, spent.unpriced), (110, 110), "no se inventa un precio");
}

/// GARANTIZA que un patrón recién cambiado no se pliega en 3D hasta que el usuario lo vea: se le dice
/// al modelo que pregunte, y en la petición siguiente ya puede.
#[test]
fn antes_del_3d_se_pregunta() {
    let mut rig = ready();
    let say = |rig: &mut Rig, content, stop| {
        rig.mock.push_message_stream(message(content, stop));
    };
    let fold = |id| json!([call(id, "simulate_3d", json!({}))]);
    let ok = json!([{ "type": "text", "text": "¿Lo pliego?" }]);
    let both =
        json!([call("t1", "generate_pattern", miura()), call("t2", "simulate_3d", json!({}))]);
    say(&mut rig, both, "tool_use");
    say(&mut rig, fold("t3"), "tool_use");
    say(&mut rig, ok.clone(), "end_turn");
    rig.send("Haz un miura y pliégalo");
    let (seen, end) = rig.finish();
    assert_eq!(end, End::Done);
    let started = Event::ToolStarted { name: "simulate_3d".into() };
    assert!(!seen.contains(&started), "no es un fallo que enseñar");
    let messages = rig.body(2)["messages"].clone();
    for told in [&messages[2]["content"][1], &messages[4]["content"][0]] {
        assert_eq!(told["is_error"], true);
        assert!(told.to_string().contains("ask the user"), "{told}");
    }

    say(&mut rig, fold("t4"), "tool_use");
    say(&mut rig, ok, "end_turn");
    rig.send("Sí");
    assert!(rig.finish().0.contains(&started));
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
    assert!(why.text.contains("40"), "{why:?}");
}

/// GARANTIZA que el dibujo le llega a Claude dentro del resultado de la herramienta, detrás de su
/// explicación.
#[test]
fn claude_ve_el_dibujo() {
    let mut rig = ready();
    let look = json!([call("t1", "view_picture", json!({}))]);
    rig.mock.push_message_stream(message(look, "tool_use"));
    rig.mock.push_message_stream(message(json!([{ "type": "text", "text": "Ya." }]), "end_turn"));
    rig.send("¿Cómo ha quedado?");
    assert_eq!(rig.finish().1, End::Done);
    let result = rig.body(1)["messages"][2]["content"][0].clone();
    let content = &result["content"];
    assert!(content[0]["text"].as_str().unwrap().contains("legend"), "{result}");
    assert_eq!(content[1]["source"]["media_type"], "image/png");
    assert!(content[1]["source"]["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));
}

/// GARANTIZA que no se gasta el dinero del usuario en repetir algo que no sale: a los seis fallos sin
/// ningún avance se para y dice cuál fue el último, y al continuar hay otros seis.
#[test]
fn se_para_tras_varios_fallos_seguidos() {
    let mut rig = ready();
    let say = |rig: &mut Rig, calls| {
        rig.mock.push_message_stream(message(calls, "tool_use"));
    };
    let fails =
        || call("t", "edit_document", json!({ "operations": [{ "op": "delete", "ids": [999] }] }));
    let reads = || call("r", "get_document", json!({ "elements": false }));
    for _ in 0..2 {
        say(&mut rig, json!([fails()]));
    }
    // Un cambio que sale bien empieza la cuenta de nuevo; mirar, no.
    say(&mut rig, json!([call("g", "generate_pattern", miura())]));
    for _ in 0..6 {
        say(&mut rig, json!([reads(), fails()]));
    }
    rig.send("x");
    let End::Failed(why) = rig.finish().1 else { panic!() };
    assert!(why.text.contains("6 intentos"), "{why:?}");
    assert!(why.detail.as_ref().unwrap().contains("999"), "{why:?}");
    assert_eq!(why.fix, Fix::Retry);
    assert!(rig.body(8).to_string().contains("999"), "llega al noveno paso");
}
