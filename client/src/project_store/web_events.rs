//! Los manejadores del DOM de la web (solo wasm32): `BroadcastChannel`,
//! `visibilitychange`, `focus` y `pagehide`. ADAPTADOR FINO: no decide nada. Las
//! decisiones (cuándo refrescar, cuándo guardar, qué avisa) están en `web_tabs` y
//! `web_logic` y se prueban en nativo.
//!
//! Por qué `thread_local!` y no un recurso (R-10): las retrollamadas de JS no son
//! métodos de nadie y no pueden alcanzar la ECS. Dejan su rastro en estas celdas y
//! un sistema de Bevy las recoge en el siguiente fotograma. Con UNA excepción: el
//! guardado de emergencia al ocultarse la página NO puede esperar al siguiente
//! fotograma (el navegador pausa `requestAnimationFrame` en una pestaña oculta y
//! no habrá más), así que lo envía el propio manejador con la petición que un
//! sistema dejó preparada (`HideSlot`).
//!
//! Los cierres se `forget`ean a propósito, como en `file_io::platform::open_bytes`:
//! viven tanto como la página y soltarlos dejaría al DOM con un puntero muerto.

use super::web::WebBackend;
use super::{ReqId, StoreRequest};
use crate::web_tabs::{HideSlot, PageEvents};
use js_sys::Reflect;
use std::cell::{Cell, RefCell};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::BroadcastChannel;

/// El canal de avisos entre pestañas del mismo origen.
pub const CHANNEL_NAME: &str = "origami-projects";

type Hide = (ReqId, StoreRequest);

thread_local! {
    static EVENTS: Cell<PageEvents> = const { Cell::new(PageEvents { remote_change: false, became_visible: false }) };
    static HIDE: RefCell<HideSlot<Hide>> = RefCell::default();
    static BACKEND: RefCell<Option<WebBackend>> = const { RefCell::new(None) };
    static CHANNEL: RefCell<Option<BroadcastChannel>> = const { RefCell::new(None) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

fn update_events(f: impl FnOnce(&mut PageEvents)) {
    EVENTS.with(|cell| {
        let mut events = cell.get();
        f(&mut events);
        cell.set(events);
    });
}

/// Engancha los manejadores (una sola vez) y recuerda el backend al que enviar.
pub fn install(backend: WebBackend) {
    BACKEND.with(|b| *b.borrow_mut() = Some(backend));
    if INSTALLED.with(|i| i.replace(true)) {
        return;
    }
    let Some(window) = web_sys::window() else { return };
    let listen = |target: &web_sys::EventTarget, event: &str, f: Box<dyn FnMut(JsValue)>| {
        let closure = Closure::wrap(f);
        let _ = target.add_event_listener_with_callback(event, closure.as_ref().unchecked_ref());
        closure.forget();
    };
    if let Some(document) = window.document() {
        let doc = document.clone();
        listen(
            document.as_ref(),
            "visibilitychange",
            Box::new(move |_| {
                let hidden = Reflect::get(&doc, &JsValue::from_str("hidden"))
                    .ok()
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if hidden {
                    fire_hide();
                } else {
                    update_events(|e| e.became_visible = true);
                }
            }),
        );
    }
    listen(window.as_ref(), "focus", Box::new(|_| update_events(|e| e.became_visible = true)));
    listen(window.as_ref(), "pagehide", Box::new(|_| fire_hide()));
    if let Ok(channel) = BroadcastChannel::new(CHANNEL_NAME) {
        listen(
            channel.as_ref(),
            "message",
            Box::new(|_| update_events(|e| e.remote_change = true)),
        );
        CHANNEL.with(|c| *c.borrow_mut() = Some(channel));
    }
}

/// Avisa a las demás pestañas de que algún proyecto cambió.
pub fn notify_catalog_changed() {
    CHANNEL.with(|c| {
        if let Some(channel) = c.borrow().as_ref() {
            let _ = channel.post_message(&JsValue::from_str("changed"));
        }
    });
}

/// La página se oculta o se cierra: envía el guardado de emergencia, si hay.
fn fire_hide() {
    HIDE.with(|slot| {
        slot.borrow_mut().fire(|(id, request)| {
            BACKEND.with(|b| {
                if let Some(backend) = b.borrow().as_ref() {
                    backend.submit(*id, request.clone());
                }
            });
        });
    });
}

/// Lo que pasó en la página desde la última vez que se miró.
pub fn take_events() -> PageEvents {
    EVENTS.with(|cell| cell.replace(PageEvents::default()))
}

/// Deja preparado el guardado de emergencia (o lo vacía con `None`). El id de
/// respuesta se reserva UNA vez por petición preparada: `reserve` solo se llama si
/// no había ya una.
pub fn arm_hide(request: Option<StoreRequest>, reserve: impl FnOnce() -> ReqId) {
    HIDE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let armed = match request {
            Some(request) => {
                let id = slot.armed().map(|(id, _)| *id).unwrap_or_else(reserve);
                Some((id, request))
            }
            None => None,
        };
        slot.arm(armed);
    });
}

/// ¿Lo preparado ahora coincide con lo que `is_current` dice? Sin copiar nada.
pub fn armed_is_current(is_current: impl FnOnce(&StoreRequest) -> bool) -> bool {
    HIDE.with(|slot| slot.borrow().armed().is_some_and(|(_, request)| is_current(request)))
}

/// ¿Hay algo preparado ahora mismo?
pub fn hide_is_armed() -> bool {
    HIDE.with(|slot| slot.borrow().is_armed())
}

/// El guardado de emergencia que ya salió y la sesión aún no conoce.
pub fn take_fired_hide() -> Option<Hide> {
    HIDE.with(|slot| slot.borrow_mut().take_fired())
}
