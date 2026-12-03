//! Como esta instalada la app (change `actualizacion-automatica`). Solo escritorio.
//!
//! En el lote 1 solo existe el TIPO: `decide` lo recibe para saber si ofrece «Actualizar ahora».
//! La deteccion real (hechos del sistema inyectados) y su cableado llegan con el manejador del
//! boton: mientras no lo haya, produccion usa `Unmanaged` y el boton nunca se muestra.

/// El tipo de instalacion, del que depende lo que se ofrece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    /// Windows instalado con el instalador NSIS: se puede actualizar desde la app.
    Nsis,
    /// AppImage en un archivo escribible: se puede actualizar desde la app.
    AppImage,
    /// Instalado con el `.deb`: solo aviso (lo gestiona el gestor de paquetes).
    Deb,
    /// Ejecucion de desarrollo o instalacion que no se puede tocar: solo aviso.
    Unmanaged,
}
