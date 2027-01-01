//! El plegado completo conectado a la app (cambio `estado-plano-con-capas`): la figura final y su pista.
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
//! sesión (pedirlo la marcaría como modificada). La conversión de la pista al visor (y el convenio
//! de z) vive en `track_view`.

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

use crate::appearance::LayerSupport;
use crate::editor_ui::{EditorDocumentRes, EditorModeRes};
use crate::mv_assign_ui::MvAssignRes;
use crate::track_stages::{approx_items, approx_summary, failure_items, failure_summary};
use crate::track_view::TrackPose;

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    //! Backend NATIVO: una tarea del pool de Bevy con cancelación por `AtomicBool`.
    use super::*;
    use crate::track_disk_cache::TrackDiskCache;
    use bevy::tasks::AsyncComputeTaskPool;
    use figure_protocol::{preview_messages, track_messages, RunProgress, TrackOutcome};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Lo que hay que guardar para cancelar el cálculo en vuelo.
    pub struct Handle(Arc<AtomicBool>);

    /// El TURNO de cálculo de un documento: la tarea lo toma antes de calcular y lo suelta al
    /// acabar, así que un cálculo nuevo ESPERA a que el anterior (ya cancelado) suelte la CPU.
    /// Sin él, cada «Simular en 3D» dejaba otro hilo calculando a la vez (MEDIDO en la v0.2.0: dos
    /// hilos al 100 % de dos intentos sobre el mismo proyecto).
    pub type Turn = Arc<std::sync::Mutex<()>>;

    /// Unidades mínimas entre dos avisos de progreso (el motor avanza de 64 en 64).
    const PROGRESS_STEP: u64 = 256;

    /// Lanza `work` en el pool, con red de seguridad: si entra en pánico, el canal recibe
    /// `Crashed` (nunca queda el estado en «calculando» para siempre). `work` recibe el canal,
    /// publica por él sus mensajes y el indicador de cancelación; devuelve `None` si se canceló.
    ///
    /// La tarea calcula con `turn` tomado (ver [`Turn`]): si se canceló mientras esperaba el
    /// turno, ni empieza.
    pub fn start_task<F>(job: u64, sender: Sender<WorkerMsg>, turn: Turn, work: F) -> Handle
    where
        F: FnOnce(&Sender<WorkerMsg>, &Arc<AtomicBool>) -> Option<()> + Send + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        AsyncComputeTaskPool::get()
            .spawn(async move {
                // Un candado envenenado solo dice que el anterior cayó: el turno sigue valiendo.
                let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
                if flag.load(Ordering::Relaxed) {
                    return;
                }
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

    /// El trabajo del cálculo de `req` (la figura y, tras certificarla, su pista) con el bucle
    /// único del motor, para [`start_task`]. Publica por el canal lo mismo que el worker web:
    /// `Progress`, `Done` de la figura, `TrackStage` y `TrackProgress` de la pista y los mensajes
    /// de la pista. La pista mira la cancelación DENTRO de sus pasos largos.
    ///
    /// Con `disk`, el cálculo (siempre en el hilo del pool, nunca en el de la ventana) primero
    /// busca la pista del patrón `hash` en la caché de disco: si está, solo calcula la figura (1 s)
    /// y entrega la pista guardada; si no, la calcula y, si sale COMPLETA, la guarda DESPUÉS de
    /// entregarla (la ventana no espera al disco). La pista rápida que la física va a afinar se
    /// guarda ya, marcada `unrefined`, para no perderla si se sale antes; con `refine` esa marca
    /// no basta y se vuelve a calcular.
    pub fn track_work(
        req: TrackRequest,
        disk: Option<TrackDiskCache>,
        hash: u64,
        refine: bool,
    ) -> impl FnOnce(&Sender<WorkerMsg>, &Arc<AtomicBool>) -> Option<()> + Send + 'static {
        let job = req.figure.job;
        move |tx, cancel| {
            let (mut last_figure, mut last_track) = (0u64, 0u64);
            let keep_going = || !cancel.load(Ordering::Relaxed);
            let on_figure_progress = |phase, units: u64, last: &mut u64| {
                if units >= *last + PROGRESS_STEP {
                    *last = units;
                    let _ = tx.send(WorkerMsg::Progress { job, phase, units });
                }
            };
            let saved = disk.as_ref().and_then(|d| d.load(hash));
            if let Some(track) = saved.filter(|t| !(refine && t.metrics.unrefined)) {
                let report = figure_protocol::run_job(
                    &req.figure,
                    |phase, units| on_figure_progress(phase, units, &mut last_figure),
                    keep_going,
                )?;
                let has_figure =
                    matches!(report.verdict, FigureVerdict::Figure(_) | FigureVerdict::Curved);
                let _ = tx.send(WorkerMsg::Done { job, report });
                if has_figure {
                    for msg in track_messages(job, &track) {
                        let _ = tx.send(msg);
                    }
                }
                return Some(());
            }
            // la pista mira la cancelación también DENTRO de sus pasos largos (las etapas de una
            // ronda, en paralelo, y el tramo aproximado): ver `FoldTrackJob::with_keep_going`
            let inner = Arc::clone(cancel);
            let go: engine::fold_track::KeepGoing =
                Arc::new(move || !inner.load(Ordering::Relaxed));
            let outcome = figure_protocol::run_job_and_fold(
                &req,
                |report| {
                    let _ = tx.send(WorkerMsg::Done { job, report: report.clone() });
                },
                |preview| {
                    for msg in preview_messages(job, preview) {
                        let _ = tx.send(msg);
                    }
                    if let Some(disk) = &disk {
                        let mut saved = preview.clone();
                        saved.metrics.unrefined = true;
                        let _ = disk.store(hash, &saved);
                    }
                },
                |progress| match progress {
                    RunProgress::Figure { phase, units } => {
                        on_figure_progress(phase, units, &mut last_figure)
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
                |stage, stages| {
                    let _ = tx.send(WorkerMsg::TrackStage { job, stage, stages });
                },
                go,
            )?;
            // Sin figura certificada no hay pista: el `Done` de la figura ya lo dijo todo.
            if let TrackOutcome { track: Some(track), .. } = outcome {
                for msg in track_messages(job, &track) {
                    let _ = tx.send(msg);
                }
                if let Some(disk) = &disk {
                    // Un disco lleno o sin permiso solo significa que la próxima vez se recalcula.
                    let _ = disk.store(hash, &track);
                }
            }
            Some(())
        }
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

/// Traduce un veredicto SIN figura a un aviso. `None` si no es un fallo: hay figura, o los pliegues
/// son curvos y la pista que llega los cierra hasta donde da el papel.
pub fn failure_of_verdict(verdict: &FigureVerdict) -> Option<FigureFailure> {
    match verdict {
        FigureVerdict::Figure(_) | FigureVerdict::Curved => None,
        FigureVerdict::NotFlat { culprits } => Some(pattern_failure(
            culprits,
            &explained_head("El patrón tiene un error: no se puede plegar plano.", culprits, None),
            "El motor no ha podido señalar dónde está el error (el patrón tiene cortes o una \
             estructura que no localiza).",
        )),
        FigureVerdict::Unsatisfiable { culprits, .. } => Some(pattern_failure(
            culprits,
            &explained_head(
                "El patrón tiene un error: las capas del papel se contradicen y no hay forma de \
                 apilarlas sin atravesar el papel.",
                culprits,
                Some((CulpritCause::UnsatisfiableFace, "las capas se contradicen en")),
            ),
            "El motor no ha podido señalar qué caras se contradicen.",
        )),
        FigureVerdict::Pinch { culprits } => Some(pattern_failure(
            culprits,
            &explained_head(
                "El patrón tiene un error: al apilar las capas el papel quedaría atravesado.",
                culprits,
                Some((CulpritCause::PinchFace, "al apilar las capas el papel se atraviesa en")),
            ),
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

/// Separa la frase llana del detalle técnico de un resumen (ver [`with_detail`]).
pub fn split_detail(summary: &str) -> (&str, Option<&str>) {
    match summary.split_once(DETAIL_MARK) {
        Some((plain, detail)) => (plain, Some(detail)),
        None => (summary, None),
    }
}

/// Lo que separa, dentro de un resumen, la frase llana del detalle técnico (que el panel enseña
/// al pasar el ratón y no como texto).
const DETAIL_MARK: &str = "\n[detalle técnico] ";

/// Une una frase llana y su detalle técnico en un resumen (ver [`split_detail`]).
fn with_detail(plain: &str, detail: &str) -> String {
    format!("{plain}{DETAIL_MARK}{detail}")
}

/// El cálculo murió (pánico, worker caído, protocolo viejo).
///
/// Si el worker NO PUDO ARRANCAR ([`crate::worker_slot::is_unavailable`]) se dice en llano; el
/// error del navegador va aparte, como detalle. A diferencia del «Construir 3D», la figura no
/// tiene camino alternativo en la página: se queda la aproximación.
pub fn failure_of_crash(message: &str) -> FigureFailure {
    if crate::worker_slot::is_unavailable(message) {
        return FigureFailure {
            blame: Blame::Engine,
            summary: with_detail(
                &format!(
                    "{APPROXIMATE_HEAD} Esto no es un error de tu dibujo: el cálculo del plegado \
                     completo no pudo arrancar en este navegador, así que se queda la \
                     aproximación. Recarga la página; si sigue igual, el resto de la \
                     aplicación funciona con normalidad."
                ),
                message,
            ),
            items: Vec::new(),
        };
    }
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
        summary: "El patrón tiene un error: hay que corregir el dibujo para poder plegarlo.".into(),
        items,
    }
}

/// El encabezado del aviso. Sin fallos locales de vértice es `plain` tal cual. Con ellos, resume
/// POR TIPO lo que hay que corregir (los culpables ya vienen ordenados por gravedad) y, si
/// además hay un conflicto de capas (`layer` = su causa y su frase), lo nombra DESPUÉS: el
/// vértice se corrige primero y puede que con eso el conflicto desaparezca.
fn explained_head(
    plain: &str,
    culprits: &[Culprit],
    layer: Option<(CulpritCause, &str)>,
) -> String {
    let count = |cause: CulpritCause| culprits.iter().filter(|c| c.cause == cause).count();
    let vertices = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 vértice {one}")),
        n => Some(format!("{n} vértices {many}")),
    };
    let holonomy = match count(CulpritCause::Holonomy) {
        0 => None,
        1 => Some("1 sitio donde el plegado no cierra".to_string()),
        n => Some(format!("{n} sitios donde el plegado no cierra")),
    };
    let kinds = [
        (
            CulpritCause::OddDegree,
            "tiene un número impar de pliegues",
            "tienen un número impar de pliegues",
        ),
        (
            CulpritCause::Maekawa,
            "tiene mal la asignación monte/valle",
            "tienen mal la asignación monte/valle",
        ),
        (CulpritCause::Kawasaki, "tiene ángulos que no cierran", "tienen ángulos que no cierran"),
        (
            CulpritCause::LocalFlatFold,
            "no se puede aplanar por la forma de sus sectores",
            "no se pueden aplanar por la forma de sus sectores",
        ),
    ];
    // El borde se enumera tras los vértices (la lista de culpables ya viene en ese orden). Se
    // cuenta lo que se ENCONTRÓ en el borde; no se afirma que sea la causa del conflicto.
    let strips = match count(CulpritCause::BorderStrip) {
        0 => None,
        1 => Some("1 franja del borde con los dos pliegues iguales".to_string()),
        n => Some(format!("{n} franjas del borde con los dos pliegues iguales")),
    };
    let fans = match count(CulpritCause::BorderFan) {
        0 => None,
        1 => Some("1 punto del borde cuyos pliegues no se pueden aplanar".to_string()),
        n => Some(format!("{n} puntos del borde cuyos pliegues no se pueden aplanar")),
    };
    let local_count: usize = kinds.iter().map(|(cause, _, _)| count(*cause)).sum::<usize>()
        + count(CulpritCause::BorderStrip)
        + count(CulpritCause::BorderFan);
    let mut phrases: Vec<String> =
        kinds.iter().filter_map(|&(cause, one, many)| vertices(count(cause), one, many)).collect();
    phrases.extend(holonomy);
    phrases.extend(strips);
    phrases.extend(fans);
    if phrases.is_empty() {
        return plain.to_string();
    }
    let list = phrases.join(", ");
    let Some((layer_cause, clause)) = layer else {
        return format!("{plain} {list}.");
    };
    let hint = if local_count == 1 { "corrígelo primero" } else { "corrígelos primero" };
    let head = "El patrón tiene un error.";
    match count(layer_cause) {
        0 => format!("{head} {list} ({hint})."),
        1 => format!("{head} {list} ({hint}); además {clause} 1 cara."),
        n => format!("{head} {list} ({hint}); además {clause} {n} caras."),
    }
}

/// Un aviso por culpa del patrón: el resumen y, si el motor no localizó nada, la nota que lo
/// explica en vez de un aviso mudo.
fn pattern_failure(culprits: &[Culprit], summary: &str, unlocated_note: &str) -> FigureFailure {
    // Los puntos de una curva no hay que corregirlos.
    let items: Vec<FailureItem> = culprits.iter().filter(|c| !on_curve(c)).map(item_of).collect();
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

fn on_curve(c: &Culprit) -> bool {
    c.cause == CulpritCause::Curve
}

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
            "Este vértice no se puede aplanar: aunque sus montañas y valles estén equilibrados, \
             un sector pequeño entre dos mayores exige otra combinación."
        }
        CulpritCause::OddDegree => {
            "Este vértice tiene un número impar de pliegues: falta o sobra uno, o hay uno de más \
             que no es un pliegue."
        }
        CulpritCause::Maekawa => {
            "En este vértice las montañas y los valles no cuadran (deben diferir en 2): invierte \
             un pliegue."
        }
        CulpritCause::Kawasaki => {
            "Los ángulos alrededor de este vértice no cierran: ningún cambio de monte o valle lo \
             arregla, mueve, añade o quita un pliegue."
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
        CulpritCause::Curve => {
            "Punto de un pliegue curvo: aquí el papel se curva en vez de aplastarse."
        }
        // El borde no tiene la regla de Maekawa (no se cierra un ciclo alrededor): sus textos
        // dicen lo que el motor midió, no «deben diferir en 2».
        CulpritCause::BorderStrip => {
            "En este borde hay una franja demasiado estrecha con los dos pliegues iguales: es más \
             corta que las de al lado y el papel no puede doblarse así. Cambia uno de los dos \
             pliegues (monte por valle) o ensancha la franja."
        }
        CulpritCause::BorderFan => {
            "En este punto del borde los pliegues no se pueden aplanar por sí solos: con esos \
             ángulos y esas montañas y valles el papel no cierra. Prueba a cambiar uno de ellos."
        }
    };
    FailureItem { text: text.to_string(), detail: c.text.clone(), geom: c.geom.clone() }
}

/// Estado del cálculo de la figura (testeable sin visual).
#[derive(Debug, Clone)]
pub enum FigureState {
    Idle,
    Computing {
        job: u64,
        hash: u64,
        phase: Option<PhaseTag>,
        units: u64,
    },
    Ready {
        hash: u64,
        mesh: Arc<FigureMesh>,
    },
    /// Con pliegues curvos no hay figura plana: solo la pista.
    Curved {
        hash: u64,
    },
    Failed {
        hash: u64,
        failure: FigureFailure,
    },
}

impl FigureState {
    /// Huella del patrón al que se refiere el estado.
    pub fn hash(&self) -> Option<u64> {
        match self {
            FigureState::Idle => None,
            FigureState::Computing { hash, .. }
            | FigureState::Ready { hash, .. }
            | FigureState::Curved { hash }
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
    /// (1 al empezar, 0 al acabar) y `stage` la etapa en curso (`k` de `N`, en el orden de
    /// CÁLCULO: la 1 es la que acaba en la figura) si la pista es por etapas.
    Computing { job: u64, hash: u64, fold_t: f32, stage: Option<(u32, u32)> },
    /// Pista completa de t = 0 a t = 1, con su pose en el visor.
    Complete {
        hash: u64,
        track: Arc<FoldTrack>,
        pose: TrackPose,
        /// El aviso de los tramos que se muestran de forma APROXIMADA (`None` si todo el
        /// movimiento es físico), con sus pliegues para marcarlos en el patrón.
        approx: Option<Approximation>,
    },
    /// La pista rápida ya se recorre de t = 0 a t = 1, pero estira el papel por el camino: la
    /// física calcula la suya y la sustituirá. `fold_t` y `stage`, como en `Computing`.
    Refining {
        job: u64,
        hash: u64,
        track: Arc<FoldTrack>,
        pose: TrackPose,
        fold_t: f32,
        stage: Option<(u32, u32)>,
    },
    /// Una etapa no salió: la pista cubre solo del final de esa etapa a la figura (la barra
    /// recorre ese tramo y lo dice). `why` es el aviso de la etapa, con sus pliegues.
    Partial { hash: u64, track: Arc<FoldTrack>, pose: TrackPose, why: Approximation },
    /// No hay pista recorrible: la barra usa el plegado de siempre y se avisa.
    Approximate { hash: u64, why: Approximation },
}

impl TrackState {
    /// Huella del patrón al que se refiere (`None` sin pista).
    pub fn hash(&self) -> Option<u64> {
        match self {
            TrackState::Pending => None,
            TrackState::Computing { hash, .. }
            | TrackState::Refining { hash, .. }
            | TrackState::Complete { hash, .. }
            | TrackState::Partial { hash, .. }
            | TrackState::Approximate { hash, .. } => Some(*hash),
        }
    }
}

/// Lo que hay que decirle al usuario sobre el plegado del patrón actual.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice<'a> {
    /// Calculando; `progress` ∈ [0, 1) y, si la pista es por etapas, la etapa `k` de `N`.
    Computing { progress: f32, phase: Option<PhaseTag>, stage: Option<(u32, u32)> },
    /// El patrón tiene un error (culpa del dibujo): los avisos localizados.
    PatternError(&'a FigureFailure),
    /// El patrón es válido pero el plegado completo no está disponible (no es culpa del dibujo).
    Approximate { summary: &'a str, items: &'a [FailureItem] },
    /// Una etapa del plegado no se pudo animar; la barra recorre el resto. Sus pliegues se marcan
    /// en el patrón.
    StageFailed { summary: &'a str, items: &'a [FailureItem] },
    /// La pista llega al 100 % pero algunas etapas se muestran de forma APROXIMADA (el movimiento
    /// real no pudo calcularse; el estado final es exacto). Sus pliegues se marcan en el patrón.
    ApproxStages { summary: &'a str, items: &'a [FailureItem] },
    /// La barra ya recorre una pista rápida que estira el papel y la física prepara la suya.
    Refining { progress: f32, stage: Option<(u32, u32)> },
    /// Pliegues curvos: la barra llega hasta donde da el papel, que no es una figura plana.
    Curved { summary: &'a str },
    /// La pista rápida, que estira el papel por el camino, es la definitiva.
    ApproxMotion { summary: &'a str, unrefined: bool },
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
        FigureState::Ready { hash, .. } | FigureState::Curved { hash } if current(*hash) => {
            match track {
                TrackState::Complete { hash, track, approx, .. } if current(*hash) => {
                    approx.as_ref().map(|why| match track.metrics.quick {
                        _ if track.metrics.curved.is_some() => {
                            Notice::Curved { summary: &why.summary }
                        }
                        true => Notice::ApproxMotion {
                            summary: &why.summary,
                            unrefined: track.metrics.unrefined,
                        },
                        false => Notice::ApproxStages { summary: &why.summary, items: &why.items },
                    })
                }
                TrackState::Refining { hash, fold_t, stage, .. } if current(*hash) => {
                    let progress = (1.0 - fold_t).clamp(0.0, 0.99);
                    Some(Notice::Refining { progress, stage: *stage })
                }
                TrackState::Approximate { hash, why } if current(*hash) => {
                    Some(Notice::Approximate { summary: &why.summary, items: &why.items })
                }
                TrackState::Partial { hash, why, .. } if current(*hash) => {
                    Some(Notice::StageFailed { summary: &why.summary, items: &why.items })
                }
                _ => Some(Notice::Computing {
                    progress: computing_progress(state, track),
                    phase: None,
                    stage: stage_of(track),
                }),
            }
        }
        FigureState::Computing { phase, .. } => Some(Notice::Computing {
            progress: computing_progress(state, track),
            phase: *phase,
            stage: None,
        }),
        // Reposo o resultado de un patrón anterior: en cuanto el sistema lo vea, calcula.
        _ => Some(Notice::Computing { progress: 0.0, phase: None, stage: None }),
    }
}

/// La etapa en curso de una pista que se calcula por etapas.
fn stage_of(track: &TrackState) -> Option<(u32, u32)> {
    match track {
        TrackState::Computing { stage, .. } => *stage,
        _ => None,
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
    matches!(state, FigureState::Computing { .. })
        || matches!(track, TrackState::Computing { .. } | TrackState::Refining { .. })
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

/// Qué modos de capas admite la vista: solo con la pista al mando Y la barra al 100 % (ahí la
/// malla es la figura certificada y el conteo de capas es válido).
///
/// `layers_pending`: el modo elegido espera datos de capas que se calculan en segundo plano
/// (`layers_job`); mientras tanto el papel se ve en modo básico.
pub fn layer_support(drives: bool, bar: f64, layers_pending: bool) -> LayerSupport {
    if !drives {
        LayerSupport::NeedsCompleteFold
    } else if layers_pending {
        LayerSupport::Calculating
    } else if crate::track_view::at_end(bar) {
        LayerSupport::Available
    } else {
        LayerSupport::NeedsBarAtEnd
    }
}

/// Lo último calculado COMPLETO (figura y pista) y la huella de su patrón (deshacer = instantáneo).
#[derive(Clone)]
struct Cached {
    hash: u64,
    /// `None` si los pliegues son curvos.
    mesh: Option<Arc<FigureMesh>>,
    track: TrackState,
}

/// Dónde se guarda la pista calculada (recurso de la APP, no de la sesión: cambiar de proyecto no
/// lo toca). Sin caché de disco (por defecto, los tests y la web) la pista solo se recuerda en
/// memoria mientras dura la sesión.
#[derive(Resource, Clone, Default)]
pub struct TrackDiskRes {
    #[cfg(not(target_arch = "wasm32"))]
    pub cache: Option<crate::track_disk_cache::TrackDiskCache>,
}

impl TrackDiskRes {
    /// La caché real de escritorio: junto a los datos de la aplicación, con el límite por
    /// defecto. Sin carpeta de datos del sistema, no hay caché.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_system() -> TrackDiskRes {
        use crate::track_disk_cache::{default_dir, TrackDiskCache, DEFAULT_LIMIT_BYTES};
        let cache = default_dir(dirs::data_dir().as_deref())
            .map(|dir| TrackDiskCache::new(dir, DEFAULT_LIMIT_BYTES));
        TrackDiskRes { cache }
    }
}

/// Recurso de SESIÓN con el estado de la figura, el de su pista y el canal con el cálculo.
#[derive(Resource)]
pub struct FinalFigureRes {
    pub state: FigureState,
    /// La pista de plegado que recorre la barra.
    pub track: TrackState,
    /// Qué modos de capas admite la vista ahora (lo fija `sync_track_view`).
    pub layers: LayerSupport,
    /// Huella del patrón en el último fotograma (la fija `drive_final_figure`).
    pub current_hash: Option<u64>,
    /// ¿El visor pinta la figura certificada (modo de capas) en lugar del papel? (lo fija
    /// `sync_track_view`; lo lee quien tiene que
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
    /// Casilla «Resaltar los cruces»: ¿se pinta en rojo el papel que se atraviesa en el fotograma
    /// que se ve? Por defecto NO (marca de diagnóstico; el aviso del panel es textual). Solo
    /// cambia lo que se ve, no el cálculo.
    pub mark_penetration: bool,
    /// Huella del patrón cuyo cálculo CANCELÓ el usuario (para no relanzarlo solo y ofrecer
    /// «Calcular de nuevo»).
    pub cancelled_hash: Option<u64>,
    /// El patrón para el que se pidió «Afinar el movimiento»: la pista guardada sin afinar no vale.
    refine: Option<u64>,
    /// Cuántas pistas han llegado. La física puede SUSTITUIR a la rápida sin que cambie el patrón:
    /// quien guarde algo derivado de la pista mira esto además de la huella.
    pub revision: u64,
    /// Lo último calculado completo.
    cache: Option<Cached>,
    /// El patrón que se pidió (para resolver a geometría los pliegues que no abren).
    request_cp: Option<Arc<CreasePattern>>,
    assembler: TrackAssembler,
    next_job: u64,
    sender: Sender<WorkerMsg>,
    receiver: Mutex<Receiver<WorkerMsg>>,
    handle: Option<backend::Handle>,
    /// El turno de cálculo del documento (escritorio): nunca dos cálculos vivos a la vez.
    #[cfg(not(target_arch = "wasm32"))]
    turn: backend::Turn,
}

impl Default for FinalFigureRes {
    fn default() -> Self {
        let (sender, receiver) = channel();
        FinalFigureRes {
            state: FigureState::Idle,
            track: TrackState::Pending,
            current_hash: None,
            displayed: false,
            layers: LayerSupport::default(),
            focus_on_enter: None,
            bar: 0.0,
            adopted: None,
            drives: false,
            penetrating: 0,
            mark_penetration: false,
            cancelled_hash: None,
            refine: None,
            revision: 0,
            cache: None,
            request_cp: None,
            assembler: TrackAssembler::new(),
            next_job: 0,
            sender,
            receiver: Mutex::new(receiver),
            handle: None,
            #[cfg(not(target_arch = "wasm32"))]
            turn: backend::Turn::default(),
        }
    }
}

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
            (_, TrackState::Computing { job, .. } | TrackState::Refining { job, .. }) => Some(*job),
            _ => None,
        }
    }

    /// La figura certificada (con la pose que la lleva al visor) que pintan los modos de capas:
    /// solo con soporte disponible y la figura vigente del patrón de ahora.
    pub fn layers_figure(&self) -> Option<(&Arc<FigureMesh>, &TrackPose)> {
        let (_, pose) = self.complete_track()?;
        match &self.state {
            FigureState::Ready { hash, mesh }
                if self.layers == LayerSupport::Available && Some(*hash) == self.current_hash =>
            {
                Some((mesh, pose))
            }
            _ => None,
        }
    }

    /// La pista completa del patrón de ahora, con su pose, si la hay.
    pub fn complete_track(&self) -> Option<(&Arc<FoldTrack>, &TrackPose)> {
        match (&self.track, self.current_hash) {
            (
                TrackState::Complete { hash, track, pose, .. }
                | TrackState::Refining { hash, track, pose, .. },
                Some(now),
            ) if *hash == now => Some((track, pose)),
            _ => None,
        }
    }

    /// La pista que la barra puede recorrer del patrón de ahora: la completa o, si una etapa no
    /// salió, la parcial.
    pub fn playable_track(&self) -> Option<(&Arc<FoldTrack>, &TrackPose)> {
        match (&self.track, self.current_hash) {
            (TrackState::Partial { hash, track, pose, .. }, Some(now)) if *hash == now => {
                Some((track, pose))
            }
            _ => self.complete_track(),
        }
    }

    /// La pista de la que salen las capas del papel: la completa o una parcial POR ETAPAS (con
    /// hitos: cada uno da un escalón de la cuenta de capas). Una parcial de una sola etapa no
    /// tiene escalones.
    pub fn layered_track(&self) -> Option<(&Arc<FoldTrack>, &TrackPose)> {
        let (track, pose) = self.playable_track()?;
        // Un plegado curvo no acaba en capas apoyadas: no hay nada que contar.
        let stacked = track.status == TrackStatus::Complete
            || !crate::layer_steps::step_frames(track).is_empty();
        (stacked && track.metrics.curved.is_none()).then_some((track, pose))
    }

    /// ¿La pista que recorre la barra es solo un tramo (una etapa no salió)?
    pub fn is_partial(&self) -> bool {
        matches!(
            (&self.track, self.current_hash),
            (TrackState::Partial { hash, .. }, Some(now)) if *hash == now
        )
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

    /// «Cancelar» del panel: corta el cálculo y NO lo relanza solo mientras el patrón no cambie.
    /// La barra queda con el plegado de siempre y el panel ofrece «Calcular de nuevo».
    pub fn cancel_by_user(&mut self) {
        let Some(hash) = self.state.hash().or_else(|| self.track.hash()) else { return };
        if !self.is_busy() {
            return;
        }
        if let Some(handle) = self.handle.take() {
            backend::cancel(handle);
        }
        self.assembler = TrackAssembler::new();
        self.cancelled_hash = Some(hash);
        // La pista rápida ya se recorre: solo se renuncia a afinarla.
        if let TrackState::Refining { track, .. } = &self.track {
            self.track = unrefined_track(hash, track);
            self.remember(hash);
            return;
        }
        let why = format!(
            "{APPROXIMATE_HEAD} Cancelaste el cálculo del plegado completo; la barra usa el \
             plegado de siempre."
        );
        match &self.state {
            // La figura ya está: solo se pierde la pista.
            FigureState::Ready { .. } | FigureState::Curved { .. } => {
                self.track = TrackState::Approximate {
                    hash,
                    why: Approximation { summary: why, items: Vec::new() },
                };
            }
            _ => {
                self.state = FigureState::Failed {
                    hash,
                    failure: FigureFailure {
                        blame: Blame::Engine,
                        summary: why,
                        items: Vec::new(),
                    },
                };
                self.track = TrackState::Pending;
            }
        }
    }

    /// «Calcular de nuevo» o «Afinar el movimiento»: olvida lo cancelado y lo recordado, y deja
    /// que el sistema vuelva a pedir el cálculo.
    pub fn restart(&mut self) {
        self.cancel();
        self.refine = self.track.hash();
        self.cache = None;
        self.cancelled_hash = None;
        self.state = FigureState::Idle;
        self.track = TrackState::Pending;
    }

    /// Pide la figura y la pista de `cp` (sin caché de disco; los tests). Ver [`Self::request_with`].
    pub fn request(&mut self, hash: u64, cp: CreasePattern) {
        self.request_with(hash, cp, &TrackDiskRes::default());
    }

    /// Pide la figura y la pista de `cp`, que sale del patrón de huella `hash`. El estado pasa a
    /// «calculando» EN EL MISMO FOTOGRAMA. Si ya hay un cálculo en vuelo, se cancela. Con caché de
    /// disco (solo escritorio) la pista de un patrón ya calculado no se recalcula.
    pub fn request_with(&mut self, hash: u64, cp: CreasePattern, disk: &TrackDiskRes) {
        self.cancel();
        self.next_job += 1;
        let job = self.next_job;
        self.state = FigureState::Computing { job, hash, phase: None, units: 0 };
        self.track = TrackState::Pending;
        self.cancelled_hash = None;
        self.assembler = TrackAssembler::new();
        self.request_cp = Some(Arc::new(cp.clone()));
        let figure = FigureRequest { protocol: PROTOCOL, job, cp, work_cap: None, thickness: None };
        let req =
            TrackRequest { figure, track: FoldTrackParams { quick: true, ..Default::default() } };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let refine = self.refine.take() == Some(hash);
            self.launch(job, backend::track_work(req, disk.cache.clone(), hash, refine));
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.handle = Some(backend::start(req, self.sender.clone()));
            let _ = (disk, hash);
        }
    }

    /// Lanza `work` en el pool como EL cálculo en vuelo de este documento (escritorio): el que
    /// hubiera se cancela antes, y el nuevo no empieza a calcular hasta que aquel suelta el turno
    /// (ver `backend::Turn`).
    #[cfg(not(target_arch = "wasm32"))]
    fn launch<F>(&mut self, job: u64, work: F)
    where
        F: FnOnce(&Sender<WorkerMsg>, &Arc<std::sync::atomic::AtomicBool>) -> Option<()>
            + Send
            + 'static,
    {
        if let Some(handle) = self.handle.take() {
            backend::cancel(handle);
        }
        self.handle =
            Some(backend::start_task(job, self.sender.clone(), Arc::clone(&self.turn), work));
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
                self.state = match &c.mesh {
                    Some(mesh) => FigureState::Ready { hash, mesh: Arc::clone(mesh) },
                    None => FigureState::Curved { hash },
                };
                self.track = c.track.clone();
                true
            }
            _ => false,
        }
    }

    /// Guarda en la caché el resultado completo del patrón `hash`.
    fn remember(&mut self, hash: u64) {
        let mesh = match &self.state {
            FigureState::Ready { mesh, .. } => Some(Arc::clone(mesh)),
            FigureState::Curved { .. } => None,
            _ => return,
        };
        self.cache = Some(Cached { hash, mesh, track: self.track.clone() });
    }

    /// La pista terminó (`None` = llegó rota): pasa a completa o a aproximada y se cachea.
    fn finish_track(&mut self, hash: u64, track: Option<FoldTrack>) {
        self.handle = None;
        self.assembler = TrackAssembler::new();
        let cp = self.request_cp.clone();
        self.track = finished_track(hash, track, cp.as_deref());
        self.revision += 1;
        self.remember(hash);
    }

    /// Llegó la pista rápida y la física sigue: la barra ya la recorre.
    fn preview_track(&mut self, job: u64, track: Option<FoldTrack>) {
        let TrackState::Computing { hash, .. } = self.track else { return };
        let Some(track) = track else { return };
        if let Some(pose) = TrackPose::of(&track) {
            let track = Arc::new(track);
            self.track = TrackState::Refining { job, hash, track, pose, fold_t: 1.0, stage: None };
            self.revision += 1;
        }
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
                WorkerMsg::TrackProgress { job, fold_t: now, .. } if job == current => {
                    if let TrackState::Computing { fold_t, .. }
                    | TrackState::Refining { fold_t, .. } = &mut self.track
                    {
                        *fold_t = now;
                    }
                }
                WorkerMsg::TrackStage { job, stage: now, stages } if job == current => {
                    if let TrackState::Computing { stage, .. }
                    | TrackState::Refining { stage, .. } = &mut self.track
                    {
                        *stage = Some((now, stages));
                    }
                }
                WorkerMsg::TrackPreview { job, .. } if job == current => {
                    let track = self.assembler.push(&event);
                    self.preview_track(job, track);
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
                    // Con la pista rápida en la barra, la caída solo deja el movimiento sin afinar.
                    if let TrackState::Refining { hash, track, .. } = &self.track {
                        self.track = unrefined_track(*hash, track);
                        continue;
                    }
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
                self.state = match report.verdict {
                    FigureVerdict::Figure(mesh) => {
                        FigureState::Ready { hash, mesh: Arc::new(*mesh) }
                    }
                    _ => FigureState::Curved { hash },
                };
                // La pista llega a continuación por el mismo canal.
                self.track = TrackState::Computing { job, hash, fold_t: 1.0, stage: None };
            }
        }
    }
}

/// La pista rápida que se queda sin afinar (se canceló o la física cayó).
fn unrefined_track(hash: u64, quick: &FoldTrack) -> TrackState {
    let mut track = quick.clone();
    track.metrics.unrefined = true;
    finished_track(hash, Some(track), None)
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
            // los tramos aproximados (si los hay) se avisan y sus pliegues se marcan
            let approx = approx_summary(&track.metrics).map(|summary| Approximation {
                summary,
                items: cp.map(|cp| approx_items(cp, &track.metrics)).unwrap_or_default(),
            });
            return TrackState::Complete { hash, track: Arc::new(track), pose, approx };
        }
    }
    // Una etapa por etapas que no salió: se dice cuál y se marcan sus pliegues. Si queda un tramo
    // (las etapas más plegadas, hasta la figura) la barra lo recorre; si no, la barra de siempre.
    if let Some(failure) = track.metrics.failure.clone() {
        let playable =
            matches!(track.status, TrackStatus::Partial { .. }) && track.frame_count() > 0;
        let why = Approximation {
            summary: failure_summary(&failure, playable),
            items: cp.map(|cp| failure_items(cp, &failure)).unwrap_or_default(),
        };
        return if playable {
            // Sin fotograma plano no hay movimiento rígido al papel: la pista ya viene en el
            // convenio de la figura.
            TrackState::Partial { hash, track: Arc::new(track), pose: TrackPose::identity(), why }
        } else {
            TrackState::Approximate { hash, why }
        };
    }
    let why = match cp {
        Some(cp) => approximation_of(&track.status, cp),
        None => Approximation { summary: APPROXIMATE_HEAD.to_string(), items: Vec::new() },
    };
    TrackState::Approximate { hash, why }
}

/// El fallo de un patrón al que le faltan los montes y valles: culpa del dibujo, sin sitios que
/// marcar (no hay asignación que juzgar) y con la salida en el texto.
fn failure_needs_assignment() -> FigureFailure {
    FigureFailure {
        blame: Blame::Pattern,
        summary: crate::final_figure_ui::NEEDS_ASSIGNMENT.to_string(),
        items: Vec::new(),
    }
}

/// Sistema: decide si hay que calcular y lo lanza. Solo en la vista 3D se EMPIEZA un cálculo; en
/// el 2D solo se cancela uno cuyo patrón ya cambió. Lee el documento sin marcarlo.
pub fn drive_final_figure(
    mode: Res<EditorModeRes>,
    stage: Option<Res<crate::editor_ui::EditorStageRes>>,
    document: Res<EditorDocumentRes>,
    disk: Res<TrackDiskRes>,
    mut mv: ResMut<MvAssignRes>,
    built: Res<crate::build_task::Built3dRes>,
    mut figure: ResMut<FinalFigureRes>,
) {
    // El criterio de «sin montes y valles» cachea su veredicto en `mv`, pero un fotograma que no
    // lo cambia no debe marcar el recurso (lo miran otros sistemas).
    // `mode` se deriva de la fase en `PreUpdate`: en el fotograma en que algo devuelve al editor
    // (p. ej. cancelar el «Simular en 3D») aún dice 3D. Si la fase YA es de edición, no se empieza
    // nada: el cálculo lanzado seguiría en el 2D sin que nadie lo pidiera.
    let in_editor_2d = mode.0 || stage.is_some_and(|s| s.0.current().is_editor());
    drive_once(
        &document.0,
        in_editor_2d,
        &mut figure,
        &disk,
        mv.bypass_change_detection(),
        built.shows_document(),
    );
}

/// El paso testeable de [`drive_final_figure`].
pub fn drive_once(
    document: &EditorDocument,
    in_editor_2d: bool,
    figure: &mut FinalFigureRes,
    disk: &TrackDiskRes,
    mv: &mut MvAssignRes,
    shows_document: bool,
) {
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
            // Lo que se ve es un modelo ajeno (preset, candidato, IA): calcular la figura del
            // patrón del editor sería describir otra cosa. Se espera a que se construya el suyo.
            if !shows_document {
                return;
            }
            if figure.reuse_cached(hash) {
                return;
            }
            // Sin montes y valles no hay figura que calcular (minutos de trabajo para acabar en
            // «error de asignación»): se dice la causa AL INSTANTE, sin lanzar nada.
            if mv.doc_looks_unassigned(document) {
                figure.fail_now(hash, failure_needs_assignment());
                return;
            }
            match document.to_crease_pattern() {
                Ok(cp) => figure.request_with(hash, cp, disk),
                Err(err) => figure.fail_now(hash, failure_of_planar(&err)),
            }
        }
    }
}

/// Sistema: recoge lo que el cálculo publicó.
pub fn poll_final_figure(mut figure: ResMut<FinalFigureRes>) {
    figure.poll();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::{AsyncComputeTaskPool, TaskPool};
    use editor_core::generators;
    use figure_protocol::{fingerprint, FigureReport};
    use std::time::{Duration, Instant};

    const WB3_GOLDEN: u64 = 0x17601f13e136bcbc;
    const MIURA_GOLDEN: u64 = 0xc5f2604fa7ec2d52;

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

    /// GARANTIZA que un patrón cuyo único «fallo» son sus pliegues curvos no se anuncia como error
    /// del dibujo; si además hay uno de verdad, sí, y solo se señala ese.
    #[test]
    fn curved_creases_alone_are_not_an_error_of_the_drawing() {
        let culprit =
            |cause, x| Culprit { cause, text: String::new(), geom: CulpritGeom::Point([x, 0.0]) };
        let curves = vec![culprit(CulpritCause::Curve, 0.0), culprit(CulpritCause::Curve, 1.0)];
        assert!(failure_of_verdict(&FigureVerdict::Curved).is_none());
        let mut mixed = vec![culprit(CulpritCause::Maekawa, 2.0)];
        mixed.extend(curves);
        let f = failure_of_verdict(&FigureVerdict::NotFlat { culprits: mixed }).unwrap();
        assert_eq!((f.blame, f.items.len()), (Blame::Pattern, 1));
        assert!(f.summary.contains("1 sitio(s)"), "{}", f.summary);
    }

    /// GARANTIZA que un patrón de pliegues curvos da una pista que la barra recorre, sin figura
    /// plana ni capas, con su aviso y no como fallo; que se recuerda al deshacer; y que el valle
    /// curvo cierra hacia el mismo lado que uno recto.
    #[test]
    fn a_curved_pattern_folds_as_far_as_the_paper_lets_it() {
        use engine::planar::SegmentAssignment::Valley;
        pool();
        let sheet = |height: f64| {
            let mut doc = EditorDocument::new(4.0, 8).unwrap();
            let at = |i: i32| {
                let x = f64::from(i) / 4.0;
                (x, 2.0 + height * (1.0 - (x / 2.0 - 1.0).powi(2)))
            };
            for i in 0..16 {
                doc.add_crease(at(i), at(i + 1), Valley).unwrap().unwrap();
            }
            cp_of(&doc)
        };
        let mut res = FinalFigureRes::default();
        res.current_hash = Some(5);
        res.request(5, sheet(0.5));
        settle(&mut res);
        assert!(matches!(res.state, FigureState::Curved { hash: 5 }), "{:?}", res.state);
        let Some(Notice::Curved { summary }) = notice(&res.state, &res.track, Some(5)) else {
            panic!("{:?}", notice(&res.state, &res.track, Some(5)))
        };
        assert!(summary.contains("sin estirar el papel"), "{summary}");
        assert!(res.layered_track().is_none() && res.layers_figure().is_none());
        // Cuánto quedan los dos bordes por encima del pliegue, a media barra.
        let rise = |points: &[bevy::prelude::Vec3], paper: &[[f64; 2]], crease: f64| {
            let y = |v: f64| {
                let near = |i: &usize| (paper[*i][0] - 2.0).hypot(paper[*i][1] - v);
                points[(0..paper.len()).min_by(|a, b| near(a).total_cmp(&near(b))).unwrap()].y
            };
            y(0.0) + y(4.0) - 2.0 * y(crease)
        };
        let (track, pose) = res.playable_track().unwrap();
        let shown = crate::track_view::frame_positions(track, pose, 0.5).unwrap();
        let paper: Vec<_> = track.paper.iter().map(|p| p.map(f64::from)).collect();
        let curved = rise(&shown, &paper, 2.5);
        let mut straight = EditorDocument::new(4.0, 8).unwrap();
        straight.add_crease((0.0, 2.0), (4.0, 2.0), Valley).unwrap().unwrap();
        straight.add_crease((2.0, 0.0), (2.0, 2.0), Valley).unwrap().unwrap();
        straight.add_crease((2.0, 2.0), (2.0, 4.0), Valley).unwrap().unwrap();
        let mut straight = cp_of(&straight);
        for c in &mut straight.creases {
            let (a, b) = (straight.vertices[c.v0].position, straight.vertices[c.v1].position);
            if c.assignment.is_fold() && a.x == b.x {
                c.assignment = engine::cp::CreaseAssignment::Flat;
                c.target_fold_angle = 0.0;
            }
        }
        let paper: Vec<_> =
            straight.vertices.iter().map(|v| [v.position.x, v.position.y]).collect();
        let mut model = crate::fold_model::FoldModel::from_cp(straight).unwrap();
        model.set_fraction(0.5);
        let rigid = rise(&model.current_positions(), &paper, 2.0);
        assert!(curved.abs() > 0.3 && rigid.abs() > 0.3, "{curved} {rigid}");
        assert_eq!(curved.signum(), rigid.signum(), "{curved} {rigid}");

        res.state = FigureState::Idle;
        res.track = TrackState::Pending;
        assert!(res.reuse_cached(5));
        assert!(matches!(res.state, FigureState::Curved { hash: 5 }));
        assert!(res.playable_track().is_some());
    }

    /// GARANTIZA (S1): si el worker NO PUEDE ARRANCAR, el aviso dice en llano que el cálculo
    /// aparte no arrancó en este navegador (y que la figura se queda aproximada: esta ranura no
    /// tiene camino alternativo en la página) y el error técnico del navegador va APARTE, como
    /// detalle para el hover.
    #[test]
    fn an_unavailable_worker_is_explained_plainly_with_the_detail_apart() {
        let tecnico = "Failed to execute 'importScripts' on 'WorkerGlobalScope': NetworkError";
        let message = match crate::worker_slot::unavailable(Some(1), tecnico) {
            WorkerMsg::Crashed { message, .. } => message,
            other => panic!("{other:?}"),
        };
        let f = failure_of_crash(&message);
        let (llano, detalle) = split_detail(&f.summary);
        assert_eq!(f.blame, Blame::Engine);
        assert!(llano.contains(APPROXIMATE_HEAD), "{llano}");
        assert!(llano.contains("no es un error de tu dibujo"), "{llano}");
        assert!(llano.contains("no pudo arrancar"), "{llano}");
        for jerga in ["importScripts", "WorkerGlobalScope", "worker", "Worker"] {
            assert!(!llano.contains(jerga), "jerga en la frase llana: {llano}");
        }
        assert!(detalle.is_some_and(|d| d.contains("importScripts")), "{detalle:?}");
        // Un fallo cualquiera de otro tipo no cambia.
        let otro = failure_of_crash("boom");
        assert_eq!(split_detail(&otro.summary).1, None);
        assert!(otro.summary.contains("el cálculo se interrumpió (boom)"));
    }

    /// GARANTIZA: un error de planarizado culpa al dibujo y se localiza si trae coordenadas.
    #[test]
    fn a_planar_error_blames_the_drawing_and_keeps_its_location() {
        let located = failure_of_planar(&PlanarError::DanglingCrease { x: 0.25, y: 0.5 });
        assert_eq!(located.blame, Blame::Pattern);
        assert_eq!(located.items[0].focus_point(), Some((0.25, 0.5)));
        // El sitio se señala; no se dicta con coordenadas.
        assert!(!located.items[0].text.contains(|c: char| c.is_ascii_digit()));
        let unlocated = failure_of_planar(&PlanarError::Disconnected);
        assert_eq!(unlocated.blame, Blame::Pattern);
        assert_eq!(unlocated.unlocated(), 1);
    }

    fn culprits_of(cause: CulpritCause, n: usize) -> Vec<Culprit> {
        (0..n)
            .map(|i| Culprit {
                cause,
                text: format!("culpable {i}"),
                geom: CulpritGeom::Point([i as f64, 0.0]),
            })
            .collect()
    }

    /// GARANTIZA: con un fallo local y un conflicto de capas, el panel dice en claro que el
    /// vértice se corrige primero y que ADEMÁS las capas se contradicen; y la lista conserva el
    /// orden recibido (el vértice, delante de las caras).
    #[test]
    fn the_panel_says_to_fix_the_vertex_first_and_then_the_layer_conflict() {
        let mut culprits = culprits_of(CulpritCause::Maekawa, 1);
        culprits.extend(culprits_of(CulpritCause::UnsatisfiableFace, 3));
        let verdict = FigureVerdict::Unsatisfiable { culprits, constraint: "c".into() };
        let failure = failure_of_verdict(&verdict).unwrap();
        assert!(
            failure.summary.contains(
                "1 vértice tiene mal la asignación monte/valle (corrígelo primero); además las \
                 capas se contradicen en 3 caras"
            ),
            "{}",
            failure.summary
        );
        assert!(
            failure.summary.contains("Marcado en el patrón: 4 sitio(s)"),
            "{}",
            failure.summary
        );
        assert!(failure.items[0].text.contains("montañas y los valles"), "{:?}", failure.items[0]);
        assert!(failure.items[1].text.contains("conflicto de capas"), "{:?}", failure.items[1]);
    }

    /// GARANTIZA: sin fallos locales el aviso de capas queda como era (no se inventa un orden).
    #[test]
    fn a_pure_layer_conflict_keeps_its_plain_summary() {
        let verdict = FigureVerdict::Unsatisfiable {
            culprits: culprits_of(CulpritCause::UnsatisfiableFace, 3),
            constraint: "c".into(),
        };
        let failure = failure_of_verdict(&verdict).unwrap();
        assert!(!failure.summary.contains("corrígelo"), "{}", failure.summary);
        assert!(failure.summary.contains("las capas del papel se contradicen"));
    }

    /// GARANTIZA: un patrón muy roto se resume POR TIPO antes de la lista.
    #[test]
    fn a_very_broken_pattern_is_summarised_by_kind() {
        let mut culprits = culprits_of(CulpritCause::OddDegree, 10);
        culprits.extend(culprits_of(CulpritCause::Maekawa, 229));
        culprits.extend(culprits_of(CulpritCause::Kawasaki, 139));
        culprits.extend(culprits_of(CulpritCause::Holonomy, 1));
        let failure = failure_of_verdict(&FigureVerdict::NotFlat { culprits }).unwrap();
        let s = &failure.summary;
        assert!(s.contains("10 vértices tienen un número impar de pliegues"), "{s}");
        assert!(s.contains("229 vértices tienen mal la asignación monte/valle"), "{s}");
        assert!(s.contains("139 vértices tienen ángulos que no cierran"), "{s}");
        assert!(s.contains("1 sitio donde el plegado no cierra"), "{s}");
        assert!(s.contains("Marcado en el patrón: 379 sitio(s)"), "{s}");
    }

    fn border(cause: CulpritCause, geom: CulpritGeom) -> Culprit {
        Culprit { cause, text: "detalle del motor".into(), geom }
    }

    /// GARANTIZA (3.8): los defectos del borde hablan del BORDE, en llano y con el remedio, sin
    /// reutilizar el «deben diferir en 2» de Maekawa (que en el borde no aplica) ni dar el
    /// texto provisional de la 3.4.
    #[test]
    fn the_border_defects_have_their_own_plain_texts() {
        let strip = item_of(&border(
            CulpritCause::BorderStrip,
            CulpritGeom::Segment([[0.0, 1.0], [0.0, 2.0]]),
        ));
        assert!(
            strip.text.contains("En este borde hay una franja demasiado estrecha"),
            "{}",
            strip.text
        );
        assert!(strip.text.contains("los dos pliegues iguales"), "{}", strip.text);
        assert!(strip.text.contains("Cambia uno"), "dice qué hacer: {}", strip.text);
        let fan = item_of(&border(CulpritCause::BorderFan, CulpritGeom::Point([0.0, 1.0])));
        assert!(fan.text.contains("En este punto del borde"), "{}", fan.text);
        assert!(fan.text.contains("no se pueden aplanar"), "{}", fan.text);
        for t in [&strip.text, &fan.text] {
            assert!(!t.contains("Defecto"), "texto provisional: {t}");
            assert!(!t.contains("diferir"), "no es Maekawa: {t}");
        }
        assert_ne!(strip.text, fan.text);
        assert_eq!(strip.detail, "detalle del motor", "el detalle técnico va aparte");
    }

    /// GARANTIZA (3.8): el encabezado cuenta las franjas y los abanicos del borde por separado, tras
    /// los vértices y delante de las caras, SIN darlos como única causa del conflicto.
    #[test]
    fn the_head_counts_border_strips_and_fans() {
        let mut culprits = culprits_of(CulpritCause::Maekawa, 1);
        culprits.extend(culprits_of(CulpritCause::BorderStrip, 2));
        culprits.extend(culprits_of(CulpritCause::BorderFan, 1));
        culprits.extend(culprits_of(CulpritCause::UnsatisfiableFace, 3));
        let verdict = FigureVerdict::Unsatisfiable { culprits, constraint: "c".into() };
        let s = failure_of_verdict(&verdict).unwrap().summary;
        assert!(s.contains("2 franjas del borde con los dos pliegues iguales"), "{s}");
        assert!(s.contains("1 punto del borde cuyos pliegues no se pueden aplanar"), "{s}");
        assert!(s.contains("1 vértice tiene mal la asignación monte/valle"), "{s}");
        assert!(s.contains("además las capas se contradicen en 3 caras"), "{s}");
        // Honestidad: se enumera lo que se encontró; no se afirma que sea LA causa.
        assert!(!s.contains("la causa es"), "{s}");
        assert!(!s.contains("por culpa del borde"), "{s}");
    }

    /// GARANTIZA (3.8): solo franjas, en singular, y también sin conflicto de capas (NotFlat).
    #[test]
    fn a_single_border_strip_is_named_in_singular() {
        let verdict =
            FigureVerdict::NotFlat { culprits: culprits_of(CulpritCause::BorderStrip, 1) };
        let s = failure_of_verdict(&verdict).unwrap().summary;
        assert!(s.contains("1 franja del borde con los dos pliegues iguales"), "{s}");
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
    /// GARANTIZA: los modos de capas piden la pista al mando Y la barra al 100 %, y dicen cuál
    /// de las dos cosas falta.
    #[test]
    fn layer_support_needs_a_complete_fold_and_the_bar_at_the_end() {
        assert_eq!(layer_support(false, 1.0, false), LayerSupport::NeedsCompleteFold);
        assert_eq!(layer_support(true, 0.99, false), LayerSupport::NeedsBarAtEnd);
        assert_eq!(layer_support(true, 0.0, false), LayerSupport::NeedsBarAtEnd);
        assert_eq!(layer_support(true, 1.0, false), LayerSupport::Available);
    }

    /// GARANTIZA: si el modo de capas elegido espera datos que aún se calculan, el soporte es
    /// «calculando» (el papel se ve en modo básico) en CUALQUIER punto de la barra; sin plegado
    /// completo manda «necesita el plegado» (no hay nada que esperar).
    #[test]
    fn layer_support_says_calculating_while_the_layer_data_is_pending() {
        assert_eq!(layer_support(true, 0.0, true), LayerSupport::Calculating);
        assert_eq!(layer_support(true, 1.0, true), LayerSupport::Calculating);
        assert_eq!(layer_support(false, 1.0, true), LayerSupport::NeedsCompleteFold);
    }

    /// GARANTIZA: los modos de capas pintan la figura certificada solo con el soporte disponible
    /// y la figura vigente del patrón de ahora.
    #[test]
    fn the_layers_figure_exists_only_when_supported_and_current() {
        let mut res = FinalFigureRes::default();
        res.state = ready(7);
        res.track = TrackState::Complete {
            hash: 7,
            track: Arc::new(one_frame_track()),
            pose: TrackPose::of(&one_frame_track()).unwrap(),
            approx: None,
        };
        res.current_hash = Some(7);
        res.layers = LayerSupport::Available;
        assert!(res.layers_figure().is_some());
        res.layers = LayerSupport::NeedsBarAtEnd;
        assert!(res.layers_figure().is_none(), "barra a medias");
        res.layers = LayerSupport::Available;
        res.state = ready(6);
        assert!(res.layers_figure().is_none(), "figura de otro patron");
        res.state = FigureState::Idle;
        assert!(res.layers_figure().is_none(), "sin figura");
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
        let handle = backend::start_task(1, res.event_sender(), Default::default(), |_, _| {
            panic!("boom del test")
        });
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

    /// GARANTIZA: nunca hay dos cálculos de pista VIVOS a la vez en un documento. Un segundo
    /// «Simular en 3D» cancela el primero y ESPERA a que suelte la CPU: aunque el primero esté en
    /// un paso que no mira la cancelación (aquí, 150 ms), el segundo no empieza a calcular hasta
    /// que el primero acaba. Y lo que el primero publique tarde no entra (otro `job`).
    #[test]
    fn a_new_request_waits_for_the_cancelled_one_to_finish() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        pool();
        let mut res = FinalFigureRes::default();
        let alive = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(AtomicUsize::new(0));
        let work = |job: u64| {
            let (alive, most, started) = (alive.clone(), most.clone(), started.clone());
            move |tx: &Sender<WorkerMsg>, cancel: &Arc<AtomicBool>| {
                let now = alive.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                started.fetch_add(1, Ordering::SeqCst);
                while !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                // el último paso atómico, que no mira la cancelación
                std::thread::sleep(Duration::from_millis(150));
                // resultado TARDÍO de un cálculo ya cancelado
                let _ = tx.send(WorkerMsg::Done { job, report: wb3_report(job) });
                alive.fetch_sub(1, Ordering::SeqCst);
                None
            }
        };
        let wait = |what: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !what() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(what(), "no llegó a tiempo");
        };
        res.state = FigureState::Computing { job: 1, hash: 1, phase: None, units: 0 };
        res.launch(1, work(1));
        wait(&|| started.load(Ordering::SeqCst) == 1);
        res.state = FigureState::Computing { job: 2, hash: 2, phase: None, units: 0 };
        res.launch(2, work(2));
        wait(&|| started.load(Ordering::SeqCst) == 2);
        res.poll();
        assert!(
            matches!(res.state, FigureState::Computing { job: 2, .. }),
            "el Done tardío del 1 no pisa el 2: {:?}",
            res.state
        );
        res.cancel();
        wait(&|| alive.load(Ordering::SeqCst) == 0);
        assert_eq!(most.load(Ordering::SeqCst), 1, "dos cálculos vivos a la vez");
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
        drive_once(
            &doc,
            true,
            &mut res,
            &TrackDiskRes::default(),
            &mut MvAssignRes::default(),
            true,
        );
        assert!(matches!(res.state, FigureState::Idle), "en el 2D no se calcula");
        drive_once(
            &doc,
            false,
            &mut res,
            &TrackDiskRes::default(),
            &mut MvAssignRes::default(),
            true,
        );
        let first = match res.state {
            FigureState::Computing { job, .. } => job,
            ref other => panic!("{other:?}"),
        };
        drive_once(
            &doc,
            false,
            &mut res,
            &TrackDiskRes::default(),
            &mut MvAssignRes::default(),
            true,
        );
        assert!(matches!(res.state, FigureState::Computing { job, .. } if job == first));
        settle(&mut res);
        assert!(matches!(res.state, FigureState::Ready { .. }));
        drive_once(
            &doc,
            false,
            &mut res,
            &TrackDiskRes::default(),
            &mut MvAssignRes::default(),
            true,
        );
        assert!(matches!(res.state, FigureState::Ready { .. }), "mismo patron: sin recalcular");
        drive_once(
            &miura_doc(),
            false,
            &mut res,
            &TrackDiskRes::default(),
            &mut MvAssignRes::default(),
            true,
        );
        assert!(matches!(res.state, FigureState::Computing { job, .. } if job != first));
        // Editar en el 2D mientras calcula lo cancela.
        drive_once(
            &wb3_doc(),
            true,
            &mut res,
            &TrackDiskRes::default(),
            &mut MvAssignRes::default(),
            true,
        );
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
        world.insert_resource(TrackDiskRes::default());
        world.init_resource::<MvAssignRes>();
        world.init_resource::<crate::build_task::Built3dRes>();
        world.clear_trackers();
        world.run_system_once(drive_final_figure).unwrap();
        assert!(!world.resource_ref::<EditorDocumentRes>().is_changed());
        assert!(matches!(world.resource::<FinalFigureRes>().state, FigureState::Computing { .. }));
    }

    /// Un patrón de 10×10 todo en valle: no trae montes y valles de verdad.
    fn unassigned_doc() -> EditorDocument {
        use engine::planar::SegmentAssignment;
        let mut d = EditorDocument::new(10.0, 10).unwrap();
        for k in 1..10 {
            let k = f64::from(k);
            for j in 0..10 {
                let (j0, j1) = (f64::from(j), f64::from(j) + 1.0);
                d.add_crease((k, j0), (k, j1), SegmentAssignment::Valley).unwrap();
                d.add_crease((j0, k), (j1, k), SegmentAssignment::Valley).unwrap();
            }
        }
        d
    }

    /// GARANTIZA (decisión 1): en 3D, un patrón sin montes y valles falla AL INSTANTE con la
    /// causa («faltan los montes y valles») y sin lanzar ningún cálculo.
    #[test]
    fn drive_once_unassigned_fails_now() {
        pool();
        let mut res = FinalFigureRes::default();
        let (disk, mut mv) = (TrackDiskRes::default(), MvAssignRes::default());
        drive_once(&unassigned_doc(), false, &mut res, &disk, &mut mv, true);
        assert!(!res.is_busy(), "no hay calculo en vuelo");
        match &res.state {
            FigureState::Failed { failure, .. } => {
                assert_eq!(failure.blame, Blame::Pattern);
                assert_eq!(failure.summary, crate::final_figure_ui::NEEDS_ASSIGNMENT);
                assert!(failure.items.is_empty(), "sin sitios que marcar");
            }
            other => panic!("debia fallar al instante: {other:?}"),
        }
    }

    /// GARANTIZA (#6): con un modelo ajeno a la vista (preset, candidato) la vista 3D no empieza
    /// ningún cálculo del patrón del editor (describiría otra cosa).
    #[test]
    fn drive_once_does_not_start_when_a_foreign_model_is_shown() {
        pool();
        let mut res = FinalFigureRes::default();
        let doc = wb3_doc();
        let (disk, mut mv) = (TrackDiskRes::default(), MvAssignRes::default());
        drive_once(&doc, false, &mut res, &disk, &mut mv, false);
        assert!(matches!(res.state, FigureState::Idle), "{:?}", res.state);
        drive_once(&doc, false, &mut res, &disk, &mut mv, true);
        assert!(matches!(res.state, FigureState::Computing { .. }), "con el documento, si");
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
        let running = TrackState::Computing { job: 1, hash: 7, fold_t: 0.5, stage: None };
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
            approx: None,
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
        let t = |fold_t| TrackState::Computing { job: 1, hash: 7, fold_t, stage: None };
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

    /// Una pista PARCIAL de un fotograma, con un hito (por etapas) o sin ninguno (una etapa).
    fn partial_track(with_milestone: bool) -> FoldTrack {
        let mut track = FoldTrack {
            status: TrackStatus::Partial { reason: TrackLimit::BudgetExhausted { t_reached: 0.5 } },
            ..one_frame_track()
        };
        if with_milestone {
            track.metrics.milestones.push(engine::fold_track::TrackMilestone {
                index: 3,
                frame: 0,
                u: 0.0,
                t: 0.5,
                folded: 2,
                op: None,
                creases: vec![],
                faces: vec![],
            });
        }
        track
    }

    fn partial_res(track: FoldTrack) -> FinalFigureRes {
        let mut res = FinalFigureRes::default();
        res.track = TrackState::Partial {
            hash: 7,
            track: Arc::new(track),
            pose: TrackPose::identity(),
            why: Approximation { summary: "s".into(), items: vec![] },
        };
        res.current_hash = Some(7);
        res
    }

    /// GARANTIZA: una pista parcial POR ETAPAS (con hitos) admite los modos de capas: sus hitos
    /// dan escalones aunque no llegue al papel plano.
    #[test]
    fn layer_support_admite_la_parcial_por_etapas() {
        let res = partial_res(partial_track(true));
        assert!(res.complete_track().is_none());
        assert!(res.layered_track().is_some());
        assert_eq!(
            layer_support(res.layered_track().is_some(), 1.0, false),
            LayerSupport::Available
        );
    }

    /// GARANTIZA: una parcial de UNA etapa (sin hitos) no tiene escalones: sigue sin capas.
    #[test]
    fn layer_support_rechaza_la_parcial_de_una_etapa() {
        let res = partial_res(partial_track(false));
        assert!(res.layered_track().is_none());
        assert_eq!(
            layer_support(res.layered_track().is_some(), 1.0, false),
            LayerSupport::NeedsCompleteFold
        );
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

    fn quick_track(strain: f64) -> FoldTrack {
        let mut track = one_frame_track();
        track.metrics.quick = true;
        track.metrics.strain_motion_p99_max = strain;
        track
    }

    /// Un recurso con la pista rápida ya en la barra y la física en marcha.
    fn refining(strain: f64) -> FinalFigureRes {
        let mut res = computing_res(3, 9);
        res.current_hash = Some(9);
        let tx = res.event_sender();
        tx.send(WorkerMsg::Done { job: 3, report: wb3_report(3) }).unwrap();
        for msg in figure_protocol::preview_messages(3, &quick_track(strain)) {
            tx.send(msg).unwrap();
        }
        res.poll();
        res
    }

    /// GARANTIZA: la pista rápida se puede recorrer mientras la física sigue, se avisa del avance,
    /// y la definitiva la sustituye (otra revisión, para que nadie use lo derivado de la primera).
    #[test]
    fn the_quick_track_plays_while_the_physical_one_is_computed() {
        let mut res = refining(0.1);
        assert!(res.playable_track().is_some() && res.is_busy());
        let first = res.revision;
        let tx = res.event_sender();
        tx.send(WorkerMsg::TrackStage { job: 3, stage: 2, stages: 5 }).unwrap();
        let phase = engine::fold_track::TrackPhase::Unfold;
        tx.send(WorkerMsg::TrackProgress { job: 3, phase, units: 99, fold_t: 0.25 }).unwrap();
        res.poll();
        assert_eq!(
            notice(&res.state, &res.track, Some(9)),
            Some(Notice::Refining { progress: 0.75, stage: Some((2, 5)) })
        );
        assert_eq!(decide(&res.state, &res.track, 9), Step::Nothing);
        assert_eq!(decide(&res.state, &res.track, 8), Step::Start { cancel_first: true });
        for msg in figure_protocol::track_messages(3, &one_frame_track()) {
            tx.send(msg).unwrap();
        }
        res.poll();
        assert!(matches!(res.track, TrackState::Complete { hash: 9, approx: None, .. }));
        assert!(!res.is_busy() && res.revision != first);
        assert_eq!(notice(&res.state, &res.track, Some(9)), None);
    }

    /// GARANTIZA: cancelar el afinado, o que el cálculo caiga, deja la pista rápida en la barra y
    /// dice cuánto estira el papel.
    #[test]
    fn without_the_physical_track_the_quick_one_stays() {
        let mut cancelled = refining(0.1);
        cancelled.cancel_by_user();
        let mut crashed = refining(0.1);
        let message = "boom".to_string();
        crashed.event_sender().send(WorkerMsg::Crashed { job: Some(3), message }).unwrap();
        crashed.poll();
        for res in [&cancelled, &crashed] {
            assert!(res.playable_track().is_some() && !res.is_busy());
            match notice(&res.state, &res.track, Some(9)) {
                Some(Notice::ApproxMotion { summary, unrefined: true }) => {
                    assert!(summary.contains("exacta") && summary.contains("10 %"), "{summary}")
                }
                other => panic!("{other:?}"),
            }
        }
    }

    /// El giro cuadrado: pliega plano, pero el papel tiene que flexionar y pasa por la física.
    #[cfg(not(target_arch = "wasm32"))]
    fn flexing_cp() -> CreasePattern {
        use engine::planar::{planarize, Segment};
        let at = |i: usize| {
            let angle = (105.0 + 90.0 * i as f64).to_radians();
            (2.0 + 0.8 * angle.cos(), 2.0 + 0.8 * angle.sin())
        };
        let to_border = |(x, y): (f64, f64), i: usize| match i % 4 {
            0 => (4.0, y),
            1 => (x, 4.0),
            2 => (0.0, y),
            _ => (x, 0.0),
        };
        let mut lines = Vec::new();
        for i in 0..4 {
            lines.push(Segment::valley(at(i), at((i + 1) % 4)));
            lines.push(Segment::mountain(at(i), to_border(at(i), i)));
            lines.push(Segment::valley(at(i), to_border(at(i), i + 1)));
        }
        planarize(4.0, &lines).unwrap()
    }

    /// GARANTIZA (nativo): la pista rápida se guarda antes de que la física termine. Salir a
    /// medias no obliga a recalcular: se reabre de disco, y la física solo vuelve si se pide.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn leaving_while_refining_does_not_lose_the_quick_track() {
        use crate::track_disk_cache::TrackDiskCache;
        use std::sync::atomic::{AtomicBool, Ordering};
        pool();
        let t = tempfile::tempdir().unwrap();
        let cache = TrackDiskCache::new(t.path().join("pistas"), 64 * 1024 * 1024);
        let figure = FigureRequest {
            protocol: PROTOCOL,
            job: 1,
            cp: flexing_cp(),
            work_cap: None,
            thickness: None,
        };
        let req =
            TrackRequest { figure, track: FoldTrackParams { quick: true, ..Default::default() } };
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let work = backend::track_work(req, Some(cache.clone()), 5, false);
        let stop = Arc::clone(&cancel);
        let worker = std::thread::spawn(move || work(&tx, &stop));
        // El usuario se va en cuanto ve la pista rápida.
        for msg in rx {
            if matches!(msg, WorkerMsg::TrackPreview { .. }) {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        assert_eq!(worker.join().unwrap(), None, "la física quedó a medias");
        let saved = cache.load(5).expect("la rápida quedó guardada");
        assert!(saved.metrics.quick && saved.metrics.unrefined);

        let disk = TrackDiskRes { cache: Some(cache.clone()) };
        let mut again = FinalFigureRes::default();
        again.current_hash = Some(5);
        again.request_with(5, flexing_cp(), &disk);
        settle(&mut again);
        assert!(matches!(
            notice(&again.state, &again.track, Some(5)),
            Some(Notice::ApproxMotion { unrefined: true, .. })
        ));

        // «Afinar el movimiento»: ni la memoria ni el disco devuelven la de antes.
        again.restart();
        assert!(!again.reuse_cached(5));
        again.request_with(5, flexing_cp(), &disk);
        settle(&mut again);
        match &again.track {
            TrackState::Complete { track, .. } => assert!(!track.metrics.unrefined),
            other => panic!("{other:?}"),
        }
    }

    /// GARANTIZA: una pista rápida que no estira el papel no lleva ningún aviso.
    #[test]
    fn a_quick_track_that_keeps_the_paper_has_no_notice() {
        let track = finished_track(9, Some(quick_track(0.002)), None);
        assert!(matches!(track, TrackState::Complete { approx: None, .. }), "{track:?}");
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
        let path =
            std::env::var("CRANE_FOLD").unwrap_or_else(|_| "CRANE_FOLD-sin-definir".to_string());
        let Ok(json) = std::fs::read_to_string(&path) else {
            eprintln!("sin {path}: se salta la medida");
            return;
        };
        let cp = formats::fold::from_fold(&json).expect("la grulla importa").cp;
        let doc = editor_core::import::document_from_crease_pattern(&cp, 4).expect("documento");
        let mut res = FinalFigureRes::default();
        let t0 = Instant::now();
        drive_once(
            &doc,
            false,
            &mut res,
            &TrackDiskRes::default(),
            &mut MvAssignRes::default(),
            true,
        );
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
        match &res.track {
            TrackState::Approximate { why, .. } => {
                eprintln!("GRULLA pista: aproximada: {}", why.summary);
                eprintln!("  {} pliegues senalados", why.items.len());
            }
            TrackState::Complete { track, .. } => {
                eprintln!("GRULLA pista: completa, {} fotogramas", track.frame_count());
            }
            other => eprintln!("GRULLA pista: {other:?}"),
        }
        assert!(started < Duration::from_millis(250), "pedir no debe bloquear el fotograma");
    }

    /// GARANTIZA: la grulla por el FOLD tal cual y tras pasar por un documento (que `planarize`
    /// renumera) da una figura con la MISMA malla (1692 triangulos). Antes el documento daba 1656:
    /// la triangulacion descartaba dos celdas finas como astillas con un `eps` que cambia con la
    /// numeracion, y la etapa del ala no llegaba (pista PARCIAL, «solo se mueve la cabeza»).
    ///
    /// No se exige la huella bit a bit (era la premisa de la version anterior de este test, y es
    /// demasiado fuerte): el resolvedor de capas elige, entre los ordenes validos, uno que depende
    /// de la numeracion (12 de 838 pares distintos), y el desarrollo plano parte de otra cara, asi
    /// que las coordenadas salen giradas. Ver `figure-protocol/tests/order_invariance_test.rs`.
    #[test]
    fn the_figure_mesh_does_not_depend_on_the_vertex_order() {
        let path =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../figure-protocol/tests/fixtures/crane.fold");
        let json = std::fs::read_to_string(path).expect("la grulla del repo");
        let cp = formats::fold::from_fold(&json).unwrap().cp;
        let doc = editor_core::import::document_from_crease_pattern(&cp, 4).unwrap();
        let rt = doc.to_crease_pattern().unwrap();
        let figura = |c: &CreasePattern| {
            let req = figure_protocol::FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp: c.clone(),
                work_cap: None,
                thickness: None,
            };
            match figure_protocol::run_job(&req, |_, _| {}, || true).unwrap().verdict {
                FigureVerdict::Figure(m) => m.triangles.len(),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(figura(&cp), 1692, "por el FOLD");
        assert_eq!(figura(&rt), 1692, "por el documento");
    }

    /// MEDIDA (#[ignore]): la pista de la grulla por el camino de la app, ESPERANDO hasta 20 min,
    /// y cuanto se mueve el papel en cada tramo de la barra (RMS de los nodos entre hitos y
    /// fraccion de nodos que se mueven mas de 0,2 % de la diagonal).
    #[test]
    #[ignore = "medida local de minutos: lee el FOLD de la grulla del usuario (CRANE_FOLD)"]
    fn crane_track_per_stage_motion() {
        pool();
        let path =
            std::env::var("CRANE_FOLD").unwrap_or_else(|_| "CRANE_FOLD-sin-definir".to_string());
        let Ok(json) = std::fs::read_to_string(&path) else {
            eprintln!("sin {path}: se salta la medida");
            return;
        };
        let cp = formats::fold::from_fold(&json).expect("la grulla importa").cp;
        let doc = editor_core::import::document_from_crease_pattern(&cp, 4).expect("documento");
        let mut res = FinalFigureRes::default();
        let t0 = Instant::now();
        if std::env::var("CRANE_VIA").as_deref() == Ok("canon") {
            // El patron del documento con los angulos canonicos: ±pi en M/V, 0 en lo demas.
            let mut c = doc.to_crease_pattern().unwrap();
            for k in &mut c.creases {
                k.target_fold_angle = match k.assignment {
                    engine::cp::CreaseAssignment::Mountain => -std::f64::consts::PI,
                    engine::cp::CreaseAssignment::Valley => std::f64::consts::PI,
                    _ => 0.0,
                };
            }
            eprintln!("VIA: documento con angulos canonicos ±pi");
            res.request(1, c);
        } else if std::env::var("CRANE_VIA").as_deref() == Ok("direct") {
            // El patron del FOLD tal cual (ángulos objetivo 0), sin pasar por el documento.
            eprintln!("VIA: directo (FOLD sin ángulos)");
            res.request(1, cp.clone());
        } else {
            eprintln!("VIA: documento (camino de la app)");
            drive_once(
                &doc,
                false,
                &mut res,
                &TrackDiskRes::default(),
                &mut MvAssignRes::default(),
                true,
            );
        }
        let deadline = Instant::now() + Duration::from_secs(1200);
        while res.is_busy() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            res.poll();
        }
        eprintln!("GRULLA: calculado en {:?}; busy={}", t0.elapsed(), res.is_busy());
        let track = match &res.track {
            TrackState::Complete { track, .. } => {
                eprintln!("PISTA: Complete");
                track.clone()
            }
            TrackState::Partial { track, why, .. } => {
                eprintln!("PISTA: Partial: {}", why.summary);
                track.clone()
            }
            TrackState::Approximate { why, .. } => {
                eprintln!("PISTA: Approximate: {}", why.summary);
                return;
            }
            other => {
                eprintln!("PISTA: {other:?}");
                return;
            }
        };
        let m = &track.metrics;
        eprintln!(
            "status {:?}; etapas {}; hitos {}; fotogramas {}; nodos {}; failure {:?}",
            track.status,
            m.stages,
            m.milestones.len(),
            track.frame_count(),
            track.node_count(),
            m.failure
        );
        eprintln!(
            "traspaso: {} fotogramas (pico {} triangulos), final {}; empalme {:.2e}; estirado \
             propio p99 {:.2e}; salto {:.2e}; rms plano {:.2e}; unidades {} (por etapa, el \
             intento que valió: {:?})",
            m.pen_frames,
            m.pen_peak,
            m.pen_end,
            m.seam_max,
            m.strain_motion_p99_max,
            m.disp_max,
            m.rms_flat,
            m.work_units,
            m.stage_units
        );
        let n = track.node_count();
        let diag = track.diagonal as f32;
        eprintln!("hito  op                u      frame  rms(%D)  moviles(%)  [tramo desde el hito anterior]");
        let mut prev: Option<usize> = None;
        for ms in &m.milestones {
            let k = ms.frame as usize;
            let (rms, moved) = match prev {
                Some(p) => {
                    let (a, b) = (track.frame(p), track.frame(k));
                    let (mut s, mut c) = (0.0f64, 0usize);
                    for i in 0..n {
                        let d = ((a[3 * i] - b[3 * i]).powi(2)
                            + (a[3 * i + 1] - b[3 * i + 1]).powi(2)
                            + (a[3 * i + 2] - b[3 * i + 2]).powi(2))
                        .sqrt();
                        s += f64::from(d * d);
                        if d > 0.002 * diag {
                            c += 1;
                        }
                    }
                    ((s / n as f64).sqrt() / f64::from(diag) * 100.0, c as f64 / n as f64 * 100.0)
                }
                None => (0.0, 0.0),
            };
            eprintln!(
                "{:>3}  {:<16} {:>6.3}  {:>5}  {:>7.2}  {:>9.1}",
                ms.index,
                format!("{:?}", ms.op).chars().take(16).collect::<String>(),
                ms.u,
                ms.frame,
                rms,
                moved
            );
            prev = Some(k);
        }
        // traspaso por TRAMO: fotogramas marcados (`penetrating`, lo que la vista pinta en rojo)
        // y con traspaso Möller estricto sin umbral (en f32), y unidades de trabajo del tramo
        let total = t0.elapsed().as_secs_f64();
        let units: u64 = m.stage_units.iter().sum();
        eprintln!("tramo  op               fotogramas  marcados(%)  estricto(%)  unidades  ~s");
        for j in 1..m.milestones.len() {
            let (a, b) = (m.milestones[j - 1].frame as usize, m.milestones[j].frame as usize);
            let from = if j == 1 { a } else { a + 1 };
            let ks: Vec<usize> = (from..=b).collect();
            let red = ks.iter().filter(|&&k| !track.penetrating(k).is_empty()).count();
            let raw = ks
                .iter()
                .filter(|&&k| !engine::fold_track::strict_penetrating(&track, k).is_empty())
                .count();
            let u = m.stage_units.get(j - 1).copied().unwrap_or(0);
            let pct = |c: usize| 100.0 * c as f64 / ks.len().max(1) as f64;
            eprintln!(
                "{:>3}    {:<16} {:>10}  {:>11.1}  {:>11.1}  {:>8}  {:>5.1}",
                j,
                format!("{:?}", m.milestones[j].op).chars().take(16).collect::<String>(),
                ks.len(),
                pct(red),
                pct(raw),
                u,
                total * u as f64 / units.max(1) as f64
            );
        }
    }

    // ------------------------------------------------------------ pista por etapas

    /// GARANTIZA: el aviso de etapa del motor se guarda (es la etapa `k` de `N` en curso), el
    /// progreso posterior NO lo borra, y el de otro `job` se descarta.
    #[test]
    fn the_stage_in_progress_is_recorded_and_survives_progress_messages() {
        let mut res = computing_res(3, 9);
        let tx = res.event_sender();
        tx.send(WorkerMsg::Done { job: 3, report: wb3_report(3) }).unwrap();
        tx.send(WorkerMsg::TrackStage { job: 3, stage: 2, stages: 9 }).unwrap();
        res.poll();
        assert!(matches!(res.track, TrackState::Computing { stage: Some((2, 9)), .. }));
        tx.send(WorkerMsg::TrackProgress {
            job: 3,
            phase: engine::fold_track::TrackPhase::Stage,
            units: 500,
            fold_t: 0.3,
        })
        .unwrap();
        tx.send(WorkerMsg::TrackStage { job: 99, stage: 8, stages: 9 }).unwrap();
        res.poll();
        assert!(matches!(res.track, TrackState::Computing { stage: Some((2, 9)), .. }));
        match notice(&res.state, &res.track, Some(9)) {
            Some(Notice::Computing { stage: Some((2, 9)), progress, .. }) => {
                assert!(progress > 0.25 && progress < 1.0, "{progress}")
            }
            other => panic!("{other:?}"),
        }
        tx.send(WorkerMsg::TrackStage { job: 3, stage: 3, stages: 9 }).unwrap();
        res.poll();
        assert!(matches!(res.track, TrackState::Computing { stage: Some((3, 9)), .. }));
    }

    fn stage_failure() -> engine::fold_track::StageFailure {
        engine::fold_track::StageFailure {
            stage: 2,
            stages: 9,
            kind: engine::fold_track::StageFailKind::Blocked,
            op: Some(engine::flat_milestones::OperationKind::Inverted),
            creases: vec![],
            faces: vec![],
        }
    }

    /// El patrón de `wb3_doc` con los índices de dos de sus pliegues.
    fn two_folds() -> (CreasePattern, Vec<u32>) {
        let cp = cp_of(&wb3_doc());
        let folds: Vec<u32> = (0..cp.creases.len() as u32)
            .filter(|&i| cp.creases[i as usize].assignment.is_fold())
            .take(2)
            .collect();
        (cp, folds)
    }

    /// GARANTIZA: una pista PARCIAL por etapas (una etapa no salió) la recorre la barra: es
    /// recorrible, NO es completa, avisa con la etapa y marca sus pliegues en el patrón.
    #[test]
    fn a_partial_staged_track_is_playable_and_names_the_failed_stage() {
        let (cp, folds) = two_folds();
        let mut track = one_frame_track();
        track.status =
            TrackStatus::Partial { reason: TrackLimit::BudgetExhausted { t_reached: 0.5 } };
        track.metrics.failure =
            Some(engine::fold_track::StageFailure { creases: folds.clone(), ..stage_failure() });
        let mut res = FinalFigureRes::default();
        res.state = ready(9);
        res.current_hash = Some(9);
        res.track = finished_track(9, Some(track), Some(&cp));
        assert!(matches!(res.track, TrackState::Partial { hash: 9, .. }), "{:?}", res.track);
        assert!(res.playable_track().is_some(), "la barra la recorre");
        assert!(res.complete_track().is_none(), "pero no es completa");
        assert!(res.is_partial());
        match notice(&res.state, &res.track, Some(9)) {
            Some(Notice::StageFailed { summary, items }) => {
                assert!(summary.contains("La etapa 2 de 9 no se pudo animar"), "{summary}");
                assert_eq!(items.len(), folds.len(), "los pliegues de la etapa, en el documento");
            }
            other => panic!("{other:?}"),
        }
    }

    fn approx_segment(creases: Vec<u32>) -> engine::fold_track::ApproxSegment {
        engine::fold_track::ApproxSegment {
            stage: 2,
            stages: 4,
            frame_first: 0,
            frame_last: 0,
            op: Some(engine::flat_milestones::OperationKind::Collapse),
            creases,
            faces: vec![],
            kind: engine::fold_track::StageFailKind::Blocked,
            limit: TrackLimit::BudgetExhausted { t_reached: 0.5 },
            strain_p99: 0.1,
            disp_max: 0.005,
            by_face: true,
            physical_units: 0,
        }
    }

    /// GARANTIZA: una pista COMPLETA con tramos aproximados avisa (cuántas etapas, que el papel
    /// puede atravesarse y que el final es exacto) y marca sus pliegues en el patrón; la pista
    /// completa sin tramos aproximados no avisa de nada.
    #[test]
    fn a_complete_track_with_approximate_stages_warns_and_one_without_does_not() {
        let (cp, folds) = two_folds();
        let mut track = one_frame_track();
        track.metrics.stages = 4;
        track.metrics.approximate = vec![approx_segment(folds.clone())];
        let mut res = FinalFigureRes::default();
        res.state = ready(9);
        res.current_hash = Some(9);
        res.track = finished_track(9, Some(track), Some(&cp));
        assert!(res.complete_track().is_some(), "la barra llega al 100 %");
        match notice(&res.state, &res.track, Some(9)) {
            Some(Notice::ApproxStages { summary, items }) => {
                assert!(
                    summary.starts_with("1 de 4 etapas se muestra de forma aproximada"),
                    "{summary}"
                );
                assert!(summary.contains("puede atravesarse"), "{summary}");
                assert!(summary.contains("El estado final es exacto"), "{summary}");
                assert_eq!(items.len(), folds.len(), "sus pliegues, en el documento");
            }
            other => panic!("{other:?}"),
        }
        // sin tramos aproximados, sin aviso
        res.track = finished_track(9, Some(one_frame_track()), Some(&cp));
        assert_eq!(notice(&res.state, &res.track, Some(9)), None);
    }

    /// GARANTIZA: sin fotogramas no hay tramo que recorrer: la etapa fallida da una aproximación
    /// que la nombra (con la barra de siempre), no una pista parcial vacía.
    #[test]
    fn a_failed_stage_without_frames_is_an_approximation_that_names_it() {
        let (cp, folds) = two_folds();
        let mut track = empty_track(TrackStatus::Unavailable {
            reason: TrackLimit::BudgetExhausted { t_reached: 1.0 },
        });
        track.metrics.failure =
            Some(engine::fold_track::StageFailure { creases: folds, ..stage_failure() });
        match finished_track(9, Some(track), Some(&cp)) {
            TrackState::Approximate { why, .. } => {
                assert!(
                    why.summary.contains("La etapa 2 de 9 no se pudo animar"),
                    "{}",
                    why.summary
                );
                assert!(why.summary.contains("plegado de siempre"), "{}", why.summary);
                assert_eq!(why.items.len(), 2);
            }
            other => panic!("{other:?}"),
        }
    }

    /// GARANTIZA: una pista parcial de UNA sola etapa (sin etapa fallida) sigue siendo una
    /// aproximación: su primer fotograma no es el papel plano y la pose no valdría.
    #[test]
    fn a_partial_single_stage_track_stays_an_approximation() {
        let (cp, _) = two_folds();
        let mut track = one_frame_track();
        track.status =
            TrackStatus::Partial { reason: TrackLimit::BudgetExhausted { t_reached: 0.5 } };
        assert!(matches!(
            finished_track(9, Some(track), Some(&cp)),
            TrackState::Approximate { .. }
        ));
    }

    /// GARANTIZA: «Cancelar» corta el cálculo y NO lo relanza solo (el patrón no cambió); el aviso
    /// lo dice; «Calcular de nuevo» lo deja pedir otra vez.
    #[test]
    fn cancelling_by_the_user_does_not_restart_by_itself() {
        pool();
        let mut res = FinalFigureRes::default();
        res.current_hash = Some(1);
        res.request(1, cp_of(&wb3_doc()));
        res.cancel_by_user();
        assert!(!res.is_busy(), "cancelado");
        assert_eq!(res.cancelled_hash, Some(1));
        assert_eq!(decide(&res.state, &res.track, 1), Step::Nothing, "no se relanza solo");
        match notice(&res.state, &res.track, Some(1)) {
            Some(Notice::Approximate { summary, .. }) => {
                assert!(summary.contains("Cancelaste"), "{summary}")
            }
            other => panic!("{other:?}"),
        }
        // un patrón distinto SÍ calcula
        assert!(matches!(decide(&res.state, &res.track, 2), Step::Start { .. }));
        res.restart();
        assert_eq!(res.cancelled_hash, None);
        assert_eq!(decide(&res.state, &res.track, 1), Step::Start { cancel_first: false });
    }

    /// GARANTIZA: cancelar con la figura ya hecha CONSERVA la figura (solo se pierde la pista).
    #[test]
    fn cancelling_after_the_figure_keeps_the_figure() {
        let mut res = computing_res(3, 9);
        let tx = res.event_sender();
        tx.send(WorkerMsg::Done { job: 3, report: wb3_report(3) }).unwrap();
        res.poll();
        res.cancel_by_user();
        assert!(matches!(res.state, FigureState::Ready { hash: 9, .. }), "{:?}", res.state);
        assert!(matches!(res.track, TrackState::Approximate { hash: 9, .. }), "{:?}", res.track);
    }

    /// GARANTIZA: «Resaltar los cruces» viene DESACTIVADA por defecto: el papel no se pinta nunca en
    /// rojo salvo que el usuario active la marca de diagnóstico.
    #[test]
    fn the_penetration_marks_are_off_by_default() {
        assert!(!FinalFigureRes::default().mark_penetration);
    }

    /// GARANTIZA (nativo): la pista COMPLETA se guarda en disco tras calcularse y un pedido
    /// posterior la LEE de ahí (no la recalcula): se prueba guardando una pista distinta bajo la
    /// huella y viendo que es la que llega.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_track_is_saved_to_disk_and_reused_on_the_next_request() {
        use crate::track_disk_cache::TrackDiskCache;
        pool();
        let t = tempfile::tempdir().unwrap();
        let cache = TrackDiskCache::new(t.path().join("pistas"), 64 * 1024 * 1024);
        let disk = TrackDiskRes { cache: Some(cache.clone()) };
        let mut first = FinalFigureRes::default();
        first.current_hash = Some(5);
        first.request_with(5, cp_of(&wb3_doc()), &disk);
        settle(&mut first);
        let computed = match &first.track {
            TrackState::Complete { track, .. } => track.clone(),
            other => panic!("{other:?}"),
        };
        // El guardado ocurre en el hilo del cálculo, tras entregar la pista.
        let deadline = Instant::now() + Duration::from_secs(30);
        while !cache.path_of(5).exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(cache.path_of(5).exists(), "la pista completa se guardó");
        // Una pista reconocible bajo la misma huella: si llega, vino del disco.
        let mut marked = (*computed).clone();
        marked.diagonal = 123.5;
        cache.store(5, &marked).unwrap();
        let mut second = FinalFigureRes::default();
        second.current_hash = Some(5);
        second.request_with(5, cp_of(&wb3_doc()), &disk);
        settle(&mut second);
        assert_eq!(mesh_hash(&second), WB3_GOLDEN, "la figura se calcula igual");
        match &second.track {
            TrackState::Complete { track, .. } => assert_eq!(track.diagonal, 123.5),
            other => panic!("{other:?}"),
        }
        // y sin caché la pista es la calculada
        let mut third = FinalFigureRes::default();
        third.request(5, cp_of(&wb3_doc()));
        settle(&mut third);
        match &third.track {
            TrackState::Complete { track, .. } => assert_eq!(track.diagonal, computed.diagonal),
            other => panic!("{other:?}"),
        }
    }
}
