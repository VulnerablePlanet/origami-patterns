//! Backend WEB de la figura final: el Web Worker de `figure-worker` (cambio
//! `estado-plano-con-capas`, F3-C1, tarea C.3).
//!
//! La ventana nunca ejecuta el cálculo: manda la petición codificada (`figure-protocol`, bytes
//! con los `f64` como bits) a un worker y recibe `WorkerMsg` codificados. Reglas medidas en el
//! spike y en la verificación W.7 (`figure-worker/verify/verify.html`, el mismo cargador):
//!
//! * El worker se levanta PEREZOSAMENTE al primer pedido y se reutiliza mientras no se cancele.
//! * Los mensajes enviados antes de que el worker registre su `onmessage` se PIERDEN: la petición
//!   espera en `pending` hasta `Ready`.
//! * Cancelar es `terminate()` (el bucle del worker es síncrono, no atiende mensajes a mitad).
//! * Los archivos del worker no llevan hash: el cargador en `Blob` añade `?v=` (constante dentro
//!   de la sesión, distinta en cada carga de la página) y `Ready { protocol }` se compara con el
//!   [`PROTOCOL`] del cliente.
//!
//! El handle del worker (`web_sys::Worker`) no es `Send`: vive en un `thread_local`, nunca en la
//! ECS.
//!
//! NO verificado en navegador desde este módulo (ningún test lo ve): solo compila en wasm32.

use std::cell::RefCell;
use std::sync::mpsc::Sender;

use figure_protocol::{decode, encode, TrackRequest, WorkerMsg, PROTOCOL};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, ErrorEvent, MessageEvent, Url, Worker};

/// Marca de «hay un cálculo en vuelo» (el worker es único y global).
pub struct Handle;

struct WorkerHandle {
    worker: Worker,
    ready: bool,
    /// La petición que espera al `Ready`.
    pending: Option<Vec<u8>>,
    /// El trabajo en curso (para atribuirle un fallo).
    job: Option<u64>,
    sender: Sender<WorkerMsg>,
    _onmessage: Closure<dyn FnMut(MessageEvent)>,
    _onerror: Closure<dyn FnMut(ErrorEvent)>,
}

thread_local! {
    static WORKER: RefCell<Option<WorkerHandle>> = const { RefCell::new(None) };
    /// Distinta en cada carga de la página, igual dentro de ella (la caché del navegador sirve
    /// para relanzar el worker tras una cancelación).
    static SESSION_VERSION: f64 = js_sys::Date::now();
}

/// Publica bytes al worker TRANSFIRIENDO su buffer.
fn post(worker: &Worker, bytes: &[u8]) {
    let array = js_sys::Uint8Array::from(bytes);
    let transfer = js_sys::Array::new();
    transfer.push(&array.buffer());
    // Si el worker ya murió no hay a quién entregárselo: el `onerror` lo contó.
    let _ = worker.post_message_with_transfer(&array, &transfer);
}

/// Mata el worker (si lo hay) y suelta su estado.
fn terminate() {
    WORKER.with(|cell| {
        if let Some(handle) = cell.borrow_mut().take() {
            handle.worker.terminate();
        }
    });
}

fn crashed(job: Option<u64>, message: String) -> WorkerMsg {
    WorkerMsg::Crashed { job, message }
}

/// Crea el worker con el cargador en `Blob`.
fn spawn(sender: Sender<WorkerMsg>) -> Result<WorkerHandle, String> {
    let describe = |e: JsValue| format!("{e:?}");
    let origin = web_sys::window().ok_or("sin ventana")?.location().origin().map_err(describe)?;
    let version = SESSION_VERSION.with(|v| *v);
    let source = format!(
        "importScripts(\"{origin}/figure-worker.js?v={version}\");\
         wasm_bindgen(\"{origin}/figure-worker_bg.wasm?v={version}\");"
    );
    let options = BlobPropertyBag::new();
    options.set_type("text/javascript");
    let parts = js_sys::Array::of1(&JsValue::from_str(&source));
    let blob = Blob::new_with_str_sequence_and_options(&parts, &options).map_err(describe)?;
    let url = Url::create_object_url_with_blob(&blob).map_err(describe)?;
    let worker = Worker::new(&url).map_err(describe)?;

    let onmessage = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let bytes = js_sys::Uint8Array::new(&event.data()).to_vec();
        WORKER.with(|cell| {
            let mut slot = cell.borrow_mut();
            let Some(handle) = slot.as_mut() else { return };
            match decode::<WorkerMsg>(&bytes) {
                Ok(WorkerMsg::Ready { protocol }) if protocol == PROTOCOL => {
                    handle.ready = true;
                    if let Some(pending) = handle.pending.take() {
                        post(&handle.worker, &pending);
                    }
                }
                Ok(WorkerMsg::Ready { .. }) => {
                    let job = handle.job;
                    let _ = handle.sender.send(crashed(
                        job,
                        "el worker es de otra versión: recarga la página".to_string(),
                    ));
                    if let Some(h) = slot.take() {
                        h.worker.terminate();
                    }
                }
                Ok(msg) => {
                    let _ = handle.sender.send(msg);
                }
                Err(e) => {
                    let job = handle.job;
                    let _ = handle
                        .sender
                        .send(crashed(job, format!("mensaje ilegible del worker: {e:?}")));
                }
            }
        });
    });
    worker.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));

    let onerror = Closure::<dyn FnMut(ErrorEvent)>::new(move |event: ErrorEvent| {
        WORKER.with(|cell| {
            if let Some(h) = cell.borrow_mut().take() {
                let _ = h.sender.send(crashed(
                    h.job,
                    format!("el worker falló o no se pudo cargar: {}", event.message()),
                ));
                h.worker.terminate();
            }
        });
    });
    worker.set_onerror(Some(onerror.as_ref().unchecked_ref()));

    Ok(WorkerHandle {
        worker,
        ready: false,
        pending: None,
        job: None,
        sender,
        _onmessage: onmessage,
        _onerror: onerror,
    })
}

/// Manda la petición al worker (levantándolo si hace falta).
pub fn start(req: TrackRequest, sender: Sender<WorkerMsg>) -> Handle {
    let job = req.figure.job;
    let bytes = encode(&req);
    WORKER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            match spawn(sender.clone()) {
                Ok(handle) => *slot = Some(handle),
                Err(message) => {
                    let _ = sender
                        .send(crashed(Some(job), format!("no se pudo crear el worker: {message}")));
                    return;
                }
            }
        }
        if let Some(handle) = slot.as_mut() {
            handle.sender = sender;
            handle.job = Some(job);
            if handle.ready {
                post(&handle.worker, &bytes);
            } else {
                handle.pending = Some(bytes);
            }
        }
    });
    Handle
}

/// Cancelar = terminar el worker (el siguiente pedido levanta otro: 20-50 ms medidos).
pub fn cancel(_handle: Handle) {
    terminate();
}
