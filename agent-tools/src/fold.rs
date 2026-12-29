//! Doblar la figura YA PLEGADA, como quien tiene el papel en la mano: por qué línea, qué parte y hacia
//! dónde. No hay texturas hechas: las inventa el modelo combinando dobleces ([`engine::refold`]).

use editor_core::assign_apply::apply_assignment;
use editor_core::document::{EditorDocument, ElementKind, FoldState};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_layers::job::{
    FlatLayers, JobStatus, LayerParams, LayerPhase, SolvedLayers, Unsatisfiability,
};
use engine::mv_assign::{AssignOutcome, AssignParams, AssignStatus, MvAssignJob};
use engine::planar::SegmentAssignment;
use engine::refold::{cut_at, inside, middle, Folded, Hold, Line, Piece, RefoldError, Toward, P};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::edit::{document_error, Pt};
use crate::error::{ErrorCode, ToolError};
use crate::figure::{self, FigureQuery, FigureView};
use crate::view::{rounded, Region};

/// Dobleces en una llamada: un plisado son dos.
pub const MAX_FOLDS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(inline)]
pub enum FoldLine {
    /// Fold along the endless line through a and b. The paper on the side of the point "moves" moves.
    Through { a: Pt, b: Pt, moves: Pt },
    /// Fold so that "point" lands on "to". The side of "point" moves.
    Bring { point: Pt, to: Pt },
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Pieces {
    /// Every layer beyond the line.
    #[default]
    All,
    /// Only what the previous fold of this call moved. To pleat: fold, then fold it back.
    Last,
    /// The pieces you see at these points of the figure, looking from the front.
    FrontAt(Vec<Pt>),
    /// The pieces you see at these points of the figure, looking from behind.
    BackAt(Vec<Pt>),
    /// The pieces that contain these points of the UNFOLDED paper, to reach hidden layers.
    PaperAt(Vec<Pt>),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Direction {
    /// Over the front, toward the viewer. The other creases stay as they are.
    #[default]
    Front,
    /// Behind. The other creases stay as they are.
    Back,
    /// However it fits, changing the mountains and valleys of what moves: inside or outside reverse
    /// folds, sinks, tucking between layers.
    Any,
}

#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct FoldStep {
    /// In coordinates of the FOLDED figure, as read_figure gives them.
    pub line: FoldLine,
    /// A piece moves whole: it is all the paper beyond the line that hangs together.
    #[serde(default)]
    pub pieces: Pieces,
    #[serde(default)]
    pub direction: Direction,
}

/// Lo que hizo un doblez.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepView {
    /// Trozos sueltos que había al otro lado, y cuántos se movieron.
    pub pieces: usize,
    pub moved: usize,
    /// Dónde ha quedado lo que se movió, en la figura.
    pub now_at: Region,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoldSummary {
    pub steps: Vec<StepView>,
    /// Lo que ocupa la figura, en las coordenadas de `view_picture`.
    pub figure: Region,
    /// Capas de papel donde más hay.
    pub most_layers: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<&'static str>,
    /// La figura se ha recolocado: las coordenadas de antes ya no valen.
    pub view_moved: bool,
    /// Las capas se pueden ordenar de más maneras; la imagen enseña una.
    pub other_arrangements: bool,
}

/// Una figura plegada y su orden de capas.
pub(crate) struct Solved {
    pub figure: Folded,
    pub layers: SolvedLayers,
}

impl Solved {
    /// Las caras en un punto de la figura, de delante a atrás.
    fn at(&self, p: P) -> Option<&[u32]> {
        let graph = self.layers.graph();
        let cell = graph.cells_points.iter().position(|cell| {
            let poly: Vec<P> = cell.iter().map(|&i| graph.points[i]).collect();
            inside(&poly, p, 1e-9 * self.figure.side())
        })?;
        Some(&self.layers.state.stacks[cell])
    }
}

/// Por qué no hay orden de capas.
enum Fail {
    Cancelled,
    /// Y un punto del papel de cada capa que choca, si se sabe.
    Impossible(Vec<P>),
    TooHard,
}

impl From<Fail> for ToolError {
    fn from(fail: Fail) -> ToolError {
        match fail {
            Fail::Cancelled => cancelled(),
            Fail::Impossible(sheets) => ToolError::new(
                ErrorCode::Unsolvable,
                format!(
                    "con estos montes y valles el papel se atraviesa: la figura no pliega plana.{}",
                    clash(&sheets)
                ),
            ),
            Fail::TooHard => ToolError::new(
                ErrorCode::Unsolvable,
                "hay demasiadas capas para decidir si pliega (no significa que no pueda)",
            ),
        }
    }
}

fn clash(sheets: &[P]) -> String {
    if sheets.is_empty() {
        return String::new();
    }
    let points: Vec<String> = sheets
        .iter()
        .map(|&p| rounded(p.into(), 1.0))
        .map(|p| format!("({:.4}, {:.4})", p.x, p.y))
        .collect();
    format!(" Chocan las capas de estos puntos del papel sin plegar: {}", points.join(", "))
}

/// Las caras que explican que no haya orden, por su centro en el papel. Son las de [`Folded`]: el
/// resolvedor parte el patrón igual.
fn culprits(figure: &Folded, why: &Unsatisfiability) -> Vec<P> {
    let faces = match why {
        Unsatisfiability::Constraint(c) => &c.faces,
        Unsatisfiability::Component { faces, .. } => faces,
    };
    let known = faces.iter().map(|&f| f as usize).filter(|&f| f < figure.parents.len());
    known.take(4).map(|f| middle(&figure.face(f))).collect()
}

pub(crate) fn cancelled() -> ToolError {
    ToolError::new(ErrorCode::Timeout, "el cálculo no terminó a tiempo; no se cambió nada")
}

fn refused(e: RefoldError) -> ToolError {
    let code = match e {
        RefoldError::NotFlat => ErrorCode::Unsolvable,
        _ => ErrorCode::InvalidInput,
    };
    ToolError::new(code, e.to_string())
}

/// Cuánto se avanza antes de mirar si hay que parar: con muchas capas, UNA unidad de la búsqueda puede
/// durar segundos; las demás son diminutas.
fn units(phase: LayerPhase) -> u64 {
    match phase {
        LayerPhase::Search => 1,
        _ => 64,
    }
}

fn layers(figure: &Folded, going: &mut dyn FnMut() -> bool) -> Result<SolvedLayers, Fail> {
    let mut job = figure.layers(LayerParams::default());
    while job.step(units(job.phase())) != JobStatus::Done {
        if !going() {
            return Err(Fail::Cancelled);
        }
    }
    match job.into_result() {
        Some(Ok(FlatLayers::Solved(done))) => Ok(*done),
        Some(Ok(FlatLayers::TooHard { .. })) => Err(Fail::TooHard),
        Some(Ok(FlatLayers::Unsatisfiable(why))) => Err(Fail::Impossible(culprits(figure, &why))),
        _ => Err(Fail::Impossible(Vec::new())),
    }
}

pub(crate) fn pattern(doc: &EditorDocument) -> Result<CreasePattern, ToolError> {
    doc.to_crease_pattern().map_err(|e| ToolError::new(ErrorCode::Unsolvable, e.to_string()))
}

/// La figura de un documento con todos sus montes y valles.
pub(crate) fn solve(
    doc: &EditorDocument,
    going: &mut dyn FnMut() -> bool,
) -> Result<Solved, ToolError> {
    decided(doc)?;
    let figure = Folded::new(&pattern(doc)?, None).map_err(refused)?;
    let layers = layers(&figure, going)?;
    Ok(Solved { figure, layers })
}

pub(crate) fn decided(doc: &EditorDocument) -> Result<(), ToolError> {
    let open = doc.elements().iter().any(|e| {
        matches!(e.kind, ElementKind::Crease { .. }) && e.info.fold == FoldState::Unassigned
    });
    match open {
        true => Err(ToolError::new(
            ErrorCode::Unsolvable,
            "hay pliegues sin monte ni valle: llama antes a assign_folds",
        )),
        false => Ok(()),
    }
}

/// Lo que hay después de unos cuantos dobleces, antes de mirar si las capas caben.
#[derive(Clone)]
struct Stage {
    doc: EditorDocument,
    hold: Option<Hold>,
    /// Lo que movió el último.
    last: Vec<Vec<P>>,
    /// Las partes del papel cuyos montes y valles hay que buscar.
    free: Vec<Vec<P>>,
}

/// Dobla la figura del documento. Todo o nada: si al final las capas no caben, dice en qué doblez dejan
/// de caber.
pub fn fold_figure(
    doc: &EditorDocument,
    folds: &[FoldStep],
    going: impl FnMut() -> bool,
) -> Result<(EditorDocument, FoldSummary), ToolError> {
    folded(doc, folds, going).map(|(next, summary, _)| (next, summary))
}

/// Lo que haría [`fold_figure`], y cómo se leería después la figura, vista de frente.
pub fn try_fold(
    doc: &EditorDocument,
    folds: &[FoldStep],
    going: impl FnMut() -> bool,
) -> Result<(FoldSummary, FigureView), ToolError> {
    let (next, summary, solved) = folded(doc, folds, going)?;
    let view = figure::look(&next, &solved, &FigureQuery::default())?;
    Ok((summary, view))
}

fn folded(
    doc: &EditorDocument,
    folds: &[FoldStep],
    mut going: impl FnMut() -> bool,
) -> Result<(EditorDocument, FoldSummary, Solved), ToolError> {
    if folds.is_empty() || folds.len() > MAX_FOLDS {
        return Err(ToolError::invalid(format!("folds debe tener de 1 a {MAX_FOLDS} dobleces")));
    }
    decided(doc)?;
    let mut stages =
        vec![Stage { doc: doc.clone(), hold: None, last: Vec::new(), free: Vec::new() }];
    let mut steps = Vec::with_capacity(folds.len());
    for (i, fold) in folds.iter().enumerate() {
        if !going() {
            return Err(cancelled());
        }
        let (next, view) = one(&stages[i], fold, &mut going)
            .map_err(|e| ToolError { message: format!("doblez {}: {}", i + 1, e.message), ..e })?;
        stages.push(next);
        steps.push(view);
    }
    let end = &stages[folds.len()];
    let (mut next, solved) = match settle(end, &mut going) {
        Ok(settled) => settled,
        Err(Fail::Impossible(sheets)) => {
            return Err(first_that_fails(&stages, folds, sheets, &mut going));
        }
        Err(other) => return Err(other.into()),
    };
    // Doblar no mueve las aletas de sitio en el papel.
    if !doc.flaps().is_empty() {
        next.set_flaps(doc.flaps().to_vec());
    }

    // Con muchas capas es lo más caro: no se repite.
    let solved = match solved {
        Some(solved) => solved,
        None => solve(&next, &mut going)?,
    };
    let kept = Folded::new(&pattern(&next)?, end.hold).map_err(refused)?;
    let near = |(p, q): (&P, &P)| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6 * kept.side();
    let most_layers = solved.layers.state.stacks.iter().map(Vec::len).max().unwrap_or(1);
    let summary = FoldSummary {
        steps,
        figure: bounds(solved.figure.at.iter().copied(), kept.side()),
        most_layers,
        warning: figure::warning(most_layers),
        view_moved: !kept.at.iter().zip(&solved.figure.at).all(near),
        other_arrangements: solved.layers.solution.complete.iter().any(|c| !c)
            || solved.layers.states() > 1,
    };
    Ok((next, summary, solved))
}

pub(crate) fn bounds(points: impl Iterator<Item = P>, side: f64) -> Region {
    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in points {
        for k in 0..2 {
            (low[k], high[k]) = (low[k].min(p[k]), high[k].max(p[k]));
        }
    }
    Region { min: rounded(low.into(), side), max: rounded(high.into(), side) }
}

fn one(
    stage: &Stage,
    fold: &FoldStep,
    going: &mut dyn FnMut() -> bool,
) -> Result<(Stage, StepView), ToolError> {
    let p = |p: Pt| [p.x, p.y];
    let cp = pattern(&stage.doc)?;
    let figure = Folded::new(&cp, stage.hold).map_err(refused)?;
    let line = match fold.line {
        FoldLine::Through { a, b, moves } => Line::through(p(a), p(b), p(moves)),
        FoldLine::Bring { point, to } => Line::bringing(p(point), p(to)),
    };
    let line = figure.settle(line.map_err(refused)?);
    let all = figure.pieces(&line);
    if all.is_empty() {
        return Err(refused(RefoldError::NothingBeyond));
    }
    let found = all.len();
    let picked = pick(stage, &figure, &line, all, &fold.pieces, going)?;
    let toward = match fold.direction {
        Direction::Front => Toward::Front,
        Direction::Back => Toward::Back,
        Direction::Any => Toward::Any,
    };
    let made = figure.refold(&line, &picked, toward).map_err(refused)?;

    let mut doc = stage.doc.clone();
    let mut kinds: Vec<CreaseAssignment> = cp.creases.iter().map(|c| c.assignment).collect();
    made.change.iter().for_each(|&(i, kind)| kinds[i] = kind);
    if apply_assignment(&mut doc, &cp, &kinds).locked > 0 {
        return Err(ToolError::new(
            ErrorCode::Locked,
            "el doblez cambia pliegues de una capa bloqueada u oculta",
        ));
    }
    split(&mut doc, &made.add, 1e-10 * figure.side())?;
    for &(a, b, kind) in &made.add {
        let kind = match kind {
            CreaseAssignment::Valley => SegmentAssignment::Valley,
            _ => SegmentAssignment::Mountain,
        };
        doc.add_crease(a.into(), b.into(), kind).map_err(document_error)?;
    }

    let landed = picked
        .iter()
        .flat_map(|piece| piece.faces.iter().zip(&piece.paper))
        .flat_map(|(&f, part)| part.iter().map(move |&v| (f, v)));
    let landed = landed.map(|(f, v)| line.reflect(figure.map(f).apply(v)));
    let view =
        StepView { pieces: found, moved: picked.len(), now_at: bounds(landed, figure.side()) };
    let mut free = stage.free.clone();
    if fold.direction == Direction::Any {
        free.extend(made.moved.iter().cloned());
    }
    Ok((Stage { doc, hold: Some(made.hold), last: made.moved, free }, view))
}

/// Parte las líneas que ya había donde acaban las nuevas, en el punto exacto.
fn split(
    doc: &mut EditorDocument,
    new: &[(P, P, CreaseAssignment)],
    tolerance: f64,
) -> Result<(), ToolError> {
    let ends: Vec<P> = new.iter().flat_map(|l| [l.0, l.1]).collect();
    let lines: Vec<_> = doc.elements().iter().map(|e| (e.id, e.kind)).collect();
    for (id, kind) in lines {
        let ElementKind::Crease { p1, p2, assignment } = kind else { continue };
        let chain = cut_at(p1.into(), p2.into(), &ends, tolerance);
        if chain.len() > 2 {
            let parts: Vec<_> =
                chain.windows(2).map(|w| (w[0].into(), w[1].into(), assignment)).collect();
            doc.split_crease(id, &parts).map_err(document_error)?;
        }
    }
    Ok(())
}

fn pick(
    stage: &Stage,
    figure: &Folded,
    line: &Line,
    all: Vec<Piece>,
    pieces: &Pieces,
    going: &mut dyn FnMut() -> bool,
) -> Result<Vec<Piece>, ToolError> {
    // La cara cuya parte movible contiene ese punto del papel.
    let holding = |q: P| {
        let mut parts = all.iter().flat_map(|p| p.faces.iter().zip(&p.paper));
        parts.find(|(_, poly)| inside(poly, q, 1e-9 * figure.side())).map(|(&f, _)| f)
    };
    let faces: Vec<usize> = match pieces {
        Pieces::All => return Ok(all),
        Pieces::Last if stage.last.is_empty() => {
            return Err(ToolError::invalid("\"last\" necesita un doblez anterior en esta llamada"));
        }
        Pieces::Last => {
            let of_last = |poly: &Vec<P>| {
                stage.last.iter().any(|zone| inside(zone, middle(poly), 1e-9 * figure.side()))
            };
            let parts = all.iter().flat_map(|p| p.faces.iter().zip(&p.paper));
            parts.filter(|(_, poly)| of_last(poly)).map(|(&f, _)| f).collect()
        }
        Pieces::PaperAt(points) => {
            let at = |p: &Pt| holding([p.x, p.y]).ok_or_else(|| missing(*p, &all, figure));
            points.iter().map(at).collect::<Result<_, _>>()?
        }
        Pieces::FrontAt(points) | Pieces::BackAt(points) => {
            // Lo que se ve en este momento, que puede ser a mitad de la llamada.
            let (doc, _) = settle(stage, going)?;
            let now = Folded::new(&pattern(&doc)?, stage.hold).map_err(refused)?;
            let layers = layers(&now, going)?;
            let solved = Solved { layers, figure: now };
            let front = matches!(pieces, Pieces::FrontAt(_));
            let at = |p: &Pt| {
                let q = [p.x, p.y];
                if line.beyond(q) <= 0.0 {
                    return Err(ToolError::invalid(format!(
                        "el punto ({}, {}) no está en el lado que se mueve",
                        p.x, p.y
                    )));
                }
                let stack = solved.at(q).unwrap_or(&[]);
                let seen = if front { stack.first() } else { stack.last() };
                // Por el papel: las caras de los dos patrones pueden ir numeradas de otra forma.
                let paper = seen.map(|&f| solved.figure.map(f as usize).inverse().apply(q));
                paper.and_then(holding).ok_or_else(|| missing(*p, &all, figure))
            };
            points.iter().map(at).collect::<Result<_, _>>()?
        }
    };
    let picked: Vec<Piece> =
        all.into_iter().filter(|p| faces.iter().any(|f| p.faces.contains(f))).collect();
    if picked.is_empty() {
        return Err(refused(RefoldError::NoSuchPiece));
    }
    Ok(picked)
}

/// No hay trozo ahí: cuáles hay, por un punto del papel de cada uno.
fn missing(p: Pt, all: &[Piece], figure: &Folded) -> ToolError {
    let sample = |piece: &Piece| {
        let c = rounded(middle(&piece.paper[0]).into(), figure.side());
        format!("({}, {})", c.x, c.y)
    };
    let some: Vec<String> = all.iter().take(12).map(sample).collect();
    ToolError::invalid(format!(
        "en ({}, {}) no hay ningún trozo que se mueva. Hay {}; un punto del papel de cada uno, para \
         paper_at: {}",
        p.x,
        p.y,
        all.len(),
        some.join(", ")
    ))
}

/// Comprueba que las capas caben, buscando los montes y valles que se dejaron libres. Si no había, la
/// figura ya está resuelta.
fn settle(
    stage: &Stage,
    going: &mut dyn FnMut() -> bool,
) -> Result<(EditorDocument, Option<Solved>), Fail> {
    let mut doc = stage.doc.clone();
    let cp = doc.to_crease_pattern().map_err(|_| Fail::Impossible(Vec::new()))?;
    let margin = {
        let (w, h) = doc.paper_extent();
        1e-9 * w.max(h)
    };
    let free: Vec<bool> = cp
        .creases
        .iter()
        .map(|c| {
            let [a, b] = [c.v0, c.v1].map(|v| cp.vertices[v].position);
            let mid = [0.5 * (a.x + b.x), 0.5 * (a.y + b.y)];
            c.assignment.is_fold() && stage.free.iter().any(|zone| inside(zone, mid, margin))
        })
        .collect();
    if !free.contains(&true) {
        let figure = Folded::new(&cp, None).map_err(|_| Fail::Impossible(Vec::new()))?;
        let layers = layers(&figure, going)?;
        return Ok((doc, Some(Solved { figure, layers })));
    }
    let mut job = MvAssignJob::new(&cp, &free, AssignParams::default());
    let mut next = 1;
    while let AssignStatus::Running { phase, .. } = job.step(next) {
        if !going() {
            return Err(Fail::Cancelled);
        }
        next = units(phase);
    }
    match job.into_outcome() {
        Some(AssignOutcome::Assigned(a)) => match apply_assignment(&mut doc, &cp, &a.assignment) {
            done if done.locked > 0 => Err(Fail::Impossible(Vec::new())),
            _ => Ok((doc, None)),
        },
        Some(AssignOutcome::TooExpensive { .. }) => Err(Fail::TooHard),
        Some(AssignOutcome::Unsatisfiable(why)) => {
            let figure = Folded::new(&cp, None).ok();
            Err(Fail::Impossible(figure.map_or(Vec::new(), |f| culprits(&f, &why))))
        }
        _ => Err(Fail::Impossible(Vec::new())),
    }
}

/// Un doblez con el que las capas dejan de caber, y si cabría de otra forma. Ya se sabe que al final no
/// caben; se busca por mitades, porque cada comprobación puede durar segundos.
fn first_that_fails(
    stages: &[Stage],
    folds: &[FoldStep],
    mut sheets: Vec<P>,
    going: &mut dyn FnMut() -> bool,
) -> ToolError {
    let (mut fine, mut bad) = (0, stages.len() - 1);
    while bad - fine > 1 {
        let half = (fine + bad) / 2;
        match settle(&stages[half], going) {
            Ok(_) => fine = half,
            Err(Fail::Impossible(clash)) => (bad, sheets) = (half, clash),
            Err(other) => return other.into(),
        }
    }
    if fine == 0 {
        match settle(&stages[0], going) {
            Ok(_) => {}
            Err(Fail::Impossible(_)) => {
                return ToolError::new(
                    ErrorCode::Unsolvable,
                    "la figura ya no plegaba antes de doblarla: arregla el patrón (validate)",
                );
            }
            Err(other) => return other.into(),
        }
    }
    let fold = &folds[bad - 1];
    let loose = FoldStep { direction: Direction::Any, ..fold.clone() };
    let fits = fold.direction != Direction::Any
        && one(&stages[fine], &loose, going).is_ok_and(|(s, _)| settle(&s, going).is_ok());
    let advice = match fits {
        true => "Con direction \"any\" sí cabe",
        false => "Prueba con otros trozos (pieces), otra línea u otro orden",
    };
    ToolError::new(
        ErrorCode::Unsolvable,
        format!(
            "doblez {bad}: ahí el papel se atraviesa. {advice}. No se cambió nada.{}",
            clash(&sheets)
        ),
    )
}
