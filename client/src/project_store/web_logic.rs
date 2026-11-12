//! La LÓGICA del backend del navegador, sin una sola llamada a `web-sys`.
//!
//! No hay runner wasm en el CI, así que todo lo que pueda decidirse sin el
//! navegador vive aquí y se prueba en nativo: la cola FIFO que atiende una
//! petición cada vez, el mapeo de `DOMException` a `VfsError`, la elección entre
//! OPFS y el modo memoria, cuándo pedir `persist()` y cuándo estimar la cuota, y
//! qué aviso enseñar. El módulo `web` (solo wasm32) es la parte fina que llama al
//! navegador y consume estas funciones.
//!
//! Analogía de obra: aquí está el cuaderno de obra y el plan de turnos; en `web`
//! están los operarios, que solo ejecutan lo que el cuaderno dice.

use super::service::follow_up;
use super::{ReqId, StoreEnvelope, StoreReply, StoreRequest};
use project_store::{quota_alarm, Durability, PersistTrigger, ProjectId, StoreError, VfsError};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Errores del navegador → errores del puerto
// ---------------------------------------------------------------------------

/// Traduce una `DOMException` (su `name` y `message`) al error del puerto `Vfs`.
///
/// - `NotFoundError` ⇒ `NotFound` (el archivo o la carpeta no existe).
/// - `QuotaExceededError` ⇒ `QuotaExceeded`. Algunos navegadores lo dan con otro
///   nombre y «quota» en el mensaje: también cuenta.
/// - `NotAllowedError`/`SecurityError` ⇒ `PermissionDenied` (permisos o modo
///   privado que veta el almacén).
/// - Lo demás ⇒ `Io` con nombre y mensaje, para el «Detalles» de la interfaz.
pub fn map_dom_error(name: &str, message: &str) -> VfsError {
    match name {
        "NotFoundError" => VfsError::NotFound,
        "QuotaExceededError" => VfsError::QuotaExceeded,
        "NotAllowedError" | "SecurityError" => VfsError::PermissionDenied,
        "NoModificationAllowedError" | "InvalidStateError" => VfsError::Busy,
        _ if message.to_lowercase().contains("quota") => VfsError::QuotaExceeded,
        _ => VfsError::Io(format!("{name}: {message}")),
    }
}

// ---------------------------------------------------------------------------
// Qué almacén usar
// ---------------------------------------------------------------------------

/// Lo que el navegador ofrece, detectado sin abrir nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// `navigator.storage.getDirectory` existe (OPFS).
    pub has_directory: bool,
    /// `FileSystemFileHandle.prototype.createWritable` existe (Safari lo trae
    /// desde la 26; sin él no hay escritura atómica).
    pub has_create_writable: bool,
}

/// El almacén que se usará.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendChoice {
    Opfs,
    /// Sin OPFS utilizable: el gestor funciona en memoria y avisa en rojo.
    Memory {
        reason: String,
    },
}

/// Elige el almacén. Sin las dos capacidades NO se intenta OPFS: una escritura
/// sin `createWritable` no sería atómica y un corte dejaría el proyecto a medias.
pub fn choose_backend(caps: &Capabilities) -> BackendChoice {
    if !caps.has_directory {
        return BackendChoice::Memory {
            reason: "el navegador no ofrece el almacenamiento privado de archivos (OPFS)".into(),
        };
    }
    if !caps.has_create_writable {
        return BackendChoice::Memory {
            reason:
                "el navegador no puede escribir archivos de forma atómica (falta createWritable)"
                    .into(),
        };
    }
    BackendChoice::Opfs
}

/// El modo memoria que resulta de que abrir OPFS fallara (modo privado, permisos).
pub fn memory_after_open_failure(error: &VfsError) -> BackendChoice {
    BackendChoice::Memory { reason: format!("no se pudo abrir el almacén del navegador: {error}") }
}

// ---------------------------------------------------------------------------
// Estado visible del almacenamiento
// ---------------------------------------------------------------------------

/// En qué almacén está trabajando la web.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageMode {
    /// Aún se está comprobando qué ofrece el navegador.
    Probing,
    Opfs,
    Memory {
        reason: String,
    },
}

/// Lo que la interfaz necesita saber del almacenamiento del navegador.
#[derive(Debug, Clone, PartialEq)]
pub struct WebStorageStatus {
    pub mode: StorageMode,
    /// `None` hasta que el navegador contesta a `persisted()`.
    pub durability: Option<Durability>,
    /// Se superó el 80 % de la cuota (PS-SIZE-1).
    pub quota_alarm: bool,
    /// Se pidió `persist()` y el navegador aún no contestó (Firefox espera al
    /// usuario): no es momento de avisar de que no está concedido.
    pub persist_pending: bool,
    /// Desde cuándo (ms) espera `persist()`; solo tiene valor mientras `persist_pending`.
    pub persist_started_ms: Option<i64>,
}

impl Default for WebStorageStatus {
    fn default() -> Self {
        WebStorageStatus {
            mode: StorageMode::Probing,
            durability: None,
            quota_alarm: false,
            persist_pending: false,
            persist_started_ms: None,
        }
    }
}

/// Gravedad de un aviso de almacenamiento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerLevel {
    Error,
    Warning,
}

/// Un aviso permanente sobre el almacenamiento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageBanner {
    pub level: BannerLevel,
    pub text: &'static str,
    /// La causa técnica, tras «Detalles».
    pub detail: Option<String>,
}

/// El aviso que toca enseñar, si toca. El modo memoria manda sobre la cuota: sin
/// almacén no hay espacio que vigilar.
pub fn banner_for(status: &WebStorageStatus) -> Option<StorageBanner> {
    match &status.mode {
        StorageMode::Memory { reason } => Some(StorageBanner {
            level: BannerLevel::Error,
            text: "Tu navegador no permite guardar proyectos: exporta tu trabajo",
            detail: Some(reason.clone()),
        }),
        _ if status.quota_alarm => Some(StorageBanner {
            level: BannerLevel::Warning,
            text: "Queda poco espacio en el navegador: exporta tus proyectos a archivos y \
                   elimina los que no uses",
            detail: None,
        }),
        _ => None,
    }
}

/// Cuánto se espera a que `persist()` resuelva antes de dejar de considerarlo pendiente.
/// Firefox espera al usuario (puede ignorar el diálogo); pasado este tiempo el aviso
/// único puede salir igualmente (S6). Si `persist()` contesta más tarde, se aplica.
pub const PERSIST_WAIT_TIMEOUT_MS: i64 = 30_000;

/// Anota que se pide `persist()` ahora.
pub fn begin_persist_wait(status: &mut WebStorageStatus, now_ms: i64) {
    status.persist_pending = true;
    status.persist_started_ms = Some(now_ms);
}

/// `persist()` contestó (o falló): ya no se espera.
pub fn end_persist_wait(status: &mut WebStorageStatus) {
    status.persist_pending = false;
    status.persist_started_ms = None;
}

/// Si la espera de `persist()` pasó el tope, deja de estar pendiente. Un reloj que
/// retrocede no la expira (se espera de más antes que avisar de menos).
pub fn expire_persist_wait(status: &mut WebStorageStatus, now_ms: i64) {
    let Some(started) = status.persist_started_ms else { return };
    if status.persist_pending && now_ms >= started && now_ms - started >= PERSIST_WAIT_TIMEOUT_MS {
        end_persist_wait(status);
    }
}

// ---------------------------------------------------------------------------
// Cuándo pedir `persist()` y cuándo estimar la cuota
// ---------------------------------------------------------------------------

/// Lo que ESTA petición sería, si sale bien, para pedir `persist()`: se calcula
/// ANTES de ejecutarla (la petición se consume al atenderla y un `Save` lleva el
/// documento entero: no se clona solo para esto).
pub fn persist_candidate(request: &StoreRequest) -> Option<PersistTrigger> {
    match request {
        StoreRequest::Create { .. } | StoreRequest::Import { .. } => {
            Some(PersistTrigger::FirstProject)
        }
        StoreRequest::Save { .. } => Some(PersistTrigger::FirstSave),
        _ => None,
    }
}

/// ¿Esta respuesta es el momento de pedir `persist()`? Cuando ya hay algo que
/// proteger: se creó o importó un proyecto, o se guardó uno, y salió bien.
pub fn persist_trigger(
    request: &StoreRequest,
    result: &Result<StoreReply, StoreError>,
) -> Option<PersistTrigger> {
    if result.is_err() {
        return None;
    }
    persist_candidate(request)
}

/// Limita lo a menudo que se consulta `estimate()` (cuesta una ida y vuelta al
/// navegador y los guardados llegan cada 20 s).
#[derive(Debug, Clone, Copy)]
pub struct Throttle {
    every_ms: i64,
    last: Option<i64>,
}

impl Throttle {
    pub fn new(every_ms: i64) -> Self {
        Throttle { every_ms, last: None }
    }

    /// ¿Toca? La primera vez siempre; después, pasado el intervalo. Un reloj que
    /// retrocede cuenta como «toca» (mejor consultar de más que no avisar).
    pub fn due(&mut self, now_ms: i64) -> bool {
        let due = match self.last {
            None => true,
            Some(last) => now_ms < last || now_ms - last >= self.every_ms,
        };
        if due {
            self.last = Some(now_ms);
        }
        due
    }

    /// Fuerza que la próxima consulta toque (p. ej. tras un `QuotaExceeded`).
    pub fn reset(&mut self) {
        self.last = None;
    }
}

/// Cada cuánto se consulta la cuota como mucho.
pub const QUOTA_CHECK_EVERY_MS: i64 = 60_000;

/// Aplica una lectura de `estimate()` al estado.
pub fn apply_estimate(status: &mut WebStorageStatus, usage: Option<f64>, quota: Option<f64>) {
    status.quota_alarm = quota_alarm(usage, quota);
}

// ---------------------------------------------------------------------------
// La cola FIFO
// ---------------------------------------------------------------------------

type Job = (ReqId, StoreRequest);

/// La cola de peticiones del backend del navegador.
///
/// El navegador no tiene hilos como el escritorio, pero el almacén exige lo
/// mismo: UNA petición en vuelo cada vez, en orden de llegada (dos escrituras
/// solapadas del mismo proyecto serían un desastre). La cola lo garantiza con un
/// único «conductor» que va sacando trabajo y esperando a cada uno.
///
/// Hasta que el almacén está listo (se está comprobando qué ofrece el navegador)
/// las peticiones esperan, sin perderse.
#[derive(Debug, Default)]
pub struct WebQueue {
    items: VecDeque<Job>,
    ready: bool,
    driver: bool,
}

impl WebQueue {
    pub fn new() -> Self {
        WebQueue::default()
    }

    /// Encola. Devuelve `true` si quien llama debe LANZAR el conductor (está listo,
    /// no hay otro y hay trabajo).
    pub fn enqueue(&mut self, id: ReqId, request: StoreRequest) -> bool {
        self.items.push_back((id, request));
        self.claim_driver()
    }

    /// El almacén ya está listo. Devuelve `true` si hay trabajo esperando y hay que
    /// lanzar el conductor.
    pub fn set_ready(&mut self) -> bool {
        self.ready = true;
        self.claim_driver()
    }

    fn claim_driver(&mut self) -> bool {
        if self.ready && !self.driver && !self.items.is_empty() {
            self.driver = true;
            true
        } else {
            false
        }
    }

    /// Lo siguiente que debe atender el conductor. Si no queda nada, el conductor se
    /// da de baja EN EL MISMO PASO (un solo hilo: ninguna petición nueva puede
    /// colarse entre «no hay nada» y «me voy»).
    pub fn next_or_release(&mut self) -> Option<Job> {
        let next = self.items.pop_front();
        if next.is_none() {
            self.driver = false;
        }
        next
    }

    /// Trabajo de segundo plano que va DELANTE de lo que ya espera (persistir los
    /// `meta.json` reconstruidos justo después del `List` que los encontró).
    pub fn push_front_background(&mut self, request: StoreRequest) {
        self.items.push_front((ReqId::BACKGROUND, request));
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Las respuestas listas para que `poll_store_replies` las recoja.
pub type Replies = Rc<RefCell<VecDeque<StoreEnvelope>>>;

/// El conductor: atiende la cola de una petición en una, esperando a cada una
/// antes de sacar la siguiente. `handle` es el servicio real; aquí no sabe de
/// navegadores, así que se prueba en nativo con un ejecutor manual.
pub async fn drive<H, Fut>(queue: Rc<RefCell<WebQueue>>, replies: Replies, handle: H)
where
    H: Fn(StoreRequest) -> Fut,
    Fut: Future<Output = Result<StoreReply, StoreError>>,
{
    loop {
        let next = queue.borrow_mut().next_or_release();
        let Some((id, request)) = next else { return };
        let result = handle(request).await;
        let extra = follow_up(&result);
        replies.borrow_mut().push_back(StoreEnvelope { id, result });
        if let Some(extra) = extra {
            queue.borrow_mut().push_front_background(extra);
        }
    }
}

// ---------------------------------------------------------------------------
// Importar varios archivos desde el selector del navegador
// ---------------------------------------------------------------------------

/// Junta los archivos de UNA selección: el navegador los lee de uno en uno y la
/// importación necesita el lote completo (para avisar una sola vez). Entrega el
/// lote cuando llega el último, sea cual sea el orden de llegada.
#[derive(Debug)]
pub struct BatchCollector<T> {
    expected: usize,
    slots: Vec<Option<T>>,
}

impl<T> BatchCollector<T> {
    pub fn new(expected: usize) -> Self {
        BatchCollector { expected, slots: (0..expected).map(|_| None).collect() }
    }

    /// Anota el archivo `index`. Devuelve el lote entero, EN EL ORDEN DE LA
    /// SELECCIÓN, cuando ya están todos. Un índice fuera de rango o repetido se
    /// ignora.
    pub fn put(&mut self, index: usize, item: T) -> Option<Vec<T>> {
        let slot = self.slots.get_mut(index)?;
        if slot.is_some() {
            return None;
        }
        *slot = Some(item);
        if self.slots.iter().filter(|s| s.is_some()).count() == self.expected {
            Some(self.slots.iter_mut().filter_map(Option::take).collect())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests;

// ---------------------------------------------------------------------------
// Web Locks: nombres, quién tiene qué y la caché de `locks.query()`
// ---------------------------------------------------------------------------

/// Prefijo de los bloqueos de ESTA aplicación en `navigator.locks` (el origen se
/// comparte con otras páginas del ADR-0010: no se pisan nombres ajenos).
pub const LOCK_PREFIX: &str = "origami-projects/";

/// El nombre del Web Lock de un proyecto.
pub fn lock_name(id: ProjectId) -> String {
    format!("{LOCK_PREFIX}{}", id.as_dir_name())
}

/// El proyecto al que pertenece un bloqueo, si es de los nuestros.
pub fn project_of_lock(name: &str) -> Option<ProjectId> {
    ProjectId::parse(name.strip_prefix(LOCK_PREFIX)?).ok()
}

/// ¿Lo tiene OTRA pestaña? `held` son los nombres que `locks.query()` dice
/// tomados (de todas las pestañas, también la nuestra); `mine`, los que esta
/// pestaña tiene. Ocupado = alguien lo tiene Y no somos nosotros.
pub fn locked_elsewhere(held: &[String], mine: &HashSet<ProjectId>, id: ProjectId) -> bool {
    !mine.contains(&id) && held.iter().any(|name| project_of_lock(name) == Some(id))
}

/// El resultado de la última `locks.query()`, reutilizable un instante: la lista
/// pregunta por cada proyecto y 200 consultas al navegador serían absurdas.
#[derive(Debug, Clone, Default)]
pub struct HeldSnapshot {
    at_ms: Option<i64>,
    names: Vec<String>,
}

/// Cuánto vale una consulta de bloqueos ya hecha.
pub const HELD_TTL_MS: i64 = 500;

impl HeldSnapshot {
    pub fn store(&mut self, now_ms: i64, names: Vec<String>) {
        self.at_ms = Some(now_ms);
        self.names = names;
    }

    /// Los nombres, si la consulta es reciente; `None` ⇒ hay que preguntar.
    pub fn fresh(&self, now_ms: i64) -> Option<&[String]> {
        let at = self.at_ms?;
        (now_ms >= at && now_ms - at < HELD_TTL_MS).then_some(self.names.as_slice())
    }

    /// Olvida la consulta (se acaba de tomar o soltar un bloqueo propio).
    pub fn invalidate(&mut self) {
        self.at_ms = None;
        self.names.clear();
    }
}

// ---------------------------------------------------------------------------
// Avisos entre pestañas
// ---------------------------------------------------------------------------

/// ¿Esta petición, si sale bien, cambia lo que OTRA pestaña ve en su lista
/// (proyectos, nombres, fechas, papelera o la insignia «Abierto en otra
/// pestaña»)? Si sí, se avisa por `BroadcastChannel` (PM-TABS-1). Lo que solo
/// LEE, las miniaturas, la sesión y las preferencias propias no avisan: sería
/// ruido que provocaría listados inútiles en todas las pestañas.
pub fn is_catalog_change(request: &StoreRequest) -> bool {
    matches!(
        request,
        StoreRequest::Create { .. }
            | StoreRequest::Save { .. }
            | StoreRequest::Rename { .. }
            | StoreRequest::Trash { .. }
            | StoreRequest::Restore { .. }
            | StoreRequest::Purge { .. }
            | StoreRequest::PurgeExpired
            | StoreRequest::Import { .. }
            | StoreRequest::MigrateLegacy { .. }
            | StoreRequest::Acquire { .. }
            | StoreRequest::Release { .. }
    )
}
