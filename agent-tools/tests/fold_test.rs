//! Doblar la figura plegada desde el contrato de los agentes.

use agent_tools::compute;
use agent_tools::fold::{fold_figure, FoldStep, FoldSummary};
use agent_tools::picture::{picture, PictureRequest};
use agent_tools::{ErrorCode, ToolError};
use editor_core::document::{EditorDocument, FoldState, StrokeInfo};
use engine::planar::SegmentAssignment;
use serde_json::{json, Value};

type Folded = Result<(EditorDocument, FoldSummary), ToolError>;

fn sheet() -> EditorDocument {
    EditorDocument::new(2.0, 8).unwrap()
}

fn fold(doc: &EditorDocument, folds: Vec<Value>) -> Folded {
    let folds: Vec<FoldStep> =
        folds.into_iter().map(|f| serde_json::from_value(f).unwrap()).collect();
    fold_figure(doc, &folds, || true)
}

/// Por `p`, con esa inclinación en grados; se mueve lo que queda a la izquierda de la dirección.
fn line((x, y): (f64, f64), degrees: f64, side: f64) -> Value {
    let (s, c) = degrees.to_radians().sin_cos();
    json!({"type": "through", "a": {"x": x, "y": y}, "b": {"x": x + c, "y": y + s},
        "moves": {"x": x - s * side, "y": y + c * side}})
}

fn pleat(p: (f64, f64), degrees: f64, depth: f64) -> Vec<Value> {
    let (s, c) = degrees.to_radians().sin_cos();
    vec![
        json!({"line": line(p, degrees, 1.0)}),
        json!({"line": line((p.0 + s * depth, p.1 - c * depth), degrees, -1.0), "pieces": "last"}),
    ]
}

fn dog() -> EditorDocument {
    let figure = json!({"body_width": 5, "parts": [
        {"name": "head", "length": 2}, {"name": "leg", "length": 2, "pair": true},
        {"name": "hips", "length": 3}, {"name": "tail", "from": "hips", "length": 3},
        {"name": "hind leg", "from": "hips", "length": 2, "pair": true}
    ]});
    compute::design_from_tree(&sheet(), &serde_json::from_value(figure).unwrap(), || true)
        .unwrap()
        .0
}

/// GARANTIZA que las escamas salen de dobleces cualesquiera: oblicuos, cruzados, de pasos y fondos
/// distintos. El resultado pliega entero y conserva montes y valles decididos.
#[test]
fn scales_come_from_plain_folds() {
    let mut folds = Vec::new();
    for (k, depth) in [0.09, 0.07, 0.05].into_iter().enumerate() {
        let at = 1.3 - 0.21 * k as f64;
        folds.extend(pleat((at, at), -40.0, depth));
    }
    let (rows, first) = fold(&sheet(), folds).unwrap();
    assert_eq!((first.most_layers, first.steps.len(), rows.len()), (3, 6, 6));
    let mut folds = Vec::new();
    for (k, depth) in [0.04, 0.06].into_iter().enumerate() {
        folds.extend(pleat((0.6 + 0.25 * k as f64, 1.1 - 0.2 * k as f64), 35.0, depth));
    }
    let (scales, second) = fold(&rows, folds).unwrap();
    assert_eq!(second.most_layers, 9);
    let checked = compute::validate(&scales);
    assert!(checked.closes && checked.problems.is_empty(), "{:?}", checked.problems);
}

/// GARANTIZA que se puede dar textura a la espalda de una figura diseñada, y que sus aletas siguen
/// teniendo nombre.
#[test]
fn a_designed_figure_can_be_textured() {
    let dog = dog();
    let mut folds = pleat((1.0, 1.03), 0.0, 0.03);
    folds.extend(pleat((1.0, 0.92), 0.0, 0.02));
    let (made, summary) = fold(&dog, folds).unwrap();
    assert!(summary.most_layers > 50);
    assert_eq!(made.flaps(), dog.flaps());
    assert!(!made.flaps().is_empty());
    let ask: PictureRequest =
        serde_json::from_value(json!({"what": "folded", "flaps": true, "from": "back"})).unwrap();
    let seen = picture(&made, &ask, || true).unwrap().notes;
    assert_eq!(seen.most_layers, Some(summary.most_layers));
    assert_eq!(seen.flaps.unwrap().len(), 6);
}

/// GARANTIZA que se puede elegir la capa que se ve, por delante o por detrás, o una escondida.
#[test]
fn a_loose_layer_is_picked_by_looking_at_it() {
    let (half, _) = fold(
        &sheet(),
        vec![json!({"line": {"type": "bring", "point": {"x": 2, "y": 1},
        "to": {"x": 0, "y": 1}}})],
    )
    .unwrap();
    let corner = |pieces: Value| {
        let bring = json!({"type": "bring", "point": {"x": 0, "y": 2}, "to": {"x": 0.5, "y": 1.5}});
        fold(&half, vec![json!({"line": bring, "pieces": pieces})])
    };
    let at = json!([{"x": 0.1, "y": 1.9}]);
    let (_, front) = corner(json!({ "front_at": at })).unwrap();
    assert_eq!((front.steps[0].pieces, front.steps[0].moved, front.most_layers), (2, 1, 3));
    let (_, both) = corner(json!("all")).unwrap();
    assert_eq!((both.steps[0].moved, both.most_layers), (2, 4));
    // La de detrás también puede ir hacia delante: se mete entre las dos.
    let (_, tucked) = corner(json!({ "back_at": at })).unwrap();
    assert_eq!((tucked.steps[0].moved, tucked.most_layers), (1, 3));
    let hidden = corner(json!({"paper_at": [{"x": 1.0, "y": 0.2}]})).unwrap_err();
    assert!(hidden.message.contains("Hay 2"), "{}", hidden.message);
}

/// GARANTIZA que un doblez imposible no cambia nada y dice cuál es y qué capas chocan: aquí, la
/// esquina de una teja, con la tira vecina atrapada dentro.
#[test]
fn a_trapped_layer_is_reported() {
    let mut folds = pleat((1.0, 1.4), 0.0, 0.1);
    folds.extend(pleat((1.4, 1.0), -90.0, 0.1));
    let (tiles, summary) = fold(&sheet(), folds.clone()).unwrap();
    assert_eq!(summary.most_layers, 9);
    let sink = json!({"line": {"type": "through", "a": {"x": 1.3, "y": 1.34}, "b": {"x": 1.34, "y": 1.3},
        "moves": {"x": 1.3, "y": 1.3}}, "pieces": {"front_at": [{"x": 1.31, "y": 1.31}]}, "direction": "any"});
    let error = fold(&tiles, vec![sink.clone()]).unwrap_err();
    assert_eq!(error.code, ErrorCode::Unsolvable);
    assert!(error.message.starts_with("doblez 1") && error.message.contains("Chocan"), "{error:?}");
    // Y si es uno de varios, cuál.
    folds.push(sink);
    assert!(fold(&sheet(), folds).unwrap_err().message.starts_with("doblez 5"));
}

/// GARANTIZA que doblar y volver a doblar por el mismo sitio deja la hoja lisa.
#[test]
fn a_fold_can_be_folded_back_flat() {
    let folds = vec![
        json!({"line": line((1.2, 1.0), 90.0, -1.0)}),
        json!({"line": line((1.2, 1.0), 90.0, 1.0), "pieces": "last"}),
    ];
    let (made, summary) = fold(&sheet(), folds).unwrap();
    assert_eq!(summary.most_layers, 1);
    assert!(!made.to_crease_pattern().unwrap().creases.iter().any(|c| c.assignment.is_fold()));
}

#[test]
fn what_cannot_be_folded_says_why() {
    let first_last = json!({"line": line((1.0, 1.0), 0.0, 1.0), "pieces": "last"});
    assert_eq!(fold(&sheet(), vec![first_last]).unwrap_err().code, ErrorCode::InvalidInput);
    assert_eq!(fold(&sheet(), Vec::new()).unwrap_err().code, ErrorCode::InvalidInput);
    let miss = json!({"line": line((0.0, 3.0), 0.0, 1.0)});
    assert!(fold(&sheet(), vec![miss]).unwrap_err().message.starts_with("doblez 1"));

    let half = vec![json!({"line": line((1.0, 1.0), 0.0, 1.0)})];
    let stopped =
        fold_figure(&sheet(), &[serde_json::from_value(half[0].clone()).unwrap()], || false);
    assert_eq!(stopped.unwrap_err().code, ErrorCode::Timeout);

    let mut drawn = sheet();
    let id = drawn.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Valley).unwrap().unwrap();
    let open = StrokeInfo { fold: FoldState::Unassigned, ..Default::default() };
    drawn.set_stroke_info(id, open).unwrap();
    assert!(fold(&drawn, half).unwrap_err().message.contains("assign_folds"));
}
