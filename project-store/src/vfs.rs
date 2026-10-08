//! El puerto de archivos: SIETE primitivas, asíncronas, y nada más.
//!
//! Todas las reglas del almacén se escriben una vez en `DirStore` sobre este
//! trait; cada plataforma solo lo implementa (memoria, `std::fs`, OPFS del
//! navegador). Un adaptador no está terminado hasta pasar la batería de
//! contrato completa.
//!
//! `async fn` en el trait SIN `Send`: los futuros de OPFS (JS) no son `Send`, y
//! el almacén se ejecuta siempre en serie en un único hilo/cola, así que no
//! hace falta.

use crate::clock::UtcMillis;
use crate::error::VfsError;
use crate::vpath::VPath;

/// Una entrada de un directorio.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
}

#[allow(async_fn_in_trait)]
pub trait Vfs {
    /// Contenido del archivo; `None` si no existe.
    async fn read(&self, path: &VPath) -> Result<Option<Vec<u8>>, VfsError>;

    /// Escribe TODO o NADA: tras un fallo, el contenido anterior sigue íntegro.
    /// El directorio padre debe existir.
    async fn write_atomic(&self, path: &VPath, bytes: &[u8]) -> Result<(), VfsError>;

    /// Entradas directas del directorio (no recursivo). `NotFound` si no existe.
    async fn list_dir(&self, dir: &VPath) -> Result<Vec<DirEntry>, VfsError>;

    /// Crea el directorio y todos sus padres (idempotente).
    async fn create_dir_all(&self, dir: &VPath) -> Result<(), VfsError>;

    /// `NotFound` si no existe.
    async fn remove_file(&self, path: &VPath) -> Result<(), VfsError>;

    /// Borra el directorio y todo su contenido. `NotFound` si no existe.
    async fn remove_dir_all(&self, dir: &VPath) -> Result<(), VfsError>;

    /// Fecha de modificación del archivo o directorio; `None` si no existe.
    async fn modified_ms(&self, path: &VPath) -> Result<Option<UtcMillis>, VfsError>;
}
