//! El entorno real del almacén en el cliente: reloj del sistema e ids v4.
//!
//! `project-store` no llama jamás al reloj ni al azar por su cuenta (PS-TRASH-1):
//! los recibe inyectados. Esto es lo que se inyecta en producción.

use project_store::{Clock, IdSource, ProjectId, UtcMillis};

/// Reloj de pared: `SystemTime` en escritorio, `Date.now()` en el navegador.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    #[cfg(not(target_arch = "wasm32"))]
    fn now(&self) -> UtcMillis {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        UtcMillis(ms)
    }

    #[cfg(target_arch = "wasm32")]
    fn now(&self) -> UtcMillis {
        UtcMillis(js_sys::Date::now() as i64)
    }
}

/// Ids de proyecto: UUID v4 del azar del sistema operativo (o de
/// `crypto.getRandomValues` en el navegador).
#[derive(Debug, Clone, Copy, Default)]
pub struct UuidIds;

impl IdSource for UuidIds {
    fn new_id(&self) -> ProjectId {
        // `new_v4` siempre es versión 4, así que `from_uuid` no puede rechazarlo;
        // el bucle solo evita un `unwrap` en una ruta de producción.
        loop {
            if let Ok(id) = ProjectId::from_uuid(uuid::Uuid::new_v4()) {
                return id;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_distintos_y_validos() {
        let a = UuidIds.new_id();
        let b = UuidIds.new_id();
        assert_ne!(a, b);
        assert_eq!(ProjectId::parse(&a.as_dir_name()), Ok(a));
    }

    #[test]
    fn el_reloj_da_una_fecha_de_este_siglo() {
        // 2024-01-01 en ms.
        assert!(SystemClock.now().0 > 1_704_067_200_000);
    }
}
