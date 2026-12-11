//! Calculo de montes y valles por el protocolo (`engine::mv_assign` en la numeracion CANONICA).
//!
//! [`AssignRun`] es el calculo REANUDABLE (sin hilos ni reloj): el cliente lo avanza a trozos en
//! el fotograma o lo corre de una vez en un hilo; [`run_assign`] es el bucle de una vez (el del
//! worker). Los dos dan lo mismo: el motor garantiza que el troceo no cambia el resultado.

use crate::canon::Canonical;
use crate::run::{face_culprits, issues_culprits, prioritize, tag, vertex_geom};
use crate::{Culprit, CulpritCause, PhaseTag, CHUNK, PROTOCOL};
use engine::assignment::domain::structural_mode;
use engine::assignment::job::{
    GlobalFailure, InterpretJob, InterpretOutcome, InterpretParams, InterpretStatus, Stage,
};
use engine::assignment::role::CreaseRole;
use engine::assignment::table::EmptyReason;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_diagnosis::FlatIssue;
use engine::flat_figure::FinalPhase;
use engine::flat_layers::job::Unsatisfiability;
use engine::mv_assign::{AssignOutcome, AssignParams, AssignStatus, MvAssignJob};
use serde::{Deserialize, Serialize};

/// Residuo de Kawasaki (grados) por debajo del cual un vértice roto se explica como RUIDO del
/// dibujo que cierra el ajuste a la rejilla (11.8): los 117 vértices del dragón con residuo en
/// (`LOCAL_ANGLE_TOLERANCE`, 0,1°] del lote 0 (`spike_residuo_kawasaki`).
pub const KAWASAKI_NOISE_DEGREES: f64 = 0.1;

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
    /// El rol de cada pliegue de `cp` (en paralelo). `None` = el camino de siempre (`free`).
    /// `Some` con algun rol estructural (`Contour`, `Ridge`, `Hinge`, `Reference`, `Completion`)
    /// = el calculo guiado por roles (`InterpretJob`), que IGNORA `free`; `Some` sin ninguno es
    /// el camino de siempre.
    pub roles: Option<Vec<CreaseRole>>,
    /// Las `Reference` de `cp` ya estan promovidas (el usuario acepto convertirlas en pliegue).
    /// Solo cuenta con `roles`.
    pub promote_references: bool,
}

impl AssignRequest {
    pub fn new(job: u64, cp: CreasePattern, free: Vec<bool>) -> AssignRequest {
        AssignRequest {
            magic: ASSIGN_MAGIC,
            protocol: PROTOCOL,
            job,
            cp,
            free,
            work_cap: None,
            roles: None,
            promote_references: false,
        }
    }

    /// La peticion de repetir el calculo «desde cero» (todo libre) cuando este no tiene
    /// solucion, o `None` si no hay reintento automatico.
    ///
    /// NO lo hay si algun pliegue tiene el rol `MvReal`: es un monte o valle REAL del archivo y
    /// no se ignora a escondidas (decision del usuario; solo lo hace el boton explicito
    /// «Recalcular ignorando la asignacion del archivo», que pasa las `MvReal` a `Free`). Tampoco
    /// lo hay si repetir daria lo mismo: con roles estructurales (ya no hay nada fijado por
    /// `free`) o con todo libre de antemano.
    pub fn retry_from_scratch(&self) -> Option<AssignRequest> {
        if let Some(roles) = &self.roles {
            let pinned = |(role, crease): (&CreaseRole, &engine::cp::Crease)| {
                *role == CreaseRole::MvReal && crease.assignment.is_fold()
            };
            if roles.iter().zip(&self.cp.creases).any(pinned) || structural_mode(Some(roles)) {
                return None;
            }
        }
        if self.free.iter().all(|&f| f) {
            return None;
        }
        Some(AssignRequest { free: vec![true; self.cp.creases.len()], ..self.clone() })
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
            && self.roles == other.roles
            && self.promote_references == other.promote_references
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
    /// Lo que solo cuenta el calculo guiado por roles. `None` = el camino de siempre.
    pub structural: Option<StructuralInfo>,
}

/// Lo que el calculo guiado por roles informa ademas de la asignacion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructuralInfo {
    /// Pliegues (indices de la ENTRADA) que quedan «sin plegar»: salen `Flat` en la asignacion.
    pub unfolded: Vec<u32>,
    /// Vertices que el motor no pudo comprobar localmente (los decidio el calculo global).
    pub unchecked: u32,
    /// Vueltas del bucle tablas -> capas (cada conflicto de capas anade una restriccion).
    pub rounds: u32,
}

/// Etapa del calculo guiado por roles en la que se agoto un tope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssignStage {
    /// La busqueda sobre las tablas locales de cada vertice.
    Local,
    /// Las capas globales.
    Global,
    /// Las vueltas del bucle entre las dos.
    Rounds,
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
    /// Cada vertice admite alguna asignacion, pero no todos a la vez: los vertices implicados.
    /// Solo del calculo guiado por roles.
    LocallyUnsat {
        culprits: Vec<Culprit>,
    },
    /// Se agoto el tope de trabajo. NUNCA se confunde con `Unsatisfiable`.
    TooExpensive {
        /// Pares de capas de la zona (0 si no se conoce, como en el calculo por roles).
        size: u32,
        explored: u64,
        /// Etapa donde se agoto (solo el calculo por roles; `None` = el camino de siempre).
        stage: Option<AssignStage>,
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
    job: Option<Engine>,
    done: Option<AssignReport>,
}

/// Quien hace el calculo: el asignador de siempre o el guiado por roles.
enum Engine {
    Today(MvAssignJob),
    Roles(InterpretJob),
}

/// Lo que dejo el calculo terminado.
enum Finished {
    /// No habia nada que correr (peticion mal formada o ya cerrada).
    Nothing,
    Today(Option<Box<MvAssignJob>>),
    Roles(Box<InterpretOutcome>),
}

impl AssignRun {
    pub fn new(req: AssignRequest) -> AssignRun {
        let defaults = AssignParams::default();
        let params = AssignParams { work_cap: req.work_cap.or(defaults.work_cap), ..defaults };
        let n = req.cp.creases.len();
        let structural = structural_mode(req.roles.as_deref());
        let bad = match &req.roles {
            Some(roles) if roles.len() != n => Some(format!(
                "la lista de roles tiene {} entradas y el patron {n} pliegues",
                roles.len()
            )),
            _ if !structural && req.free.len() != n => Some(format!(
                "la lista de pliegues libres tiene {} entradas y el patron {n} pliegues",
                req.free.len()
            )),
            _ => None,
        };
        if let Some(message) = bad {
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
        let input = canon.as_ref().map_or_else(|| req.cp.clone(), |c| c.cp.clone());
        // Todo dato paralelo a los pliegues (`free`, `roles`) se permuta igual que ellos.
        let permuted = |k: usize| canon.as_ref().map_or(k, |c| c.c(k));
        let job = match (&req.roles, structural) {
            (Some(roles), true) => {
                let roles: Vec<CreaseRole> = (0..n).map(|k| roles[permuted(k)]).collect();
                let params = InterpretParams {
                    promote_references: req.promote_references,
                    assign: params,
                    ..InterpretParams::default()
                };
                match InterpretJob::new(&input, &roles, params) {
                    Ok(job) => Engine::Roles(job),
                    Err(e) => {
                        let message = format!("{e:?}");
                        let verdict = AssignVerdict::Failed { message };
                        let done = AssignReport { job: req.job, units: 0, verdict };
                        return AssignRun { input, req, canon, job: None, done: Some(done) };
                    }
                }
            }
            _ => {
                let free: Vec<bool> = (0..n).map(|k| req.free[permuted(k)]).collect();
                Engine::Today(MvAssignJob::new(&input, &free, params))
            }
        };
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
            let report = self.report(0, Finished::Nothing);
            self.done = Some(report.clone());
            return AssignStep::Done(Box::new(report));
        };
        let finished = match job {
            Engine::Today(job) => match job.step(max_units) {
                AssignStatus::Running { phase, units_done } => {
                    return AssignStep::Running {
                        phase: tag(FinalPhase::Layers(phase)),
                        units: units_done,
                    };
                }
                AssignStatus::Done => None,
            },
            Engine::Roles(job) => match job.step(max_units) {
                InterpretStatus::Running { phase, done, .. } => {
                    return AssignStep::Running { phase: interpret_tag(phase), units: done };
                }
                InterpretStatus::Done(outcome) => Some(outcome),
            },
        };
        let (units, finished) = match (self.job.take(), finished) {
            (Some(Engine::Today(job)), _) => {
                (job.units_done(), Finished::Today(Some(Box::new(job))))
            }
            (Some(Engine::Roles(job)), Some(outcome)) => {
                (job.units_done(), Finished::Roles(Box::new(outcome)))
            }
            (_, Some(outcome)) => (0, Finished::Roles(Box::new(outcome))),
            _ => (0, Finished::Nothing),
        };
        let report = self.report(units, finished);
        self.done = Some(report.clone());
        AssignStep::Done(Box::new(report))
    }

    /// El informe del job terminado, con todo indice en la numeracion de entrada.
    fn report(&self, units: u64, finished: Finished) -> AssignReport {
        let req = &self.req;
        let job = match finished {
            Finished::Today(job) => job.map(|j| *j),
            Finished::Roles(outcome) => return self.roles_report(units, *outcome),
            Finished::Nothing => None,
        };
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
                    structural: None,
                }))
            }
            Some(AssignOutcome::NothingFree) => AssignVerdict::NothingFree,
            Some(AssignOutcome::NotFlat(d)) => {
                AssignVerdict::NotFlat { culprits: located(&d.issues) }
            }
            Some(AssignOutcome::PinnedVertices(issues)) => {
                AssignVerdict::Unsatisfiable { culprits: located(&issues) }
            }
            Some(AssignOutcome::Unsatisfiable(u)) => self.unsatisfiable_verdict(u),
            Some(AssignOutcome::TooExpensive { size, explored, .. }) => {
                AssignVerdict::TooExpensive { size: clamp(size), explored, stage: None }
            }
            Some(AssignOutcome::Failed(e)) => AssignVerdict::Failed { message: format!("{e:?}") },
            None => {
                AssignVerdict::Failed { message: "el calculo termino sin resultado".to_string() }
            }
        };
        AssignReport { job: req.job, units, verdict }
    }
}

impl AssignRun {
    /// El informe del calculo guiado por roles, con todo indice en la numeracion de entrada.
    fn roles_report(&self, units: u64, outcome: InterpretOutcome) -> AssignReport {
        let canon = self.canon.as_ref();
        let verdict = match outcome {
            InterpretOutcome::Assigned { assigned: a, unfolded, unchecked, rounds } => {
                let mut assignment: Vec<CreaseAssignment> =
                    self.req.cp.creases.iter().map(|c| c.assignment).collect();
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
                    structural: Some(StructuralInfo {
                        unfolded: unfolded.iter().map(|&k| clamp(canon.map_or(k, |c| c.c(k)))).collect(),
                        unchecked: clamp(unchecked),
                        rounds,
                    }),
                }))
            }
            InterpretOutcome::NotFlat { vertices, .. } => AssignVerdict::NotFlat {
                culprits: vertices
                    .iter()
                    .map(|v| {
                        let (cause, text) = match v.reason {
                            EmptyReason::OddDegree { degree } => (
                                CulpritCause::OddDegree,
                                format!("{degree} pliegues pueden plegar: ninguna eleccion da grado par"),
                            ),
                            EmptyReason::Kawasaki { residual }
                                if residual.to_degrees() <= KAWASAKI_NOISE_DEGREES =>
                            {
                                (
                                    CulpritCause::Kawasaki,
                                    format!(
                                        concat!(
                                            "los ángulos no cierran por {:.3} grados: es una ",
                                            "diferencia mínima del dibujo (menos de {} grados). ",
                                            "Si aceptas una de las «Propuestas», el ajuste a la ",
                                            "rejilla la cierra"
                                        ),
                                        residual.to_degrees(),
                                        KAWASAKI_NOISE_DEGREES
                                    ),
                                )
                            }
                            EmptyReason::Kawasaki { residual } => (
                                CulpritCause::Kawasaki,
                                format!(
                                    "los ángulos no cierran con ninguna elección (diferencia de {:.3} grados)",
                                    residual.to_degrees()
                                ),
                            ),
                            EmptyReason::Assignment => (
                                CulpritCause::LocalFlatFold,
                                "los montes y valles fijados no pliegan en este vertice".to_string(),
                            ),
                        };
                        self.vertex_culprit(v.vertex, cause, &text)
                    })
                    .collect(),
            },
            InterpretOutcome::LocallyUnsat { vertices } => AssignVerdict::LocallyUnsat {
                culprits: vertices
                    .iter()
                    .map(|&v| {
                        self.vertex_culprit(
                            v,
                            CulpritCause::LocalFlatFold,
                            "cada vertice admite una eleccion, pero no todos a la vez",
                        )
                    })
                    .collect(),
            },
            InterpretOutcome::Unsatisfiable { conflict, .. } => {
                self.unsatisfiable_verdict(conflict)
            }
            InterpretOutcome::Global(GlobalFailure::PinnedVertices { vertices }) => {
                AssignVerdict::Unsatisfiable {
                    culprits: vertices
                        .iter()
                        .map(|&v| {
                            self.vertex_culprit(
                                v,
                                CulpritCause::LocalFlatFold,
                                "vertice con todos sus pliegues fijados que no pliega plano",
                            )
                        })
                        .collect(),
                }
            }
            InterpretOutcome::Global(GlobalFailure::NotFlat { issues }) => AssignVerdict::Failed {
                message: format!("el patron no pliega plano en conjunto ({issues} hallazgos)"),
            },
            InterpretOutcome::Global(GlobalFailure::Failed(message)) => {
                AssignVerdict::Failed { message }
            }
            InterpretOutcome::TooExpensive { stage, explored } => {
                AssignVerdict::TooExpensive { size: 0, explored, stage: Some(assign_stage(stage)) }
            }
        };
        AssignReport { job: self.req.job, units, verdict }
    }
}

impl AssignRun {
    /// Un vertice del calculo (numeracion canonica) como culpable, en el papel de la entrada.
    fn vertex_culprit(&self, vertex: usize, cause: CulpritCause, text: &str) -> Culprit {
        let input = self.canon.as_ref().map_or(vertex, |c| c.v(vertex));
        Culprit {
            cause,
            text: format!("vertice {input}: {text}"),
            geom: vertex_geom(&self.req.cp, input),
        }
    }

    /// Las caras del conflicto de capas (convexificado canonico) como culpables.
    fn unsatisfiable_verdict(&self, u: Unsatisfiability) -> AssignVerdict {
        let canon = self.canon.as_ref();
        let base = canon.and_then(Canonical::convex).unwrap_or(&self.req.cp);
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
}

fn assign_stage(stage: Stage) -> AssignStage {
    match stage {
        Stage::Local => AssignStage::Local,
        Stage::Global => AssignStage::Global,
        Stage::Rounds => AssignStage::Rounds,
    }
}

/// La fase del calculo por roles como etiqueta del protocolo.
fn interpret_tag(phase: engine::assignment::job::InterpretPhase) -> PhaseTag {
    use engine::assignment::job::InterpretPhase as P;
    match phase {
        P::Tables => PhaseTag::Tables,
        P::Encode => PhaseTag::Encode,
        P::Sat => PhaseTag::Sat,
        P::Global => PhaseTag::Global,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CulpritGeom;
    use engine::assignment::job::{GlobalFailure, Stage};
    use engine::planar::{planarize, Segment};

    /// Una peticion estructural sobre un papel 2x2 con una bisagra; el run NO se avanza: solo se
    /// usa para traducir los resultados que el motor no llega a dar con casos tan chicos.
    fn run() -> AssignRun {
        let segs = [
            Segment::valley((1.0, 0.0), (1.0, 2.0)),
            Segment::valley((0.0, 1.0), (2.0, 1.0)),
            Segment::valley((0.0, 0.0), (1.0, 1.0)),
        ];
        let cp = planarize(2.0, &segs).expect("planariza");
        let roles = cp
            .creases
            .iter()
            .map(|c| if c.assignment.is_fold() { CreaseRole::Ridge } else { CreaseRole::Border })
            .collect();
        let n = cp.creases.len();
        AssignRun::new(AssignRequest {
            roles: Some(roles),
            ..AssignRequest::new(1, cp, vec![true; n])
        })
    }

    #[test]
    fn los_topes_de_cada_etapa_son_distintos_y_no_son_unsatisfiable() {
        let run = run();
        for (stage, expected) in [
            (Stage::Local, AssignStage::Local),
            (Stage::Global, AssignStage::Global),
            (Stage::Rounds, AssignStage::Rounds),
        ] {
            let r = run.roles_report(9, InterpretOutcome::TooExpensive { stage, explored: 77 });
            assert_eq!(
                r.verdict,
                AssignVerdict::TooExpensive { size: 0, explored: 77, stage: Some(expected) }
            );
            assert_eq!((r.job, r.units), (1, 9));
        }
    }

    #[test]
    fn los_fallos_globales_se_traducen() {
        let run = run();
        // Vertices fijados que no pliegan: el culpable es el vertice, en el papel.
        let canonical = run.canon.as_ref().expect("canonico");
        let centro = canonical
            .cp
            .vertices
            .iter()
            .position(|v| (v.position.x - 1.0).abs() < 1e-9 && (v.position.y - 1.0).abs() < 1e-9)
            .expect("centro");
        let r = run.roles_report(
            0,
            InterpretOutcome::Global(GlobalFailure::PinnedVertices { vertices: vec![centro] }),
        );
        let AssignVerdict::Unsatisfiable { culprits } = &r.verdict else {
            panic!("Unsatisfiable: {:?}", r.verdict);
        };
        assert_eq!(culprits.len(), 1);
        assert_eq!(culprits[0].cause, CulpritCause::LocalFlatFold);
        assert_eq!(culprits[0].geom, CulpritGeom::Point([1.0, 1.0]));
        // El patron no pliega plano en conjunto, o el motor falla: es un fallo, con su texto.
        let r = run.roles_report(0, InterpretOutcome::Global(GlobalFailure::NotFlat { issues: 3 }));
        match &r.verdict {
            AssignVerdict::Failed { message } => assert!(message.contains('3'), "{message}"),
            other => panic!("Failed: {other:?}"),
        }
        let r = run
            .roles_report(0, InterpretOutcome::Global(GlobalFailure::Failed("boom".to_string())));
        match &r.verdict {
            AssignVerdict::Failed { message } => assert!(message.contains("boom"), "{message}"),
            other => panic!("Failed: {other:?}"),
        }
    }
}
