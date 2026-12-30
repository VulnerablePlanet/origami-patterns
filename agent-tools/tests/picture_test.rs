//! La imagen que mira un modelo: lo que sale en cada píxel y lo que se le cuenta con ella.

use agent_tools::compute::{self, FigureRequest, SketchRequest};
use agent_tools::edit::{apply_edits, EditOp, Pt};
use agent_tools::picture::{picture, Notes, PictureRequest, LONG_SIDE};
use agent_tools::ErrorCode;
use editor_core::document::EditorDocument;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

struct Shot {
    notes: Notes,
    pixels: Pixmap,
}

impl Shot {
    /// Los colores alrededor de un punto del papel.
    fn near(&self, x: f64, y: f64) -> Vec<[u8; 3]> {
        let (a, w, h) = (self.notes.area.unwrap(), self.notes.width, self.notes.height);
        let px = (x - a.min.x) / (a.max.x - a.min.x) * f64::from(w);
        let py = (a.max.y - y) / (a.max.y - a.min.y) * f64::from(h);
        let around = |v: f64| (v as i64 - 3)..=(v as i64 + 3);
        around(py)
            .flat_map(|j| around(px).map(move |i| (i, j)))
            .filter_map(|(i, j)| self.pixels.pixel(i.try_into().ok()?, j.try_into().ok()?))
            .map(|p| [p.red(), p.green(), p.blue()])
            .collect()
    }

    fn has(&self, x: f64, y: f64, color: fn([u8; 3]) -> bool) -> bool {
        self.near(x, y).into_iter().any(color)
    }
}

fn red([r, g, b]: [u8; 3]) -> bool {
    r > 180 && g < 110 && b < 110
}

fn blue([r, g, b]: [u8; 3]) -> bool {
    b > 180 && r < 110 && g < 150
}

fn yellow([r, g, b]: [u8; 3]) -> bool {
    r > 220 && g > 180 && b < 140
}

fn look(doc: &EditorDocument, ask: Value) -> Result<Shot, agent_tools::ToolError> {
    let ask: PictureRequest = serde_json::from_value(ask).unwrap();
    let made = picture(doc, &ask, || true)?;
    Ok(Shot { notes: made.notes, pixels: Pixmap::decode_png(&made.png).unwrap() })
}

/// Una monte vertical a la izquierda y una valle horizontal a la derecha.
fn drawn(width: f64, height: f64) -> (EditorDocument, Vec<u64>) {
    let doc = EditorDocument::with_rect_paper(width, height, 8).unwrap();
    let ops: Vec<EditOp> = serde_json::from_value(json!([
        {"op": "add_line", "from": {"x": 0.5, "y": 0}, "to": {"x": 0.5, "y": height}, "kind": "mountain"},
        {"op": "add_line", "from": {"x": 1, "y": 0.5}, "to": {"x": width, "y": 0.5}, "kind": "valley"},
    ]))
    .unwrap();
    apply_edits(&doc, &ops).unwrap()
}

/// GARANTIZA que cada línea sale en su sitio y con su color, con la «y» hacia arriba, y que
/// `area` sirve para pasar de la imagen al papel también si no es cuadrado.
#[test]
fn cada_linea_sale_en_su_sitio_y_con_su_color() {
    for (w, h) in [(2.0, 2.0), (4.0, 2.0), (2.0, 6.0)] {
        let (doc, _) = drawn(w, h);
        let shot = look(&doc, json!({})).unwrap();
        assert_eq!(shot.notes.width.max(shot.notes.height), LONG_SIDE);
        assert_eq!(
            (shot.pixels.width(), shot.pixels.height()),
            (shot.notes.width, shot.notes.height)
        );
        assert!(shot.has(0.5, 0.75 * h, red), "monte en {w}x{h}");
        assert!(shot.has(1.5, 0.5, blue), "valle en {w}x{h}");
        assert!(!shot.has(1.5, h - 0.5, blue), "la y crece hacia arriba");
        assert!(shot.has(0.0, 0.3 * h, |c| c.iter().all(|&v| v < 60)), "borde del papel");
    }
}

/// GARANTIZA que una región se amplía y que las líneas pedidas se resaltan; y que lo que no
/// existe se dice en vez de callarlo.
#[test]
fn se_amplia_una_zona_y_se_resaltan_lineas() {
    let (doc, ids) = drawn(2.0, 2.0);
    let zone = json!({"min": {"x": 1.2, "y": 0.4}, "max": {"x": 1.4, "y": 0.6}});
    let shot = look(&doc, json!({ "region": zone, "highlight": [ids[1]] })).unwrap();
    let area = shot.notes.area.unwrap();
    assert!(area.min.x < 1.2 && area.max.x > 1.4 && area.max.x - area.min.x < 0.3, "{area:?}");
    assert!(shot.has(1.3, 0.5, blue));
    let wide = look(&doc, json!({ "highlight": [ids[1]] })).unwrap();
    assert!(wide.has(1.5, 0.5, yellow) && !wide.has(0.5, 1.5, yellow));

    let code = |ask: Value| look(&doc, ask).err().map(|e| e.code);
    assert_eq!(code(json!({"highlight": [9999]})), Some(ErrorCode::NotFound));
    let zone =
        |a: f64, b: f64| json!({"region": {"min": {"x": a, "y": a}, "max": {"x": b, "y": b}}});
    for bad in [zone(1.0, 1.0), zone(1.0, 0.5), zone(5.0, 6.0), zone(1.0, 1.000001)] {
        assert_eq!(code(bad), Some(ErrorCode::InvalidInput));
    }
    let tree = json!({"what": "tree"});
    assert!(look(&doc, tree).is_err_and(|e| e.message.contains("árbol")));
    assert_eq!(code(json!({"what": "tree", "problems": true})), Some(ErrorCode::InvalidInput));
}

/// GARANTIZA que cada punto que falla lleva UN número aunque incumpla varias reglas, que lo que
/// no se ve se cuenta, y que un patrón que no cierra no parece uno sin fallos.
#[test]
fn ningun_fallo_se_calla() {
    let sheet = EditorDocument::new(2.0, 8).unwrap();
    // Una cruz de cuatro montes: los ángulos cuadran, los montes no. Y otra torcida: nada cuadra.
    let to = |x: f64, y: f64, a: f64, b: f64| json!({"op": "add_line", "from": {"x": x, "y": y}, "to": {"x": a, "y": b}, "kind": "mountain"});
    let ops: Vec<EditOp> = serde_json::from_value(json!([
        to(0.0, 0.5, 2.0, 0.5),
        to(0.5, 0.0, 0.5, 2.0),
        to(1.5, 0.5, 1.7, 2.0),
    ]))
    .unwrap();
    let doc = apply_edits(&sheet, &ops).unwrap().0;
    let all = look(&doc, json!({ "problems": true })).unwrap().notes.problems.unwrap();
    assert!(all.points.len() == 2 && all.not_shown == 0 && all.general.is_empty(), "{all:?}");
    assert!(all.points.iter().enumerate().all(|(i, p)| p.number == i + 1));
    assert!(all.points.iter().any(|p| p.rules.len() > 1), "{all:?}");

    let corner = json!({"min": {"x": 0.3, "y": 0.3}, "max": {"x": 0.7, "y": 0.7}});
    let some = look(&doc, json!({ "problems": true, "region": corner })).unwrap();
    let seen = some.notes.problems.as_ref().unwrap();
    assert_eq!((seen.points.len(), seen.not_shown), (1, 1));
    assert_eq!(seen.points[0].at, Pt { x: 0.5, y: 0.5 });

    // La valle acaba en mitad del papel: el patrón no cierra y no hay un punto que señalar.
    let open = look(&drawn(2.0, 2.0).0, json!({ "problems": true })).unwrap();
    assert_eq!(open.notes.problems.unwrap().general.len(), 1);

    let clean = look(&sheet, json!({ "problems": true })).unwrap().notes.problems.unwrap();
    assert!(clean.points.is_empty() && clean.general.is_empty());
    assert_eq!(look(&doc, json!({})).unwrap().notes.problems, None);
}

/// GARANTIZA que el árbol y las aletas salen numerados con el nombre de cada parte.
#[test]
fn las_partes_van_numeradas_con_su_nombre() {
    let parts = json!({"parts": [
        {"name": "head", "length": 2},
        {"name": "leg", "length": 2, "pair": true},
        {"name": "tail", "length": 3},
    ]});
    let ask: SketchRequest = serde_json::from_value(parts).unwrap();
    let doc = compute::sketch_figure(&EditorDocument::default(), &ask).unwrap().0;
    let tree = look(&doc, json!({ "what": "tree" })).unwrap();
    let names = |all: &[agent_tools::picture::Label]| -> Vec<String> {
        assert!(all.iter().enumerate().all(|(i, l)| l.number == i + 1));
        let mut names: Vec<_> = all.iter().map(|l| l.name.clone()).collect();
        names.sort();
        names
    };
    let expected = ["body", "head", "leg (left)", "leg (right)", "tail"];
    assert_eq!(names(tree.notes.parts.as_ref().unwrap()), expected);

    let (made, _) = compute::design_from_tree(&doc, &FigureRequest::default(), || true).unwrap();
    let shot = look(&made, json!({ "flaps": true })).unwrap();
    assert_eq!(names(shot.notes.flaps.as_ref().unwrap()), expected[1..]);
    let plain = look(&made, json!({})).unwrap();
    assert_eq!(plain.notes.flaps, None);
    assert_ne!(plain.pixels.data(), shot.pixels.data());
}
