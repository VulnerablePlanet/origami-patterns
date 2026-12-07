//! Propuestas en el documento (lote 8): pegar y promover referencias, aceptar cada propuesta
//! como UNA mutación con su Ctrl+Z, el conjunto atado a la huella del documento, la regla de oro
//! (calcular sin aceptar no cambia nada) y el reintento ignorando la asignación del archivo.

use editor_core::document::{EditorDocument, ElementId, ElementKind, FoldState, StrokeInfo};
use editor_core::proposals::{glued_reference, promote_reference, proposal_input, PromoteError};
use engine::assignment::role::CreaseRole;
use engine::cp::CreaseAssignment;
use engine::planar::{PlanarError, SegmentAssignment};

type P = (f64, f64);

fn cerca(a: P, b: P) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
}

/// Plisado `n × n` (todas las aristas de celda, cada una un trazo `Free`) sin los tramos de
/// `quitar`.
fn plisado(n: u32, quitar: &[(P, P)]) -> EditorDocument {
    let mut doc = EditorDocument::new(f64::from(n), n).unwrap();
    let libre = StrokeInfo { role: CreaseRole::Free, fold: FoldState::Assigned, computed: false };
    for k in 1..n {
        let k = f64::from(k);
        for j in 0..n {
            let (j0, j1) = (f64::from(j), f64::from(j) + 1.0);
            for (a, b) in [((k, j0), (k, j1)), ((j0, k), (j1, k))] {
                if quitar
                    .iter()
                    .any(|&(p, q)| (cerca(p, a) && cerca(q, b)) || (cerca(p, b) && cerca(q, a)))
                {
                    continue;
                }
                let id = doc.add_crease(a, b, SegmentAssignment::Valley).unwrap().unwrap();
                doc.set_stroke_info(id, libre).unwrap();
            }
        }
    }
    doc
}

/// Una referencia gris (rol `Reference`, como la importa la 8.1).
fn gris(doc: &mut EditorDocument, a: P, b: P) -> ElementId {
    let id = doc.add_reference(a, b).unwrap().unwrap();
    doc.set_reference_info(
        id,
        StrokeInfo { role: CreaseRole::Reference, fold: FoldState::Unassigned, computed: false },
    )
    .unwrap();
    id
}

const HUECO: (P, P) = ((1.0, 2.0), (2.0, 2.0));

/// 8.3b — GARANTIZA: los extremos sueltos de una referencia (a menos de
/// `REFERENCE_GLUE_TOLERANCE` del dibujo, como el gris del dragón a ~0,04) se PEGAN al dibujo
/// (al vértice más cercano, o al trazo si no hay vértice) al calcular las propuestas y al
/// promoverla; sin pegar, `planarize` la rechaza como pliegue colgante. Una referencia lejos del
/// dibujo no se puede promover y no entra a las propuestas; el documento no cambia al calcular.
#[test]
fn promover_gris_pega_sus_extremos() {
    let mut doc = plisado(4, &[HUECO]);
    // Extremos a 1,3e-3 y 1e-3 de los vértices (1,2) y (2,2): tolerancia 5e-4 × 4 = 2e-3.
    let r = gris(&mut doc, (1.0012, 2.0005), (1.999, 2.0));
    // Uno a 8e-4 del INTERIOR del tramo (2,2)-(3,2); el otro ya está sobre (2,3)-(3,3).
    let t = gris(&mut doc, (2.5, 2.0008), (2.5, 3.0));
    // Uno suelto de verdad, en medio de una celda.
    let lejos = gris(&mut doc, (0.5, 0.5), (0.5, 0.7));

    // Sin pegar, como pliegue, colgaría.
    let mut crudo = doc.clone();
    crudo.add_crease((1.0012, 2.0005), (1.999, 2.0), SegmentAssignment::Valley).unwrap();
    assert!(matches!(crudo.to_crease_pattern(), Err(PlanarError::DanglingCrease { .. })));

    let pegada = glued_reference(&doc, r).expect("se pega");
    assert!(cerca(pegada.0, HUECO.0) && cerca(pegada.1, HUECO.1), "{pegada:?}");
    let pegada = glued_reference(&doc, t).expect("se pega");
    assert!(cerca(pegada.0, (2.5, 2.0)) && cerca(pegada.1, (2.5, 3.0)), "{pegada:?}");
    assert_eq!(glued_reference(&doc, lejos), None, "lejos del dibujo: no se pega");

    // Las propuestas ven las referencias pegadas (como `Flat` de rol `Reference`); la lejana no.
    let antes = serde_json::to_string(&doc).unwrap();
    let input = proposal_input(&doc).expect("planariza con las referencias pegadas");
    assert_eq!(serde_json::to_string(&doc).unwrap(), antes, "calcular no toca el documento");
    let referencias: Vec<(P, P)> = input
        .cp
        .creases
        .iter()
        .zip(&input.roles)
        .filter(|(_, r)| **r == CreaseRole::Reference)
        .map(|(c, _)| {
            assert_eq!(c.assignment, CreaseAssignment::Flat);
            let (a, b) = (input.cp.vertices[c.v0].position, input.cp.vertices[c.v1].position);
            ((a.x, a.y), (b.x, b.y))
        })
        .collect();
    assert_eq!(referencias.len(), 2, "el gris del hueco y la T: {referencias:?}");
    assert!(referencias.iter().all(|&(a, b)| !cerca(a, (0.5, 0.5)) && !cerca(b, (0.5, 0.5))));

    // Promover: la MISMA referencia pasa a pliegue con sus extremos pegados.
    promote_reference(&mut doc, r).expect("promueve");
    let e = doc.element(r).expect("mismo id");
    assert_eq!(
        e.kind,
        ElementKind::Crease { p1: HUECO.0, p2: HUECO.1, assignment: SegmentAssignment::Valley }
    );
    assert_eq!(
        e.info,
        StrokeInfo { role: CreaseRole::Reference, fold: FoldState::Unassigned, computed: true }
    );
    doc.to_crease_pattern().expect("ya no cuelga");

    // La lejana: error y nada cambia.
    let antes = doc.clone();
    assert_eq!(promote_reference(&mut doc, lejos), Err(PromoteError::TooFarFromDrawing));
    assert_eq!(doc, antes);
    // Promover algo que no es una referencia gris tampoco.
    assert_eq!(promote_reference(&mut doc, r), Err(PromoteError::NotAReference));
}
