//! El papel a medio plegar como imagen: qué cara se ve desde cada sitio y qué se cuenta con ella.

use agent_tools::motion::LastMotion;
use agent_tools::picture::{picture, picture_again, Notes, PictureRequest};
use agent_tools::{ErrorCode, ToolError};
use editor_core::document::EditorDocument;
use editor_core::generators::miura;
use engine::planar::SegmentAssignment::{Mountain, Valley};
use serde_json::{json, Value};
use tiny_skia::Pixmap;

struct Shot {
    notes: Notes,
    pixels: Pixmap,
}

/// Cuánto anverso (crema), dorso (azul) y fondo se ve.
#[derive(Debug, PartialEq)]
struct Seen {
    front: usize,
    back: usize,
    empty: usize,
}

impl Shot {
    fn seen(&self) -> Seen {
        let mut out = Seen { front: 0, back: 0, empty: 0 };
        for p in self.pixels.pixels() {
            match (p.red(), p.green(), p.blue()) {
                (255, 255, 255) => out.empty += 1,
                (r, _, b) if r > b.saturating_add(5) => out.front += 1,
                (r, _, b) if b > r.saturating_add(5) => out.back += 1,
                _ => {}
            }
        }
        out
    }
}

fn look(doc: &EditorDocument, mut ask: Value) -> Result<Shot, ToolError> {
    ask["what"] = json!("motion");
    let ask: PictureRequest = serde_json::from_value(ask).unwrap();
    let made = picture(doc, &ask, || true)?;
    Ok(Shot { notes: made.notes, pixels: Pixmap::decode_png(&made.png).unwrap() })
}

/// Un papel doblado por la mitad, con la línea vertical.
fn book(kind: engine::planar::SegmentAssignment) -> EditorDocument {
    let mut doc = EditorDocument::with_rect_paper(2.0, 2.0, 8).unwrap();
    doc.add_crease((1.0, 0.0), (1.0, 2.0), kind).unwrap();
    doc
}

/// GARANTIZA que se mira desde donde se pide: el papel plano enseña el anverso de frente y el dorso
/// por detrás; y un pliegue en valle cierra hacia el que mira, uno en monte hacia el otro lado.
#[test]
fn cada_lado_enseña_su_cara() {
    let flat = |tilt: f64| {
        look(&book(Valley), json!({"fold": 0, "turn": 0, "tilt": tilt})).unwrap().seen()
    };
    let (above, behind) = (flat(0.0), flat(180.0));
    assert!(above.front > 500_000 && above.back == 0, "{above:?}");
    assert!(behind.back > 500_000 && behind.front == 0, "{behind:?}");

    // Cerrado del todo, por fuera solo se ve un color: el del dorso si es valle.
    let closed =
        |kind| look(&book(kind), json!({"fold": 100, "turn": 0, "tilt": 0})).unwrap().seen();
    let (valley, mountain) = (closed(Valley), closed(Mountain));
    assert!(valley.back > 100_000 && valley.front == 0, "{valley:?}");
    assert!(mountain.front > 100_000 && mountain.back == 0, "{mountain:?}");
}

/// GARANTIZA que un patrón que pliega como placas rígidas se cuenta como tal, que la imagen cambia
/// con el momento y con el ángulo, y que una zona del papel se amplía.
#[test]
fn el_movimiento_se_ve_y_se_mide() {
    let doc = miura(4, 3, 1.0, 1.0, 0.5).unwrap();
    let half = look(&doc, json!({})).unwrap();
    let notes = half.notes.motion.unwrap();
    assert_eq!((notes.fold_percent, notes.crossing_here), (50.0, 0));
    assert!(notes.stretch_percent <= 1.0, "{notes:?}");
    assert!(half.notes.area.is_none(), "un píxel del 3D no es un punto del papel");
    for other in [json!({"fold": 80}), json!({"turn": 120}), json!({"tilt": 85})] {
        assert_ne!(look(&doc, other).unwrap().pixels.data(), half.pixels.data());
    }
    let (w, h) = doc.paper_extent();
    let corner = json!({"min": {"x": 0, "y": 0}, "max": {"x": 0.2 * w, "y": 0.2 * h}});
    let near = look(&doc, json!({ "region": corner })).unwrap();
    assert!(near.seen().empty < half.seen().empty, "la zona llena más la imagen");
}

/// GARANTIZA que lo que no se puede enseñar se dice, y que se puede cortar.
#[test]
fn lo_que_no_se_puede_enseñar_se_dice() {
    let doc = book(Valley);
    let code = |ask: Value| look(&doc, ask).err().map(|e| e.code);
    for bad in [json!({"fold": 101}), json!({"tilt": 200}), json!({"flaps": true})] {
        assert_eq!(code(bad), Some(ErrorCode::InvalidInput));
    }
    // El ángulo es solo del 3D.
    let ask: PictureRequest = serde_json::from_value(json!({"tilt": 10})).unwrap();
    assert!(picture(&doc, &ask, || true).is_err_and(|e| e.code == ErrorCode::InvalidInput));
    // Tres pliegues que se encuentran en un punto: no pliega plano.
    let mut bad = EditorDocument::with_rect_paper(2.0, 2.0, 8).unwrap();
    for end in [(0.0, 1.0), (2.0, 1.0), (1.0, 2.0)] {
        bad.add_crease((1.0, 1.0), end, Mountain).unwrap();
    }
    assert_eq!(look(&bad, json!({})).err().map(|e| e.code), Some(ErrorCode::Unsolvable));
    let ask: PictureRequest = serde_json::from_value(json!({"what": "motion"})).unwrap();
    let cut = picture(&doc, &ask, || false).err().map(|e| e.code);
    assert_eq!(cut, Some(ErrorCode::Timeout));
}

/// GARANTIZA que mirar otro ángulo no repite el cálculo, y que tocar el dibujo sí.
#[test]
fn otro_angulo_no_repite_el_calculo() {
    let (mut doc, last) = (book(Valley), LastMotion::default());
    let look = |doc: &EditorDocument, tilt: f64, going: bool| {
        let ask = serde_json::from_value(json!({"what": "motion", "tilt": tilt})).unwrap();
        picture_again(doc, &ask, &last, || going).map(|p| p.png)
    };
    let first = look(&doc, 20.0, true).unwrap();
    // Sin permiso para calcular nada, solo puede salir de lo guardado.
    assert_ne!(look(&doc, 70.0, false).unwrap(), first);
    assert_eq!(look(&doc, 20.0, false).unwrap(), first);
    doc.add_crease((0.0, 1.0), (1.0, 1.0), Mountain).unwrap();
    assert!(look(&doc, 20.0, false).is_err());
}
