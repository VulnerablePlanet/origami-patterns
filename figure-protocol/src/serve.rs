//! `serve_request`: lo que el worker hace con UN mensaje de la ventana.
//!
//! El binario `figure-worker` solo conecta esto a `onmessage` / `postMessage`; la logica
//! (decodificar, comprobar el protocolo, correr el job, ritmo del progreso, empaquetar el
//! resultado) vive aqui, en Rust puro, y se prueba en nativo sin navegador.

use crate::{
    decode, encode, preview_messages, run_assign, run_build, run_job, run_job_and_fold,
    track_messages, AssignRequest, BuildWireRequest, FigureRequest, RunProgress, TrackOutcome,
    TrackRequest, WorkerMsg, ASSIGN_MAGIC, BUILD_MAGIC, PROTOCOL,
};

/// «Construir 3D»: UN `Built` (o un `Crashed` si el protocolo no es el del worker). No hay fases
/// que contar, asi que no emite progreso.
fn serve_build(req: BuildWireRequest, mut post: impl FnMut(Vec<u8>)) {
    let job = req.job;
    if req.protocol != PROTOCOL {
        post(encode(&WorkerMsg::Crashed {
            job: Some(job),
            message: format!(
                "protocolo {} distinto del del worker ({}): recarga la pagina",
                req.protocol, PROTOCOL
            ),
        }));
        return;
    }
    match run_build(req.cp, req.request, &|| true) {
        Some(outcome) => post(encode(&WorkerMsg::Built { job, outcome: Box::new(outcome) })),
        None => post(encode(&WorkerMsg::Crashed {
            job: Some(job),
            message: "el trabajo se cancelo".to_string(),
        })),
    }
}

/// El calculo de montes y valles: `Progress` con el ritmo de siempre y un `Assigned` (o un
/// `Crashed` si el protocolo no es el del worker).
fn serve_assign(
    req: &AssignRequest,
    mut now_ms: impl FnMut() -> f64,
    mut post: impl FnMut(Vec<u8>),
) {
    let job = req.job;
    if req.protocol != PROTOCOL {
        post(encode(&WorkerMsg::Crashed {
            job: Some(job),
            message: format!(
                "protocolo {} distinto del del worker ({}): recarga la pagina",
                req.protocol, PROTOCOL
            ),
        }));
        return;
    }
    let mut last = now_ms();
    let report = run_assign(
        req,
        |phase, units| {
            let now = now_ms();
            if now - last >= PROGRESS_MIN_MS {
                last = now;
                post(encode(&WorkerMsg::Progress { job, phase, units }));
            }
        },
        || true,
    );
    match report {
        Some(report) => post(encode(&WorkerMsg::Assigned { job, report })),
        None => post(encode(&WorkerMsg::Crashed {
            job: Some(job),
            message: "el trabajo se cancelo".to_string(),
        })),
    }
}
use engine::fold_track::FoldTrackParams;
use std::cell::RefCell;

/// Separacion minima entre dos mensajes `Progress` (ms del reloj inyectado).
pub const PROGRESS_MIN_MS: f64 = 50.0;

/// Atiende un mensaje del cable: `bytes` es un [`FigureRequest`] o un [`TrackRequest`] codificado.
///
/// * `now_ms` es un reloj en milisegundos (en el worker, `performance.now()`). SOLO marca el
///   ritmo de los mensajes de progreso: nunca entra en la logica del calculo, asi que el
///   resultado no depende de la maquina.
/// * `post` recibe cada [`WorkerMsg`] YA codificado, en orden: cero o mas `Progress` y un
///   `Done`, o un unico `Crashed` (bytes ilegibles o protocolo distinto; con el protocolo
///   distinto no se calcula nada).
///
/// No entra en panico con bytes arbitrarios. Un trabajo a la vez: es sincrono (la cancelacion en
/// la web es `terminate()` del worker, por eso `keep_going` es siempre `true`).
pub fn serve_request(bytes: &[u8], mut now_ms: impl FnMut() -> f64, mut post: impl FnMut(Vec<u8>)) {
    // Una `BuildWireRequest` tambien empieza por la suya.
    if let Ok(req) = decode::<BuildWireRequest>(bytes) {
        if req.magic == BUILD_MAGIC {
            serve_build(req, post);
            return;
        }
    }
    // Una `AssignRequest` empieza por su marca: una `FigureRequest` nunca la lleva.
    if let Ok(req) = decode::<AssignRequest>(bytes) {
        if req.magic == ASSIGN_MAGIC {
            serve_assign(&req, now_ms, post);
            return;
        }
    }
    // Una `FigureRequest` estricta, o una `TrackRequest` (la misma mas los parametros de la pista:
    // en una `FigureRequest` sobrarian bytes).
    let (req, track): (FigureRequest, Option<FoldTrackParams>) =
        match decode::<FigureRequest>(bytes) {
            Ok(req) => (req, None),
            Err(first) => match decode::<TrackRequest>(bytes) {
                Ok(t) => (t.figure, Some(t.track)),
                Err(_) => {
                    post(encode(&WorkerMsg::Crashed { job: None, message: first.to_string() }));
                    return;
                }
            },
        };
    if req.protocol != PROTOCOL {
        post(encode(&WorkerMsg::Crashed {
            job: Some(req.job),
            message: format!(
                "protocolo {} distinto del del worker ({}): recarga la pagina",
                req.protocol, PROTOCOL
            ),
        }));
        return;
    }
    let job = req.job;
    let mut last = now_ms();
    let Some(track) = track else {
        let report = run_job(
            &req,
            |phase, units| {
                let now = now_ms();
                if now - last >= PROGRESS_MIN_MS {
                    last = now;
                    post(encode(&WorkerMsg::Progress { job, phase, units }));
                }
            },
            || true,
        );
        match report {
            Some(report) => post(encode(&WorkerMsg::Done { job, report })),
            None => post(encode(&WorkerMsg::Crashed {
                job: Some(job),
                message: "el trabajo se cancelo".to_string(),
            })),
        }
        return;
    };

    // Figura y pista: el `Done` de la figura sale en cuanto esta, antes de calcular la pista.
    let post = RefCell::new(&mut post);
    let clock = RefCell::new((&mut now_ms, last));
    let treq = TrackRequest { figure: req, track };
    let out = run_job_and_fold(
        &treq,
        |report| post.borrow_mut()(encode(&WorkerMsg::Done { job, report: report.clone() })),
        |preview| {
            for msg in preview_messages(job, preview) {
                post.borrow_mut()(encode(&msg));
            }
        },
        |p| {
            let (now_ms, last) = &mut *clock.borrow_mut();
            let now = now_ms();
            if now - *last < PROGRESS_MIN_MS {
                return;
            }
            *last = now;
            let msg = match p {
                RunProgress::Figure { phase, units } => WorkerMsg::Progress { job, phase, units },
                RunProgress::Track { phase, units, fold_t } => {
                    WorkerMsg::TrackProgress { job, phase, units, fold_t: fold_t as f32 }
                }
            };
            post.borrow_mut()(encode(&msg));
        },
        |stage, stages| post.borrow_mut()(encode(&WorkerMsg::TrackStage { job, stage, stages })),
        std::sync::Arc::new(|| true),
    );
    match out {
        Some(TrackOutcome { track: Some(track), .. }) => {
            for msg in track_messages(job, &track) {
                post.borrow_mut()(encode(&msg));
            }
        }
        // sin figura certificada no hay pista: el `Done` ya lo dijo todo
        Some(_) => {}
        None => post.borrow_mut()(encode(&WorkerMsg::Crashed {
            job: Some(job),
            message: "el trabajo se cancelo".to_string(),
        })),
    }
}
