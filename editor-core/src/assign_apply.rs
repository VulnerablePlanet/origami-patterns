//! Aplicar al DOCUMENTO una asignacion monte/valle calculada sobre su patron planarizado.
//!
//! El documento guarda TRAZOS largos y el patron que pliega (`to_crease_pattern`) los parte en
//! cada cruce: un calculo de montes y valles da un valor por TRAMO, y un trazo puede necesitar
//! monte en un tramo y valle en otro (en un patron de Lang, la recta que cruza medio papel). La
//! correspondencia es geometrica (como en el enlace 2D-3D del cliente): un tramo es de un trazo si
//! sus dos extremos caen sobre el. Un trazo cuyos tramos piden lo mismo cambia entero; uno con
//! tramos distintos se PARTE en los puntos donde cambia, en su misma capa y grupo.

use std::collections::BTreeMap;

use crate::document::{EditorDocument, ElementId, ElementKind};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::planar::SegmentAssignment;

/// Lo que hizo [`apply_assignment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AppliedAssignment {
    /// Trazos cuya asignacion cambio (enteros o partidos).
    pub changed: usize,
    /// De esos, los que se partieron en trozos.
    pub split: usize,
    /// Trazos que habria que cambiar pero estan en una capa bloqueada u oculta.
    pub locked: usize,
}

type P = (f64, f64);

/// Tolerancia de «este punto esta sobre el trazo»: relativa al papel (el planarizado calcula los
/// cruces, asi que sus vertices caen sobre los trazos con error de redondeo, no exactos).
fn tolerance(doc: &EditorDocument) -> f64 {
    let (w, h) = doc.paper_extent();
    1e-7 * w.max(h).max(f64::MIN_POSITIVE)
}

/// Parametro de `q` a lo largo de `p1 -> p2` (0 en `p1`, 1 en `p2`) y su distancia a la recta.
fn along(q: P, p1: P, p2: P) -> (f64, f64) {
    let (dx, dy) = (p2.0 - p1.0, p2.1 - p1.1);
    let l2 = dx * dx + dy * dy;
    if l2 <= 0.0 {
        return (0.0, f64::INFINITY);
    }
    let (qx, qy) = (q.0 - p1.0, q.1 - p1.1);
    ((qx * dx + qy * dy) / l2, (qx * dy - qy * dx).abs() / l2.sqrt())
}

/// ¿Esta `q` sobre el segmento `p1 -> p2` (con tolerancia `tol` en longitud)?
fn on_segment(q: P, p1: P, p2: P, tol: f64) -> bool {
    let (t, d) = along(q, p1, p2);
    let len = ((p2.0 - p1.0).powi(2) + (p2.1 - p1.1).powi(2)).sqrt();
    d <= tol && t >= -tol / len && t <= 1.0 + tol / len
}

fn point(cp: &CreasePattern, v: usize) -> P {
    let p = cp.vertices[v].position;
    (p.x, p.y)
}

/// Por cada pliegue de `cp` (el patron de `doc`), el trazo del documento sobre el que cae, si lo
/// hay (`None` para bordes, cortes y lo que no es pliegue). Con trazos solapados, el primero.
pub fn crease_elements(doc: &EditorDocument, cp: &CreasePattern) -> Vec<Option<ElementId>> {
    let tol = tolerance(doc);
    let creases: Vec<(ElementId, P, P)> = doc
        .elements()
        .iter()
        .filter_map(|e| match e.kind {
            ElementKind::Crease { p1, p2, assignment } if assignment != SegmentAssignment::Cut => {
                Some((e.id, p1, p2))
            }
            _ => None,
        })
        .collect();
    cp.creases
        .iter()
        .map(|c| {
            if !c.assignment.is_fold() {
                return None;
            }
            let (a, b) = (point(cp, c.v0), point(cp, c.v1));
            creases
                .iter()
                .find(|(_, p1, p2)| on_segment(a, *p1, *p2, tol) && on_segment(b, *p1, *p2, tol))
                .map(|(id, _, _)| *id)
        })
        .collect()
}

fn segment_assignment(a: CreaseAssignment) -> Option<SegmentAssignment> {
    match a {
        CreaseAssignment::Mountain => Some(SegmentAssignment::Mountain),
        CreaseAssignment::Valley => Some(SegmentAssignment::Valley),
        _ => None,
    }
}

/// Aplica `assignment` (una por pliegue de `cp`, el patron de `doc`) a los trazos del documento.
/// Solo cuentan los valores monte/valle; lo demas (bordes, `Flat`) no toca nada.
pub fn apply_assignment(
    doc: &mut EditorDocument,
    cp: &CreasePattern,
    assignment: &[CreaseAssignment],
) -> AppliedAssignment {
    let owners = crease_elements(doc, cp);
    // Por trazo: sus tramos (parametro del medio, extremos y asignacion pedida).
    let mut by_element: BTreeMap<ElementId, Vec<(f64, f64, f64, SegmentAssignment)>> =
        BTreeMap::new();
    for (i, owner) in owners.iter().enumerate() {
        let (Some(id), Some(want)) =
            (owner, assignment.get(i).copied().and_then(segment_assignment))
        else {
            continue;
        };
        let Some(ElementKind::Crease { p1, p2, .. }) = doc.element(*id).map(|e| e.kind) else {
            continue;
        };
        let c = &cp.creases[i];
        let (ta, _) = along(point(cp, c.v0), p1, p2);
        let (tb, _) = along(point(cp, c.v1), p1, p2);
        by_element.entry(*id).or_default().push(((ta + tb) / 2.0, ta.min(tb), ta.max(tb), want));
    }
    let mut out = AppliedAssignment::default();
    let order: Vec<ElementId> = doc.elements().iter().map(|e| e.id).collect();
    for id in order {
        let Some(mut pieces) = by_element.remove(&id) else { continue };
        let Some(element) = doc.element(id).copied() else { continue };
        let ElementKind::Crease { p1, p2, assignment: current } = element.kind else { continue };
        pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Tramos consecutivos con la misma asignacion forman una carrera; entre dos carreras, el
        // corte va en el extremo comun (el final de una y el principio de la siguiente).
        let mut runs: Vec<(f64, SegmentAssignment)> = Vec::new(); // (t de inicio, asignacion)
        for &(_, lo, _, want) in &pieces {
            match runs.last() {
                Some(&(_, a)) if a == want => {}
                _ => runs.push((if runs.is_empty() { 0.0 } else { lo }, want)),
            }
        }
        if runs.len() == 1 && runs[0].1 == current {
            continue;
        }
        if !doc.element_editable(&element) {
            out.locked += 1;
            continue;
        }
        if runs.len() == 1 {
            if doc.set_assignment(id, runs[0].1).is_ok() {
                out.changed += 1;
            }
            continue;
        }
        let at = |t: f64| (p1.0 + t * (p2.0 - p1.0), p1.1 + t * (p2.1 - p1.1));
        let mut parts = Vec::with_capacity(runs.len());
        for (k, &(t0, a)) in runs.iter().enumerate() {
            let start = if k == 0 { p1 } else { at(t0) };
            let end = match runs.get(k + 1) {
                Some(&(t1, _)) => at(t1),
                None => p2,
            };
            parts.push((start, end, a));
        }
        if doc.split_crease(id, &parts).is_ok() {
            out.changed += 1;
            out.split += 1;
        }
    }
    out
}
