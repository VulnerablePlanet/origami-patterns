//! `InterpretJob`: la máquina de estados reanudable del asignador por roles (D4/D5/D6).
//!
//! Fases, cada una en unidades pequeñas para caber en un fotograma (`step(1)`):
//! 1. TABLAS: un vértice por unidad ([`TableJob`]).
//! 2. CODIFICAR: una unidad. Si algún vértice tiene la tabla vacía, el veredicto es
//!    [`InterpretOutcome::NotFlat`] y no se llega al SAT.
//! 3. SAT: una unidad = una rebanada de [`InterpretParams::sat_slice`] conflictos, bajo la
//!    asunción de TODAS las activaciones. `Unsat` ⇒ [`InterpretOutcome::LocallyUnsat`] con el
//!    núcleo; `Sat` ⇒ fase GLOBAL; tope agotado ⇒ `TooExpensive`.
//!
//! El resultado NO depende del troceo: `step(n)` solo decide cuántas unidades se hacen por
//! llamada, y la rebanada del SAT es una constante del job (no del `n`), de modo que la
//! secuencia de llamadas al solver es la misma con `step(1)` que con `step(u64::MAX)`.
//! 4. GLOBAL: con el modelo del SAT se arma el patrón CP' (lo «sin plegar» pasa a `Flat`; los
//!    contornos y los `MvReal` quedan FIJADOS; el resto, plegado y LIBRE) y se lo da a
//!    [`MvAssignJob`], sin cambiar su contrato. Una unidad = una unidad suya.
//!
//! 5. NOGOODS (D5): si las capas dicen `Unsatisfiable`, el conflicto vuelve al SAT como
//!    cláusula ([`crate::assignment::nogood`]: cambiar el plegado de algún pliegue opcional que
//!    bordea el conflicto o lo une, o la `P` si toca un contorno) y se vuelve a la fase SAT, con
//!    el MISMO solver (lo aprendido y el tope de conflictos se conservan). Termina en `Assigned`,
//!    en `Unsatisfiable` real (cláusula vacía, o el SAT ya sin modelo), o en `TooExpensive`
//!    (`MAX_ROUNDS` vueltas, o los topes de cada fase).

use crate::assignment::domain::{crease_domain, CreaseDomain, MvDomain};
use crate::assignment::encode::{encode, Activation, Encoding};
use crate::assignment::nogood::{nogood_clause, nogood_creases, NogoodLit};
use crate::assignment::role::CreaseRole;
use crate::assignment::sat::{Lit, SatResult, SatSolver};
use crate::assignment::table::{
    EmptyReason, LocalTables, LocalVerdict, TableJob, TableParams, TableStatus,
};
use crate::cp::{CreaseAssignment, CreasePattern, VertexId};
use crate::flat_layers::job::Unsatisfiability;
use crate::mv_assign::{AssignOutcome, AssignParams, AssignStatus, Assigned, MvAssignJob};

/// Conflictos del SAT por unidad (una rebanada), igual en escritorio y web.
///
/// 100 (decisión del usuario 2026-12-08, tras `comparar_rebanadas_del_sat`): con 1 000 una
/// rebanada llegaba a 324 ms nativos en Hu Tao y congelaba la vista. La rebanada NO es neutra:
/// cortar el solve en otro presupuesto cambia reinicios y cláusulas aprendidas y el SAT puede
/// devolver OTRO modelo válido. Medido sobre 39 casos: la clase de veredicto es la misma en
/// todos; la solución concreta cambia en 2 (el dragón con la receta de 3 tramos, que con 100
/// sigue plegando con 0 vértices rotos, y Hu Tao por bisagras). Falta la medición web (11.2).
pub const SAT_SLICE: u64 = 100;

/// Conflictos totales del SAT antes de rendirse con `TooExpensive`. PROVISIONAL (11.2).
pub const SAT_CONFLICT_CAP: u64 = 100_000;

/// Vueltas SAT → capas como mucho; al agotarse, `TooExpensive{Rounds}` (nunca
/// `Unsatisfiable`). PROVISIONAL (11.2).
pub const MAX_ROUNDS: u32 = 64;

/// Parámetros del job.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InterpretParams {
    /// Conflictos del SAT por unidad. Constante del job: el troceo de `step` no la cambia.
    pub sat_slice: u64,
    /// Conflictos totales del SAT; al agotarse, `TooExpensive` (nunca `Unsatisfiable`).
    pub sat_conflict_cap: u64,
    /// Las `Reference` entran al cálculo como candidatas a pliegue (el usuario aceptó su
    /// promoción). Por defecto NO: quedan fuera, sin plegarse ni cambiar de estado.
    pub promote_references: bool,
    /// Caché de las tablas por huella.
    pub tables: TableParams,
    /// Topes y tolerancia de las capas globales (`MvAssignJob`).
    pub assign: AssignParams,
    /// Vueltas SAT → capas como mucho (cada `Unsatisfiable` de las capas añade un nogood).
    pub max_rounds: u32,
}

impl Default for InterpretParams {
    fn default() -> Self {
        InterpretParams {
            sat_slice: SAT_SLICE,
            sat_conflict_cap: SAT_CONFLICT_CAP,
            promote_references: false,
            tables: TableParams::default(),
            assign: AssignParams::default(),
            max_rounds: MAX_ROUNDS,
        }
    }
}

/// Entrada mal formada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterpretError {
    /// `roles` no va en paralelo a `cp.creases`.
    LengthMismatch { creases: usize, roles: usize },
}

/// Etapa del cálculo en la que se agotó un tope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// SAT sobre las tablas locales.
    Local,
    /// Capas globales (`MvAssignJob`).
    Global,
    /// Rondas del bucle de nogoods.
    Rounds,
}

/// Qué hace el cálculo con un pliegue de la entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreaseValue {
    /// No es variable del cálculo (borde, referencia sin promover): ni se pliega ni cambia.
    NotVariable,
    /// Queda «sin plegar».
    Unfolded,
    /// Se pliega, monte o valle.
    Folded { mountain: bool },
}

/// Un vértice sin ninguna tupla permitida, con su motivo.
#[derive(Debug, Clone, PartialEq)]
pub struct NotFlatVertex {
    pub vertex: VertexId,
    pub reason: EmptyReason,
}

/// Por qué las capas globales no pudieron ni buscar, estando las tablas locales satisfechas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GlobalFailure {
    /// El patrón no pliega plano en conjunto (holonomía, geometría): `issues` hallazgos.
    NotFlat { issues: usize },
    /// Vértices con todos sus pliegues fijados que no pliegan por sí solos.
    PinnedVertices { vertices: Vec<VertexId> },
    /// Error previo a las capas (entrada, cara no convexa, restricciones).
    Failed(String),
}

/// Veredicto del cálculo hasta ahora. El cierre del enum es la 2.9.
#[derive(Debug, Clone, PartialEq)]
pub enum InterpretOutcome {
    /// Algún vértice no pliega plano con NINGUNA elección del dominio.
    NotFlat {
        vertices: Vec<NotFlatVertex>,
        /// Vértices sin comprobar (grado por encima del tope, o estrella no modelable).
        unchecked: usize,
    },
    /// Cada vértice admite alguna tupla, pero no a la vez: núcleo de vértices responsables.
    LocallyUnsat { vertices: Vec<VertexId> },
    /// El SAT local eligió qué se pliega y las capas globales hallaron la asignación.
    Assigned {
        /// La asignación de las capas sobre CP': una por pliegue de la entrada; lo «sin
        /// plegar» es `Flat` y los bordes y referencias sin promover, lo que eran.
        assigned: Assigned,
        /// Índices (de la entrada) de los pliegues que quedan «sin plegar».
        unfolded: Vec<usize>,
        /// Vértices sin comprobar localmente (los decide el global).
        unchecked: usize,
        /// Vueltas del bucle SAT → global (con nogoods, 2.7, puede ser más de una).
        rounds: u32,
    },
    /// Ninguna elección local tiene orden de capas: el nogood del último conflicto salió vacío,
    /// o con los nogoods acumulados el SAT ya no tiene modelo. `conflict` = el último.
    Unsatisfiable { conflict: Unsatisfiability, rounds: u32 },
    /// Las capas no pudieron buscar.
    Global(GlobalFailure),
    /// Tope agotado antes de decidir.
    TooExpensive { stage: Stage, explored: u64 },
}

/// Fase en curso (para el progreso).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterpretPhase {
    Tables,
    Encode,
    Sat,
    /// Capas globales: `total` = 0 (no se conoce de antemano).
    Global,
}

/// Estado de [`InterpretJob::step`].
#[derive(Debug, Clone, PartialEq)]
pub enum InterpretStatus {
    /// Sigue: `done` de `total` en la fase (vértices; 0/1 al codificar; conflictos/tope en SAT).
    Running {
        phase: InterpretPhase,
        done: u64,
        total: u64,
    },
    Done(InterpretOutcome),
}

/// El SAT por rebanadas: cada `step` es UNA llamada al solver con presupuesto `slice`.
pub(crate) struct SatRun {
    pub(crate) solver: SatSolver,
    assumptions: Vec<Lit>,
    slice: u64,
    cap: u64,
    base: u64,
}

impl SatRun {
    pub(crate) fn new(solver: SatSolver, assumptions: Vec<Lit>, slice: u64, cap: u64) -> Self {
        let base = solver.conflicts();
        SatRun { solver, assumptions, slice: slice.max(1), cap, base }
    }

    /// Conflictos gastados desde que empezó.
    pub(crate) fn explored(&self) -> u64 {
        self.solver.conflicts() - self.base
    }

    /// Una rebanada. `None` = sigue; `Some(Sat | Unsat)` = decidido; `Some(Undef)` = el tope
    /// se agotó (NO es `Unsat`).
    pub(crate) fn step(&mut self) -> Option<SatResult> {
        match self.solver.solve(&self.assumptions, Some(self.slice)) {
            SatResult::Undef if self.explored() >= self.cap => Some(SatResult::Undef),
            SatResult::Undef => None,
            decidido => Some(decidido),
        }
    }
}

/// Lo que hace falta del [`Encoding`] para leer el modelo.
struct Encoded {
    run: SatRun,
    creases: Vec<Option<crate::assignment::encode::CreaseLits>>,
    activations: Vec<Activation>,
    /// La `P` de los contornos, si hay.
    parity: Option<Lit>,
    unchecked: usize,
    /// Vueltas a las capas ya terminadas (sin solución).
    rounds: u32,
    /// El conflicto de la última vuelta: con él, un `Unsat` del SAT es `Unsatisfiable`.
    last: Option<Unsatisfiability>,
}

/// Las capas globales en curso, con lo que hace falta para leer su resultado y, si no hay
/// solución, volver al SAT con el nogood.
struct GlobalRun {
    job: Box<MvAssignJob>,
    unfolded: Vec<usize>,
    sat: Box<Encoded>,
    /// El modelo local de esta vuelta y su `P`.
    model: Vec<CreaseValue>,
    parity: Option<bool>,
}

enum State {
    Tables(TableJob),
    Encode(LocalTables),
    Sat(Box<Encoded>),
    Global(Box<GlobalRun>),
    Done(InterpretOutcome),
}

/// El asignador por roles como máquina de estados.
pub struct InterpretJob {
    cp: CreasePattern,
    domains: Vec<Option<CreaseDomain>>,
    params: InterpretParams,
    /// Índices de las `Reference` cuya promoción NO se ha aceptado (propuestas pendientes).
    pending: Vec<usize>,
    state: State,
    /// Unidades de trabajo hechas (una por `unit`): no depende de cómo se trocee `step`.
    units: u64,
}

/// Vértices sin comprobar: grado por encima del tope y estrellas no modelables.
fn count_unchecked(tables: &LocalTables) -> usize {
    tables
        .vertices
        .iter()
        .filter(|t| {
            matches!(t.verdict, LocalVerdict::Unchecked { .. } | LocalVerdict::Unmodellable(_))
        })
        .count()
}

/// El patrón CP' que ven las capas globales para un modelo local, con sus libres.
pub(crate) struct GlobalInput {
    /// CP con lo «sin plegar» en `Flat`, los contornos con la M/V de la `P` y los `MvReal`
    /// con la suya.
    pub(crate) cp: CreasePattern,
    /// Plegados con M/V LIBRE: los decide el global.
    pub(crate) free: Vec<bool>,
    /// Índices (de la entrada) de lo que queda «sin plegar».
    pub(crate) unfolded: Vec<usize>,
}

impl GlobalInput {
    /// Las capas sobre CP'. Sin NINGÚN libre también se buscan: una M/V fijada puede no
    /// tener orden.
    pub(crate) fn job(&self, params: AssignParams) -> MvAssignJob {
        if self.free.iter().any(|&f| f) {
            MvAssignJob::new(&self.cp, &self.free, params)
        } else {
            MvAssignJob::new_checking(&self.cp, params)
        }
    }
}

/// CP' a partir del modelo local: lo «sin plegar» pasa a `Flat`; contornos y `MvReal` quedan
/// FIJADOS; el resto, plegado y LIBRE. `domains` y `model` van en paralelo a `cp.creases`.
pub(crate) fn global_input(
    cp: &CreasePattern,
    domains: &[Option<CreaseDomain>],
    model: &[CreaseValue],
) -> GlobalInput {
    let mut cp = cp.clone();
    let mut free = vec![false; cp.creases.len()];
    let mut unfolded = Vec::new();
    for (i, value) in model.iter().enumerate() {
        let c = &mut cp.creases[i];
        match (*value, domains[i]) {
            // Borde, auxiliar, referencia sin promover: no se pliegan. Un M/V de marcador
            // (referencia sin promover) pasa a `Flat`; el resto queda como estaba.
            (CreaseValue::NotVariable, _) => {
                if c.assignment.is_fold() {
                    c.assignment = CreaseAssignment::Flat;
                }
            }
            (CreaseValue::Unfolded, _) => {
                c.assignment = CreaseAssignment::Flat;
                unfolded.push(i);
            }
            (CreaseValue::Folded { mountain }, Some(d)) => match d.mv {
                // El M/V real, tal cual.
                MvDomain::Drawn => {}
                // Contorno: lo que dicta la `P` del SAT.
                MvDomain::Parity(_) => {
                    c.assignment = if mountain {
                        CreaseAssignment::Mountain
                    } else {
                        CreaseAssignment::Valley
                    };
                }
                // Plegado y LIBRE: lo decide el global.
                MvDomain::Free => free[i] = true,
            },
            (CreaseValue::Folded { .. }, None) => {
                unreachable!("un pliegue plegado tiene dominio")
            }
        }
    }
    GlobalInput { cp, free, unfolded }
}

impl InterpretJob {
    /// `roles` va en paralelo a `cp.creases`. Un pliegue que no es M/V en el patrón (borde,
    /// auxiliar, corte) no es variable, tenga el rol que tenga.
    pub fn new(
        cp: &CreasePattern,
        roles: &[CreaseRole],
        params: InterpretParams,
    ) -> Result<InterpretJob, InterpretError> {
        if roles.len() != cp.creases.len() {
            return Err(InterpretError::LengthMismatch {
                creases: cp.creases.len(),
                roles: roles.len(),
            });
        }
        let domains: Vec<Option<CreaseDomain>> = roles
            .iter()
            .zip(&cp.creases)
            .map(|(&r, c)| {
                c.assignment
                    .is_fold()
                    .then(|| crease_domain(r, params.promote_references))
                    .flatten()
            })
            .collect();
        let tables = TableJob::new(cp, &domains, params.tables)
            .expect("domains y cp.creases van en paralelo por construccion");
        let pending = if params.promote_references {
            Vec::new()
        } else {
            (0..roles.len()).filter(|&i| roles[i] == CreaseRole::Reference).collect()
        };
        Ok(InterpretJob {
            cp: cp.clone(),
            domains,
            params,
            pending,
            state: State::Tables(tables),
            units: 0,
        })
    }

    /// Las `Reference` que el cálculo dejó FUERA porque su promoción a pliegue no se aceptó
    /// (índices de la entrada, en orden). No se pliegan ni cambian de estado; son la materia
    /// de la propuesta «pasar la referencia a pliegue» que el informe debe mencionar. El job
    /// nunca promueve una: solo [`InterpretParams::promote_references`] las mete al cálculo.
    pub fn pending_references(&self) -> Vec<usize> {
        self.pending.clone()
    }

    /// Unidades de trabajo hechas hasta ahora. Es la misma con cualquier troceo de `step`.
    pub fn units_done(&self) -> u64 {
        self.units
    }

    /// Hace hasta `max_units` unidades (mínimo 1) y dice cómo va.
    pub fn step(&mut self, max_units: u64) -> InterpretStatus {
        let mut budget = max_units.max(1);
        while budget > 0 && !matches!(self.state, State::Done(_)) {
            self.unit();
            budget -= 1;
        }
        self.status()
    }

    fn status(&self) -> InterpretStatus {
        match &self.state {
            State::Done(o) => InterpretStatus::Done(o.clone()),
            State::Tables(job) => InterpretStatus::Running {
                phase: InterpretPhase::Tables,
                done: job.done(),
                total: self.cp.vertices.len() as u64,
            },
            State::Encode(_) => {
                InterpretStatus::Running { phase: InterpretPhase::Encode, done: 0, total: 1 }
            }
            State::Sat(e) => InterpretStatus::Running {
                phase: InterpretPhase::Sat,
                done: e.run.explored().min(self.params.sat_conflict_cap),
                total: self.params.sat_conflict_cap,
            },
            State::Global(g) => InterpretStatus::Running {
                phase: InterpretPhase::Global,
                done: g.job.units_done(),
                total: 0,
            },
        }
    }

    /// UNA unidad de trabajo.
    fn unit(&mut self) {
        self.units += 1;
        let state = std::mem::replace(
            &mut self.state,
            State::Done(InterpretOutcome::TooExpensive { stage: Stage::Local, explored: 0 }),
        );
        self.state = match state {
            State::Tables(mut job) => {
                if job.step(1) == TableStatus::Done {
                    match job.into_tables() {
                        Some(t) => State::Encode(t),
                        None => unreachable!("TableStatus::Done implica tablas"),
                    }
                } else {
                    State::Tables(job)
                }
            }
            State::Encode(tables) => self.encode_unit(&tables),
            State::Sat(mut e) => match e.run.step() {
                None => State::Sat(e),
                Some(r) => self.sat_outcome(e, r),
            },
            State::Global(mut g) => match g.job.step(1) {
                AssignStatus::Running { .. } => State::Global(g),
                AssignStatus::Done => self.global_outcome(*g),
            },
            done @ State::Done(_) => done,
        };
    }

    fn encode_unit(&self, tables: &LocalTables) -> State {
        let vacios: Vec<NotFlatVertex> = tables
            .not_flat()
            .map(|(vertex, reason)| NotFlatVertex { vertex, reason: reason.clone() })
            .collect();
        let unchecked = count_unchecked(tables);
        if !vacios.is_empty() {
            return State::Done(InterpretOutcome::NotFlat { vertices: vacios, unchecked });
        }
        let enc = encode(&self.cp, &self.domains, tables)
            .expect("domains y cp.creases van en paralelo por construccion");
        let Encoding { solver, creases, activations, parity } = enc;
        let asunciones = activations.iter().map(|a| a.lit).collect();
        let run =
            SatRun::new(solver, asunciones, self.params.sat_slice, self.params.sat_conflict_cap);
        State::Sat(Box::new(Encoded {
            run,
            creases,
            activations,
            parity,
            unchecked,
            rounds: 0,
            last: None,
        }))
    }

    fn sat_outcome(&self, mut e: Box<Encoded>, r: SatResult) -> State {
        match r {
            SatResult::Undef => State::Done(InterpretOutcome::TooExpensive {
                stage: Stage::Local,
                explored: e.run.explored(),
            }),
            // Tras una vuelta sin solución, es la suma de los nogoods la que deja al SAT sin
            // modelo: ninguna elección local tiene orden de capas.
            SatResult::Unsat if e.last.is_some() => State::Done(InterpretOutcome::Unsatisfiable {
                conflict: e.last.take().expect("comprobado"),
                rounds: e.rounds,
            }),
            SatResult::Unsat => {
                let nucleo = e.run.solver.unsat_core();
                let vertices = e
                    .activations
                    .iter()
                    .filter(|a| nucleo.contains(&a.lit))
                    .map(|a| a.vertex)
                    .collect();
                State::Done(InterpretOutcome::LocallyUnsat { vertices })
            }
            SatResult::Sat => {
                let creases: Vec<CreaseValue> = e
                    .creases
                    .iter()
                    .map(|c| match c {
                        None => CreaseValue::NotVariable,
                        Some(l) if !e.run.solver.value(l.fold) => CreaseValue::Unfolded,
                        Some(l) => CreaseValue::Folded { mountain: e.run.solver.value(l.mountain) },
                    })
                    .collect();
                let parity = e.parity.map(|p| e.run.solver.value(p));
                self.start_global(e, creases, parity)
            }
        }
    }

    /// CP' y los libres a partir del modelo local, y arranque de las capas.
    fn start_global(
        &self,
        sat: Box<Encoded>,
        model: Vec<CreaseValue>,
        parity: Option<bool>,
    ) -> State {
        let input = global_input(&self.cp, &self.domains, &model);
        let job = Box::new(input.job(self.params.assign));
        State::Global(Box::new(GlobalRun { job, unfolded: input.unfolded, sat, model, parity }))
    }

    /// Una vuelta sin orden de capas: su nogood al SAT y otra vuelta, o el veredicto.
    fn nogood_round(
        &self,
        mut sat: Box<Encoded>,
        model: &[CreaseValue],
        parity: Option<bool>,
        conflict: Unsatisfiability,
        convex: Option<CreasePattern>,
        rounds: u32,
    ) -> State {
        // Sin convexificado (no ocurre: hubo capas) el nogood es el de respaldo: TODO.
        let n = self.cp.creases.len();
        let e = convex.map_or_else(|| (0..n).collect(), |c| nogood_creases(&c, n, &conflict));
        let clause = nogood_clause(&e, &self.domains, model, parity);
        if clause.is_empty() {
            return State::Done(InterpretOutcome::Unsatisfiable { conflict, rounds });
        }
        if rounds >= self.params.max_rounds {
            return State::Done(InterpretOutcome::TooExpensive {
                stage: Stage::Rounds,
                explored: u64::from(rounds),
            });
        }
        let lits: Vec<Lit> = clause
            .iter()
            .map(|l| match *l {
                NogoodLit::Fold { crease, folded } => {
                    let f = sat.creases[crease].expect("un pliegue opcional es variable").fold;
                    if folded {
                        !f
                    } else {
                        f
                    }
                }
                NogoodLit::Parity { value } => {
                    let p = sat.parity.expect("hay contornos: hay P");
                    if value {
                        !p
                    } else {
                        p
                    }
                }
            })
            .collect();
        // Si el solver queda ya insatisfacible, la próxima rebanada dice `Unsat`.
        sat.run.solver.add_clause(&lits);
        sat.rounds = rounds;
        sat.last = Some(conflict);
        State::Sat(sat)
    }

    fn global_outcome(&self, g: GlobalRun) -> State {
        let GlobalRun { job, unfolded, sat, model, parity } = g;
        let (unchecked, rounds) = (sat.unchecked, sat.rounds + 1);
        let explored = job.units_done();
        let convex = job.convex_input().cloned();
        State::Done(match job.into_outcome() {
            Some(AssignOutcome::Assigned(assigned)) => {
                InterpretOutcome::Assigned { assigned, unfolded, unchecked, rounds }
            }
            Some(AssignOutcome::Unsatisfiable(conflict)) => {
                return self.nogood_round(sat, &model, parity, conflict, convex, rounds);
            }
            Some(AssignOutcome::TooExpensive { .. }) => {
                InterpretOutcome::TooExpensive { stage: Stage::Global, explored }
            }
            Some(AssignOutcome::NotFlat(d)) => {
                InterpretOutcome::Global(GlobalFailure::NotFlat { issues: d.issues.len() })
            }
            Some(AssignOutcome::PinnedVertices(issues)) => {
                let vertices = issues
                    .iter()
                    .filter_map(|i| match i {
                        crate::flat_diagnosis::FlatIssue::LocalFlatFold { vertex, .. } => {
                            Some(*vertex)
                        }
                        _ => None,
                    })
                    .collect();
                InterpretOutcome::Global(GlobalFailure::PinnedVertices { vertices })
            }
            Some(AssignOutcome::Failed(e)) => {
                InterpretOutcome::Global(GlobalFailure::Failed(format!("{e:?}")))
            }
            // `new_checking` no devuelve `NothingFree` y con libres tampoco: no llega aquí.
            Some(AssignOutcome::NothingFree) | None => InterpretOutcome::Global(
                GlobalFailure::Failed("las capas no devolvieron veredicto".into()),
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assignment::domain::crease_domain;
    use crate::assignment::role::CreaseRole;
    use crate::assignment::sat::{tests::palomar, SatResult, SatSolver};
    use crate::assignment::table::tests::permitida;
    use crate::assignment::table::{build_tables, LocalVerdict};
    use crate::cp::{CreaseAssignment, CreasePattern};
    use crate::planar::{planarize, Segment};

    /// Rejilla `n`×`n` de papel de lado `n` con todas las lineas enteras (valles) y, si
    /// `diagonal`, un trazo extra de (1,1) a (2,2): deja grado 5 en sus dos extremos.
    fn rejilla(n: usize, diagonal: bool) -> CreasePattern {
        let mut segs = Vec::new();
        for k in 1..n {
            let k = k as f64;
            segs.push(Segment::valley((k, 0.0), (k, n as f64)));
            segs.push(Segment::valley((0.0, k), (n as f64, k)));
        }
        if diagonal {
            segs.push(Segment::valley((1.0, 1.0), (2.0, 2.0)));
        }
        planarize(n as f64, &segs).expect("planariza")
    }

    /// Rol por trazo: `Border` en los bordes del papel; en los demas, `f(es_vertical)`.
    fn roles(cp: &CreasePattern, f: impl Fn(bool) -> CreaseRole) -> Vec<CreaseRole> {
        cp.creases
            .iter()
            .map(|c| {
                if !c.assignment.is_fold() {
                    return CreaseRole::Border;
                }
                let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
                f((a.x - b.x).abs() < 1e-9)
            })
            .collect()
    }

    fn correr(job: &mut InterpretJob, por_paso: u64) -> (InterpretOutcome, u64) {
        let mut pasos = 0;
        loop {
            pasos += 1;
            if let InterpretStatus::Done(o) = job.step(por_paso) {
                return (o, pasos);
            }
            assert!(pasos < 100_000, "no termina");
        }
    }

    #[test]
    fn interpret_job_independiente_del_troceo() {
        let todas_crestas = |_: bool| CreaseRole::Ridge;
        let paridad_0 = |_: bool| CreaseRole::Contour { parity: 0 };
        // (patron, roles, que veredicto se espera)
        let casos: Vec<(&str, CreasePattern, Vec<CreaseRole>)> = {
            let ok = rejilla(4, false);
            let impar = rejilla(4, true);
            let contornos = rejilla(2, false);
            vec![
                ("local_ok", ok.clone(), roles(&ok, todas_crestas)),
                ("impar", impar.clone(), roles(&impar, todas_crestas)),
                ("paridad_imposible", contornos.clone(), roles(&contornos, paridad_0)),
            ]
        };
        let (mut resueltos, mut no_planos, mut sin_local) = (0, 0, 0);
        for (nombre, cp, roles) in &casos {
            // Rebanada de SAT de 1 conflicto: el veredicto no puede depender de ella ni del
            // numero de unidades por paso.
            let params = InterpretParams { sat_slice: 1, ..InterpretParams::default() };
            let mut a = InterpretJob::new(cp, roles, params).expect("job");
            let (de_uno, pasos_uno) = correr(&mut a, 1);
            let mut b = InterpretJob::new(cp, roles, params).expect("job");
            let (de_golpe, pasos_golpe) = correr(&mut b, u64::MAX);
            assert_eq!(de_uno, de_golpe, "{nombre}");
            assert_eq!(pasos_golpe, 1, "{nombre}: step(MAX) termina de una");
            assert!(pasos_uno > pasos_golpe, "{nombre}: step(1) trocea ({pasos_uno})");
            // Y con la rebanada por defecto, tambien.
            let mut c = InterpretJob::new(cp, roles, InterpretParams::default()).expect("job");
            assert_eq!(correr(&mut c, 3).0, de_golpe, "{nombre}: rebanada por defecto");
            // Un job terminado sigue devolviendo lo mismo.
            assert_eq!(a.step(1), InterpretStatus::Done(de_uno.clone()), "{nombre}");
            match &de_uno {
                InterpretOutcome::Assigned { assigned, unchecked, .. } => {
                    resueltos += 1;
                    assert_eq!(*unchecked, 0);
                    // Lo que las capas asignaron cumple las tablas locales (M/V y plegado).
                    let creases: Vec<CreaseValue> = cp
                        .creases
                        .iter()
                        .zip(&assigned.assignment)
                        .map(|(c, a)| match (c.assignment.is_fold(), a) {
                            (false, _) => CreaseValue::NotVariable,
                            (true, CreaseAssignment::Flat) => CreaseValue::Unfolded,
                            (true, a) => {
                                CreaseValue::Folded { mountain: *a == CreaseAssignment::Mountain }
                            }
                        })
                        .collect();
                    // El modelo cumple cada tabla local.
                    let doms: Vec<_> =
                        roles
                            .iter()
                            .zip(&cp.creases)
                            .map(|(&r, c)| {
                                if c.assignment.is_fold() {
                                    crease_domain(r, false)
                                } else {
                                    None
                                }
                            })
                            .collect();
                    let tablas = build_tables(cp, &doms).expect("tablas");
                    for vt in &tablas.vertices {
                        assert!(matches!(vt.verdict, LocalVerdict::Table(_)));
                        let (mut folded, mut mountain) = (0u32, 0u32);
                        for (p, &c) in vt.creases.iter().enumerate() {
                            match creases[c] {
                                CreaseValue::Unfolded | CreaseValue::NotVariable => {}
                                CreaseValue::Folded { mountain: m } => {
                                    folded |= 1 << p;
                                    mountain |= u32::from(m) << p;
                                }
                            }
                        }
                        assert!(permitida(vt, folded, mountain), "{nombre}: vertice {}", vt.vertex);
                    }
                    // Los bordes del papel no son variables; las crestas pliegan siempre.
                    for (c, v) in cp.creases.iter().zip(&creases) {
                        assert_eq!(
                            *v == CreaseValue::NotVariable,
                            c.assignment == CreaseAssignment::Border,
                            "{nombre}"
                        );
                    }
                }
                InterpretOutcome::NotFlat { vertices, .. } => {
                    no_planos += 1;
                    assert_eq!(vertices.len(), 2, "{nombre}: los dos extremos de la diagonal");
                }
                InterpretOutcome::LocallyUnsat { vertices } => {
                    sin_local += 1;
                    assert_eq!(vertices.len(), 1, "{nombre}: el vertice central");
                }
                otro => panic!("{nombre}: {otro:?}"),
            }
        }
        assert_eq!((resueltos, no_planos, sin_local), (1, 1, 1), "un caso por veredicto");
    }

    #[test]
    fn rebanadas_de_sat_no_cambian_el_veredicto_y_el_tope_corta() {
        // Palomar PHP(8, 7): Unsat y DURO. Con rebanadas de 50 conflictos hacen falta varias;
        // de 10^6, una. Mismo veredicto.
        let mut finas = SatRun::new(SatSolver::new(), Vec::new(), 50, u64::MAX);
        palomar(&mut finas.solver, 8);
        let mut rebanadas = 0;
        let veredicto = loop {
            rebanadas += 1;
            if let Some(r) = finas.step() {
                break r;
            }
        };
        assert_eq!(veredicto, SatResult::Unsat);
        assert!(rebanadas > 1, "{rebanadas}");
        let mut gruesa = SatRun::new(SatSolver::new(), Vec::new(), 1_000_000, u64::MAX);
        palomar(&mut gruesa.solver, 8);
        assert_eq!(gruesa.step(), Some(SatResult::Unsat));
        // Tope: con 10 por rebanada y tope 100, termina en Undef (NUNCA Unsat) sin pasarse.
        let mut corta = SatRun::new(SatSolver::new(), Vec::new(), 10, 100);
        palomar(&mut corta.solver, 10);
        let r = loop {
            if let Some(r) = corta.step() {
                break r;
            }
        };
        assert_eq!(r, SatResult::Undef);
        assert!((100..=110).contains(&corta.explored()), "{}", corta.explored());
    }
}
