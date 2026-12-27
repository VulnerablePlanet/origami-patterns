//! Las herramientas dentro del proceso, con una ventana de mentira.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_tools::ToolError;
use editor_core::document::EditorDocument;
use mcp_server::{BuildState, Jobs, LocalTools, Request, Session, Snapshot, View};
use serde_json::{json, Value};

/// Atiende la cola hasta que se sueltan las herramientas.
fn window(jobs: Jobs, open: Arc<Mutex<EditorDocument>>) {
    std::thread::spawn(move || loop {
        let Some(job) = jobs.next() else {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        };
        job.answer(|request| {
            let mut doc = open.lock().unwrap();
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
    });
}

fn rig() -> (LocalTools, Arc<Mutex<EditorDocument>>) {
    let (tools, jobs) = LocalTools::new(|| {}, Duration::from_secs(2), Duration::from_secs(20));
    let open = Arc::new(Mutex::new(EditorDocument::default()));
    window(jobs, open.clone());
    (tools, open)
}

/// GARANTIZA que ninguna herramienta anunciada al modelo se queda sin atender (la lista sale del
/// servidor MCP y el reparto está escrito a mano).
#[tokio::test]
async fn todas_las_herramientas_anunciadas_se_atienden() {
    let (tools, _) = rig();
    let all = tools.list();
    assert_eq!(all.len(), 14);
    assert_eq!(all, tools.list(), "siempre en el mismo orden");
    for tool in all {
        assert!(!tool.description.is_empty(), "{}", tool.name);
        assert_eq!(tool.schema["type"], "object", "{}", tool.name);
        let answer = tools.call(&tool.name, json!({ "no_existe": 1 })).await;
        assert!(answer.is_error, "{}", tool.name);
        assert!(answer.text.contains("argumentos no válidos"), "{}: {}", tool.name, answer.text);
    }
    assert!(tools.call("borrar_disco", json!({})).await.text.contains("no existe"));
}

/// GARANTIZA que un cambio llega al documento abierto y que se puede leer después.
#[tokio::test]
async fn genera_y_lee() {
    let (tools, open) = rig();
    let before = open.lock().unwrap().clone();
    let made = tools
        .call(
            "generate_pattern",
            json!({ "pattern": { "type": "miura", "columns": 3, "rows": 3 } }),
        )
        .await;
    assert!(!made.is_error, "{}", made.text);
    assert_ne!(*open.lock().unwrap(), before);
    let read = tools.call("get_document", json!({ "elements": false })).await;
    let (made, read): (Value, Value) =
        (serde_json::from_str(&made.text).unwrap(), serde_json::from_str(&read.text).unwrap());
    assert_eq!(made["revision"], read["revision"]);
}

/// GARANTIZA que la imagen llega al chat como imagen, con su explicación aparte, y que solo esa
/// herramienta la devuelve.
#[tokio::test]
async fn el_dibujo_llega_como_imagen() {
    let (tools, _) = rig();
    let shows: Vec<_> = tools.list().into_iter().filter(|t| t.shows).map(|t| t.name).collect();
    assert_eq!(shows, ["view_picture"]);
    let seen = tools.call("view_picture", json!({})).await;
    assert!(!seen.is_error, "{}", seen.text);
    let [image] = &seen.images[..] else { panic!("{seen:?}") };
    assert_eq!(image.media, "image/png");
    assert!(image.data.starts_with("iVBORw0KGgo"), "la firma de un PNG en base64");
    let notes: Value = serde_json::from_str(&seen.text).unwrap();
    assert_eq!(notes["width"], 1024);
    assert!(notes["revision"].is_string());
    let failed = tools.call("view_picture", json!({ "highlight": [99] })).await;
    assert!(failed.is_error && failed.images.is_empty());
}
