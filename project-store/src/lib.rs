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

pub mod clock;
pub mod error;
pub mod fingerprint;
pub mod id;
pub mod meta;

pub use clock::{Clock, ManualClock, UtcMillis};
pub use error::{StoreError, VfsError};
pub use fingerprint::Fingerprint;
pub use id::{IdSource, ProjectId, RandomIdsForTests};
pub use meta::{Health, ListedProject, ProjectMeta, ProjectName};
