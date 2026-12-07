//! Propuestas en el DOCUMENTO (D7 del diseño): lo que el motor (`engine::proposals`) sugiere
//! cuando lo dibujado no tiene solución, y cómo se ACEPTA una a una.
//!
//! Regla de oro: calcular las propuestas NO toca el documento (todo trabaja sobre `&` o sobre
//! copias); solo [`ProposalSet::accept`] lo cambia, y cada aceptación es UNA mutación (se hace
//! sobre una copia y se sustituye entera al final: o todo o nada), así que el historial por
//! instantáneas la deshace con un solo Ctrl+Z. La geometría añadida queda `computed`.
//!
//! - Las referencias GRISES (rol `Reference`) entran al cálculo de propuestas como `Flat` con sus
//!   extremos PEGADOS al dibujo ([`glued_reference`]): el import no cura el gris (no mueve
//!   geometría de lo que no pliega) y `planarize` rechaza un pliegue colgante.
//! - La rejilla con ruido ([`crate::grid_inference::infer_noisy_lattice`]) se traduce a la
//!   `Lattice` del motor.

use crate::assign_apply::crease_elements;
use crate::document::{
    point_segment_distance, EditorDocument, ElementId, ElementKind, FoldState, StrokeInfo,
};
use crate::grid_inference::{infer_noisy_lattice, NoisyLattice, Seg};
use engine::assignment::role::CreaseRole;
use engine::cp::CreasePattern;
use engine::planar::{PlanarError, SegmentAssignment};
use engine::proposals::Lattice;

type P = (f64, f64);

/// Distancia máxima, RELATIVA al lado mayor del papel, a la que se pega un extremo suelto de una
/// referencia al dibujo. Es el MISMO valor que la curación de vértices del import de PDF
/// (`TOLERANCIA_VERTICES` de `formats::pdf_import`, 5e-4, privada allí; `editor-core` no depende
/// de `formats`): lo que el import habría fundido si el gris hubiera entrado al curado. En el
/// dragón (lado ~373) son ~0,19, y sus extremos sueltos quedan a ~0,04.
pub const REFERENCE_GLUE_TOLERANCE: f64 = 5e-4;

fn scale(doc: &EditorDocument) -> f64 {
    let (w, h) = doc.paper_extent();
    w.max(h).max(f64::MIN_POSITIVE)
}

/// El DIBUJO al que se pega una referencia: los trazos (pliegues y cortes) y los lados del papel,
/// como segmentos; y sus vértices (extremos y esquinas).
fn drawing(doc: &EditorDocument) -> (Vec<(P, P)>, Vec<P>) {
    let mut segs: Vec<(P, P)> = doc
        .elements()
        .iter()
        .filter_map(|e| match e.kind {
            ElementKind::Crease { p1, p2, .. } => Some((p1, p2)),
            ElementKind::Reference { .. } => None,
        })
        .collect();
    let outline = doc.paper_outline();
    for i in 0..outline.len() {
        segs.push((outline[i], outline[(i + 1) % outline.len()]));
    }
    let mut verts: Vec<P> = segs.iter().flat_map(|&(a, b)| [a, b]).collect();
    verts.dedup();
    (segs, verts)
}

fn dist(a: P, b: P) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn project(p: P, a: P, b: P) -> P {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    if l2 <= 0.0 {
        return a;
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0);
    (a.0 + t * dx, a.1 + t * dy)
}

/// Dónde queda pegado `p`: el vértice del dibujo más cercano a ≤ la tolerancia; si no hay, `p`
/// mismo si ya está sobre el dibujo; si no, su proyección sobre el trazo más cercano a ≤ la
/// tolerancia. `None`: suelto de verdad.
fn glue_point(p: P, segs: &[(P, P)], verts: &[P], tol: f64, exact: f64) -> Option<P> {
    let nearest = |cands: &mut dyn Iterator<Item = P>| {
        cands.map(|q| (q, dist(p, q))).filter(|&(_, d)| d <= tol).min_by(|a, b| a.1.total_cmp(&b.1))
    };
    if let Some((q, _)) = nearest(&mut verts.iter().copied()) {
        return Some(q);
    }
    if segs.iter().any(|&(a, b)| point_segment_distance(p, a, b) <= exact) {
        return Some(p);
    }
    nearest(&mut segs.iter().map(|&(a, b)| project(p, a, b))).map(|(q, _)| q)
}

/// ¿Es `id` una referencia GRIS (rol `Reference`, la candidata a pliegue)?
fn gray_reference(doc: &EditorDocument, id: ElementId) -> Option<(P, P)> {
    match doc.element(id) {
        Some(e) if e.info.role == CreaseRole::Reference => match e.kind {
            ElementKind::Reference { p1, p2 } => Some((p1, p2)),
            ElementKind::Crease { .. } => None,
        },
        _ => None,
    }
}

/// Los extremos de la referencia gris `id` PEGADOS al dibujo (8.3b), o `None` si no es una
/// referencia gris o algún extremo queda a más de [`REFERENCE_GLUE_TOLERANCE`] del dibujo.
pub fn glued_reference(doc: &EditorDocument, id: ElementId) -> Option<(P, P)> {
    let (p1, p2) = gray_reference(doc, id)?;
    let (segs, verts) = drawing(doc);
    let s = scale(doc);
    let (tol, exact) = (REFERENCE_GLUE_TOLERANCE * s, 1e-9 * s);
    let a = glue_point(p1, &segs, &verts, tol, exact)?;
    let b = glue_point(p2, &segs, &verts, tol, exact)?;
    (a != b).then_some((a, b))
}

/// Por qué no se pudo promover una referencia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromoteError {
    /// No existe o no es una referencia gris (rol `Reference`).
    NotAReference,
    /// Algún extremo queda a más de [`REFERENCE_GLUE_TOLERANCE`] del dibujo: como pliegue
    /// colgaría.
    TooFarFromDrawing,
    /// Su capa no es editable.
    LayerLocked,
}

/// El `info` de lo que entra por una propuesta aceptada: `Unassigned` y `computed`.
fn computed(role: CreaseRole) -> StrokeInfo {
    StrokeInfo { role, fold: FoldState::Unassigned, computed: true }
}

/// Promueve la referencia gris `id` a PLIEGUE en su sitio (mismo ID, capa y grupo): sus extremos
/// se pegan al dibujo, su M/V es solo un marcador (valle) y queda `Reference` / `Unassigned` /
/// `computed`. Error sin tocar nada si no se puede.
pub fn promote_reference(doc: &mut EditorDocument, id: ElementId) -> Result<(), PromoteError> {
    gray_reference(doc, id).ok_or(PromoteError::NotAReference)?;
    let (p1, p2) = glued_reference(doc, id).ok_or(PromoteError::TooFarFromDrawing)?;
    let e = *doc.element(id).ok_or(PromoteError::NotAReference)?;
    if !doc.element_editable(&e) {
        return Err(PromoteError::LayerLocked);
    }
    let kind = ElementKind::Crease { p1, p2, assignment: SegmentAssignment::Valley };
    doc.replace_element(id, kind, computed(CreaseRole::Reference));
    Ok(())
}

/// Huella a la que se ATA un conjunto de propuestas: la de validación (papel y trazos, con su
/// estado de pliegue) más las referencias grises (geometría y rol), que `validation_hash` no ve
/// pero de las que sale la promoción. Cualquier otra edición que la cambie descarta el conjunto.
pub fn binding_hash(doc: &EditorDocument) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    doc.validation_hash().hash(&mut h);
    for e in doc.elements() {
        if let ElementKind::Reference { p1, p2 } = e.kind {
            e.id.hash(&mut h);
            for c in [p1.0, p1.1, p2.0, p2.1] {
                c.to_bits().hash(&mut h);
            }
            format!("{:?}", e.info.role).hash(&mut h);
        }
    }
    h.finish()
}

/// Lo que recibe `engine::proposals::ProposalJob`, sacado del documento sin tocarlo.
#[derive(Debug, Clone)]
pub struct ProposalInput {
    /// Lo dibujado (como `to_crease_pattern`) más las referencias grises pegadas, como `Flat`.
    pub cp: CreasePattern,
    /// Rol de cada pliegue de `cp` (el de su trazo; `Border` para el papel).
    pub roles: Vec<CreaseRole>,
    /// Trazo (o referencia) del documento del que sale cada pliegue de `cp`.
    pub owners: Vec<Option<ElementId>>,
    /// La rejilla con ruido inferida de `cp` (`None`: no hay).
    pub noisy: Option<NoisyLattice>,
    /// Esa rejilla para el motor.
    pub lattice: Option<Lattice>,
    /// [`binding_hash`] del documento del que sale.
    pub hash: u64,
}

/// Copia VIRTUAL del documento con las referencias grises que se pueden pegar convertidas en
/// pliegues «sin plegar» (salen `Flat`) con su rol `Reference`.
fn with_glued_references(doc: &EditorDocument) -> EditorDocument {
    let mut work = doc.clone();
    for e in doc.elements() {
        if let Some((p1, p2)) = glued_reference(doc, e.id) {
            let kind = ElementKind::Crease { p1, p2, assignment: SegmentAssignment::Valley };
            let info = StrokeInfo {
                role: CreaseRole::Reference,
                fold: FoldState::Unfolded,
                computed: false,
            };
            work.replace_element(e.id, kind, info);
        }
    }
    work
}

/// La entrada de las propuestas. Si las referencias pegadas no planarizan con el dibujo (p. ej.
/// una sobre un pliegue), se calcula sin ellas: no se ofrecerá promoverlas, pero el resto sí.
pub fn proposal_input(doc: &EditorDocument) -> Result<ProposalInput, PlanarError> {
    let (work, cp) = {
        let work = with_glued_references(doc);
        match work.to_crease_pattern() {
            Ok(cp) => (work, cp),
            Err(_) => (doc.clone(), doc.to_crease_pattern()?),
        }
    };
    let owners = crease_elements(&work, &cp);
    let roles = owners
        .iter()
        .map(|o| o.and_then(|id| work.element(id)).map_or(CreaseRole::Border, |e| e.info.role))
        .collect();
    let vertices: Vec<P> = cp.vertices.iter().map(|v| (v.position.x, v.position.y)).collect();
    let segments: Vec<Seg> = cp
        .creases
        .iter()
        .map(|c| {
            let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            ((a.x, a.y), (b.x, b.y))
        })
        .collect();
    let extent = doc.paper_extent();
    let noisy = infer_noisy_lattice(extent, &vertices, &segments);
    let lattice = noisy.map(|n| n.lattice(extent));
    Ok(ProposalInput { cp, roles, owners, noisy, lattice, hash: binding_hash(doc) })
}
