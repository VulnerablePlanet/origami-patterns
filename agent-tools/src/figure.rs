//! La figura plegada contada con palabras y números, para los modelos que no ven imágenes: dónde está
//! cada punta, cuánto papel hay en cada sitio y qué se ve encima. En las mismas coordenadas que usa
//! [`crate::fold`].

use std::collections::BTreeMap;

use editor_core::document::EditorDocument;
use engine::refold::{middle, Folded, P};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::edit::Pt;
use crate::error::ToolError;
use crate::fold::{self, Solved};
use crate::picture::Seen;
use crate::view::{rounded, Region};

/// Zonas a la vista que se cuentan, de mayor a menor.
pub const MAX_SHEETS: usize = 30;
/// Cortes a lo largo de la figura.
const SLICES: usize = 12;
/// A partir de aquí, comprobar un solo doblez a lo ancho puede tardar más de diez segundos.
pub const THICK: usize = 150;

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct FigureQuery {
    /// Only this area of the folded figure (default: all of it).
    pub region: Option<Region>,
    /// The side you look from.
    pub from: Seen,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FigureView {
    pub figure: Region,
    pub most_layers: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<&'static str>,
    /// Dónde ha acabado cada punta.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tips: Vec<Tip>,
    /// `y` = los cortes son horizontales y van de abajo arriba; `x`, verticales, de izquierda a derecha.
    pub slices_across: &'static str,
    pub slices: Vec<Slice>,
    /// Lo que se ve desde ese lado: hojas lisas, sin ningún pliegue dentro.
    pub visible: Vec<Sheet>,
    /// Las que se ven y no caben en la lista.
    #[serde(skip_serializing_if = "is_zero")]
    pub not_listed: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tip {
    pub name: String,
    pub at: Pt,
}

/// La figura cortada por una recta: de dónde a dónde hay papel y cuántas capas.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Slice {
    pub at: f64,
    pub from: f64,
    pub to: f64,
    pub least_layers: usize,
    pub most_layers: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sheet {
    /// Un punto en el que se ve: sirve para `front_at` o `back_at`.
    pub point: Pt,
    /// Ese mismo punto en el papel sin plegar.
    pub paper: Pt,
    pub region: Region,
    /// Parte de lo que se ve, en tanto por ciento.
    pub percent: f64,
    /// Enseña el dorso del papel.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub back_of_paper: bool,
    /// Todo el papel que hay ahí, no el de esta hoja, que es una capa.
    #[serde(rename = "layers_in_stack")]
    pub layers: usize,
}

/// El aviso para una figura con tantas capas, si hace falta.
pub fn warning(layers: usize) -> Option<&'static str> {
    (layers >= THICK).then_some(
        "very thick: every fold across the thick part is slow to check and may not finish, and real \
         paper would hardly fold there. Tell the user before texturing it, and fold only where there \
         are few layers",
    )
}

/// Capas donde más hay, sin decidir su orden: barato aunque la figura sea muy gruesa.
pub(crate) fn thickness(doc: &EditorDocument) -> Option<usize> {
    Folded::new(&doc.to_crease_pattern().ok()?, None).ok()?.thickness()
}

pub fn read_figure(
    doc: &EditorDocument,
    ask: &FigureQuery,
    mut going: impl FnMut() -> bool,
) -> Result<FigureView, ToolError> {
    look(doc, &fold::solve(doc, &mut going)?, ask)
}

/// Lo mismo, con las capas ya ordenadas.
pub(crate) fn look(
    doc: &EditorDocument,
    solved: &Solved,
    ask: &FigureQuery,
) -> Result<FigureView, ToolError> {
    let Solved { figure, layers } = solved;
    let side = figure.side();
    let whole = fold::bounds(figure.at.iter().copied(), side);
    let region = ask.region.unwrap_or(whole);
    let (graph, stacks) = (layers.graph(), &layers.state.stacks);
    let cells: Vec<(Vec<P>, &[u32])> = graph
        .cells_points
        .iter()
        .zip(stacks)
        .filter(|(_, stack)| !stack.is_empty())
        .map(|(cell, stack)| (cell.iter().map(|&i| graph.points[i]).collect(), &stack[..]))
        .filter(|(cell, _): &(Vec<P>, _)| {
            let c = middle(cell);
            (region.min.x..=region.max.x).contains(&c[0])
                && (region.min.y..=region.max.y).contains(&c[1])
        })
        .collect();
    if cells.is_empty() {
        return Err(ToolError::invalid(format!(
            "region debe tocar la figura, que va de ({}, {}) a ({}, {})",
            whole.min.x, whole.min.y, whole.max.x, whole.max.y
        )));
    }
    let shown = fold::bounds(cells.iter().flat_map(|(c, _)| c.iter().copied()), side);
    let most_layers = cells.iter().map(|(_, s)| s.len()).max().unwrap_or(1);
    let along = usize::from(shown.max.y - shown.min.y >= shown.max.x - shown.min.x);
    let (visible, not_listed) = visible(figure, &cells, ask.from);
    let tip = |flap: &editor_core::flaps::Flap| {
        let at = figure.map(figure.face_at(flap.tip)?).apply(flap.tip);
        Some(Tip { name: flap.name.clone(), at: rounded(at.into(), side) })
    };
    Ok(FigureView {
        figure: whole,
        most_layers,
        warning: warning(most_layers),
        tips: doc.flaps().iter().filter_map(tip).collect(),
        slices_across: ["x", "y"][along],
        slices: slices(&cells, along, shown, side),
        visible,
        not_listed,
    })
}

fn slices(cells: &[(Vec<P>, &[u32])], along: usize, shown: Region, side: f64) -> Vec<Slice> {
    let (low, high) = match along {
        0 => (shown.min.x, shown.max.x),
        _ => (shown.min.y, shown.max.y),
    };
    let short = |v: f64| rounded((v, 0.0), side).x;
    let cut = |i: usize| {
        let at = low + (high - low) * (i as f64 + 0.5) / SLICES as f64;
        let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut least, mut most) = (usize::MAX, 0);
        for (cell, stack) in cells {
            let mut crossed = false;
            for (k, p) in cell.iter().enumerate() {
                let q = cell[(k + 1) % cell.len()];
                if (p[along] <= at) != (q[along] <= at) {
                    let t = (at - p[along]) / (q[along] - p[along]);
                    let v = p[1 - along] + t * (q[1 - along] - p[1 - along]);
                    (from, to, crossed) = (from.min(v), to.max(v), true);
                }
            }
            if crossed {
                (least, most) = (least.min(stack.len()), most.max(stack.len()));
            }
        }
        (most > 0).then(|| Slice {
            at: short(at),
            from: short(from),
            to: short(to),
            least_layers: least,
            most_layers: most,
        })
    };
    (0..SLICES).filter_map(cut).collect()
}

fn area(poly: &[P]) -> f64 {
    let cross = |(i, p): (usize, &P)| {
        let q = poly[(i + 1) % poly.len()];
        p[0] * q[1] - q[0] * p[1]
    };
    0.5 * poly.iter().enumerate().map(cross).sum::<f64>().abs()
}

/// Las hojas lisas que quedan encima, de mayor a menor, y cuántas no caben en la lista.
fn visible(figure: &Folded, cells: &[(Vec<P>, &[u32])], from: Seen) -> (Vec<Sheet>, usize) {
    let (sheets, side) = (figure.sheets(), figure.side());
    // Por hoja, sus celdas a la vista: el área y la cara de encima.
    let mut found: BTreeMap<usize, Vec<(usize, f64, usize)>> = BTreeMap::new();
    let mut total = 0.0;
    for (i, (cell, stack)) in cells.iter().enumerate() {
        let top = if from == Seen::Front { stack.first() } else { stack.last() };
        let Some(&face) = top else { continue };
        let size = area(cell);
        total += size;
        found.entry(sheets[face as usize]).or_default().push((i, size, face as usize));
    }
    let mut all: Vec<(f64, Sheet)> = found
        .into_values()
        .filter_map(|parts| {
            let size: f64 = parts.iter().map(|p| p.1).sum();
            let &(cell, _, face) = parts.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
            let point = middle(&cells[cell].0);
            let paper = figure.map(face).inverse().apply(point);
            let around = parts.iter().flat_map(|p| cells[p.0].0.iter().copied());
            let sheet = Sheet {
                point: rounded(point.into(), side),
                paper: rounded(paper.into(), side),
                region: fold::bounds(around, side),
                percent: (1000.0 * size / total).round() / 10.0,
                back_of_paper: figure.shows_back(face) == (from == Seen::Front),
                layers: cells[cell].1.len(),
            };
            Some((size, sheet))
        })
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let not_listed = all.len().saturating_sub(MAX_SHEETS);
    (all.into_iter().take(MAX_SHEETS).map(|(_, s)| s).collect(), not_listed)
}
