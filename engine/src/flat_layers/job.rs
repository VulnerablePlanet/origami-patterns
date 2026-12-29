// Port a Rust de Flat-Folder (https://github.com/origamimagiro/flat-folder), commit
// d50004815fb738d009e5b87b2307fbaefa717ef0. Origen: batch.js / compute.js (process_file, presolve, solve)
// y la API de alto nivel de este port (sin equivalente en el original). Ver THIRD_PARTY_NOTICES.md.
// Copyright (c) 2022 Jason S. Ku (origamimagiro). Licencia MIT; ver THIRD_PARTY_NOTICES.md.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! API de alto nivel de las capas del estado plano (F1-D): de un patrón de pliegues al
//! resultado tipado [`FlatLayers`], de una vez ([`solve_flat_layers`]) o REANUDABLE
//! ([`FlatLayerJob::step`]).
//!
//! # Propiedad de los datos
//!
//! El [`Propagator`] toma prestados el grafo y el problema; el job los POSEE y, en cada paso,
//! reconstruye el propagador con su memoria ([`PropagatorMemory`]) y la guarda al terminar.
//! Sin referencias a sí mismo, sin `Arc`, sin hilos (wasm32).
//!
//! # El resultado no depende del troceo
//!
//! Cada fase cuenta sus unidades de trabajo (las atómicas, una; el overlay, una por barrido del `eps`, más dos; la asignación inicial, una
//! por variable; la búsqueda, una por propagación) y `step(1)` repetido da lo MISMO, bit a
//! bit, que `step(u64::MAX)`.

use crate::cp::CreasePattern;
use crate::flat_diagnosis::{
    convexify, diagnose_flat, flat_frame, DiagnoseConfig, FlatDiagnosis, FlatFrame, FlatIssue,
};
use crate::flat_layers::constraints::{ConstraintError, TransitivityCount};
use crate::flat_layers::overlay::OverlayError;
use crate::flat_layers::solver::{
    marks_of_cp, seed_assignment, ComponentSolutions, EdgeMark, Grouping, GuessStatus,
    InitialAssignment, InitialStatus, LayerProblem, LayerSearch, PrepareError, Propagator,
    PropagatorMemory, SearchError, SolverError, Unsatisfiable,
};
use crate::flat_layers::state::{LayerState, StateError};
use crate::flat_layers::{FlatInput, OverlayBuilder, OverlayGraph, OverlayStats};

/// Tope por defecto de la búsqueda: propagaciones POR COMPONENTE (una unidad = una propagación),
/// fijado con la medición de F1-E (`sdd/estado-plano-con-capas/thresholds`).
///
/// MEDIDO sobre 584 ejemplos locales de Flat-Folder (<= 3000 caras, primer estado): ninguno
/// necesita más de 63 propagaciones (p99: 17). Una propagación cuesta de mediana 41 µs (p90 189
/// µs) hasta 400 caras y 4.7 ms en el patrón mayor medido (1428 caras, 216164 variables): el tope
/// acota la búsqueda a unos 4.7 s nativos en ese peor caso medido (y a ~40 ms en el típico).
/// Es un margen de 16x sobre el máximo observado. Determinista: cuenta unidades, nunca tiempo.
pub const DEFAULT_WORK_CAP: u64 = 1_000;

/// Variables que se agrupan entre pausa y pausa de [`LayerPhase::Components`].
const COMPONENTS_SLICE: usize = 256;

/// Parámetros de [`solve_flat_layers`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerParams {
    /// Estados que se buscan por componente (1 = el primero; más = «todos los estados» con tope).
    pub max_states: usize,
    /// Tope de propagaciones POR COMPONENTE. Por defecto `Some(DEFAULT_WORK_CAP)`; `None` =
    /// sin tope (hay que pedirlo: [`LayerParams::without_cap`]).
    pub work_cap: Option<u64>,
    /// Tolerancia relativa del diagnóstico plano (× diámetro del papel).
    pub rel_tolerance: f64,
    /// Modo CONTEO ([`LayerSearch::counting`]): `Some(n)` = tras la primera solución de una
    /// componente, a lo sumo `n` propagaciones más buscando otras, y agotar ese presupuesto o el
    /// tope con una solución ya hallada no es `TooHard`. `None` (por defecto) = la enumeración
    /// estricta de siempre.
    pub count_extra: Option<u64>,
}

impl Default for LayerParams {
    fn default() -> Self {
        LayerParams {
            max_states: 1,
            work_cap: Some(DEFAULT_WORK_CAP),
            rel_tolerance: DiagnoseConfig::default().rel_tolerance,
            count_extra: None,
        }
    }
}

impl LayerParams {
    /// Los mismos parámetros SIN tope de trabajo (la búsqueda puede no terminar nunca en un
    /// patrón explosivo: solo para oráculos y mediciones).
    pub fn without_cap(self) -> LayerParams {
        LayerParams { work_cap: None, ..self }
    }
}

/// Las cifras del CSV de Flat-Folder, más las del grafo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerStats {
    pub overlay: OverlayStats,
    pub variables: usize,
    pub taco_taco: usize,
    pub taco_tortilla: usize,
    pub tortilla_tortilla: usize,
    pub transitivity: TransitivityCount,
    /// Componentes, la 0 (lo asignado) incluida: la columna `components` del CSV.
    pub components: usize,
}

/// Un resultado con estado: el primero de todos y la forma de llegar a los demás.
#[derive(Debug, Clone, PartialEq)]
pub struct SolvedLayers {
    /// El primer estado (la primera solución de cada componente).
    pub state: LayerState,
    /// Las soluciones por componente.
    pub solution: ComponentSolutions,
    pub stats: LayerStats,
    graph: OverlayGraph,
    input: FlatInput,
    bf: Vec<u64>,
}

impl SolvedLayers {
    /// La entrada sobre la que se resolvió: el patrón YA convexificado y desarrollado (puede
    /// tener más aristas y caras que el original). Es la que casa con [`SolvedLayers::graph`].
    pub fn input(&self) -> &FlatInput {
        &self.input
    }

    /// El grafo de solapamiento del estado.
    pub fn graph(&self) -> &OverlayGraph {
        &self.graph
    }

    /// `BF`: las claves de par de las variables (el índice de una variable es su posición); es
    /// la numeración de [`ComponentSolutions::components`].
    pub fn variables(&self) -> &[u64] {
        &self.bf
    }

    /// Estados plegados = producto de las soluciones por componente (saturado).
    pub fn states(&self) -> u128 {
        self.solution.state_count()
    }

    /// El estado que toma la solución `choice[i]` de cada componente.
    pub fn state_at(&self, choice: &[usize]) -> Result<LayerState, StateError> {
        let a = self.solution.assignment(choice, self.bf.len()).ok_or(StateError::BadInput)?;
        LayerState::from_assignment(&self.graph, &self.bf, &a)
    }
}

/// Por qué no hay estado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsatisfiability {
    /// Una restricción que ninguna asignación cumple, con las caras que lo explican.
    Constraint(Unsatisfiable),
    /// Una componente sin solución (`faces` = las caras de sus variables).
    Component { component: usize, faces: Vec<u32> },
}

/// Resultado de las capas: nunca un orden inventado ni parcial.
#[derive(Debug, Clone, PartialEq)]
pub enum FlatLayers {
    Solved(Box<SolvedLayers>),
    Unsatisfiable(Unsatisfiability),
    /// El tope de trabajo se agotó en la componente `component` (de `size` variables) tras
    /// `explored` propagaciones, con `found` soluciones ya halladas.
    TooHard {
        component: usize,
        size: usize,
        explored: u64,
        found: usize,
    },
}

/// Errores previos a las capas y de entrada (nunca un pánico).
#[derive(Debug, Clone)]
pub enum LayerError {
    /// El papel no tiene estado plano desarrollable (holonomía, ciclos, caras mal formadas).
    NotFlat(Box<FlatDiagnosis>),
    /// Un vértice cae en dos sitios según la cara desde la que se desarrolle (pellizco).
    NotIsometric {
        vertex: usize,
        distance: f64,
    },
    /// Una cara no convexa que no se puede partir.
    NonConvexFace {
        face: usize,
    },
    Overlay(OverlayError),
    Constraints(ConstraintError),
    Solver(SolverError),
    State(StateError),
}

/// Fases del job, en orden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LayerPhase {
    Overlay,
    Problem,
    Seed,
    InitialAssignment,
    Components,
    Search,
}

/// Estado de [`FlatLayerJob::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    /// Quedan fases por hacer; `units_done` son las unidades gastadas en total (monótono).
    Running { phase: LayerPhase, units_done: u64 },
    /// Terminó: el resultado está en [`FlatLayerJob::result`].
    Done,
}

/// El cálculo de las capas como máquina de estados reanudable.
pub struct FlatLayerJob {
    params: LayerParams,
    input: FlatInput,
    marks: Vec<EdgeMark>,
    flipped: Vec<bool>,
    phase: LayerPhase,
    units_done: u64,
    overlay: Option<OverlayBuilder>,
    graph: Option<OverlayGraph>,
    problem: Option<LayerProblem>,
    memory: Option<PropagatorMemory>,
    ia: Option<InitialAssignment>,
    assignment: Option<Vec<u8>>,
    trans: Option<TransitivityCount>,
    grouping: Option<Grouping>,
    components: Option<usize>,
    search: Option<LayerSearch>,
    result: Option<Result<FlatLayers, LayerError>>,
}

impl FlatLayerJob {
    /// F0 (convexificar y desarrollar el estado plano) y el arranque del job.
    ///
    /// Los hallazgos de F0 que impiden el desarrollo salen como [`LayerError`] (`NotIsometric`,
    /// `NonConvexFace`, `NotFlat` con el diagnóstico completo). `LocalFlatFold` NO lo impide:
    /// lo decide la búsqueda y sale como `Unsatisfiable`.
    pub fn new(cp: &CreasePattern, params: LayerParams) -> Result<FlatLayerJob, LayerError> {
        let cfg = DiagnoseConfig { rel_tolerance: params.rel_tolerance, ..Default::default() };
        let cp = match convexify(cp, params.rel_tolerance) {
            Ok(cp) => cp,
            Err(FlatIssue::NonConvexFace { face }) => {
                return Err(LayerError::NonConvexFace { face });
            }
            Err(_) => {
                return Err(LayerError::NotFlat(Box::new(diagnose_flat(cp, &cfg))));
            }
        };
        let frame: FlatFrame = match flat_frame(&cp, params.rel_tolerance) {
            Ok(frame) => frame,
            Err(diagnosis) => {
                let isometry = diagnosis.issues.iter().find_map(|i| match i {
                    FlatIssue::NotIsometric { vertex, distance } => Some((*vertex, *distance)),
                    _ => None,
                });
                return Err(match isometry {
                    Some((vertex, distance)) => LayerError::NotIsometric { vertex, distance },
                    None => LayerError::NotFlat(Box::new(diagnosis)),
                });
            }
        };
        Ok(FlatLayerJob::from_input(
            FlatInput::from_cp(&cp, &frame),
            marks_of_cp(&cp),
            frame.face_flipped.clone(),
            params,
        ))
    }

    /// Arranca desde una entrada ya preparada: posiciones plegadas, marcas por arista y volteo
    /// por cara (la frontera «inyectable» del port).
    pub fn from_input(
        input: FlatInput,
        marks: Vec<EdgeMark>,
        flipped: Vec<bool>,
        params: LayerParams,
    ) -> FlatLayerJob {
        FlatLayerJob {
            params,
            input,
            marks,
            flipped,
            phase: LayerPhase::Overlay,
            units_done: 0,
            overlay: None,
            graph: None,
            problem: None,
            memory: None,
            ia: None,
            assignment: None,
            trans: None,
            grouping: None,
            components: None,
            search: None,
            result: None,
        }
    }

    /// Fase en curso.
    pub fn phase(&self) -> LayerPhase {
        self.phase
    }

    /// Unidades de trabajo gastadas en total.
    pub fn units_done(&self) -> u64 {
        self.units_done
    }

    fn finish(&mut self, r: Result<FlatLayers, LayerError>) {
        self.result = Some(r);
    }

    /// Avanza hasta `max_units` unidades de trabajo (mínimo 1): las fases atómicas (grafo,
    /// problema, semilla, componentes) cuestan una unidad; la asignación inicial, una por
    /// variable procesada; la búsqueda, una por propagación.
    pub fn step(&mut self, max_units: u64) -> JobStatus {
        let mut budget = max_units.max(1);
        loop {
            if self.result.is_some() {
                return JobStatus::Done;
            }
            let used = match self.phase {
                LayerPhase::Overlay => self.do_overlay(),
                LayerPhase::Problem => self.do_problem(),
                LayerPhase::Seed => self.do_seed(),
                LayerPhase::InitialAssignment => self.do_initial(budget),
                LayerPhase::Components => match self.do_components() {
                    // A mitad: se devuelve el turno, sin gastar.
                    0 => {
                        return JobStatus::Running {
                            phase: self.phase,
                            units_done: self.units_done,
                        }
                    }
                    used => used,
                },
                LayerPhase::Search => self.do_search(budget),
            };
            self.units_done += used;
            budget = budget.saturating_sub(used);
            if self.result.is_some() {
                return JobStatus::Done;
            }
            if budget == 0 {
                return JobStatus::Running { phase: self.phase, units_done: self.units_done };
            }
        }
    }

    /// UNA unidad del overlay (un barrido del `eps`, las celdas o las caras por celda): el
    /// grafo sale idéntico al de `build_overlay`, pero ningún paso cuesta más que un barrido.
    fn do_overlay(&mut self) -> u64 {
        if self.overlay.is_none() {
            match OverlayBuilder::new(&self.input) {
                Ok(b) => self.overlay = Some(b),
                Err(e) => {
                    self.finish(Err(LayerError::Overlay(e)));
                    return 1;
                }
            }
        }
        let Some(builder) = self.overlay.as_mut() else {
            self.finish(Err(LayerError::Solver(SolverError::BadInput)));
            return 1;
        };
        match builder.step() {
            Ok(None) => {}
            Ok(Some(g)) => {
                self.overlay = None;
                self.graph = Some(g);
                self.phase = LayerPhase::Problem;
            }
            Err(e) => self.finish(Err(LayerError::Overlay(e))),
        }
        1
    }

    fn do_problem(&mut self) -> u64 {
        let Some(g) = self.graph.as_ref() else {
            self.finish(Err(LayerError::Solver(SolverError::BadInput)));
            return 1;
        };
        match LayerProblem::build(g) {
            Ok(p) => {
                self.problem = Some(p);
                self.phase = LayerPhase::Seed;
            }
            Err(e) => self.finish(Err(LayerError::Constraints(e))),
        }
        1
    }

    fn do_seed(&mut self) -> u64 {
        let (Some(g), Some(p)) = (self.graph.as_ref(), self.problem.as_ref()) else {
            self.finish(Err(LayerError::Solver(SolverError::BadInput)));
            return 1;
        };
        match seed_assignment(g, p, &self.marks, &self.flipped) {
            Ok(ba0) => {
                self.memory = Some(PropagatorMemory::new(g));
                self.ia = Some(InitialAssignment::new(ba0));
                self.phase = LayerPhase::InitialAssignment;
            }
            Err(e) => self.finish(Err(LayerError::Solver(e))),
        }
        1
    }

    fn do_initial(&mut self, budget: u64) -> u64 {
        let (Some(g), Some(p), Some(mem), Some(ia)) =
            (self.graph.as_ref(), self.problem.as_ref(), self.memory.take(), self.ia.as_mut())
        else {
            self.finish(Err(LayerError::Solver(SolverError::BadInput)));
            return 1;
        };
        let mut pr = Propagator::resume(g, p, mem);
        let before = ia.units();
        let r = ia.step(&mut pr, budget);
        let used = ia.units() - before;
        self.memory = Some(pr.suspend());
        match r {
            Ok(InitialStatus::Running) => {}
            Ok(InitialStatus::Done) => self.phase = LayerPhase::Components,
            Err(PrepareError::Unsatisfiable(u)) => {
                self.finish(Ok(FlatLayers::Unsatisfiable(Unsatisfiability::Constraint(u))));
            }
            Err(PrepareError::Solver(e)) => self.finish(Err(LayerError::Solver(e))),
            Err(PrepareError::Constraints(e)) => self.finish(Err(LayerError::Constraints(e))),
        }
        used
    }

    /// Una unidad en total, la gasta al terminar: 0 = falta. En un patrón muy grueso dura segundos.
    fn do_components(&mut self) -> u64 {
        let (Some(g), Some(p), Some(mem), Some(ia)) =
            (self.graph.as_ref(), self.problem.as_ref(), self.memory.take(), self.ia.as_ref())
        else {
            self.finish(Err(LayerError::Solver(SolverError::BadInput)));
            return 1;
        };
        let grouping = self.grouping.get_or_insert_with(|| Grouping::new(ia.assignment()));
        let mut pr = Propagator::resume(g, p, mem);
        let done = grouping.step(&mut pr, ia.assignment(), COMPONENTS_SLICE);
        let trans = pr.trans();
        self.memory = Some(pr.suspend());
        match done {
            Ok(false) => return 0,
            Err(e) => self.finish(Err(LayerError::Solver(e))),
            Ok(true) => {
                let (Some(grouping), Some(ia)) = (self.grouping.take(), self.ia.take()) else {
                    self.finish(Err(LayerError::Solver(SolverError::BadInput)));
                    return 1;
                };
                let (components, ba) = (grouping.into_components(), ia.into_assignment());
                self.trans = Some(trans);
                self.components = Some(components.len());
                let search = LayerSearch::new(
                    components,
                    ba.clone(),
                    self.params.max_states,
                    self.params.work_cap,
                );
                self.search = Some(match self.params.count_extra {
                    Some(extra) => search.counting(extra),
                    None => search,
                });
                self.assignment = Some(ba);
                self.phase = LayerPhase::Search;
            }
        }
        1
    }

    fn do_search(&mut self, budget: u64) -> u64 {
        let (Some(g), Some(p), Some(mem), Some(search)) =
            (self.graph.as_ref(), self.problem.as_ref(), self.memory.take(), self.search.as_mut())
        else {
            self.finish(Err(LayerError::Solver(SolverError::BadInput)));
            return 1;
        };
        let mut pr = Propagator::resume(g, p, mem);
        let before = search.units();
        let r = search.step(&mut pr, budget);
        let used = search.units() - before;
        self.memory = Some(pr.suspend());
        match r {
            Ok(GuessStatus::Running) => {}
            Ok(GuessStatus::Done) => {
                let r = self.solved();
                self.finish(r);
            }
            Err(SearchError::Solver(e)) => self.finish(Err(LayerError::Solver(e))),
            Err(SearchError::Unsatisfiable { component, faces }) => {
                self.finish(Ok(FlatLayers::Unsatisfiable(Unsatisfiability::Component {
                    component,
                    faces,
                })));
            }
            Err(SearchError::TooHard { component, size, explored, found }) => {
                self.finish(Ok(FlatLayers::TooHard { component, size, explored, found }));
            }
        }
        used
    }

    /// El resultado con estado: el primer estado y las soluciones por componente.
    fn solved(&mut self) -> Result<FlatLayers, LayerError> {
        let (Some(graph), Some(problem), Some(search), Some(trans), Some(components)) = (
            self.graph.take(),
            self.problem.take(),
            self.search.take(),
            self.trans.take(),
            self.components.take(),
        ) else {
            return Err(LayerError::Solver(SolverError::BadInput));
        };
        let solution = search.into_solutions();
        let first = solution
            .assignment(&vec![0; solution.solutions.len()], problem.bf.len())
            .ok_or(LayerError::State(StateError::BadInput))?;
        let state =
            LayerState::from_assignment(&graph, &problem.bf, &first).map_err(LayerError::State)?;
        let counts = problem.constraints.counts();
        let stats = LayerStats {
            overlay: graph.stats(&self.input),
            variables: problem.bf.len(),
            taco_taco: counts.taco_taco,
            taco_tortilla: counts.taco_tortilla,
            tortilla_tortilla: counts.tortilla_tortilla,
            transitivity: trans,
            components,
        };
        Ok(FlatLayers::Solved(Box::new(SolvedLayers {
            state,
            solution,
            stats,
            graph,
            input: self.input.clone(),
            bf: problem.bf,
        })))
    }

    /// El resultado, si ya terminó.
    pub fn result(&self) -> Option<&Result<FlatLayers, LayerError>> {
        self.result.as_ref()
    }

    /// Consume el job y da el resultado (`None` si no terminó).
    pub fn into_result(self) -> Option<Result<FlatLayers, LayerError>> {
        self.result
    }
}

/// Todo de una vez: `FlatLayerJob::new` + `step(u64::MAX)`.
pub fn solve_flat_layers(
    cp: &CreasePattern,
    params: &LayerParams,
) -> Result<FlatLayers, LayerError> {
    let mut job = FlatLayerJob::new(cp, *params)?;
    while job.step(u64::MAX) != JobStatus::Done {}
    job.into_result().unwrap_or(Err(LayerError::Solver(SolverError::BadInput)))
}
