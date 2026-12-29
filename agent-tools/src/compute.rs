//! Cálculos que NO tocan el documento abierto: reciben uno y devuelven otro (o un informe).
//! Por eso pueden correr fuera del hilo de la ventana; quien los llama aplica el resultado solo
//! si el documento sigue siendo el que se calculó.

use editor_core::assign_apply::{apply_assignment, crease_elements};
use editor_core::assign_plan::{assign_plan, Recalc};
use editor_core::document::EditorDocument;
use editor_core::generators::{self, GeneratorError, TreePattern, TreePatternJob};
use editor_core::tree_parts::{sketch_from_parts, Part};
use editor_core::tree_sketch::{Ridge, TreeSketch};
use engine::border_fold::border_defects;
use engine::flat_fold::local_flat_foldability_check;
use engine::kawasaki::kawasaki_check;
use engine::maekawa::maekawa_check;
use engine::validate::ValidationConfig;
use figure_protocol::{run_assign, AssignRequest, AssignVerdict, Culprit};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::edit::Pt;
use crate::error::{ErrorCode, ToolError};
use crate::figure;
use crate::problem::Explainer;
pub use crate::problem::Problem;
use crate::tree::{check_name, Bone, SkeletonSummary};
use crate::view::{flap_views, FlapView};

/// Fallos que se detallan; del resto se da el recuento.
pub(crate) const MAX_DETAILS: usize = 20;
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

/// One bone of a stick figure. If nothing grows from it, it is a tip and becomes a paper flap.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PartSpec {
    /// Unique name, e.g. "head".
    pub name: String,
    /// The part it grows from; must come earlier in the list. Default: "body", the central point.
    pub from: Option<String>,
    /// Relative length. Use small whole numbers: they are kept exactly.
    pub length: f64,
    /// true = one on each side, left and right (legs, wings, ears). Whatever grows from a pair is
    /// on both sides too.
    #[serde(default)]
    pub pair: bool,
}

/// The figure to design: a stick figure seen from above, tips are the points of the folded model.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
#[schemars(inline)]
pub struct FigureRequest {
    /// The bones. Omit it to use the tree the user has drawn (see "tree" in get_document).
    pub parts: Option<Vec<PartSpec>>,
    /// Side of the square paper. Default: the size of the current sheet.
    pub paper_size: Option<f64>,
    /// Look for a left-right symmetric pattern when the figure allows it (default true).
    pub symmetric: Option<bool>,
    /// Use a grid of at least this many units per side (maximum 64). A bigger grid than the one
    /// found makes the figure smaller, leaves spare paper and is slower to fold. Default: the
    /// smallest that works.
    pub min_grid: Option<u32>,
    /// How wide the trunk is, from head to tail, in the units of the lengths: a flat back with the legs
    /// on its sides (a pangolin, a turtle, a beetle). It needs a left-right symmetric figure with one
    /// part at each end of the trunk, like a head and a tail, and it costs paper. Default: narrow, or
    /// what the drawn tree says.
    pub body_width: Option<f64>,
    /// Up to 4 folds reserved across the back; needs body_width. You choose where and how high. They
    /// go to whole units of the grid, one apart from each other and from the ends of the bone. Default:
    /// none, or those of the drawn tree.
    pub ridges: Option<Vec<RidgeSpec>>,
}

/// A fold reserved across a wide back, from side to side, like one row of scales or plates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct RidgeSpec {
    /// The trunk bone it crosses, by the part where that bone ends, such as "hips" or "tail". Only parts
    /// in line from the head to the tail.
    pub part: String,
    /// How far along that bone, from the end nearest to the body.
    pub at: f64,
    /// How much paper sticks out. It uses twice that length of the back.
    pub height: f64,
}

/// A figure to draw as a stick figure only, for the user to review.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct SketchRequest {
    /// The bones, each after the one it grows from.
    pub parts: Vec<PartSpec>,
    /// How wide the trunk is, from head to tail, in the units of the lengths: a flat back with the legs
    /// on its sides (a pangolin, a turtle, a beetle). It needs a left-right symmetric figure with one
    /// part at each end of the trunk, like a head and a tail, and it costs paper. Default: narrow.
    pub body_width: Option<f64>,
    /// Up to 4 folds reserved across the back (see ridges in design_from_tree). Needs body_width.
    #[serde(default)]
    pub ridges: Vec<RidgeSpec>,
}

fn sketch(parts: &[PartSpec]) -> Result<TreeSketch, ToolError> {
    parts.iter().try_for_each(|p| check_name(&p.name))?;
    let parts: Vec<Part> = parts
        .iter()
        .map(|p| Part {
            name: p.name.clone(),
            from: p.from.clone(),
            length: p.length,
            pair: p.pair,
        })
        .take(MAX_TREE_NODES + 1)
        .collect();
    let sketch = sketch_from_parts(&parts).map_err(ToolError::invalid)?;
    small_enough(&sketch)?;
    Ok(sketch)
}

pub(crate) fn set_width(sketch: &mut TreeSketch, width: Option<f64>) -> Result<(), ToolError> {
    if sketch.set_body_width(width) {
        return Ok(());
    }
    let (low, high) = (TreeSketch::BODY_WIDTHS.start(), TreeSketch::BODY_WIDTHS.end());
    Err(ToolError::invalid(format!("body_width va de {low} a {high}")))
}

/// Pone las crestas, que se piden por el nombre de la parte y por distancia desde el cuerpo.
pub(crate) fn set_ridges(sketch: &mut TreeSketch, specs: &[RidgeSpec]) -> Result<(), ToolError> {
    let ridge = |r: &RidgeSpec| {
        let wrong = |why: &str| ToolError::invalid(format!("cresta en «{}»: {why}", r.part));
        let end =
            sketch.find(&r.part).ok_or_else(|| wrong("no hay ninguna parte con ese nombre"))?;
        let start = sketch.parent(end).ok_or_else(|| {
            wrong("el cuerpo es un punto; di la parte en la que acaba el hueso, como la cadera")
        })?;
        let length = (sketch.nodes()[end] - sketch.nodes()[start]).norm();
        if !(r.at > 0.0 && r.at < length) {
            return Err(wrong(&format!("at va entre 0 y {}, lo que mide", short(length))));
        }
        Ok(Ridge { bone: [start, end], at: r.at / length, height: r.height })
    };
    let ridges = specs.iter().map(ridge).collect::<Result<Vec<_>, _>>()?;
    sketch.set_ridges(ridges).map_err(ToolError::invalid)
}

/// Una cresta del árbol, como se pide.
pub(crate) fn ridge_spec(sketch: &TreeSketch, r: &Ridge) -> RidgeSpec {
    let [a, b] = r.bone;
    let (end, at) = if sketch.parent(a) == Some(b) { (a, 1.0 - r.at) } else { (b, r.at) };
    let at = short(at * bone_length(sketch, r));
    RidgeSpec { part: sketch.handle(end), at, height: short(r.height) }
}

fn bone_length(sketch: &TreeSketch, r: &Ridge) -> f64 {
    let [a, b] = r.bone.map(|i| sketch.nodes()[i]);
    (b - a).norm()
}

fn short(v: f64) -> f64 {
    (1e3 * v).round() / 1e3
}

fn small_enough(sketch: &TreeSketch) -> Result<(), ToolError> {
    if sketch.nodes().len() > MAX_TREE_NODES {
        return Err(ToolError::invalid(format!("una figura admite hasta {MAX_TREE_NODES} nodos")));
    }
    Ok(())
}

fn tips(sketch: &TreeSketch) -> usize {
    (0..sketch.nodes().len()).filter(|&i| sketch.degree(i) == 1).count()
}

/// Solo el árbol de la figura, para que el usuario lo revise. Los pliegues no se tocan.
pub fn sketch_figure(
    doc: &EditorDocument,
    req: &SketchRequest,
) -> Result<(EditorDocument, SkeletonSummary), ToolError> {
    let mut sketch = sketch(&req.parts)?;
    set_width(&mut sketch, req.body_width)?;
    set_ridges(&mut sketch, &req.ridges)?;
    let bones = req.parts.iter().map(|p| Bone { name: p.name.clone(), length: p.length }).collect();
    let summary = SkeletonSummary { tips: tips(&sketch), bones };
    let mut next = doc.clone();
    next.set_tree(sketch);
    Ok((next, summary))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Longer {
    pub part: String,
    pub units: u32,
}

/// Una cresta ya puesta.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RidgeSummary {
    /// Su nombre en `flaps`.
    pub name: String,
    #[serde(flatten)]
    pub ridge: RidgeSpec,
}

/// Cómo salió el diseño, para que el agente se lo cuente al usuario y sepa qué ajustar.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DesignSummary {
    pub tips: usize,
    /// Lado del papel en unidades de longitud: cuanto menor, más grande sale la figura.
    pub grid: u32,
    /// Ausente si no se pidió simetría o la figura no la tiene.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symmetric: Option<bool>,
    /// Lo que más se aparta un hueso de lo pedido, en tanto por ciento.
    pub length_error_percent: f64,
    /// Con el cuerpo ancho: las puntas del tronco que salen más largas de lo pedido, porque las patas
    /// lo eran más que ellas, y cuántas unidades de rejilla. Se meten hacia dentro al plegar.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub made_longer: Vec<Longer>,
    /// Las crestas donde han quedado, que puede no ser justo donde se pidieron. Su papel está en `flaps`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ridges: Vec<RidgeSummary>,
    /// Con crestas: cuánto asoman los lados más allá de la espalda, contando los dos extremos, en unidades de
    /// rejilla. Es papel que queda a la vista o hay que meter hacia dentro.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sides_past_back: Option<f64>,
    /// Dónde quedó cada punta en el papel.
    pub flaps: Vec<FlapView>,
    /// Capas de papel donde más hay, ya plegada.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub most_layers: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<&'static str>,
    /// La misma figura con el cuerpo de otros anchos. Ver [`compare_widths`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub other_widths: Vec<WidthOption>,
}

/// Cómo saldría la figura con otro ancho del cuerpo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WidthOption {
    /// `null` = estrecho, sin ancho del cuerpo.
    pub body_width: Option<f64>,
    pub grid: u32,
    pub most_layers: usize,
    /// Tamaño de la figura respecto a la que se ha hecho.
    pub size_percent: u32,
}

/// Los anchos que se comparan, en veces la parte más corta.
const WIDTHS: [f64; 4] = [0.5, 1.0, 1.5, 2.5];

/// Tope de nodos. El plazo corta los cálculos largos; esto, los disparates.
pub(crate) const MAX_TREE_NODES: usize = 64;

/// Más unidades que estas y el patrón no lo pliega nadie.
const MAX_MIN_GRID: u32 = 64;

/// De la figura al patrón, por el mismo camino que «Generar patrón 2D». El árbol queda en el
/// documento: el usuario lo ve y lo retoca en la pestaña Árbol.
pub fn design_from_tree(
    doc: &EditorDocument,
    req: &FigureRequest,
    mut keep_going: impl FnMut() -> bool,
) -> Result<(EditorDocument, DesignSummary), ToolError> {
    let mut sketch = match &req.parts {
        Some(parts) => sketch(parts)?,
        None if doc.tree().is_empty() => {
            return Err(ToolError::invalid(
                "no hay ningún árbol dibujado: describe la figura en parts",
            ));
        }
        None => doc.tree().clone(),
    };
    if req.body_width.is_some() {
        set_width(&mut sketch, req.body_width)?;
    }
    if let Some(ridges) = &req.ridges {
        set_ridges(&mut sketch, ridges)?;
    }
    small_enough(&sketch)?;
    let paper = req.paper_size.unwrap_or_else(|| doc.paper_size());
    // Un árbol a medias o un papel imposible: cosa de los argumentos, no de la geometría.
    let min_grid = req.min_grid.unwrap_or(0);
    if min_grid > MAX_MIN_GRID {
        return Err(ToolError::invalid(format!("min_grid admite hasta {MAX_MIN_GRID}")));
    }
    let job = TreePatternJob::new(&sketch, paper, req.symmetric.unwrap_or(true))
        .map_err(|e| ToolError::invalid(e.to_string()))?
        .with_min_grid(min_grid);
    let made = run(job, &mut keep_going)?;
    let most_layers = figure::thickness(&made.document);
    // Se cuenta lo que ha salido, no lo que se pidió.
    let ridges: Vec<RidgeSummary> = sketch
        .ridges()
        .iter()
        .zip(&made.ridges)
        .map(|(r, m)| {
            let height = m.height * bone_length(&sketch, r);
            let ridge = ridge_spec(&sketch, &Ridge { at: m.at, height, ..*r });
            RidgeSummary { name: m.name.clone(), ridge }
        })
        .collect();
    let summary = DesignSummary {
        tips: tips(&sketch),
        grid: made.grid,
        symmetric: made.symmetric,
        length_error_percent: (1000.0 * made.length_error).round() / 10.0,
        made_longer: made.longer.into_iter().map(|(part, units)| Longer { part, units }).collect(),
        sides_past_back: (!ridges.is_empty()).then_some(made.sides_past),
        ridges,
        flaps: flap_views(&made.document),
        most_layers,
        warning: most_layers.and_then(figure::warning),
        other_widths: Vec::new(),
    };
    let mut next = made.document;
    next.set_tree(sketch);
    Ok((next, summary))
}

fn run(
    mut job: TreePatternJob,
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<TreePattern, ToolError> {
    let cancelled = || ToolError::new(ErrorCode::Timeout, "cálculo cancelado; no se cambió nada");
    let outcome = loop {
        if !keep_going() {
            return Err(cancelled());
        }
        if let Some(outcome) = job.step(keep_going) {
            break outcome;
        }
    };
    match outcome {
        Err(_) if !keep_going() => Err(cancelled()),
        other => other.map_err(generator_error),
    }
}

/// La figura recién diseñada, `made`, con el cuerpo de otros anchos: el ancho cambia las capas y el tamaño
/// más que ninguna otra cosa, y quien diseña no puede adivinarlo. Es un extra: da los que salgan mientras
/// `keep_going`, y ninguno si la figura no admite un cuerpo ancho.
pub fn compare_widths(
    made: &EditorDocument,
    grid: u32,
    req: &FigureRequest,
    mut keep_going: impl FnMut() -> bool,
) -> Vec<WidthOption> {
    if req.symmetric == Some(false) {
        return Vec::new();
    }
    let tree = made.tree();
    let lengths = (0..tree.edges().len()).filter_map(|i| tree.edge_length(i));
    let shortest = lengths.fold(f64::INFINITY, f64::min);
    let used = tree.body_width();
    let same = |w: Option<f64>| match (w, used) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-6 * b,
        (a, b) => a.is_none() && b.is_none(),
    };
    let widths =
        WIDTHS.map(|w| Some((100.0 * w * shortest).round() / 100.0)).into_iter().chain([None]);
    let mut out: Vec<WidthOption> = Vec::new();
    // Las crestas cruzan una espalda: con ellas, estrecho no puede ser.
    let possible = |w: &Option<f64>| w.is_some() || tree.ridges().is_empty();
    for body_width in widths.filter(|&w| !same(w)).filter(possible) {
        if !keep_going() {
            break;
        }
        let mut sketch = tree.clone();
        if !sketch.set_body_width(body_width) {
            continue;
        }
        let Ok(job) = TreePatternJob::new(&sketch, made.paper_size(), true) else { continue };
        let job = job.with_min_grid(req.min_grid.unwrap_or(0));
        let Ok(other) = run(job, &mut keep_going) else { continue };
        let Some(most_layers) = figure::thickness(&other.document) else { continue };
        // Dos anchos que en la rejilla son el mismo.
        out.pop_if(|o| (o.grid, o.most_layers) == (other.grid, most_layers));
        out.push(WidthOption {
            body_width,
            grid: other.grid,
            most_layers,
            size_percent: (100.0 * f64::from(grid) / f64::from(other.grid)).round() as u32,
        });
    }
    out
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
    let mut out = check(doc);
    out.problems.truncate(MAX_DETAILS);
    out
}

/// Lo que pasaría con un cambio que NO se ha aplicado.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trial {
    /// El patrón con el cambio. Sin `problems`: los nuevos van aparte y los demás ya estaban.
    pub validation: ValidationSummary,
    /// Los que el cambio provoca. Como mucho 20.
    pub new_problems: Vec<Problem>,
    /// Cuántos provoca, y cuántos de los que había arregla.
    pub new_count: usize,
    pub fixed_count: usize,
}

/// Compara el documento con el que quedaría.
pub fn compare(before: &EditorDocument, after: &EditorDocument) -> Trial {
    let (old, mut new) = (check(before), check(after));
    let (width, height) = before.paper_extent();
    let near = 1e-6 * width.max(height);
    let same = |a: &Problem, b: &Problem| {
        a.rule == b.rule
            && match (a.at, b.at) {
                (Some(p), Some(q)) => (p.x - q.x).hypot(p.y - q.y) <= near,
                (p, q) => p.is_none() && q.is_none(),
            }
    };
    let missing = |from: &[Problem], p: &Problem| !from.iter().any(|q| same(p, q));
    let fixed_count = old.problems.iter().filter(|p| missing(&new.problems, p)).count();
    let mut new_problems = std::mem::take(&mut new.problems);
    new_problems.retain(|p| missing(&old.problems, p));
    let new_count = new_problems.len();
    new_problems.truncate(MAX_DETAILS);
    Trial { validation: new, new_problems, new_count, fixed_count }
}

/// Un cambio que ha dejado sin plegar lo que plegaba.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Broken {
    pub count: usize,
    /// Como mucho 3; el resto, con `validate`.
    pub problems: Vec<Problem>,
    pub advice: &'static str,
}

/// `Some` si `before` pasaba las comprobaciones locales y `after` no. Quien dibuja desde cero no las pasa
/// hasta el final, y no hay que decírselo en cada trazo.
pub fn breaks_fold(before: &EditorDocument, after: &EditorDocument) -> Option<Broken> {
    let old = check(before);
    if !old.locally_flat_foldable || old.interior_vertices == 0 {
        return None;
    }
    let mut problems = check(after).problems;
    let count = problems.len();
    problems.truncate(3);
    (count > 0).then_some(Broken {
        count,
        problems,
        advice:
            "the pattern folded flat before this edit and now it does not: correct it, or go back \
                 with history. To shape a folded figure use fold_figure, which checks it",
    })
}

pub(crate) fn check(doc: &EditorDocument) -> ValidationSummary {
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
            out.problems.push(Problem::new("planar", None, Some(e.to_string())));
            return out;
        }
    };
    let tolerance = ValidationConfig::default().kawasaki_tolerance;
    let explain = Explainer::new(doc, &cp);
    let ids = |r: Vec<usize>, rule: &'static str, problems: &mut Vec<Problem>| {
        problems.extend(r.iter().map(|&v| explain.vertex(rule, v)));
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
    out.problems
        .extend(local.iter().filter(|v| !known.contains(&v.vertex)).map(|v| explain.local(v)));
    let places = border
        .strips
        .iter()
        .map(|s| s.positions[0])
        .chain(border.fans.iter().map(|f| f.position))
        .map(|(x, y)| Problem::new("border", Some(Pt { x, y }), None));
    out.problems.extend(places);
    out.border_failures = border.strips.len() + border.fans.len();
    out.locally_flat_foldable = out.local_failures == 0 && out.border_failures == 0;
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
///
/// `ignore_imported`: también los que el archivo traía decididos, como «Recalcular ignorando la
/// asignación del archivo».
pub fn assign_folds(
    doc: &EditorDocument,
    ignore_imported: bool,
    keep_going: impl FnMut() -> bool,
) -> Result<(EditorDocument, AssignSummary), ToolError> {
    let mode = if ignore_imported { Recalc::IgnoreFileAssignment } else { Recalc::Normal };
    let plan =
        assign_plan(doc, mode).map_err(|e| ToolError::new(ErrorCode::Unsolvable, e.to_string()))?;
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
        let explain = Explainer::new(doc, &plan.cp);
        let problems = culprits.iter().take(MAX_DETAILS).map(|c| explain.culprit(c)).collect();
        let message = format!("{why} ({} en problems)", culprits.len());
        ToolError { problems, ..ToolError::new(ErrorCode::Unsolvable, message) }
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
            Err(unsolvable("el dibujo no pliega plano con ninguna asignación", &culprits))
        }
        AssignVerdict::Unsatisfiable { culprits } => {
            Err(unsolvable("las capas no se pueden apilar", &culprits))
        }
        AssignVerdict::LocallyUnsat { culprits } => {
            Err(unsolvable("los vértices no se ponen de acuerdo", &culprits))
        }
        AssignVerdict::TooExpensive { .. } => Err(ToolError::new(
            ErrorCode::Unsolvable,
            "se agotó el tope de trabajo antes de decidir (no significa que no tenga solución)",
        )),
        AssignVerdict::Failed { message } => Err(ToolError::new(ErrorCode::Internal, message)),
    }
}
