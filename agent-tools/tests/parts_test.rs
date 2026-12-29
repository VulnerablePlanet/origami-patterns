//! Retocar el árbol por partes, el mapa de aletas y las operaciones que copian o construyen.

use agent_tools::compute::{self, FigureRequest, SketchRequest};
use agent_tools::edit::{apply_edits, EditOp};
use agent_tools::tree::{edit_tree, TreeEditRequest};
use agent_tools::view::{document_view, DocumentQuery, DocumentView, ElementView, LineKind};
use agent_tools::ErrorCode;
use editor_core::document::EditorDocument;
use serde_json::{from_value, json, Value};

fn sheet() -> EditorDocument {
    EditorDocument::new(2.0, 8).unwrap()
}

fn dog() -> EditorDocument {
    let parts = json!({"parts": [
        {"name": "head", "length": 2},
        {"name": "leg", "length": 2, "pair": true},
        {"name": "hips", "length": 3},
        {"name": "tail", "from": "hips", "length": 1},
        {"name": "hind leg", "from": "hips", "length": 2, "pair": true}
    ]});
    let req: SketchRequest = serde_json::from_value(parts).unwrap();
    compute::sketch_figure(&sheet(), &req).unwrap().0
}

fn view(doc: &EditorDocument) -> DocumentView {
    document_view(doc, &DocumentQuery::default()).unwrap()
}

fn retouch(doc: &EditorDocument, ops: Value) -> Result<EditorDocument, agent_tools::ToolError> {
    let req: TreeEditRequest = serde_json::from_value(json!({ "operations": ops })).unwrap();
    edit_tree(doc, &req)
}

fn bone(doc: &EditorDocument, name: &str) -> Option<(String, f64)> {
    let tree = view(doc).tree.unwrap();
    tree.bones.into_iter().find(|b| b.name == name).map(|b| (b.from, b.length))
}

fn edit(
    doc: &EditorDocument,
    ops: Value,
) -> Result<(EditorDocument, Vec<u64>), agent_tools::ToolError> {
    let ops: Vec<EditOp> = serde_json::from_value(ops).unwrap();
    apply_edits(doc, &ops)
}

fn lines(doc: &EditorDocument) -> Vec<ElementView> {
    view(doc).elements
}

fn ends(e: &ElementView) -> [f64; 4] {
    [e.from.x, e.from.y, e.to.x, e.to.y]
}

/// GARANTIZA que el árbol se retoca nombrando las partes que devuelve `get_document`, en un lote
/// que es todo o nada y sin tocar los pliegues, y que lo de un lado se hace en el otro.
#[test]
fn el_arbol_se_retoca_por_partes() {
    let doc = dog();
    assert_eq!(bone(&doc, "tail"), Some(("hips".into(), 1.0)));
    assert_eq!(bone(&doc, "leg (left)"), Some(("body".into(), 2.0)));
    let next = retouch(
        &doc,
        json!([
            {"op": "set_length", "part": "tail", "length": 5},
            {"op": "set_length", "part": "leg", "length": 3},
            {"op": "add", "name": "ear", "from": "head", "length": 1, "pair": true},
            {"op": "remove", "part": "hind leg (left)"},
            {"op": "move", "part": "leg (left)", "to": "hips"},
            {"op": "rename", "part": "leg (left)", "name": "back leg"}
        ]),
    )
    .unwrap();
    assert_eq!(bone(&next, "tail"), Some(("hips".into(), 5.0)));
    for side in ["left", "right"] {
        assert_eq!(bone(&next, &format!("back leg ({side})")), Some(("hips".into(), 3.0)));
        assert_eq!(bone(&next, &format!("ear ({side})")), Some(("head".into(), 1.0)));
        assert_eq!(bone(&next, &format!("hind leg ({side})")), None);
    }
    assert_eq!(next.elements(), doc.elements());

    let one: TreeEditRequest = serde_json::from_value(json!({
        "symmetric": false, "operations": [{"op": "set_length", "part": "leg (left)", "length": 4}]
    }))
    .unwrap();
    let next = edit_tree(&doc, &one).unwrap();
    assert_eq!(bone(&next, "leg (right)"), Some(("body".into(), 2.0)));
}

/// GARANTIZA que un nodo sin nombre (dibujado por el usuario) se puede nombrar por su número, y
/// que ese número sigue siendo el mismo durante todo el lote aunque se borren otros.
#[test]
fn lo_que_dibuja_el_usuario_se_nombra_por_su_numero() {
    let mut doc = sheet();
    doc.set_tree(editor_core::tree_templates::TreeTemplate::Star(5).build());
    let tree = view(&doc).tree.unwrap();
    let names: Vec<&str> = tree.bones.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["#1", "#2", "#3", "#4", "#5"]);
    let req: TreeEditRequest = serde_json::from_value(json!({"symmetric": false, "operations": [
        {"op": "remove", "part": "#2"},
        {"op": "rename", "part": "#5", "name": "tail"},
        {"op": "set_length", "part": "#4", "length": 9}
    ]}))
    .unwrap();
    let next = edit_tree(&doc, &req).unwrap();
    let (before, after) = (doc.tree().nodes(), next.tree().nodes());
    assert_eq!(after[next.tree().find("tail").unwrap()], before[5]);
    let bones = view(&next).tree.unwrap().bones;
    assert_eq!(bones.iter().filter(|b| b.length == 9.0).count(), 1);
    assert_eq!(
        bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
        ["#1", "#2", "#3", "tail"]
    );
}

#[test]
fn un_retoque_mal_pedido_dice_cual_y_no_cambia_nada() {
    let doc = dog();
    let fail = |ops| retouch(&doc, ops).unwrap_err();
    let e = fail(json!([
        {"op": "set_length", "part": "tail", "length": 5},
        {"op": "remove", "part": "wing"}
    ]));
    assert_eq!(e.code, ErrorCode::NotFound);
    assert!(e.message.contains("operations[1]") && e.message.contains("hips"), "{}", e.message);
    assert!(fail(json!([{"op": "remove", "part": "body"}])).message.contains("cuerpo"));
    let twice = json!([{"op": "add", "name": "tail", "length": 1}]);
    assert!(fail(twice).message.contains("ya hay"));
    assert!(fail(json!([{"op": "add", "name": "#3", "length": 1}])).message.contains("#"));
    assert!(fail(json!([{"op": "add", "name": "x", "length": 0}])).message.contains("mayor"));
    assert!(fail(json!([])).message.contains("vacío"));
    let empty = retouch(&sheet(), json!([{"op": "remove", "part": "tail"}])).unwrap_err();
    assert!(empty.message.contains("sketch_figure"), "{}", empty.message);
}

/// GARANTIZA que el agente sabe qué zona del papel es cada parte, y que deja de saberlo cuando
/// las líneas ya no son las del diseño.
#[test]
fn cada_aleta_se_encuentra_en_el_papel() {
    let (doc, summary) =
        compute::design_from_tree(&dog(), &FigureRequest::default(), || true).unwrap();
    let flaps = view(&doc).flaps;
    assert_eq!(flaps, summary.flaps);
    assert_eq!(flaps.len(), 6);
    let tail = flaps.iter().find(|f| f.name == "tail").unwrap();
    assert_eq!(tail.joins, "hips");
    assert!(tail.region.min.x >= 0.0 && tail.region.max.x <= 2.0);
    let inside = DocumentQuery {
        region: Some(serde_json::from_value(serde_json::to_value(tail.region).unwrap()).unwrap()),
        ..Default::default()
    };
    let near = document_view(&doc, &inside).unwrap();
    assert!(near.matching > 0 && near.matching < view(&doc).matching);
    let second = DocumentQuery { offset: Some(1), ..Default::default() };
    let second = document_view(&doc, &second).unwrap();
    assert!(second.tree.is_none() && second.flaps.is_empty(), "solo en la primera página");
    let id = doc.elements()[0].id;
    let (edited, _) = edit(&doc, json!([{"op": "delete", "ids": [id]}])).unwrap();
    assert!(view(&edited).flaps.is_empty());
}

#[test]
fn se_puede_pedir_una_rejilla_mayor() {
    let made = |json| {
        let req: FigureRequest = serde_json::from_value(json).unwrap();
        compute::design_from_tree(&dog(), &req, || true)
    };
    let (_, small) = made(json!({})).unwrap();
    let (doc, big) = made(json!({"min_grid": small.grid + 4})).unwrap();
    assert!(big.grid >= small.grid + 4, "{big:?}");
    assert!(compute::validate(&doc).locally_flat_foldable);
    assert_eq!(made(json!({"min_grid": 1000})).unwrap_err().code, ErrorCode::InvalidInput);
}

/// GARANTIZA las copias: en fila, en vuelta y en espejo, con su monte o valle, y sin repetir una
/// línea que ya está.
#[test]
fn las_lineas_se_copian() {
    let (doc, ids) = edit(
        &sheet(),
        json!([{"op": "add_line", "from": {"x": 1, "y": 1}, "to": {"x": 1.5, "y": 1}, "kind": "valley"}]),
    )
    .unwrap();
    let (row, made) =
        edit(&doc, json!([{"op": "copy", "ids": ids, "dx": 0, "dy": 0.25, "times": 3}])).unwrap();
    assert_eq!(made.len(), 3);
    assert_eq!(ends(lines(&row).last().unwrap()), [1.0, 1.75, 1.5, 1.75]);
    assert!(lines(&row).iter().all(|l| l.kind == LineKind::Valley));

    let around = json!([{"op": "copy_around", "ids": ids, "center": {"x": 1, "y": 1}, "degrees": 90, "times": 4}]);
    let (cross, made) = edit(&doc, around).unwrap();
    assert_eq!(made.len(), 3, "la cuarta cae sobre la primera");
    assert_eq!(ends(&lines(&cross)[1]), [1.0, 1.0, 1.0, 1.5]);

    let mirror = json!([{"op": "copy_mirrored", "ids": ids, "axis": "vertical", "position": 1}]);
    let (both, made) = edit(&doc, mirror).unwrap();
    assert_eq!((made.len(), lines(&both).len()), (1, 2));
    assert_eq!(ends(&lines(&both)[1]), [1.0, 1.0, 0.5, 1.0]);

    let out = json!([{"op": "copy", "ids": ids, "dx": 0.4, "dy": 0, "times": 2}]);
    let e = edit(&doc, out).unwrap_err();
    assert!(e.message.contains("operations[0]") && e.message.contains("fuera del papel"));
    let many = json!([{"op": "copy", "ids": ids, "dx": 0, "dy": 0, "times": 1000000}]);
    assert_eq!(edit(&doc, many).unwrap_err().code, ErrorCode::InvalidInput);
}

#[test]
fn una_linea_se_parte_y_se_deja_sin_plegar() {
    let (doc, ids) = edit(
        &sheet(),
        json!([{"op": "add_line", "from": {"x": 0, "y": 1}, "to": {"x": 2, "y": 1}, "kind": "mountain"}]),
    )
    .unwrap();
    let split =
        json!([{"op": "split", "id": ids[0], "at": [{"x": 1.5, "y": 1}, {"x": 0.5, "y": 1}]}]);
    let (next, made) = edit(&doc, split).unwrap();
    assert_eq!(made.len(), 3);
    let got: Vec<[f64; 4]> = lines(&next).iter().map(ends).collect();
    assert_eq!(got, [[0.0, 1.0, 0.5, 1.0], [0.5, 1.0, 1.5, 1.0], [1.5, 1.0, 2.0, 1.0]]);
    let off = json!([{"op": "split", "id": ids[0], "at": [{"x": 1, "y": 0.5}]}]);
    assert!(edit(&doc, off).unwrap_err().message.contains("no está sobre"));

    let (flat, _) = edit(&next, json!([{"op": "unfold", "ids": [made[1]]}])).unwrap();
    assert_eq!(lines(&flat)[1].state, Some("unfolded"));
    let back = json!([{"op": "set_kind", "ids": [made[1]], "kind": "valley"}]);
    assert_eq!(lines(&edit(&flat, back).unwrap().0)[1].state, None);
}

/// GARANTIZA que un pliegue se puede pedir por lo que hace (llevar esto sobre aquello) sin que el
/// modelo calcule coordenadas, y que si hay varios se eligen viéndolos.
#[test]
fn un_pliegue_se_construye_por_lo_que_hace() {
    let fold = |fold: Value, solution: Option<usize>| {
        let op = json!([{"op": "construct", "fold": fold, "kind": "valley", "solution": solution}]);
        edit(&sheet(), op).map(|(doc, _)| ends(&lines(&doc)[0]))
    };
    let p = |x: f64, y: f64| json!({ "x": x, "y": y });
    let corner = json!({"type": "point_to_point", "a": p(0.0, 0.0), "b": p(2.0, 2.0)});
    let mut got = fold(corner, None).unwrap();
    if got[0] > got[2] {
        got = [got[2], got[3], got[0], got[1]];
    }
    assert_eq!(got, [0.0, 2.0, 2.0, 0.0], "la otra diagonal, hasta los bordes");
    let edge = |a: Value, b: Value| json!({ "from": a, "to": b });
    let bottom = edge(p(0.0, 0.0), p(2.0, 0.0));
    let middle = edge(p(1.0, 0.0), p(1.0, 2.0));
    let across = edge(p(0.0, 1.0), p(2.0, 1.0));
    let both = json!({"type": "line_to_line", "a": middle, "b": across});
    let e = fold(both.clone(), None).unwrap_err();
    assert!(e.message.contains("solution") && e.message.contains("2 pliegues"), "{}", e.message);
    let (one, two) = (fold(both.clone(), Some(0)).unwrap(), fold(both.clone(), Some(1)).unwrap());
    assert_ne!(one, two);
    assert!(fold(both, Some(2)).is_err());
    let drop = json!({"type": "perpendicular", "point": p(0.5, 1.0), "line": bottom});
    assert!(fold(drop, None).unwrap()[0] == 0.5);
    // El clásico de los 60°: la esquina sobre la línea media, girando en la otra esquina.
    let sixty = json!({
        "type": "point_to_line", "pivot": p(0.0, 0.0), "point": p(2.0, 0.0), "line": middle
    });
    let got = fold(sixty, Some(0)).unwrap();
    let slope = ((got[3] - got[1]) / (got[2] - got[0])).atan().to_degrees().abs();
    assert!((slope - 30.0).abs() < 1e-3, "{got:?}");
    let same = json!({"type": "point_to_point", "a": p(1.0, 1.0), "b": p(1.0, 1.0)});
    assert!(fold(same, None).unwrap_err().message.contains("ningún pliegue"));
}

/// GARANTIZA que el agente ve las capas cuando importan y la rejilla del editor.
#[test]
fn el_resumen_dice_las_capas_y_la_rejilla() {
    let mut doc = sheet();
    let plain = view(&doc);
    assert!(plain.layers.is_empty());
    assert_eq!(plain.grid.map(|g| (g.vertical, g.horizontal)), Some((8, 8)));
    let id = doc.add_layer("detalle");
    doc.set_layer_locked(id, true).unwrap();
    let layers = view(&doc).layers;
    assert_eq!(layers.len(), 2);
    assert!(layers[1].locked && layers[0].active && !layers[1].active);
}

/// GARANTIZA que el ancho del cuerpo se pide al dibujar, al retocar o al diseñar, y se ve en el árbol.
#[test]
fn el_cuerpo_puede_ser_ancho() {
    let width = |doc: &EditorDocument| view(doc).tree.unwrap().body_width;
    assert_eq!(width(&dog()), None);
    let doc = retouch(&dog(), json!([{"op": "set_body_width", "width": 3}])).unwrap();
    assert_eq!(width(&doc), Some(3.0));
    let (made, summary) =
        compute::design_from_tree(&doc, &FigureRequest::default(), || true).unwrap();
    assert!(compute::validate(&made).locally_flat_foldable);
    assert_eq!((summary.symmetric, width(&made)), (Some(true), Some(3.0)));
    // Las patas de atrás miden 2 y la cola 1, pero la raíz puede estar en la cadera.
    assert!(summary.made_longer.is_empty(), "{:?}", summary.made_longer);

    // Pedirlo al diseñar cuenta igual con el árbol ya dibujado.
    let req = FigureRequest { body_width: Some(2.0), ..Default::default() };
    let (made, _) = compute::design_from_tree(&dog(), &req, || true).unwrap();
    assert_eq!(width(&made), Some(2.0));
    assert_eq!(width(&retouch(&doc, json!([{"op": "set_body_width"}])).unwrap()), None);

    let bad = retouch(&doc, json!([{"op": "set_body_width", "width": 0}])).unwrap_err();
    assert_eq!(bad.code, ErrorCode::InvalidInput);
    let odd = retouch(&doc, json!([{"op": "remove", "part": "tail"}])).unwrap();
    let error = compute::design_from_tree(&odd, &FigureRequest::default(), || true).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(error.message.contains("cola"), "{}", error.message);
}

/// GARANTIZA que las crestas se piden por parte y distancia al dibujar, al retocar o al diseñar, que se ven
/// en el árbol, y que el diseño dice dónde han quedado, su aleta y cuánto asoman los lados.
#[test]
fn las_crestas_se_piden_por_partes() {
    let parts = json!([{"name": "head", "length": 3}, {"name": "front leg", "length": 2, "pair": true},
        {"name": "hips", "length": 4}, {"name": "hind leg", "from": "hips", "length": 2, "pair": true},
        {"name": "tail", "from": "hips", "length": 6}]);
    let rows =
        json!([{"part": "hips", "at": 1.2, "height": 1}, {"part": "tail", "at": 2, "height": 1}]);
    let asked: FigureRequest =
        from_value(json!({"parts": parts, "body_width": 3, "ridges": rows})).unwrap();
    let (made, summary) = compute::design_from_tree(&sheet(), &asked, || true).unwrap();
    assert!(compute::validate(&made).locally_flat_foldable);
    let seen = view(&made).tree.unwrap().ridges;
    assert_eq!(
        serde_json::to_value(&seen).unwrap(),
        json!([
        {"part": "hips", "at": 1.2, "height": 1.0}, {"part": "tail", "at": 2.0, "height": 1.0}])
    );
    assert_eq!(
        serde_json::to_value(&summary.ridges).unwrap(),
        json!([
        {"name": "ridge 1", "part": "hips", "at": 1.0, "height": 1.0},
        {"name": "ridge 2", "part": "tail", "at": 2.0, "height": 1.0}])
    );
    assert!(summary.sides_past_back.unwrap() > 0.0);
    assert_eq!(summary.flaps.iter().filter(|f| f.name.starts_with("ridge")).count(), 2);
    let widths = compute::compare_widths(&made, summary.grid, &asked, || true);
    assert!(!widths.is_empty() && widths.iter().all(|w| w.body_width.is_some()), "{widths:?}");

    // Una figura sin crestas no habla de ellas.
    let bare = retouch(&made, json!([{"op": "set_ridges", "ridges": []}])).unwrap();
    let (_, plain) = compute::design_from_tree(&bare, &FigureRequest::default(), || true).unwrap();
    assert!(plain.ridges.is_empty() && plain.sides_past_back.is_none());

    let wrong = |ridge: Value| {
        retouch(&made, json!([{"op": "set_ridges", "ridges": [ridge]}])).unwrap_err().message
    };
    assert!(wrong(json!({"part": "neck", "at": 1, "height": 1})).contains("neck"));
    assert!(wrong(json!({"part": "body", "at": 1, "height": 1})).contains("cuerpo"));
    assert!(wrong(json!({"part": "tail", "at": 6, "height": 1})).contains("entre 0 y 6"));
    let leg = json!([{"part": "hind leg (left)", "at": 1, "height": 1}]);
    let off = from_value(json!({"ridges": leg})).unwrap();
    let error = compute::design_from_tree(&made, &off, || true).unwrap_err();
    assert!(error.code == ErrorCode::InvalidInput && error.message.contains("tronco"), "{error:?}");
}
