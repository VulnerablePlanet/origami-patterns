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
    point_segment_distance, EditorDocument, Element, ElementId, ElementKind, FoldState, Paper,
    StrokeInfo,
};
use crate::grid_inference::{infer_noisy_lattice, NoisyLattice, Seg};
use engine::assignment::role::CreaseRole;
use engine::cp::CreasePattern;
use engine::planar::{PlanarError, SegmentAssignment};
use engine::proposals::{
    CompletionStatus, Lattice, Proposal, ProposalJob, ProposalOutcome, ProposalParams,
    ProposalStatus,
};
use std::collections::BTreeMap;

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
    // Una `Reference` que en el documento ya es un TRAZO está promovida (`assign_plan` la
    // promueve para el cálculo): para las propuestas es lo que el motor hace con una promovida,
    // «pliega o no» con M/V libre, que es el dominio de `Hinge` (11.3). Sin esto se volvía a
    // ofrecer promoverla y no contaba como pliegue.
    let promovida = |id: ElementId| {
        doc.element(id).is_some_and(|e| {
            e.info.role == CreaseRole::Reference && matches!(e.kind, ElementKind::Crease { .. })
        })
    };
    let roles = owners
        .iter()
        .map(|o| match o.and_then(|id| work.element(id)) {
            None => CreaseRole::Border,
            Some(e) if promovida(e.id) => CreaseRole::Hinge,
            Some(e) => e.info.role,
        })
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

/// Por qué no se pudo aceptar una propuesta. En TODOS los casos el documento queda intacto.
#[derive(Debug, Clone, PartialEq)]
pub enum AcceptError {
    /// El documento cambió por otra edición desde que se calcularon: el conjunto se descarta.
    Stale,
    /// No hay propuesta con ese índice.
    NoSuchProposal,
    /// Se calculó sobre la geometría AJUSTADA: hay que aceptar antes el ajuste.
    RequiresSnap,
    /// La referencia no se pudo promover.
    Promote(PromoteError),
    /// Algún trazo que cambia (o la capa activa, para lo añadido) no es editable.
    LayerLocked,
    /// Con lo aceptado, el documento no planariza (no se aplica).
    DoesNotPlanarize(String),
}

/// Lo que hizo [`ProposalSet::accept`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accepted {
    /// Ajuste: cuántos trazos movió.
    Snap { moved: usize },
    /// Referencias promovidas (sus mismos ID).
    Promoted { elements: Vec<ElementId> },
    /// Trazos añadidos.
    Completed { elements: Vec<ElementId> },
}

/// Un conjunto de propuestas ATADO a la huella ([`binding_hash`]) del documento del que salió.
/// Aceptar una la aplica (UNA mutación) y RE-ATA las demás a la huella nueva; cualquier otra
/// edición del documento lo deja obsoleto y se descarta entero (no se aplica nada calculado para
/// otro dibujo).
#[derive(Debug, Clone)]
pub struct ProposalSet {
    hash: u64,
    items: Vec<Proposal>,
    completion: CompletionStatus,
    /// Por pliegue de la entrada, su trazo; y las posiciones de sus vértices.
    owners: Vec<Option<ElementId>>,
    creases: Vec<(usize, usize)>,
    vertices: Vec<P>,
    snap_accepted: bool,
}

/// Calcula las propuestas de `doc` de una vez (el cliente, por rebanadas, usa
/// [`proposal_input`] + `ProposalJob` + [`ProposalSet::new`]). No toca el documento.
pub fn propose(doc: &EditorDocument, params: ProposalParams) -> Result<ProposalSet, PlanarError> {
    let input = proposal_input(doc)?;
    let mut job = ProposalJob::new(&input.cp, &input.roles, input.lattice, params)
        .expect("roles y pliegues van en paralelo por construcción");
    loop {
        if let ProposalStatus::Done(outcome) = job.step(u64::MAX) {
            return Ok(ProposalSet::new(&input, outcome));
        }
    }
}

fn on_line(q: P, a: P, b: P, tol: f64) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx.hypot(dy);
    l > 0.0 && ((q.0 - a.0) * dy - (q.1 - a.1) * dx).abs() / l <= tol
}

impl ProposalSet {
    /// El conjunto de lo que propuso el motor sobre `input`.
    pub fn new(input: &ProposalInput, outcome: ProposalOutcome) -> Self {
        ProposalSet {
            hash: input.hash,
            items: outcome.proposals,
            completion: outcome.completion,
            owners: input.owners.clone(),
            creases: input.cp.creases.iter().map(|c| (c.v0, c.v1)).collect(),
            vertices: input.cp.vertices.iter().map(|v| (v.position.x, v.position.y)).collect(),
            snap_accepted: false,
        }
    }

    /// Las propuestas pendientes, en el orden del motor (el ajuste, si lo hay, el primero).
    pub fn proposals(&self) -> &[Proposal] {
        &self.items
    }

    /// Qué pasó con las completaciones al calcular.
    pub fn completion(&self) -> &CompletionStatus {
        &self.completion
    }

    /// La huella a la que está atado.
    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// ¿Sigue valiendo para `doc`? Si no (otra edición lo cambió), se DESCARTA: queda vacío.
    pub fn refresh(&mut self, doc: &EditorDocument) -> bool {
        if binding_hash(doc) != self.hash {
            self.items.clear();
            return false;
        }
        true
    }

    /// Acepta la propuesta `index`: UNA mutación de `doc` (o ninguna, con error). Las demás se
    /// re-atan a la huella nueva.
    pub fn accept(
        &mut self,
        doc: &mut EditorDocument,
        index: usize,
    ) -> Result<Accepted, AcceptError> {
        if !self.refresh(doc) {
            return Err(AcceptError::Stale);
        }
        let proposal = self.items.get(index).ok_or(AcceptError::NoSuchProposal)?.clone();
        let requires = match &proposal {
            Proposal::Snap { .. } => false,
            Proposal::PromoteReference { requires_snap, .. }
            | Proposal::Completion { requires_snap, .. } => *requires_snap,
        };
        if requires && !self.snap_accepted {
            return Err(AcceptError::RequiresSnap);
        }
        let mut work = doc.clone();
        let accepted = match &proposal {
            Proposal::Snap { moves, .. } => {
                let to: BTreeMap<usize, P> = moves.iter().map(|m| (m.vertex, m.to)).collect();
                Accepted::Snap { moved: self.apply_snap(&mut work, &to)? }
            }
            Proposal::PromoteReference { creases, .. } => {
                let mut elements: Vec<ElementId> = Vec::new();
                for &c in creases {
                    if let Some(id) = self.owners.get(c).copied().flatten() {
                        if !elements.contains(&id) {
                            elements.push(id);
                        }
                    }
                }
                for &id in &elements {
                    promote_reference(&mut work, id).map_err(AcceptError::Promote)?;
                }
                Accepted::Promoted { elements }
            }
            Proposal::Completion { segments, .. } => {
                let mut elements = Vec::new();
                for &(a, b) in segments {
                    let id = work
                        .add_crease(a, b, SegmentAssignment::Valley)
                        .map_err(|_| AcceptError::LayerLocked)?
                        .ok_or_else(|| AcceptError::DoesNotPlanarize("tramo degenerado".into()))?;
                    work.set_stroke_info(id, computed(CreaseRole::Completion))
                        .map_err(|_| AcceptError::LayerLocked)?;
                    elements.push(id);
                }
                Accepted::Completed { elements }
            }
        };
        work.to_crease_pattern().map_err(|e| AcceptError::DoesNotPlanarize(e.to_string()))?;
        *doc = work;
        self.items.remove(index);
        if matches!(proposal, Proposal::Snap { .. }) {
            self.snap_accepted = true;
        }
        self.hash = binding_hash(doc);
        Ok(accepted)
    }

    /// Mueve los trazos según el ajuste `to` (vértice de la entrada → destino). Un trazo cuyos
    /// puntos (extremos y cruces) siguen alineados tras moverlos solo cambia de extremos; si no,
    /// se parte por sus puntos movidos (misma capa, grupo e `info`). Devuelve cuántos cambiaron.
    fn apply_snap(
        &self,
        work: &mut EditorDocument,
        to: &BTreeMap<usize, P>,
    ) -> Result<usize, AcceptError> {
        let s = scale(work);
        let tol = 1e-9 * s;
        let pos = |v: usize| to.get(&v).copied().unwrap_or(self.vertices[v]);
        // La cadena de vértices de la entrada sobre cada trazo.
        let mut chains: BTreeMap<ElementId, Vec<usize>> = BTreeMap::new();
        for (i, owner) in self.owners.iter().enumerate() {
            if let Some(id) = owner {
                let (a, b) = self.creases[i];
                let chain = chains.entry(*id).or_default();
                for v in [a, b] {
                    if !chain.contains(&v) {
                        chain.push(v);
                    }
                }
            }
        }
        let moved_from: Vec<(P, P)> = to.iter().map(|(&v, &q)| (self.vertices[v], q)).collect();
        let by_position =
            |p: P| moved_from.iter().find(|(f, _)| dist(*f, p) <= tol).map_or(p, |&(_, q)| q);
        let mut moved = 0usize;
        // Los trazos como estaban: `set_paper` y `set_element_endpoints` los recortan al papel.
        let originales: Vec<Element> = work.elements().to_vec();
        // El papel PRIMERO sigue a sus esquinas (con la celda cuadrada, 11.1, se mueven por el
        // ruido de la caja): los extremos ajustados sobre el borde nuevo no se recortan al viejo.
        let contorno = work.paper_outline();
        let movido: Vec<P> = contorno.iter().map(|&p| by_position(p)).collect();
        if movido != contorno {
            work.set_paper(moved_paper(work.paper(), &movido))
                .map_err(AcceptError::DoesNotPlanarize)?;
        }
        for e in originales {
            let id = e.id;
            let (p1, p2) = e.kind.endpoints();
            let Some(chain) = chains.get(&id) else {
                // Sin cadena (cortes, referencias que no entraron): sus extremos siguen a los
                // vértices que se mueven.
                let (q1, q2) = (by_position(p1), by_position(p2));
                if (q1, q2) != (p1, p2) {
                    work.set_element_endpoints(id, q1, q2).map_err(|_| AcceptError::LayerLocked)?;
                    moved += 1;
                }
                continue;
            };
            if !chain.iter().any(|v| to.contains_key(v)) {
                continue;
            }
            let (dx, dy) = (p2.0 - p1.0, p2.1 - p1.1);
            let t = |q: P| (q.0 - p1.0) * dx + (q.1 - p1.1) * dy;
            let mut chain = chain.clone();
            chain.sort_by(|&a, &b| t(self.vertices[a]).total_cmp(&t(self.vertices[b])));
            let pts: Vec<P> = chain.iter().map(|&v| pos(v)).collect();
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            if dist(a, b) <= tol {
                // Un MUÑÓN: sus dos extremos caen en el mismo punto de rejilla (11.1).
                work.remove_element(id).map_err(|_| AcceptError::LayerLocked)?;
                moved += 1;
                continue;
            }
            let recta = pts.iter().all(|&q| on_line(q, a, b, tol));
            match e.kind {
                ElementKind::Crease { assignment, .. } if !recta => {
                    // Se parte por los puntos donde dobla (los alineados se quedan dentro).
                    let mut cortes = vec![a];
                    for w in 1..pts.len() - 1 {
                        if !on_line(pts[w], *cortes.last().unwrap(), pts[w + 1], tol) {
                            cortes.push(pts[w]);
                        }
                    }
                    cortes.push(b);
                    let piezas: Vec<_> =
                        cortes.windows(2).map(|w| (w[0], w[1], assignment)).collect();
                    work.split_crease(id, &piezas).map_err(|_| AcceptError::LayerLocked)?;
                }
                _ => {
                    work.set_element_endpoints(id, a, b).map_err(|_| AcceptError::LayerLocked)?;
                }
            }
            moved += 1;
        }
        Ok(moved)
    }
}

/// El papel con su contorno movido a `outline` (en el orden de `paper.outline()`), conservando
/// la clase de papel si sigue siéndolo (cuadrado, rectángulo anclado en el origen).
fn moved_paper(paper: &Paper, outline: &[P]) -> Paper {
    let (w, h) = outline.iter().fold((0.0f64, 0.0f64), |(w, h), p| (w.max(p.0), h.max(p.1)));
    let rectangulo = outline.len() == 4
        && outline.iter().all(|p| (p.0 == 0.0 || p.0 == w) && (p.1 == 0.0 || p.1 == h));
    match paper {
        Paper::Square { .. } | Paper::Rect { .. } if rectangulo && w == h => {
            Paper::Square { size: w }
        }
        Paper::Square { .. } | Paper::Rect { .. } if rectangulo => {
            Paper::Rect { width: w, height: h }
        }
        _ => Paper::Polygon { outline: outline.to_vec() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::proposals::VertexMove;

    /// 11.1 — GARANTIZA: el papel que sigue al ajuste conserva su clase mientras siga siéndolo
    /// (cuadrado si los lados quedan iguales, rectángulo si no) y solo pasa a polígono si deja de
    /// ser un rectángulo anclado en el origen.
    #[test]
    fn el_papel_movido_conserva_su_clase() {
        let caja = |w: f64, h: f64| vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
        let rect = Paper::Rect { width: 4.0, height: 4.0001 };
        assert_eq!(moved_paper(&rect, &caja(4.00005, 4.00005)), Paper::Square { size: 4.00005 });
        assert_eq!(
            moved_paper(&Paper::Square { size: 4.0 }, &caja(4.1, 2.0)),
            Paper::Rect { width: 4.1, height: 2.0 }
        );
        let torcido = vec![(0.0, 0.0), (4.0, 0.1), (4.0, 4.0), (0.0, 4.0)];
        assert_eq!(
            moved_paper(&Paper::Square { size: 4.0 }, &torcido),
            Paper::Polygon { outline: torcido.clone() }
        );
    }

    /// GARANTIZA el camino que el motor casi nunca da (una recta de la rejilla con pendiente
    /// empinada, a < 0,2 celdas de puntos de la rejilla que no están en ella): si tras el ajuste
    /// los puntos de un trazo ya no están alineados, el trazo se PARTE por donde dobla (misma
    /// capa, grupo e `info`), que es la geometría que el motor comprobó; los trazos que siguen
    /// rectos solo cambian de extremos (o nada).
    #[test]
    fn un_ajuste_que_dobla_un_trazo_lo_parte_por_donde_dobla() {
        let mut doc = EditorDocument::new(4.0, 4).unwrap();
        let info =
            StrokeInfo { role: CreaseRole::Free, fold: FoldState::Assigned, computed: false };
        for x in [1.0, 2.0, 3.0] {
            let id =
                doc.add_crease((x, 0.0), (x, 4.0), SegmentAssignment::Valley).unwrap().unwrap();
            doc.set_stroke_info(id, info).unwrap();
        }
        let h =
            doc.add_crease((0.0, 2.0), (4.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        doc.set_stroke_info(h, info).unwrap();
        let input = proposal_input(&doc).unwrap();
        let at = |x: f64, y: f64| {
            input
                .cp
                .vertices
                .iter()
                .position(|p| (p.position.x - x).abs() < 1e-12 && (p.position.y - y).abs() < 1e-12)
                .unwrap()
        };
        // (2,2) sube 0,25 y (3,2) sube 0,5: (1,2), (2,2.25) y (3,2.5) quedan ALINEADOS (un solo
        // trozo); (0,2) y (4,2) no.
        let snap = Proposal::Snap {
            moves: vec![
                VertexMove { vertex: at(2.0, 2.0), from: (2.0, 2.0), to: (2.0, 2.25) },
                VertexMove { vertex: at(3.0, 2.0), from: (3.0, 2.0), to: (3.0, 2.5) },
            ],
            kawasaki_before: 1,
            kawasaki_after: 0,
        };
        let outcome =
            ProposalOutcome { proposals: vec![snap], completion: CompletionStatus::NotNeeded };
        let mut set = ProposalSet::new(&input, outcome);
        let n = doc.len();
        assert_eq!(set.accept(&mut doc, 0), Ok(Accepted::Snap { moved: 3 }));
        assert!(doc.element(h).is_none(), "la horizontal dobla: se parte");
        let mut trozos: Vec<_> = doc
            .elements()
            .iter()
            .filter(|e| e.kind.endpoints().0 .1 != 0.0)
            .map(|e| match e.kind {
                ElementKind::Crease { p1, p2, assignment } => ((p1, p2), assignment, e.info),
                ElementKind::Reference { .. } => unreachable!("no hay referencias"),
            })
            .collect();
        trozos.sort_by(|a, b| a.0 .0 .0.total_cmp(&b.0 .0 .0));
        assert_eq!(
            trozos,
            vec![
                (((0.0, 2.0), (1.0, 2.0)), SegmentAssignment::Mountain, info),
                (((1.0, 2.0), (3.0, 2.5)), SegmentAssignment::Mountain, info),
                (((3.0, 2.5), (4.0, 2.0)), SegmentAssignment::Mountain, info),
            ]
        );
        assert_eq!(doc.len(), n + 2);
        doc.to_crease_pattern().expect("planariza");
    }
}
