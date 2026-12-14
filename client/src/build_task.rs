//! «Construir 3D» FUERA del hilo principal.
//!
//! # El problema
//!
//! `Enter` en el editor valida el patrón (`validate_crease_pattern`) y resuelve
//! su trayectoria (`FoldModel::from_cp`, con `bar_hinge_solve` dentro). Con los
//! patrones de juguete eso son milisegundos, pero con uno importado de la
//! comunidad son minutos: medido, la validación de un CP de 886 creases no
//! termina en 10 minutos. Todo eso corría DENTRO de un sistema de Bevy, así que
//! el frame no acababa: la ventana se congelaba y ningún indicador podía
//! girar, porque pintar es justo lo que el frame bloqueado no hacía.
//!
//! # La solución
//!
//! El cálculo es una función PURA ([`compute_build`]: CP → veredicto) y corre
//! como tarea del `AsyncComputeTaskPool` de Bevy. `editor_build` la lanza y
//! `editor_build_finish` la recoge cuando está lista, con el mismo camino de
//! documento nuevo de siempre. Mientras tanto el editor sigue vivo y la barra
//! de estado dice que calcula.
//!
//! Por qué el pool de Bevy y no `std::thread` + canal (el patrón de
//! `InferenceChannelRes`): `std::thread::spawn` entra en pánico en
//! `wasm32-unknown-unknown`, y el cliente se despliega en web. El pool de Bevy
//! usa hilos reales en nativo y, en web, corre la tarea en el hilo principal
//! ENTRE frames: allí la ventana se detiene mientras calcula, pero el aviso ya
//! se ha pintado antes, que es lo mejor que se puede hacer sin hilos.
//!
//! # Una sola pregunta cara
//!
//! Lo caro de todo esto es UNA pregunta: «¿pliega rígido?» (`bar_hinge_solve`,
//! 105 s medidos en release con un patrón de 886 creases). El paso a 3D la
//! hacía TRES veces sobre el mismo patrón: al validar en `Enter`, al revalidar
//! en el camino de física y dentro de `PhysicsSession::folded_from_pattern`. Las
//! dos últimas, en el hilo principal. Ahora la tarea valida con
//! `validate_and_solve`, que devuelve la respuesta del solver, y la reutiliza:
//! la trayectoria para el modelo rígido, o el error como `RigidHint` para que la
//! física no vuelva a preguntar. `Enter` y `F6` son la misma tarea.
//!
//! # Lo que NO resuelve
//!
//! Una tarea que ejecuta código síncrono no se puede interrumpir. Soltar la
//! tarea descarta su resultado, pero en nativo el hilo sigue calculando hasta
//! que acaba. Si el dibujo cambia a mitad, el resultado se tira (describiría
//! otro dibujo); lo que no se recupera es la CPU gastada.

use bevy::prelude::*;
use bevy::tasks::{futures::check_ready, AsyncComputeTaskPool, Task};
use editor_core::document::EditorDocument;
use engine::cp::CreasePattern;
use engine::physics::{Material, PhysicsParams, PhysicsSession, RigidHint};
use engine::validate::{
    validate_and_solve, StageStatus, Validated, ValidationConfig, ValidationReport,
};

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

/// Validación local OBLIGATORIA + trayectoria (o sesión de física). Pura y sin
/// ECS: es lo que corre en la tarea de fondo.
///
/// La pregunta cara —`bar_hinge_solve`, 105 s medidos con un patrón de 886
/// creases— se hace UNA vez, dentro de la validación, y su respuesta se
/// reutiliza: la trayectoria para el modelo rígido, o el error como pista para
/// que la física no vuelva a preguntarla. Antes el paso a 3D la hacía TRES
/// veces, dos de ellas en el hilo principal.
pub fn compute_build(cp: CreasePattern, request: BuildRequest) -> BuildComputation {
    let Validated { report, rigid } = validate_and_solve(&cp, &ValidationConfig::default());
    let hint = match &rigid {
        Some(Err(_)) => RigidHint::SolveFailed,
        _ => RigidHint::Unknown,
    };
    match request {
        BuildRequest::Physics => physics(cp, report, hint, PhysicsReason::Requested),
        BuildRequest::Rigid if report.is_valid => match rigid {
            // Validar exige una trayectoria de 1 GDL: es esa misma.
            Some(Ok(trajectory)) => match FoldModel::from_trajectory(cp, trajectory) {
                Ok(model) => BuildComputation::Ready(Box::new(model)),
                Err(err) => BuildComputation::Failed(err),
            },
            _ => BuildComputation::Failed("validó sin trayectoria rígida".to_string()),
        },
        BuildRequest::Rigid => {
            // ¿El ÚNICO impedimento es que no pliega RÍGIDO? Entonces no es un
            // patrón malo: es origami fuera de la clase 1-GDL, y se pliega por
            // física. Las colisiones SÍ son veto (ver `editor_ui::editor_build_finish`).
            let only_rigid = report.collision_free != StageStatus::Failed
                && report.rigid_foldability == StageStatus::Failed;
            if only_rigid {
                physics(cp, report, hint, PhysicsReason::NotRigid)
            } else {
                BuildComputation::Invalid { cp, report }
            }
        }
    }
}

/// Monta la sesión de física, reutilizando lo que ya se sabe del rígido.
fn physics(
    cp: CreasePattern,
    report: ValidationReport,
    hint: RigidHint,
    reason: PhysicsReason,
) -> BuildComputation {
    let params = PhysicsParams::default();
    match PhysicsSession::folded_from_pattern_with(&cp, &params, Material::default(), hint) {
        Ok(session) => BuildComputation::Physics {
            session: Box::new(session),
            cp,
            report: Box::new(report),
            reason,
        },
        Err(err) => BuildComputation::Failed(format!("No se pudo plegar: {err}")),
    }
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
pub struct Built3dRes(Option<BuiltFrom>, Option<ForeignModel>);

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
    /// Cómo se nombra al modelo en el panel «Plegado» («una forma predefinida»…).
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
        self.0 = Some(BuiltFrom { document, request, feedback });
        self.1 = None;
    }

    /// Anota que lo que se ve es un modelo AJENO al documento: la copia se olvida
    /// (ver [`Built3dRes::invalidate`]) y el panel «Plegado» deja de hablar del
    /// patrón del editor. [`Built3dRes::record`] lo restablece.
    pub fn show_foreign(&mut self, kind: ForeignModel) {
        self.0 = None;
        self.1 = Some(kind);
    }

    /// ¿Lo que se ve en 3D es el patrón del editor? (No se sabe → sí: un proyecto que
    /// se abre directamente en 3D es legítimo.)
    pub fn shows_document(&self) -> bool {
        self.1.is_none()
    }

    /// El modelo ajeno que está a la vista, si lo hay.
    pub fn foreign(&self) -> Option<ForeignModel> {
        self.1
    }

    /// Olvida el origen: el 3D en memoria ya no describe ningún documento.
    pub fn invalidate(&mut self) {
        self.0 = None;
    }

    /// Si el 3D en memoria es EXACTAMENTE lo que produciría construir `document`
    /// con `request`, el veredicto que se mostró entonces; si no, `None` y hay
    /// que calcular.
    pub fn reusable(
        &self,
        document: &EditorDocument,
        request: BuildRequest,
    ) -> Option<&BuildFeedback> {
        self.0
            .as_ref()
            .filter(|built| built.request == request && built.document == *document)
            .map(|built| &built.feedback)
    }
}

/// Una construcción en vuelo y el documento que la originó.
pub struct PendingBuild {
    task: Task<BuildComputation>,
    snapshot: EditorDocument,
    request: BuildRequest,
}

/// Construcción 3D en curso (como mucho una).
#[derive(Resource, Default)]
pub struct EditorBuildTaskRes(Option<PendingBuild>);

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
    pub fn start(&mut self, cp: CreasePattern, snapshot: EditorDocument, request: BuildRequest) {
        let task = AsyncComputeTaskPool::get().spawn(async move { compute_build(cp, request) });
        self.0 = Some(PendingBuild { task, snapshot, request });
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
        let task = AsyncComputeTaskPool::get().spawn(async move { verdict });
        self.0 = Some(PendingBuild { task, snapshot, request });
    }

    /// ¿Hay una construcción en vuelo?
    pub fn is_computing(&self) -> bool {
        self.0.is_some()
    }

    /// Qué se pidió en la construcción en vuelo, si la hay. Se lee ANTES de
    /// `poll`, que al entregar el resultado suelta la tarea.
    pub fn pending_request(&self) -> Option<BuildRequest> {
        self.0.as_ref().map(|pending| pending.request)
    }

    /// Mira la tarea sin bloquear. `current` es el documento de AHORA y
    /// `editing` si seguimos en el editor.
    pub fn poll(&mut self, current: &EditorDocument, editing: bool) -> BuildPoll {
        let Some(pending) = self.0.as_mut() else {
            return BuildPoll::Idle;
        };
        // Soltar la tarea la cancela en el pool; si ya estaba calculando, su
        // resultado simplemente no llega a nadie (ver la doc del módulo).
        if !editing || pending.snapshot != *current {
            self.0 = None;
            return BuildPoll::Stale;
        }
        match check_ready(&mut pending.task) {
            None => BuildPoll::Computing,
            Some(result) => {
                self.0 = None;
                BuildPoll::Done(result)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold_model::MIURA_3X3_JSON;
    use bevy::tasks::TaskPool;
    use engine::planar::SegmentAssignment;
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
