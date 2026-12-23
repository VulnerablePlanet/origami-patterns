//! Lo que el agente LEE: resumido y paginado. Un patrón de la comunidad pasa de 800 trazos;
//! volcarlo entero en cada llamada llenaría el contexto del agente sin que lo haya pedido.

use editor_core::document::{EditorDocument, Element, ElementId, ElementKind, FoldState, Paper};
use engine::planar::SegmentAssignment;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::edit::{LineKind, Pt};
use crate::error::ToolError;

pub const DEFAULT_LIMIT: usize = 100;
pub const MAX_LIMIT: usize = 500;

/// La huella de TODO el documento (no solo de lo que pliega, como `validation_hash`): cambia con
/// cualquier edición, del agente o del usuario, y vuelve a la de antes al deshacer.
pub fn revision(doc: &EditorDocument) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // Serializar no puede fallar: el documento son números finitos, listas y cadenas.
    serde_json::to_vec(doc).unwrap_or_default().hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Filters and paging for the element list. All filters combine (AND).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct DocumentQuery {
    /// Set to false to get only the summary, without elements.
    pub elements: Option<bool>,
    /// Only these element ids.
    pub ids: Option<Vec<ElementId>>,
    pub kind: Option<LineKind>,
    /// Only lines with an endpoint inside this box.
    pub region: Option<Region>,
    /// First matching element to return (default 0).
    pub offset: Option<usize>,
    /// How many elements to return (default 100, maximum 500).
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Region {
    pub min: Pt,
    pub max: Pt,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentView {
    pub paper: PaperView,
    pub counts: Counts,
    /// El árbol del que sale el patrón; solo con los trazos y si hay uno.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree: Option<TreeView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<ElementView>,
    /// Cuántos trazos cumplen el filtro.
    pub matching: usize,
    /// Por dónde seguir; ausente si no queda nada.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
}

/// Los huesos del árbol dibujado. El nodo 0 es el cuerpo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TreeView {
    pub tips: usize,
    pub bones: Vec<BoneView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoneView {
    pub from: usize,
    pub to: usize,
    pub length: f64,
}

fn tree_view(doc: &EditorDocument) -> Option<TreeView> {
    let tree = doc.tree();
    let bones = tree.edges().iter().enumerate().map(|(i, e)| BoneView {
        from: e.a,
        to: e.b,
        length: (1e3 * tree.edge_length(i).unwrap_or(0.0)).round() / 1e3,
    });
    (!tree.is_empty()).then(|| TreeView {
        tips: (0..tree.nodes().len()).filter(|&i| tree.degree(i) == 1).count(),
        bones: bones.collect(),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PaperView {
    pub width: f64,
    pub height: f64,
    /// Solo si la hoja no es un rectángulo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<Pt>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub mountain: usize,
    pub valley: usize,
    pub cut: usize,
    pub reference: usize,
    /// Pliegues cuyo monte o valle aún es un marcador.
    pub unassigned: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElementView {
    pub id: ElementId,
    pub kind: LineKind,
    pub from: Pt,
    pub to: Pt,
    /// `unassigned` o `unfolded`; ausente en el caso normal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

fn kind_of(e: &Element) -> LineKind {
    match e.kind {
        ElementKind::Reference { .. } => LineKind::Reference,
        ElementKind::Crease { assignment, .. } => match assignment {
            SegmentAssignment::Mountain => LineKind::Mountain,
            SegmentAssignment::Valley => LineKind::Valley,
            SegmentAssignment::Cut => LineKind::Cut,
            // `check_integrity` lo rechaza dentro de un elemento; si llegara, no pliega.
            SegmentAssignment::Unfolded => LineKind::Reference,
        },
    }
}

/// Recorta decimales según el tamaño del papel (unas 6 cifras). Es seguro porque las operaciones
/// IMANTAN los puntos a la geometría existente (`edit::SNAP_RATIO`, mil veces mayor).
fn rounded(p: (f64, f64), side: f64) -> Pt {
    let digits = (6 - side.log10().floor() as i32).clamp(0, 12);
    let k = 10f64.powi(digits);
    // `+ 0.0` convierte `-0` en `0`.
    let r = |v: f64| (v * k).round() / k + 0.0;
    Pt { x: r(p.0), y: r(p.1) }
}

pub fn document_view(
    doc: &EditorDocument,
    query: &DocumentQuery,
) -> Result<DocumentView, ToolError> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT);
    if limit == 0 || limit > MAX_LIMIT {
        return Err(ToolError::invalid(format!("limit debe estar entre 1 y {MAX_LIMIT}")));
    }
    let (width, height) = doc.paper_extent();
    let side = width.max(height);
    let mut counts = Counts::default();
    for e in doc.elements() {
        match kind_of(e) {
            LineKind::Mountain => counts.mountain += 1,
            LineKind::Valley => counts.valley += 1,
            LineKind::Cut => counts.cut += 1,
            LineKind::Reference => counts.reference += 1,
        }
        counts.unassigned += usize::from(e.info.fold == FoldState::Unassigned);
    }
    let in_region = |p: (f64, f64)| {
        query
            .region
            .is_none_or(|r| p.0 >= r.min.x && p.0 <= r.max.x && p.1 >= r.min.y && p.1 <= r.max.y)
    };
    let matching: Vec<&Element> = doc
        .elements()
        .iter()
        .filter(|e| query.ids.as_ref().is_none_or(|ids| ids.contains(&e.id)))
        .filter(|e| query.kind.is_none_or(|k| k == kind_of(e)))
        .filter(|e| {
            let (a, b) = e.kind.endpoints();
            in_region(a) || in_region(b)
        })
        .collect();
    let offset = query.offset.unwrap_or(0);
    let wanted = query.elements.unwrap_or(true);
    let elements: Vec<ElementView> = matching
        .iter()
        .skip(offset)
        .take(if wanted { limit } else { 0 })
        .map(|e| {
            let (a, b) = e.kind.endpoints();
            ElementView {
                id: e.id,
                kind: kind_of(e),
                from: rounded(a, side),
                to: rounded(b, side),
                state: match e.info.fold {
                    FoldState::Assigned => None,
                    FoldState::Unassigned => Some("unassigned"),
                    FoldState::Unfolded => Some("unfolded"),
                },
                locked: !doc.element_editable(e),
            }
        })
        .collect();
    let end = offset.saturating_add(elements.len());
    let outline = matches!(doc.paper(), Paper::Polygon { .. })
        .then(|| doc.paper_outline().into_iter().map(|p| rounded(p, side)).collect());
    Ok(DocumentView {
        paper: PaperView { width, height, outline },
        counts,
        tree: if wanted { tree_view(doc) } else { None },
        next_offset: (wanted && end < matching.len()).then_some(end),
        matching: matching.len(),
        elements,
    })
}
