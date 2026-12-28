//! Los arreglos que propone el motor cuando lo dibujado no tiene solución, y cómo se aceptan.
//!
//! No se guarda nada entre llamadas: el cálculo es determinista, así que aceptar lo repite sobre el
//! mismo documento y los números significan lo mismo. Por eso aceptar EXIGE la revisión.

use editor_core::document::{EditorDocument, ElementId, ElementKind};
use editor_core::proposals::{
    proposal_input, AcceptError, Accepted, PromoteError, ProposalInput, ProposalSet,
};
use engine::assignment::domain::structural_mode;
use engine::assignment::role::CreaseRole;
use engine::proposals::{CompletionStatus, Proposal, ProposalJob, ProposalParams, ProposalStatus};
use serde::Serialize;

use crate::edit::Pt;
use crate::error::{ErrorCode, ToolError};
use crate::view::rounded;

/// Trozos de cálculo entre dos consultas a `keep_going`.
const UNITS: u64 = 1;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FixView {
    /// Con el que se acepta.
    pub number: usize,
    #[serde(flatten)]
    pub fix: Fix,
    /// Solo vale si se acepta también el ajuste a la rejilla.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_snap: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Fix {
    /// Llevar los extremos a la rejilla que se detecta en el dibujo.
    SnapToGrid {
        points: usize,
        /// Lo más que se mueve uno, en unidades de papel.
        farthest: f64,
        kawasaki_failures_before: usize,
        kawasaki_failures_after: usize,
    },
    /// Hacer pliegues estas líneas de referencia.
    FoldReferences {
        ids: Vec<ElementId>,
    },
    AddCreases {
        lines: Vec<LineView>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LineView {
    pub from: Pt,
    pub to: Pt,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fixes {
    pub fixes: Vec<FixView>,
    pub completion: Completion,
}

/// Qué pasó al buscar los pliegues que faltan.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Completion {
    /// Los vértices ya se pueden plegar uno a uno: si aun así falla, no es por un pliegue que falte.
    NotNeeded,
    /// Los propuestos son los menos posibles.
    Minimal,
    /// Ni añadiendo líneas por la rejilla se arreglan estos puntos.
    NotFound {
        points: Vec<Pt>,
    },
    /// No se terminó de buscar.
    TooExpensive,
    Unavailable {
        why: String,
    },
}

/// ¿Respeta el cálculo los montes y valles que ya hay? La misma regla que `assign_folds`: solo si
/// el dibujo trae trazos con un papel propio (cresta, bisagra…), como los archivos interpretados.
/// En los demás se calculan todos de nuevo, así que tampoco pueden estorbar aquí.
fn keeps_folds(doc: &EditorDocument) -> bool {
    let folds = doc.elements().iter().filter(|e| matches!(e.kind, ElementKind::Crease { .. }));
    structural_mode(Some(&folds.map(|e| e.info.role).collect::<Vec<_>>()))
}

fn search(
    doc: &EditorDocument,
    mut keep_going: impl FnMut() -> bool,
) -> Result<(ProposalInput, ProposalSet), ToolError> {
    let unsolvable =
        |e: &dyn std::fmt::Display| ToolError::new(ErrorCode::Unsolvable, e.to_string());
    let mut input = proposal_input(doc).map_err(|e| unsolvable(&e))?;
    if !keeps_folds(doc) {
        for role in input.roles.iter_mut().filter(|r| **r == CreaseRole::MvReal) {
            *role = CreaseRole::Free;
        }
    }
    let mut job =
        ProposalJob::new(&input.cp, &input.roles, input.lattice, ProposalParams::default())
            .map_err(|e| ToolError::new(ErrorCode::Internal, format!("{e:?}")))?;
    loop {
        if let ProposalStatus::Done(outcome) = job.step(UNITS) {
            let set = ProposalSet::new(&input, outcome);
            return Ok((input, set));
        }
        if !keep_going() {
            return Err(ToolError::new(
                ErrorCode::Timeout,
                "la búsqueda no terminó a tiempo; no se cambió nada",
            ));
        }
    }
}

/// Lo que se puede arreglar, sin tocar nada.
pub fn suggest_fixes(
    doc: &EditorDocument,
    keep_going: impl FnMut() -> bool,
) -> Result<Fixes, ToolError> {
    let (input, set) = search(doc, keep_going)?;
    let (w, h) = doc.paper_extent();
    let side = w.max(h);
    let view = |(i, p): (usize, &Proposal)| {
        let (fix, needs_snap) = match p {
            Proposal::Snap { moves, kawasaki_before, kawasaki_after } => {
                let far = moves.iter().map(|m| (m.to.0 - m.from.0).hypot(m.to.1 - m.from.1));
                let fix = Fix::SnapToGrid {
                    points: moves.len(),
                    farthest: rounded((far.fold(0.0, f64::max), 0.0), side).x,
                    kawasaki_failures_before: *kawasaki_before,
                    kawasaki_failures_after: *kawasaki_after,
                };
                (fix, false)
            }
            Proposal::PromoteReference { creases, requires_snap } => {
                let mut ids: Vec<ElementId> = creases
                    .iter()
                    .filter_map(|&c| input.owners.get(c).copied().flatten())
                    .collect();
                ids.sort_unstable();
                ids.dedup();
                (Fix::FoldReferences { ids }, *requires_snap)
            }
            Proposal::Completion { segments, requires_snap } => {
                let line = |(a, b): &_| LineView { from: rounded(*a, side), to: rounded(*b, side) };
                (Fix::AddCreases { lines: segments.iter().map(line).collect() }, *requires_snap)
            }
        };
        FixView { number: i + 1, fix, needs_snap }
    };
    let completion = match set.completion() {
        CompletionStatus::NotNeeded => Completion::NotNeeded,
        CompletionStatus::Minimal { .. } => Completion::Minimal,
        CompletionStatus::NotFound { vertices } => {
            let at = |&v: &usize| {
                let p = input.cp.vertices[v].position;
                rounded((p.x, p.y), side)
            };
            Completion::NotFound { points: vertices.iter().map(at).collect() }
        }
        CompletionStatus::TooExpensive { .. } => Completion::TooExpensive,
        CompletionStatus::Unavailable(why) => Completion::Unavailable { why: why.clone() },
    };
    Ok(Fixes { fixes: set.proposals().iter().enumerate().map(view).collect(), completion })
}

/// Lo que cambió al aceptar.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AcceptSummary {
    /// Trazos movidos por el ajuste.
    pub moved: usize,
    /// Referencias que ahora son pliegues.
    pub folded: Vec<ElementId>,
    pub added: Vec<ElementId>,
}

/// Acepta esos números de [`suggest_fixes`] sobre el MISMO documento: todos o ninguno.
pub fn accept_fixes(
    doc: &EditorDocument,
    numbers: &[usize],
    keep_going: impl FnMut() -> bool,
) -> Result<(EditorDocument, AcceptSummary), ToolError> {
    let mut wanted = numbers.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    if wanted.is_empty() {
        return Err(ToolError::invalid("numbers está vacío"));
    }
    let (_, mut set) = search(doc, keep_going)?;
    let count = set.proposals().len();
    if let Some(n) = wanted.iter().find(|n| !(1..=count).contains(*n)) {
        return Err(ToolError::new(
            ErrorCode::NotFound,
            format!("no hay arreglo {n}: suggest_fixes da {count} para este patrón"),
        ));
    }
    let mut next = doc.clone();
    let mut out = AcceptSummary::default();
    // El ajuste va siempre el primero, que es lo que necesitan los que dependen de él. Cada uno que
    // se acepta sale del conjunto y corre a los de detrás.
    for (done, number) in wanted.into_iter().enumerate() {
        match set.accept(&mut next, number - 1 - done).map_err(|e| refused(number, &e))? {
            Accepted::Snap { moved } => out.moved += moved,
            Accepted::Promoted { elements } => out.folded.extend(elements),
            Accepted::Completed { elements } => out.added.extend(elements),
        }
    }
    // Lo aceptado trae un papel propio, y con él `assign_folds` pasaría a respetar los montes y
    // valles provisionales de los demás: se queda como una línea más, sin asignar.
    if !keeps_folds(doc) {
        for id in out.folded.iter().chain(&out.added) {
            let Some(mut info) = next.element(*id).map(|e| e.info) else { continue };
            info.role = CreaseRole::default();
            next.set_stroke_info(*id, info)
                .map_err(|e| ToolError::new(ErrorCode::Internal, format!("{e:?}")))?;
        }
    }
    Ok((next, out))
}

fn refused(number: usize, e: &AcceptError) -> ToolError {
    let (code, why) = match e {
        AcceptError::RequiresSnap => {
            (ErrorCode::InvalidInput, "hay que aceptar también el ajuste a la rejilla".to_string())
        }
        AcceptError::LayerLocked | AcceptError::Promote(PromoteError::LayerLocked) => (
            ErrorCode::Locked,
            "toca una capa bloqueada u oculta: pide al usuario que la habilite".to_string(),
        ),
        AcceptError::DoesNotPlanarize(why) => {
            (ErrorCode::Unsolvable, format!("con él las líneas no cerrarían ({why})"))
        }
        other => (ErrorCode::Unsolvable, format!("{other:?}")),
    };
    ToolError::new(code, format!("arreglo {number}: {why}. No se cambió nada."))
}
