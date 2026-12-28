//! Restricciones pedidas por un agente.
//!
//! El solucionador (`editor_core::constraints`) mueve cada línea por separado: por sí solo despega
//! las que comparten un vértice y saca del borde las que llegan a él. Aquí se le añade lo que en un
//! patrón se da por supuesto —lo unido sigue unido y lo que está en el borde se desliza por él— y
//! después se comprueba sobre el documento que todo se cumple. Si no, no cambia nada.

use editor_core::constraints::{self, Constraint, PointRef, SolverConfig};
use editor_core::document::{EditorDocument, ElementId, EndpointRef, GuideAxis};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::edit::{missing, paper_side, Axis, SNAP_RATIO};
use crate::error::{ErrorCode, ToolError};

type P = (f64, f64);

/// Líneas que se resuelven a la vez: el coste crece con el cubo.
const MAX_LINES: usize = 60;
/// Dos extremos a menos de esto (relativo al papel) son el mismo punto.
const SAME: f64 = 1e-9;
/// Kawasaki se comprueba con 1e-9 rad: hay que llegar más allá que en el gesto de la ventana.
const PRECISE: SolverConfig = SolverConfig { tolerance: 1e-13, max_iters: 100, damping: 1e-3 };

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Side {
    From,
    To,
}

/// One end of a line, as get_document gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct End {
    pub line: ElementId,
    pub end: Side,
}

/// Something that must be true of the lines.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(inline)]
pub enum Rule {
    Parallel {
        a: ElementId,
        b: ElementId,
    },
    Perpendicular {
        a: ElementId,
        b: ElementId,
    },
    /// Angle from line a to line b, counter-clockwise. The direction of the lines does not count:
    /// 60 and 240 are the same.
    Angle {
        a: ElementId,
        b: ElementId,
        degrees: f64,
    },
    Length {
        line: ElementId,
        length: f64,
    },
    /// Two ends at the same point. Ends that already touch stay together without this.
    Join {
        a: End,
        b: End,
    },
    /// Two ends mirrored across the line x = position (vertical) or y = position (horizontal).
    Symmetric {
        a: End,
        b: End,
        axis: Axis,
        position: f64,
    },
}

impl From<End> for PointRef {
    fn from(e: End) -> PointRef {
        let end = match e.end {
            Side::From => EndpointRef::P1,
            Side::To => EndpointRef::P2,
        };
        PointRef::new(e.line, end)
    }
}

impl From<PointRef> for End {
    fn from(p: PointRef) -> End {
        let end = match p.end {
            EndpointRef::P1 => Side::From,
            EndpointRef::P2 => Side::To,
        };
        End { line: p.element, end }
    }
}

impl From<Rule> for Constraint {
    fn from(r: Rule) -> Constraint {
        match r {
            Rule::Parallel { a, b } => Constraint::Parallel { a, b },
            Rule::Perpendicular { a, b } => Constraint::Perpendicular { a, b },
            Rule::Angle { a, b, degrees } => Constraint::Angle { a, b, degrees },
            Rule::Length { line, length } => Constraint::Length { element: line, length },
            Rule::Join { a, b } => Constraint::Coincident { a: a.into(), b: b.into() },
            Rule::Symmetric { a, b, axis, position } => {
                Constraint::Symmetric { a: a.into(), b: b.into(), axis: axis.into(), position }
            }
        }
    }
}

impl From<Constraint> for Rule {
    fn from(c: Constraint) -> Rule {
        match c {
            Constraint::Parallel { a, b } => Rule::Parallel { a, b },
            Constraint::Perpendicular { a, b } => Rule::Perpendicular { a, b },
            Constraint::Angle { a, b, degrees } => Rule::Angle { a, b, degrees },
            Constraint::Length { element, length } => Rule::Length { line: element, length },
            Constraint::Coincident { a, b } => Rule::Join { a: a.into(), b: b.into() },
            Constraint::Symmetric { a, b, axis, position } => {
                let axis = match axis {
                    GuideAxis::Vertical => Axis::Vertical,
                    GuideAxis::Horizontal => Axis::Horizontal,
                };
                Rule::Symmetric { a: a.into(), b: b.into(), axis, position }
            }
        }
    }
}

fn check(doc: &EditorDocument, rule: &Rule) -> Result<Constraint, ToolError> {
    let made = Constraint::from(*rule);
    let lines = made.referenced_elements();
    if let Some(id) = lines.iter().find(|id| doc.element(**id).is_none()) {
        return Err(missing(*id));
    }
    let sensible = match *rule {
        Rule::Parallel { a, b } | Rule::Perpendicular { a, b } => a != b,
        Rule::Angle { a, b, degrees } => a != b && degrees.is_finite() && degrees.abs() <= 360.0,
        Rule::Length { length, .. } => length.is_finite() && length >= paper_side(doc) * SNAP_RATIO,
        // Los dos extremos de una línea no pueden ser el mismo punto.
        Rule::Join { a, b } => a.line != b.line,
        Rule::Symmetric { a, b, position, .. } => a != b && position.is_finite(),
    };
    if !sensible {
        let given = serde_json::to_string(rule).unwrap_or_default();
        return Err(ToolError::invalid(format!("esta restricción no tiene sentido: {given}.")));
    }
    Ok(made)
}

/// Un extremo de una línea que puede moverse.
struct Tip {
    at: PointRef,
    was: P,
    /// Su grupo: los que tienen que acabar en el mismo punto exacto.
    group: usize,
    pinned: bool,
    /// Los lados del papel por los que se desliza: su `x` o su `y` no cambian.
    keeps_x: bool,
    keeps_y: bool,
}

fn position(doc: &EditorDocument, at: PointRef) -> Option<P> {
    let (a, b) = doc.element(at.element)?.kind.endpoints();
    Some(if at.end == EndpointRef::P1 { a } else { b })
}

const ENDS: [EndpointRef; 2] = [EndpointRef::P1, EndpointRef::P2];

/// Dónde está un punto respecto al borde: `(fijo, conserva x, conserva y)`. En una esquina no se
/// mueve, y en un lado inclinado tampoco: deslizarse por él no se le puede pedir al solucionador.
fn on_border(outline: &[P], p: P, near: f64) -> (bool, bool, bool) {
    let same = |q: P| (p.0 - q.0).hypot(p.1 - q.1) <= near;
    if outline.iter().any(|&c| same(c)) {
        return (true, false, false);
    }
    for (i, &a) in outline.iter().enumerate() {
        let b = outline[(i + 1) % outline.len()];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy);
        if length <= near {
            continue;
        }
        let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length;
        let aside = ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / length;
        if aside <= near && (0.0..=length).contains(&along) {
            return match (dx.abs() <= near, dy.abs() <= near) {
                (true, _) => (false, true, false),
                (_, true) => (false, false, true),
                _ => (true, false, false),
            };
        }
    }
    (false, false, false)
}

/// Las restricciones unidas a `seeds` por alguna línea: las demás no se van a mover.
fn linked(all: &[Constraint], seeds: &[Constraint]) -> Vec<Constraint> {
    let mut lines: Vec<ElementId> =
        seeds.iter().flat_map(Constraint::referenced_elements).collect();
    let mut used = vec![false; all.len()];
    loop {
        let mut grew = false;
        for (i, c) in all.iter().enumerate() {
            let ids = c.referenced_elements();
            if !used[i] && ids.iter().any(|id| lines.contains(id)) {
                used[i] = true;
                grew = true;
                lines.extend(ids);
            }
        }
        if !grew {
            return all.iter().zip(used).filter(|(_, u)| *u).map(|(c, _)| *c).collect();
        }
    }
}

/// Añade `rules` y mueve las líneas para que se cumplan, con las que ya había. Sin `rules`, vuelve
/// a aplicar las que hay. Las de `keep` y las de capas bloqueadas no se mueven.
pub(crate) fn constrain(
    doc: &mut EditorDocument,
    rules: &[Rule],
    keep: &[ElementId],
) -> Result<(), ToolError> {
    if let Some(id) = keep.iter().find(|id| doc.element(**id).is_none()) {
        return Err(missing(*id));
    }
    let mut next = doc.clone();
    let mut wanted = Vec::new();
    for rule in rules {
        let made = check(doc, rule)?;
        if next.constraints().contains(&made) {
            let given = serde_json::to_string(rule).unwrap_or_default();
            return Err(ToolError::invalid(format!("esa restricción ya está: {given}.")));
        }
        next.add_constraint(made);
        wanted.push(made);
    }
    let active = if rules.is_empty() {
        next.constraints().to_vec()
    } else {
        linked(next.constraints(), &wanted)
    };
    if active.is_empty() {
        return Err(ToolError::invalid("no hay ninguna restricción: di cuáles en rules."));
    }
    // Lo que tiene que cumplirse al final. Lo que ya estaba incumplido no se le exige a nadie, salvo
    // que se haya pedido justo eso.
    let must: Vec<Constraint> = active
        .iter()
        .filter(|c| rules.is_empty() || wanted.contains(c) || constraints::holds(doc, c))
        .copied()
        .collect();

    let side = paper_side(doc);
    let near = SAME * side;
    let tips = tips(doc, &active, keep, near)?;
    let mut system = active.clone();
    system.extend(implied(&tips));
    let pins: Vec<PointRef> = tips.iter().filter(|t| t.pinned).map(|t| t.at).collect();
    constraints::solve(&mut next, &system, &pins, &PRECISE);
    settle(doc, &mut next, &tips, near);

    let unmet: Vec<String> = must
        .iter()
        .filter(|c| !constraints::holds(&next, c))
        .map(|c| serde_json::to_string(&Rule::from(*c)).unwrap_or_default())
        .collect();
    if !unmet.is_empty() {
        return Err(ToolError::new(
            ErrorCode::Unsolvable,
            format!(
                "no se pueden cumplir a la vez dentro del papel: {}. No se mueven las líneas de \
                 keep, las de capas bloqueadas ni las esquinas.",
                unmet.join(", ")
            ),
        ));
    }
    let tiny = |d: &EditorDocument, id| {
        d.element(id).is_some_and(|e| {
            let (a, b) = e.kind.endpoints();
            (a.0 - b.0).hypot(a.1 - b.1) < side * SNAP_RATIO
        })
    };
    let mut ids = next.elements().iter().map(|e| e.id);
    if let Some(id) = ids.find(|&id| tiny(&next, id) && !tiny(doc, id)) {
        return Err(ToolError::new(
            ErrorCode::Unsolvable,
            format!("para cumplirlo, el elemento {id} se quedaría en un punto."),
        ));
    }
    if doc.to_crease_pattern().is_ok() {
        if let Err(e) = next.to_crease_pattern() {
            return Err(ToolError::new(
                ErrorCode::Unsolvable,
                format!(
                    "el patrón cerraba y dejaría de hacerlo ({e}): alguna línea que acaba en mitad \
                     de otra se quedaría colgando. Muévelas también o pártelas antes con split."
                ),
            ));
        }
    }
    *doc = next;
    Ok(())
}

/// Los extremos de las líneas restringidas, agrupados por el punto que comparten.
fn tips(
    doc: &EditorDocument,
    active: &[Constraint],
    keep: &[ElementId],
    near: f64,
) -> Result<Vec<Tip>, ToolError> {
    let mut lines: Vec<ElementId> =
        active.iter().flat_map(Constraint::referenced_elements).collect();
    lines.sort_unstable();
    lines.dedup();
    if lines.len() > MAX_LINES {
        return Err(ToolError::invalid(format!(
            "son {} líneas unidas por restricciones; como mucho {MAX_LINES} a la vez.",
            lines.len()
        )));
    }
    let same = |p: P, q: P| (p.0 - q.0).hypot(p.1 - q.1) <= near;
    let fixed = |id: ElementId| {
        keep.contains(&id) || doc.element(id).is_some_and(|e| !doc.element_editable(e))
    };
    // Donde llega una línea que no se puede mover, tampoco se mueven las demás.
    let anchors: Vec<P> = doc
        .elements()
        .iter()
        .filter(|e| fixed(e.id))
        .flat_map(|e| <[P; 2]>::from(e.kind.endpoints()))
        .collect();
    let outline = doc.paper_outline();
    let mut tips: Vec<Tip> = Vec::new();
    for at in lines.iter().flat_map(|&id| ENDS.map(|end| PointRef::new(id, end))) {
        let Some(was) = position(doc, at) else { continue };
        let (corner, keeps_x, keeps_y) = on_border(&outline, was, near);
        let pinned = corner || anchors.iter().any(|&p| same(p, was));
        let group = tips.iter().find(|t| same(t.was, was)).map_or(tips.len(), |t| t.group);
        tips.push(Tip { at, was, group, pinned, keeps_x, keeps_y });
    }
    // Los que una restricción junta, también acaban en el mismo punto exacto.
    for c in active {
        if let Constraint::Coincident { a, b } = c {
            let group = |p: &PointRef| tips.iter().find(|t| t.at == *p).map(|t| t.group);
            if let (Some(to), Some(from)) = (group(a), group(b)) {
                tips.iter_mut().filter(|t| t.group == from).for_each(|t| t.group = to);
            }
        }
    }
    Ok(tips)
}

/// Lo que se da por supuesto, dicho al solucionador: seguir unidos y no salirse del borde.
fn implied(tips: &[Tip]) -> Vec<Constraint> {
    let mut out = Vec::new();
    for (i, t) in tips.iter().enumerate() {
        if let Some(first) = tips[..i].iter().find(|f| f.group == t.group) {
            out.push(Constraint::Coincident { a: first.at, b: t.at });
        }
        // Simétrico de sí mismo respecto a su lado: es decir, sobre él.
        let mut stay = |axis, position| {
            out.push(Constraint::Symmetric { a: t.at, b: t.at, axis, position });
        };
        if t.keeps_x && !t.pinned {
            stay(GuideAxis::Vertical, t.was.0);
        }
        if t.keeps_y && !t.pinned {
            stay(GuideAxis::Horizontal, t.was.1);
        }
    }
    out
}

/// Deja cada grupo en UN punto exacto (el solucionador llega a 1e-13 y cerrar un patrón pide que
/// coincidan) y lleva con él lo que tocaba y no estaba restringido.
fn settle(doc: &EditorDocument, next: &mut EditorDocument, tips: &[Tip], near: f64) {
    let mut place: Vec<(P, P)> = Vec::new();
    let mut to: Vec<P> = Vec::with_capacity(tips.len());
    for t in tips.iter() {
        let group = || tips.iter().filter(|o| o.group == t.group);
        let solved = group()
            .find(|o| o.pinned)
            .map(|o| o.was)
            .or_else(|| position(next, group().next().map_or(t.at, |o| o.at)))
            .unwrap_or(t.was);
        let x = group().find(|o| o.keeps_x).map_or(solved.0, |o| o.was.0);
        let y = group().find(|o| o.keeps_y).map_or(solved.1, |o| o.was.1);
        to.push((x, y));
        place.push((t.was, (x, y)));
    }
    for pair in tips.iter().zip(&to).collect::<Vec<_>>().chunks(2) {
        if let [(a, p), (_, q)] = pair {
            let _ = next.set_element_endpoints(a.at.element, **p, **q);
        }
    }
    let moved = |p: P| {
        let from = |(was, _): &&(P, P)| (was.0 - p.0).hypot(was.1 - p.1) <= near;
        place.iter().find(from).map_or(p, |(_, to)| *to)
    };
    for e in doc.elements() {
        if tips.iter().any(|t| t.at.element == e.id) {
            continue;
        }
        let (a, b) = e.kind.endpoints();
        let (p, q) = (moved(a), moved(b));
        if (p, q) != (a, b) {
            let _ = next.set_element_endpoints(e.id, p, q);
        }
    }
}
