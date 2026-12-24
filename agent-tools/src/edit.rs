//! Operaciones de edición por lotes.

use editor_core::document::{
    DocumentError, EditorDocument, ElementId, ElementKind, FoldState, GuideAxis,
};
use editor_core::snapping::{snap_point, SnapConfig, SnapKind};
use engine::planar::SegmentAssignment;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, ToolError};

/// Operaciones por llamada. Más que cualquier lote razonable; acota lo que ocupa el fotograma.
pub const MAX_OPERATIONS: usize = 2_000;

/// Radio de IMÁN de los puntos que da el agente, en fracción del lado mayor del papel.
///
/// El planarizador exige que los extremos coincidan con `1e-12` relativo y el agente escribe
/// coordenadas con unos pocos decimales: sin imán, un trazo «hasta» un vértice leído de
/// `get_document` quedaría colgando y el patrón no cerraría.
pub const SNAP_RATIO: f64 = 1e-3;

/// A point on the unfolded paper. Origin is the bottom-left corner, y grows upwards.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

impl Pt {
    pub(crate) fn tuple(self) -> (f64, f64) {
        (self.x, self.y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum LineKind {
    Mountain,
    Valley,
    /// Kirigami cut: separates the paper along the line.
    Cut,
    /// Construction line: visible, never folds.
    Reference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum FoldKind {
    Mountain,
    Valley,
    Cut,
}

impl FoldKind {
    fn assignment(self) -> SegmentAssignment {
        match self {
            FoldKind::Mountain => SegmentAssignment::Mountain,
            FoldKind::Valley => SegmentAssignment::Valley,
            FoldKind::Cut => SegmentAssignment::Cut,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Axis {
    /// The vertical line x = position.
    Vertical,
    /// The horizontal line y = position.
    Horizontal,
}

/// One edit. Points snap to nearby existing vertices, crossings, grid nodes, paper edges and lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(inline)]
pub enum EditOp {
    /// Draw a straight line.
    AddLine {
        from: Pt,
        to: Pt,
        kind: LineKind,
    },
    /// Change the fold assignment of existing creases.
    SetKind {
        ids: Vec<ElementId>,
        kind: FoldKind,
    },
    /// Move both endpoints of one line.
    SetEndpoints {
        id: ElementId,
        from: Pt,
        to: Pt,
    },
    Translate {
        ids: Vec<ElementId>,
        dx: f64,
        dy: f64,
    },
    /// Rotate counter-clockwise around a point.
    Rotate {
        ids: Vec<ElementId>,
        center: Pt,
        degrees: f64,
    },
    /// Reflect in place across an axis (does not copy).
    Mirror {
        ids: Vec<ElementId>,
        axis: Axis,
        position: f64,
    },
    Delete {
        ids: Vec<ElementId>,
    },
    /// Swap every mountain and valley of the pattern.
    InvertAll {},
}

/// Aplica el lote a una COPIA: `Ok` con el documento nuevo y los ids creados (en orden), o el
/// primer error con el índice de la operación y el original intacto.
pub fn apply_edits(
    doc: &EditorDocument,
    ops: &[EditOp],
) -> Result<(EditorDocument, Vec<ElementId>), ToolError> {
    if ops.is_empty() {
        return Err(ToolError::invalid("operations está vacío"));
    }
    if ops.len() > MAX_OPERATIONS {
        return Err(ToolError::invalid(format!(
            "{} operaciones en una llamada; el máximo es {MAX_OPERATIONS}",
            ops.len()
        )));
    }
    let mut next = doc.clone();
    let mut created = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        apply_one(&mut next, op, &mut created).map_err(|e| ToolError {
            message: format!("operations[{i}]: {} No se aplicó ninguna operación.", e.message),
            ..e
        })?;
    }
    Ok((next, created))
}

fn apply_one(
    doc: &mut EditorDocument,
    op: &EditOp,
    created: &mut Vec<ElementId>,
) -> Result<(), ToolError> {
    match op {
        EditOp::AddLine { from, to, kind } => {
            let (a, b) = (snap(doc, *from)?, snap(doc, *to)?);
            let added = match kind {
                LineKind::Reference => doc.add_reference(a, b),
                LineKind::Mountain => doc.add_crease(a, b, SegmentAssignment::Mountain),
                LineKind::Valley => doc.add_crease(a, b, SegmentAssignment::Valley),
                LineKind::Cut => doc.add_crease(a, b, SegmentAssignment::Cut),
            };
            let id = added
                .map_err(document_error)?
                .ok_or_else(|| ToolError::invalid("los dos extremos son el mismo punto."))?;
            created.push(id);
        }
        EditOp::SetKind { ids, kind } => {
            require_editable(doc, ids)?;
            for id in ids {
                let element = doc.element(*id).copied().ok_or_else(|| missing(*id))?;
                if matches!(element.kind, ElementKind::Reference { .. }) {
                    return Err(ToolError::invalid(format!(
                        "el elemento {id} es una línea de referencia, no un pliegue: bórralo y \
                         dibuja un pliegue en su lugar."
                    )));
                }
                doc.set_assignment(*id, kind.assignment()).map_err(document_error)?;
                // Pedir monte o valle es DECIDIR: un trazo «sin asignar» o «sin plegar» deja de
                // estarlo, o el patrón seguiría viéndolo como antes.
                let mut info = element.info;
                info.fold = FoldState::Assigned;
                info.computed = false;
                doc.set_stroke_info(*id, info).map_err(document_error)?;
            }
        }
        EditOp::SetEndpoints { id, from, to } => {
            require_editable(doc, &[*id])?;
            let (a, b) = (snap(doc, *from)?, snap(doc, *to)?);
            doc.set_element_endpoints(*id, a, b).map_err(document_error)?;
        }
        EditOp::Translate { ids, dx, dy } => transform(
            doc,
            ids,
            |p| (p.0 + dx, p.1 + dy),
            |d| d.translate_elements(ids, (*dx, *dy)),
        )?,
        EditOp::Rotate { ids, center, degrees } => {
            let (c, (sin, cos)) = (center.tuple(), degrees.to_radians().sin_cos());
            let image = |p: (f64, f64)| {
                let (x, y) = (p.0 - c.0, p.1 - c.1);
                (c.0 + x * cos - y * sin, c.1 + x * sin + y * cos)
            };
            transform(doc, ids, image, |d| d.rotate_elements(ids, c, degrees.to_radians()))?
        }
        EditOp::Mirror { ids, axis, position } => {
            let image = |p: (f64, f64)| match axis {
                Axis::Vertical => (2.0 * position - p.0, p.1),
                Axis::Horizontal => (p.0, 2.0 * position - p.1),
            };
            let axis = match axis {
                Axis::Vertical => GuideAxis::Vertical,
                Axis::Horizontal => GuideAxis::Horizontal,
            };
            transform(doc, ids, image, |d| d.mirror_elements(ids, axis, *position))?
        }
        EditOp::Delete { ids } => {
            require_editable(doc, ids)?;
            doc.delete_elements(ids);
        }
        EditOp::InvertAll {} => {
            if doc.invert_all().map_err(document_error)? == 0 {
                return Err(ToolError::invalid("no hay montes ni valles que invertir."));
            }
        }
    }
    Ok(())
}

/// Una transformación, tras comprobar que NINGÚN extremo sale del papel: el documento lo
/// recortaría al borde y deformaría el trazo sin decirlo.
fn transform(
    doc: &mut EditorDocument,
    ids: &[ElementId],
    image: impl Fn((f64, f64)) -> (f64, f64),
    apply: impl FnOnce(&mut EditorDocument) -> usize,
) -> Result<(), ToolError> {
    require_editable(doc, ids)?;
    for id in ids {
        let (a, b) = doc.element(*id).ok_or_else(|| missing(*id))?.kind.endpoints();
        for p in [image(a), image(b)] {
            inside(doc, p).map_err(|e| ToolError {
                message: format!("el elemento {id} se saldría: {}", e.message),
                ..e
            })?;
        }
    }
    apply(doc);
    Ok(())
}

fn missing(id: ElementId) -> ToolError {
    ToolError::new(ErrorCode::NotFound, format!("no existe el elemento {id}."))
}

fn require_editable(doc: &EditorDocument, ids: &[ElementId]) -> Result<(), ToolError> {
    if ids.is_empty() {
        return Err(ToolError::invalid("ids está vacío."));
    }
    for id in ids {
        let e = doc.element(*id).ok_or_else(|| missing(*id))?;
        if !doc.element_editable(e) {
            return Err(document_error(DocumentError::LayerLocked(e.layer)));
        }
    }
    Ok(())
}

fn document_error(e: DocumentError) -> ToolError {
    match e {
        DocumentError::LayerLocked(layer) => ToolError::new(
            ErrorCode::Locked,
            format!("la capa {layer} está bloqueada u oculta: pide al usuario que la habilite."),
        ),
        DocumentError::NotFound => ToolError::new(ErrorCode::NotFound, "no existe el elemento."),
        DocumentError::LastLayer => ToolError::invalid("es la última capa."),
        DocumentError::InvalidGeometry => {
            ToolError::invalid("geometría inválida (extremos iguales o no finitos).")
        }
    }
}

fn paper_side(doc: &EditorDocument) -> f64 {
    let (w, h) = doc.paper_extent();
    w.max(h)
}

fn inside(doc: &EditorDocument, p: (f64, f64)) -> Result<(), ToolError> {
    let (w, h) = doc.paper_extent();
    let slack = paper_side(doc) * SNAP_RATIO;
    let within = |v: f64, max: f64| v.is_finite() && v >= -slack && v <= max + slack;
    if within(p.0, w) && within(p.1, h) {
        return Ok(());
    }
    Err(ToolError::invalid(format!("({}, {}) está fuera del papel, que mide {w} × {h}.", p.0, p.1)))
}

/// El punto del agente, llevado a la geometría que ya hay si cae a menos de [`SNAP_RATIO`].
/// Orden: vértices y cruces, esquinas, nodos de rejilla, borde del papel y, al final, cualquier
/// punto de una línea (lo concreto manda sobre lo genérico).
fn snap(doc: &EditorDocument, p: Pt) -> Result<(f64, f64), ToolError> {
    let raw = p.tuple();
    inside(doc, raw)?;
    let radius = paper_side(doc) * SNAP_RATIO;
    let near = |q: (f64, f64)| (q.0 - raw.0).hypot(q.1 - raw.1) <= radius;
    let objects = SnapConfig {
        grid: false,
        guides: false,
        angles: false,
        border: false,
        ..SnapConfig::all(radius)
    };
    let hit = snap_point(doc, raw, &objects);
    if hit.kind != SnapKind::Raw {
        return Ok(hit.point);
    }
    if let Some(corner) = doc.paper_outline().into_iter().find(|c| near(*c)) {
        return Ok(corner);
    }
    let node = snap_point(doc, raw, &SnapConfig::grid_only());
    if node.kind == SnapKind::Grid && near(node.point) {
        return Ok(node.point);
    }
    let border =
        SnapConfig { border: true, object_radius: radius, grid: false, ..SnapConfig::grid_only() };
    let hit = snap_point(doc, raw, &border);
    if hit.kind != SnapKind::Raw {
        return Ok(hit.point);
    }
    Ok(snap_point(doc, raw, &SnapConfig { border: false, any_point_on_line: true, ..border }).point)
}
