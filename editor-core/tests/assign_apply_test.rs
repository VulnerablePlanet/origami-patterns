//! Aplicar al documento una asignacion calculada sobre su patron planarizado
//! (`editor_core::assign_apply`): cada trazo recibe la de sus tramos y, si sus
//! tramos piden cosas distintas, se parte donde cambian.

use editor_core::assign_apply::{apply_assignment, crease_elements};
use editor_core::document::{EditorDocument, ElementKind, FoldState, StrokeInfo};
use engine::assignment::role::CreaseRole;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::planar::SegmentAssignment;

/// Un «+»: una vertical y una horizontal de borde a borde, las dos monte.
fn plus() -> (EditorDocument, u64, u64) {
    let mut doc = EditorDocument::new(1.0, 4).unwrap();
    let v = doc.add_crease((0.5, 0.0), (0.5, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
    let h = doc.add_crease((0.0, 0.5), (1.0, 0.5), SegmentAssignment::Mountain).unwrap().unwrap();
    (doc, v, h)
}

/// Un trazo de la vertical partida: sus extremos (de abajo arriba) y su asignacion.
type Half = ((f64, f64), (f64, f64), SegmentAssignment);

fn mid(cp: &CreasePattern, i: usize) -> (f64, f64) {
    let c = &cp.creases[i];
    let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
    ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

#[test]
fn cada_tramo_del_patron_cae_en_su_trazo() {
    let (doc, v, h) = plus();
    let cp = doc.to_crease_pattern().unwrap();
    let owners = crease_elements(&doc, &cp);
    assert_eq!(owners.len(), cp.creases.len());
    for (i, c) in cp.creases.iter().enumerate() {
        let (x, y) = mid(&cp, i);
        let expected = if !c.assignment.is_fold() {
            None
        } else if (x - 0.5).abs() < 1e-9 {
            Some(v)
        } else {
            Some(h)
        };
        assert_eq!(owners[i], expected, "tramo {i} en ({x}, {y})");
    }
}

#[test]
fn un_trazo_cuyos_tramos_piden_lo_mismo_cambia_entero_y_uno_mixto_se_parte() {
    let (mut doc, v, h) = plus();
    let cp = doc.to_crease_pattern().unwrap();
    // Vertical: arriba monte, abajo valle. Horizontal: todo valle.
    let assignment: Vec<CreaseAssignment> = (0..cp.creases.len())
        .map(|i| {
            let c = &cp.creases[i];
            if !c.assignment.is_fold() {
                return c.assignment;
            }
            let (x, y) = mid(&cp, i);
            if (x - 0.5).abs() < 1e-9 && y > 0.5 {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            }
        })
        .collect();
    let applied = apply_assignment(&mut doc, &cp, &assignment);
    assert_eq!(applied.split, 1, "la vertical se parte");
    assert_eq!(applied.changed, 2, "las dos cambian: {applied:?}");
    // La horizontal sigue siendo UN trazo, ahora valle.
    let hz = doc.element(h).expect("la horizontal sigue");
    assert!(matches!(hz.kind, ElementKind::Crease { assignment: SegmentAssignment::Valley, .. }));
    // La vertical ya no existe: dos trazos en su capa, uno monte arriba y otro valle abajo.
    assert!(doc.element(v).is_none());
    let mut halves: Vec<Half> = doc
        .elements()
        .iter()
        .filter_map(|e| match e.kind {
            ElementKind::Crease { p1, p2, assignment } if (p1.0 - 0.5).abs() < 1e-12 => {
                let (a, b) = if p1.1 <= p2.1 { (p1, p2) } else { (p2, p1) };
                Some((a, b, assignment))
            }
            _ => None,
        })
        .collect();
    halves.sort_by(|a, b| a.0 .1.total_cmp(&b.0 .1));
    assert_eq!(
        halves,
        vec![
            ((0.5, 0.0), (0.5, 0.5), SegmentAssignment::Valley),
            ((0.5, 0.5), (0.5, 1.0), SegmentAssignment::Mountain)
        ]
    );
    // Y el patron del documento es el pedido.
    let back = doc.to_crease_pattern().unwrap();
    for i in 0..back.creases.len() {
        if !back.creases[i].assignment.is_fold() {
            continue;
        }
        let (x, y) = mid(&back, i);
        let want = if (x - 0.5).abs() < 1e-9 && y > 0.5 {
            CreaseAssignment::Mountain
        } else {
            CreaseAssignment::Valley
        };
        assert_eq!(back.creases[i].assignment, want, "({x}, {y})");
    }
}

#[test]
fn sin_cambios_no_toca_nada_y_una_capa_bloqueada_no_se_toca() {
    let (mut doc, v, _) = plus();
    let cp = doc.to_crease_pattern().unwrap();
    let same: Vec<CreaseAssignment> = cp.creases.iter().map(|c| c.assignment).collect();
    let before = doc.clone();
    let applied = apply_assignment(&mut doc, &cp, &same);
    assert_eq!((applied.changed, applied.split), (0, 0));
    assert_eq!(doc.elements(), before.elements());
    // Bloqueada: ni se cambia ni se parte.
    let layer = doc.element(v).unwrap().layer;
    doc.set_layer_locked(layer, true).unwrap();
    let valleys: Vec<CreaseAssignment> = cp
        .creases
        .iter()
        .map(|c| if c.assignment.is_fold() { CreaseAssignment::Valley } else { c.assignment })
        .collect();
    let applied = apply_assignment(&mut doc, &cp, &valleys);
    assert_eq!((applied.changed, applied.split), (0, 0));
    assert_eq!(applied.locked, 2, "dos trazos que no se pudieron tocar");
    assert_eq!(doc.elements(), before.elements());
}

/// Historial por instantaneas con la semantica del cliente (`History::push_if_changed`): una
/// entrada por gesto que cambia algo; deshacer devuelve la instantanea anterior.
struct Historial(Vec<EditorDocument>);

impl Historial {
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

/// 8.2 — GARANTIZA: lo que el calculo deja `Flat` pasa a «sin plegar» (`Unfolded`) SIN tocar la
/// geometria ni el marcador M/V del trazo; todo lo que el calculo cambia queda `computed`; un
/// trazo `MvReal` cuyo valor no cambia queda intacto (ni marca de calculado); un trazo con
/// tramos plegados y sin plegar se parte; uno que estaba «sin plegar» puede volver a plegarse;
/// y todo es UNA mutacion: una entrada de historial y un Ctrl+Z devuelve el documento IDENTICO.
#[test]
fn apply_assignment_unfolded_un_ctrl_z() {
    let mut doc = EditorDocument::new(1.0, 4).unwrap();
    let add = |doc: &mut EditorDocument, p1, p2, info: StrokeInfo| {
        let id = doc.add_crease(p1, p2, SegmentAssignment::Mountain).unwrap().unwrap();
        doc.set_stroke_info(id, info).unwrap();
        id
    };
    let sin_asignar = |role| StrokeInfo { role, fold: FoldState::Unassigned, computed: false };
    // Bisagra vertical en x = 0,5 (marcador monte): el calculo la deja sin plegar entera.
    let bisagra = add(&mut doc, (0.5, 0.0), (0.5, 1.0), sin_asignar(CreaseRole::Hinge));
    // Monte REAL horizontal en y = 0,5: el calculo le da lo que ya tiene.
    let real = add(&mut doc, (0.0, 0.5), (1.0, 0.5), StrokeInfo::default());
    // Cresta en x = 0,25: el calculo la confirma monte (mismo M/V que el marcador).
    let cresta = add(&mut doc, (0.25, 0.0), (0.25, 1.0), sin_asignar(CreaseRole::Ridge));
    // Bisagra en x = 0,75: abajo sin plegar, arriba valle (se parte).
    let mixta = add(&mut doc, (0.75, 0.0), (0.75, 1.0), sin_asignar(CreaseRole::Hinge));
    // Bisagra «sin plegar» de un calculo anterior en y = 0,25: ahora pliega valle.
    let vuelve = add(
        &mut doc,
        (0.0, 0.25),
        (1.0, 0.25),
        StrokeInfo { role: CreaseRole::Hinge, fold: FoldState::Unfolded, computed: true },
    );

    let cp = doc.to_crease_pattern().unwrap();
    let assignment: Vec<CreaseAssignment> = (0..cp.creases.len())
        .map(|i| {
            let c = &cp.creases[i];
            if c.assignment == CreaseAssignment::Border {
                return c.assignment;
            }
            let (x, y) = mid(&cp, i);
            match () {
                _ if (x - 0.5).abs() < 1e-9 => CreaseAssignment::Flat,
                _ if (y - 0.5).abs() < 1e-9 => CreaseAssignment::Mountain,
                _ if (x - 0.25).abs() < 1e-9 => CreaseAssignment::Mountain,
                _ if (x - 0.75).abs() < 1e-9 && y < 0.5 => CreaseAssignment::Flat,
                _ if (x - 0.75).abs() < 1e-9 => CreaseAssignment::Valley,
                _ if (y - 0.25).abs() < 1e-9 => CreaseAssignment::Valley,
                _ => panic!("tramo inesperado en ({x}, {y})"),
            }
        })
        .collect();

    let mut historial = Historial(vec![doc.clone()]);
    let antes = json(&doc);
    let applied = apply_assignment(&mut doc, &cp, &assignment);
    assert!(historial.push_if_changed(&doc), "aplicar cambia el documento");
    assert_eq!(historial.0.len(), 2, "UNA entrada de historial");
    assert_eq!((applied.changed, applied.split, applied.locked), (4, 1, 0), "{applied:?}");

    let calculado = |role, fold| StrokeInfo { role, fold, computed: true };
    let b = doc.element(bisagra).expect("la bisagra entera sigue");
    assert_eq!(b.info, calculado(CreaseRole::Hinge, FoldState::Unfolded));
    assert_eq!(
        b.kind,
        ElementKind::Crease {
            p1: (0.5, 0.0),
            p2: (0.5, 1.0),
            assignment: SegmentAssignment::Mountain
        },
        "geometria y marcador intactos"
    );
    let r = doc.element(real).expect("el monte real sigue");
    assert_eq!(r.info, StrokeInfo::default(), "MvReal sin cambio: ni marca de calculado");
    assert_eq!(r.kind, historial.0[0].element(real).unwrap().kind);
    let c = doc.element(cresta).expect("la cresta sigue");
    assert_eq!(c.info, calculado(CreaseRole::Ridge, FoldState::Assigned));
    assert!(matches!(c.kind, ElementKind::Crease { assignment: SegmentAssignment::Mountain, .. }));
    assert!(doc.element(mixta).is_none(), "la mixta se parte");
    let mut trozos: Vec<(f64, SegmentAssignment, StrokeInfo)> = doc
        .elements()
        .iter()
        .filter_map(|e| match e.kind {
            ElementKind::Crease { p1, p2, assignment } if (p1.0 - 0.75).abs() < 1e-12 => {
                Some((p1.1.min(p2.1), assignment, e.info))
            }
            _ => None,
        })
        .collect();
    trozos.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(
        trozos,
        vec![
            (0.0, SegmentAssignment::Mountain, calculado(CreaseRole::Hinge, FoldState::Unfolded)),
            (0.5, SegmentAssignment::Valley, calculado(CreaseRole::Hinge, FoldState::Assigned)),
        ]
    );
    let v = doc.element(vuelve).expect("la que vuelve a plegar sigue");
    assert_eq!(v.info, calculado(CreaseRole::Hinge, FoldState::Assigned));
    assert!(matches!(v.kind, ElementKind::Crease { assignment: SegmentAssignment::Valley, .. }));

    // El patron del documento es el pedido: lo «sin plegar» sale `Flat`.
    let back = doc.to_crease_pattern().unwrap();
    for i in 0..back.creases.len() {
        if back.creases[i].assignment == CreaseAssignment::Border {
            continue;
        }
        let (x, y) = mid(&back, i);
        let want = assignment[(0..cp.creases.len())
            .find(|&j| {
                let (a, b) = mid(&cp, j);
                (a - x).abs() < 1e-9 && (b - y).abs() < 1e-9
            })
            .expect("mismo tramo")];
        assert_eq!(back.creases[i].assignment, want, "({x}, {y})");
    }

    // Un Ctrl+Z: el documento IDENTICO al de antes (igualdad completa y bytes del JSON).
    let deshecho = historial.undo();
    assert_eq!(deshecho, historial.0[0]);
    assert_eq!(json(&deshecho), antes);
    // Aplicar otra vez lo mismo no cambia nada (no hay segunda entrada vacia).
    let mut otra = doc.clone();
    let again = apply_assignment(&mut otra, &doc.to_crease_pattern().unwrap(), &{
        let back = doc.to_crease_pattern().unwrap();
        back.creases.iter().map(|c| c.assignment).collect::<Vec<_>>()
    });
    assert_eq!(again.changed, 0, "{again:?}");
    assert_eq!(otra, doc);
}
