//! Propuestas en el documento (lote 8): pegar y promover referencias, aceptar cada propuesta
//! como UNA mutación con su Ctrl+Z, el conjunto atado a la huella del documento, la regla de oro
//! (calcular sin aceptar no cambia nada) y el reintento ignorando la asignación del archivo.

use editor_core::document::{EditorDocument, ElementId, ElementKind, FoldState, StrokeInfo};
use editor_core::proposals::{
    binding_hash, glued_reference, promote_reference, proposal_input, propose, AcceptError,
    PromoteError,
};
use engine::assignment::role::CreaseRole;
use engine::cp::CreaseAssignment;
use engine::planar::{PlanarError, SegmentAssignment};
use engine::proposals::{Proposal, ProposalParams};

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

/// Historial por instantáneas con la semántica del cliente (`History::push_if_changed`).
struct Historial(Vec<EditorDocument>);

impl Historial {
    fn new(doc: &EditorDocument) -> Self {
        Historial(vec![doc.clone()])
    }
    fn push_if_changed(&mut self, doc: &EditorDocument) -> bool {
        if self.0.last() == Some(doc) {
            return false;
        }
        self.0.push(doc.clone());
        true
    }
    fn undo(&mut self) -> EditorDocument {
        self.0.pop();
        self.0.last().cloned().expect("hay algo que deshacer")
    }
}

fn json(doc: &EditorDocument) -> String {
    serde_json::to_string(doc).expect("serializa")
}

/// Rejilla `n × n` de rectas LARGAS de borde a borde (`Free`); la horizontal `y = fila` va
/// inclinada y dibujada al revés: de `(n, fila + desvio)` a `(0, fila)`.
fn rejilla_larga(n: u32, fila: f64, desvio: f64) -> EditorDocument {
    let mut doc = EditorDocument::new(f64::from(n), n).unwrap();
    let libre = StrokeInfo { role: CreaseRole::Free, fold: FoldState::Assigned, computed: false };
    let nf = f64::from(n);
    for k in 1..n {
        let k = f64::from(k);
        let h = if (k - fila).abs() < 1e-12 {
            ((nf, k + desvio), (0.0, k))
        } else {
            ((0.0, k), (nf, k))
        };
        for (a, b) in [((k, 0.0), (k, nf)), h] {
            let id = doc.add_crease(a, b, SegmentAssignment::Valley).unwrap().unwrap();
            doc.set_stroke_info(id, libre).unwrap();
        }
    }
    doc
}

/// Acepta la ÚNICA propuesta de `doc`, comprueba que es UNA mutación (una entrada de historial)
/// y que un Ctrl+Z devuelve el documento IDÉNTICO. Devuelve el documento aceptado.
fn aceptar_y_deshacer(mut doc: EditorDocument, esperada: fn(&Proposal) -> bool) -> EditorDocument {
    let mut set = propose(&doc, ProposalParams::default()).expect("propone");
    assert_eq!(set.proposals().len(), 1, "{:?}", set.proposals());
    assert!(esperada(&set.proposals()[0]), "{:?}", set.proposals());
    let mut historial = Historial::new(&doc);
    let antes = json(&doc);
    set.accept(&mut doc, 0).expect("se acepta");
    assert!(historial.push_if_changed(&doc));
    assert_eq!(historial.0.len(), 2, "UNA entrada de historial");
    assert!(set.proposals().is_empty(), "la aceptada sale del conjunto");
    doc.to_crease_pattern().expect("lo aceptado planariza");
    let deshecho = historial.undo();
    assert_eq!(json(&deshecho), antes, "un Ctrl+Z: el documento idéntico");
    assert_eq!(deshecho, historial.0[0]);
    doc
}

/// 8.4 — GARANTIZA: completar, promover y ajustar se aceptan cada una como UNA mutación con su
/// Ctrl+Z al documento idéntico; lo añadido queda marcado «calculado» con su rol (`Completion`,
/// `Reference`) y `Unassigned`; el ajuste MUEVE la geometría del autor (no añade nada) y, tras
/// él, el patrón ya no pide propuestas. Lo que exige el ajuste no se acepta sin él.
#[test]
fn aceptar_propuesta_y_ctrl_z_identico() {
    // Completación: el tramo que falta en un plisado.
    let doc = aceptar_y_deshacer(
        plisado(4, &[HUECO]),
        |p| matches!(p, Proposal::Completion { segments, requires_snap: false } if segments.len() == 1),
    );
    let nuevos: Vec<_> = doc.elements().iter().filter(|e| e.info.computed).collect();
    assert_eq!(nuevos.len(), 1);
    let (a, b) = nuevos[0].kind.endpoints();
    assert!((cerca(a, HUECO.0) && cerca(b, HUECO.1)) || (cerca(a, HUECO.1) && cerca(b, HUECO.0)));
    assert!(matches!(nuevos[0].kind, ElementKind::Crease { .. }));
    assert_eq!(
        nuevos[0].info,
        StrokeInfo { role: CreaseRole::Completion, fold: FoldState::Unassigned, computed: true }
    );
    assert!(propose(&doc, ProposalParams::default()).unwrap().proposals().is_empty());

    // Promoción: el gris sobre el hueco (con extremos sueltos) pasa a pliegue, MISMO id.
    let mut con_gris = plisado(4, &[HUECO]);
    let g = gris(&mut con_gris, (1.0012, 2.0005), (1.999, 2.0));
    let n = con_gris.len();
    let doc = aceptar_y_deshacer(con_gris, |p| {
        matches!(p, Proposal::PromoteReference { requires_snap: false, .. })
    });
    assert_eq!(doc.len(), n, "promover no añade elementos: cambia el gris");
    let e = doc.element(g).unwrap();
    assert_eq!(
        e.kind,
        ElementKind::Crease { p1: HUECO.0, p2: HUECO.1, assignment: SegmentAssignment::Valley }
    );
    assert_eq!(
        e.info,
        StrokeInfo { role: CreaseRole::Reference, fold: FoldState::Unassigned, computed: true }
    );

    // Ajuste: la horizontal y = 2 inclinada 0,03 (cruces a ≤ 0,03 celdas de la rejilla), y una
    // línea de construcción (no gris) que sale de su extremo en el borde.
    let mut ruidoso = rejilla_larga(4, 2.0, 0.03);
    let inclinada = ruidoso
        .elements()
        .iter()
        .find(|e| e.kind.endpoints() == ((4.0, 2.03), (0.0, 2.0)))
        .unwrap()
        .id;
    let guia = ruidoso.add_reference((4.0, 2.03), (3.5, 3.5)).unwrap().unwrap();
    let n = ruidoso.len();
    let doc = aceptar_y_deshacer(
        ruidoso,
        |p| matches!(p, Proposal::Snap { kawasaki_before, kawasaki_after, .. } if kawasaki_after < kawasaki_before),
    );
    assert_eq!(doc.len(), n, "el ajuste no añade ni parte trazos: la recta sigue recta");
    assert!(doc.elements().iter().all(|e| !e.info.computed), "mover no es añadir");
    assert_eq!(
        doc.element(inclinada).map(|e| e.kind.endpoints()),
        Some(((4.0, 2.0), (0.0, 2.0))),
        "la MISMA recta (mismo id y sentido), ya en la rejilla"
    );
    assert_eq!(doc.element(guia).unwrap().kind.endpoints(), ((4.0, 2.0), (3.5, 3.5)));
    assert!(propose(&doc, ProposalParams::default()).unwrap().proposals().is_empty());

    // Ajuste + completación que lo exige: sin aceptar antes el ajuste, no se acepta.
    let mut ruidoso = rejilla_larga(5, 3.0, 0.04);
    let quitar = ruidoso
        .elements()
        .iter()
        .find(|e| e.kind.endpoints() == ((1.0, 0.0), (1.0, 5.0)))
        .unwrap()
        .id;
    ruidoso
        .split_crease(
            quitar,
            &[
                ((1.0, 0.0), (1.0, 1.0), SegmentAssignment::Valley),
                ((1.0, 2.0), (1.0, 5.0), SegmentAssignment::Valley),
            ],
        )
        .unwrap();
    let mut set = propose(&ruidoso, ProposalParams::default()).unwrap();
    let i_snap = set.proposals().iter().position(|p| matches!(p, Proposal::Snap { .. })).unwrap();
    let i_comp = set
        .proposals()
        .iter()
        .position(|p| matches!(p, Proposal::Completion { requires_snap: true, .. }))
        .expect("completación sobre la geometría ajustada");
    let antes = ruidoso.clone();
    assert_eq!(set.accept(&mut ruidoso, i_comp), Err(AcceptError::RequiresSnap));
    assert_eq!(ruidoso, antes, "un error no toca nada");
    set.accept(&mut ruidoso, i_snap).expect("ajuste");
    let i_comp =
        set.proposals().iter().position(|p| matches!(p, Proposal::Completion { .. })).unwrap();
    set.accept(&mut ruidoso, i_comp).expect("ya con el ajuste");
    assert!(propose(&ruidoso, ProposalParams::default()).unwrap().proposals().is_empty());
    let _ = binding_hash(&ruidoso);
}

/// 8.5 — GARANTIZA: el conjunto de propuestas está ATADO a la huella del documento. Al aceptar
/// una, las demás se re-atan a la huella nueva y se pueden aceptar; cualquier OTRA edición que
/// cambie lo que se pliega (o las referencias grises, que `validation_hash` no ve) lo descarta
/// entero sin tocar nada; lo que no cambia el patrón (una guía, renombrar una capa) no.
#[test]
fn propuestas_atadas_al_hash() {
    let huecos = [((1.0, 1.0), (1.0, 2.0)), ((3.0, 3.0), (4.0, 3.0))];
    let original = plisado(5, &huecos);

    // Aceptar una re-ata la otra.
    let mut doc = original.clone();
    let mut set = propose(&doc, ProposalParams::default()).unwrap();
    assert_eq!(set.proposals().len(), 2, "{:?}", set.proposals());
    assert_eq!(set.hash(), binding_hash(&doc));
    set.accept(&mut doc, 0).expect("la primera");
    assert_eq!(set.hash(), binding_hash(&doc), "re-atado a la huella nueva");
    assert_eq!(set.proposals().len(), 1);
    set.accept(&mut doc, 0).expect("la segunda sigue valiendo");
    assert!(propose(&doc, ProposalParams::default()).unwrap().proposals().is_empty());

    // Tras aceptar y deshacer, el conjunto (atado a lo aceptado) ya no vale para lo deshecho.
    let mut doc = original.clone();
    let mut set = propose(&doc, ProposalParams::default()).unwrap();
    set.accept(&mut doc, 0).unwrap();
    let mut deshecho = original.clone();
    assert_eq!(set.accept(&mut deshecho, 0), Err(AcceptError::Stale));
    assert_eq!(deshecho, original);

    // Otra edición del patrón: se descarta entero, sin tocar nada.
    let mut doc = original.clone();
    let mut set = propose(&doc, ProposalParams::default()).unwrap();
    doc.add_crease((0.5, 0.0), (0.5, 5.0), SegmentAssignment::Mountain).unwrap();
    let editado = doc.clone();
    assert_eq!(set.accept(&mut doc, 0), Err(AcceptError::Stale));
    assert_eq!(doc, editado);
    assert!(set.proposals().is_empty(), "descartado");
    assert!(!set.refresh(&doc));

    // Mover una referencia gris no cambia `validation_hash`, pero SÍ descarta su promoción.
    let mut doc = plisado(4, &[HUECO]);
    let g = gris(&mut doc, (1.0012, 2.0005), (1.999, 2.0));
    let mut set = propose(&doc, ProposalParams::default()).unwrap();
    assert!(matches!(set.proposals(), [Proposal::PromoteReference { .. }]));
    let huella = doc.validation_hash();
    doc.set_element_endpoints(g, (1.0, 2.0), (1.5, 2.0)).unwrap();
    assert_eq!(doc.validation_hash(), huella);
    assert_eq!(set.accept(&mut doc, 0), Err(AcceptError::Stale));

    // Lo que no cambia el patrón ni las referencias no descarta nada.
    let mut doc = original.clone();
    let mut set = propose(&doc, ProposalParams::default()).unwrap();
    doc.add_guide(editor_core::document::GuideAxis::Vertical, 2.5).unwrap();
    assert!(set.refresh(&doc));
    assert_eq!(set.proposals().len(), 2);
    set.accept(&mut doc, 1).expect("sigue valiendo");
}
