//! Web Worker de la figura final (cambio `estado-plano-con-capas`, F3-W1, tarea W.4).
//!
//! Segundo binario wasm del proyecto: SOLO el motor (via `figure-protocol`), sin Bevy. La
//! ventana le manda un `FigureRequest` codificado (bytes, protocolo binario exacto: ver
//! `figure-protocol`) y el worker contesta con `WorkerMsg` codificados: `Ready` al arrancar, a
//! lo sumo un `Progress` cada 50 ms y un `Done` (o `Crashed`).
//!
//! Toda la logica esta en `figure_protocol::serve_request` (probada en nativo). Aqui solo se
//! pega a `onmessage` / `postMessage`:
//!
//! * `Ready { PROTOCOL }` al arrancar. Los mensajes enviados al worker ANTES de que registre su
//!   `onmessage` se pierden: la ventana debe esperar a `Ready`.
//! * Un panico publica `Crashed` (hook) antes de que el wasm aborte. El worker queda muerto y
//!   la ventana lo relanza en el siguiente pedido.
//! * `performance.now()` solo marca el ritmo de los mensajes de progreso, nunca la logica.
//! * Cada mensaje sale como `Uint8Array` con su `ArrayBuffer` TRANSFERIDO (sin copia).
//! * Un trabajo a la vez: el bucle es sincrono, asi que cancelar es `terminate()`.
//!
//! En nativo este binario es un `main` vacio: existe para que `cargo test`/`clippy` del
//! workspace lo compilen. NO hay `wasm-bindgen` ni `web-sys` fuera de wasm32.

#[cfg(target_arch = "wasm32")]
mod web {
    use figure_protocol::{encode, serve_request, WorkerMsg, PROTOCOL};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    use web_sys::{DedicatedWorkerGlobalScope, MessageEvent};

    /// Publica unos bytes hacia la ventana, TRANSFIRIENDO su `ArrayBuffer`.
    fn post_bytes(scope: &DedicatedWorkerGlobalScope, bytes: &[u8]) {
        let array = js_sys::Uint8Array::from(bytes);
        let transfer = js_sys::Array::new();
        transfer.push(&array.buffer());
        // Si la ventana ya cerro el worker no hay a quien avisar: no hay nada que hacer.
        let _ = scope.post_message_with_transfer(&array, &transfer);
    }

    pub fn start() {
        let scope: DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();

        // Un panico dice «Crashed» antes de abortar.
        let panic_scope = scope.clone();
        std::panic::set_hook(Box::new(move |info| {
            let msg =
                WorkerMsg::Crashed { job: None, message: format!("panico en el worker: {info}") };
            post_bytes(&panic_scope, &encode(&msg));
        }));

        let on_scope = scope.clone();
        let onmessage = Closure::<dyn Fn(MessageEvent)>::new(move |event: MessageEvent| {
            let bytes = js_sys::Uint8Array::new(&event.data()).to_vec();
            let perf = on_scope.performance();
            let now = || perf.as_ref().map_or(0.0, |p| p.now());
            serve_request(&bytes, now, |out| post_bytes(&on_scope, &out));
        });
        scope.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
        onmessage.forget();

        post_bytes(&scope, &encode(&WorkerMsg::Ready { protocol: PROTOCOL }));
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    web::start();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {}
