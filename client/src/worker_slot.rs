//! Ranuras de Web Worker (cambio `secuencia-plegado-3d`, D3).
//!
//! La web tiene DOS trabajos pesados que no pueden bloquear la página: la figura final (con su
//! pista) y el «Construir 3D». Cada uno vive en SU ranura ([`Slot`]) con su propio worker, porque
//! cancelar es `terminate()` y con un solo worker cancelar el build mataría la figura (y al
//! revés). Los dos cargan el mismo `figure-worker` (una segunda instancia wasm del motor): el
//! protocolo decide qué hace con cada petición (`figure_protocol::serve_request`).
//!
//! Reglas medidas en el spike y en la verificación W.7 (`figure-worker/verify/verify.html`, el
//! mismo cargador):
//!
//! * El worker se levanta PEREZOSAMENTE al primer pedido de su ranura.
//! * Los mensajes enviados antes de que el worker registre su `onmessage` se PIERDEN: la petición
//!   espera en `pending` hasta `Ready`.
//! * Cancelar es `terminate()` (el bucle del worker es síncrono, no atiende mensajes a mitad).
//! * Los archivos del worker no llevan hash: el cargador en `Blob` añade `?v=` (constante dentro
//!   de la sesión, distinta en cada carga de la página) y `Ready { protocol }` se compara con el
//!   [`figure_protocol::PROTOCOL`] del cliente.
//! * El worker de build se termina al ENTREGAR (devuelve su memoria: una segunda instancia wasm
//!   con la sesión de física serializada no se deja viva); el de la figura se reutiliza.
//!
//! # Fallo de infraestructura frente a fallo del cálculo
//!
//! Si el worker NO PUEDE ARRANCAR (sin ventana, no carga el script, protocolo distinto) el
//! mensaje `Crashed` lleva [`WORKER_UNAVAILABLE`] ([`is_unavailable`]) y quien lo recibe puede
//! caer al camino de siempre. Un pánico DENTRO del cálculo no lo lleva: repetirlo en el hilo de
//! la página lo tumbaría entero.
//!
//! El handle del worker (`web_sys::Worker`) no es `Send`: vive en un `thread_local`, nunca en la
//! ECS. La parte web solo compila en wasm32 y NO se ha verificado en navegador (ningún test
//! nativo la ve); lo que no depende del navegador (las ranuras, el script, la clasificación del
//! fallo) está aquí, probado en nativo.

use figure_protocol::WorkerMsg;

/// Una de las dos ranuras de worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// La figura final y su pista.
    Figure,
    /// El «Construir 3D».
    Build,
}

/// El contenido de las dos ranuras (el worker de cada una, si está vivo).
#[derive(Debug)]
pub struct Slots<T> {
    figure: Option<T>,
    build: Option<T>,
}

impl<T> Default for Slots<T> {
    fn default() -> Self {
        Self { figure: None, build: None }
    }
}

impl<T> Slots<T> {
    pub fn get_mut(&mut self, slot: Slot) -> &mut Option<T> {
        match slot {
            Slot::Figure => &mut self.figure,
            Slot::Build => &mut self.build,
        }
    }

    /// Saca lo que hay en `slot`, dejándola vacía. NO toca la otra ranura.
    pub fn take(&mut self, slot: Slot) -> Option<T> {
        self.get_mut(slot).take()
    }
}

/// Marca del mensaje `Crashed` cuando el worker no puede arrancar (ver el módulo).
pub const WORKER_UNAVAILABLE: &str = "worker no disponible";

/// El `Crashed` de un worker que no pudo arrancar.
pub fn unavailable(job: Option<u64>, why: &str) -> WorkerMsg {
    WorkerMsg::Crashed { job, message: format!("{WORKER_UNAVAILABLE}: {why}") }
}

/// ¿Es este `Crashed` un fallo de infraestructura (el worker no arranca)?
pub fn is_unavailable(message: &str) -> bool {
    message.starts_with(WORKER_UNAVAILABLE)
}

/// La carpeta de la página, sin barra final: junto a ella está el worker. No basta el dominio,
/// porque la web puede vivir en una subcarpeta (GitHub Pages: `/origami-patterns/`).
pub fn page_folder(href: &str) -> &str {
    let page = href.split(['?', '#']).next().unwrap_or(href);
    page.rsplit_once('/').map_or(page, |(folder, _)| folder)
}

/// El script del `Blob` que carga el worker. `version` es distinta en cada carga de la página e
/// igual dentro de ella.
pub fn worker_source(folder: &str, version: f64) -> String {
    format!(
        "importScripts(\"{folder}/figure-worker.js?v={version}\");\
         wasm_bindgen(\"{folder}/figure-worker_bg.wasm?v={version}\");"
    )
}

#[cfg(target_arch = "wasm32")]
pub use web::{cancel, start};

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::sync::mpsc::Sender;

    use super::{page_folder, unavailable, worker_source, Slot, Slots};
    use figure_protocol::{decode, WorkerMsg, PROTOCOL};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, ErrorEvent, MessageEvent, Url, Worker};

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
        static WORKERS: RefCell<Slots<WorkerHandle>> = RefCell::new(Slots::default());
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

    fn crashed(job: Option<u64>, message: String) -> WorkerMsg {
        WorkerMsg::Crashed { job, message }
    }

    /// Crea el worker de `slot` con el cargador en `Blob`.
    fn spawn(slot: Slot, sender: Sender<WorkerMsg>) -> Result<WorkerHandle, String> {
        let describe = |e: JsValue| format!("{e:?}");
        let href = web_sys::window().ok_or("sin ventana")?.location().href().map_err(describe)?;
        let version = SESSION_VERSION.with(|v| *v);
        let source = worker_source(page_folder(&href), version);
        let options = BlobPropertyBag::new();
        options.set_type("text/javascript");
        let parts = js_sys::Array::of1(&JsValue::from_str(&source));
        let blob = Blob::new_with_str_sequence_and_options(&parts, &options).map_err(describe)?;
        let url = Url::create_object_url_with_blob(&blob).map_err(describe)?;
        let worker = Worker::new(&url).map_err(describe)?;

        let onmessage = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            let bytes = js_sys::Uint8Array::new(&event.data()).to_vec();
            WORKERS.with(|cell| {
                let mut slots = cell.borrow_mut();
                let Some(handle) = slots.get_mut(slot).as_mut() else { return };
                match decode::<WorkerMsg>(&bytes) {
                    Ok(WorkerMsg::Ready { protocol }) if protocol == PROTOCOL => {
                        handle.ready = true;
                        if let Some(pending) = handle.pending.take() {
                            post(&handle.worker, &pending);
                        }
                    }
                    Ok(WorkerMsg::Ready { .. }) => {
                        let job = handle.job;
                        let _ = handle.sender.send(unavailable(
                            job,
                            "el worker es de otra versión: recarga la página",
                        ));
                        if let Some(h) = slots.take(slot) {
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
            WORKERS.with(|cell| {
                if let Some(h) = cell.borrow_mut().take(slot) {
                    // Antes del `Ready` es que no cargó (infraestructura); después, un fallo del
                    // cálculo o del worker en marcha.
                    let text = format!("el worker falló o no se pudo cargar: {}", event.message());
                    let msg =
                        if h.ready { crashed(h.job, text) } else { unavailable(h.job, &text) };
                    let _ = h.sender.send(msg);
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

    /// Manda `bytes` (la petición del trabajo `job`) al worker de `slot`, levantándolo si hace
    /// falta. Las respuestas llegan por `sender`; si el worker no puede arrancar, llega un
    /// `Crashed` de infraestructura ([`super::is_unavailable`]).
    pub fn start(slot: Slot, job: u64, bytes: Vec<u8>, sender: Sender<WorkerMsg>) {
        WORKERS.with(|cell| {
            let mut slots = cell.borrow_mut();
            if slots.get_mut(slot).is_none() {
                match spawn(slot, sender.clone()) {
                    Ok(handle) => *slots.get_mut(slot) = Some(handle),
                    Err(why) => {
                        let _ = sender
                            .send(unavailable(Some(job), &format!("no se pudo crear: {why}")));
                        return;
                    }
                }
            }
            if let Some(handle) = slots.get_mut(slot).as_mut() {
                handle.sender = sender;
                handle.job = Some(job);
                if handle.ready {
                    post(&handle.worker, &bytes);
                } else {
                    handle.pending = Some(bytes);
                }
            }
        });
    }

    /// Cancelar = terminar el worker de `slot` (el siguiente pedido levanta otro: 20-50 ms
    /// medidos). No toca la otra ranura.
    pub fn cancel(slot: Slot) {
        WORKERS.with(|cell| {
            if let Some(handle) = cell.borrow_mut().take(slot) {
                handle.worker.terminate();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use figure_protocol::WorkerMsg;

    /// GARANTIZA: cada ranura es de SU trabajo. Cancelar el build (terminar su worker) NO toca el
    /// de la figura: con un solo worker, cancelar un cálculo mataría el otro.
    #[test]
    fn cancelar_el_build_no_mata_la_figura() {
        let mut slots: Slots<&str> = Slots::default();
        *slots.get_mut(Slot::Figure) = Some("figura");
        *slots.get_mut(Slot::Build) = Some("build");
        assert_eq!(slots.take(Slot::Build), Some("build"));
        assert_eq!(*slots.get_mut(Slot::Figure), Some("figura"), "la figura sigue viva");
        assert_eq!(slots.take(Slot::Build), None, "ya no hay build que terminar");
        // Y al revés.
        *slots.get_mut(Slot::Build) = Some("otro build");
        assert_eq!(slots.take(Slot::Figure), Some("figura"));
        assert_eq!(*slots.get_mut(Slot::Build), Some("otro build"));
    }

    /// GARANTIZA: las dos ranuras cargan el MISMO worker (un solo `figure-worker`; el de build es
    /// una segunda instancia), con la versión de la sesión en la URL.
    #[test]
    fn las_dos_ranuras_cargan_el_mismo_script() {
        let script = worker_source("https://app.example", 12345.0);
        assert!(script.contains("https://app.example/figure-worker.js?v=12345"), "{script}");
        assert!(script.contains("https://app.example/figure-worker_bg.wasm?v=12345"), "{script}");
    }

    /// GARANTIZA: el worker se busca junto a la página, esté en la raíz o en una subcarpeta.
    #[test]
    fn el_worker_se_busca_en_la_carpeta_de_la_pagina() {
        for (href, folder) in [
            ("https://app.example/", "https://app.example"),
            ("http://127.0.0.1:8081/index.html", "http://127.0.0.1:8081"),
            ("https://a.github.io/origami-patterns/", "https://a.github.io/origami-patterns"),
            ("https://a.example/web/index.html?x=/y/#/z", "https://a.example/web"),
        ] {
            assert_eq!(page_folder(href), folder, "{href}");
        }
    }

    /// GARANTIZA: el fallo de INFRAESTRUCTURA (el worker no arranca) se distingue del de un
    /// cálculo que revienta dentro: solo el primero permite caer al camino de siempre.
    #[test]
    fn un_worker_que_no_arranca_se_reconoce_y_un_panico_no() {
        let infra = unavailable(Some(3), "sin ventana");
        let WorkerMsg::Crashed { job, message } = &infra else { panic!("{infra:?}") };
        assert_eq!(*job, Some(3));
        assert!(is_unavailable(message), "{message}");
        assert!(message.contains("sin ventana"));
        assert!(!is_unavailable("panico en el worker: index out of bounds"));
        assert!(!is_unavailable("mensaje ilegible del worker"));
    }
}
