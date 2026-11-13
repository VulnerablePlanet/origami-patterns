//! La FIGURA FINAL plegada plana, conectada a la app (cambio `estado-plano-con-capas`, F3-C1/C2).
//!
//! El motor ya sabe calcular la figura plana certificada (`flat_diagnosis` → `flat_layers` →
//! `flat_figure`, con el protocolo y el bucle único de `figure-protocol`). Este módulo la
//! enchufa a la vista 3D del editor:
//!
//! * [`FinalFigureRes`] guarda el estado del cálculo ([`FigureState`]) y es un recurso de SESIÓN
//!   (se reinicia al cambiar de proyecto; ver `for_each_session_resource!`).
//! * El cálculo NUNCA corre en el hilo de la ventana. Nativo: tarea del `AsyncComputeTaskPool`
//!   con un `AtomicBool` de cancelación. Web: el Web Worker de `figure-worker`
//!   (`final_figure_web`). En los dos casos el cliente consume `WorkerMsg` por un canal.
//! * La figura se cachea por la HUELLA del patrón (`EditorDocument::validation_hash`): no se
//!   recalcula si no cambió, y deshacer hasta un patrón ya calculado la devuelve al instante.
//! * Si no hay figura, [`FigureFailure`] dice EN QUÉ PARTE del patrón está el error (culpa del
//!   dibujo) o, si el motor no pudo con él, que no es culpa de quien dibuja.
//!
//! La figura es de SOLO LECTURA: ningún sistema de aquí pide `ResMut` del documento ni de la
//! sesión (pedirlo la marcaría como modificada). Ver `final_figure_mesh` para el convenio de z.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use editor_core::document::EditorDocument;
use engine::cp::CreasePattern;
use engine::fold_track::{FoldTrack, FoldTrackParams, TrackLimit, TrackStatus};
use engine::planar::PlanarError;
use figure_protocol::{
    Culprit, CulpritCause, CulpritGeom, FigureMesh, FigureRequest, FigureVerdict, PhaseTag,
    TrackAssembler, TrackRequest, WorkerMsg, PROTOCOL,
};

use crate::editor_ui::{EditorDocumentRes, EditorModeRes};
use crate::final_figure_mesh::{figure_buffers, LayerMode};
use crate::track_view::TrackPose;

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    //! Backend NATIVO: una tarea del pool de Bevy con cancelación por `AtomicBool`.
    use super::*;
    use bevy::tasks::AsyncComputeTaskPool;
    use figure_protocol::{track_messages, RunProgress, TrackOutcome};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Lo que hay que guardar para cancelar el cálculo en vuelo.
    pub struct Handle(Arc<AtomicBool>);

    /// Unidades mínimas entre dos avisos de progreso (el motor avanza de 64 en 64).
    const PROGRESS_STEP: u64 = 256;

    /// Lanza `work` en el pool, con red de seguridad: si entra en pánico, el canal recibe
    /// `Crashed` (nunca queda el estado en «calculando» para siempre). `work` recibe el canal,
    /// publica por él sus mensajes y el indicador de cancelación; devuelve `None` si se canceló.
    pub fn start_task<F>(job: u64, sender: Sender<WorkerMsg>, work: F) -> Handle
    where
        F: FnOnce(&Sender<WorkerMsg>, &AtomicBool) -> Option<()> + Send + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        AsyncComputeTaskPool::get()
            .spawn(async move {
                let result = catch_unwind(AssertUnwindSafe(|| work(&sender, &flag)));
                // El receptor puede haber desaparecido (cambio de proyecto): no hay a quién avisar.
                if let Err(payload) = result {
                    let _ = sender.send(WorkerMsg::Crashed {
                        job: Some(job),
                        message: panic_text(payload.as_ref()),
                    });
                }
            })
            .detach();
        Handle(cancel)
    }

    fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
        payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panico sin mensaje".to_string())
    }

    /// Lanza el cálculo de `req` (la figura y, tras certificarla, su pista) con el bucle único
    /// del motor. Publica por el canal lo mismo que el worker web: `Progress`, `Done` de la
    /// figura, `TrackProgress` y los mensajes de la pista.
    pub fn start(req: TrackRequest, sender: Sender<WorkerMsg>) -> Handle {
        let job = req.figure.job;
        start_task(job, sender, move |tx, cancel| {
            let (mut last_figure, mut last_track) = (0u64, 0u64);
            let outcome = figure_protocol::run_job_and_track(
                &req,
                |report| {
                    let _ = tx.send(WorkerMsg::Done { job, report: report.clone() });
                },
                |progress| match progress {
                    RunProgress::Figure { phase, units }
                        if units >= last_figure + PROGRESS_STEP =>
                    {
                        last_figure = units;
                        let _ = tx.send(WorkerMsg::Progress { job, phase, units });
                    }
                    RunProgress::Track { phase, units, fold_t }
                        if units >= last_track + PROGRESS_STEP =>
                    {
                        last_track = units;
                        let _ = tx.send(WorkerMsg::TrackProgress {
                            job,
                            phase,
                            units,
                            fold_t: fold_t as f32,
                        });
                    }
                    _ => {}
                },
                || !cancel.load(Ordering::Relaxed),
            )?;
            // Sin figura certificada no hay pista: el `Done` de la figura ya lo dijo todo.
            if let TrackOutcome { track: Some(track), .. } = outcome {
                for msg in track_messages(job, &track) {
                    let _ = tx.send(msg);
                }
            }
            Some(())
        })
    }

    /// Corta el cálculo en la siguiente frontera de unidad (el resultado, si llega, se descarta
    /// por su número de `job`).
    pub fn cancel(handle: Handle) {
        handle.0.store(true, Ordering::Relaxed);
    }
}

#[cfg(target_arch = "wasm32")]
use crate::final_figure_web as backend;

/// Quién tiene la culpa de que no haya figura. Cambia el tono del aviso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blame {
    /// El patrón tiene un error que quien dibuja puede corregir.
    Pattern,
    /// El motor no pudo calcularlo (límite, tiempo, fallo interno): NO es culpa del dibujo.
    Engine,
}

/// Un sitio concreto del patrón que el aviso señala.
#[derive(Debug, Clone, PartialEq)]
pub struct FailureItem {
    /// Frase en lenguaje llano.
    pub text: String,
    /// Detalle técnico del motor (para el hover).
    pub detail: String,
    /// Dónde está, en coordenadas de papel (`None` = el motor no da ubicación).
    pub geom: CulpritGeom,
}

impl FailureItem {
    /// Un punto del papel al que llevar la vista: el punto, el medio del segmento o el
    /// centroide (media de vértices) del polígono.
    pub fn focus_point(&self) -> Option<(f64, f64)> {
        match &self.geom {
            CulpritGeom::Point(p) => Some((p[0], p[1])),
            CulpritGeom::Segment([a, b]) => Some(((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0)),
            CulpritGeom::Polygon(points) if !points.is_empty() => {
                let n = points.len() as f64;
                let (sx, sy) = points.iter().fold((0.0, 0.0), |(x, y), p| (x + p[0], y + p[1]));
                Some((sx / n, sy / n))
            }
            CulpritGeom::Polygon(_) | CulpritGeom::None => None,
        }
    }
}

/// Por qué no hay figura, listo para enseñar.
#[derive(Debug, Clone, PartialEq)]
pub struct FigureFailure {
    pub blame: Blame,
    pub summary: String,
    pub items: Vec<FailureItem>,
}

impl FigureFailure {
    /// Cuántos señalamientos NO traen ubicación.
    pub fn unlocated(&self) -> usize {
        self.items.iter().filter(|i| i.focus_point().is_none()).count()
    }
}

/// Traduce un veredicto SIN figura a un aviso. `None` si el veredicto es una figura.
pub fn failure_of_verdict(verdict: &FigureVerdict) -> Option<FigureFailure> {
    match verdict {
        FigureVerdict::Figure(_) => None,
        FigureVerdict::NotFlat { culprits } => Some(pattern_failure(
            culprits,
            "El patrón tiene un error: no se puede plegar plano.",
            "El motor no ha podido señalar dónde está el error (el patrón tiene cortes o una \
             estructura que no localiza).",
        )),
        FigureVerdict::Unsatisfiable { culprits, .. } => Some(pattern_failure(
            culprits,
            "El patrón tiene un error: las capas del papel se contradicen y no hay forma de \
             apilarlas sin atravesar el papel.",
            "El motor no ha podido señalar qué caras se contradicen.",
        )),
        FigureVerdict::Pinch { culprits } => Some(pattern_failure(
            culprits,
            "El patrón tiene un error: al apilar las capas el papel quedaría atravesado.",
            "El motor no ha podido señalar dónde se atraviesa el papel.",
        )),
        FigureVerdict::TooHard { size, .. } => Some(engine_failure(&format!(
            "el patrón es demasiado complejo para el límite del cálculo (una zona de {size} \
             caras)"
        ))),
        FigureVerdict::Failed { message } => {
            Some(engine_failure(&format!("fallo interno del cálculo ({message})")))
        }
    }
}

/// El cálculo murió (pánico, worker caído, protocolo viejo).
pub fn failure_of_crash(message: &str) -> FigureFailure {
    engine_failure(&format!("el cálculo se interrumpió ({message})"))
}

/// El dibujo ni siquiera se convierte en patrón (traza mal cerrada, colgante, …).
pub fn failure_of_planar(err: &PlanarError) -> FigureFailure {
    let info = crate::editor_ui::rejection_from_planar_error(err);
    let items = info
        .items
        .into_iter()
        .map(|(text, position)| FailureItem {
            text,
            detail: String::new(),
            geom: position.map_or(CulpritGeom::None, |(x, y)| CulpritGeom::Point([x, y])),
        })
        .collect();
    FigureFailure {
        blame: Blame::Pattern,
        summary: format!("El patrón tiene un error: el dibujo no forma un patrón ({err})."),
        items,
    }
}

/// Un aviso por culpa del patrón: el resumen y, si el motor no localizó nada, la nota que lo
/// explica en vez de un aviso mudo.
fn pattern_failure(culprits: &[Culprit], summary: &str, unlocated_note: &str) -> FigureFailure {
    let items: Vec<FailureItem> = culprits.iter().map(item_of).collect();
    let located = items.iter().filter(|i| i.focus_point().is_some()).count();
    let summary = match (items.len(), located) {
        (0, _) => format!("{summary} {unlocated_note}"),
        (n, 0) => format!("{summary} {n} señalamiento(s), pero el motor no da su ubicación."),
        (n, l) if l == n => format!("{summary} Marcado en el patrón: {n} sitio(s)."),
        (n, l) => format!("{summary} Marcado en el patrón: {l} de {n} sitio(s)."),
    };
    FigureFailure { blame: Blame::Pattern, summary, items }
}

/// Frase con que se avisa de que NO hay plegado completo por un límite nuestro (no del dibujo).
pub const APPROXIMATE_HEAD: &str = "El plegado completo de este patrón todavía no está \
     disponible; la barra muestra una aproximación.";

fn engine_failure(why: &str) -> FigureFailure {
    FigureFailure {
        blame: Blame::Engine,
        summary: format!("{APPROXIMATE_HEAD} Esto no es un error de tu dibujo ({why})."),
        items: Vec::new(),
    }
}

/// La frase en lenguaje llano de cada causa; el texto técnico del motor va como detalle.
fn item_of(c: &Culprit) -> FailureItem {
    let text = match c.cause {
        CulpritCause::Malformed => "El patrón está mal formado en este punto.",
        CulpritCause::DegenerateCrease => "Un pliegue es demasiado corto o está degenerado.",
        CulpritCause::Holonomy => {
            "Los pliegues alrededor de este vértice no cierran al plegar plano: el papel no \
             vuelve a su sitio."
        }
        CulpritCause::LocalFlatFold => {
            "Este vértice no se puede aplanar: sus pliegues no cumplen las condiciones de \
             Kawasaki o Maekawa."
        }
        CulpritCause::CycleMismatch => "Un lazo de pliegues no cierra aquí.",
        CulpritCause::NotIsometric => {
            "El papel toca consigo mismo en este vértice sin un pliegue que lo una."
        }
        CulpritCause::NonConvexFace => "Esta cara no es convexa y no se ha podido partir.",
        CulpritCause::DisconnectedPaper => {
            "El papel está partido en varias piezas separadas, o no tiene caras."
        }
        CulpritCause::UnsatisfiableFace => {
            "Esta cara interviene en un conflicto de capas: no se puede apilar sin atravesar el \
             papel."
        }
        CulpritCause::PinchFace => "El papel se pellizca aquí: las capas se atravesarían.",
    };
    FailureItem { text: text.to_string(), detail: c.text.clone(), geom: c.geom.clone() }
}

/// Estado del cálculo de la figura (testeable sin visual).
#[derive(Debug, Clone)]
pub enum FigureState {
    Idle,
    Computing { job: u64, hash: u64, phase: Option<PhaseTag>, units: u64 },
    Ready { hash: u64, mesh: Arc<FigureMesh> },
    Failed { hash: u64, failure: FigureFailure },
}

impl FigureState {
    /// Huella del patrón al que se refiere el estado.
    pub fn hash(&self) -> Option<u64> {
        match self {
            FigureState::Idle => None,
            FigureState::Computing { hash, .. }
            | FigureState::Ready { hash, .. }
            | FigureState::Failed { hash, .. } => Some(*hash),
        }
    }
}

/// Por qué la barra no tiene plegado completo aunque el patrón sea válido, listo para enseñar.
#[derive(Debug, Clone, PartialEq)]
pub struct Approximation {
    pub summary: String,
    /// Los pliegues que no abren, resueltos a geometría del papel (puede estar vacío).
    pub items: Vec<FailureItem>,
}

/// Traduce el veredicto de la pista a un aviso. `cp` es el patrón que se pidió: los índices de
/// `stuck_creases` son los del patrón CONVEXIFICADO, que conserva los pliegues del original en su
/// sitio y añade las diagonales al final, así que un índice dentro de `cp.creases` es el mismo
/// pliegue (y el que se pasa se ignora).
pub fn approximation_of(status: &TrackStatus, cp: &CreasePattern) -> Approximation {
    let reason = match status {
        TrackStatus::Complete => None,
        TrackStatus::Partial { reason } | TrackStatus::Unavailable { reason } => Some(reason),
    };
    let Some(reason) = reason else {
        return Approximation { summary: APPROXIMATE_HEAD.to_string(), items: Vec::new() };
    };
    let (why, items) = match reason {
        TrackLimit::BudgetExhausted { .. } | TrackLimit::TooExpensive { .. } => (
            "Este patrón es demasiado grande para calcularlo entero. No es un error de tu dibujo."
                .to_string(),
            Vec::new(),
        ),
        TrackLimit::Blocked { stuck_creases, rms_to_plane } => {
            let items = stuck_items(cp, stuck_creases, *rms_to_plane);
            let why = if items.is_empty() {
                "Al desplegar, el papel no llega a abrirse del todo.".to_string()
            } else {
                format!(
                    "Al desplegar, el papel no llega a abrirse del todo: {} pliegue(s) no abren \
                     (marcados en el patrón).",
                    items.len()
                )
            };
            (why, items)
        }
        TrackLimit::Discontinuous { .. } => {
            ("El movimiento calculado da un salto brusco.".to_string(), Vec::new())
        }
        TrackLimit::FigurePenetrates { .. } => (
            "No se ha podido confirmar que el papel no se atraviesa en la figura final."
                .to_string(),
            Vec::new(),
        ),
        TrackLimit::BadMesh(_) => {
            ("No se ha podido construir la malla del plegado.".to_string(), Vec::new())
        }
    };
    Approximation { summary: format!("{APPROXIMATE_HEAD} {why}"), items }
}

/// Los pliegues que no abren como segmentos del papel.
fn stuck_items(cp: &CreasePattern, stuck: &[u32], rms: f64) -> Vec<FailureItem> {
    stuck
        .iter()
        .filter_map(|&i| {
            let c = cp.creases.get(i as usize).filter(|c| c.assignment.is_fold())?;
            let (a, b) = (cp.vertices.get(c.v0)?.position, cp.vertices.get(c.v1)?.position);
            Some(FailureItem {
                text: "Este pliegue no llega a abrirse al desplegar el papel.".to_string(),
                detail: format!("pliegue {i}; el papel queda a {rms:.3} de la diagonal del plano"),
                geom: CulpritGeom::Segment([[a.x, a.y], [b.x, b.y]]),
            })
        })
        .collect()
}

/// Estado de la PISTA de plegado (la que recorre la barra).
#[derive(Debug, Clone)]
pub enum TrackState {
    /// Sin pista (aún no hay figura certificada, o no la hay).
    Pending,
    /// La figura ya está y la pista se calcula; `fold_t` es el `t` por el que va el desplegado
    /// (1 al empezar, 0 al acabar).
    Computing { job: u64, hash: u64, fold_t: f32 },
    /// Pista completa de t = 0 a t = 1, con su pose en el visor.
    Complete { hash: u64, track: Arc<FoldTrack>, pose: TrackPose },
    /// No hay pista completa: la barra usa el plegado de siempre y se avisa.
    Approximate { hash: u64, why: Approximation },
}

impl TrackState {
    /// Huella del patrón al que se refiere (`None` sin pista).
    pub fn hash(&self) -> Option<u64> {
        match self {
            TrackState::Pending => None,
            TrackState::Computing { hash, .. }
            | TrackState::Complete { hash, .. }
            | TrackState::Approximate { hash, .. } => Some(*hash),
        }
    }
}

/// Lo que hay que decirle al usuario sobre el plegado del patrón actual.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice<'a> {
    /// Calculando; `progress` ∈ [0, 1).
    Computing { progress: f32, phase: Option<PhaseTag> },
    /// El patrón tiene un error (culpa del dibujo): los avisos localizados.
    PatternError(&'a FigureFailure),
    /// El patrón es válido pero el plegado completo no está disponible (no es culpa del dibujo).
    Approximate { summary: &'a str, items: &'a [FailureItem] },
}

/// El aviso del patrón de huella `doc_hash`, o `None` si todo va bien (pista completa o reposo).
pub fn notice<'a>(
    state: &'a FigureState,
    track: &'a TrackState,
    doc_hash: Option<u64>,
) -> Option<Notice<'a>> {
    let current = |h: u64| Some(h) == doc_hash;
    match state {
        FigureState::Failed { hash, failure } if current(*hash) => Some(match failure.blame {
            Blame::Pattern => Notice::PatternError(failure),
            Blame::Engine => {
                Notice::Approximate { summary: &failure.summary, items: &failure.items }
            }
        }),
        FigureState::Ready { hash, .. } if current(*hash) => match track {
            TrackState::Complete { hash, .. } if current(*hash) => None,
            TrackState::Approximate { hash, why } if current(*hash) => {
                Some(Notice::Approximate { summary: &why.summary, items: &why.items })
            }
            _ => {
                Some(Notice::Computing { progress: computing_progress(state, track), phase: None })
            }
        },
        FigureState::Computing { phase, .. } => {
            Some(Notice::Computing { progress: computing_progress(state, track), phase: *phase })
        }
        // Reposo o resultado de un patrón anterior: en cuanto el sistema lo vea, calcula.
        _ => Some(Notice::Computing { progress: 0.0, phase: None }),
    }
}

/// Fracción [0, 1) del cálculo: la figura ocupa el primer cuarto (por fase) y la pista el resto
/// (por lo desplegado). Nunca llega a 1: el 100 % es cuando el aviso desaparece.
pub fn computing_progress(state: &FigureState, track: &TrackState) -> f32 {
    let p = match (state, track) {
        (FigureState::Computing { phase, .. }, _) => {
            phase.map_or(0.0, |ph| 0.25 * (ph as u8 as f32) / 8.0)
        }
        (_, TrackState::Computing { fold_t, .. }) => 0.25 + 0.75 * (1.0 - fold_t.clamp(0.0, 1.0)),
        _ => 0.0,
    };
    p.clamp(0.0, 0.99)
}

/// ¿Hay un cálculo en vuelo (la figura o su pista)?
fn busy(state: &FigureState, track: &TrackState) -> bool {
    matches!(state, FigureState::Computing { .. }) || matches!(track, TrackState::Computing { .. })
}

/// Qué hacer ante el patrón actual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Lanzar un cálculo nuevo (cancelando antes el que vuela, si `cancel_first`).
    Start {
        cancel_first: bool,
    },
}

/// Decide, con la huella del patrón de AHORA, si hay que (re)calcular.
pub fn decide(state: &FigureState, track: &TrackState, doc_hash: u64) -> Step {
    match state.hash() {
        Some(hash) if hash == doc_hash => Step::Nothing,
        _ => Step::Start { cancel_first: busy(state, track) },
    }
}

/// La malla que hay que PINTAR, o `None`. Invariante I8: sin figura certificada y vigente no hay
/// malla. Vigente = su huella es la del patrón de ahora; y solo se pinta en la vista 3D.
pub fn displayed_mesh(
    state: &FigureState,
    show: bool,
    in_editor_2d: bool,
    doc_hash: u64,
) -> Option<&Arc<FigureMesh>> {
    match state {
        FigureState::Ready { hash, mesh } if show && !in_editor_2d && *hash == doc_hash => {
            Some(mesh)
        }
        _ => None,
    }
}

/// Lo último calculado COMPLETO (figura y pista) y la huella de su patrón (deshacer = instantáneo).
#[derive(Clone)]
struct Cached {
    hash: u64,
    mesh: Arc<FigureMesh>,
    track: TrackState,
}

/// Recurso de SESIÓN con el estado de la figura, el de su pista y el canal con el cálculo.
#[derive(Resource)]
pub struct FinalFigureRes {
    pub state: FigureState,
    /// La pista de plegado que recorre la barra.
    pub track: TrackState,
    /// ¿Se enseña la figura en lugar del plegado animado? (conmutador del panel).
    pub show: bool,
    pub layer_mode: LayerMode,
    /// Huella del patrón en el último fotograma (la fija `drive_final_figure`).
    pub current_hash: Option<u64>,
    /// Lo que pinta ahora el visor (lo fija `sync_final_figure_mesh`; lo lee quien tiene que
    /// esconder el plegado animado).
    pub displayed: bool,
    /// «Ver en el patrón»: al llegar al 2D, enfocar este punto (consumido por una vez).
    pub focus_on_enter: Option<(f64, f64)>,
    /// Posición de la barra sobre la pista (0 plano, 1 figura final).
    pub bar: f64,
    /// Huella del patrón para el que la barra ya adoptó la pista.
    pub adopted: Option<u64>,
    /// ¿La pista gobierna el papel del 3D ahora? (lo fija `sync_track_view`; lo leen la barra, la
    /// rueda, la física y el overlay).
    pub drives: bool,
    /// Triángulos que se atraviesan en el fotograma que se ve (lo fija `sync_track_view`).
    pub penetrating: usize,
    /// Lo último calculado completo.
    cache: Option<Cached>,
    /// El patrón que se pidió (para resolver a geometría los pliegues que no abren).
    request_cp: Option<Arc<CreasePattern>>,
    assembler: TrackAssembler,
    built_key: Option<(u64, LayerMode)>,
    next_job: u64,
    sender: Sender<WorkerMsg>,
    receiver: Mutex<Receiver<WorkerMsg>>,
    handle: Option<backend::Handle>,
}

impl Default for FinalFigureRes {
    fn default() -> Self {
        let (sender, receiver) = channel();
        FinalFigureRes {
            state: FigureState::Idle,
            track: TrackState::Pending,
            show: SHOW_FIGURE_BY_DEFAULT,
            layer_mode: LayerMode::default(),
            current_hash: None,
            displayed: false,
            focus_on_enter: None,
            bar: 0.0,
            adopted: None,
            drives: false,
            penetrating: 0,
            cache: None,
            request_cp: None,
            assembler: TrackAssembler::new(),
            built_key: None,
            next_job: 0,
            sender,
            receiver: Mutex::new(receiver),
            handle: None,
        }
    }
}

/// ¿La vista 3D enseña la figura final por defecto? NO: la barra de plegado de siempre es lo que
/// se ve; la figura es OPCIONAL y se enciende con «Ver la figura final». Aunque se encienda, si no
/// hay figura vigente, o mientras calcula, se ve el plegado de siempre.
pub const SHOW_FIGURE_BY_DEFAULT: bool = false;

impl Drop for FinalFigureRes {
    fn drop(&mut self) {
        // Cambiar de proyecto sustituye el recurso: el cálculo en vuelo ya no sirve a nadie.
        if let Some(handle) = self.handle.take() {
            backend::cancel(handle);
        }
    }
}

impl FinalFigureRes {
    /// El emisor del canal (los tests inyectan eventos por él).
    pub fn event_sender(&self) -> Sender<WorkerMsg> {
        self.sender.clone()
    }

    /// ¿Hay un cálculo en vuelo (la figura o su pista)?
    pub fn is_busy(&self) -> bool {
        busy(&self.state, &self.track)
    }

    /// El trabajo en vuelo, si lo hay: el de la figura o el de su pista.
    fn current_job(&self) -> Option<u64> {
        match (&self.state, &self.track) {
            (FigureState::Computing { job, .. }, _) => Some(*job),
            (_, TrackState::Computing { job, .. }) => Some(*job),
            _ => None,
        }
    }

    /// La pista completa del patrón de ahora, con su pose, si la hay.
    pub fn complete_track(&self) -> Option<(&Arc<FoldTrack>, &TrackPose)> {
        match (&self.track, self.current_hash) {
            (TrackState::Complete { hash, track, pose }, Some(now)) if *hash == now => {
                Some((track, pose))
            }
            _ => None,
        }
    }

    /// Cancela el cálculo en vuelo (si lo hay) y deja el estado en reposo.
    pub fn cancel(&mut self) {
        if let Some(handle) = self.handle.take() {
            backend::cancel(handle);
        }
        if self.is_busy() {
            self.state = FigureState::Idle;
            self.track = TrackState::Pending;
            self.assembler = TrackAssembler::new();
        }
    }

    /// Pide la figura y la pista de `cp`, que sale del patrón de huella `hash`. El estado pasa a
    /// «calculando» EN EL MISMO FOTOGRAMA. Si ya hay un cálculo en vuelo, se cancela.
    pub fn request(&mut self, hash: u64, cp: CreasePattern) {
        self.cancel();
        self.next_job += 1;
        let job = self.next_job;
        self.state = FigureState::Computing { job, hash, phase: None, units: 0 };
        self.track = TrackState::Pending;
        self.assembler = TrackAssembler::new();
        self.request_cp = Some(Arc::new(cp.clone()));
        let figure = FigureRequest { protocol: PROTOCOL, job, cp, work_cap: None, thickness: None };
        let req = TrackRequest { figure, track: FoldTrackParams::default() };
        self.handle = Some(backend::start(req, self.sender.clone()));
    }

    /// Fija un fallo inmediato (el dibujo no se puede convertir en patrón).
    pub fn fail_now(&mut self, hash: u64, failure: FigureFailure) {
        self.state = FigureState::Failed { hash, failure };
        self.track = TrackState::Pending;
    }

    /// Reutiliza lo último calculado completo si es el del patrón `hash`.
    pub fn reuse_cached(&mut self, hash: u64) -> bool {
        match &self.cache {
            Some(c) if c.hash == hash => {
                self.state = FigureState::Ready { hash, mesh: Arc::clone(&c.mesh) };
                self.track = c.track.clone();
                true
            }
            _ => false,
        }
    }

    /// Guarda en la caché el resultado completo del patrón `hash`.
    fn remember(&mut self, hash: u64) {
        if let FigureState::Ready { mesh, .. } = &self.state {
            self.cache = Some(Cached { hash, mesh: Arc::clone(mesh), track: self.track.clone() });
        }
    }

    /// La pista terminó (`None` = llegó rota): pasa a completa o a aproximada y se cachea.
    fn finish_track(&mut self, hash: u64, track: Option<FoldTrack>) {
        self.handle = None;
        self.assembler = TrackAssembler::new();
        let cp = self.request_cp.clone();
        self.track = finished_track(hash, track, cp.as_deref());
        self.remember(hash);
    }

    /// Drena el canal SIN bloquear. Descarta los eventos de otro `job`.
    pub fn poll(&mut self) {
        // Un candado envenenado solo significa que otro hilo cayó con él: el canal sigue vivo.
        let events: Vec<WorkerMsg> = {
            let receiver = self.receiver.lock().unwrap_or_else(|e| e.into_inner());
            receiver.try_iter().collect()
        };
        for event in events {
            let Some(current) = self.current_job() else {
                continue; // nada en vuelo: lo que llegue es de un trabajo ya cancelado
            };
            match event {
                WorkerMsg::Progress { job, phase, units } if job == current => {
                    if let FigureState::Computing { hash, .. } = self.state {
                        self.state =
                            FigureState::Computing { job, hash, phase: Some(phase), units };
                    }
                }
                WorkerMsg::Done { job, report } if job == current => {
                    self.finish_figure(job, report)
                }
                WorkerMsg::TrackProgress { job, fold_t, .. } if job == current => {
                    if let TrackState::Computing { hash, .. } = self.track {
                        self.track = TrackState::Computing { job, hash, fold_t };
                    }
                }
                WorkerMsg::TrackDone { job, .. } if job == current => {
                    let hash = self.track.hash().unwrap_or_default();
                    let track = self.assembler.push(&event);
                    self.finish_track(hash, track);
                }
                WorkerMsg::TrackHeader { job, .. } | WorkerMsg::TrackChunk { job, .. }
                    if job == current =>
                {
                    self.assembler.push(&event);
                }
                // `job: None` = el worker murió sin saber de qué trabajo: el en curso.
                WorkerMsg::Crashed { job, message } if job.is_none_or(|j| j == current) => {
                    self.handle = None;
                    self.assembler = TrackAssembler::new();
                    match self.state {
                        FigureState::Computing { hash, .. } => {
                            self.state =
                                FigureState::Failed { hash, failure: failure_of_crash(&message) };
                        }
                        _ => {
                            let hash = self.track.hash().unwrap_or_default();
                            self.track = TrackState::Approximate {
                                hash,
                                why: Approximation {
                                    summary: failure_of_crash(&message).summary,
                                    items: Vec::new(),
                                },
                            };
                        }
                    }
                }
                // Otro job (descartado), `Ready` (asunto del backend web) o lo ya tratado.
                _ => {}
            }
        }
    }

    /// Llegó el informe de la figura: figura (y su pista en camino) o fallo.
    fn finish_figure(&mut self, job: u64, report: figure_protocol::FigureReport) {
        let FigureState::Computing { hash, .. } = self.state else { return };
        match failure_of_verdict(&report.verdict) {
            Some(failure) => {
                self.handle = None;
                self.state = FigureState::Failed { hash, failure };
                self.track = TrackState::Pending;
            }
            None => {
                if let FigureVerdict::Figure(mesh) = report.verdict {
                    self.state = FigureState::Ready { hash, mesh: Arc::new(*mesh) };
                    // La pista llega a continuación por el mismo canal.
                    self.track = TrackState::Computing { job, hash, fold_t: 1.0 };
                }
            }
        }
    }
}

/// El estado final de una pista según lo que llegó (`None` = llegó rota).
fn finished_track(hash: u64, track: Option<FoldTrack>, cp: Option<&CreasePattern>) -> TrackState {
    let Some(track) = track else {
        return TrackState::Approximate {
            hash,
            why: Approximation {
                summary: format!(
                    "{APPROXIMATE_HEAD} La pista llegó incompleta (no es un error de tu dibujo)."
                ),
                items: Vec::new(),
            },
        };
    };
    if track.status == TrackStatus::Complete {
        if let Some(pose) = TrackPose::of(&track) {
            return TrackState::Complete { hash, track: Arc::new(track), pose };
        }
    }
    let why = match cp {
        Some(cp) => approximation_of(&track.status, cp),
        None => Approximation { summary: APPROXIMATE_HEAD.to_string(), items: Vec::new() },
    };
    TrackState::Approximate { hash, why }
}

/// Sistema: decide si hay que calcular y lo lanza. Solo en la vista 3D se EMPIEZA un cálculo; en
/// el 2D solo se cancela uno cuyo patrón ya cambió. Lee el documento sin marcarlo.
pub fn drive_final_figure(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mut figure: ResMut<FinalFigureRes>,
) {
    drive_once(&document.0, mode.0, &mut figure);
}

/// El paso testeable de [`drive_final_figure`].
pub fn drive_once(document: &EditorDocument, in_editor_2d: bool, figure: &mut FinalFigureRes) {
    let hash = document.validation_hash();
    if figure.current_hash != Some(hash) {
        figure.current_hash = Some(hash);
    }
    match decide(&figure.state, &figure.track, hash) {
        Step::Nothing => {}
        // En el 2D se edita: un cálculo de un patrón que ya cambió no sirve, pero no se empieza
        // otro hasta volver a la vista 3D.
        Step::Start { cancel_first } if in_editor_2d => {
            if cancel_first {
                figure.cancel();
            }
        }
        Step::Start { cancel_first } => {
            if cancel_first {
                figure.cancel();
            }
            if figure.reuse_cached(hash) {
                return;
            }
            match document.to_crease_pattern() {
                Ok(cp) => figure.request(hash, cp),
                Err(err) => figure.fail_now(hash, failure_of_planar(&err)),
            }
        }
    }
}

/// Sistema: recoge lo que el cálculo publicó.
pub fn poll_final_figure(mut figure: ResMut<FinalFigureRes>) {
    figure.poll();
}

/// La entidad que pinta la figura final.
#[derive(Component)]
pub struct FinalFigureSurface;

/// Malla de la entidad [`FinalFigureSurface`].
#[derive(Resource)]
pub struct FinalFigureMeshRes(pub Handle<Mesh>);

/// Arranque: la entidad (oculta) y su material (color de papel × color por vértice).
pub fn setup_final_figure(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::PrimitiveTopology;
    let handle =
        meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
    commands.spawn((
        FinalFigureSurface,
        Mesh3d(handle.clone()),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.93, 0.91, 0.86),
            perceptual_roughness: 0.9,
            cull_mode: None,
            double_sided: true,
            ..default()
        })),
        Visibility::Hidden,
    ));
    commands.insert_resource(FinalFigureMeshRes(handle));
}

/// Sistema: vuelca la figura vigente a la malla y la enseña; si no hay, la esconde y no deja
/// malla (I8). Solo reconstruye los buffers cuando cambia la figura o el modo de capas.
pub fn sync_final_figure_mesh(
    mode: Res<EditorModeRes>,
    mesh_res: Res<FinalFigureMeshRes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut figure: ResMut<FinalFigureRes>,
    appearance: Res<crate::appearance::RenderAppearance>,
    mut surfaces: Query<&mut Visibility, With<FinalFigureSurface>>,
    mut sides: Query<
        &mut Visibility,
        (With<crate::appearance_render::FigureSide>, Without<FinalFigureSurface>),
    >,
) {
    let hash = figure.current_hash.unwrap_or(0);
    let shown = displayed_mesh(&figure.state, figure.show, mode.0, hash).cloned();
    let displayed = shown.is_some();
    if figure.displayed != displayed {
        figure.displayed = displayed;
    }
    let (natural, own) =
        crate::appearance_render::side_visibility(displayed, appearance.effective_mode(displayed));
    for mut visibility in &mut surfaces {
        if *visibility != natural {
            *visibility = natural;
        }
    }
    for mut visibility in &mut sides {
        if *visibility != own {
            *visibility = own;
        }
    }
    let Some(mesh) = shown else {
        figure.built_key = None;
        return;
    };
    let key = (hash, figure.layer_mode);
    if figure.built_key == Some(key) {
        return;
    }
    let buffers = figure_buffers(&mesh, figure.layer_mode);
    if let Some(target) = meshes.get_mut(&mesh_res.0) {
        use bevy::mesh::Indices;
        target.insert_attribute(Mesh::ATTRIBUTE_POSITION, buffers.positions);
        target.insert_attribute(Mesh::ATTRIBUTE_NORMAL, buffers.normals);
        target.insert_attribute(Mesh::ATTRIBUTE_COLOR, buffers.colors);
        target.insert_indices(Indices::U32(buffers.indices));
        figure.built_key = Some(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::{AsyncComputeTaskPool, TaskPool};
    use editor_core::generators;
    use figure_protocol::{fingerprint, FigureReport};
    use std::time::{Duration, Instant};

    const WB3_GOLDEN: u64 = 0x17601f13e136bcbc;
    const MIURA_GOLDEN: u64 = 0x0786855d5c2e6679;

    fn pool() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
    }

    fn wb3_doc() -> EditorDocument {
        generators::waterbomb(3, 1.0).unwrap()
    }

    fn miura_doc() -> EditorDocument {
        generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap()
    }

    fn cp_of(doc: &EditorDocument) -> CreasePattern {
        doc.to_crease_pattern().unwrap()
    }

    /// Espera a que el estado deje de ser «calculando».
    fn settle(res: &mut FinalFigureRes) {
        let deadline = Instant::now() + Duration::from_secs(120);
        while res.is_busy() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
            res.poll();
        }
    }

    fn mesh_hash(res: &FinalFigureRes) -> u64 {
        match &res.state {
            FigureState::Ready { mesh, .. } => fingerprint(mesh),
            other => panic!("debia haber figura: {other:?}"),
        }
    }

    /// Un patrón NO plegable plano: el waterbomb con un vértice interior movido.
    fn broken_cp() -> CreasePattern {
        let mut cp = cp_of(&wb3_doc());
        let v = cp.vertices.iter().position(|v| !v.is_boundary).expect("hay un vertice interior");
        cp.vertices[v].position.x += 0.037;
        cp
    }

    fn failed_verdict() -> FigureVerdict {
        let req = FigureRequest {
            protocol: PROTOCOL,
            job: 1,
            cp: broken_cp(),
            work_cap: None,
            thickness: None,
        };
        figure_protocol::run_job(&req, |_, _| {}, || true).unwrap().verdict
    }

    // ------------------------------------------------------------ aviso: lenguaje y ubicación

    /// GARANTIZA: un patrón con un vértice roto da un aviso de culpa del DIBUJO, con al menos un
    /// sitio localizado y en lenguaje llano (sin volcar la estructura de Rust).
    #[test]
    fn a_broken_pattern_blames_the_pattern_and_locates_the_error() {
        let verdict = failed_verdict();
        let failure = failure_of_verdict(&verdict).expect("sin figura hay aviso");
        assert_eq!(failure.blame, Blame::Pattern, "{verdict:?}");
        assert!(!failure.items.is_empty());
        assert!(failure.items.iter().any(|i| i.focus_point().is_some()), "algun sitio localizado");
        assert!(failure.summary.contains("error"), "dice que hay un error: {}", failure.summary);
        assert!(failure.items.iter().all(|i| !i.text.contains("Kawasaki {")), "sin volcado crudo");
    }

    /// GARANTIZA: una figura no genera aviso.
    #[test]
    fn a_figure_is_not_a_failure() {
        let req = FigureRequest {
            protocol: PROTOCOL,
            job: 1,
            cp: cp_of(&wb3_doc()),
            work_cap: None,
            thickness: None,
        };
        let verdict = figure_protocol::run_job(&req, |_, _| {}, || true).unwrap().verdict;
        assert!(matches!(verdict, FigureVerdict::Figure(_)));
        assert!(failure_of_verdict(&verdict).is_none());
    }

    /// GARANTIZA: los fallos del MOTOR (tope de trabajo, fallo interno, caída) NO culpan al
    /// dibujo y lo dicen.
    #[test]
    fn engine_limits_do_not_blame_the_user() {
        let too_hard = FigureVerdict::TooHard { component: 0, size: 400, explored: 1000, found: 2 };
        let a = failure_of_verdict(&too_hard).unwrap();
        let b = failure_of_verdict(&FigureVerdict::Failed { message: "x".into() }).unwrap();
        let c = failure_of_crash("worker caido");
        for f in [&a, &b, &c] {
            assert_eq!(f.blame, Blame::Engine);
            assert!(f.summary.contains(APPROXIMATE_HEAD), "{}", f.summary);
            assert!(f.summary.contains("no es un error de tu dibujo"), "{}", f.summary);
            assert!(f.items.is_empty(), "el motor no da ubicacion en estos casos");
        }
    }

    /// GARANTIZA: un error de planarizado culpa al dibujo y se localiza si trae coordenadas.
    #[test]
    fn a_planar_error_blames_the_drawing_and_keeps_its_location() {
        let located = failure_of_planar(&PlanarError::DanglingCrease { x: 0.25, y: 0.5 });
        assert_eq!(located.blame, Blame::Pattern);
        assert_eq!(located.items[0].focus_point(), Some((0.25, 0.5)));
        let unlocated = failure_of_planar(&PlanarError::Disconnected);
        assert_eq!(unlocated.blame, Blame::Pattern);
        assert_eq!(unlocated.unlocated(), 1);
    }

    /// GARANTIZA: el foco de un segmento es su medio y el de un polígono su centroide.
    #[test]
    fn the_focus_point_of_each_geometry() {
        let item = |geom| FailureItem { text: String::new(), detail: String::new(), geom };
        assert_eq!(item(CulpritGeom::Point([1.0, 2.0])).focus_point(), Some((1.0, 2.0)));
        assert_eq!(
            item(CulpritGeom::Segment([[0.0, 0.0], [2.0, 4.0]])).focus_point(),
            Some((1.0, 2.0))
        );
        assert_eq!(
            item(CulpritGeom::Polygon(vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]))
                .focus_point(),
            Some((1.0, 1.0))
        );
        assert_eq!(item(CulpritGeom::Polygon(vec![])).focus_point(), None);
        assert_eq!(item(CulpritGeom::None).focus_point(), None);
    }

    // ------------------------------------------------------------ decidir y cachear

    fn ready(hash: u64) -> FigureState {
        let mesh = match figure_protocol::run_job(
            &FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp: cp_of(&wb3_doc()),
                work_cap: None,
                thickness: None,
            },
            |_, _| {},
            || true,
        )
        .unwrap()
        .verdict
        {
            FigureVerdict::Figure(m) => Arc::new(*m),
            other => panic!("{other:?}"),
        };
        FigureState::Ready { hash, mesh }
    }

    /// GARANTIZA la tabla de decisión: reposo calcula; mismo patrón no recalcula; otro patrón
    /// recalcula (cancelando si volaba).
    #[test]
    fn decide_only_recalculates_when_the_pattern_changed() {
        let computing = |hash| FigureState::Computing { job: 1, hash, phase: None, units: 0 };
        assert_eq!(
            decide(&FigureState::Idle, &TrackState::Pending, 7),
            Step::Start { cancel_first: false }
        );
        assert_eq!(decide(&computing(7), &TrackState::Pending, 7), Step::Nothing);
        assert_eq!(
            decide(&computing(6), &TrackState::Pending, 7),
            Step::Start { cancel_first: true }
        );
        assert_eq!(decide(&ready(7), &TrackState::Pending, 7), Step::Nothing);
        assert_eq!(decide(&ready(6), &TrackState::Pending, 7), Step::Start { cancel_first: false });
        let failed = |hash| FigureState::Failed { hash, failure: failure_of_crash("x") };
        assert_eq!(
            decide(&failed(7), &TrackState::Pending, 7),
            Step::Nothing,
            "un fallo no se reintenta en bucle"
        );
        assert_eq!(
            decide(&failed(6), &TrackState::Pending, 7),
            Step::Start { cancel_first: false }
        );
    }

    /// GARANTIZA (I8): sin figura vigente no hay malla; con ella, solo en 3D y con el conmutador.
    #[test]
    fn a_mesh_is_displayed_only_for_a_current_figure_in_3d() {
        let state = ready(7);
        assert!(displayed_mesh(&state, true, false, 7).is_some());
        assert!(displayed_mesh(&state, true, false, 8).is_none(), "patron cambiado: obsoleta");
        assert!(displayed_mesh(&state, true, true, 7).is_none(), "en el editor 2D no se pinta");
        assert!(displayed_mesh(&state, false, false, 7).is_none(), "conmutador apagado");
        assert!(displayed_mesh(&FigureState::Idle, true, false, 0).is_none());
        let failed = FigureState::Failed { hash: 7, failure: failure_of_crash("x") };
        assert!(displayed_mesh(&failed, true, false, 7).is_none());
        let computing = FigureState::Computing { job: 1, hash: 7, phase: None, units: 0 };
        assert!(displayed_mesh(&computing, true, false, 7).is_none());
    }

    fn tiny_ready(hash: u64) -> FigureState {
        let mesh = figure_protocol::FigureMesh {
            thickness: 0.01,
            points: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            nodes: vec![[0, 0], [1, 0], [2, 0]],
            triangles: vec![[0, 0, 1, 2]],
            face_flipped: vec![false],
            notes: vec![],
            stats: figure_protocol::MeshStats::default(),
            bar_strain: None,
        };
        FigureState::Ready { hash, mesh: Arc::new(mesh) }
    }

    /// GARANTIZA: la barra de plegado de siempre es lo que se ve por defecto. Una figura vigente
    /// NO sustituye al plegado animado (ni lo oculta) hasta que el usuario enciende el conmutador,
    /// y al apagarlo todo vuelve al estado anterior.
    #[test]
    fn a_current_figure_does_not_replace_the_animated_fold_until_toggled_on() {
        use crate::app::PaperSurface;
        use crate::editor_ui::editor_visibility;
        use bevy::ecs::system::RunSystemOnce;
        use bevy::mesh::PrimitiveTopology;

        let mut world = World::new();
        world.insert_resource(crate::appearance::RenderAppearance::default());
        world.insert_resource(EditorModeRes(false));
        let mut meshes = Assets::<Mesh>::default();
        let handle = meshes.add(Mesh::new(
            PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::default(),
        ));
        world.insert_resource(meshes);
        world.insert_resource(FinalFigureMeshRes(handle));
        let mut res = FinalFigureRes::default();
        res.state = tiny_ready(7);
        res.current_hash = Some(7);
        world.insert_resource(res);
        let surface = world.spawn((FinalFigureSurface, Visibility::Hidden)).id();
        let paper = world.spawn((PaperSurface, Visibility::Inherited)).id();

        let step = |world: &mut World| {
            world.run_system_once(sync_final_figure_mesh).unwrap();
            world.run_system_once(editor_visibility).unwrap();
        };
        step(&mut world);
        assert!(!world.resource::<FinalFigureRes>().displayed, "apagada por defecto");
        assert_eq!(*world.get::<Visibility>(paper).unwrap(), Visibility::Inherited);
        assert_eq!(*world.get::<Visibility>(surface).unwrap(), Visibility::Hidden);

        world.resource_mut::<FinalFigureRes>().show = true;
        step(&mut world);
        assert!(world.resource::<FinalFigureRes>().displayed);
        assert_eq!(*world.get::<Visibility>(paper).unwrap(), Visibility::Hidden);
        assert_eq!(*world.get::<Visibility>(surface).unwrap(), Visibility::Inherited);

        world.resource_mut::<FinalFigureRes>().show = false;
        step(&mut world);
        assert!(!world.resource::<FinalFigureRes>().displayed);
        assert_eq!(*world.get::<Visibility>(paper).unwrap(), Visibility::Inherited);
        assert_eq!(*world.get::<Visibility>(surface).unwrap(), Visibility::Hidden);
    }

    // ------------------------------------------------------------ el canal y el backend

    /// GARANTIZA: pedir una figura la deja «calculando» YA, el resultado llega por el canal y es
    /// la huella dorada del motor (el cliente consume el mismo bucle que el worker).
    #[test]
    fn requesting_computes_in_the_background_and_gives_the_golden_figure() {
        pool();
        let mut res = FinalFigureRes::default();
        res.request(1, cp_of(&wb3_doc()));
        assert!(matches!(res.state, FigureState::Computing { hash: 1, .. }), "calculando ya");
        settle(&mut res);
        assert_eq!(mesh_hash(&res), WB3_GOLDEN);
    }

    /// GARANTIZA: cancelar y pedir otro patrón NUNCA deja pasar el resultado del primero.
    #[test]
    fn a_cancelled_job_never_delivers_its_result() {
        pool();
        let mut res = FinalFigureRes::default();
        res.request(1, cp_of(&wb3_doc()));
        res.cancel();
        assert!(matches!(res.state, FigureState::Idle));
        res.request(2, cp_of(&miura_doc()));
        settle(&mut res);
        assert!(matches!(res.state, FigureState::Ready { hash: 2, .. }));
        assert_eq!(mesh_hash(&res), MIURA_GOLDEN, "es la figura del Miura, no la del waterbomb");
    }

    /// GARANTIZA: un evento de otro `job` se descarta sin tocar el estado.
    #[test]
    fn events_from_another_job_are_discarded() {
        pool();
        let mut res = FinalFigureRes::default();
        res.state = FigureState::Computing { job: 5, hash: 1, phase: None, units: 0 };
        let tx = res.event_sender();
        tx.send(WorkerMsg::Progress { job: 4, phase: PhaseTag::Search, units: 99 }).unwrap();
        tx.send(WorkerMsg::Crashed { job: Some(4), message: "viejo".into() }).unwrap();
        res.poll();
        match &res.state {
            FigureState::Computing { units: 0, phase: None, .. } => {}
            other => panic!("el evento viejo no debe cambiar nada: {other:?}"),
        }
        tx.send(WorkerMsg::Progress { job: 5, phase: PhaseTag::Search, units: 99 }).unwrap();
        res.poll();
        assert!(matches!(
            res.state,
            FigureState::Computing { phase: Some(PhaseTag::Search), units: 99, .. }
        ));
    }

    /// GARANTIZA: `Crashed` del job en curso lleva a un fallo del MOTOR (no culpa del dibujo).
    #[test]
    fn a_crash_becomes_an_engine_failure() {
        let mut res = FinalFigureRes::default();
        res.state = FigureState::Computing { job: 3, hash: 1, phase: None, units: 0 };
        res.event_sender()
            .send(WorkerMsg::Crashed { job: Some(3), message: "boom".into() })
            .unwrap();
        res.poll();
        match &res.state {
            FigureState::Failed { failure, hash: 1 } => assert_eq!(failure.blame, Blame::Engine),
            other => panic!("{other:?}"),
        }
    }

    /// GARANTIZA: un `Done` con otro veredicto que figura pasa a fallo localizado del dibujo.
    #[test]
    fn done_without_a_figure_becomes_a_located_failure() {
        let mut res = FinalFigureRes::default();
        res.state = FigureState::Computing { job: 3, hash: 9, phase: None, units: 0 };
        let report = FigureReport { job: 3, units: 1, verdict: failed_verdict() };
        res.event_sender().send(WorkerMsg::Done { job: 3, report }).unwrap();
        res.poll();
        match &res.state {
            FigureState::Failed { failure, hash: 9 } => {
                assert_eq!(failure.blame, Blame::Pattern);
                assert!(failure.unlocated() < failure.items.len());
            }
            other => panic!("{other:?}"),
        }
    }

    /// GARANTIZA: una tarea que entra en pánico NO deja el estado «calculando» para siempre: llega
    /// `Crashed` y queda un fallo.
    #[test]
    fn a_panicking_task_ends_in_a_failure() {
        pool();
        let mut res = FinalFigureRes::default();
        res.state = FigureState::Computing { job: 1, hash: 1, phase: None, units: 0 };
        let handle = backend::start_task(1, res.event_sender(), |_, _| panic!("boom del test"));
        res.handle = Some(handle);
        settle(&mut res);
        match &res.state {
            FigureState::Failed { failure, .. } => {
                assert_eq!(failure.blame, Blame::Engine);
                assert!(failure.items.is_empty());
            }
            other => panic!("debia quedar fallido: {other:?}"),
        }
    }

    /// GARANTIZA: volver a un patrón ya calculado reutiliza la figura (cache por huella) sin
    /// lanzar nada.
    #[test]
    fn the_cache_returns_a_known_pattern_instantly() {
        pool();
        let mut res = FinalFigureRes::default();
        res.request(1, cp_of(&wb3_doc()));
        settle(&mut res);
        res.state = FigureState::Idle;
        assert!(!res.reuse_cached(2), "otro patron: no hay cache");
        assert!(res.reuse_cached(1));
        assert_eq!(mesh_hash(&res), WB3_GOLDEN);
    }

    // ------------------------------------------------------------ el sistema

    /// GARANTIZA: en 3D un patrón nuevo lanza el cálculo; el mismo patrón no lo repite; editarlo
    /// lanza otro (job nuevo); en el 2D no se empieza nada.
    #[test]
    fn drive_starts_in_3d_only_and_only_when_the_pattern_changes() {
        pool();
        let mut res = FinalFigureRes::default();
        let doc = wb3_doc();
        drive_once(&doc, true, &mut res);
        assert!(matches!(res.state, FigureState::Idle), "en el 2D no se calcula");
        drive_once(&doc, false, &mut res);
        let first = match res.state {
            FigureState::Computing { job, .. } => job,
            ref other => panic!("{other:?}"),
        };
        drive_once(&doc, false, &mut res);
        assert!(matches!(res.state, FigureState::Computing { job, .. } if job == first));
        settle(&mut res);
        assert!(matches!(res.state, FigureState::Ready { .. }));
        drive_once(&doc, false, &mut res);
        assert!(matches!(res.state, FigureState::Ready { .. }), "mismo patron: sin recalcular");
        drive_once(&miura_doc(), false, &mut res);
        assert!(matches!(res.state, FigureState::Computing { job, .. } if job != first));
        // Editar en el 2D mientras calcula lo cancela.
        drive_once(&wb3_doc(), true, &mut res);
        assert!(matches!(res.state, FigureState::Idle), "{:?}", res.state);
    }

    /// GARANTIZA: el sistema solo LEE el documento: ejecutarlo no lo marca como cambiado.
    #[test]
    fn the_drive_system_does_not_mark_the_document_as_changed() {
        use bevy::ecs::system::RunSystemOnce;
        pool();
        let mut world = World::new();
        world.insert_resource(EditorModeRes(false));
        world.insert_resource(EditorDocumentRes(wb3_doc()));
        world.insert_resource(FinalFigureRes::default());
        world.clear_trackers();
        world.run_system_once(drive_final_figure).unwrap();
        assert!(!world.resource_ref::<EditorDocumentRes>().is_changed());
        assert!(matches!(world.resource::<FinalFigureRes>().state, FigureState::Computing { .. }));
    }

    // ------------------------------------------------------------ la pista: avisos

    fn is_fold_crease(cp: &CreasePattern, i: usize) -> bool {
        cp.creases[i].assignment.is_fold()
    }

    /// GARANTIZA: cada límite de la pista dice que el plegado completo todavía no está disponible
    /// y que la barra muestra una aproximación (sin culpar al dibujo).
    #[test]
    fn every_limit_says_the_complete_fold_is_not_available_yet() {
        let cp = cp_of(&miura_doc());
        let limits = [
            TrackLimit::BudgetExhausted { t_reached: 0.5 },
            TrackLimit::TooExpensive { t_reached: 0.9, projected_units: 9 },
            TrackLimit::Blocked { rms_to_plane: 0.2, stuck_creases: vec![] },
            TrackLimit::Discontinuous { disp_max: 0.5 },
            TrackLimit::FigurePenetrates { pairs: 3 },
            TrackLimit::BadMesh(engine::fold_track::MeshKind::Empty),
        ];
        for reason in limits {
            for status in [
                TrackStatus::Unavailable { reason: reason.clone() },
                TrackStatus::Partial { reason: reason.clone() },
            ] {
                let a = approximation_of(&status, &cp);
                assert!(a.summary.starts_with(APPROXIMATE_HEAD), "{reason:?}: {}", a.summary);
                assert!(a.summary.contains("aproximación"), "{}", a.summary);
            }
        }
    }

    /// GARANTIZA: los pliegues que no abren salen localizados en el papel (el segmento del pliegue)
    /// y el resumen dice cuántos son.
    #[test]
    fn stuck_creases_are_located_on_the_paper() {
        let cp = cp_of(&miura_doc());
        let folds: Vec<usize> = (0..cp.creases.len()).filter(|&i| is_fold_crease(&cp, i)).collect();
        let (a, b) = (folds[0], folds[1]);
        let status = TrackStatus::Unavailable {
            reason: TrackLimit::Blocked {
                rms_to_plane: 0.3,
                stuck_creases: vec![a as u32, b as u32],
            },
        };
        let out = approximation_of(&status, &cp);
        assert_eq!(out.items.len(), 2);
        let c = &cp.creases[a];
        let (p, q) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
        assert_eq!(out.items[0].geom, CulpritGeom::Segment([[p.x, p.y], [q.x, q.y]]));
        assert!(out.items[0].focus_point().is_some());
        assert!(out.summary.contains("2 pliegue(s)"), "{}", out.summary);
    }

    /// GARANTIZA: un índice fuera del patrón (una diagonal añadida al convexificar) o de un
    /// borde no se señala: no hay a qué traducirlo.
    #[test]
    fn a_stuck_index_outside_the_pattern_or_not_a_fold_is_ignored() {
        let cp = cp_of(&miura_doc());
        let border = (0..cp.creases.len()).find(|&i| !is_fold_crease(&cp, i)).expect("hay borde");
        let status = TrackStatus::Unavailable {
            reason: TrackLimit::Blocked {
                rms_to_plane: 0.3,
                stuck_creases: vec![cp.creases.len() as u32 + 5, border as u32],
            },
        };
        let out = approximation_of(&status, &cp);
        assert!(out.items.is_empty());
        assert!(out.summary.contains("no llega a abrirse"), "{}", out.summary);
    }

    fn engine_state() -> FigureState {
        FigureState::Failed { hash: 7, failure: engine_failure("x") }
    }

    fn approx_state() -> TrackState {
        TrackState::Approximate {
            hash: 7,
            why: Approximation { summary: "s".into(), items: vec![] },
        }
    }

    /// GARANTIZA la tabla de avisos: error del dibujo → localizado; límite del motor o pista
    /// aproximada → «no disponible todavía»; calculando → progreso; pista completa → nada. Un
    /// resultado de otro patrón cuenta como «calculando».
    #[test]
    fn the_notice_distinguishes_a_pattern_error_from_an_unavailable_fold() {
        let pending = TrackState::Pending;
        let planar = failure_of_planar(&PlanarError::Disconnected);
        let broken = FigureState::Failed { hash: 7, failure: planar };
        assert!(matches!(notice(&broken, &pending, Some(7)), Some(Notice::PatternError(_))));
        assert!(matches!(
            notice(&engine_state(), &pending, Some(7)),
            Some(Notice::Approximate { .. })
        ));
        assert!(matches!(
            notice(&ready(7), &approx_state(), Some(7)),
            Some(Notice::Approximate { summary: "s", .. })
        ));
        let running = TrackState::Computing { job: 1, hash: 7, fold_t: 0.5 };
        assert!(matches!(notice(&ready(7), &running, Some(7)), Some(Notice::Computing { .. })));
        let busy_figure = FigureState::Computing { job: 1, hash: 7, phase: None, units: 0 };
        assert!(matches!(notice(&busy_figure, &pending, Some(7)), Some(Notice::Computing { .. })));
        assert!(matches!(
            notice(&FigureState::Idle, &pending, Some(7)),
            Some(Notice::Computing { .. })
        ));
        assert!(
            matches!(notice(&ready(6), &approx_state(), Some(7)), Some(Notice::Computing { .. })),
            "resultado de otro patron"
        );
        let done = TrackState::Complete {
            hash: 7,
            track: Arc::new(one_frame_track()),
            pose: TrackPose::of(&one_frame_track()).unwrap(),
        };
        assert_eq!(notice(&ready(7), &done, Some(7)), None, "pista completa: sin aviso");
    }

    /// GARANTIZA: el progreso crece con las fases de la figura y con lo desplegado de la pista,
    /// sin bajar nunca al pasar de una etapa a la otra y sin llegar al 100 %.
    #[test]
    fn progress_is_monotone_across_both_stages_and_never_reaches_one() {
        let fig = |phase| FigureState::Computing { job: 1, hash: 7, phase, units: 0 };
        let pending = TrackState::Pending;
        let p0 = computing_progress(&fig(None), &pending);
        let p1 = computing_progress(&fig(Some(PhaseTag::Search)), &pending);
        let p2 = computing_progress(&fig(Some(PhaseTag::Verify)), &pending);
        let t = |fold_t| TrackState::Computing { job: 1, hash: 7, fold_t };
        let q0 = computing_progress(&ready(7), &t(1.0));
        let q1 = computing_progress(&ready(7), &t(0.5));
        let q2 = computing_progress(&ready(7), &t(0.0));
        assert!(
            p0 < p1 && p1 < p2 && p2 <= q0 && q0 < q1 && q1 < q2,
            "{p0} {p1} {p2} {q0} {q1} {q2}"
        );
        assert!(q2 < 1.0);
    }

    // ------------------------------------------------------------ la pista: flujo

    /// Una pista sin fotogramas con el veredicto `status`.
    fn empty_track(status: TrackStatus) -> FoldTrack {
        FoldTrack {
            status,
            metrics: Default::default(),
            diagonal: 1.0,
            paper: vec![],
            triangles: vec![],
            tri_face: vec![],
            frames: vec![],
            fold_t: vec![],
            arc: vec![],
            pen_offsets: vec![],
            pen_tris: vec![],
        }
    }

    /// Una pista mínima de un triángulo y un fotograma (suficiente para tener pose).
    fn one_frame_track() -> FoldTrack {
        FoldTrack {
            paper: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
            frames: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            fold_t: vec![1.0],
            arc: vec![1.0],
            ..empty_track(TrackStatus::Complete)
        }
    }

    fn wb3_report(job: u64) -> figure_protocol::FigureReport {
        let req = FigureRequest {
            protocol: PROTOCOL,
            job,
            cp: cp_of(&wb3_doc()),
            work_cap: None,
            thickness: None,
        };
        figure_protocol::run_job(&req, |_, _| {}, || true).unwrap()
    }

    fn computing_res(job: u64, hash: u64) -> FinalFigureRes {
        let mut res = FinalFigureRes::default();
        res.state = FigureState::Computing { job, hash, phase: None, units: 0 };
        res
    }

    /// GARANTIZA: la figura llega ANTES que su pista: queda lista y la pista «calculando», con el
    /// progreso del desplegado.
    #[test]
    fn the_figure_arrives_before_its_track() {
        let mut res = computing_res(3, 9);
        let tx = res.event_sender();
        tx.send(WorkerMsg::Done { job: 3, report: wb3_report(3) }).unwrap();
        res.poll();
        assert!(matches!(res.state, FigureState::Ready { hash: 9, .. }));
        assert!(matches!(res.track, TrackState::Computing { job: 3, hash: 9, .. }));
        assert!(res.is_busy());
        tx.send(WorkerMsg::TrackProgress {
            job: 3,
            phase: engine::fold_track::TrackPhase::Unfold,
            units: 99,
            fold_t: 0.4,
        })
        .unwrap();
        res.poll();
        assert!(matches!(res.track, TrackState::Computing { fold_t, .. } if fold_t == 0.4));
    }

    /// GARANTIZA: una pista que no es completa llega como aproximación (la barra seguirá con la
    /// física) y se cachea con su figura.
    #[test]
    fn an_unavailable_track_becomes_an_approximation() {
        let mut res = computing_res(3, 9);
        res.request_cp = Some(Arc::new(cp_of(&wb3_doc())));
        let tx = res.event_sender();
        tx.send(WorkerMsg::Done { job: 3, report: wb3_report(3) }).unwrap();
        let status = TrackStatus::Unavailable {
            reason: TrackLimit::TooExpensive { t_reached: 0.9, projected_units: 10 },
        };
        for msg in figure_protocol::track_messages(3, &empty_track(status)) {
            tx.send(msg).unwrap();
        }
        res.poll();
        assert!(!res.is_busy());
        match &res.track {
            TrackState::Approximate { hash: 9, why } => {
                assert!(why.summary.starts_with(APPROXIMATE_HEAD), "{}", why.summary)
            }
            other => panic!("{other:?}"),
        }
        assert!(res.reuse_cached(9), "tambien se cachea");
    }

    /// GARANTIZA: si el cálculo muere tras la figura, la figura se conserva y la pista pasa a
    /// aproximada (el motor, no el dibujo).
    #[test]
    fn a_crash_after_the_figure_keeps_the_figure_and_approximates_the_track() {
        let mut res = computing_res(3, 9);
        let tx = res.event_sender();
        tx.send(WorkerMsg::Done { job: 3, report: wb3_report(3) }).unwrap();
        tx.send(WorkerMsg::Crashed { job: Some(3), message: "boom".into() }).unwrap();
        res.poll();
        assert!(matches!(res.state, FigureState::Ready { .. }));
        assert!(matches!(res.track, TrackState::Approximate { hash: 9, .. }), "{:?}", res.track);
        assert!(!res.is_busy());
    }

    /// GARANTIZA: los eventos de la pista de otro `job` se descartan.
    #[test]
    fn track_events_of_another_job_are_discarded() {
        let mut res = computing_res(5, 1);
        let tx = res.event_sender();
        tx.send(WorkerMsg::Done { job: 5, report: wb3_report(5) }).unwrap();
        res.poll();
        let before = format!("{:?}", res.track);
        for msg in figure_protocol::track_messages(4, &empty_track(TrackStatus::Complete)) {
            tx.send(msg).unwrap();
        }
        tx.send(WorkerMsg::TrackProgress {
            job: 4,
            phase: engine::fold_track::TrackPhase::Unfold,
            units: 1,
            fold_t: 0.1,
        })
        .unwrap();
        res.poll();
        assert_eq!(format!("{:?}", res.track), before);
    }

    /// GARANTIZA: cancelar con la pista a medias la suelta (nada «calculando» para siempre) y su
    /// resultado tardío no entra.
    #[test]
    fn cancelling_a_running_track_drops_it() {
        let mut res = computing_res(3, 9);
        let tx = res.event_sender();
        tx.send(WorkerMsg::Done { job: 3, report: wb3_report(3) }).unwrap();
        res.poll();
        assert!(res.is_busy());
        res.cancel();
        assert!(matches!(res.state, FigureState::Idle));
        assert!(matches!(res.track, TrackState::Pending));
        for msg in figure_protocol::track_messages(3, &empty_track(TrackStatus::Complete)) {
            tx.send(msg).unwrap();
        }
        res.poll();
        assert!(matches!(res.track, TrackState::Pending), "el resultado tardio no entra");
    }

    /// GARANTIZA, por el hilo REAL: pedir un Miura deja la figura y la pista COMPLETA (con pose),
    /// que solo cuenta como «del patrón de ahora» si la huella coincide; y volver a ese patrón
    /// reutiliza figura y pista sin lanzar nada.
    #[test]
    fn a_miura_gets_a_complete_track_and_the_cache_returns_it() {
        pool();
        let mut res = FinalFigureRes::default();
        res.request(1, cp_of(&miura_doc()));
        settle(&mut res);
        assert!(matches!(res.state, FigureState::Ready { hash: 1, .. }), "{:?}", res.state);
        let frames = match &res.track {
            TrackState::Complete { hash: 1, track, .. } => track.frame_count(),
            other => panic!("{other:?}"),
        };
        assert!(frames > 10);
        assert!(res.complete_track().is_none(), "sin huella actual no es la del patron de ahora");
        res.current_hash = Some(1);
        assert!(res.complete_track().is_some());
        res.current_hash = Some(2);
        assert!(res.complete_track().is_none(), "patron cambiado: la pista no vale");
        res.state = FigureState::Idle;
        res.track = TrackState::Pending;
        assert!(res.reuse_cached(1));
        assert!(matches!(res.track, TrackState::Complete { hash: 1, .. }));
    }

    /// MEDIDA (#[ignore]): la grulla del usuario por el camino REAL de la app (FOLD → documento →
    /// `drive_once` en 3D → hilo del pool → `poll`). Ruta en `CRANE_FOLD` (por defecto, la de
    /// Descargas). Imprime el tiempo de pared y las cifras de la figura.
    #[test]
    #[ignore = "medida local: lee el FOLD de la grulla del usuario (CRANE_FOLD)"]
    fn crane_through_the_app_path() {
        pool();
        let path = std::env::var("CRANE_FOLD")
            .unwrap_or_else(|_| r"C:\Users\sergi\Downloads\crane.fold".to_string());
        let Ok(json) = std::fs::read_to_string(&path) else {
            eprintln!("sin {path}: se salta la medida");
            return;
        };
        let cp = formats::fold::from_fold(&json).expect("la grulla importa").cp;
        let doc = editor_core::import::document_from_crease_pattern(&cp, 4).expect("documento");
        let mut res = FinalFigureRes::default();
        let t0 = Instant::now();
        drive_once(&doc, false, &mut res);
        let started = t0.elapsed();
        settle(&mut res);
        let total = t0.elapsed();
        match &res.state {
            FigureState::Ready { mesh, .. } => eprintln!(
                "GRULLA: figura en {total:?} (pedir {started:?}); {} capas, {} triangulos, {} nodos, estirado {:?}",
                mesh.stats.max_k + 1,
                mesh.triangles.len(),
                mesh.nodes.len(),
                mesh.bar_strain
            ),
            FigureState::Failed { failure, .. } => {
                eprintln!("GRULLA: SIN figura en {total:?}: {}", failure.summary);
                for item in &failure.items {
                    eprintln!("  - {} {:?}", item.text, item.focus_point());
                }
            }
            other => panic!("{other:?}"),
        }
        assert!(started < Duration::from_millis(250), "pedir no debe bloquear el fotograma");
    }
}
