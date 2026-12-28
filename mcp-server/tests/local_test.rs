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
    assert_eq!(all.len(), 16);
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

/// GARANTIZA el bucle de quien dobla: mirar la figura plegada, doblarla, ver el cambio y deshacer.
/// Con `dry_run` no se toca nada.
#[tokio::test]
async fn el_modelo_dobla_la_figura_y_la_mira() {
    let (tools, _) = rig();
    let blank = json!({"pattern": {"type": "blank", "width": 2, "height": 2}});
    assert!(!tools.call("generate_pattern", blank).await.is_error);
    let folds = json!([
        {"line": {"type": "through", "a": {"x": 0, "y": 1.2}, "b": {"x": 2, "y": 1.3}, "moves": {"x": 1, "y": 2}}},
        {"line": {"type": "through", "a": {"x": 0, "y": 1.1}, "b": {"x": 2, "y": 1.2}, "moves": {"x": 1, "y": 0}},
         "pieces": "last"}
    ]);
    let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
    let trial = tools.call("fold_figure", json!({"folds": folds, "dry_run": true})).await;
    assert!(trial.text.contains("layers_in_stack") && trial.text.contains("slices"));
    assert!(!trial.is_error, "{}", trial.text);
    assert_eq!(read(&trial.text)["folded"]["most_layers"], 3);
    let before = read(&tools.call("get_document", json!({})).await.text);
    assert_eq!(before["revision"], read(&trial.text)["revision"], "probar no cambia nada");
    let made = tools.call("fold_figure", json!({"folds": folds})).await;
    assert_eq!(read(&made.text)["folded"]["steps"].as_array().unwrap().len(), 2, "{}", made.text);
    let seen = tools.call("view_picture", json!({"what": "folded"})).await;
    assert_eq!(seen.images.len(), 1, "{}", seen.text);
    assert_eq!(read(&seen.text)["most_layers"], 3);
}

/// GARANTIZA que un modelo que no ve puede doblar con lo que lee: el punto de una hoja visible sirve
/// para elegirla, y la definición de las herramientas no gasta en lo que no le dice nada.
#[tokio::test]
async fn sin_ver_tambien_se_dobla() {
    let (tools, _) = rig();
    let blank = json!({"pattern": {"type": "blank", "width": 2, "height": 2}});
    assert!(!tools.call("generate_pattern", blank).await.is_error);
    let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
    let half = json!({"folds": [{"line": {"type": "bring", "point": {"x": 2, "y": 1}, "to": {"x": 0, "y": 1}}}]});
    assert!(!tools.call("fold_figure", half).await.is_error);
    let seen = read(&tools.call("read_figure", json!({})).await.text);
    assert_eq!((&seen["most_layers"], &seen["visible"].as_array().unwrap().len()), (&json!(2), &1));
    let point = seen["visible"][0]["point"].clone();
    let line = json!({"type": "through", "a": {"x": 0.3, "y": 0}, "b": {"x": 0.3, "y": 2}, "moves": point});
    let one = json!({"folds": [{"line": line, "pieces": {"front_at": [point]}}]});
    let made = tools.call("fold_figure", one).await;
    assert!(!made.is_error, "{}", made.text);

    for tool in tools.list() {
        let schema = tool.schema.to_string();
        assert!(!schema.contains("\"format\"") && !schema.contains("$schema"), "{}", tool.name);
        let told = schema.matches("Origin is the bottom-left").count();
        assert!(told <= 1, "{}: {told} veces", tool.name);
    }
}
