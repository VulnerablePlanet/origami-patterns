//! Lo que el agente LEE: resumido y paginado. Un patrón de la comunidad pasa de 800 trazos;
//! volcarlo entero en cada llamada llenaría el contexto del agente sin que lo haya pedido.

use editor_core::constraints::{holds, Constraint};
use editor_core::document::{
    EditorDocument, Element, ElementId, ElementKind, FoldState, Guide, GuideAxis, Layer, Paper,
};
use engine::planar::SegmentAssignment;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::compute::RingSpec;
use crate::constrain::Rule;
pub use crate::edit::LineKind;
use crate::edit::{Axis, Pt};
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

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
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
    /// Las divisiones de la rejilla a la que se pega el ratón del usuario; ausente si está apagada.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<GridView>,
    /// Solo si hay más de una o alguna no se puede editar.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<LayerView>,
    /// Las guías del usuario, con la primera página de trazos.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<GuideView>,
    /// Lo que se les ha pedido a las líneas, también con la primera página.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<ConstraintView>,
    /// El árbol del que sale el patrón; solo con la primera página de trazos y si hay uno.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree: Option<TreeView>,
    /// Qué parte de la figura es cada zona del papel, con la misma condición. Vacío si el patrón
    /// no salió de un árbol o si se han movido, añadido o quitado líneas.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flaps: Vec<FlapView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<ElementView>,
    /// Cuántos trazos cumplen el filtro.
    pub matching: usize,
    /// Por dónde seguir; ausente si no queda nada.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct GridView {
    pub vertical: u32,
    pub horizontal: u32,
    #[serde(skip_serializing_if = "no_diagonal")]
    pub diagonal: u32,
}

fn no_diagonal(n: &u32) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LayerView {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    /// Donde van las líneas nuevas.
    pub active: bool,
    pub lines: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct GuideView {
    pub id: u64,
    pub axis: Axis,
    pub position: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ConstraintView {
    /// Con el que se quita.
    pub number: usize,
    #[serde(flatten)]
    pub rule: Rule,
    /// `false`: se ha movido algo y ya no se cumple.
    pub holds: bool,
}

fn guides(doc: &EditorDocument) -> Vec<GuideView> {
    let view = |g: &Guide| {
        let axis = match g.axis {
            GuideAxis::Vertical => Axis::Vertical,
            GuideAxis::Horizontal => Axis::Horizontal,
        };
        GuideView { id: g.id, axis, position: g.position }
    };
    doc.guides().iter().map(view).collect()
}

fn constraints(doc: &EditorDocument) -> Vec<ConstraintView> {
    let view = |(i, c): (usize, &Constraint)| ConstraintView {
        number: i + 1,
        rule: (*c).into(),
        holds: holds(doc, c),
    };
    doc.constraints().iter().enumerate().map(view).collect()
}

/// Una aleta: el papel que acaba siendo una punta de la figura.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FlapView {
    pub name: String,
    /// La articulación de la que sale.
    pub joins: String,
    /// El punto del papel que será el extremo.
    pub tip: Pt,
    pub length: f64,
    /// Su zona; la bisagra es el borde que no es borde del papel.
    pub region: Region,
}

pub fn flap_views(doc: &EditorDocument) -> Vec<FlapView> {
    let (width, height) = doc.paper_extent();
    let side = width.max(height);
    let view = |f: &editor_core::flaps::Flap| {
        let [x, y] = f.tip;
        let corner =
            |d: f64| rounded(((x + d).clamp(0.0, width), (y + d).clamp(0.0, height)), side);
        FlapView {
            name: f.name.clone(),
            joins: f.joins.clone(),
            tip: rounded((x, y), side),
            length: rounded((f.length, 0.0), side).x,
            region: Region { min: corner(-f.length), max: corner(f.length) },
        }
    };
    doc.flaps().iter().map(view).collect()
}

/// Los huesos del árbol dibujado; `body` es el cuerpo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TreeView {
    pub tips: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_width: Option<f64>,
    pub bones: Vec<BoneView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoneView {
    /// La parte en la que acaba. `#7` si no tiene nombre propio.
    pub name: String,
    pub from: String,
    pub length: f64,
    /// Los dobleces que la segmentan; `length` es lo que queda a la vista.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rings: Option<RingSpec>,
    /// Nada sale de ella: es una punta.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tip: bool,
}

pub fn tree_view(doc: &EditorDocument) -> Option<TreeView> {
    let tree = doc.tree();
    let bones = tree.edges().iter().enumerate().map(|(i, e)| {
        // El hueso lleva el nombre de su extremo más lejano al cuerpo.
        let end = tree.bone_child(i).unwrap_or(e.b);
        BoneView {
            name: tree.handle(end),
            from: tree.handle(e.a + e.b - end),
            length: (1e3 * tree.edge_length(i).unwrap_or(0.0)).round() / 1e3,
            rings: e.rings.map(RingSpec::from),
            tip: tree.degree(end) == 1,
        }
    });
    (!tree.is_empty()).then(|| TreeView {
        tips: (0..tree.nodes().len()).filter(|&i| tree.degree(i) == 1).count(),
        body_width: tree.body_width(),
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
pub(crate) fn rounded(p: (f64, f64), side: f64) -> Pt {
    let digits = (6 - side.log10().floor() as i32).clamp(0, 12);
    let k = 10f64.powi(digits);
    // `+ 0.0` convierte `-0` en `0`.
    let r = |v: f64| (v * k).round() / k + 0.0;
    Pt { x: r(p.0), y: r(p.1) }
}

fn layers(doc: &EditorDocument) -> Vec<LayerView> {
    let view = |l: &Layer| LayerView {
        name: l.name.clone(),
        visible: l.visible,
        locked: l.locked,
        active: l.id == doc.active_layer(),
        lines: doc.elements().iter().filter(|e| e.layer == l.id).count(),
    };
    match doc.layers() {
        [only] if only.visible && !only.locked => Vec::new(),
        all => all.iter().map(view).collect(),
    }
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
    let first = wanted && offset == 0;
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
        grid: (!doc.grid_families().is_empty()).then(|| {
            let g = doc.grid_families();
            GridView { vertical: g.vertical, horizontal: g.horizontal, diagonal: g.diag45 }
        }),
        layers: layers(doc),
        guides: if first { guides(doc) } else { Vec::new() },
        constraints: if first { constraints(doc) } else { Vec::new() },
        tree: if first { tree_view(doc) } else { None },
        flaps: if first { flap_views(doc) } else { Vec::new() },
        next_offset: (wanted && end < matching.len()).then_some(end),
        matching: matching.len(),
        elements,
    })
}
