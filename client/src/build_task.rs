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
use engine::validate::{validate_crease_pattern, StageStatus, ValidationConfig, ValidationReport};

use crate::fold_model::FoldModel;

/// Veredicto de un «Construir 3D», calculado fuera del hilo principal.
pub enum BuildComputation {
    /// Valida y tiene trayectoria rígida: listo para cargarse como documento 3D.
    Ready(Box<FoldModel>),
    /// El ÚNICO impedimento es que no pliega RÍGIDO: se pliega por FÍSICA.
    /// Lleva el conteo de GDL porque el aviso nombra el motivo.
    NeedsPhysics { rigid_dof: Option<usize> },
    /// No valida por otra causa (colisión, …). Lleva el CP para localizar cada
    /// violación en el lienzo.
    Invalid { cp: CreasePattern, report: ValidationReport },
    /// Validó, pero la trayectoria no se resolvió (defensivo: no debería).
    Unsolved(String),
}

// A mano: `FoldModel` no es `Debug` (la trayectoria entera no cabe en un log).
impl std::fmt::Debug for BuildComputation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready(model) => write!(f, "Ready({} frames)", model.trajectory.frames.len()),
            Self::NeedsPhysics { rigid_dof } => write!(f, "NeedsPhysics({rigid_dof:?})"),
            Self::Invalid { report, .. } => write!(f, "Invalid({report:?})"),
            Self::Unsolved(err) => write!(f, "Unsolved({err})"),
        }
    }
}

/// Validación local OBLIGATORIA + trayectoria. Pura y sin ECS: es lo que corre
/// en la tarea de fondo.
pub fn compute_build(cp: CreasePattern) -> BuildComputation {
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    if !report.is_valid {
        // ¿El ÚNICO impedimento es que no pliega RÍGIDO? Entonces no es un
        // patrón malo: es origami fuera de la clase 1-GDL, y se pliega por
        // física. Las colisiones SÍ son veto (ver `editor_ui::editor_build_finish`).
        let only_rigid = report.collision_free != StageStatus::Failed
            && report.rigid_foldability == StageStatus::Failed;
        if only_rigid {
            return BuildComputation::NeedsPhysics { rigid_dof: report.rigid_dof };
        }
        return BuildComputation::Invalid { cp, report };
    }
    match FoldModel::from_cp(cp) {
        Ok(model) => BuildComputation::Ready(Box::new(model)),
        Err(err) => BuildComputation::Unsolved(err),
    }
}

/// Una construcción en vuelo y el documento que la originó.
pub struct PendingBuild {
    task: Task<BuildComputation>,
    snapshot: EditorDocument,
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
    pub fn start(&mut self, cp: CreasePattern, snapshot: EditorDocument) {
        let task = AsyncComputeTaskPool::get().spawn(async move { compute_build(cp) });
        self.0 = Some(PendingBuild { task, snapshot });
    }

    /// ¿Hay una construcción en vuelo?
    pub fn is_computing(&self) -> bool {
        self.0.is_some()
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

    /// GARANTIZA: un patrón que valida y pliega rígido sale listo para 3D.
    #[test]
    fn a_rigid_pattern_is_ready() {
        match compute_build(miura()) {
            BuildComputation::Ready(model) => assert!(!model.trajectory.frames.is_empty()),
            other => panic!("el Miura 3×3 debe salir listo: {other:?}"),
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
        res.start(miura(), doc.clone());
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
        res.start(miura(), doc_with_a_crease());
        assert!(matches!(res.poll(&EditorDocument::default(), true), BuildPoll::Stale));
        assert!(!res.is_computing());
    }

    /// GARANTIZA: salir del editor a mitad también descarta la construcción.
    #[test]
    fn leaving_the_editor_discards_the_build() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let doc = doc_with_a_crease();
        let mut res = EditorBuildTaskRes::default();
        res.start(miura(), doc.clone());
        assert!(matches!(res.poll(&doc, false), BuildPoll::Stale));
        assert!(!res.is_computing());
    }
}
