//! Fachada reanudable de la figura final: F0 → F1 → F2 (2B.5).
//!
//! [`FinalFigureJob`] encadena el diagnóstico plano y las capas (`FlatLayerJob`, F0 + F1), la
//! figura (F2) y su certificación (`certify_figure`) en UNA máquina de estados con presupuesto
//! de trabajo por paso: el cliente (F3) llama a `step` con lo que cabe en un frame y la
//! cancelación es soltar el job. El resultado NO depende del troceo (`step(1)` ≡ `step(∞)` bit a
//! bit): las unidades de F1 son las de `FlatLayerJob` (que ya lo garantiza) y F2 y la
//! certificación cuestan una unidad cada una (pasadas atómicas de 1-14 ms medidos en el corpus).
//!
//! # Los tipos impiden una figura sin capas
//!
//! La etapa de la figura solo existe con un `SolvedLayers` en la mano, y `Figure` solo sale tras
//! pasar la certificación: `Unsatisfiable`, `TooHard`, `NotFlat` y `Pinch` no llevan malla
//! (invariante I8). Un fallo sin variante propia (`NotIsometric`, cara no convexa, error de
//! construcción o de entrada) sale como `Failed`.

use crate::cp::CreasePattern;
use crate::flat_diagnosis::{convexify, flat_frame, FlatDiagnosis};
use crate::flat_figure::paper_thickness;
use crate::flat_figure::verify::certify_figure;
use crate::flat_figure::zfield::{build_flat_figure, FlatFigure, ZFieldError};
use crate::flat_layers::job::{
    FlatLayerJob, FlatLayers, JobStatus, LayerError, LayerParams, LayerPhase, LayerStats,
    SolvedLayers, Unsatisfiability,
};
use crate::flat_layers::solver::SolverError;
use crate::flat_layers::state::LayerState;

/// Parámetros de [`FinalFigureJob`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FinalFigureParams {
    /// Parámetros de las capas (F0 + F1): tope de trabajo, tolerancia plana.
    pub layers: LayerParams,
    /// Altura de un escalón. `None` = [`paper_thickness`] del patrón (el grosor del contacto
    /// de la física); `Some` lo fija a mano (tests, ancla de F4).
    pub thickness: Option<f64>,
}

/// Fases del job, en orden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FinalPhase {
    /// F0 + F1: la fase de capas que toque.
    Layers(LayerPhase),
    /// F2: z por punto, triangulación y Steiner.
    Figure,
    /// Certificación: estratos y autointersección.
    Verify,
}

/// Estado de [`FinalFigureJob::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinalStatus {
    /// Quedan fases; `units_done` son las unidades gastadas en total (monótono).
    Running { phase: FinalPhase, units_done: u64 },
    /// Terminó: el resultado está en [`FinalFigureJob::outcome`].
    Done,
}

/// La figura certificada con lo que la explica.
#[derive(Debug, Clone, PartialEq)]
pub struct FinalFigure {
    pub figure: FlatFigure,
    /// El estado de capas de la figura (para verificarla y para el ancla de F4).
    pub state: LayerState,
    pub layers: LayerStats,
    /// Volteo de cada cara del patrón CONVEXIFICADO (los índices de `triangles[..].face`): la
    /// cara quedó boca abajo en el estado plano. Sirve para pintar anverso y reverso.
    pub face_flipped: Vec<bool>,
}

/// Fallos sin variante propia en [`FinalFigureOutcome`].
#[derive(Debug, Clone)]
pub enum FinalFigureFailure {
    /// Errores previos y de entrada de F0/F1 (`NotIsometric`, `NonConvexFace`, ...).
    Layers(LayerError),
    /// Errores de la construcción de la figura (`BadThickness`, `ZInfeasible`, ...).
    Figure(ZFieldError),
}

/// Resultado del job: una figura certificada o la causa por la que no hay.
#[derive(Debug, Clone)]
pub enum FinalFigureOutcome {
    Figure(Box<FinalFigure>),
    /// El papel no tiene estado plano: el diagnóstico localiza los culpables.
    NotFlat(Box<FlatDiagnosis>),
    /// Ninguna asignación de capas cumple las restricciones.
    Unsatisfiable(Unsatisfiability),
    /// El tope de trabajo se agotó (determinista: cuenta propagaciones, no tiempo).
    TooHard {
        component: usize,
        size: usize,
        explored: u64,
        found: usize,
    },
    /// Un pellizco que arrastra un punto interior y hace que la figura se atraviese.
    Pinch {
        point: usize,
        faces: Vec<usize>,
    },
    Failed(FinalFigureFailure),
}

enum Stage {
    Layers(Box<FlatLayerJob>),
    Figure(Box<SolvedLayers>),
    Verify(Box<SolvedLayers>, Box<FlatFigure>),
    Finished,
}

/// F0 → F1 → F2 reanudable.
pub struct FinalFigureJob {
    thickness: f64,
    rel_tolerance: f64,
    /// El patrón convexificado que usan las capas y la figura (`None` si no se pudo).
    convex: Option<CreasePattern>,
    stage: Stage,
    units: u64,
    outcome: Option<FinalFigureOutcome>,
}

fn from_layer_error(e: LayerError) -> FinalFigureOutcome {
    match e {
        LayerError::NotFlat(d) => FinalFigureOutcome::NotFlat(d),
        other => FinalFigureOutcome::Failed(FinalFigureFailure::Layers(other)),
    }
}

fn from_figure_error(e: ZFieldError) -> FinalFigureOutcome {
    match e {
        ZFieldError::Pinch { point, faces } => FinalFigureOutcome::Pinch { point, faces },
        other => FinalFigureOutcome::Failed(FinalFigureFailure::Figure(other)),
    }
}

impl FinalFigureJob {
    /// Arranca el job. Un grosor inválido o un error previo de F0 dejan el resultado listo sin
    /// gastar trabajo (el primer `step` ya devuelve `Done`).
    pub fn new(cp: &CreasePattern, params: FinalFigureParams) -> FinalFigureJob {
        let thickness = params.thickness.unwrap_or_else(|| paper_thickness(cp));
        let mut job = FinalFigureJob {
            thickness,
            rel_tolerance: params.layers.rel_tolerance,
            convex: convexify(cp, params.layers.rel_tolerance).ok(),
            stage: Stage::Finished,
            units: 0,
            outcome: None,
        };
        if !(thickness.is_finite() && thickness > 0.0) {
            job.outcome = Some(from_figure_error(ZFieldError::BadThickness));
            return job;
        }
        match FlatLayerJob::new(cp, params.layers) {
            Ok(layers) => job.stage = Stage::Layers(Box::new(layers)),
            Err(e) => job.outcome = Some(from_layer_error(e)),
        }
        job
    }

    /// El patrón CONVEXIFICADO sobre el que trabajan las capas y la figura: los índices de cara
    /// de la figura y de `Unsatisfiability` son los suyos (trampa #2387). Disponible desde el
    /// arranque; `None` si el patrón no se pudo convexificar (entonces el resultado es un fallo
    /// previo y no lleva índices que resolver).
    pub fn convex_input(&self) -> Option<&CreasePattern> {
        self.convex.as_ref()
    }

    /// La fase en curso (`None` si ya terminó).
    pub fn phase(&self) -> Option<FinalPhase> {
        match &self.stage {
            Stage::Layers(j) => Some(FinalPhase::Layers(j.phase())),
            Stage::Figure(_) => Some(FinalPhase::Figure),
            Stage::Verify(..) => Some(FinalPhase::Verify),
            Stage::Finished => None,
        }
    }

    /// Unidades de trabajo gastadas en total.
    pub fn units_done(&self) -> u64 {
        self.units
    }

    fn running(&self) -> FinalStatus {
        match self.phase() {
            Some(phase) if self.outcome.is_none() => {
                FinalStatus::Running { phase, units_done: self.units }
            }
            _ => FinalStatus::Done,
        }
    }

    fn finish(&mut self, outcome: FinalFigureOutcome) {
        self.stage = Stage::Finished;
        self.outcome = Some(outcome);
    }

    /// Avanza hasta `max_units` unidades (mínimo 1). Las de las capas son las de
    /// `FlatLayerJob`; la figura y la certificación cuestan una cada una.
    pub fn step(&mut self, max_units: u64) -> FinalStatus {
        let mut budget = max_units.max(1);
        loop {
            if self.outcome.is_some() {
                return FinalStatus::Done;
            }
            match std::mem::replace(&mut self.stage, Stage::Finished) {
                Stage::Layers(mut job) => {
                    let before = job.units_done();
                    let status = job.step(budget);
                    let used = job.units_done().saturating_sub(before);
                    self.units += used;
                    budget = budget.saturating_sub(used);
                    if status != JobStatus::Done {
                        self.stage = Stage::Layers(job);
                        return self.running();
                    }
                    match job.into_result() {
                        Some(Ok(FlatLayers::Solved(s))) => self.stage = Stage::Figure(s),
                        Some(Ok(FlatLayers::Unsatisfiable(u))) => {
                            self.finish(FinalFigureOutcome::Unsatisfiable(u));
                        }
                        Some(Ok(FlatLayers::TooHard { component, size, explored, found })) => {
                            self.finish(FinalFigureOutcome::TooHard {
                                component,
                                size,
                                explored,
                                found,
                            });
                        }
                        Some(Err(e)) => self.finish(from_layer_error(e)),
                        None => {
                            self.finish(from_layer_error(LayerError::Solver(SolverError::BadInput)))
                        }
                    }
                }
                Stage::Figure(solved) => {
                    self.units += 1;
                    budget = budget.saturating_sub(1);
                    match build_flat_figure(
                        solved.input(),
                        solved.graph(),
                        &solved.state,
                        self.thickness,
                    ) {
                        Ok(fig) => self.stage = Stage::Verify(solved, Box::new(fig)),
                        Err(e) => self.finish(from_figure_error(e)),
                    }
                }
                Stage::Verify(solved, fig) => {
                    self.units += 1;
                    budget = budget.saturating_sub(1);
                    match certify_figure(&fig, &solved.state) {
                        Ok(()) => {
                            // El mismo desarrollo que hicieron las capas (función pura y
                            // determinista del patrón convexificado): no cambia ni un bit.
                            let face_flipped = self
                                .convex
                                .as_ref()
                                .and_then(|c| flat_frame(c, self.rel_tolerance).ok())
                                .map(|f| f.face_flipped);
                            match face_flipped {
                                Some(face_flipped) => {
                                    self.finish(FinalFigureOutcome::Figure(Box::new(FinalFigure {
                                        figure: *fig,
                                        state: solved.state.clone(),
                                        layers: solved.stats,
                                        face_flipped,
                                    })))
                                }
                                None => self.finish(from_layer_error(LayerError::Solver(
                                    SolverError::BadInput,
                                ))),
                            }
                        }
                        Err(e) => self.finish(from_figure_error(e)),
                    }
                }
                Stage::Finished => return FinalStatus::Done,
            }
            if self.outcome.is_some() {
                return FinalStatus::Done;
            }
            if budget == 0 {
                return self.running();
            }
        }
    }

    /// El resultado, si ya terminó.
    pub fn outcome(&self) -> Option<&FinalFigureOutcome> {
        self.outcome.as_ref()
    }

    /// Consume el job y da el resultado (`None` si no terminó).
    pub fn into_outcome(self) -> Option<FinalFigureOutcome> {
        self.outcome
    }
}
