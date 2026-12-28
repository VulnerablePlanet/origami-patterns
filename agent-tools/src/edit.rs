//! Operaciones de edición por lotes.

use editor_core::axioms::{self, Line};
use editor_core::document::{
    DocumentError, EditorDocument, Element, ElementId, ElementKind, FoldState, GridFamilies,
    GridSpec, GuideAxis, Layer,
};
use editor_core::snapping::{snap_point, SnapConfig, SnapKind};
use engine::planar::SegmentAssignment;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::constrain::{self, Rule};
use crate::error::{ErrorCode, ToolError};

/// Operaciones por llamada. Más que cualquier lote razonable; acota lo que ocupa el fotograma.
pub const MAX_OPERATIONS: usize = 2_000;

/// Radio de IMÁN de los puntos que da el agente, en fracción del lado mayor del papel.
///
/// El planarizador exige que los extremos coincidan con `1e-12` relativo y el agente escribe
/// coordenadas con unos pocos decimales: sin imán, un trazo «hasta» un vértice leído de
/// `get_document` quedaría colgando y el patrón no cerraría.
pub const SNAP_RATIO: f64 = 1e-3;

/// Líneas nuevas por copia. Lo mismo que caben en una llamada dibujadas una a una.
const MAX_COPIES: usize = MAX_OPERATIONS;

/// Divisiones de la rejilla. Más finas no se distinguen ni sirven para plegar.
const MAX_GRID: u32 = 512;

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

impl From<Axis> for GuideAxis {
    fn from(axis: Axis) -> GuideAxis {
        match axis {
            Axis::Vertical => GuideAxis::Vertical,
            Axis::Horizontal => GuideAxis::Horizontal,
        }
    }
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
    /// Change the fold assignment of existing creases. A reference line becomes a crease.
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
    /// Copy lines in a row: each copy is moved (dx, dy) from the previous one. A copy that lands
    /// on an existing line is skipped, here and in the other copies.
    Copy {
        ids: Vec<ElementId>,
        dx: f64,
        dy: f64,
        /// How many copies, not counting the original.
        times: usize,
    },
    /// Copy lines around a point, each copy rotated counter-clockwise from the previous one.
    CopyAround {
        ids: Vec<ElementId>,
        center: Pt,
        degrees: f64,
        times: usize,
    },
    /// Copy lines to the other side of an axis.
    CopyMirrored {
        ids: Vec<ElementId>,
        axis: Axis,
        position: f64,
    },
    /// Cut one crease into pieces at points that lie on it. The pieces get new ids.
    Split {
        id: ElementId,
        at: Vec<Pt>,
    },
    /// Keep creases in the drawing but do not fold them. set_kind folds them again.
    Unfold {
        ids: Vec<ElementId>,
    },
    /// Draw a crease across the whole paper from what it does (Huzita-Justin axioms), exactly and
    /// without computing coordinates.
    Construct {
        fold: Construction,
        kind: LineKind,
        /// Which one, when several folds do it. Omit it first: the error lists them.
        solution: Option<usize>,
    },
    /// Swap every mountain and valley of the pattern.
    InvertAll {},
    /// Create a layer and draw in it from now on. Names are unique.
    AddLayer {
        name: String,
    },
    /// Draw new lines in this layer from now on.
    UseLayer {
        layer: String,
    },
    MoveToLayer {
        ids: Vec<ElementId>,
        layer: String,
    },
    RenameLayer {
        layer: String,
        name: String,
    },
    /// Hidden layers cannot be edited, but still fold.
    ShowLayer {
        layer: String,
        visible: bool,
    },
    /// Delete a layer WITH all its lines.
    RemoveLayer {
        layer: String,
    },
    /// Set the divisions of the grid the user's mouse and your points snap to. Moves no lines.
    SetGrid {
        /// Columns across the width. 0 = none.
        vertical: u32,
        /// Rows up the height (default: same as vertical). 0 = none.
        horizontal: Option<u32>,
        /// Diagonals at 45 degrees, along the longer side (default 0).
        #[serde(default)]
        diagonal: u32,
    },
    /// Cut the sheet in two along a line from edge to edge, and throw away the smaller piece with
    /// what is drawn on it. For a slit inside the paper use add_line with kind cut.
    CutPaper {
        from: Pt,
        to: Pt,
    },
    /// Make lines parallel, equal to a length, symmetric... by moving them as little as possible.
    /// Lines that touch stay joined and ends on the paper edge slide along it. The rules stay in
    /// the pattern: after moving lines, call it without rules to apply them again. Fails, changing
    /// nothing, if they cannot all be true.
    Constrain {
        #[serde(default)]
        rules: Vec<Rule>,
        /// Lines that must not move.
        #[serde(default)]
        keep: Vec<ElementId>,
    },
    /// Forget rules by their number in constraints of get_document. Moves nothing.
    RemoveConstraints {
        numbers: Vec<usize>,
    },
    /// Put an alignment guide for the user's mouse: x = position (vertical) or y = position
    /// (horizontal). It is not a line and never folds.
    AddGuide {
        axis: Axis,
        position: f64,
    },
    MoveGuide {
        id: u64,
        position: f64,
    },
    RemoveGuide {
        id: u64,
    },
}

/// A straight line through two points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Ln {
    pub from: Pt,
    pub to: Pt,
}

/// What the fold does.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(inline)]
pub enum Construction {
    /// Passes through both points.
    Through { a: Pt, b: Pt },
    /// Brings point a onto point b.
    PointToPoint { a: Pt, b: Pt },
    /// Brings line a onto line b (bisects their angle).
    LineToLine { a: Ln, b: Ln },
    /// Passes through the point, perpendicular to the line.
    Perpendicular { point: Pt, line: Ln },
    /// Passes through pivot and brings point onto line.
    PointToLine { pivot: Pt, point: Pt, line: Ln },
    /// Brings point a onto line a and point b onto line b.
    TwoPointsToTwoLines { point_a: Pt, line_a: Ln, point_b: Pt, line_b: Ln },
    /// Brings point onto line, perpendicular to the other line.
    PointToLinePerpendicular { point: Pt, line: Ln, perpendicular_to: Ln },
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
            created.push(add(doc, a, b, *kind)?);
        }
        EditOp::SetKind { ids, kind } => {
            require_editable(doc, ids)?;
            for id in ids {
                let element = doc.element(*id).copied().ok_or_else(|| missing(*id))?;
                if let ElementKind::Reference { p1, p2 } = element.kind {
                    // Se imanta a lo DEMÁS: con ella delante, sus extremos se quedarían donde están.
                    let mut rest = doc.clone();
                    rest.delete_elements(&[*id]);
                    let place = |(x, y)| snap(&rest, Pt { x, y });
                    let (a, b) = (place(p1)?, place(p2)?);
                    doc.fold_reference(*id, a, b, kind.assignment()).map_err(document_error)?;
                    continue;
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
            transform(doc, ids, image, |d| d.mirror_elements(ids, (*axis).into(), *position))?
        }
        EditOp::Delete { ids } => {
            require_editable(doc, ids)?;
            doc.delete_elements(ids);
        }
        EditOp::Copy { ids, dx, dy, times } => {
            copies(doc, ids, *times, created, |p, k| (p.0 + dx * k as f64, p.1 + dy * k as f64))?
        }
        EditOp::CopyAround { ids, center, degrees, times } => {
            let c = center.tuple();
            copies(doc, ids, *times, created, |p, k| {
                let (sin, cos) = (degrees * k as f64).to_radians().sin_cos();
                let (x, y) = (p.0 - c.0, p.1 - c.1);
                (c.0 + x * cos - y * sin, c.1 + x * sin + y * cos)
            })?
        }
        EditOp::CopyMirrored { ids, axis, position } => {
            copies(doc, ids, 1, created, |p, _| match axis {
                Axis::Vertical => (2.0 * position - p.0, p.1),
                Axis::Horizontal => (p.0, 2.0 * position - p.1),
            })?
        }
        EditOp::Split { id, at } => split(doc, *id, at, created)?,
        EditOp::Unfold { ids } => {
            require_editable(doc, ids)?;
            for id in ids {
                let mut info = doc.element(*id).ok_or_else(|| missing(*id))?.info;
                info.fold = FoldState::Unfolded;
                info.computed = false;
                doc.set_stroke_info(*id, info).map_err(|_| {
                    ToolError::invalid(format!("el elemento {id} no es un pliegue."))
                })?;
            }
        }
        EditOp::Construct { fold, kind, solution } => {
            let (a, b) = construct(doc, fold, *solution)?;
            created.push(add(doc, a, b, *kind)?);
        }
        EditOp::InvertAll {} => {
            if doc.invert_all().map_err(document_error)? == 0 {
                return Err(ToolError::invalid("no hay montes ni valles que invertir."));
            }
        }
        EditOp::AddLayer { name } => {
            let name = new_layer_name(doc, name)?;
            let id = doc.add_layer(name);
            doc.set_active_layer(id).map_err(document_error)?;
        }
        EditOp::UseLayer { layer } => {
            let id = open_layer(doc, layer)?;
            doc.set_active_layer(id).map_err(document_error)?;
        }
        EditOp::MoveToLayer { ids, layer } => {
            require_editable(doc, ids)?;
            let id = open_layer(doc, layer)?;
            doc.move_to_layer(ids, id).map_err(document_error)?;
        }
        EditOp::RenameLayer { layer, name } => {
            let id = unlocked_layer(doc, layer)?.id;
            if layer.trim() != name.trim() {
                let name = new_layer_name(doc, name)?;
                doc.rename_layer(id, name).map_err(document_error)?;
            }
        }
        EditOp::ShowLayer { layer, visible } => {
            let id = unlocked_layer(doc, layer)?.id;
            doc.set_layer_visible(id, *visible).map_err(document_error)?;
        }
        EditOp::RemoveLayer { layer } => {
            let id = unlocked_layer(doc, layer)?.id;
            doc.remove_layer(id).map_err(document_error)?;
        }
        EditOp::SetGrid { vertical, horizontal, diagonal } => {
            let families = GridFamilies {
                vertical: *vertical,
                horizontal: horizontal.unwrap_or(*vertical),
                diag45: *diagonal,
            };
            if [families.vertical, families.horizontal, families.diag45]
                .iter()
                .any(|&n| n > MAX_GRID)
            {
                return Err(ToolError::invalid(format!(
                    "la rejilla admite {MAX_GRID} divisiones como mucho."
                )));
            }
            // Todo a cero, dicho como familias, sería «la de siempre».
            doc.set_grid_spec(if families.is_empty() {
                GridSpec::Off
            } else {
                GridSpec::Explicit(families)
            });
        }
        EditOp::CutPaper { from, to } => cut_paper(doc, *from, *to)?,
        EditOp::Constrain { rules, keep } => constrain::constrain(doc, rules, keep)?,
        EditOp::RemoveConstraints { numbers } => remove_constraints(doc, numbers)?,
        EditOp::AddGuide { axis, position } => {
            on_axis(doc, (*axis).into(), *position)?;
            doc.add_guide((*axis).into(), *position);
        }
        EditOp::MoveGuide { id, position } => {
            let axis = guide_axis(doc, *id)?;
            on_axis(doc, axis, *position)?;
            doc.set_guide_position(*id, *position).map_err(document_error)?;
        }
        EditOp::RemoveGuide { id } => {
            guide_axis(doc, *id)?;
            doc.remove_guide(*id).map_err(document_error)?;
        }
    }
    Ok(())
}

fn guide_axis(doc: &EditorDocument, id: u64) -> Result<GuideAxis, ToolError> {
    let found = doc.guides().iter().find(|g| g.id == id).map(|g| g.axis);
    found.ok_or_else(|| ToolError::new(ErrorCode::NotFound, format!("no existe la guía {id}.")))
}

/// El documento la recortaría al papel sin decirlo.
fn on_axis(doc: &EditorDocument, axis: GuideAxis, position: f64) -> Result<(), ToolError> {
    let (w, h) = doc.paper_extent();
    let most = if axis == GuideAxis::Vertical { w } else { h };
    if (0.0..=most).contains(&position) {
        return Ok(());
    }
    Err(ToolError::invalid(format!("la guía se sale del papel: position va de 0 a {most}.")))
}

fn remove_constraints(doc: &mut EditorDocument, numbers: &[usize]) -> Result<(), ToolError> {
    let count = doc.constraints().len();
    let mut numbers = numbers.to_vec();
    numbers.sort_unstable();
    numbers.dedup();
    if numbers.is_empty() {
        return Err(ToolError::invalid("numbers está vacío."));
    }
    // De la última a la primera: quitar una corre a las de detrás.
    for n in numbers.into_iter().rev() {
        let Some(c) = n.checked_sub(1).and_then(|i| doc.constraints().get(i)) else {
            return Err(ToolError::new(
                ErrorCode::NotFound,
                format!("no existe la restricción {n}; hay {count}."),
            ));
        };
        require_editable(doc, &c.referenced_elements())?;
        doc.remove_constraint(n - 1);
    }
    Ok(())
}

fn find_layer<'a>(doc: &'a EditorDocument, name: &str) -> Result<&'a Layer, ToolError> {
    let mut found = doc.layers().iter().filter(|l| l.name.trim() == name.trim());
    let list = || {
        let names: Vec<_> = doc.layers().iter().map(|l| format!("«{}»", l.name)).collect();
        names.join(", ")
    };
    match (found.next(), found.next()) {
        (Some(one), None) => Ok(one),
        (None, _) => Err(ToolError::new(
            ErrorCode::NotFound,
            format!("no hay ninguna capa «{name}»; hay {}.", list()),
        )),
        _ => Err(ToolError::invalid(format!(
            "hay varias capas «{name}»: pide al usuario que las distinga por el nombre."
        ))),
    }
}

/// Lo que bloqueó el usuario no lo abre, lo cambia ni lo borra un agente.
fn unlocked_layer<'a>(doc: &'a EditorDocument, name: &str) -> Result<&'a Layer, ToolError> {
    let layer = find_layer(doc, name)?;
    if layer.locked {
        return Err(ToolError::new(
            ErrorCode::Locked,
            format!("la capa «{name}» está bloqueada: solo la desbloquea el usuario."),
        ));
    }
    Ok(layer)
}

/// Una en la que se puede dibujar.
fn open_layer(doc: &EditorDocument, name: &str) -> Result<u64, ToolError> {
    let layer = unlocked_layer(doc, name)?;
    if !layer.visible {
        return Err(ToolError::new(
            ErrorCode::Locked,
            format!("la capa «{name}» está oculta: muéstrala antes con show_layer."),
        ));
    }
    Ok(layer.id)
}

fn new_layer_name(doc: &EditorDocument, name: &str) -> Result<String, ToolError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err(ToolError::invalid("el nombre de una capa tiene de 1 a 60 caracteres."));
    }
    if doc.layers().iter().any(|l| l.name.trim() == name) {
        return Err(ToolError::invalid(format!("ya hay una capa «{name}».")));
    }
    Ok(name.to_string())
}

fn cut_paper(doc: &mut EditorDocument, from: Pt, to: Pt) -> Result<(), ToolError> {
    let (a, b) = (snap(doc, from)?, snap(doc, to)?);
    let mut next = doc.clone();
    next.cut_paper(a, b).map_err(|e| ToolError::invalid(format!("{e}.")))?;
    let kept = |e: &Element| next.element(e.id).is_some_and(|n| n.kind == e.kind);
    if let Some(e) = doc.elements().iter().find(|e| !doc.element_editable(e) && !kept(e)) {
        return Err(document_error(DocumentError::LayerLocked(e.layer)));
    }
    *doc = next;
    Ok(())
}

fn add(
    doc: &mut EditorDocument,
    a: (f64, f64),
    b: (f64, f64),
    kind: LineKind,
) -> Result<ElementId, ToolError> {
    let added = match kind {
        LineKind::Reference => doc.add_reference(a, b),
        LineKind::Mountain => doc.add_crease(a, b, SegmentAssignment::Mountain),
        LineKind::Valley => doc.add_crease(a, b, SegmentAssignment::Valley),
        LineKind::Cut => doc.add_crease(a, b, SegmentAssignment::Cut),
    };
    added
        .map_err(document_error)?
        .ok_or_else(|| ToolError::invalid("los dos extremos son el mismo punto."))
}

/// `times` copias de `ids`; `image(p, k)` da el sitio de un punto en la copia `k`, desde 1. Los
/// extremos se imantan como los que se dibujan, para que una copia que toca otra línea cierre.
fn copies(
    doc: &mut EditorDocument,
    ids: &[ElementId],
    times: usize,
    created: &mut Vec<ElementId>,
    image: impl Fn((f64, f64), usize) -> (f64, f64),
) -> Result<(), ToolError> {
    if ids.is_empty() || times == 0 {
        return Err(ToolError::invalid("ids está vacío o times es 0."));
    }
    if ids.len().saturating_mul(times) > MAX_COPIES {
        return Err(ToolError::invalid(format!("como mucho {MAX_COPIES} líneas nuevas a la vez.")));
    }
    let originals: Vec<Element> = ids
        .iter()
        .map(|&id| doc.element(id).copied().ok_or_else(|| missing(id)))
        .collect::<Result<_, _>>()?;
    let near = paper_side(doc) * SNAP_RATIO;
    let same = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).hypot(p.1 - q.1) <= near;
    for k in 1..=times {
        for e in &originals {
            let (a, b) = e.kind.endpoints();
            let place = |p| {
                let (x, y) = image(p, k);
                snap(doc, Pt { x, y }).map_err(|err| ToolError {
                    message: format!(
                        "la copia {k} del elemento {} se saldría: {}",
                        e.id, err.message
                    ),
                    ..err
                })
            };
            let (a, b) = (place(a)?, place(b)?);
            let there = doc.elements().iter().any(|o| {
                let (p, q) = o.kind.endpoints();
                (same(p, a) && same(q, b)) || (same(p, b) && same(q, a))
            });
            if there {
                continue;
            }
            let id = match e.kind {
                ElementKind::Reference { .. } => add(doc, a, b, LineKind::Reference)?,
                ElementKind::Crease { assignment, .. } => {
                    let id = doc.add_crease(a, b, assignment).map_err(document_error)?;
                    let id =
                        id.ok_or_else(|| ToolError::invalid("una copia se queda en un punto."))?;
                    doc.set_stroke_info(id, e.info).map_err(document_error)?;
                    id
                }
            };
            created.push(id);
        }
    }
    Ok(())
}

fn split(
    doc: &mut EditorDocument,
    id: ElementId,
    at: &[Pt],
    created: &mut Vec<ElementId>,
) -> Result<(), ToolError> {
    require_editable(doc, &[id])?;
    let kind = doc.element(id).ok_or_else(|| missing(id))?.kind;
    let ElementKind::Crease { p1, p2, assignment } = kind else {
        return Err(ToolError::invalid(format!("el elemento {id} no es un pliegue.")));
    };
    let (dx, dy) = (p2.0 - p1.0, p2.1 - p1.1);
    let (length, near) = (dx.hypot(dy), paper_side(doc) * SNAP_RATIO);
    let mut cuts = Vec::new();
    for p in at {
        let q = snap(doc, *p)?;
        let along = ((q.0 - p1.0) * dx + (q.1 - p1.1) * dy) / length;
        let aside = ((q.0 - p1.0) * dy - (q.1 - p1.1) * dx).abs() / length;
        if aside > near || along <= near || along >= length - near {
            return Err(ToolError::invalid(format!(
                "({}, {}) no está sobre el elemento {id}, entre sus extremos.",
                p.x, p.y
            )));
        }
        cuts.push((along, q));
    }
    if cuts.is_empty() {
        return Err(ToolError::invalid("at está vacío."));
    }
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    cuts.dedup_by(|a, b| (a.0 - b.0).abs() <= near);
    let stops: Vec<(f64, f64)> =
        std::iter::once(p1).chain(cuts.into_iter().map(|c| c.1)).chain([p2]).collect();
    let pieces: Vec<_> = stops.windows(2).map(|w| (w[0], w[1], assignment)).collect();
    created.extend(doc.split_crease(id, &pieces).map_err(document_error)?);
    Ok(())
}

type Stroke = ((f64, f64), (f64, f64));

/// Los extremos, en el borde del papel, del pliegue que hace lo pedido.
fn construct(
    doc: &EditorDocument,
    fold: &Construction,
    solution: Option<usize>,
) -> Result<Stroke, ToolError> {
    let at = |p: &Pt| snap(doc, *p);
    let line = |l: &Ln| {
        Line::through(at(&l.from)?, at(&l.to)?)
            .ok_or_else(|| ToolError::invalid("una recta necesita dos puntos distintos."))
    };
    let one = |l: Option<Line>| l.into_iter().collect::<Vec<_>>();
    let found = match fold {
        Construction::Through { a, b } => one(axioms::o1(at(a)?, at(b)?)),
        Construction::PointToPoint { a, b } => one(axioms::o2(at(a)?, at(b)?)),
        Construction::LineToLine { a, b } => axioms::o3(line(a)?, line(b)?),
        Construction::Perpendicular { point, line: l } => one(axioms::o4(at(point)?, line(l)?)),
        Construction::PointToLine { pivot, point, line: l } => {
            axioms::o5(at(pivot)?, at(point)?, line(l)?)
        }
        Construction::TwoPointsToTwoLines { point_a, line_a, point_b, line_b } => {
            axioms::o6(at(point_a)?, line(line_a)?, at(point_b)?, line(line_b)?)
        }
        Construction::PointToLinePerpendicular { point, line: l, perpendicular_to } => {
            one(axioms::o7(at(point)?, line(l)?, line(perpendicular_to)?))
        }
    };
    let outline = doc.paper_outline();
    let on_paper: Vec<_> =
        found.into_iter().filter_map(|l| axioms::clip_to_paper(l, &outline)).collect();
    let list = || {
        let show = |(k, (a, b)): (usize, &Stroke)| {
            format!("{k}: ({:.4}, {:.4}) a ({:.4}, {:.4})", a.0, a.1, b.0, b.1)
        };
        on_paper.iter().enumerate().map(show).collect::<Vec<_>>().join("; ")
    };
    match (on_paper.len(), solution) {
        (0, _) => Err(ToolError::invalid("ningún pliegue sobre el papel hace eso.")),
        (1, None) => Ok(on_paper[0]),
        (n, None) => Err(ToolError::invalid(format!(
            "{n} pliegues lo hacen; elige con solution: {}.",
            list()
        ))),
        (n, Some(k)) => on_paper.get(k).copied().ok_or_else(|| {
            ToolError::invalid(format!("solution va de 0 a {}: {}.", n - 1, list()))
        }),
    }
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

pub(crate) fn missing(id: ElementId) -> ToolError {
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

pub(crate) fn document_error(e: DocumentError) -> ToolError {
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

pub(crate) fn paper_side(doc: &EditorDocument) -> f64 {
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
