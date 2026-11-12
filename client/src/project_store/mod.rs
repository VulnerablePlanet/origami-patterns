//! Puente del cliente con el almacén de proyectos (`project-store`).
//!
//! El almacén es asíncrono y la ECS de Bevy no: el cliente le habla por
//! PETICIONES y RESPUESTAS con id, igual que `file_io::poll_picked_file` hace
//! con el selector de archivos del navegador y `InferenceChannelRes` con la IA.
//! Quien pide recibe un [`ReqId`] y, más tarde, un [`StoreReplyMsg`] con ese id
//! (`poll_store_replies` las convierte en mensajes de Bevy). Nadie espera dentro
//! de un frame.
//!
//! Dos backends detrás de la misma interfaz ([`StoreClientRes`]):
//!
//! - `Inline`: un `DirStore<MemVfs>` que atiende en el mismo hilo (tests y modo
//!   memoria del navegador cuando no hay OPFS).
//! - `Thread` (solo escritorio): un hilo trabajador dueño de `DirStore<StdVfs>`
//!   + `FileLocks`; el disco nunca bloquea un frame.
//!
//! Analogía de obra: el cliente es la oficina técnica y el almacén el taller;
//! se hablan por albaranes numerados, no a gritos por encima del muro.

pub mod client;
pub mod env;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
pub mod service;
#[cfg(not(target_arch = "wasm32"))]
pub mod startup;
#[cfg(target_arch = "wasm32")]
pub mod web;
#[cfg(target_arch = "wasm32")]
pub mod web_events;
#[cfg(target_arch = "wasm32")]
pub mod web_locks;
pub mod web_logic;

use editor_core::document::EditorDocument;
use formats::project::ViewPrefs;
use project_store::{
    Fingerprint, ListedProject, MigrationOutcome, OpenedProject, ProjectId, ProjectMeta, Saved,
    SessionState, StoreError, ThumbPolicy,
};

pub use client::{poll_store_replies, StoreClientRes, StoreReplyMsg};

/// Identificador de una petición. `0` queda reservado para el trabajo que el
/// propio backend encola por su cuenta ([`ReqId::BACKGROUND`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReqId(pub u64);

impl ReqId {
    /// Respuestas a trabajo que nadie pidió (p. ej. persistir los `meta.json`
    /// reconstruidos tras un `List`).
    pub const BACKGROUND: ReqId = ReqId(0);
}

/// Lo que el cliente le pide al almacén.
#[derive(Debug, Clone, PartialEq)]
pub enum StoreRequest {
    List,
    Create {
        name: Option<String>,
    },
    Open {
        id: ProjectId,
    },
    Save {
        id: ProjectId,
        document: Box<EditorDocument>,
        view: Option<ViewPrefs>,
        expected: Option<Fingerprint>,
        thumb: ThumbPolicy,
    },
    Rename {
        id: ProjectId,
        name: String,
    },
    Trash {
        id: ProjectId,
    },
    Restore {
        id: ProjectId,
    },
    Purge {
        id: ProjectId,
    },
    /// Borra de verdad lo que lleva más de 30 días en la papelera.
    PurgeExpired,
    /// La miniatura decodificada de un proyecto (caché: puede no existir).
    Thumbnail {
        id: ProjectId,
    },
    /// Lee las preferencias (`prefs.json`).
    Prefs,
    /// Guarda el orden elegido en la lista (lee, cambia solo `sort` y escribe).
    SetSort {
        sort: String,
    },
    Export {
        id: ProjectId,
    },
    Import {
        bytes: Vec<u8>,
        suggested: String,
    },
    Session,
    /// Borra el proyecto activo solo si es `id` (al despedirse de él).
    ClearSession {
        id: ProjectId,
    },
    SetSession {
        active: Option<ProjectId>,
    },
    Acquire {
        id: ProjectId,
    },
    Release {
        id: ProjectId,
    },
    /// El usuario aceptó el aviso de durabilidad del navegador (`durability_ack` en
    /// `prefs.json`, sin tocar el resto de las preferencias).
    AckDurability,
    /// Migra un autoguardado global anterior (sus bytes) a un proyecto «Recuperado».
    /// `origin` identifica de dónde salió: con la huella, evita migrarlo dos veces.
    MigrateLegacy {
        origin: String,
        bytes: Vec<u8>,
    },
    /// Persistir los `meta.json` que `List` reconstruyó en memoria. Lo encola el
    /// propio backend DESPUÉS de responder a cada `List` con pendientes.
    PersistMeta {
        metas: Vec<ProjectMeta>,
    },
}

/// Respuesta correcta a una petición.
#[derive(Debug, Clone, PartialEq)]
pub enum StoreReply {
    Listed(Vec<ListedProject>),
    Created(ProjectMeta),
    Opened(Box<OpenedProject>),
    Saved(Saved),
    Renamed(ProjectMeta),
    Trashed(ProjectMeta),
    Restored(ProjectMeta),
    Purged,
    PurgedExpired(Vec<ProjectId>),
    Thumbnail(Option<project_store::Thumb>),
    Prefs(project_store::Prefs),
    PrefsSet,
    Exported(Vec<u8>),
    Imported(ProjectMeta),
    Session(SessionState),
    SessionSet,
    Acquired,
    Released,
    MetaPersisted { written: usize },
    Migrated(MigrationOutcome),
}

/// La respuesta con el id de la petición a la que contesta.
#[derive(Debug, Clone, PartialEq)]
pub struct StoreEnvelope {
    pub id: ReqId,
    pub result: Result<StoreReply, StoreError>,
}
