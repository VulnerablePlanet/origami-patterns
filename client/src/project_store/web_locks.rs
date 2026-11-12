//! Bloqueo de edición por proyecto en el NAVEGADOR: Web Locks (PS-LOCK-1, web).
//!
//! `navigator.locks.request(nombre, {ifAvailable: true}, callback)` da exclusión
//! entre pestañas del mismo origen, y el navegador lo suelta SOLO si la pestaña
//! muere (igual que `File::try_lock` en escritorio). El bloqueo vive mientras la
//! promesa que devuelve el callback siga pendiente: aquí esa promesa se crea al
//! tomarlo y su `resolve` se guarda en un `thread_local!` (R-10: es estado de JS que
//! no puede colgar de un recurso porque lo alcanzan retrollamadas) hasta `release`.
//!
//! Todo por `Reflect`: las bindings tipadas de `LockManager` de `web-sys` son
//! inestables (`web_sys_unstable_apis`) y no se quiere ese cfg en el árbol.
//!
//! Sin `navigator.locks` (contexto inseguro, navegador antiguo) se DEGRADA a
//! `MemLocks`: bloqueo solo entre las instancias de ESTA pestaña, es decir, ninguno
//! entre pestañas. No es peligroso: el guardado comprueba la huella y la pestaña
//! que va por detrás recibe `Conflict` (ver la prueba `two_stores`).
//!
//! Esto es un adaptador FINO: las decisiones (nombres, quién tiene qué, caché de
//! `query()`) están en `web_logic` y se prueban en nativo.

use super::web_logic::{lock_name, locked_elsewhere, HeldSnapshot};
use js_sys::{Array, Function, Object, Promise, Reflect};
use project_store::{Locks, MemLocks, ProjectId, StoreError};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

thread_local! {
    /// Los bloqueos que TIENE esta pestaña: su `resolve` los suelta.
    static HELD: RefCell<HashMap<ProjectId, Function>> = RefCell::default();
    /// La última `locks.query()`.
    static SNAPSHOT: RefCell<HeldSnapshot> = RefCell::default();
}

/// Quien aparece como titular cuando el navegador no dice quién es.
const OTHER_TAB: &str = "otra pestaña";

fn now_ms() -> i64 {
    js_sys::Date::now() as i64
}

/// `navigator.locks`, si el navegador lo ofrece y es usable.
fn manager() -> Option<JsValue> {
    let navigator = web_sys::window()?.navigator();
    let locks = Reflect::get(&navigator, &JsValue::from_str("locks")).ok()?;
    let has_request = locks.is_object()
        && Reflect::get(&locks, &JsValue::from_str("request")).is_ok_and(|f| f.is_function());
    has_request.then_some(locks)
}

fn call_method(target: &JsValue, name: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let function: Function = Reflect::get(target, &JsValue::from_str(name))?.dyn_into()?;
    let array = Array::new();
    for arg in args {
        array.push(arg);
    }
    Reflect::apply(&function, target, &array)
}

/// Los nombres que `locks.query()` dice tomados (de todas las pestañas).
async fn query_held(locks: &JsValue) -> Option<Vec<String>> {
    let promise: Promise = call_method(locks, "query", &[]).ok()?.dyn_into().ok()?;
    let state = JsFuture::from(promise).await.ok()?;
    let held = Reflect::get(&state, &JsValue::from_str("held")).ok()?;
    let held: Array = held.dyn_into().ok()?;
    Some(
        held.iter()
            .filter_map(|lock| {
                Reflect::get(&lock, &JsValue::from_str("name")).ok().and_then(|n| n.as_string())
            })
            .collect(),
    )
}

/// Los bloqueos de edición del navegador (o, sin Web Locks, solo los de la pestaña).
pub struct WebLocks {
    fallback: MemLocks,
}

impl WebLocks {
    pub fn new() -> Self {
        WebLocks { fallback: MemLocks::new("web") }
    }

    /// Pide el bloqueo con `ifAvailable`. `Some(true)` = concedido (y retenido),
    /// `Some(false)` = otra pestaña lo tiene, `None` = la llamada falló.
    async fn request(locks: &JsValue, id: ProjectId) -> Option<bool> {
        let outcome = Promise::new(&mut |resolve: Function, reject: Function| {
            let callback = Closure::once_into_js(move |lock: JsValue| -> Promise {
                if lock.is_null() || lock.is_undefined() {
                    let _ = resolve.call1(&JsValue::NULL, &JsValue::FALSE);
                    return Promise::resolve(&JsValue::UNDEFINED);
                }
                // Concedido: la promesa que devolvemos mantiene el bloqueo hasta
                // que `release` llame a su `resolve`.
                Promise::new(&mut |release: Function, _reject: Function| {
                    HELD.with(|held| held.borrow_mut().insert(id, release));
                    let _ = resolve.call1(&JsValue::NULL, &JsValue::TRUE);
                })
            });
            let options = Object::new();
            let _ = Reflect::set(&options, &"ifAvailable".into(), &JsValue::TRUE);
            let called = call_method(
                locks,
                "request",
                &[JsValue::from_str(&lock_name(id)), options.into(), callback],
            );
            if called.is_err() {
                // `request` lanzó (p. ej. contexto inseguro): se avisa con `undefined`.
                let _ = reject.call1(&JsValue::NULL, &JsValue::UNDEFINED);
            }
        });
        JsFuture::from(outcome).await.ok()?.as_bool()
    }
}

impl Default for WebLocks {
    fn default() -> Self {
        WebLocks::new()
    }
}

impl Locks for WebLocks {
    async fn acquire(&self, id: ProjectId) -> Result<(), StoreError> {
        let Some(locks) = manager() else { return self.fallback.acquire(id).await };
        if HELD.with(|held| held.borrow().contains_key(&id)) {
            return Ok(()); // idempotente: ya es mío
        }
        let granted = Self::request(&locks, id).await;
        SNAPSHOT.with(|s| s.borrow_mut().invalidate());
        match granted {
            Some(true) => Ok(()),
            Some(false) => Err(StoreError::Locked { holder: OTHER_TAB.to_string() }),
            // La llamada falló: sin Web Locks utilizables, se degrada.
            None => self.fallback.acquire(id).await,
        }
    }

    async fn release(&self, id: ProjectId) {
        let resolver = HELD.with(|held| held.borrow_mut().remove(&id));
        match resolver {
            Some(resolve) => {
                let _ = resolve.call0(&JsValue::NULL);
                SNAPSHOT.with(|s| s.borrow_mut().invalidate());
            }
            None => self.fallback.release(id).await,
        }
    }

    async fn is_locked_elsewhere(&self, id: ProjectId) -> bool {
        let Some(locks) = manager() else { return self.fallback.is_locked_elsewhere(id).await };
        let now = now_ms();
        let cached = SNAPSHOT.with(|s| s.borrow().fresh(now).map(<[String]>::to_vec));
        let names = match cached {
            Some(names) => names,
            None => {
                let Some(names) = query_held(&locks).await else { return false };
                SNAPSHOT.with(|s| s.borrow_mut().store(now, names.clone()));
                names
            }
        };
        let mine: HashSet<ProjectId> = HELD.with(|held| held.borrow().keys().copied().collect());
        locked_elsewhere(&names, &mine, id)
    }
}
