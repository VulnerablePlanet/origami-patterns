//! `serve_request`: lo que el worker hace con UN mensaje de la ventana.
//!
//! El binario `figure-worker` solo conecta esto a `onmessage` / `postMessage`; la logica
//! (decodificar, comprobar el protocolo, correr el job, ritmo del progreso, empaquetar el
//! resultado) vive aqui, en Rust puro, y se prueba en nativo sin navegador.

use crate::{decode, encode, run_job, FigureRequest, WorkerMsg, PROTOCOL};

/// Separacion minima entre dos mensajes `Progress` (ms del reloj inyectado).
pub const PROGRESS_MIN_MS: f64 = 50.0;

/// Atiende un mensaje del cable: `bytes` es un [`FigureRequest`] codificado.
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
    let req: FigureRequest = match decode(bytes) {
        Ok(req) => req,
        Err(e) => {
            post(encode(&WorkerMsg::Crashed { job: None, message: e.to_string() }));
            return;
        }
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
}
