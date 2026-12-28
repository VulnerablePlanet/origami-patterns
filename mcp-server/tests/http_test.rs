//! El servidor de verdad, por HTTP de verdad, con una ventana de mentira que atiende la cola.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agent_tools::{ErrorCode, ToolError};
use editor_core::document::EditorDocument;
use mcp_server::{
    BuildState, Config, FoldReport, FoldState, Job, McpServer, Request, Session, Snapshot,
    StartError, View,
};
use serde_json::{json, Value};

const TOKEN: &str = "token-de-prueba-0123456789";

/// Una ventana mínima: documento e historial, con las mismas reglas que la de verdad.
struct Window {
    history: Vec<EditorDocument>,
    at: usize,
    commits: usize,
    /// Lo que la ventana dice del 3D; al pedirlo, cada lectura avanza un paso de `folding`.
    simulation: BuildState,
    fold: Option<FoldReport>,
    folding: Vec<(BuildState, Option<FoldReport>)>,
}

impl Window {
    fn doc(&self) -> &EditorDocument {
        &self.history[self.at]
    }

    fn serve(&mut self, request: Request) -> Result<Snapshot, ToolError> {
        let same = |w: &Window, base: &EditorDocument| {
            if w.doc() == base {
                return Ok(());
            }
            Err(ToolError::conflict("otra"))
        };
        match request {
            Request::Read | Request::Simulate { .. } => {
                if !self.folding.is_empty() {
                    (self.simulation, self.fold) = self.folding.remove(0);
                }
            }
            Request::Commit(c) => {
                same(self, &c.base)?;
                self.history.truncate(self.at + 1);
                self.history.push(c.next);
                self.at += 1;
                self.commits += 1;
            }
            Request::Undo { base } => {
                same(self, &base)?;
                self.at = self.at.saturating_sub(1);
            }
            Request::Redo { base } => {
                same(self, &base)?;
                self.at = (self.at + 1).min(self.history.len() - 1);
            }
        }
        Ok(Snapshot {
            document: self.doc().clone(),
            session: Session {
                project: "Prueba".into(),
                read_only: false,
                can_undo: self.at > 0,
                can_redo: self.at + 1 < self.history.len(),
                view: View::Flat,
                simulation: self.simulation.clone(),
                tree_picture: None,
                fold: self.fold.clone(),
                selected: Vec::new(),
            },
        })
    }
}

struct Rig {
    server: Option<McpServer>,
    window: Arc<Mutex<Window>>,
    /// La ventana deja de atender (un diálogo modal abierto).
    frozen: Arc<AtomicBool>,
    served: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Rig {
    fn new() -> Self {
        Self::with(|_| {})
    }

    fn with(tweak: impl FnOnce(&mut Config)) -> Self {
        let mut config = Config::new(0, TOKEN);
        tweak(&mut config);
        let (wake, woken) = mpsc::channel();
        let (server, jobs) = McpServer::start(config, move || {
            let _ = wake.send(());
        })
        .unwrap();
        let doc = EditorDocument::new(2.0, 8).unwrap();
        let window = Arc::new(Mutex::new(Window {
            history: vec![doc],
            at: 0,
            commits: 0,
            simulation: BuildState::Idle,
            fold: None,
            folding: Vec::new(),
        }));
        let (frozen, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let served = Arc::new(AtomicUsize::new(0));
        let thread = {
            let (window, frozen, stop) = (window.clone(), frozen.clone(), stop.clone());
            let served = served.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let _ = woken.recv_timeout(Duration::from_millis(10));
                    while !frozen.load(Ordering::Relaxed) {
                        let Some(job) = jobs.next() else { break };
                        Job::answer(job, |r| {
                            served.fetch_add(1, Ordering::Relaxed);
                            window.lock().unwrap().serve(r)
                        });
                    }
                }
            })
        };
        Rig { server: Some(server), window, frozen, served, stop, thread: Some(thread) }
    }

    fn url(&self) -> String {
        self.server.as_ref().unwrap().url()
    }

    fn call(&self, tool: &str, arguments: Value) -> Result<Value, Value> {
        call(&self.url(), tool, arguments)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.server.take();
        let _ = self.thread.take().unwrap().join();
    }
}

/// Una petición JSON-RPC cruda. Devuelve el estado HTTP y el cuerpo.
fn post(url: &str, headers: &[(&str, &str)], body: &Value) -> (u16, String) {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().http_status_as_error(false).build().into();
    let mut req = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut res = req.send(body.to_string()).unwrap();
    (res.status().as_u16(), res.body_mut().read_to_string().unwrap())
}

fn rpc(url: &str, method: &str, params: Value) -> Value {
    let auth = format!("Bearer {TOKEN}");
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let (status, text) = post(url, &[("Authorization", &auth)], &body);
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

/// `Ok`: el JSON de la herramienta. `Err`: su error, con `code`, `message` y `retryable`.
fn call(url: &str, tool: &str, arguments: Value) -> Result<Value, Value> {
    let res = rpc(url, "tools/call", json!({"name": tool, "arguments": arguments}));
    let result = &res["result"];
    let text = result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{res}"));
    let out: Value = serde_json::from_str(text).unwrap();
    if result["isError"] == json!(true) {
        return Err(out["error"].clone());
    }
    Ok(out)
}

fn fold(x: f64) -> Value {
    json!({"op": "add_line", "from": {"x": x, "y": 0}, "to": {"x": x, "y": 2}, "kind": "valley"})
}

fn initialize() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"}
    }})
}

/// GARANTIZA la puerta: sin token, con otro, desde un navegador o con un `Host` ajeno (DNS
/// rebinding) no se entra; y nada anuncia OAuth, que haría a los clientes ignorar el token.
#[test]
fn solo_entra_quien_trae_el_token_y_no_es_un_navegador() {
    let rig = Rig::new();
    let (url, good) = (rig.url(), format!("Bearer {TOKEN}"));
    let status = |headers: &[(&str, &str)]| post(&url, headers, &initialize()).0;
    assert_eq!(status(&[]), 401);
    assert_eq!(status(&[("Authorization", "Bearer token-de-prueba-012345678X")]), 401);
    assert_eq!(status(&[("Authorization", &good), ("Origin", "https://malo.example")]), 403);
    assert_eq!(status(&[("Authorization", &good), ("Host", "malo.example")]), 403);
    assert_eq!(status(&[("Authorization", &good)]), 200);
    let oauth = url.replace("/mcp", "/.well-known/oauth-protected-resource");
    assert_eq!(post(&oauth, &[], &json!({})).0, 404);
    assert_eq!(rig.served.load(Ordering::Relaxed), 0, "nada de esto llega a la ventana");
}

/// GARANTIZA lo que el agente descubre: instrucciones, herramientas con descripción y esquemas
/// SIN `$ref`, que no todos los clientes resuelven.
#[test]
fn el_agente_descubre_las_herramientas() {
    let rig = Rig::new();
    let auth = format!("Bearer {TOKEN}");
    let (_, hello) = post(&rig.url(), &[("Authorization", &auth)], &initialize());
    let hello: Value = serde_json::from_str(&hello).unwrap();
    assert_eq!(hello["result"]["serverInfo"]["name"], "origami-patterns");
    assert!(hello["result"]["instructions"].as_str().unwrap().contains("get_document"));
    let tools = rpc(&rig.url(), "tools/list", json!({}));
    let tools = tools["result"]["tools"].as_array().unwrap();
    let mut names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    let expected = [
        "accept_fixes",
        "assign_folds",
        "design_from_tree",
        "draw_tree",
        "edit_document",
        "edit_tree",
        "fold_figure",
        "generate_pattern",
        "get_document",
        "history",
        "read_figure",
        "simulate_3d",
        "sketch_figure",
        "suggest_fixes",
        "validate",
        "view_picture",
    ];
    assert_eq!(names, expected);
    for t in tools {
        assert!(t["description"].as_str().is_some_and(|d| d.len() > 20), "{t}");
        assert!(!t["inputSchema"].to_string().contains("$ref"), "{t}");
    }
}

/// GARANTIZA el recorrido normal: generar, leer, editar en lote, validar y deshacer.
#[test]
fn un_agente_dibuja_valida_y_deshace() {
    let rig = Rig::new();
    let miura = json!({"pattern": {"type": "miura", "columns": 3, "rows": 3}});
    let made = rig.call("generate_pattern", miura).unwrap();
    let read = rig.call("get_document", json!({"limit": 2})).unwrap();
    assert_eq!(read["revision"], made["revision"]);
    assert_eq!(read["elements"].as_array().unwrap().len(), 2);
    assert!(read["next_offset"].is_number());
    assert_eq!(rig.call("validate", json!({})).unwrap()["closes"], true);

    let blank = json!({"pattern": {"type": "blank", "width": 2, "height": 2}});
    rig.call("generate_pattern", blank).unwrap();
    let cross = json!({"operations": [fold(1.0), {
        "op": "add_line", "from": {"x": 0, "y": 1}, "to": {"x": 2, "y": 1}, "kind": "valley"
    }]});
    let drawn = rig.call("edit_document", cross).unwrap();
    assert_eq!(drawn["created"].as_array().unwrap().len(), 2);
    assert_eq!(rig.call("validate", json!({})).unwrap()["locally_flat_foldable"], false);
    let fixed = rig.call("assign_folds", json!({})).unwrap();
    assert_eq!(rig.call("validate", json!({})).unwrap()["locally_flat_foldable"], true);

    let undo = json!({"action": "undo", "expected_revision": fixed["revision"]});
    assert_eq!(rig.call("history", undo.clone()).unwrap()["revision"], drawn["revision"]);
    // La misma orden repetida ya no describe el estado actual: no deshace otra vez.
    assert_eq!(rig.call("history", undo).unwrap_err()["code"], "conflict");
}

/// GARANTIZA que se vuelve de una vez a cualquier estado del agente, que eso también se deshace, que no
/// borra lo que ha hecho el usuario, y que se avisa si una edición deja sin plegar lo que plegaba.
#[test]
fn un_agente_vuelve_a_un_estado_anterior() {
    let rig = Rig::new();
    let vertical = |x: f64| json!({"op": "add_line", "from": {"x": x, "y": 0}, "to": {"x": x, "y": 2}, "kind": "valley"});
    let level = json!({"op": "add_line", "from": {"x": 0, "y": 1}, "to": {"x": 2, "y": 1},
        "kind": "valley"});
    let drawn = rig.call("edit_document", json!({"operations": [vertical(1.0), level]})).unwrap();
    // A medio dibujar no se avisa.
    assert!(drawn.get("no_longer_folds").is_none());
    let good = rig.call("assign_folds", json!({})).unwrap();
    let one = json!({"operations": [{"op": "add_line", "from": {"x": 1, "y": 1},
        "to": {"x": 2, "y": 2}, "kind": "mountain"}]});
    let bad = rig.call("edit_document", one).unwrap();
    assert!(bad["no_longer_folds"]["count"].as_u64().unwrap() >= 1, "{bad}");
    let more = rig.call("edit_document", json!({"operations": [vertical(0.5)]})).unwrap();

    let restore = |now: &Value, to: &Value| {
        rig.call(
            "history",
            json!({"action": "restore", "expected_revision": now["revision"],
            "to_revision": to["revision"]}),
        )
    };
    let back = restore(&more, &good).unwrap();
    assert_eq!(back["revision"], good["revision"]);
    let undo = json!({"action": "undo", "expected_revision": back["revision"]});
    let undone = rig.call("history", undo).unwrap();
    assert_eq!(undone["revision"], more["revision"]);
    let no_target = json!({"action": "restore", "expected_revision": undone["revision"]});
    assert_eq!(rig.call("history", no_target).unwrap_err()["code"], "invalid_input");

    // El usuario cambia el dibujo por su cuenta.
    {
        let mut window = rig.window.lock().unwrap();
        window.history.push(EditorDocument::new(2.0, 4).unwrap());
        window.at = window.history.len() - 1;
    }
    let now = rig.call("get_document", json!({"elements": false})).unwrap();
    assert_eq!(restore(&now, &good).unwrap_err()["code"], "conflict");
}

/// GARANTIZA el recorrido de una figura por la red: se describe, se diseña, se lee el árbol y
/// generar otra cosa no lo borra.
#[test]
fn un_agente_disena_una_figura_con_palabras() {
    let rig = Rig::new();
    let bird = json!({"figure": {"parts": [
        {"name": "head", "length": 3},
        {"name": "tail", "length": 2},
        {"name": "wings", "length": 4, "pair": true}
    ]}});
    let made = rig.call("design_from_tree", bird).unwrap();
    assert_eq!(made["design"]["tips"], 4);
    assert_eq!(made["design"]["symmetric"], true);
    assert_eq!(rig.call("validate", json!({})).unwrap()["locally_flat_foldable"], true);
    let tree = |rig: &Rig| rig.call("get_document", json!({})).unwrap()["tree"].clone();
    assert_eq!(tree(&rig)["bones"].as_array().unwrap().len(), 4);
    let again = rig.call("design_from_tree", json!({})).unwrap();
    assert_eq!(again["revision"], made["revision"], "mismo árbol, mismo patrón");
    rig.call(
        "generate_pattern",
        json!({"pattern": {"type": "waterbomb", "cells": 1, "cell_size": 1}}),
    )
    .unwrap();
    assert_eq!(tree(&rig)["tips"], 4);
    let err = rig.call("design_from_tree", json!({"figure": {"parts": []}})).unwrap_err();
    assert_eq!((&err["code"], &err["retryable"]), (&json!("invalid_input"), &json!(false)));
}

/// GARANTIZA que el ejemplo que se le enseña al modelo es de verdad un buen árbol: el tronco
/// separa las patas de delante de las de detrás, y sale simétrico y con las medidas exactas.
#[test]
fn el_ejemplo_de_las_instrucciones_se_puede_disenar() {
    let example = mcp_server::INSTRUCTIONS
        .lines()
        .find_map(|l| l.strip_prefix("Example, a pangolin: "))
        .expect("falta el ejemplo");
    let parts: Value = serde_json::from_str(example).unwrap();
    let rig = Rig::new();
    let made = rig.call("design_from_tree", json!({"figure": {"parts": parts}})).unwrap();
    let design = &made["design"];
    assert_eq!((&design["tips"], &design["symmetric"]), (&json!(6), &json!(true)));
    assert_eq!(design["length_error_percent"], 0.0);
    let legs = |name: &str| {
        let part = parts.as_array().unwrap().iter().find(|p| p["name"] == name).unwrap();
        part["from"].clone()
    };
    assert_ne!(legs("front leg"), legs("hind leg"));
}

/// GARANTIZA el ENSAYO: se ven los fallos que tendría un cambio, y cuáles son nuevos, sin tocar
/// el documento ni el historial.
#[test]
fn un_cambio_se_ensaya_sin_aplicarlo() {
    let rig = Rig::new();
    let before = rig.call("edit_document", json!({"operations": [fold(1.0)]})).unwrap();
    let cross = json!([{
        "op": "add_line", "from": {"x": 0, "y": 1}, "to": {"x": 2, "y": 1}, "kind": "mountain"
    }]);
    let tried = rig.call("edit_document", json!({"operations": cross, "dry_run": true})).unwrap();
    assert_eq!(tried["applied"], false);
    assert_eq!(tried["validation"]["locally_flat_foldable"], false);
    assert_eq!(tried["new_problems"][0]["at"], json!({"x": 1.0, "y": 1.0}));
    assert_eq!(tried["revision"], before["revision"], "sigue siendo la de antes");
    assert_eq!(rig.window.lock().unwrap().commits, 1);

    let bad = json!({"operations": [{"op": "delete", "ids": [999]}], "dry_run": true});
    assert_eq!(rig.call("edit_document", bad).unwrap_err()["code"], "not_found");
    let applied = rig.call("edit_document", json!({"operations": cross})).unwrap();
    assert_ne!(applied["revision"], before["revision"]);
    assert_eq!(rig.window.lock().unwrap().commits, 2);
}

/// GARANTIZA que una figura descrita con palabras se puede REVISAR antes de calcular nada: solo
/// cambia el árbol, el patrón sale de lo que el usuario deje, y no se pisa lo que él corrigió.
#[test]
fn el_arbol_se_revisa_antes_de_hacer_el_patron() {
    let rig = Rig::new();
    rig.call("edit_document", json!({"operations": [fold(1.0)]})).unwrap();
    let figure = json!({"figure": {"parts": [
        {"name": "head", "length": 3},
        {"name": "wings", "length": 4, "pair": true}
    ]}});
    let drawn = rig.call("sketch_figure", figure.clone()).unwrap();
    assert_eq!(drawn["skeleton"]["tips"], 3);
    assert_eq!(drawn["skeleton"]["bones"][1], json!({"name": "wings", "length": 4.0}));
    let read = rig.call("get_document", json!({})).unwrap();
    assert_eq!(read["elements"].as_array().unwrap().len(), 1, "los pliegues no se tocan");
    assert_eq!(read["tree"]["tips"], 3);

    // El usuario lo cambia; el modelo, que aún cree que está como lo dejó, se entera.
    let users = json!({"figure": {"parts": [{"name": "arm", "length": 2, "pair": true}]}});
    rig.call("sketch_figure", users).unwrap();
    let mut late = figure;
    late["expected_revision"] = drawn["revision"].clone();
    assert_eq!(rig.call("sketch_figure", late).unwrap_err()["code"], "conflict");
    assert_eq!(rig.call("design_from_tree", json!({})).unwrap()["design"]["tips"], 2);

    let err = rig.call("sketch_figure", json!({"figure": {"parts": []}})).unwrap_err();
    assert_eq!(err["code"], "invalid_input");
}

/// GARANTIZA que un agente puede dejar solo el esqueleto, para que el usuario lo corrija, y que el
/// diseño posterior parte de él.
#[test]
fn un_agente_dibuja_el_esqueleto_de_una_imagen() {
    let rig = Rig::new();
    let made = rig
        .call(
            "draw_tree",
            json!({"skeleton": {"picture_aspect": 2, "joints": [
                {"name": "body", "x": 500, "y": 500},
                {"name": "head", "from": "body", "x": 500, "y": 100},
                {"name": "wing", "from": "body", "x": 100, "y": 400},
                {"name": "other wing", "mirror_of": "wing"}
            ]}}),
        )
        .unwrap();
    assert_eq!(made["skeleton"]["tips"], 3);
    assert_eq!(rig.window.lock().unwrap().commits, 1);
    assert_eq!(rig.call("design_from_tree", json!({})).unwrap()["design"]["tips"], 3);
}

/// GARANTIZA que un diseño largo se corta en el plazo y suelta su plaza: el siguiente cálculo entra.
#[test]
fn un_diseno_que_pasa_del_plazo_se_cancela_de_verdad() {
    let rig = Rig::with(|c| c.compute_timeout = Duration::from_millis(1));
    let parts: Vec<Value> = (0..8)
        .map(|i| json!({"name": format!("p{i}"), "length": 3 + i % 3, "pair": true}))
        .collect();
    for _ in 0..4 {
        let err = rig.call("design_from_tree", json!({"figure": {"parts": parts}})).unwrap_err();
        assert_eq!(err["code"], "timeout", "{err}");
        std::thread::sleep(Duration::from_millis(1500));
    }
    assert_eq!(rig.window.lock().unwrap().commits, 0);
}

/// GARANTIZA que quien escribe sobre algo que ya cambió se entera y no pisa nada.
#[test]
fn una_revision_vieja_es_un_conflicto_y_no_escribe() {
    let rig = Rig::new();
    let first = rig.call("get_document", json!({})).unwrap()["revision"].clone();
    rig.call("edit_document", json!({"operations": [fold(0.5)]})).unwrap();
    let late = json!({"operations": [fold(1.5)], "expected_revision": first});
    let err = rig.call("edit_document", late).unwrap_err();
    assert_eq!((&err["code"], &err["retryable"]), (&json!("conflict"), &json!(true)));
    assert_eq!(rig.window.lock().unwrap().commits, 1);
}

/// GARANTIZA que varios agentes a la vez no se pierden cambios: están los trazos de todos.
#[test]
fn varios_agentes_a_la_vez_no_se_pisan() {
    let rig = Rig::new();
    let (agents, edits) = (6, 5);
    std::thread::scope(|s| {
        for a in 0..agents {
            let url = rig.url();
            s.spawn(move || {
                for e in 0..edits {
                    let x = 0.05 * (1 + a * edits + e) as f64;
                    call(&url, "edit_document", json!({"operations": [fold(x)]})).unwrap();
                }
            });
        }
    });
    let window = rig.window.lock().unwrap();
    assert_eq!(window.doc().elements().len(), agents * edits);
    assert_eq!(window.commits, agents * edits, "cada llamada es UNA entrada de deshacer");
}

/// GARANTIZA que una orden caducada no se aplica tarde: el agente ya la dio por fallida.
#[test]
fn una_orden_que_caduca_no_se_aplica_despues() {
    let rig = Rig::with(|c| c.app_timeout = Duration::from_millis(150));
    let revision = rig.call("get_document", json!({})).unwrap()["revision"].clone();
    rig.frozen.store(true, Ordering::Relaxed);
    let err =
        rig.call("history", json!({"action": "undo", "expected_revision": revision})).unwrap_err();
    assert_eq!((&err["code"], &err["retryable"]), (&json!("timeout"), &json!(true)));
    let before = rig.served.load(Ordering::Relaxed);
    rig.frozen.store(false, Ordering::Relaxed);
    rig.call("get_document", json!({})).unwrap();
    assert_eq!(rig.served.load(Ordering::Relaxed), before + 1, "solo la lectura nueva");
}

/// GARANTIZA que un argumento mal escrito se rechaza y no llega a la ventana.
#[test]
fn un_argumento_desconocido_se_rechaza() {
    let rig = Rig::new();
    let args = json!({"name": "edit_document", "arguments": {"operaciones": []}});
    let res = rpc(&rig.url(), "tools/call", args);
    assert!(res["error"].is_object() || res["result"]["isError"] == json!(true), "{res}");
    assert_eq!(rig.served.load(Ordering::Relaxed), 0);
}

/// GARANTIZA el ciclo de vida: un puerto ocupado se dice, y al apagar queda libre enseguida.
#[test]
fn el_puerto_ocupado_se_explica_y_al_apagar_se_libera() {
    let (first, _jobs) = McpServer::start(Config::new(0, TOKEN), || {}).unwrap();
    let port = first.port();
    let again = McpServer::start(Config::new(port, TOKEN), || {});
    assert!(matches!(again, Err(StartError::PortInUse(p)) if p == port));
    drop(first);
    assert!(McpServer::start(Config::new(port, TOKEN), || {}).is_ok());
    assert!(matches!(McpServer::start(Config::new(0, "corto"), || {}), Err(StartError::WeakToken)));
    // El código de error es el contrato: que no cambie de nombre sin querer.
    assert_eq!(serde_json::to_value(ErrorCode::ReadOnly).unwrap(), "read_only");
}

/// MIDE lo que añade el servidor a una lectura y a una edición, sin la ventana (que atiende al
/// instante). El tope es holgado: caza un bloqueo, no una máquina lenta.
#[test]
fn el_servidor_no_anade_retraso_apreciable() {
    let rig = Rig::new();
    let lines: Vec<Value> = (1..900).map(|i| fold(2.0 * i as f64 / 900.0)).collect();
    rig.call("edit_document", json!({"operations": lines})).unwrap();
    let median = |f: &dyn Fn()| {
        let mut t: Vec<Duration> = (0..21)
            .map(|_| {
                let start = Instant::now();
                f();
                start.elapsed()
            })
            .collect();
        t.sort_unstable();
        t[10]
    };
    let read = median(&|| {
        rig.call("get_document", json!({})).unwrap();
    });
    let edit = median(&|| {
        rig.call("edit_document", json!({"operations": [{"op": "invert_all"}]})).unwrap();
    });
    println!("899 trazos: lectura {read:?}, edición {edit:?}");
    assert!(read < Duration::from_millis(500) && edit < Duration::from_millis(500));
}

/// GARANTIZA que simular espera al PLEGADO, no solo a que el modelo se construya, y que un patrón
/// rechazado contesta sin esperar a un plegado que no va a haber.
#[test]
fn simular_espera_al_resultado_del_plegado() {
    let rig = Rig::new();
    let fold = |state| Some(FoldReport { state, ..Default::default() });
    let steps = vec![
        (BuildState::Idle, None),
        (BuildState::Computing, None),
        (BuildState::Built, None),
        (BuildState::Built, fold(FoldState::Computing)),
        (BuildState::Built, fold(FoldState::Partial)),
    ];
    rig.window.lock().unwrap().folding = steps;
    let done = rig.call("simulate_3d", json!({})).unwrap();
    assert_eq!(done["session"]["fold"]["state"], "partial", "{done}");

    let rejected = BuildState::Rejected("no cierra".into());
    rig.window.lock().unwrap().folding = vec![(BuildState::Idle, None), (rejected, None)];
    let before = Instant::now();
    let done = rig.call("simulate_3d", json!({})).unwrap();
    assert_eq!(done["session"]["simulation"]["state"], "rejected", "{done}");
    assert!(before.elapsed() < Duration::from_secs(2));
}

/// GARANTIZA que retocar el árbol es un solo paso de deshacer y devuelve cómo quedó.
#[test]
fn el_arbol_se_retoca_y_se_devuelve() {
    let rig = Rig::new();
    let parts = json!([{"name": "head", "length": 2}, {"name": "leg", "length": 2, "pair": true}]);
    rig.call("sketch_figure", json!({"figure": {"parts": parts}})).unwrap();
    let ops = json!([{"op": "set_length", "part": "leg", "length": 4}]);
    let done = rig.call("edit_tree", json!({"changes": {"operations": ops}})).unwrap();
    let legs = done["tree"]["bones"].as_array().unwrap().iter();
    assert_eq!(legs.filter(|b| b["length"] == 4.0).count(), 2, "{done}");
    assert_eq!(rig.window.lock().unwrap().commits, 2);
}

/// GARANTIZA que por la red la imagen viaja como dice MCP: un bloque propio detrás del texto.
#[test]
fn el_dibujo_viaja_como_imagen() {
    let rig = Rig::new();
    let res = rpc(&rig.url(), "tools/call", json!({"name": "view_picture", "arguments": {}}));
    let content = &res["result"]["content"];
    assert_eq!((&content[0]["type"], &content[1]["type"]), (&json!("text"), &json!("image")));
    assert_eq!(content[1]["mimeType"], "image/png");
    assert!(content[1]["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));
}

/// GARANTIZA que los arreglos se aceptan sobre lo mismo que se miró, y que con el patrón ya
/// cambiado se rechazan en vez de aplicar los números a otra cosa.
#[test]
fn los_arreglos_exigen_la_revision_que_se_miro() {
    let rig = Rig::new();
    // Una cruz de valles a la que le falta un brazo, en una rejilla de cuatro.
    let line = |a: [f64; 2], b: [f64; 2]| json!({"op": "add_line", "from": {"x": a[0], "y": a[1]}, "to": {"x": b[0], "y": b[1]}, "kind": "valley"});
    let ops = json!([
        line([0.0, 0.5], [2.0, 0.5]),
        line([0.0, 1.0], [2.0, 1.0]),
        line([0.0, 1.5], [2.0, 1.5]),
        line([0.5, 0.0], [0.5, 2.0]),
        line([1.5, 0.0], [1.5, 2.0]),
        line([1.0, 0.0], [1.0, 0.5]),
        line([1.0, 1.0], [1.0, 2.0]),
    ]);
    rig.call("edit_document", json!({ "operations": ops })).unwrap();
    let found = rig.call("suggest_fixes", json!({})).unwrap();
    let args = json!({ "numbers": [1], "expected_revision": found["revision"] });
    assert_eq!(found["fixes"].as_array().map(Vec::len), Some(1), "{found}");
    rig.call("edit_document", json!({ "operations": [fold(0.25)] })).unwrap();
    assert_eq!(rig.call("accept_fixes", args.clone()).unwrap_err()["code"], "conflict");
    let now = rig.call("get_document", json!({ "elements": false })).unwrap();
    let undo = json!({ "action": "undo", "expected_revision": now["revision"] });
    rig.call("history", undo).unwrap();
    let done = rig.call("accept_fixes", args).unwrap();
    assert_eq!(done["accepted"]["added"].as_array().map(Vec::len), Some(1), "{done}");
}
