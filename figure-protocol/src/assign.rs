//! Calculo de montes y valles por el protocolo (`engine::mv_assign` en la numeracion CANONICA).
//!
//! [`AssignRun`] es el calculo REANUDABLE (sin hilos ni reloj): el cliente lo avanza a trozos en
//! el fotograma o lo corre de una vez en un hilo; [`run_assign`] es el bucle de una vez (el del
//! worker). Los dos dan lo mismo: el motor garantiza que el troceo no cambia el resultado.

use crate::canon::Canonical;
use crate::run::{face_culprits, issues_culprits, prioritize, tag};
use crate::{Culprit, CulpritCause, PhaseTag, CHUNK, PROTOCOL};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_diagnosis::FlatIssue;
use engine::flat_figure::FinalPhase;
use engine::flat_layers::job::Unsatisfiability;
use engine::mv_assign::{AssignOutcome, AssignParams, AssignStatus, MvAssignJob};
use serde::{Deserialize, Serialize};

/// Marca de una [`AssignRequest`] en el cable: va la PRIMERA, y una `FigureRequest` empieza por
/// su protocolo (un varint pequeno), asi que nunca se confunden.
pub const ASSIGN_MAGIC: u64 = 0x4d56_5f41_5349_474e; // "MV_ASIGN"

/// Peticion de calcular montes y valles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssignRequest {
    pub magic: u64,
    pub protocol: u32,
    pub job: u64,
    pub cp: CreasePattern,
    /// Uno por pliegue de `cp`: `true` = se recalcula; los monte/valle con `false` se respetan.
    pub free: Vec<bool>,
    /// Tope de propagaciones por componente. `None` = el de por defecto del motor.
    pub work_cap: Option<u64>,
}

impl AssignRequest {
    pub fn new(job: u64, cp: CreasePattern, free: Vec<bool>) -> AssignRequest {
        AssignRequest { magic: ASSIGN_MAGIC, protocol: PROTOCOL, job, cp, free, work_cap: None }
    }
}

impl PartialEq for AssignRequest {
    /// Igualdad BIT A BIT del patron, como la de `FigureRequest`.
    fn eq(&self, other: &Self) -> bool {
        self.magic == other.magic
            && self.protocol == other.protocol
            && self.job == other.job
            && self.free == other.free
            && self.work_cap == other.work_cap
            && crate::cp_bits_eq(&self.cp, &other.cp)
    }
}

/// La asignacion encontrada, en la numeracion de ENTRADA.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssignedMv {
    /// Una por pliegue del patron de entrada (lo que no era libre, tal cual).
    pub assignment: Vec<CreaseAssignment>,
    pub free: u32,
    pub pinned: u32,
    pub mountains: u32,
    pub valleys: u32,
    /// Asignaciones distintas vistas (sin fijados, el volteo global cuenta).
    pub distinct: u64,
    /// `true` = `distinct` son todas.
    pub exact: bool,
}

/// El veredicto del calculo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AssignVerdict {
    Assigned(Box<AssignedMv>),
    /// No hay pliegues libres.
    NothingFree,
    /// El dibujo no pliega plano con ninguna asignacion (Kawasaki, grado impar...): no se busco.
    NotFlat {
        culprits: Vec<Culprit>,
    },
    /// Los fijados no admiten ninguna asignacion de los libres.
    Unsatisfiable {
        culprits: Vec<Culprit>,
    },
    /// Se agoto el tope de trabajo.
    TooExpensive {
        size: u32,
        explored: u64,
    },
    Failed {
        message: String,
    },
}

/// Informe de un calculo terminado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssignReport {
    pub job: u64,
    pub units: u64,
    pub verdict: AssignVerdict,
}

impl AssignReport {
    /// El mismo informe con otro trabajo.
    pub fn with_job(self, job: u64) -> AssignReport {
        AssignReport { job, ..self }
    }
}

/// Estado de [`AssignRun::step`].
#[derive(Debug, Clone, PartialEq)]
pub enum AssignStep {
    /// Sigue: la fase y las unidades gastadas (monotonas).
    Running {
        phase: PhaseTag,
        units: u64,
    },
    Done(Box<AssignReport>),
}

/// El calculo de una [`AssignRequest`] como maquina de estados reanudable.
pub struct AssignRun {
    req: AssignRequest,
    canon: Option<Canonical>,
    /// El patron sobre el que trabaja el job (el canonico, o la entrada si no hay canonico).
    input: CreasePattern,
    job: Option<MvAssignJob>,
    done: Option<AssignReport>,
}

impl AssignRun {
    pub fn new(req: AssignRequest) -> AssignRun {
        let defaults = AssignParams::default();
        let params = AssignParams { work_cap: req.work_cap.or(defaults.work_cap), ..defaults };
        let n = req.cp.creases.len();
        if req.free.len() != n {
            let message = format!(
                "la lista de pliegues libres tiene {} entradas y el patron {n} pliegues",
                req.free.len()
            );
            let done =
                AssignReport { job: req.job, units: 0, verdict: AssignVerdict::Failed { message } };
            return AssignRun {
                input: req.cp.clone(),
                req,
                canon: None,
                job: None,
                done: Some(done),
            };
        }
        let canon = Canonical::of(&req.cp, params.rel_tolerance);
        let (input, free): (CreasePattern, Vec<bool>) = match &canon {
            Some(c) => (c.cp.clone(), (0..n).map(|k| req.free[c.c(k)]).collect()),
            None => (req.cp.clone(), req.free.clone()),
        };
        let job = MvAssignJob::new(&input, &free, params);
        AssignRun { req, canon, input, job: Some(job), done: None }
    }

    /// El trabajo de la peticion.
    pub fn job(&self) -> u64 {
        self.req.job
    }

    /// Avanza hasta `max_units` unidades (minimo 1). El resultado no depende del troceo.
    pub fn step(&mut self, max_units: u64) -> AssignStep {
        if let Some(done) = &self.done {
            return AssignStep::Done(Box::new(done.clone()));
        }
        let Some(job) = self.job.as_mut() else {
            let report = self.report(0, None);
            self.done = Some(report.clone());
            return AssignStep::Done(Box::new(report));
        };
        match job.step(max_units) {
            AssignStatus::Running { phase, units_done } => {
                AssignStep::Running { phase: tag(FinalPhase::Layers(phase)), units: units_done }
            }
            AssignStatus::Done => {
                let job = self.job.take();
                let units = job.as_ref().map_or(0, MvAssignJob::units_done);
                let report = self.report(units, job);
                self.done = Some(report.clone());
                AssignStep::Done(Box::new(report))
            }
        }
    }

    /// El informe del job terminado, con todo indice en la numeracion de entrada.
    fn report(&self, units: u64, job: Option<MvAssignJob>) -> AssignReport {
        let req = &self.req;
        let canon = self.canon.as_ref();
        // Los hallazgos se ordenan sobre el patron en que se calcularon (el convexificado
        // canonico, o el canonico tal cual si no se pudo convexificar) y se resuelven contra el de
        // entrada.
        let worked = job
            .as_ref()
            .and_then(|j| j.convex_input().cloned())
            .unwrap_or_else(|| self.input.clone());
        let base = canon.and_then(Canonical::convex).unwrap_or(&req.cp);
        let located = |issues: &[FlatIssue]| -> Vec<Culprit> {
            let ranked = prioritize(issues, &worked);
            let ranked = match canon {
                Some(c) => c.issues(&ranked),
                None => ranked,
            };
            issues_culprits(&ranked, base)
        };
        let verdict = match job.and_then(MvAssignJob::into_outcome) {
            Some(AssignOutcome::Assigned(a)) => {
                let mut assignment: Vec<CreaseAssignment> =
                    req.cp.creases.iter().map(|c| c.assignment).collect();
                for (k, &x) in a.assignment.iter().enumerate() {
                    let i = canon.map_or(k, |c| c.c(k));
                    if let Some(slot) = assignment.get_mut(i) {
                        *slot = x;
                    }
                }
                AssignVerdict::Assigned(Box::new(AssignedMv {
                    assignment,
                    free: clamp(a.free),
                    pinned: clamp(a.pinned),
                    mountains: clamp(a.mountains),
                    valleys: clamp(a.valleys),
                    distinct: a.solutions.distinct,
                    exact: a.solutions.exact,
                }))
            }
            Some(AssignOutcome::NothingFree) => AssignVerdict::NothingFree,
            Some(AssignOutcome::NotFlat(d)) => {
                AssignVerdict::NotFlat { culprits: located(&d.issues) }
            }
            Some(AssignOutcome::PinnedVertices(issues)) => {
                AssignVerdict::Unsatisfiable { culprits: located(&issues) }
            }
            Some(AssignOutcome::Unsatisfiable(u)) => {
                let faces: Vec<u32> = match u {
                    Unsatisfiability::Constraint(c) => c.conflict_faces,
                    Unsatisfiability::Component { faces, .. } => faces,
                };
                let faces = faces.iter().map(|&f| canon.map_or(f as usize, |c| c.f(f as usize)));
                AssignVerdict::Unsatisfiable {
                    culprits: face_culprits(
                        faces,
                        base,
                        CulpritCause::UnsatisfiableFace,
                        "cara implicada en un conflicto de capas con los pliegues fijados",
                    ),
                }
            }
            Some(AssignOutcome::TooExpensive { size, explored, .. }) => {
                AssignVerdict::TooExpensive { size: clamp(size), explored }
            }
            Some(AssignOutcome::Failed(e)) => AssignVerdict::Failed { message: format!("{e:?}") },
            None => {
                AssignVerdict::Failed { message: "el calculo termino sin resultado".to_string() }
            }
        };
        AssignReport { job: req.job, units, verdict }
    }
}

/// Calcula montes y valles de una vez. `progress` y `keep_going` como en [`crate::run_job`]: el
/// mismo bucle en el worker y en el hilo nativo, sobre la numeracion CANONICA del patron (el
/// resultado no depende de la de entrada) y con todo indice traducido de vuelta a la de entrada.
pub fn run_assign(
    req: &AssignRequest,
    mut progress: impl FnMut(PhaseTag, u64),
    mut keep_going: impl FnMut() -> bool,
) -> Option<AssignReport> {
    let mut run = AssignRun::new(req.clone());
    loop {
        if !keep_going() {
            return None;
        }
        match run.step(CHUNK) {
            AssignStep::Running { phase, units } => progress(phase, units),
            AssignStep::Done(report) => return Some(*report),
        }
    }
}

fn clamp(x: usize) -> u32 {
    u32::try_from(x).unwrap_or(u32::MAX)
}
