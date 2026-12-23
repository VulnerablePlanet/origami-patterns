//! Cálculos que NO tocan el documento abierto: reciben uno y devuelven otro (o un informe).
//! Por eso pueden correr fuera del hilo de la ventana; quien los llama aplica el resultado solo
//! si el documento sigue siendo el que se calculó.

use editor_core::assign_apply::{apply_assignment, crease_elements};
use editor_core::assign_plan::{assign_plan, Recalc};
use editor_core::document::EditorDocument;
use editor_core::generators::{self, GeneratorError};
use editor_core::tree_sketch::TreeSketch;
use engine::border_fold::border_defects;
use engine::flat_fold::local_flat_foldability_check;
use engine::kawasaki::kawasaki_check;
use engine::maekawa::maekawa_check;
use engine::validate::ValidationConfig;
use figure_protocol::{run_assign, AssignRequest, AssignVerdict, Culprit, CulpritGeom};
use nalgebra::Point2;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::edit::Pt;
use crate::error::{ErrorCode, ToolError};

/// Fallos que se detallan; del resto se da el recuento.
const MAX_DETAILS: usize = 20;
/// Topes de los generadores: el motor no los pone y un agente puede pedir un millón de celdas.
const MAX_CELLS: usize = 32;

/// A parametric crease pattern. Lengths are in paper units.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(inline)]
pub enum GenerateRequest {
    /// Empty rectangular sheet, to start drawing from scratch.
    Blank { width: f64, height: f64 },
    /// Miura-ori tessellation. columns and rows: 2 to 4.
    Miura {
        columns: usize,
        rows: usize,
        /// Base sector angle in degrees, 60 to 85 (default 68).
        angle_degrees: Option<f64>,
        /// Panel size (default 1).
        scale: Option<f64>,
    },
    /// Box-pleated accordion strip.
    Accordion { panels: usize, panel_width: u32, height: u32, pitch: f64 },
    /// Waterbomb tessellation of cells x cells.
    Waterbomb { cells: usize, cell_size: f64 },
    /// Uniaxial base with equal flaps (3 to 8) on a regular polygon.
    Star { flaps: usize, flap_length: f64 },
}

pub fn generate(req: &GenerateRequest) -> Result<EditorDocument, ToolError> {
    let count = |name: &str, n: usize| {
        if n > MAX_CELLS {
            return Err(ToolError::invalid(format!("{name} no puede pasar de {MAX_CELLS}")));
        }
        Ok(())
    };
    let positive = |name: &str, v: f64| {
        if v.is_finite() && v > 0.0 && v <= 1e6 {
            return Ok(());
        }
        Err(ToolError::invalid(format!("{name} debe ser un número mayor que 0")))
    };
    let doc = match *req {
        GenerateRequest::Blank { width, height } => {
            positive("width", width)?;
            positive("height", height)?;
            return EditorDocument::with_rect_paper(width, height, GRID_DIVISIONS)
                .map_err(ToolError::invalid);
        }
        GenerateRequest::Miura { columns, rows, angle_degrees, scale } => {
            let scale = scale.unwrap_or(1.0);
            positive("scale", scale)?;
            let angle = angle_degrees.unwrap_or(68.0);
            if !(60.0..=85.0).contains(&angle) {
                return Err(ToolError::invalid("angle_degrees debe estar entre 60 y 85"));
            }
            let beta = angle.to_radians();
            generators::miura(columns, rows, beta, MIURA_DRIVE, scale)
        }
        GenerateRequest::Accordion { panels, panel_width, height, pitch } => {
            count("panels", panels)?;
            count("panel_width", panel_width as usize)?;
            count("height", height as usize)?;
            positive("pitch", pitch)?;
            generators::accordion(panels, panel_width, height, pitch)
        }
        GenerateRequest::Waterbomb { cells, cell_size } => {
            count("cells", cells)?;
            positive("cell_size", cell_size)?;
            generators::waterbomb(cells, cell_size)
        }
        GenerateRequest::Star { flaps, flap_length } => {
            positive("flap_length", flap_length)?;
            generators::tree_star(flaps, flap_length)
        }
    };
    doc.map_err(generator_error)
}

/// El ángulo diedro conductor del Miura (el del diálogo «Generar Miura»): solo mueve el objetivo
/// de la simulación, no el dibujo.
const MIURA_DRIVE: f64 = 0.8;
/// Divisiones de rejilla de una hoja nueva.
const GRID_DIVISIONS: u32 = 8;

fn generator_error(e: GeneratorError) -> ToolError {
    let code = match e {
        GeneratorError::InvalidParams(_) => ErrorCode::InvalidInput,
        _ => ErrorCode::Unsolvable,
    };
    ToolError::new(code, e.to_string())
}

/// A stick figure: the engine derives a crease pattern whose folded base has one flap per leaf.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct TreeRequest {
    /// Joints and tips. Only the distances between connected nodes matter.
    pub nodes: Vec<Pt>,
    /// Pairs of node indices (0-based). Must form a tree: connected, without cycles.
    pub edges: Vec<[usize; 2]>,
    /// Side of the square paper.
    pub paper_size: f64,
}

/// Nodos de un árbol: el empaquetado crece muy deprisa y no se puede cancelar.
const MAX_TREE_NODES: usize = 24;

pub fn design_from_tree(req: &TreeRequest) -> Result<EditorDocument, ToolError> {
    if req.nodes.len() > MAX_TREE_NODES {
        return Err(ToolError::invalid(format!("un árbol admite hasta {MAX_TREE_NODES} nodos")));
    }
    if req.nodes.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return Err(ToolError::invalid("hay nodos con coordenadas no finitas"));
    }
    let mut sketch = TreeSketch::new();
    for p in &req.nodes {
        sketch.add_node(Point2::new(p.x, p.y));
    }
    for [a, b] in &req.edges {
        sketch.connect(*a, *b).map_err(|e| ToolError::invalid(e.to_string()))?;
    }
    generators::tree_design_from_sketch(&sketch, req.paper_size).map_err(generator_error)
}

/// Un problema del patrón, con su sitio en el papel cuando lo tiene.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub rule: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<Pt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ValidationSummary {
    /// Los trazos cierran un patrón (sin pliegues colgantes ni solapes).
    pub closes: bool,
    /// Cada vértice interior pliega plano POR SEPARADO. No certifica el patrón entero (NP-duro).
    pub locally_flat_foldable: bool,
    pub interior_vertices: usize,
    pub kawasaki_failures: usize,
    pub maekawa_failures: usize,
    pub local_failures: usize,
    pub border_failures: usize,
    /// Como mucho 20.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

/// Las comprobaciones LOCALES, las mismas que el editor pinta en vivo. No incluye el solver
/// rígido: con un patrón de 886 pliegues tarda más de un minuto.
pub fn validate(doc: &EditorDocument) -> ValidationSummary {
    let mut out = ValidationSummary {
        closes: false,
        locally_flat_foldable: false,
        interior_vertices: 0,
        kawasaki_failures: 0,
        maekawa_failures: 0,
        local_failures: 0,
        border_failures: 0,
        problems: Vec::new(),
    };
    let cp = match doc.to_crease_pattern() {
        Ok(cp) => cp,
        Err(e) => {
            out.problems.push(Problem { rule: "planar", at: None, detail: Some(e.to_string()) });
            return out;
        }
    };
    let tolerance = ValidationConfig::default().kawasaki_tolerance;
    let at = |v: usize| {
        let p = cp.vertices[v].position;
        Some(Pt { x: p.x, y: p.y })
    };
    let ids = |r: Vec<usize>, rule: &'static str, problems: &mut Vec<Problem>| {
        problems.extend(r.iter().map(|&v| Problem { rule, at: at(v), detail: None }));
        r.len()
    };
    let kawasaki = kawasaki_check(&cp, tolerance).err().unwrap_or_default();
    let maekawa = maekawa_check(&cp).err().unwrap_or_default();
    let local = local_flat_foldability_check(&cp, tolerance).err().unwrap_or_default();
    let border = border_defects(&cp);
    out.closes = true;
    out.interior_vertices = cp.interior_vertices().count();
    out.kawasaki_failures =
        ids(kawasaki.iter().map(|v| v.vertex).collect(), "kawasaki", &mut out.problems);
    out.maekawa_failures =
        ids(maekawa.iter().map(|v| v.vertex).collect(), "maekawa", &mut out.problems);
    // Lo que falla Kawasaki o Maekawa falla también aquí: se detalla solo lo que ellas no ven.
    let known: Vec<usize> =
        kawasaki.iter().map(|v| v.vertex).chain(maekawa.iter().map(|v| v.vertex)).collect();
    out.local_failures = local.len();
    ids(
        local.iter().map(|v| v.vertex).filter(|v| !known.contains(v)).collect(),
        "local_flat_foldability",
        &mut out.problems,
    );
    let places = border
        .strips
        .iter()
        .map(|s| s.positions[0])
        .chain(border.fans.iter().map(|f| f.position))
        .map(|(x, y)| Problem { rule: "border", at: Some(Pt { x, y }), detail: None });
    out.problems.extend(places);
    out.border_failures = border.strips.len() + border.fans.len();
    out.locally_flat_foldable = out.local_failures == 0 && out.border_failures == 0;
    out.problems.truncate(MAX_DETAILS);
    out
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssignSummary {
    pub mountains: u32,
    pub valleys: u32,
    /// Trazos cambiados y trazos partidos en tramos (los partidos reciben ids nuevos).
    pub changed: usize,
    pub split: usize,
    /// Trazos que había que cambiar y están en una capa bloqueada.
    #[serde(skip_serializing_if = "is_zero")]
    pub locked: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Calcula montes y valles de TODOS los pliegues editables, por el mismo camino que el botón
/// «Calcular montes y valles» desde cero. `keep_going` se consulta a menudo: `false` = abandonar.
pub fn assign_folds(
    doc: &EditorDocument,
    keep_going: impl FnMut() -> bool,
) -> Result<(EditorDocument, AssignSummary), ToolError> {
    let plan = assign_plan(doc, Recalc::Normal)
        .map_err(|e| ToolError::new(ErrorCode::Unsolvable, e.to_string()))?;
    let editable = |id| doc.element(id).is_some_and(|e| doc.element_editable(e));
    let free = crease_elements(doc, &plan.cp)
        .into_iter()
        .zip(&plan.cp.creases)
        .map(|(owner, c)| c.assignment.is_fold() && owner.is_some_and(editable))
        .collect();
    let mut req = AssignRequest::new(1, plan.cp.clone(), free);
    req.roles = Some(plan.roles);
    req.promote_references = plan.promote_references;
    let report = run_assign(&req, |_, _| {}, keep_going).ok_or_else(|| {
        ToolError::new(ErrorCode::Timeout, "el cálculo no terminó a tiempo; no se cambió nada")
    })?;
    let unsolvable = |why: &str, culprits: &[Culprit]| {
        let places: Vec<String> = culprits.iter().take(MAX_DETAILS).map(culprit_text).collect();
        ToolError::new(ErrorCode::Unsolvable, format!("{why} {}", places.join("; ")))
    };
    match report.verdict {
        AssignVerdict::Assigned(a) => {
            let mut next = doc.clone();
            let applied = apply_assignment(&mut next, &plan.cp, &a.assignment);
            let summary = AssignSummary {
                mountains: a.mountains,
                valleys: a.valleys,
                changed: applied.changed,
                split: applied.split,
                locked: applied.locked,
            };
            Ok((next, summary))
        }
        AssignVerdict::NothingFree => {
            Err(ToolError::new(ErrorCode::Unsolvable, "no hay pliegues que asignar"))
        }
        AssignVerdict::NotFlat { culprits } => {
            Err(unsolvable("el dibujo no pliega plano con ninguna asignación:", &culprits))
        }
        AssignVerdict::Unsatisfiable { culprits } => {
            Err(unsolvable("las capas no se pueden apilar:", &culprits))
        }
        AssignVerdict::LocallyUnsat { culprits } => {
            Err(unsolvable("los vértices no se ponen de acuerdo:", &culprits))
        }
        AssignVerdict::TooExpensive { .. } => Err(ToolError::new(
            ErrorCode::Unsolvable,
            "se agotó el tope de trabajo antes de decidir (no significa que no tenga solución)",
        )),
        AssignVerdict::Failed { message } => Err(ToolError::new(ErrorCode::Internal, message)),
    }
}

fn culprit_text(c: &Culprit) -> String {
    match c.geom {
        CulpritGeom::Point([x, y]) => format!("{} en ({x:.4}, {y:.4})", c.text),
        _ => c.text.clone(),
    }
}
