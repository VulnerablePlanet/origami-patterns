//! Almacén de proyectos del editor (cambio `gestion-de-proyectos`).
//!
//! Un PROYECTO es una carpeta `<uuid v4>/` con tres archivos:
//!
//! - `project.origami` — FUENTE DE VERDAD (formato v1 de `formats`, intacto);
//! - `meta.json` y `thumb.png` — cachés reconstruibles desde el anterior.
//!
//! Analogía de obra: el `.origami` es la estructura portante; `meta.json` y la
//! miniatura son señalética. Si se cae un cartel se repone mirando la
//! estructura, nunca al revés.
//!
//! Este crate es PURO: sin Bevy, sin `web-sys`, sin generador de azar. Todas las
//! reglas (layout, meta reconstruible, «Sin título N», import/export…) viven en
//! UNA lógica, `DirStore`, sobre un puerto de archivos mínimo, `Vfs`. Cada
//! plataforma solo implementa las siete primitivas del puerto; el resto no se
//! reescribe.

pub mod block_on;
pub mod clock;
#[cfg(any(test, feature = "contract"))]
pub mod contract;
pub mod durability;
pub mod error;
#[cfg(not(target_arch = "wasm32"))]
pub mod file_locks;
pub mod fingerprint;
pub mod id;
pub mod locks;
pub mod mem_vfs;
pub mod meta;
pub mod relocate;
#[cfg(not(target_arch = "wasm32"))]
pub mod root;
pub mod settings;
#[cfg(not(target_arch = "wasm32"))]
pub mod std_vfs;
pub mod store;
pub mod thumb;
pub mod vfs;
pub mod vpath;

pub use clock::{Clock, ManualClock, UtcMillis};
pub use durability::{
    quota_alarm, usage_ratio, Durability, PersistPolicy, PersistTrigger, QUOTA_WARN_RATIO,
};
pub use error::{StoreError, VfsError};
#[cfg(not(target_arch = "wasm32"))]
pub use file_locks::{FileLocks, LockHolder};
pub use fingerprint::Fingerprint;
pub use id::{IdSource, ProjectId, RandomIdsForTests};
pub use locks::{Locks, MemLocks};
pub use mem_vfs::{Fault, MemVfs, Op};
pub use meta::{Health, ListedProject, ProjectMeta, ProjectName};
#[cfg(not(target_arch = "wasm32"))]
pub use std_vfs::StdVfs;
pub use store::{
    trash_days_left, DirStore, InitReport, MigrationOutcome, OpenedProject, Prefs, Saved,
    SessionState, TRASH_RETENTION_MS,
};
pub use thumb::{Thumb, ThumbPolicy};
pub use vfs::{DirEntry, Vfs};
pub use vpath::{PathError, Segment, VPath};
