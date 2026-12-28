//! La figura plegada en texto.

use agent_tools::compute;
use agent_tools::figure::{read_figure, FigureQuery, THICK};
use agent_tools::fold::{fold_figure, try_fold, FoldStep};
use agent_tools::ErrorCode;
use editor_core::document::EditorDocument;
use serde_json::{from_value, json, Value};

fn sheet() -> EditorDocument {
    EditorDocument::new(2.0, 8).unwrap()
}

fn read(doc: &EditorDocument, ask: Value) -> agent_tools::figure::FigureView {
    read_figure(doc, &from_value::<FigureQuery>(ask).unwrap(), || true).unwrap()
}

/// GARANTIZA que lo que se lee es la figura: un doblez a y = 1,5 hacia delante deja una franja de dos
/// capas con el dorso a la vista, y por detrás no se ve.
#[test]
fn the_text_says_what_is_on_top() {
    let fold: Vec<FoldStep> = from_value(json!([{"line": {"type": "through",
        "a": {"x": 0, "y": 1.5}, "b": {"x": 2, "y": 1.5}, "moves": {"x": 1, "y": 2}}}]))
    .unwrap();
    let (doc, summary) = fold_figure(&sheet(), &fold, || true).unwrap();
    let front = read(&doc, json!({}));
    assert_eq!((front.figure, front.most_layers), (summary.figure, 2));
    // Probarlo sin aplicarlo dice lo mismo.
    assert_eq!(try_fold(&sheet(), &fold, || true).unwrap(), (summary, front.clone()));
    assert_eq!((front.figure.max.y, front.slices_across), (1.5, "x"));
    let [sheet, flap] = &front.visible[..] else { panic!("{:?}", front.visible) };
    assert_eq!((sheet.back_of_paper, sheet.layers, sheet.percent), (false, 1, 66.7));
    assert_eq!((flap.back_of_paper, flap.layers, flap.percent), (true, 2, 33.3));
    assert_eq!((flap.region.min.y, flap.region.max.y), (1.0, 1.5));
    // El mismo punto, en la figura y en el papel: reflejado en la línea.
    assert!((flap.point.y + flap.paper.y - 3.0).abs() < 1e-6 && flap.point.x == flap.paper.x);
    let back = read(&doc, json!({"from": "back"}));
    assert_eq!(back.visible.len(), 1);
    assert!(back.visible[0].back_of_paper);

    let top = read(&doc, json!({"region": {"min": {"x": 0, "y": 1.1}, "max": {"x": 2, "y": 1.6}}}));
    assert_eq!((top.visible.len(), top.slices[0].least_layers), (1, 2));
    let far = json!({"region": {"min": {"x": 5, "y": 5}, "max": {"x": 6, "y": 6}}});
    let error = read_figure(&doc, &from_value(far).unwrap(), || true).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
}

/// GARANTIZA que una figura diseñada dice dónde está cada punta y su grosor, y que el diseño ya avisa
/// del grosor sin ordenar las capas.
#[test]
fn a_design_tells_its_tips_and_thickness() {
    let figure = json!({"parts": [{"name": "head", "length": 2}, {"name": "tail", "length": 4},
        {"name": "leg", "length": 2, "pair": true}]});
    let (doc, summary) =
        compute::design_from_tree(&sheet(), &from_value(figure).unwrap(), || true).unwrap();
    let seen = read(&doc, json!({}));
    assert_eq!(summary.most_layers, Some(seen.most_layers));
    assert_eq!(summary.warning.is_some(), seen.most_layers >= THICK);
    let names: Vec<_> = seen.tips.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names.len(), 4, "{names:?}");
    let (r, tips) = (seen.figure, &seen.tips);
    assert!(tips.iter().all(|t| t.at.x >= r.min.x - 1e-6 && t.at.x <= r.max.x + 1e-6));
    assert!(seen.slices.iter().all(|s| s.from < s.to && s.most_layers <= seen.most_layers));
    let text = serde_json::to_string(&seen).unwrap();
    assert!(text.len() < 9_000, "{}", text.len());
}

/// GARANTIZA que un cálculo cancelado se nota enseguida.
#[test]
fn it_stops_when_told() {
    let figure = json!({"parts": [{"name": "head", "length": 2}, {"name": "tail", "length": 4},
        {"name": "leg", "length": 2, "pair": true}]});
    let (doc, _) =
        compute::design_from_tree(&sheet(), &from_value(figure).unwrap(), || true).unwrap();
    let error = read_figure(&doc, &FigureQuery::default(), || false).unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
}

/// GARANTIZA que la comparación de anchos dice lo que saldría de verdad al pedir cada uno, que no cuenta el
/// que ya se tiene, y que se puede cortar sin perder nada más.
#[test]
fn other_widths_are_what_you_would_get() {
    let crocodile = |width: Value| {
        from_value(json!({"body_width": width, "parts": [{"name": "head", "length": 3},
            {"name": "front leg", "length": 2, "pair": true}, {"name": "hips", "length": 3},
            {"name": "hind leg", "from": "hips", "length": 2, "pair": true},
            {"name": "tail", "from": "hips", "length": 5}]}))
        .unwrap()
    };
    let asked = crocodile(json!(null));
    let (doc, narrow) = compute::design_from_tree(&sheet(), &asked, || true).unwrap();
    let others = compute::compare_widths(&doc, narrow.grid, &asked, || true);
    assert_eq!(
        others.iter().map(|o| o.body_width).collect::<Vec<_>>(),
        [1.0, 2.0, 3.0, 5.0].map(Some)
    );
    let thinnest = others.iter().min_by_key(|o| o.most_layers).unwrap();
    assert!(thinnest.most_layers * 3 < narrow.most_layers.unwrap() * 2, "{others:?}");

    let wide = crocodile(json!(thinnest.body_width));
    let (doc, made) = compute::design_from_tree(&sheet(), &wide, || true).unwrap();
    assert_eq!((made.grid, made.most_layers), (thinnest.grid, Some(thinnest.most_layers)));
    let back = compute::compare_widths(&doc, made.grid, &wide, || true);
    let widths: Vec<_> = back.iter().map(|o| o.body_width).collect();
    assert!(widths.contains(&None) && !widths.contains(&thinnest.body_width), "{widths:?}");
    assert!(back.iter().find(|o| o.body_width.is_none()).unwrap().size_percent >= 100);

    assert!(compute::compare_widths(&doc, made.grid, &wide, || false).is_empty());
}

/// Una figura que no admite un cuerpo ancho no compara nada.
#[test]
fn no_widths_without_a_symmetric_trunk() {
    let odd = json!({"parts": [{"name": "a", "length": 2}, {"name": "b", "length": 3},
        {"name": "c", "length": 5}]});
    let asked = from_value(odd).unwrap();
    let (doc, made) = compute::design_from_tree(&sheet(), &asked, || true).unwrap();
    assert!(compute::compare_widths(&doc, made.grid, &asked, || true).is_empty());
}
