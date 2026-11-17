//! Aplicar al documento una asignacion calculada sobre su patron planarizado
//! (`editor_core::assign_apply`): cada trazo recibe la de sus tramos y, si sus
//! tramos piden cosas distintas, se parte donde cambian.

use editor_core::assign_apply::{apply_assignment, crease_elements};
use editor_core::document::{EditorDocument, ElementKind};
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
