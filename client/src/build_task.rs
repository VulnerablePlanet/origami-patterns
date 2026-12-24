//! «Construir 3D» FUERA del hilo principal, y CANCELABLE.
//!
//! # El problema
//!
//! `Enter` en el editor valida el patrón (`validate_crease_pattern`) y resuelve
//! su trayectoria (`FoldModel::from_cp`, con `bar_hinge_solve` dentro). Con los
//! patrones de juguete eso son milisegundos, pero con uno importado de la
//! comunidad son minutos: medido, la validación de un CP de 886 creases no
//! terminaba en 10 minutos. Todo eso corría DENTRO de un sistema de Bevy, así que
//! el frame no acababa: la ventana se congelaba y ningún indicador podía
//! girar, porque pintar es justo lo que el frame bloqueado no hacía.
//!
//! # La solución
//!
//! El cálculo es una función PURA ([`figure_protocol::run_build`]: CP →
//! [`BuildOutcome`]) que corre fuera del hilo de la ventana. `editor_build` la
//! lanza y `editor_build_finish` recoge el resultado cuando llega, con el mismo
//! camino de documento nuevo de siempre. Mientras tanto el editor sigue vivo y la
//! barra de estado dice que calcula, con un botón «Cancelar».
//!
//! * **Escritorio**: una tarea del `AsyncComputeTaskPool` de Bevy (hilos reales).
//!   La cancelación es COOPERATIVA: una bandera atómica que `run_build` consulta
//!   antes de cada pieza cara del solver (el mayor intervalo medido entre dos
//!   consultas es de 1,4 s). La interfaz queda libre al instante; la CPU, como
//!   tarde, al acabar la pieza en curso.
//! * **Web**: el pool de Bevy NO sirve: en `wasm32` `spawn` es
//!   `wasm_bindgen_futures::spawn_local`, o sea el hilo de la página, y un bloque
//!   sin `await` es una sola ejecución ininterrumpible (medido: tareas largas de
//!   minutos). El build corre en un segundo Web Worker (`worker_slot`, ranura
//!   `Build`) y se cancela con `terminate()`. Si el worker no puede arrancar, se
//!   cae al camino de siempre (el pool en el hilo de la página), que no se puede
//!   cancelar pero tampoco deja el botón muerto.
//!
//! El resultado llega por un canal con la forma del protocolo
//! ([`WorkerMsg::Built`]) y lleva el `job` que lo pidió: el de un trabajo
//! cancelado o sustituido que llega tarde se descarta, y un pánico dentro del
//! cálculo llega como `Crashed` (nunca queda la interfaz «calculando» para
//! siempre).
//!
//! # Una sola pregunta cara
//!
//! Lo caro de todo esto es UNA pregunta: «¿pliega rígido?» (`bar_hinge_solve`).
//! El paso a 3D la hacía TRES veces sobre el mismo patrón: al validar en
//! `Enter`, al revalidar en el camino de física y dentro de
//! `PhysicsSession::folded_from_pattern`. Ahora `run_build` valida con
//! `validate_and_solve_with`, que devuelve la respuesta del solver, y la
//! reutiliza: la trayectoria para el modelo rígido, o el error como `RigidHint`
//! para que la física no vuelva a preguntar. El resultado lleva la sesión de
//! física YA montada, así que el hilo principal no repite el solver. `Enter` y
//! `F6` son la misma tarea.
//!
//! # Si el dibujo cambia a mitad
//!
//! El resultado se tira (describiría otro dibujo) y, además, se AVISA al cálculo
//! para que pare: ya no se gasta CPU en algo que nadie va a ver.

use bevy::prelude::*;
use bevy::tasks::AsyncComputeTaskPool;
use editor_core::document::EditorDocument;
use engine::cp::CreasePattern;
use engine::physics::{PhysicsSession, RigidHint};
use engine::validate::ValidationReport;
use figure_protocol::{BuildKind, BuildOutcome, BuildReason, WorkerMsg};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};

use crate::editor::BuildFeedback;
use crate::fold_model::FoldModel;

/// Qué pidió el usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildRequest {
    /// `Enter` / «Construir 3D»: por el camino rígido certificado si se puede,
    /// y por física si lo único que falla es el plegado rígido.
    Rigid,
    /// «Plegar por física» / `F6`: directamente por física.
    Physics,
}

/// Por qué se acabó plegando por física: cambia el aviso que ve el usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicsReason {
    /// Se pidió el camino rígido y el patrón no lo tiene.
    NotRigid,
    /// Se pidió la física directamente.
    Requested,
}

/// Veredicto de un «Construir 3D», calculado fuera del hilo principal.
pub enum BuildComputation {
    /// Valida y tiene trayectoria rígida: listo para cargarse como documento 3D.
    Ready(Box<FoldModel>),
    /// Sesión de FÍSICA ya montada. Lleva el informe porque los avisos
    /// (Kawasaki, Maekawa, GDL) salen de él.
    Physics {
        session: Box<PhysicsSession>,
        cp: CreasePattern,
        // En caja: el informe creció con `rigid_blockers` y el enum pasaba del
        // umbral de `large_enum_variant`.
        report: Box<ValidationReport>,
        reason: PhysicsReason,
        /// Lo que ya se sabe del solver rígido de este patrón (lo reutiliza F5).
        rigid_hint: RigidHint,
    },
    /// No valida por otra causa (colisión, …). Lleva el CP para localizar cada
    /// violación en el lienzo.
    Invalid { cp: CreasePattern, report: ValidationReport },
    /// No se pudo construir nada (trayectoria o sesión); el texto dice por qué.
    Failed(String),
}

// A mano: ni `FoldModel` ni `PhysicsSession` son `Debug` (no caben en un log).
impl std::fmt::Debug for BuildComputation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready(model) => write!(f, "Ready({} frames)", model.trajectory.frames.len()),
            Self::Physics { reason, report, .. } => {
                write!(f, "Physics({reason:?}, dof={:?})", report.rigid_dof)
            }
            Self::Invalid { report, .. } => write!(f, "Invalid({report:?})"),
            Self::Failed(err) => write!(f, "Failed({err})"),
        }
    }
}

impl From<BuildRequest> for BuildKind {
    fn from(request: BuildRequest) -> BuildKind {
        match request {
            BuildRequest::Rigid => BuildKind::Rigid,
            BuildRequest::Physics => BuildKind::Physics,
        }
    }
}

impl From<BuildReason> for PhysicsReason {
    fn from(reason: BuildReason) -> PhysicsReason {
        match reason {
            BuildReason::NotRigid => PhysicsReason::NotRigid,
            BuildReason::Requested => PhysicsReason::Requested,
        }
    }
}

/// Lo que «Cancelar» (el botón de la barra, el de la barra de estado o `Escape`) detiene ahora.
///
/// # Por qué no es solo la construcción
///
/// En el escritorio la construcción de un patrón grande dura poco (Hu Tao: 0,7 s medidos) y lo
/// LARGO llega después, ya en 3D: el recorrido de la física («Plegando por fisica… N%», 17 s con
/// Hu Tao), el plegado completo («Calculando el plegado: etapa k de N», 31 s con GenericMan16) y
/// el afinado. Con «Cancelar» atado solo a la construcción, Esc no hacía nada justo mientras el
/// usuario veía calcular.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelTarget {
    /// La construcción en vuelo («Calculando el plegado…»).
    Build,
    /// El recorrido de la física de un 3D recién construido. Sin él no hay 3D que recorrer, así
    /// que cancelar es deshacer el «Simular en 3D»: se vuelve al editor sin sesión ni trabajo.
    Simulation,
    /// El afinado: se para y se queda lo ya afinado (como la red de seguridad del coste).
    Refinement,
    /// El plegado completo (figura y pista): como el «Cancelar» dla vista 3D.
    FullFold,
}

/// Qué está calculando la aplicación, visto por «Cancelar».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkInFlight {
    /// Hay una construcción en vuelo.
    pub build: bool,
    /// Se está en la vista 3D (en el 2D el trabajo del 3D está en PAUSA).
    pub in_3d: bool,
    /// La física calcula el recorrido (y no lo tapa la pista).
    pub folding: bool,
    /// La física afina el recorrido.
    pub refining: bool,
    /// Se calcula el plegado completo (figura o pista).
    pub full_fold: bool,
}

/// Lo que «Cancelar» detiene, si hay algo (ver [`CancelTarget`]). Pura.
pub fn cancel_target(w: WorkInFlight) -> Option<CancelTarget> {
    if w.build {
        return Some(CancelTarget::Build);
    }
    if !w.in_3d {
        return None;
    }
    if w.folding {
        Some(CancelTarget::Simulation)
    } else if w.refining {
        Some(CancelTarget::Refinement)
    } else if w.full_fold {
        Some(CancelTarget::FullFold)
    } else {
        None
    }
}

/// Lee [`WorkInFlight`] de los recursos. `build`: si hay construcción en vuelo.
pub fn work_in_flight(
    build: bool,
    in_editor_2d: bool,
    physics: &crate::app::PhysicsSessionRes,
    figure: &crate::final_figure::FinalFigureRes,
) -> WorkInFlight {
    // Con la pista al mando la física calla (`sync_physics_mesh`): no calcula nada que cancelar.
    let session = physics.0.as_ref().filter(|_| !figure.drives).map(|v| &v.session);
    WorkInFlight {
        build,
        in_3d: !in_editor_2d,
        folding: session.is_some_and(|s| s.is_building_trajectory()),
        refining: session.is_some_and(|s| s.is_refining()),
        full_fold: figure.is_busy(),
    }
}

/// Lo que devuelve el cálculo (en el hilo de fondo o en el worker) convertido al veredicto de
/// siempre. Lo único que se hace aquí, en el hilo principal, es `FoldModel::from_trajectory`
/// (hojas y grosor del modelo rígido): barato frente al solver.
fn computation_of(outcome: BuildOutcome) -> BuildComputation {
    match outcome {
        BuildOutcome::Ready { cp, trajectory } => {
            match FoldModel::from_trajectory(cp, trajectory) {
                Ok(model) => BuildComputation::Ready(Box::new(model)),
                Err(err) => BuildComputation::Failed(err),
            }
        }
        BuildOutcome::Physics { session, cp, report, reason, rigid_hint } => {
            BuildComputation::Physics { session, cp, report, reason: reason.into(), rigid_hint }
        }
        BuildOutcome::Invalid { cp, report } => BuildComputation::Invalid { cp, report: *report },
        BuildOutcome::Failed(err) => BuildComputation::Failed(err),
    }
}

/// Validación local OBLIGATORIA + trayectoria (o sesión de física), SIN hilo ni cancelación: la
/// misma función que corre en el fondo, para los tests.
#[cfg(test)]
pub fn compute_build(cp: CreasePattern, request: BuildRequest) -> BuildComputation {
    let outcome = figure_protocol::run_build(cp, request.into(), &|| true)
        .expect("sin cancelar siempre hay resultado");
    computation_of(outcome)
}

/// Lo que el 3D en memoria sabe de SU origen: el documento del editor del que
/// salió, el tipo de construcción y el veredicto que se mostró.
///
/// # Por qué existe
///
/// «Editor 2D» ↔ «Simular en 3D» reconstruía todo desde cero aunque el dibujo
/// no se hubiera tocado: validar, resolver la trayectoria o montar la física y,
/// después, el precálculo del recorrido y el afinado NEB, que en un patrón
/// grande cuestan segundos o decenas de segundos. Y mientras tanto el modelo 3D
/// y la sesión de física seguían intactos en memoria, esperando.
///
/// Se compara el DOCUMENTO COMPLETO (`EditorDocument: PartialEq`, lo mismo que
/// hace [`EditorBuildTaskRes::poll`]) y NO `validation_hash`: ese hash solo
/// cubre la geometría que se valida, y el papel o un volteo cambian el 3D sin
/// moverlo. Si se cambia algo y se deshace, el documento vuelve a ser igual y la
/// copia vuelve a servir.
///
/// # La trampa
///
/// El modelo 3D (y la sesión de física) pueden sustituirse SIN tocar el
/// documento del editor: presets 1/2, candidatos de IA, resultado del VAE, el
/// reinicio de la física con F5. En cada uno de esos caminos la copia se
/// INVALIDA con [`Built3dRes::invalidate`]; si no, «Simular en 3D» enseñaría el
/// preset en vez del patrón del usuario.
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltFrom {
    document: EditorDocument,
    request: BuildRequest,
    feedback: BuildFeedback,
}

/// El origen del 3D que está en memoria (ver [`BuiltFrom`]); `None` = no se
/// sabe, así que la siguiente construcción se calcula.
#[derive(Resource, Default, Debug)]
pub struct Built3dRes {
    from: Option<BuiltFrom>,
    foreign: Option<ForeignModel>,
    /// Hay cargado un papel que el usuario pidió ver. Al abrir un proyecto NO lo hay: en memoria
    /// está el patrón de ejemplo del arranque, que no es de nadie y no se enseña.
    has_paper: bool,
}

/// Un modelo 3D que NO sale del documento del editor y está a la vista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForeignModel {
    /// Una forma predefinida (teclas 1 y 2).
    Preset,
    /// Un candidato de la lista (RePág/AvPág).
    Candidate,
    /// Una forma que generó la IA (tecla G).
    Generated,
}

impl ForeignModel {
    /// Cómo se nombra al modelo en la vista 3D («una forma predefinida»…).
    pub fn label(self) -> &'static str {
        match self {
            ForeignModel::Preset => "una forma predefinida",
            ForeignModel::Candidate => "un candidato de la lista",
            ForeignModel::Generated => "una forma generada por la IA",
        }
    }
}

impl Built3dRes {
    /// Anota el 3D que acaba de aplicarse. Un `Rigid` que acabó en física cuenta
    /// como `Rigid`: es lo que el usuario pidió, y pedirlo otra vez da lo mismo.
    pub fn record(
        &mut self,
        document: EditorDocument,
        request: BuildRequest,
        feedback: BuildFeedback,
    ) {
        self.from = Some(BuiltFrom { document, request, feedback });
        self.foreign = None;
        self.has_paper = true;
    }

    /// Anota que lo que se ve es un modelo AJENO al documento: la copia se olvida
    /// (ver [`Built3dRes::invalidate`]) y la vista 3D deja de hablar del
    /// patrón del editor. [`Built3dRes::record`] lo restablece.
    pub fn show_foreign(&mut self, kind: ForeignModel) {
        self.from = None;
        self.foreign = Some(kind);
        self.has_paper = true;
    }

    /// ¿El papel en memoria es algo que el usuario pidió ver, y no el ejemplo del arranque?
    pub fn has_paper(&self) -> bool {
        self.has_paper
    }

    /// ¿Lo que se ve en 3D es el patrón del editor? (No se sabe → sí: un proyecto que
    /// se abre directamente en 3D es legítimo.)
    pub fn shows_document(&self) -> bool {
        self.foreign.is_none()
    }

    /// El modelo ajeno que está a la vista, si lo hay.
    pub fn foreign(&self) -> Option<ForeignModel> {
        self.foreign
    }

    /// Olvida el origen: el 3D en memoria ya no describe ningún documento.
    pub fn invalidate(&mut self) {
        self.from = None;
    }

    /// Si el 3D en memoria es EXACTAMENTE lo que produciría construir `document`
    /// con `request`, el veredicto que se mostró entonces; si no, `None` y hay
    /// que calcular.
    pub fn reusable(
        &self,
        document: &EditorDocument,
        request: BuildRequest,
    ) -> Option<&BuildFeedback> {
        self.from
            .as_ref()
            .filter(|built| built.request == request && built.document == *document)
            .map(|built| &built.feedback)
    }
}

/// Condición de los sistemas que tocan o pintan el papel de siempre (ver [`Built3dRes::has_paper`]).
pub fn has_paper(built: Res<Built3dRes>) -> bool {
    built.has_paper()
}

/// Una construcción en vuelo y el documento que la originó.
pub struct PendingBuild {
    /// Identificador del trabajo: un resultado con otro `job` es de uno cancelado o sustituido.
    job: u64,
    /// Por aquí llega el resultado (`Built`) o el pánico (`Crashed`).
    inbox: Mutex<Receiver<WorkerMsg>>,
    /// Cómo se avisa al cálculo de que pare.
    canceller: Canceller,
    snapshot: EditorDocument,
    request: BuildRequest,
    /// Con un worker remoto: el patrón y el tipo, para repetir el cálculo en el pool si el
    /// worker no puede arrancar (el camino de siempre).
    fallback: Option<(CreasePattern, BuildKind)>,
    /// Para que los tests cuelen mensajes en el canal de ESTE trabajo.
    #[cfg(test)]
    inject: Sender<WorkerMsg>,
}

/// Cómo se avisa a un cálculo en vuelo de que pare.
enum Canceller {
    /// Hilo del pool: una bandera que su `keep_going` lee.
    Flag(Arc<AtomicBool>),
    /// Web Worker: `terminate()` (el bucle del worker es síncrono, no atiende mensajes).
    Remote(Arc<dyn Fn() + Send + Sync>),
}

impl Canceller {
    /// Pide que pare: la bandera, o terminar el worker.
    fn stop(&self) {
        match self {
            Canceller::Flag(flag) => flag.store(true, Ordering::Relaxed),
            Canceller::Remote(terminate) => terminate(),
        }
    }

    /// Entregado el resultado: un worker se TERMINA (devuelve su memoria); un hilo ya acabó solo.
    fn release(&self) {
        if let Canceller::Remote(terminate) = self {
            terminate();
        }
    }
}

/// Construcción 3D en curso (como mucho una).
#[derive(Resource, Default)]
pub struct EditorBuildTaskRes {
    pending: Option<PendingBuild>,
    /// Último `job` repartido.
    last_job: u64,
}

/// Lo que devuelve [`EditorBuildTaskRes::poll`] en cada frame.
#[derive(Debug)]
pub enum BuildPoll {
    /// No hay nada en vuelo.
    Idle,
    /// Sigue calculando.
    Computing,
    /// Se descartó: el dibujo cambió o se salió del editor. El resultado
    /// describiría otro documento.
    Stale,
    /// Terminó. La tarea ya no está en vuelo.
    Done(BuildComputation),
}

impl EditorBuildTaskRes {
    /// Lanza el cálculo de `cp`, que sale de `snapshot`.
    ///
    /// Escritorio: una tarea del pool con cancelación cooperativa. Web: el worker de build, que se
    /// cancela con `terminate()` (ver el módulo).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start(&mut self, cp: CreasePattern, snapshot: EditorDocument, request: BuildRequest) {
        let kind = BuildKind::from(request);
        self.start_work(snapshot, request, move |keep_going| {
            figure_protocol::run_build(cp, kind, keep_going)
        });
    }

    /// Lanza el cálculo de `cp` (web): en el worker de build, con el pool como respaldo.
    #[cfg(target_arch = "wasm32")]
    pub fn start(&mut self, cp: CreasePattern, snapshot: EditorDocument, request: BuildRequest) {
        use crate::worker_slot::{self, Slot};
        self.start_remote(
            cp,
            snapshot,
            request,
            |job, bytes, sender| worker_slot::start(Slot::Build, job, bytes, sender),
            Arc::new(|| worker_slot::cancel(Slot::Build)),
        );
    }

    /// Lanza `work` fuera del hilo de la ventana. `work` recibe el `keep_going` de la
    /// cancelación y devuelve `None` si se canceló. Si entra en pánico, el canal recibe `Crashed`
    /// (red de seguridad: la interfaz nunca queda «calculando» para siempre).
    ///
    /// Un trabajo en vuelo se CANCELA antes de empezar el nuevo.
    pub fn start_work<F>(&mut self, snapshot: EditorDocument, request: BuildRequest, work: F)
    where
        F: FnOnce(&dyn Fn() -> bool) -> Option<BuildOutcome> + Send + 'static,
    {
        self.cancel();
        self.last_job += 1;
        let job = self.last_job;
        let (tx, inbox) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let sender = tx.clone();
        AsyncComputeTaskPool::get()
            .spawn(async move {
                let keep_going = || !flag.load(Ordering::Relaxed);
                let msg = match catch_unwind(AssertUnwindSafe(|| work(&keep_going))) {
                    Ok(Some(outcome)) => WorkerMsg::Built { job, outcome: Box::new(outcome) },
                    Ok(None) => WorkerMsg::Crashed {
                        job: Some(job),
                        message: "el cálculo se canceló".to_string(),
                    },
                    Err(payload) => {
                        WorkerMsg::Crashed { job: Some(job), message: panic_text(payload.as_ref()) }
                    }
                };
                // El receptor puede haberse ido (se canceló): no hay a quién avisar.
                let _ = sender.send(msg);
            })
            .detach();
        #[cfg(not(test))]
        drop(tx);
        self.pending = Some(PendingBuild {
            job,
            inbox: Mutex::new(inbox),
            canceller: Canceller::Flag(cancel),
            snapshot,
            request,
            fallback: None,
            #[cfg(test)]
            inject: tx,
        });
    }

    /// Lanza el cálculo de `cp` en un worker REMOTO (la web): `launch` recibe el `job`, los bytes
    /// de la petición (`BuildWireRequest`) y el extremo del canal por el que contestará el worker;
    /// `terminate` lo mata (al cancelar, al entregar y al caer al camino de siempre).
    ///
    /// Si el worker no puede arrancar (`worker_slot::is_unavailable`), `poll` repite el cálculo en
    /// el pool —el camino de siempre—: no se puede cancelar, pero no deja el botón muerto.
    pub fn start_remote<L>(
        &mut self,
        cp: CreasePattern,
        snapshot: EditorDocument,
        request: BuildRequest,
        launch: L,
        terminate: Arc<dyn Fn() + Send + Sync>,
    ) where
        L: FnOnce(u64, Vec<u8>, Sender<WorkerMsg>),
    {
        self.cancel();
        self.last_job += 1;
        let job = self.last_job;
        let kind = BuildKind::from(request);
        let (tx, inbox) = channel();
        let wire = figure_protocol::BuildWireRequest::new(job, cp.clone(), kind);
        launch(job, figure_protocol::encode(&wire), tx.clone());
        self.pending = Some(PendingBuild {
            job,
            inbox: Mutex::new(inbox),
            canceller: Canceller::Remote(terminate),
            snapshot,
            request,
            fallback: Some((cp, kind)),
            #[cfg(test)]
            inject: tx,
        });
    }

    /// CANCELA la construcción en vuelo: avisa al cálculo (bandera), olvida el trabajo y libera el
    /// hueco AL INSTANTE. No toca el modelo ni el documento. Devuelve si había algo que cancelar.
    pub fn cancel(&mut self) -> bool {
        match self.pending.take() {
            Some(pending) => {
                pending.canceller.stop();
                true
            }
            None => false,
        }
    }

    /// Solo para tests: cuela un mensaje en el canal del trabajo en vuelo.
    #[cfg(test)]
    pub fn inject(&self, msg: WorkerMsg) {
        if let Some(pending) = &self.pending {
            let _ = pending.inject.send(msg);
        }
    }

    /// Solo para tests: pone en vuelo una construcción con el veredicto ya
    /// decidido, para ejercitar el camino de `editor_build_finish` que no se
    /// puede provocar con un dibujo (rechazos por colisión, fallos defensivos).
    #[cfg(test)]
    pub fn start_with_verdict(
        &mut self,
        snapshot: EditorDocument,
        request: BuildRequest,
        verdict: BuildComputation,
    ) {
        let outcome = match verdict {
            BuildComputation::Ready(model) => {
                BuildOutcome::Ready { cp: model.cp.clone(), trajectory: model.trajectory.clone() }
            }
            BuildComputation::Physics { session, cp, report, reason, rigid_hint } => {
                BuildOutcome::Physics {
                    session,
                    cp,
                    report,
                    rigid_hint,
                    reason: match reason {
                        PhysicsReason::NotRigid => BuildReason::NotRigid,
                        PhysicsReason::Requested => BuildReason::Requested,
                    },
                }
            }
            BuildComputation::Invalid { cp, report } => {
                BuildOutcome::Invalid { cp, report: Box::new(report) }
            }
            BuildComputation::Failed(err) => BuildOutcome::Failed(err),
        };
        self.start_work(snapshot, request, move |_| Some(outcome));
    }

    /// ¿Hay una construcción en vuelo?
    pub fn is_computing(&self) -> bool {
        self.pending.is_some()
    }

    /// Qué se pidió en la construcción en vuelo, si la hay. Se lee ANTES de
    /// `poll`, que al entregar el resultado suelta la tarea.
    pub fn pending_request(&self) -> Option<BuildRequest> {
        self.pending.as_ref().map(|pending| pending.request)
    }

    /// Mira la tarea sin bloquear. `current` es el documento de AHORA y
    /// `editing` si seguimos en el editor.
    pub fn poll(&mut self, current: &EditorDocument, editing: bool) -> BuildPoll {
        let Some(pending) = self.pending.as_ref() else {
            return BuildPoll::Idle;
        };
        // El resultado describiría otro documento: se tira, y se AVISA al cálculo para que pare.
        if !editing || pending.snapshot != *current {
            self.cancel();
            return BuildPoll::Stale;
        }
        // Un candado envenenado solo puede venir de un pánico del que recibe: se sigue con lo que hay.
        let inbox = pending.inbox.lock().unwrap_or_else(|e| e.into_inner());
        let step = loop {
            match inbox.try_recv() {
                // Un resultado de otro trabajo (cancelado o sustituido) no es de este.
                Ok(WorkerMsg::Built { job, outcome }) if job == pending.job => {
                    break Step::Done(computation_of(*outcome));
                }
                Ok(WorkerMsg::Crashed { job, message })
                    if job.is_none() || job == Some(pending.job) =>
                {
                    // El worker no pudo ARRANCAR: se vuelve al camino de siempre. Un pánico
                    // dentro de su cálculo no: repetirlo aquí tumbaría la página.
                    if crate::worker_slot::is_unavailable(&message) && pending.fallback.is_some() {
                        break Step::Fallback;
                    }
                    break Step::Done(BuildComputation::Failed(format!(
                        "El cálculo del plegado se interrumpió: {message}"
                    )));
                }
                Ok(_) => continue,
                Err(TryRecvError::Empty) => return BuildPoll::Computing,
                Err(TryRecvError::Disconnected) => {
                    break Step::Done(BuildComputation::Failed(
                        "El cálculo del plegado terminó sin dar resultado.".to_string(),
                    ));
                }
            }
        };
        drop(inbox);
        let pending = self.pending.take().expect("estaba en vuelo");
        // Entregado o abandonado: un worker se termina (su memoria vuelve; uno que ya murió, se
        // limpia).
        pending.canceller.release();
        match step {
            Step::Done(done) => BuildPoll::Done(done),
            Step::Fallback => {
                let (cp, kind) = pending.fallback.expect("se comprobó que lo había");
                self.start_work(pending.snapshot, pending.request, move |keep_going| {
                    figure_protocol::run_build(cp, kind, keep_going)
                });
                BuildPoll::Computing
            }
        }
    }
}

/// Qué hacer con lo que llegó por el canal.
enum Step {
    Done(BuildComputation),
    /// El worker no arrancó: repetir en el pool.
    Fallback,
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "pánico sin mensaje".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold_model::MIURA_3X3_JSON;
    use bevy::tasks::TaskPool;
    use engine::planar::SegmentAssignment;
    use figure_protocol::{BuildOutcome, WorkerMsg};
    use std::time::{Duration, Instant};

    const NON_RIGID_JSON: &str = include_str!("../../engine/tests/fixtures/non_rigid.json");

    fn miura() -> CreasePattern {
        CreasePattern::from_json_str(MIURA_3X3_JSON).unwrap()
    }

    fn doc_with_a_crease() -> EditorDocument {
        let mut doc = EditorDocument::default();
        doc.add_crease((0.0, 0.0), (1.0, 1.0), SegmentAssignment::Mountain).unwrap();
        doc
    }

    /// Espera (sin bloquear el hilo de la tarea) hasta que el poll deje de
    /// decir «calculando».
    fn poll_until_settled(res: &mut EditorBuildTaskRes, doc: &EditorDocument) -> BuildPoll {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            match res.poll(doc, true) {
                BuildPoll::Computing if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                other => return other,
            }
        }
    }

    /// GARANTIZA: lo que «Cancelar» / Esc detiene. La construcción manda en las dos vistas; en 3D,
    /// el recorrido a medias (sin él no hay 3D que recorrer) antes que el plegado completo; el
    /// afinado y el plegado completo, cada uno solo. En el 2D lo del 3D está en pausa: nada.
    #[test]
    fn what_cancel_stops() {
        let w = |build, in_3d, folding, refining, full_fold| {
            cancel_target(WorkInFlight { build, in_3d, folding, refining, full_fold })
        };
        assert_eq!(w(false, true, false, false, false), None, "en reposo no hay nada");
        assert_eq!(w(true, false, false, false, false), Some(CancelTarget::Build));
        assert_eq!(w(true, true, true, true, true), Some(CancelTarget::Build));
        assert_eq!(w(false, true, true, false, true), Some(CancelTarget::Simulation));
        assert_eq!(w(false, true, false, true, false), Some(CancelTarget::Refinement));
        assert_eq!(w(false, true, false, false, true), Some(CancelTarget::FullFold));
        assert_eq!(w(false, false, true, true, true), None, "en el 2D está en pausa");
    }

    /// GARANTIZA: un patrón que valida y pliega rígido sale listo para 3D, con
    /// la MISMA trayectoria que calcularía `from_cp` (se reutiliza la de la
    /// validación, no se recalcula).
    #[test]
    fn a_rigid_pattern_is_ready() {
        match compute_build(miura(), BuildRequest::Rigid) {
            BuildComputation::Ready(model) => {
                let fresh = FoldModel::from_cp(miura()).unwrap();
                assert_eq!(model.trajectory.frames.len(), fresh.trajectory.frames.len());
                let (a, b) = (model.trajectory.frames.last(), fresh.trajectory.frames.last());
                assert_eq!(a.map(|f| &f.positions), b.map(|f| &f.positions), "misma forma final");
            }
            other => panic!("el Miura 3×3 debe salir listo: {other:?}"),
        }
    }

    /// GARANTIZA: `Enter` sobre un patrón que solo falla por no plegar rígido
    /// devuelve YA la sesión de física, sin un segundo relevo que vuelva a
    /// validar en el hilo principal (era lo que congelaba la ventana).
    #[test]
    fn a_non_rigid_pattern_comes_back_as_a_physics_session() {
        let cp = CreasePattern::from_json_str(NON_RIGID_JSON).unwrap();
        match compute_build(cp, BuildRequest::Rigid) {
            BuildComputation::Physics { reason, .. } => {
                assert_eq!(reason, PhysicsReason::NotRigid)
            }
            other => panic!("debía volver con la física montada: {other:?}"),
        }
    }

    /// GARANTIZA: pedir la física directamente también la trae montada, y si
    /// el patrón SÍ tiene trayectoria rígida la sesión la adopta (la pista solo
    /// se da cuando el solver falló).
    #[test]
    fn requested_physics_adopts_the_rigid_trajectory_when_there_is_one() {
        match compute_build(miura(), BuildRequest::Physics) {
            BuildComputation::Physics { session, reason, .. } => {
                assert_eq!(reason, PhysicsReason::Requested);
                assert!(session.trajectory_is_ready(), "el Miura trae su rígida");
            }
            other => panic!("debía volver con la física montada: {other:?}"),
        }
    }

    /// GARANTIZA: lanzar deja la construcción EN VUELO (lo que pinta el aviso
    /// y bloquea un segundo `Enter`) y el resultado llega por `poll`, que
    /// después vuelve a estar libre.
    #[test]
    fn the_task_delivers_its_result_and_frees_the_slot() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let doc = doc_with_a_crease();
        let mut res = EditorBuildTaskRes::default();
        res.start(miura(), doc.clone(), BuildRequest::Rigid);
        assert!(res.is_computing(), "recién lanzada, está en vuelo");
        match poll_until_settled(&mut res, &doc) {
            BuildPoll::Done(BuildComputation::Ready(_)) => {}
            other => panic!("debía llegar el Miura listo: {other:?}"),
        }
        assert!(!res.is_computing(), "entregado el resultado, el hueco queda libre");
        assert!(matches!(res.poll(&doc, true), BuildPoll::Idle));
    }

    /// GARANTIZA: si el dibujo cambia mientras calcula, el resultado se TIRA
    /// (describiría otro dibujo) y el hueco queda libre.
    #[test]
    fn an_edit_during_the_build_discards_it() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let mut res = EditorBuildTaskRes::default();
        res.start(miura(), doc_with_a_crease(), BuildRequest::Rigid);
        assert!(matches!(res.poll(&EditorDocument::default(), true), BuildPoll::Stale));
        assert!(!res.is_computing());
    }

    /// GARANTIZA: salir del editor a mitad también descarta la construcción.
    #[test]
    fn leaving_the_editor_discards_the_build() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let doc = doc_with_a_crease();
        let mut res = EditorBuildTaskRes::default();
        res.start(miura(), doc.clone(), BuildRequest::Rigid);
        assert!(matches!(res.poll(&doc, false), BuildPoll::Stale));
        assert!(!res.is_computing());
    }

    /// GARANTIZA: con el documento IDÉNTICO y el mismo tipo de construcción, el
    /// 3D en memoria se reutiliza y devuelve el veredicto que se mostró.
    #[test]
    fn the_same_document_and_request_reuses_the_built_3d() {
        let doc = doc_with_a_crease();
        let mut built = Built3dRes::default();
        built.record(doc.clone(), BuildRequest::Rigid, BuildFeedback::Built);
        assert_eq!(built.reusable(&doc, BuildRequest::Rigid), Some(&BuildFeedback::Built));
    }

    /// GARANTIZA: sin nada anotado, siempre se calcula.
    #[test]
    fn nothing_recorded_means_build() {
        let built = Built3dRes::default();
        assert!(built.reusable(&doc_with_a_crease(), BuildRequest::Rigid).is_none());
    }

    /// GARANTIZA: otro tipo de construcción no reutiliza (rígido y física dan
    /// resultados distintos del mismo dibujo).
    #[test]
    fn a_different_request_rebuilds() {
        let doc = doc_with_a_crease();
        let mut built = Built3dRes::default();
        built.record(doc.clone(), BuildRequest::Rigid, BuildFeedback::Built);
        assert!(built.reusable(&doc, BuildRequest::Physics).is_none());
    }

    /// GARANTIZA: cualquier cambio en el documento reconstruye, y deshacerlo
    /// (documento igual otra vez) vuelve a reutilizar.
    #[test]
    fn an_edit_rebuilds_and_undoing_it_reuses_again() {
        let doc = doc_with_a_crease();
        let mut built = Built3dRes::default();
        built.record(doc.clone(), BuildRequest::Rigid, BuildFeedback::Built);
        let mut edited = doc.clone();
        edited.add_crease((0.0, 1.0), (1.0, 0.0), SegmentAssignment::Valley).unwrap();
        assert!(built.reusable(&edited, BuildRequest::Rigid).is_none());
        assert!(built.reusable(&doc, BuildRequest::Rigid).is_some(), "deshecho = igual");
    }

    /// GARANTIZA: invalidar olvida el origen (presets, candidatos, rechazos).
    #[test]
    fn invalidating_forgets_the_origin() {
        let doc = doc_with_a_crease();
        let mut built = Built3dRes::default();
        built.record(doc.clone(), BuildRequest::Physics, BuildFeedback::Idle);
        built.invalidate();
        assert!(built.reusable(&doc, BuildRequest::Physics).is_none());
    }

    /// GARANTIZA (#6): un modelo AJENO (preset, candidato, VAE) deja de ser «el
    /// documento»: no se reutiliza y el panel sabe que no describe el patrón.
    #[test]
    fn show_foreign_clears_shows_document() {
        let doc = doc_with_a_crease();
        let mut built = Built3dRes::default();
        assert!(built.shows_document(), "sin nada anotado se asume el documento");
        built.record(doc.clone(), BuildRequest::Rigid, BuildFeedback::Built);
        built.show_foreign(ForeignModel::Preset);
        assert!(!built.shows_document());
        assert_eq!(built.foreign(), Some(ForeignModel::Preset));
        assert!(built.reusable(&doc, BuildRequest::Rigid).is_none());
    }

    /// GARANTIZA (#6): construir el documento restablece «lo que se ve es tu patrón»; y un
    /// rechazo (invalidar) no cambia lo que se ve.
    #[test]
    fn record_restores() {
        let doc = doc_with_a_crease();
        let mut built = Built3dRes::default();
        built.show_foreign(ForeignModel::Candidate);
        built.invalidate();
        assert!(!built.shows_document(), "invalidar no cambia el modelo que se ve");
        built.record(doc, BuildRequest::Rigid, BuildFeedback::Built);
        assert!(built.shows_document());
        assert_eq!(built.foreign(), None);
    }

    /// Un resultado cualquiera para los tests de mecánica (no importa qué diga).
    fn failed(text: &str) -> BuildOutcome {
        BuildOutcome::Failed(text.to_string())
    }

    /// Cuenta atrás hasta que `cond` se cumpla (sin bloquear el hilo de la tarea).
    fn wait_until(cond: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        cond()
    }

    /// GARANTIZA: «Cancelar» libera el hueco AL INSTANTE (no espera a que acabe el cálculo), el
    /// cálculo se entera (su `keep_going` pasa a falso: la CPU se libera) y no queda resultado.
    #[test]
    fn cancel_libera_hueco() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let acabo = Arc::new(AtomicBool::new(false));
        let mismo = Arc::clone(&acabo);
        let mut res = EditorBuildTaskRes::default();
        res.start_work(doc_with_a_crease(), BuildRequest::Rigid, move |keep_going| {
            // Un cálculo largo que solo para si se lo piden.
            while keep_going() {
                std::thread::sleep(Duration::from_millis(1));
            }
            mismo.store(true, Ordering::SeqCst);
            None
        });
        assert!(res.is_computing());
        assert!(res.cancel(), "había algo que cancelar");
        assert!(!res.is_computing(), "el hueco queda libre sin esperar al hilo");
        assert!(
            wait_until(|| acabo.load(Ordering::SeqCst)),
            "el cálculo se entera de la cancelación"
        );
        assert!(matches!(res.poll(&doc_with_a_crease(), true), BuildPoll::Idle));
        assert!(!res.cancel(), "cancelar sin cálculo no hace nada");
    }

    /// GARANTIZA: un resultado de OTRO trabajo (el cancelado que llega tarde) ni se entrega ni
    /// libera el hueco del que está en vuelo.
    #[test]
    fn built_con_job_viejo_no_cambia_modelo() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let doc = doc_with_a_crease();
        let mut res = EditorBuildTaskRes::default();
        // A: espera una señal y entonces entrega su resultado... tarde.
        let suelta = Arc::new(AtomicBool::new(false));
        let senal = Arc::clone(&suelta);
        res.start_work(doc.clone(), BuildRequest::Rigid, move |_| {
            while !senal.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Some(failed("viejo"))
        });
        assert!(res.cancel());
        // B: el trabajo vigente, que no acaba hasta que se lo permita.
        let b_suelta = Arc::new(AtomicBool::new(false));
        let b_senal = Arc::clone(&b_suelta);
        res.start_work(doc.clone(), BuildRequest::Rigid, move |_| {
            while !b_senal.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Some(failed("vigente"))
        });
        // Llega el resultado de A, y también un mensaje con un `job` ajeno colado en el canal de B.
        suelta.store(true, Ordering::SeqCst);
        res.inject(WorkerMsg::Built { job: u64::MAX, outcome: Box::new(failed("ajeno")) });
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            matches!(res.poll(&doc, true), BuildPoll::Computing),
            "ni A ni el ajeno se entregan"
        );
        assert!(res.is_computing(), "el hueco sigue siendo de B");
        b_suelta.store(true, Ordering::SeqCst);
        match poll_until_settled(&mut res, &doc) {
            BuildPoll::Done(BuildComputation::Failed(texto)) => assert_eq!(texto, "vigente"),
            otro => panic!("debía llegar el resultado de B: {otro:?}"),
        }
    }

    /// GARANTIZA: un pánico dentro del cálculo NO deja la interfaz calculando para siempre: el
    /// hueco se libera y el veredicto es un fallo que lo explica.
    #[test]
    fn un_panico_no_deja_calculando() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let doc = doc_with_a_crease();
        let mut res = EditorBuildTaskRes::default();
        res.start_work(doc.clone(), BuildRequest::Rigid, |_| panic!("se rompió el solver"));
        match poll_until_settled(&mut res, &doc) {
            BuildPoll::Done(BuildComputation::Failed(texto)) => {
                assert!(texto.contains("se rompió el solver"), "{texto}")
            }
            otro => panic!("un pánico debe ser un fallo: {otro:?}"),
        }
        assert!(!res.is_computing());
    }

    /// GARANTIZA: cambiar el dibujo a mitad tambien AVISA al cálculo (no solo tira el resultado).
    #[test]
    fn un_cambio_del_dibujo_cancela_el_calculo_en_vuelo() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let acabo = Arc::new(AtomicBool::new(false));
        let mismo = Arc::clone(&acabo);
        let mut res = EditorBuildTaskRes::default();
        res.start_work(doc_with_a_crease(), BuildRequest::Rigid, move |keep_going| {
            while keep_going() {
                std::thread::sleep(Duration::from_millis(1));
            }
            mismo.store(true, Ordering::SeqCst);
            None
        });
        assert!(matches!(res.poll(&EditorDocument::default(), true), BuildPoll::Stale));
        assert!(wait_until(|| acabo.load(Ordering::SeqCst)));
    }

    // ---- Camino REMOTO (el Web Worker de la web), probado en nativo con un worker de mentira ----

    use figure_protocol::BuildWireRequest;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering as Ord_};
    use std::sync::Arc as Rc_;

    /// Un «worker» de mentira: cuenta los `terminate()` y apunta qué se le pidió.
    #[derive(Default)]
    struct FakeWorker {
        terminated: Rc_<AtomicUsize>,
        job: Rc_<AtomicU64>,
        asked: Rc_<std::sync::Mutex<Option<BuildWireRequest>>>,
    }

    impl FakeWorker {
        fn start(&self, res: &mut EditorBuildTaskRes, doc: &EditorDocument, req: BuildRequest) {
            let (job, asked) = (Rc_::clone(&self.job), Rc_::clone(&self.asked));
            let terminated = Rc_::clone(&self.terminated);
            res.start_remote(
                miura(),
                doc.clone(),
                req,
                move |j, bytes, _tx| {
                    job.store(j, Ord_::SeqCst);
                    *asked.lock().unwrap() = figure_protocol::decode(&bytes).ok();
                },
                Rc_::new(move || {
                    terminated.fetch_add(1, Ord_::SeqCst);
                }),
            );
        }
        fn terminated(&self) -> usize {
            self.terminated.load(Ord_::SeqCst)
        }
        fn job(&self) -> u64 {
            self.job.load(Ord_::SeqCst)
        }
    }

    /// GARANTIZA: lo que se manda al worker es la petición de build del protocolo, con el `job` y
    /// el tipo pedidos.
    #[test]
    fn remoto_manda_la_peticion_de_build_del_protocolo() {
        let (worker, doc) = (FakeWorker::default(), doc_with_a_crease());
        let mut res = EditorBuildTaskRes::default();
        worker.start(&mut res, &doc, BuildRequest::Physics);
        assert!(res.is_computing());
        let asked = worker.asked.lock().unwrap().take().expect("se mandó una petición legible");
        assert_eq!(asked.magic, figure_protocol::BUILD_MAGIC);
        assert_eq!(asked.protocol, figure_protocol::PROTOCOL);
        assert_eq!(asked.job, worker.job());
        assert_eq!(asked.request, BuildKind::Physics);
        assert_eq!(asked.cp.creases.len(), miura().creases.len());
    }

    /// GARANTIZA: «Cancelar» termina el worker (UNA vez) y libera el hueco; sin cálculo no
    /// termina nada.
    #[test]
    fn remoto_cancelar_termina_el_worker_una_vez() {
        let (worker, doc) = (FakeWorker::default(), doc_with_a_crease());
        let mut res = EditorBuildTaskRes::default();
        worker.start(&mut res, &doc, BuildRequest::Rigid);
        assert!(res.cancel());
        assert!(!res.is_computing());
        assert_eq!(worker.terminated(), 1);
        assert!(!res.cancel());
        assert_eq!(worker.terminated(), 1, "sin cálculo no hay nada que terminar");
    }

    /// GARANTIZA: al ENTREGAR el resultado el worker se termina (devuelve su memoria), y un
    /// resultado de otro `job` ni se entrega ni lo termina.
    #[test]
    fn remoto_entregado_termina_el_worker() {
        let (worker, doc) = (FakeWorker::default(), doc_with_a_crease());
        let mut res = EditorBuildTaskRes::default();
        worker.start(&mut res, &doc, BuildRequest::Rigid);
        res.inject(WorkerMsg::Built { job: worker.job() + 7, outcome: Box::new(failed("ajeno")) });
        assert!(matches!(res.poll(&doc, true), BuildPoll::Computing));
        assert_eq!(worker.terminated(), 0, "un resultado ajeno no termina nada");
        res.inject(WorkerMsg::Built { job: worker.job(), outcome: Box::new(failed("mío")) });
        match res.poll(&doc, true) {
            BuildPoll::Done(BuildComputation::Failed(t)) => assert_eq!(t, "mío"),
            otro => panic!("debía entregarse: {otro:?}"),
        }
        assert_eq!(worker.terminated(), 1);
        assert!(!res.is_computing());
    }

    /// GARANTIZA: si el worker NO PUEDE ARRANCAR el cálculo cae al camino de siempre (el pool, en
    /// el hilo de la página en la web) en vez de dejar un botón muerto, y el resultado es el
    /// mismo que sin worker.
    #[test]
    fn un_worker_que_no_arranca_cae_al_camino_de_siempre() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let (worker, doc) = (FakeWorker::default(), doc_with_a_crease());
        let mut res = EditorBuildTaskRes::default();
        worker.start(&mut res, &doc, BuildRequest::Rigid);
        res.inject(crate::worker_slot::unavailable(Some(worker.job()), "no carga"));
        assert!(
            matches!(res.poll(&doc, true), BuildPoll::Computing),
            "sigue calculando, ahora aquí"
        );
        assert!(res.is_computing());
        assert_eq!(worker.terminated(), 1, "el worker muerto se limpia");
        match poll_until_settled(&mut res, &doc) {
            BuildPoll::Done(BuildComputation::Ready(model)) => {
                let fresh = FoldModel::from_cp(miura()).unwrap();
                assert_eq!(model.trajectory.frames.len(), fresh.trajectory.frames.len());
            }
            otro => panic!("el camino de siempre debía dar el Miura listo: {otro:?}"),
        }
        assert_eq!(worker.terminated(), 1, "no se termina dos veces");
    }

    /// GARANTIZA: un pánico DENTRO del worker NO se repite en el hilo de la página (la tumbaría
    /// entera): es un fallo y se cuenta.
    #[test]
    fn un_panico_del_worker_no_cae_al_camino_de_siempre() {
        let (worker, doc) = (FakeWorker::default(), doc_with_a_crease());
        let mut res = EditorBuildTaskRes::default();
        worker.start(&mut res, &doc, BuildRequest::Rigid);
        res.inject(WorkerMsg::Crashed {
            job: None,
            message: "panico en el worker: index out of bounds".to_string(),
        });
        match res.poll(&doc, true) {
            BuildPoll::Done(BuildComputation::Failed(t)) => {
                assert!(t.contains("index out of bounds"), "{t}")
            }
            otro => panic!("un pánico del worker es un fallo: {otro:?}"),
        }
        assert!(!res.is_computing());
        assert_eq!(worker.terminated(), 1);
    }

    /// GARANTIZA: la tarea en vuelo recuerda qué se pidió, para anotarlo al
    /// entregar el resultado.
    #[test]
    fn the_pending_build_remembers_its_request() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let mut res = EditorBuildTaskRes::default();
        assert_eq!(res.pending_request(), None);
        res.start(miura(), doc_with_a_crease(), BuildRequest::Physics);
        assert_eq!(res.pending_request(), Some(BuildRequest::Physics));
    }

    /// Miura de LIBRO de `n`×`n` celdas (las dos filas de bordes rectas, columnas en zigzag):
    /// un mecanismo de 1 GDL que el solver rígido resolvería, salvo que sea demasiado grande.
    fn miura_de_libro(n: usize) -> CreasePattern {
        use engine::cp::{Crease, CreaseAssignment, Face, Vertex};
        let objetivo = 0.99 * std::f64::consts::PI;
        let idx = |i: usize, j: usize| i * (n + 1) + j;
        let vertices = (0..=n)
            .flat_map(|i| {
                (0..=n).map(move |j| Vertex {
                    position: nalgebra::Point2::new(
                        j as f64 + (i % 2) as f64 * 0.35,
                        i as f64 * 0.8,
                    ),
                    is_boundary: i == 0 || j == 0 || i == n || j == n,
                })
            })
            .collect();
        let arista = |v0, v1, assignment| {
            let target_fold_angle = match assignment {
                CreaseAssignment::Mountain => -objetivo,
                CreaseAssignment::Valley => objetivo,
                _ => 0.0,
            };
            Crease { v0, v1, assignment, target_fold_angle }
        };
        let mut creases = Vec::new();
        for i in 0..=n {
            for j in 0..n {
                let a = if i == 0 || i == n {
                    CreaseAssignment::Border
                } else {
                    CreaseAssignment::Mountain
                };
                creases.push(arista(idx(i, j), idx(i, j + 1), a));
            }
        }
        for i in 0..n {
            for j in 0..=n {
                let a = match (j == 0 || j == n, i % 2) {
                    (true, _) => CreaseAssignment::Border,
                    (_, 0) => CreaseAssignment::Mountain,
                    _ => CreaseAssignment::Valley,
                };
                creases.push(arista(idx(i, j), idx(i + 1, j), a));
            }
        }
        let faces = (0..n)
            .flat_map(|i| {
                (0..n).map(move |j| Face {
                    vertices: vec![idx(i, j), idx(i, j + 1), idx(i + 1, j + 1), idx(i + 1, j)],
                })
            })
            .collect();
        CreasePattern { vertices, creases, faces }
    }

    /// GARANTIZA: un patrón DEMASIADO GRANDE para el solver rígido (más de 1 500 pliegues sin
    /// certificar) se abre por la física como cualquier otro que el rígido no puede plegar, y
    /// su informe no afirma ni 0 GDL ni bloqueos.
    #[test]
    fn un_patron_demasiado_grande_se_abre_por_fisica_sin_afirmar_rigidez() {
        let cp = miura_de_libro(30);
        assert!(cp.creases.iter().filter(|c| c.assignment.is_fold()).count() > 1500);
        match compute_build(cp, BuildRequest::Rigid) {
            BuildComputation::Physics { report, reason, .. } => {
                assert_eq!(reason, PhysicsReason::NotRigid);
                assert!(report.rigid_too_large);
                assert_eq!(report.rigid_dof, None);
                assert!(report.rigid_blockers.is_empty());
            }
            otro => panic!("debía abrir por física: {otro:?}"),
        }
    }
}
