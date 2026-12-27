//! Capas, rejilla, papel, referencias y los arreglos que propone el motor.

use agent_tools::compute;
use agent_tools::edit::{apply_edits, EditOp};
use agent_tools::repair::{accept_fixes, suggest_fixes, Completion, Fix};
use agent_tools::view::{document_view, DocumentQuery, DocumentView, GridView, LineKind};
use agent_tools::{ErrorCode, ToolError};
use editor_core::document::{EditorDocument, FoldState, StrokeInfo};
use engine::assignment::role::CreaseRole;
use engine::planar::SegmentAssignment;
use serde_json::{json, Value};

fn sheet() -> EditorDocument {
    EditorDocument::new(2.0, 8).unwrap()
}

fn edit(doc: &EditorDocument, ops: Value) -> Result<(EditorDocument, Vec<u64>), ToolError> {
    let ops: Vec<EditOp> = serde_json::from_value(ops).unwrap();
    apply_edits(doc, &ops)
}

fn code(doc: &EditorDocument, op: Value) -> Option<ErrorCode> {
    edit(doc, json!([op])).err().map(|e| e.code)
}

fn view(doc: &EditorDocument) -> DocumentView {
    document_view(doc, &DocumentQuery::default()).unwrap()
}

fn line(x: f64, kind: &str) -> Value {
    json!({"op": "add_line", "from": {"x": x, "y": 0}, "to": {"x": x, "y": 2}, "kind": kind})
}

/// GARANTIZA que el agente se organiza en capas dentro de un lote: crea una, dibuja en ella, pasa
/// líneas, la renombra, la oculta y la borra con lo suyo, y que lo ve al leer.
#[test]
fn se_organiza_en_capas() {
    let (doc, ids) = edit(
        &sheet(),
        json!([
            line(0.5, "valley"),
            {"op": "add_layer", "name": "Detalle"},
            line(1.0, "mountain"),
            line(1.5, "mountain"),
        ]),
    )
    .unwrap();
    let seen = view(&doc).layers;
    assert_eq!(seen.len(), 2);
    assert_eq!((seen[1].name.as_str(), seen[1].active, seen[1].lines), ("Detalle", true, 2));
    assert_eq!((seen[0].active, seen[0].lines), (false, 1));
    let first = seen[0].name.clone();

    let next = edit(
        &doc,
        json!([
            {"op": "move_to_layer", "ids": [ids[1]], "layer": first},
            {"op": "use_layer", "layer": first},
            {"op": "rename_layer", "layer": "Detalle", "name": "Escamas"},
            {"op": "show_layer", "layer": "Escamas", "visible": false},
        ]),
    )
    .unwrap()
    .0;
    let seen = view(&next).layers;
    assert_eq!((seen[0].lines, seen[0].active), (2, true));
    assert_eq!((seen[1].name.as_str(), seen[1].lines, seen[1].visible), ("Escamas", 1, false));

    let gone = edit(&doc, json!([{"op": "remove_layer", "layer": "Detalle"}])).unwrap().0;
    assert_eq!(gone.elements().len(), 1);
    assert!(view(&gone).layers.is_empty(), "con una sola capa no hay nada que contar");
    assert_eq!(
        code(&gone, json!({"op": "remove_layer", "layer": first})),
        Some(ErrorCode::InvalidInput)
    );
    assert_eq!(code(&doc, json!({"op": "use_layer", "layer": "Nada"})), Some(ErrorCode::NotFound));
    let again = json!({"op": "add_layer", "name": "Detalle"});
    assert_eq!(code(&doc, again), Some(ErrorCode::InvalidInput), "dos con el mismo nombre");
}

/// GARANTIZA que una capa que bloqueó el usuario no se toca de ninguna forma: ni se borra, ni se
/// oculta, ni recibe líneas, ni las pierde al recortar el papel.
#[test]
fn una_capa_bloqueada_no_se_toca() {
    let (mut doc, ids) = edit(
        &sheet(),
        json!([line(0.5, "valley"), {"op": "add_layer", "name": "Mía"}, line(1.8, "valley")]),
    )
    .unwrap();
    let mine = doc.active_layer();
    doc.set_active_layer(0).unwrap();
    doc.set_layer_locked(mine, true).unwrap();
    for op in [
        json!({"op": "remove_layer", "layer": "Mía"}),
        json!({"op": "rename_layer", "layer": "Mía", "name": "Otra"}),
        json!({"op": "show_layer", "layer": "Mía", "visible": false}),
        json!({"op": "use_layer", "layer": "Mía"}),
        json!({"op": "move_to_layer", "ids": [ids[0]], "layer": "Mía"}),
        json!({"op": "cut_paper", "from": {"x": 1, "y": 0}, "to": {"x": 2, "y": 1}}),
    ] {
        assert_eq!(code(&doc, op.clone()), Some(ErrorCode::Locked), "{op}");
    }
    // Un recorte que no llega a sus líneas sí se puede.
    let corner = json!([{"op": "cut_paper", "from": {"x": 0, "y": 1.5}, "to": {"x": 0.3, "y": 2}}]);
    assert!(edit(&doc, corner).is_ok());
}

/// GARANTIZA que la rejilla se cambia y se apaga sin mover ninguna línea.
#[test]
fn la_rejilla_se_cambia_y_se_apaga() {
    let (doc, _) = edit(&sheet(), json!([line(0.7, "valley")])).unwrap();
    let set = |op: Value| edit(&doc, json!([op])).unwrap().0;
    let next = set(json!({"op": "set_grid", "vertical": 12}));
    assert_eq!(view(&next).grid, Some(GridView { vertical: 12, horizontal: 12, diagonal: 0 }));
    let next = set(json!({"op": "set_grid", "vertical": 6, "horizontal": 0, "diagonal": 4}));
    assert_eq!(view(&next).grid, Some(GridView { vertical: 6, horizontal: 0, diagonal: 4 }));
    let off = set(json!({"op": "set_grid", "vertical": 0}));
    assert_eq!(view(&off).grid, None);
    assert_eq!(off.elements(), doc.elements());
    assert!(off.check_integrity().is_ok());
    assert_eq!(
        code(&doc, json!({"op": "set_grid", "vertical": 100_000})),
        Some(ErrorCode::InvalidInput)
    );
}

/// GARANTIZA que recortar se queda con el trozo mayor y sus líneas, y que un corte que no cruza la
/// hoja se rechaza.
#[test]
fn el_papel_se_recorta() {
    let (doc, _) = edit(&sheet(), json!([line(0.5, "valley"), line(1.9, "valley")])).unwrap();
    let cut = |x: f64| json!({"op": "cut_paper", "from": {"x": x, "y": 0}, "to": {"x": 2, "y": 1}});
    let next = edit(&doc, json!([cut(1.0)])).unwrap().0;
    let seen = view(&next);
    assert_eq!(seen.paper.outline.map(|o| o.len()), Some(5));
    let trimmed = seen.elements.iter().find(|e| e.from.x > 1.0).unwrap();
    let low = trimmed.from.y.min(trimmed.to.y);
    assert!((low - 0.9).abs() < 1e-9, "la línea acaba en el borde nuevo: {low}");
    assert!(next.to_crease_pattern().is_ok());
    let inside = json!({"op": "cut_paper", "from": {"x": 0.7, "y": 0.7}, "to": {"x": 1, "y": 1}});
    assert_eq!(code(&doc, inside), Some(ErrorCode::InvalidInput));
}

/// GARANTIZA que una línea de referencia se hace pliegue en su sitio, con su mismo id y tocando lo
/// que tenía al lado, y que decir monte o valle lo decide.
#[test]
fn una_referencia_se_hace_pliegue() {
    let (mut doc, _) = edit(&sheet(), json!([line(1.0, "valley")])).unwrap();
    // Se queda corta por poco, como en un archivo importado.
    let id = doc.add_reference((0.0, 1.0), (0.9995, 1.0)).unwrap().unwrap();
    assert_eq!(view(&doc).elements[1].kind, LineKind::Reference);
    let next = edit(&doc, json!([{"op": "set_kind", "ids": [id], "kind": "mountain"}])).unwrap().0;
    let made = &view(&next).elements[1];
    assert_eq!((made.id, made.kind, made.state), (id, LineKind::Mountain, None));
    assert_eq!(made.to.x, 1.0, "llega a la línea");
    assert!(next.to_crease_pattern().is_ok());
}

/// Un plisado de 4 × 4 al que le falta un tramo, con otro que sobra o no dibujado en gris.
fn pleated(gray: bool) -> (EditorDocument, Option<u64>) {
    let mut doc = EditorDocument::new(4.0, 4).unwrap();
    let info = |role, fold| StrokeInfo { role, fold, computed: false };
    for k in 1..4 {
        for j in 0..4 {
            let (k, j) = (f64::from(k), f64::from(j));
            for (a, b) in [((k, j), (k, j + 1.0)), ((j, k), (j + 1.0, k))] {
                if (a, b) == ((1.0, 2.0), (2.0, 2.0)) {
                    continue;
                }
                let id = doc.add_crease(a, b, SegmentAssignment::Valley).unwrap().unwrap();
                doc.set_stroke_info(id, info(CreaseRole::Free, FoldState::Assigned)).unwrap();
            }
        }
    }
    let id = gray.then(|| {
        let id = doc.add_reference((1.0, 2.0), (2.0, 2.0)).unwrap().unwrap();
        let gray = info(CreaseRole::Reference, FoldState::Unassigned);
        doc.set_reference_info(id, gray).unwrap();
        id
    });
    (doc, id)
}

/// GARANTIZA que se dice qué falta sin tocar nada, que aceptarlo lo añade, y que después ya no
/// falta nada.
#[test]
fn se_propone_lo_que_falta_y_se_acepta() {
    let (doc, _) = pleated(false);
    let found = suggest_fixes(&doc, || true).unwrap();
    assert_eq!((found.fixes.len(), &found.completion), (1, &Completion::Minimal));
    let Fix::AddCreases { lines } = &found.fixes[0].fix else { panic!("{found:?}") };
    let xs = [lines[0].from.x, lines[0].to.x];
    assert!(lines.len() == 1 && xs.contains(&1.0) && xs.contains(&2.0) && lines[0].to.y == 2.0);
    let (next, summary) = accept_fixes(&doc, &[1], || true).unwrap();
    assert_eq!((summary.added.len(), next.elements().len()), (1, doc.elements().len() + 1));
    let after = suggest_fixes(&next, || true).unwrap();
    assert_eq!((after.fixes.len(), after.completion), (0, Completion::NotNeeded));

    let (doc, id) = pleated(true);
    let found = suggest_fixes(&doc, || true).unwrap();
    assert_eq!(found.fixes[0].fix, Fix::FoldReferences { ids: vec![id.unwrap()] });
    let (_, summary) = accept_fixes(&doc, &[1], || true).unwrap();
    assert_eq!(summary.folded, [id.unwrap()]);

    let code = |numbers: &[usize]| accept_fixes(&doc, numbers, || true).err().map(|e| e.code);
    assert_eq!(code(&[]), Some(ErrorCode::InvalidInput));
    assert_eq!(code(&[0]), Some(ErrorCode::NotFound));
    assert_eq!(code(&[7]), Some(ErrorCode::NotFound));
    let stopped = suggest_fixes(&doc, || false).unwrap_err();
    assert_eq!(stopped.code, ErrorCode::Timeout);
}

/// GARANTIZA que varios arreglos se aceptan juntos aunque dependan entre sí, y que el que depende
/// del ajuste no se acepta solo.
#[test]
fn los_arreglos_que_dependen_van_juntos() {
    let mut doc = EditorDocument::new(5.0, 5).unwrap();
    let free = StrokeInfo { role: CreaseRole::Free, fold: FoldState::Assigned, computed: false };
    let mut lines = vec![((1.0, 0.0), (1.0, 1.0)), ((1.0, 2.0), (1.0, 5.0))];
    lines.extend((2..5).map(|k| ((f64::from(k), 0.0), (f64::from(k), 5.0))));
    // La tercera, un poco torcida.
    lines.extend(
        [(1.0, 1.0), (2.0, 2.0), (3.04, 3.0), (4.0, 4.0)].map(|(b, a)| ((5.0, b), (0.0, a))),
    );
    for (a, b) in lines {
        let id = doc.add_crease(a, b, SegmentAssignment::Valley).unwrap().unwrap();
        doc.set_stroke_info(id, free).unwrap();
    }
    let found = suggest_fixes(&doc, || true).unwrap().fixes;
    assert!(matches!(found[0].fix, Fix::SnapToGrid { .. }), "{found:?}");
    let missing = found.iter().find(|f| matches!(f.fix, Fix::AddCreases { .. })).unwrap();
    assert!(missing.needs_snap);
    let alone = accept_fixes(&doc, &[missing.number], || true).unwrap_err();
    assert!(alone.message.contains("ajuste"), "{alone}");
    let (next, summary) = accept_fixes(&doc, &[missing.number, 1], || true).unwrap();
    assert!(summary.moved > 0 && summary.added.len() == 1, "{summary:?}");
    assert!(suggest_fixes(&next, || true).unwrap().fixes.is_empty());
}

/// GARANTIZA el recorrido con un patrón dibujado a mano: sus montes y valles son provisionales, así
/// que no impiden ver lo que falta; y tras aceptarlo se calculan todos, sin que lo añadido cambie
/// cómo se tratan los demás.
#[test]
fn lo_dibujado_a_mano_se_completa_y_se_asigna() {
    let mut ops: Vec<Value> = [0.5, 1.5].map(|x| line(x, "valley")).to_vec();
    let mut add = |a: [f64; 2], b: [f64; 2]| {
        ops.push(json!({"op": "add_line", "from": {"x": a[0], "y": a[1]}, "to": {"x": b[0], "y": b[1]}, "kind": "valley"}));
    };
    for y in [0.5, 1.0, 1.5] {
        add([0.0, y], [2.0, y]);
    }
    add([1.0, 0.0], [1.0, 0.5]);
    add([1.0, 1.0], [1.0, 2.0]);
    let doc = edit(&sheet(), json!(ops)).unwrap().0;
    assert!(compute::assign_folds(&doc, false, || true).is_err(), "falta un tramo");
    assert_eq!(suggest_fixes(&doc, || true).unwrap().fixes.len(), 1);
    let (next, summary) = accept_fixes(&doc, &[1], || true).unwrap();
    assert_eq!(summary.added.len(), 1);
    assert_eq!(view(&next).counts.unassigned, 1, "lo añadido aún no es monte ni valle");
    let (done, _) = compute::assign_folds(&next, false, || true).unwrap();
    assert!(compute::validate(&done).locally_flat_foldable);
}
