//! Errores del almacén: los del puerto de archivos (`VfsError`) y los de la
//! lógica (`StoreError`, la API que ve el cliente).
//!
//! Regla de la spec (PS-CT-6): ninguna operación hace `panic` ante entrada de
//! usuario o de disco; todo fallo es uno de estos valores tipados.

use crate::fingerprint::Fingerprint;
use formats::project::ProjectError;

/// Qué puede fallar al tocar el sistema de archivos (o su equivalente).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VfsError {
    NotFound,
    /// Sin espacio o sin cuota (disco lleno, `QuotaExceededError` en el navegador).
    QuotaExceeded,
    PermissionDenied,
    Io(String),
}

impl std::fmt::Display for VfsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VfsError::NotFound => write!(f, "no existe"),
            VfsError::QuotaExceeded => write!(f, "no hay espacio disponible"),
            VfsError::PermissionDenied => write!(f, "permiso denegado"),
            VfsError::Io(e) => write!(f, "error de entrada/salida: {e}"),
        }
    }
}

impl std::error::Error for VfsError {}

/// Errores de la API del almacén (doce, PS-CT-6).
#[derive(Debug, Clone, PartialEq)]
pub enum StoreError {
    NotFound,
    /// El proyecto está en la papelera: no se guarda.
    InTrash,
    /// La operación exige un proyecto en la papelera y no lo está.
    NotInTrash,
    InvalidId,
    InvalidName,
    /// El archivo no es un `.origami` válido (versión, JSON o documento).
    Format(ProjectError),
    /// La entrada supera el tope de importación.
    TooLarge,
    /// Otro proceso o pestaña tiene el proyecto abierto para editar.
    Locked {
        holder: String,
    },
    ReadOnly,
    /// Otra ventana guardó antes: la huella del disco no es la que se esperaba.
    Conflict {
        current: Fingerprint,
    },
    QuotaExceeded,
    Io(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::NotFound => write!(f, "No se encuentra el proyecto."),
            StoreError::InTrash => write!(f, "El proyecto está en la papelera."),
            StoreError::NotInTrash => write!(f, "El proyecto no está en la papelera."),
            StoreError::InvalidId => write!(f, "Identificador de proyecto no válido."),
            StoreError::InvalidName => {
                write!(f, "El nombre debe tener entre 1 y 120 caracteres.")
            }
            StoreError::Format(e) => write!(f, "El archivo no es un proyecto válido: {e}"),
            StoreError::TooLarge => write!(f, "El archivo es demasiado grande."),
            StoreError::Locked { holder } => {
                write!(f, "El proyecto está abierto en otra ventana ({holder}).")
            }
            StoreError::ReadOnly => write!(f, "El proyecto está en modo solo lectura."),
            StoreError::Conflict { .. } => {
                write!(f, "El proyecto cambió en otra ventana desde que lo abriste.")
            }
            StoreError::QuotaExceeded => write!(f, "No hay espacio para guardar."),
            StoreError::Io(e) => write!(f, "No se pudo acceder al almacenamiento: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<VfsError> for StoreError {
    fn from(e: VfsError) -> Self {
        match e {
            VfsError::NotFound => StoreError::NotFound,
            VfsError::QuotaExceeded => StoreError::QuotaExceeded,
            VfsError::PermissionDenied => StoreError::Io("permiso denegado".to_string()),
            VfsError::Io(e) => StoreError::Io(e),
        }
    }
}

impl From<ProjectError> for StoreError {
    fn from(e: ProjectError) -> Self {
        StoreError::Format(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vfs_error_se_traduce_a_store_error() {
        assert_eq!(StoreError::from(VfsError::NotFound), StoreError::NotFound);
        assert_eq!(StoreError::from(VfsError::QuotaExceeded), StoreError::QuotaExceeded);
        assert_eq!(StoreError::from(VfsError::Io("x".into())), StoreError::Io("x".into()));
        // No hay variante de permisos en la API: se cuenta como E/S con causa legible.
        assert_eq!(
            StoreError::from(VfsError::PermissionDenied),
            StoreError::Io("permiso denegado".into())
        );
    }

    /// Los doce errores existen y cada `Display` está en español y no vacío.
    #[test]
    fn los_doce_errores_se_explican_en_castellano() {
        let todos = [
            StoreError::NotFound,
            StoreError::InTrash,
            StoreError::NotInTrash,
            StoreError::InvalidId,
            StoreError::InvalidName,
            StoreError::Format(ProjectError::Json("x".into())),
            StoreError::TooLarge,
            StoreError::Locked { holder: "otra ventana".into() },
            StoreError::ReadOnly,
            StoreError::Conflict { current: Fingerprint::of(b"x") },
            StoreError::QuotaExceeded,
            StoreError::Io("x".into()),
        ];
        assert_eq!(todos.len(), 12);
        for e in &todos {
            let texto = e.to_string();
            assert!(texto.chars().count() > 10, "{e:?}");
            assert!(texto.starts_with(char::is_uppercase), "frase con mayúscula: {texto}");
        }
        assert!(StoreError::InvalidName.to_string().contains("120"));
        assert!(StoreError::Locked { holder: "otra pestaña".into() }
            .to_string()
            .contains("otra pestaña"));
    }

    #[test]
    fn project_error_se_envuelve_en_format() {
        let e: StoreError = ProjectError::UnsupportedVersion { found: 9, supported: 1 }.into();
        assert!(matches!(e, StoreError::Format(ProjectError::UnsupportedVersion { .. })));
    }
}
