//! Restricciones y guías: que lo pedido se cumpla sin romper lo que ya estaba dibujado.

use agent_tools::edit::{apply_edits, EditOp};
use agent_tools::view::{document_view, DocumentQuery, DocumentView};
use agent_tools::{ErrorCode, ToolError};
use editor_core::document::EditorDocument;
use serde_json::{json, Value};

type P = (f64, f64);

fn edit(doc: &EditorDocument, ops: Value) -> Result<(EditorDocument, Vec<u64>), ToolError> {
    let ops: Vec<EditOp> = serde_json::from_value(ops).unwrap();
    apply_edits(doc, &ops)
}

/// Una hoja de 2 × 2 con esas líneas, y sus ids.
fn drawn(lines: &[(P, P)]) -> (EditorDocument, Vec<u64>) {
    let line = |(a, b): &(P, P)| json!({"op": "add_line", "from": {"x": a.0, "y": a.1}, "to": {"x": b.0, "y": b.1}, "kind": "valley"});
    let ops: Vec<Value> = lines.iter().map(line).collect();
    edit(&EditorDocument::new(2.0, 8).unwrap(), json!(ops)).unwrap()
}

fn constrain(
    doc: &EditorDocument,
    rules: Value,
    keep: &[u64],
) -> Result<EditorDocument, ToolError> {
    let op = json!([{"op": "constrain", "rules": rules, "keep": keep}]);
    edit(doc, op).map(|r| r.0)
}

fn ends(doc: &EditorDocument, id: u64) -> (P, P) {
    doc.element(id).unwrap().kind.endpoints()
}

fn direction(doc: &EditorDocument, id: u64) -> f64 {
    let (a, b) = ends(doc, id);
    (b.1 - a.1).atan2(b.0 - a.0).to_degrees()
}

fn view(doc: &EditorDocument) -> DocumentView {
    document_view(doc, &DocumentQuery::default()).unwrap()
}

/// GARANTIZA que lo pedido se cumple moviendo lo que se puede, que lo que hay que conservar no se
/// mueve, y que los extremos del borde siguen EN el borde: el patrón sigue cerrando.
#[test]
fn se_cumple_sin_salirse_del_borde() {
    let (doc, ids) = drawn(&[((0.5, 0.0), (0.5, 2.0)), ((0.0, 1.0), (2.0, 1.2))]);
    let rule = json!([{"type": "perpendicular", "a": ids[0], "b": ids[1]}]);
    let next = constrain(&doc, rule, &[ids[0]]).unwrap();
    assert_eq!(ends(&next, ids[0]), ends(&doc, ids[0]));
    assert!(direction(&next, ids[1]).abs() < 1e-7);
    let (a, b) = ends(&next, ids[1]);
    assert_eq!((a.0, b.0), (0.0, 2.0));
    assert!(next.to_crease_pattern().is_ok());
    let seen = serde_json::to_value(view(&next)).unwrap();
    let only = &seen["constraints"][0];
    assert_eq!(
        (&only["number"], &only["type"], &only["holds"]),
        (&json!(1), &json!("perpendicular"), &json!(true))
    );
    assert_eq!(only["a"], ids[0]);
}

/// GARANTIZA que las líneas que comparten un vértice siguen unidas, estén o no en la restricción.
#[test]
fn lo_que_estaba_unido_sigue_unido() {
    // Cuatro líneas que salen de un punto; solo se restringen dos.
    let center = (1.0, 1.0);
    let (doc, ids) = drawn(&[
        (center, (1.0, 2.0)),
        (center, (2.0, 0.7)),
        (center, (0.3, 0.0)),
        (center, (0.0, 1.2)),
    ]);
    assert!(doc.to_crease_pattern().is_ok());
    let rule = json!([{"type": "angle", "a": ids[0], "b": ids[1], "degrees": -120}]);
    let next = constrain(&doc, rule, &[]).unwrap();
    let turned = (direction(&next, ids[1]) - direction(&next, ids[0])).rem_euclid(180.0);
    assert!((turned - 60.0).abs() < 1e-6, "{turned}");
    let joined = ends(&next, ids[0]).0;
    assert!(ids.iter().all(|&id| ends(&next, id).0 == joined), "EXACTAMENTE el mismo punto");
    assert!(next.to_crease_pattern().is_ok());
}

/// GARANTIZA que unir, fijar una longitud y hacer simétrico dan lo que dicen, y que las reglas de
/// antes se mantienen al añadir otras.
#[test]
fn unir_medir_y_simetrizar() {
    let (doc, ids) = drawn(&[((0.4, 0.4), (0.9, 0.5)), ((1.6, 0.45), (1.2, 0.5))]);
    let end = |i: usize, end: &str| json!({"line": ids[i], "end": end});
    let next = constrain(&doc, json!([
        {"type": "symmetric", "a": end(0, "from"), "b": end(1, "from"), "axis": "vertical", "position": 1},
        {"type": "join", "a": end(0, "to"), "b": end(1, "to")},
    ]), &[]).unwrap();
    let (left, right) = (ends(&next, ids[0]), ends(&next, ids[1]));
    assert!((left.0 .0 + right.0 .0 - 2.0).abs() < 1e-7 && (left.0 .1 - right.0 .1).abs() < 1e-7);
    assert_eq!(left.1, right.1);
    let next =
        constrain(&next, json!([{"type": "length", "line": ids[0], "length": 0.7}]), &[]).unwrap();
    let (a, b) = ends(&next, ids[0]);
    assert!(((b.0 - a.0).hypot(b.1 - a.1) - 0.7).abs() < 1e-7);
    let all = serde_json::to_value(view(&next)).unwrap()["constraints"].clone();
    assert!(all.as_array().unwrap().iter().all(|c| c["holds"] == true), "{all}");
    assert_eq!(all.as_array().unwrap().len(), 3);

    // Mover una línea a mano las incumple; sin reglas nuevas se vuelven a aplicar las que hay.
    let moved = edit(&next, json!([{"op": "translate", "ids": [ids[1]], "dx": 0.1, "dy": 0.05}]))
        .unwrap()
        .0;
    let state = |d: &EditorDocument| {
        let v = serde_json::to_value(view(d)).unwrap();
        v["constraints"].as_array().map_or(0, |c| c.iter().filter(|c| c["holds"] == true).count())
    };
    assert!(state(&moved) < 3);
    assert_eq!(state(&constrain(&moved, json!([]), &[]).unwrap()), 3);
    let fewer = edit(&next, json!([{"op": "remove_constraints", "numbers": [1, 3]}])).unwrap().0;
    let left = serde_json::to_value(view(&fewer)).unwrap()["constraints"].clone();
    assert_eq!((left.as_array().unwrap().len(), &left[0]["type"]), (1, &json!("join")));
}

/// GARANTIZA que lo imposible se dice y no deja nada a medias: ni reglas que se contradicen, ni
/// mover lo bloqueado, ni dejar abierto un patrón que cerraba.
#[test]
fn lo_imposible_se_dice() {
    let (doc, ids) = drawn(&[((0.5, 0.0), (0.5, 2.0)), ((0.0, 1.0), (2.0, 1.2))]);
    let code = |doc: &EditorDocument, rules: Value, keep: &[u64]| {
        constrain(doc, rules, keep).err().map(|e| e.code)
    };
    let (a, b) = (ids[0], ids[1]);
    let square = json!({"type": "perpendicular", "a": a, "b": b});
    let both = json!([square, {"type": "parallel", "a": a, "b": b}]);
    assert_eq!(code(&doc, both, &[]), Some(ErrorCode::Unsolvable));
    assert_eq!(code(&doc, json!([square]), &[a, b]), Some(ErrorCode::Unsolvable));
    let mut locked = doc.clone();
    locked.set_layer_locked(0, true).unwrap();
    assert!(code(&locked, json!([square]), &[]).is_some());

    for bad in [
        json!({"type": "parallel", "a": a, "b": a}),
        json!({"type": "length", "line": a, "length": 0}),
        json!({"type": "angle", "a": a, "b": b, "degrees": 1000}),
    ] {
        assert!(code(&doc, json!([bad]), &[]).is_some(), "{bad}");
    }
    assert_eq!(
        code(&doc, json!([{"type": "length", "line": 99, "length": 1}]), &[]),
        Some(ErrorCode::NotFound)
    );
    assert_eq!(code(&doc, json!([]), &[]), Some(ErrorCode::InvalidInput), "no hay ninguna");
    let done = constrain(&doc, json!([square]), &[]).unwrap();
    assert_eq!(code(&done, json!([square]), &[]), Some(ErrorCode::InvalidInput), "ya está");

    // Una línea acaba EN MITAD de otra: al girar esta, aquella se quedaría colgando.
    let (tee, t) =
        drawn(&[((0.0, 1.0), (2.0, 1.4)), ((1.0, 1.2), (1.0, 2.0)), ((0.5, 0.0), (0.5, 2.0))]);
    assert!(tee.to_crease_pattern().is_ok());
    let turn = json!([{"type": "perpendicular", "a": t[0], "b": t[2]}]);
    let e = constrain(&tee, turn, &[t[2]]).unwrap_err();
    assert!(e.message.contains("cerraba"), "{e}");
}

/// GARANTIZA que las guías se ponen, se mueven, se quitan y se ven, y que no son líneas.
#[test]
fn las_guias_se_ponen_y_se_quitan() {
    let doc = EditorDocument::new(2.0, 8).unwrap();
    let next = edit(
        &doc,
        json!([
            {"op": "add_guide", "axis": "vertical", "position": 0.7},
            {"op": "add_guide", "axis": "horizontal", "position": 1.5},
        ]),
    )
    .unwrap()
    .0;
    let seen = view(&next).guides;
    assert_eq!((seen.len(), seen[0].position, seen[1].position), (2, 0.7, 1.5));
    assert!(next.elements().is_empty());
    let next = edit(
        &next,
        json!([
            {"op": "move_guide", "id": seen[0].id, "position": 0.9},
            {"op": "remove_guide", "id": seen[1].id},
        ]),
    )
    .unwrap()
    .0;
    assert_eq!(view(&next).guides.iter().map(|g| g.position).collect::<Vec<_>>(), [0.9]);
    let code = |op: Value| edit(&next, json!([op])).err().map(|e| e.code);
    let outside = json!({"op": "add_guide", "axis": "vertical", "position": 5});
    assert_eq!(code(outside), Some(ErrorCode::InvalidInput));
    assert_eq!(code(json!({"op": "remove_guide", "id": 999})), Some(ErrorCode::NotFound));
}
