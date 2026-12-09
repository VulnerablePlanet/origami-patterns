//! Cálculo automático de montes y valles: dado un patrón con parte de sus pliegues FIJADOS y el
//! resto LIBRES, busca una asignación monte/valle con la que el patrón pliega plano CON un orden
//! de capas válido (no solo Maekawa en cada vértice).
//!
//! # Cómo
//!
//! Es el camino de Flat-Folder para patrones sin asignar, sobre las piezas que el motor ya tiene:
//!
//! 1. El estado plano (posición plegada de cada vértice y volteo de cada cara) NO depende de qué
//!    pliegue es monte y cuál valle: cada pliegue refleja. Se desarrolla con
//!    [`flat_frame`](crate::flat_diagnosis::flat_frame) tratando los libres como pliegues.
//! 2. El resolvedor de capas ([`FlatLayerJob::from_input`]) arranca con los pliegues libres
//!    marcados [`EdgeMark::Other`]: la semilla no los fija y la búsqueda decide el orden de sus
//!    dos caras.
//! 3. La asignación se LEE del orden de capas (la inversa exacta de la semilla): qué cara queda
//!    encima a cada lado del pliegue, y si la cara está volteada.
//!
//! # Requisito previo
//!
//! Kawasaki (y grado par) en todos los vértices interiores: si el desarrollo plano no cierra, no
//! existe ninguna asignación y NO se busca; sale [`AssignOutcome::NotFlat`] con los vértices. La
//! tolerancia es la del diagnóstico plano ([`HOLONOMY_REL_TOLERANCE`]): NO absorbe el ruido de un
//! dibujo con pocos decimales (un residuo de 1e-3 rad es cuatro órdenes mayor).
//!
//! # Coste
//!
//! El problema es NP-duro. La búsqueda tiene un tope de propagaciones POR COMPONENTE
//! ([`DEFAULT_ASSIGN_WORK_CAP`], determinista: cuenta unidades, nunca tiempo) y, si se agota,
//! el veredicto es [`AssignOutcome::TooExpensive`]. El job es reanudable ([`MvAssignJob::step`]),
//! sin hilos ni reloj (wasm32): quien lo llama marca el ritmo, enseña el progreso y cancela
//! dejando de llamar.

use crate::cp::{CreaseAssignment, CreasePattern};
use crate::flat_diagnosis::{
    convexify, diagnose_flat, DiagnoseConfig, FlatDiagnosis, FlatIssue, HOLONOMY_REL_TOLERANCE,
};
use crate::flat_fold::FlatFoldViolationKind;
use crate::flat_layers::job::{
    FlatLayerJob, FlatLayers, JobStatus, LayerError, LayerParams, LayerPhase, SolvedLayers,
    Unsatisfiability,
};
use crate::flat_layers::solver::{marks_of_cp, ComponentSolutions, EdgeMark, SolverError};
use crate::flat_layers::variables::variable_index;
use crate::flat_layers::FlatInput;

/// Tope por defecto de la búsqueda, en propagaciones POR COMPONENTE.
///
/// MEDIDO (motor optimizado, todos los pliegues libres): el corpus que se resuelve necesita a lo
/// sumo ~300 (waterbomb 5: 310 unidades en total; Bookman 202; GenericMan16 75; grulla 40). Con
/// pliegues libres una propagación cuesta mucho más que con la asignación dada y crece con la
/// profundidad: hutao (52 524 variables en una componente) se rinde en 2,3 s con 100, 28 s con
/// 400 y 88 s con 1000. 400 deja margen al corpus y acota la espera de un patrón inabarcable; quien
/// quiera insistir pide más con [`AssignParams::work_cap`].
pub const DEFAULT_ASSIGN_WORK_CAP: u64 = 400;

/// Parámetros de [`MvAssignJob`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AssignParams {
    /// Tope de propagaciones por componente (`None` = sin tope: solo para mediciones).
    pub work_cap: Option<u64>,
    /// Tolerancia relativa del desarrollo plano (× diámetro del papel).
    pub rel_tolerance: f64,
}

impl Default for AssignParams {
    fn default() -> Self {
        AssignParams {
            work_cap: Some(DEFAULT_ASSIGN_WORK_CAP),
            rel_tolerance: HOLONOMY_REL_TOLERANCE,
        }
    }
}

/// Cuántas asignaciones monte/valle DISTINTAS de los pliegues libres se han visto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SolutionCount {
    /// Las vistas (saturado). Sin pliegues fijados, el volteo global cuenta: son al menos 2.
    pub distinct: u64,
    /// `true` = son TODAS (la enumeración se agotó); `false` = puede haber más.
    pub exact: bool,
}

/// La asignación encontrada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assigned {
    /// Una asignación por pliegue del patrón de entrada (los que no eran libres, tal cual).
    pub assignment: Vec<CreaseAssignment>,
    /// Pliegues libres (los que se calcularon).
    pub free: usize,
    /// Pliegues monte/valle que se respetaron.
    pub pinned: usize,
    /// Montes y valles entre los libres.
    pub mountains: usize,
    pub valleys: usize,
    pub solutions: SolutionCount,
}

/// Resultado del cálculo.
#[derive(Debug, Clone)]
pub enum AssignOutcome {
    Assigned(Assigned),
    /// No hay ningún pliegue libre que calcular.
    NothingFree,
    /// El dibujo no pliega plano con NINGUNA asignación (Kawasaki, grado impar, papel mal
    /// formado): no se buscó. Los hallazgos son del patrón convexificado.
    NotFlat(Box<FlatDiagnosis>),
    /// Vértices cuyos pliegues están TODOS fijados y no pliegan plano por sí solos: no se buscó.
    PinnedVertices(Vec<FlatIssue>),
    /// Ninguna asignación de los libres es compatible con los fijados (o con las capas).
    Unsatisfiable(Unsatisfiability),
    /// El tope de trabajo se agotó en la componente `component` (de `size` variables).
    TooExpensive {
        component: usize,
        size: usize,
        explored: u64,
    },
    Failed(LayerError),
}

/// Estado de [`MvAssignJob::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignStatus {
    Running { phase: LayerPhase, units_done: u64 },
    Done,
}

/// Estados que se piden por componente para contar soluciones distintas: bastan para decir
/// «única», «solo el volteo» o «hay más».
const COUNT_STATES: usize = 4;

/// Propagaciones que se gastan, como mucho, en buscar más soluciones de una componente tras la
/// primera (el conteo es un extra: nunca encarece de forma apreciable la respuesta).
const COUNT_EXTRA: u64 = 64;

/// Lo que hace falta para leer la asignación al terminar las capas.
struct Search {
    job: Box<FlatLayerJob>,
    /// Volteo de cada cara del convexificado.
    flipped: Vec<bool>,
}

/// El cálculo como máquina de estados reanudable.
pub struct MvAssignJob {
    /// Asignación de entrada, una por pliegue del patrón de entrada.
    input: Vec<CreaseAssignment>,
    /// Pliegues LIBRES (ya filtrados: solo monte/valle).
    free: Vec<bool>,
    pinned: usize,
    convex: Option<CreasePattern>,
    search: Option<Search>,
    units: u64,
    outcome: Option<AssignOutcome>,
}

/// ¿La causa de un fallo local NO depende de qué pliegue es monte y cuál valle?
fn assignment_independent(kind: &FlatFoldViolationKind) -> bool {
    matches!(
        kind,
        FlatFoldViolationKind::VertexOutOfRange
            | FlatFoldViolationKind::DegenerateGeometry { .. }
            | FlatFoldViolationKind::BorderCreaseAtInteriorVertex { .. }
            | FlatFoldViolationKind::DegreeNotFoldable { .. }
            | FlatFoldViolationKind::Kawasaki { .. }
    )
}

impl MvAssignJob {
    /// `free[i]` = el pliegue `i` de `cp` se recalcula (solo cuenta en los monte/valle); los
    /// demás monte/valle quedan FIJADOS.
    pub fn new(cp: &CreasePattern, free: &[bool], params: AssignParams) -> MvAssignJob {
        Self::build(cp, free, params, false)
    }

    /// Como [`MvAssignJob::new`] con TODOS los pliegues fijados, pero SIN el atajo
    /// `NothingFree`: comprueba que la asignación dada tiene un orden de capas (`Assigned` con
    /// `free = 0`), o dice por qué no (`Unsatisfiable`, `PinnedVertices`, `TooExpensive`...).
    pub(crate) fn new_checking(cp: &CreasePattern, params: AssignParams) -> MvAssignJob {
        Self::build(cp, &vec![false; cp.creases.len()], params, true)
    }

    fn build(
        cp: &CreasePattern,
        free: &[bool],
        params: AssignParams,
        check_when_nothing_free: bool,
    ) -> MvAssignJob {
        let mut job = MvAssignJob {
            input: cp.creases.iter().map(|c| c.assignment).collect(),
            free: Vec::new(),
            pinned: 0,
            convex: None,
            search: None,
            units: 0,
            outcome: None,
        };
        if free.len() != cp.creases.len() {
            job.outcome = Some(AssignOutcome::Failed(LayerError::Solver(SolverError::BadInput)));
            return job;
        }
        job.free = cp.creases.iter().zip(free).map(|(c, &f)| f && c.assignment.is_fold()).collect();
        job.pinned =
            cp.creases.iter().zip(&job.free).filter(|(c, &f)| c.assignment.is_fold() && !f).count();
        if !check_when_nothing_free && !job.free.iter().any(|&f| f) {
            job.outcome = Some(AssignOutcome::NothingFree);
            return job;
        }
        // El desarrollo plano no depende de monte/valle: los libres se rellenan con una
        // asignación cualquiera (monte) solo para que cuenten como pliegues.
        let mut work = cp.clone();
        for (c, &f) in work.creases.iter_mut().zip(&job.free) {
            if f {
                c.assignment = CreaseAssignment::Mountain;
            }
        }
        let cfg = DiagnoseConfig { rel_tolerance: params.rel_tolerance, ..Default::default() };
        let convex = match convexify(&work, params.rel_tolerance) {
            Ok(convex) => convex,
            Err(FlatIssue::NonConvexFace { face }) => {
                job.outcome = Some(AssignOutcome::Failed(LayerError::NonConvexFace { face }));
                return job;
            }
            Err(_) => {
                let d = diagnose_flat(&work, &cfg);
                job.outcome = Some(AssignOutcome::NotFlat(Box::new(job.geometric(d, &work))));
                return job;
            }
        };
        let diagnosis = diagnose_flat(&convex, &cfg);
        let Some(frame) = diagnosis.frame.clone() else {
            let isometry = diagnosis.issues.iter().find_map(|i| match i {
                FlatIssue::NotIsometric { vertex, distance } => Some((*vertex, *distance)),
                _ => None,
            });
            job.outcome = Some(match isometry {
                Some((vertex, distance)) => {
                    AssignOutcome::Failed(LayerError::NotIsometric { vertex, distance })
                }
                None => AssignOutcome::NotFlat(Box::new(job.geometric(diagnosis, &convex))),
            });
            job.convex = Some(convex);
            return job;
        };
        // Con desarrollo: lo único que impide buscar es un fallo local que no dependa del
        // relleno (un vértice con TODOS sus pliegues fijados, o una causa geométrica).
        let local = job.geometric(diagnosis, &convex).issues;
        let local: Vec<FlatIssue> =
            local.into_iter().filter(|i| matches!(i, FlatIssue::LocalFlatFold { .. })).collect();
        if !local.is_empty() {
            job.outcome = Some(AssignOutcome::PinnedVertices(local));
            job.convex = Some(convex);
            return job;
        }
        let mut marks = marks_of_cp(&convex);
        for (mark, &f) in marks.iter_mut().zip(&job.free) {
            if f {
                *mark = EdgeMark::Other;
            }
        }
        let layers = LayerParams {
            max_states: COUNT_STATES,
            work_cap: params.work_cap,
            rel_tolerance: params.rel_tolerance,
            count_extra: Some(COUNT_EXTRA),
        };
        job.search = Some(Search {
            job: Box::new(FlatLayerJob::from_input(
                FlatInput::from_cp(&convex, &frame),
                marks,
                frame.face_flipped.clone(),
                layers,
            )),
            flipped: frame.face_flipped,
        });
        job.convex = Some(convex);
        job
    }

    /// El diagnóstico sin los fallos locales que son un artefacto del RELLENO de los pliegues
    /// libres: se conservan los de causa geométrica (grado, Kawasaki, patrón mal modelado) y los
    /// de un vértice con todos sus pliegues fijados. `cp` es el patrón diagnosticado (sus
    /// primeros pliegues son los de la entrada).
    fn geometric(&self, mut d: FlatDiagnosis, cp: &CreasePattern) -> FlatDiagnosis {
        let mut touches_free = vec![false; cp.vertices.len()];
        for (c, &f) in cp.creases.iter().zip(&self.free) {
            if f {
                for v in [c.v0, c.v1] {
                    if let Some(slot) = touches_free.get_mut(v) {
                        *slot = true;
                    }
                }
            }
        }
        d.issues.retain(|i| match i {
            FlatIssue::LocalFlatFold { vertex, kind } => {
                assignment_independent(kind) || !touches_free.get(*vertex).copied().unwrap_or(false)
            }
            _ => true,
        });
        d.frame = None;
        d
    }

    /// El patrón CONVEXIFICADO sobre el que se trabaja (los índices de cara y de vértice de los
    /// fallos son los suyos; sus primeros pliegues son los de la entrada), si se pudo
    /// convexificar.
    pub fn convex_input(&self) -> Option<&CreasePattern> {
        self.convex.as_ref()
    }

    /// Unidades de trabajo gastadas (las del resolvedor de capas; monótono).
    pub fn units_done(&self) -> u64 {
        self.units
    }

    /// Avanza hasta `max_units` unidades de trabajo (las del resolvedor de capas: un barrido
    /// del overlay, una variable de la asignación inicial, una propagación de la búsqueda).
    /// El resultado NO depende de cómo se trocee.
    pub fn step(&mut self, max_units: u64) -> AssignStatus {
        if self.outcome.is_some() {
            return AssignStatus::Done;
        }
        let Some(search) = self.search.as_mut() else {
            self.outcome = Some(AssignOutcome::Failed(LayerError::Solver(SolverError::BadInput)));
            return AssignStatus::Done;
        };
        let status = search.job.step(max_units);
        self.units = search.job.units_done();
        match status {
            JobStatus::Running { phase, units_done } => AssignStatus::Running { phase, units_done },
            JobStatus::Done => {
                let outcome = match self.search.take().and_then(|s| {
                    let Search { job, flipped } = s;
                    job.into_result().map(|r| (r, flipped))
                }) {
                    Some((Ok(FlatLayers::Solved(solved)), flipped)) => {
                        match self.read(&solved, &flipped) {
                            Some(a) => AssignOutcome::Assigned(a),
                            None => {
                                AssignOutcome::Failed(LayerError::Solver(SolverError::BadInput))
                            }
                        }
                    }
                    Some((Ok(FlatLayers::Unsatisfiable(u)), _)) => AssignOutcome::Unsatisfiable(u),
                    Some((Ok(FlatLayers::TooHard { component, size, explored, .. }), _)) => {
                        AssignOutcome::TooExpensive { component, size, explored }
                    }
                    Some((Err(LayerError::NotFlat(d)), _)) => AssignOutcome::NotFlat(d),
                    Some((Err(e), _)) => AssignOutcome::Failed(e),
                    None => AssignOutcome::Failed(LayerError::Solver(SolverError::BadInput)),
                };
                self.outcome = Some(outcome);
                AssignStatus::Done
            }
        }
    }

    /// Lee la asignación del orden de capas: la inversa exacta de `seed_assignment`. Con la
    /// cara menor `f1` del pliegue SIN voltear, un monte la deja DEBAJO de la otra; volteada,
    /// encima.
    fn read(&self, solved: &SolvedLayers, flipped: &[bool]) -> Option<Assigned> {
        let graph = solved.graph();
        let bf = solved.variables();
        // Por pliegue libre: su variable y el volteo de su cara menor.
        let mut vars: Vec<(usize, usize, bool)> = Vec::new();
        for (e, _) in self.free.iter().enumerate().filter(|(_, &f)| f) {
            let (a, b) = match graph.edges_faces.get(e)?[..] {
                [a, b] => (a.min(b), a.max(b)),
                _ => return None,
            };
            vars.push((e, variable_index(bf, a, b)?, *flipped.get(a)?));
        }
        let first =
            solved.solution.assignment(&vec![0; solved.solution.solutions.len()], bf.len())?;
        let mut assignment = self.input.clone();
        for &(e, var, f1_flipped) in &vars {
            let below = *first.get(var)? == 2;
            assignment[e] = if below != f1_flipped {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            };
        }
        // Sin fijados, el volteo global es otra solución: se elige la de más valles (y, a
        // igualdad, la que deja en valle el primer pliegue libre).
        if self.pinned == 0 {
            let mountains =
                vars.iter().filter(|v| assignment[v.0] == CreaseAssignment::Mountain).count();
            let first_free = vars.first().map(|v| assignment[v.0]);
            if 2 * mountains > vars.len()
                || (2 * mountains == vars.len() && first_free == Some(CreaseAssignment::Mountain))
            {
                for &(e, _, _) in &vars {
                    assignment[e] = match assignment[e] {
                        CreaseAssignment::Mountain => CreaseAssignment::Valley,
                        _ => CreaseAssignment::Mountain,
                    };
                }
            }
        }
        let mountains =
            vars.iter().filter(|v| assignment[v.0] == CreaseAssignment::Mountain).count();
        Some(Assigned {
            assignment,
            free: vars.len(),
            pinned: self.pinned,
            mountains,
            valleys: vars.len() - mountains,
            solutions: {
                let mut count = count_solutions(&solved.solution, bf.len(), &vars);
                // Sin fijados, el volteo global (el estado al revés) siempre es otra solución,
                // aunque la enumeración acotada no haya llegado a verlo.
                if self.pinned == 0 && count.distinct < 2 {
                    count.distinct = 2;
                }
                count
            },
        })
    }

    pub fn outcome(&self) -> Option<&AssignOutcome> {
        self.outcome.as_ref()
    }

    pub fn into_outcome(self) -> Option<AssignOutcome> {
        self.outcome
    }
}

/// Asignaciones monte/valle distintas entre las soluciones halladas: por componente, cuántas
/// PROYECCIONES distintas sobre las variables de los pliegues libres (dos órdenes de capas con
/// los mismos montes y valles cuentan una vez), y el producto de todas.
fn count_solutions(
    solution: &ComponentSolutions,
    variables: usize,
    vars: &[(usize, usize, bool)],
) -> SolutionCount {
    let mut is_crease_var = vec![false; variables];
    for &(_, var, _) in vars {
        if let Some(slot) = is_crease_var.get_mut(var) {
            *slot = true;
        }
    }
    let (mut distinct, mut exact) = (1u64, true);
    for (i, (comp, sols)) in solution.components.iter().zip(&solution.solutions).enumerate() {
        let positions: Vec<usize> = comp
            .iter()
            .enumerate()
            .filter(|(_, &v)| is_crease_var.get(v).copied().unwrap_or(false))
            .map(|(k, _)| k)
            .collect();
        if i == 0 || positions.is_empty() {
            continue; // lo ya decidido, o una componente que no toca ningún pliegue libre
        }
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for sol in sols {
            let key: Vec<u8> = positions.iter().filter_map(|&k| sol.get(k).copied()).collect();
            if !seen.contains(&key) {
                seen.push(key);
            }
        }
        distinct = distinct.saturating_mul(seen.len().max(1) as u64);
        exact &= solution.complete.get(i).copied().unwrap_or(false);
    }
    SolutionCount { distinct, exact }
}

/// Todo de una vez.
pub fn assign_mountain_valley(
    cp: &CreasePattern,
    free: &[bool],
    params: AssignParams,
) -> AssignOutcome {
    let mut job = MvAssignJob::new(cp, free, params);
    while job.step(u64::MAX) != AssignStatus::Done {}
    job.into_outcome().unwrap_or(AssignOutcome::Failed(LayerError::Solver(SolverError::BadInput)))
}
