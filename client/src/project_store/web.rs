//! Backend del NAVEGADOR (solo wasm32): el almacén de proyectos sobre OPFS.
//!
//! OPFS (`navigator.storage.getDirectory()`) es el sistema de archivos PRIVADO de
//! cada origen: sin diálogos, sin rutas del usuario, asíncrono. Este módulo es la
//! parte FINA que llama a `web-sys`; las decisiones (qué almacén, cuándo pedir
//! `persist()`, orden de las peticiones, errores) viven en `web_logic`, que se
//! prueba en nativo.
//!
//! - [`OpfsVfs`] implementa el puerto `Vfs` de `project-store` (siete primitivas).
//! - [`WebBackend`] atiende las peticiones del cliente con UNA cola FIFO y un
//!   único conductor `spawn_local` (equivalente al hilo del escritorio).
//!
//! Estado JS: `StoreClientRes` es un recurso NO-`Send` (NonSend), así que los
//! manejadores de OPFS (`!Send`) cuelgan de él sin `thread_local!` (R-10 se
//! cumple por construcción). El `thread_local!` queda reservado para L21, donde
//! habrá retrollamadas de JS (Web Locks, BroadcastChannel) que no pueden ser
//! métodos de un recurso.
//!
//! Escritura atómica (PS-ATOM-2): `createWritable()` escribe en un archivo de
//! intercambio y el contenido SOLO se confirma al `close()`. Si algo falla antes,
//! `abort()` y el archivo anterior queda íntegro. Si el archivo era NUEVO, se
//! borra (`getFileHandle(create)` lo había creado vacío): un proyecto a medias
//! sería peor que ninguno.
//!
//! Cómo pasar la batería de contrato en un navegador (no hay runner wasm en el
//! CI): ver la nota al final de este archivo.

use super::env::{SystemClock, UuidIds};
use super::service::StoreService;
use super::web_locks::WebLocks;
use super::web_logic::{
    apply_estimate, begin_persist_wait, choose_backend, drive, end_persist_wait,
    expire_persist_wait, is_catalog_change, map_dom_error, memory_after_open_failure,
    persist_candidate, BackendChoice, Capabilities, Replies, StorageMode, Throttle, WebQueue,
    WebStorageStatus, QUOTA_CHECK_EVERY_MS,
};
use super::{ReqId, StoreEnvelope, StoreReply, StoreRequest};
use js_sys::{Reflect, Uint8Array};
use project_store::{
    Clock, DirEntry, Durability, MemLocks, MemVfs, PersistPolicy, StoreError, UtcMillis, VPath,
    Vfs, VfsError,
};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{
    FileSystemDirectoryHandle, FileSystemFileHandle, FileSystemGetDirectoryOptions,
    FileSystemGetFileOptions, FileSystemHandle, FileSystemHandleKind, FileSystemRemoveOptions,
    FileSystemWritableFileStream, StorageManager,
};

// ---------------------------------------------------------------------------
// Errores de JS
// ---------------------------------------------------------------------------

/// `name` y `message` de lo que rechazó una promesa (una `DOMException` casi siempre).
fn error_parts(error: &JsValue) -> (String, String) {
    let text =
        |key: &str| Reflect::get(error, &JsValue::from_str(key)).ok().and_then(|v| v.as_string());
    let name = text("name").unwrap_or_default();
    let message = text("message").or_else(|| error.as_string()).unwrap_or_default();
    (name, message)
}

fn dom_error(error: JsValue) -> VfsError {
    let (name, message) = error_parts(&error);
    map_dom_error(&name, &message)
}

/// ¿El nombre existe pero es de otro tipo (archivo donde se pedía carpeta o al revés)?
fn is_type_mismatch(error: &JsValue) -> bool {
    error_parts(error).0 == "TypeMismatchError"
}

fn is_not_found(error: &JsValue) -> bool {
    error_parts(error).0 == "NotFoundError"
}

async fn await_promise(promise: js_sys::Promise) -> Result<JsValue, JsValue> {
    JsFuture::from(promise).await
}

// ---------------------------------------------------------------------------
// OpfsVfs
// ---------------------------------------------------------------------------

/// El puerto de archivos sobre OPFS, con raíz en `base` (p. ej.
/// `origami-patterns/proyectos`). La raíz del almacén (`VPath::root()`) es esa
/// carpeta; el prefijo propio importa porque el ADR-0010 sirve shell y editor
/// desde un origen único.
#[derive(Clone)]
pub struct OpfsVfs {
    base: Vec<String>,
    root: Rc<RefCell<Option<FileSystemDirectoryHandle>>>,
}

impl OpfsVfs {
    pub fn new(base: &[&str]) -> Self {
        OpfsVfs { base: base.iter().map(|s| (*s).to_string()).collect(), root: Rc::default() }
    }

    /// Donde viven los proyectos del usuario.
    pub fn app_default() -> Self {
        OpfsVfs::new(&["origami-patterns", "proyectos"])
    }

    fn storage() -> Result<StorageManager, VfsError> {
        let window = web_sys::window().ok_or_else(|| VfsError::Io("sin window".into()))?;
        let navigator = window.navigator();
        let storage = Reflect::get(&navigator, &JsValue::from_str("storage"))
            .map_err(|_| VfsError::Io("sin navigator.storage".into()))?;
        storage
            .dyn_into::<StorageManager>()
            .map_err(|_| VfsError::Io("el navegador no ofrece navigator.storage".into()))
    }

    /// La raíz privada del origen (se pide una vez y se guarda).
    async fn origin_root(&self) -> Result<FileSystemDirectoryHandle, VfsError> {
        if let Some(handle) = self.root.borrow().clone() {
            return Ok(handle);
        }
        let handle = await_promise(Self::storage()?.get_directory())
            .await
            .map_err(dom_error)?
            .dyn_into::<FileSystemDirectoryHandle>()
            .map_err(|_| VfsError::Io("getDirectory no devolvió una carpeta".into()))?;
        *self.root.borrow_mut() = Some(handle.clone());
        Ok(handle)
    }

    async fn sub_dir(
        parent: &FileSystemDirectoryHandle,
        name: &str,
        create: bool,
    ) -> Result<FileSystemDirectoryHandle, JsValue> {
        let options = FileSystemGetDirectoryOptions::new();
        options.set_create(create);
        await_promise(parent.get_directory_handle_with_options(name, &options))
            .await?
            .dyn_into::<FileSystemDirectoryHandle>()
            .map_err(|_| JsValue::from_str("no es una carpeta"))
    }

    /// La carpeta base (se crea si no existe: es la raíz del almacén).
    pub async fn base_dir(&self) -> Result<FileSystemDirectoryHandle, VfsError> {
        let mut dir = self.origin_root().await?;
        for name in &self.base {
            dir = Self::sub_dir(&dir, name, true).await.map_err(dom_error)?;
        }
        Ok(dir)
    }

    /// La carpeta `segments` bajo la base. `create` crea las que falten.
    async fn dir_at(
        &self,
        segments: &[project_store::Segment],
        create: bool,
    ) -> Result<FileSystemDirectoryHandle, VfsError> {
        let mut dir = self.base_dir().await?;
        for segment in segments {
            dir = Self::sub_dir(&dir, segment.as_str(), create).await.map_err(dom_error)?;
        }
        Ok(dir)
    }

    /// La carpeta que contiene `path`.
    async fn parent_of(&self, path: &VPath) -> Result<FileSystemDirectoryHandle, VfsError> {
        let segments = path.segments();
        let parent = &segments[..segments.len().saturating_sub(1)];
        self.dir_at(parent, false).await
    }

    async fn file_handle(
        dir: &FileSystemDirectoryHandle,
        name: &str,
        create: bool,
    ) -> Result<FileSystemFileHandle, JsValue> {
        let options = FileSystemGetFileOptions::new();
        options.set_create(create);
        await_promise(dir.get_file_handle_with_options(name, &options))
            .await?
            .dyn_into::<FileSystemFileHandle>()
            .map_err(|_| JsValue::from_str("no es un archivo"))
    }

    /// Escribe `bytes` y los confirma con `close()`; con cualquier fallo, `abort()`.
    async fn write_all(handle: &FileSystemFileHandle, bytes: &[u8]) -> Result<(), VfsError> {
        let stream = await_promise(handle.create_writable())
            .await
            .map_err(dom_error)?
            .dyn_into::<FileSystemWritableFileStream>()
            .map_err(|_| VfsError::Io("createWritable no devolvió un flujo".into()))?;
        let written = match stream.write_with_u8_array(bytes) {
            Ok(promise) => await_promise(promise).await.map(drop).map_err(dom_error),
            Err(e) => Err(dom_error(e)),
        };
        match written {
            Ok(()) => await_promise(stream.close()).await.map(drop).map_err(dom_error),
            Err(e) => {
                // Descarta el archivo de intercambio: el contenido anterior sigue íntegro.
                let _ = await_promise(stream.abort()).await;
                Err(e)
            }
        }
    }
}

impl Vfs for OpfsVfs {
    async fn read(&self, path: &VPath) -> Result<Option<Vec<u8>>, VfsError> {
        let Some(name) = path.file_name() else {
            return Err(VfsError::Io("la raíz no es un archivo".into()));
        };
        let dir = match self.parent_of(path).await {
            Ok(dir) => dir,
            Err(VfsError::NotFound) => return Ok(None),
            Err(e) => return Err(e),
        };
        let handle = match Self::file_handle(&dir, name, false).await {
            Ok(handle) => handle,
            Err(e) if is_not_found(&e) => return Ok(None),
            Err(e) => return Err(dom_error(e)),
        };
        let file = await_promise(handle.get_file())
            .await
            .map_err(dom_error)?
            .dyn_into::<web_sys::File>()
            .map_err(|_| VfsError::Io("getFile no devolvió un archivo".into()))?;
        let buffer = await_promise(file.array_buffer()).await.map_err(dom_error)?;
        Ok(Some(Uint8Array::new(&buffer).to_vec()))
    }

    async fn write_atomic(&self, path: &VPath, bytes: &[u8]) -> Result<(), VfsError> {
        let Some(name) = path.file_name() else {
            return Err(VfsError::Io("la raíz no es un archivo".into()));
        };
        let dir = self.parent_of(path).await?;
        let (handle, created) = match Self::file_handle(&dir, name, false).await {
            Ok(handle) => (handle, false),
            // Un archivo NUEVO solo se puede nombrar con `getFileHandle(create)` (la API estable
            // no tiene «renombrar»): hasta `close()` queda vacío, y si la pestaña muere ahí
            // queda un `project.origami` de 0 bytes. No se evita aquí: el almacén lo trata como
            // carpeta sin proyecto y su barrido lo retira (S1, ADR-0013).
            Err(e) if is_not_found(&e) => {
                (Self::file_handle(&dir, name, true).await.map_err(dom_error)?, true)
            }
            Err(e) => return Err(dom_error(e)),
        };
        let result = Self::write_all(&handle, bytes).await;
        if result.is_err() && created {
            // Un archivo nuevo que no se pudo escribir no debe quedar vacío.
            let _ = await_promise(dir.remove_entry(name)).await;
        }
        result
    }

    async fn list_dir(&self, dir: &VPath) -> Result<Vec<DirEntry>, VfsError> {
        let handle = self.dir_at(dir.segments(), false).await?;
        let iterator = handle.values();
        let mut entries = Vec::new();
        loop {
            let next = iterator.next().map_err(dom_error)?;
            let step = await_promise(next.unchecked_into()).await.map_err(dom_error)?;
            let done = Reflect::get(&step, &JsValue::from_str("done"))
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            if done {
                break;
            }
            let value = Reflect::get(&step, &JsValue::from_str("value")).map_err(dom_error)?;
            let entry = value.unchecked_into::<FileSystemHandle>();
            entries.push(DirEntry {
                name: entry.name(),
                is_dir: entry.kind() == FileSystemHandleKind::Directory,
            });
        }
        Ok(entries)
    }

    async fn create_dir_all(&self, dir: &VPath) -> Result<(), VfsError> {
        self.dir_at(dir.segments(), true).await.map(drop)
    }

    async fn remove_file(&self, path: &VPath) -> Result<(), VfsError> {
        let Some(name) = path.file_name() else {
            return Err(VfsError::Io("la raíz no es un archivo".into()));
        };
        let dir = self.parent_of(path).await?;
        await_promise(dir.remove_entry(name)).await.map(drop).map_err(dom_error)
    }

    async fn remove_dir_all(&self, dir: &VPath) -> Result<(), VfsError> {
        let Some(name) = dir.file_name() else {
            return Err(VfsError::Io("la raíz no se borra".into()));
        };
        let parent = self.parent_of(dir).await?;
        let options = FileSystemRemoveOptions::new();
        options.set_recursive(true);
        await_promise(parent.remove_entry_with_options(name, &options))
            .await
            .map(drop)
            .map_err(dom_error)
    }

    async fn modified_ms(&self, path: &VPath) -> Result<Option<UtcMillis>, VfsError> {
        let Some(name) = path.file_name() else {
            // La raíz: existe (la carpeta base se crea al pedirla).
            return self.base_dir().await.map(|_| Some(UtcMillis(0)));
        };
        let dir = match self.parent_of(path).await {
            Ok(dir) => dir,
            Err(VfsError::NotFound) => return Ok(None),
            Err(e) => return Err(e),
        };
        match Self::file_handle(&dir, name, false).await {
            Ok(handle) => {
                let file = await_promise(handle.get_file())
                    .await
                    .map_err(dom_error)?
                    .dyn_into::<web_sys::File>()
                    .map_err(|_| VfsError::Io("getFile no devolvió un archivo".into()))?;
                Ok(Some(UtcMillis(file.last_modified() as i64)))
            }
            // Existe pero es una carpeta, o no existe: se mira como carpeta.
            Err(e) if is_type_mismatch(&e) || is_not_found(&e) => {
                match Self::sub_dir(&dir, name, false).await {
                    // OPFS no da fecha a las carpetas: basta con que existan.
                    Ok(_) => Ok(Some(UtcMillis(0))),
                    Err(e) if is_not_found(&e) || is_type_mismatch(&e) => Ok(None),
                    Err(e) => Err(dom_error(e)),
                }
            }
            Err(e) => Err(dom_error(e)),
        }
    }
}

// ---------------------------------------------------------------------------
// Capacidades y llamadas sueltas del navegador
// ---------------------------------------------------------------------------

/// Qué ofrece el navegador, sin abrir nada.
pub fn detect_capabilities() -> Capabilities {
    let global = js_sys::global();
    let has_directory = web_sys::window()
        .and_then(|w| Reflect::get(&w.navigator(), &JsValue::from_str("storage")).ok())
        .filter(|s| s.is_object())
        .is_some_and(|s| Reflect::has(&s, &JsValue::from_str("getDirectory")).unwrap_or(false));
    let has_create_writable = Reflect::get(&global, &JsValue::from_str("FileSystemFileHandle"))
        .ok()
        .filter(|c| c.is_function())
        .and_then(|c| Reflect::get(&c, &JsValue::from_str("prototype")).ok())
        .filter(|p| p.is_object())
        .is_some_and(|p| Reflect::has(&p, &JsValue::from_str("createWritable")).unwrap_or(false));
    Capabilities { has_directory, has_create_writable }
}

async fn bool_call(promise: Result<js_sys::Promise, JsValue>) -> Option<bool> {
    await_promise(promise.ok()?).await.ok()?.as_bool()
}

/// `navigator.storage.persisted()`.
async fn persisted() -> Option<bool> {
    bool_call(OpfsVfs::storage().ok()?.persisted()).await
}

/// `navigator.storage.persist()`. En Firefox muestra un aviso al usuario y la
/// promesa espera su respuesta: por eso se lanza APARTE de la cola.
async fn request_persist() -> Option<bool> {
    bool_call(OpfsVfs::storage().ok()?.persist()).await
}

/// `navigator.storage.estimate()` ⇒ (uso, cuota) en bytes.
async fn estimate() -> (Option<f64>, Option<f64>) {
    let Ok(storage) = OpfsVfs::storage() else { return (None, None) };
    let Ok(promise) = storage.estimate() else { return (None, None) };
    let Ok(value) = await_promise(promise).await else { return (None, None) };
    let read =
        |key: &str| Reflect::get(&value, &JsValue::from_str(key)).ok().and_then(|v| v.as_f64());
    (read("usage"), read("quota"))
}

// ---------------------------------------------------------------------------
// El backend
// ---------------------------------------------------------------------------

type OpfsService = StoreService<OpfsVfs, SystemClock, UuidIds, WebLocks>;
type MemService = StoreService<MemVfs, SystemClock, UuidIds, MemLocks>;

/// El servicio real: OPFS, o memoria si el navegador no deja.
enum AnyService {
    Opfs(OpfsService),
    Memory(MemService),
}

impl AnyService {
    async fn handle(&self, request: StoreRequest) -> Result<StoreReply, StoreError> {
        match self {
            AnyService::Opfs(s) => s.handle(request).await,
            AnyService::Memory(s) => {
                // El «reloj del disco» de MemVfs sigue al de la página.
                s.store.vfs().set_now(Clock::now(s.store.clock()).0);
                s.handle(request).await
            }
        }
    }
}

struct Shared {
    queue: Rc<RefCell<WebQueue>>,
    replies: Replies,
    status: Rc<RefCell<WebStorageStatus>>,
    service: RefCell<Option<Rc<AnyService>>>,
    policy: RefCell<PersistPolicy>,
    quota: RefCell<Throttle>,
}

#[derive(Clone)]
pub struct WebBackend {
    shared: Rc<Shared>,
}

impl WebBackend {
    /// Arranca la comprobación del navegador; las peticiones esperan en cola hasta
    /// que termina (milisegundos).
    pub fn start() -> Self {
        let shared = Rc::new(Shared {
            queue: Rc::new(RefCell::new(WebQueue::new())),
            replies: Rc::default(),
            status: Rc::default(),
            service: RefCell::new(None),
            policy: RefCell::new(PersistPolicy::new()),
            quota: RefCell::new(Throttle::new(QUOTA_CHECK_EVERY_MS)),
        });
        spawn_local(init(shared.clone()));
        WebBackend { shared }
    }

    pub fn submit(&self, id: ReqId, request: StoreRequest) {
        let launch = self.shared.queue.borrow_mut().enqueue(id, request);
        if launch {
            spawn_driver(self.shared.clone());
        }
    }

    pub fn drain(&self) -> Vec<StoreEnvelope> {
        self.shared.replies.borrow_mut().drain(..).collect()
    }

    pub fn status(&self) -> WebStorageStatus {
        // Cada consulta (una por fotograma) caduca la espera de `persist()` que no responde (S6).
        let mut status = self.shared.status.borrow_mut();
        expire_persist_wait(&mut status, Clock::now(&SystemClock).0);
        status.clone()
    }
}

async fn init(shared: Rc<Shared>) {
    let choice = match choose_backend(&detect_capabilities()) {
        BackendChoice::Opfs => {
            let vfs = OpfsVfs::app_default();
            match vfs.base_dir().await {
                Ok(_) => Ok(vfs),
                Err(e) => Err(memory_after_open_failure(&e)),
            }
        }
        memory => Err(memory),
    };
    let (service, mode) = match choice {
        Ok(vfs) => {
            let store = project_store::DirStore::new(vfs, SystemClock, UuidIds);
            (AnyService::Opfs(StoreService::new(store, WebLocks::new())), StorageMode::Opfs)
        }
        Err(BackendChoice::Memory { reason }) => {
            let store = project_store::DirStore::new(MemVfs::new(), SystemClock, UuidIds);
            (
                AnyService::Memory(StoreService::new(store, MemLocks::new("web"))),
                StorageMode::Memory { reason },
            )
        }
        Err(BackendChoice::Opfs) => unreachable!("Opfs solo sale por Ok"),
    };
    // Preparar la carpeta (crearla, barrer restos, purgar la papelera vencida). Un
    // fallo no impide arrancar: se avisa por el canal de segundo plano.
    let prepared = match &service {
        AnyService::Opfs(s) => s.store.init().await,
        AnyService::Memory(s) => s.store.init().await,
    };
    if let Err(e) = prepared {
        shared
            .replies
            .borrow_mut()
            .push_back(StoreEnvelope { id: ReqId::BACKGROUND, result: Err(e) });
    }

    if mode == StorageMode::Opfs {
        // Sin pedir nada todavía: solo mirar. Pedir `persist()` sin trabajo que
        // proteger asustaría sin motivo (se pide al primer proyecto o guardado).
        let already = persisted().await.unwrap_or(false);
        shared.status.borrow_mut().durability = Some(Durability::from_answers(already, None));
        if already {
            shared.policy.borrow_mut().settle();
        }
        let (usage, quota) = estimate().await;
        apply_estimate(&mut shared.status.borrow_mut(), usage, quota);
    }
    shared.status.borrow_mut().mode = mode;
    *shared.service.borrow_mut() = Some(Rc::new(service));
    let launch = shared.queue.borrow_mut().set_ready();
    if launch {
        spawn_driver(shared);
    }
}

fn spawn_driver(shared: Rc<Shared>) {
    spawn_local(async move {
        let Some(service) = shared.service.borrow().clone() else { return };
        let queue = shared.queue.clone();
        let replies = shared.replies.clone();
        let handle = |request: StoreRequest| {
            let shared = shared.clone();
            let service = service.clone();
            async move { handle_one(&shared, &service, request).await }
        };
        drive(queue, replies, handle).await;
    });
}

/// Atiende una petición y, DESPUÉS, lanza aparte lo que no debe frenar la cola:
/// pedir `persist()` (puede esperar al usuario) y consultar la cuota.
async fn handle_one(
    shared: &Rc<Shared>,
    service: &AnyService,
    request: StoreRequest,
) -> Result<StoreReply, StoreError> {
    let candidate = persist_candidate(&request);
    let notify = is_catalog_change(&request);
    let result = service.handle(request).await;
    if !matches!(service, AnyService::Opfs(_)) {
        return result;
    }
    let ok = result.is_ok();
    if ok && notify {
        // Las demás pestañas refrescan su lista (PM-TABS-1).
        super::web_events::notify_catalog_changed();
    }
    let quota_hit = matches!(result, Err(StoreError::QuotaExceeded));
    if let (true, Some(trigger)) = (ok, candidate) {
        if shared.policy.borrow_mut().should_ask(trigger) {
            let status = shared.status.clone();
            // Mientras el navegador pregunta al usuario (Firefox) no se avisa de que
            // la persistencia «no está concedida»: aún se está decidiendo.
            begin_persist_wait(&mut status.borrow_mut(), Clock::now(&SystemClock).0);
            spawn_local(async move {
                let granted = request_persist().await;
                let mut status = status.borrow_mut();
                end_persist_wait(&mut status);
                status.durability = Some(Durability::from_answers(false, granted));
            });
        }
    }
    if quota_hit {
        shared.quota.borrow_mut().reset();
    }
    let writes = candidate.is_some() || quota_hit;
    if writes && shared.quota.borrow_mut().due(Clock::now(&SystemClock).0) {
        let status = shared.status.clone();
        spawn_local(async move {
            let (usage, quota) = estimate().await;
            apply_estimate(&mut status.borrow_mut(), usage, quota);
        });
    }
    result
}

// Contrato en un navegador (manual; no hay runner wasm en el CI): activar la feature
// `contract` de `project-store` en un build temporal y, desde un punto de entrada
// `#[wasm_bindgen]` o la consola, ejecutar
// `project_store::contract::run_all(|| OpfsVfs::new(&["origami-patterns", "_contrato", &n]))`
// con un `n` distinto por escenario. Cada escenario usa su carpeta bajo
// `origami-patterns/_contrato/<n>`; se borra después desde las herramientas del navegador.
