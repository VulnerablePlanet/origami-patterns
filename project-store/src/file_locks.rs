//! `FileLocks`: el bloqueo de edición de ESCRITORIO, dado por el sistema
//! operativo (`File::try_lock`, estable desde Rust 1.89).
//!
//! `<raíz>/<uuid>/lock` (vacío) se abre y se bloquea mientras el proyecto está
//! abierto para editar. El SO lo libera solo si el proceso muere: no hay
//! huérfanos por construcción (ni PID que se reutilice, ni latido, ni umbral
//! de caducidad). En Windows un archivo bloqueado no se puede leer desde otro
//! handle (error 33, medido), así que quién es el titular va en el hermano
//! `lock.json`, que solo se consulta cuando `try_lock` dice `WouldBlock`.

use crate::clock::UtcMillis;
use crate::error::StoreError;
use crate::id::ProjectId;
use crate::locks::Locks;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;

pub const LOCK_FILE: &str = "lock";
pub const LOCK_INFO_FILE: &str = "lock.json";

/// Quién tiene el proyecto: lo que se escribe en `lock.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockHolder {
    pub pid: u32,
    pub instance_id: String,
    pub started_at: UtcMillis,
}

impl LockHolder {
    /// El texto que ve el usuario en `Locked { holder }`.
    pub fn describe(&self) -> String {
        format!("proceso {}", self.pid)
    }
}

pub struct FileLocks {
    root: PathBuf,
    me: LockHolder,
    held: RefCell<HashMap<ProjectId, File>>,
}

impl FileLocks {
    pub fn new(root: impl Into<PathBuf>, me: LockHolder) -> Self {
        FileLocks { root: root.into(), me, held: RefCell::new(HashMap::new()) }
    }

    /// SOLO PARA PRUEBAS: suelta el bloqueo del SO sin borrar `lock.json`, como
    /// si el proceso hubiera muerto.
    #[cfg(test)]
    fn drop_handle_without_cleanup(&self, id: ProjectId) {
        self.held.borrow_mut().remove(&id);
    }
}

impl FileLocks {
    fn project_dir(&self, id: ProjectId) -> PathBuf {
        self.root.join(id.as_dir_name())
    }

    /// El titular según `lock.json`; genérico si no se puede leer o entender.
    fn holder_of(&self, id: ProjectId) -> String {
        std::fs::read(self.project_dir(id).join(LOCK_INFO_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<LockHolder>(&b).ok())
            .map(|h| h.describe())
            .unwrap_or_else(|| "otra ventana".to_string())
    }
}

impl Locks for FileLocks {
    async fn acquire(&self, id: ProjectId) -> Result<(), StoreError> {
        if self.held.borrow().contains_key(&id) {
            return Ok(());
        }
        let dir = self.project_dir(id);
        // El bloqueo no crea proyectos: sin carpeta no hay nada que bloquear.
        if !dir.is_dir() {
            return Err(StoreError::NotFound);
        }
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(LOCK_FILE))
            .map_err(|e| StoreError::Io(e.to_string()))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(StoreError::Locked { holder: self.holder_of(id) });
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(StoreError::Io(e.to_string())),
        }
        // Ya somos el titular. Quién somos va en `lock.json` (mejor esfuerzo: sin
        // él, el otro solo verá «otra ventana»).
        if let Ok(json) = serde_json::to_vec_pretty(&self.me) {
            let _ = std::fs::write(dir.join(LOCK_INFO_FILE), json);
        }
        self.held.borrow_mut().insert(id, file);
        Ok(())
    }

    async fn release(&self, id: ProjectId) {
        let Some(file) = self.held.borrow_mut().remove(&id) else { return };
        // Primero `lock.json` y DESPUÉS soltar: si fuera al revés, otro podría
        // adquirir entre medias y le borraríamos su titular.
        let _ = std::fs::remove_file(self.project_dir(id).join(LOCK_INFO_FILE));
        drop(file);
    }

    async fn is_locked_elsewhere(&self, id: ProjectId) -> bool {
        if self.held.borrow().contains_key(&id) {
            return false;
        }
        // Solo MIRA: abre el archivo de bloqueo si existe (no lo crea), intenta
        // tomarlo y lo suelta al instante.
        let Ok(file) = File::open(self.project_dir(id).join(LOCK_FILE)) else { return false };
        match file.try_lock() {
            Ok(()) => {
                let _ = file.unlock();
                false
            }
            Err(std::fs::TryLockError::WouldBlock) => true,
            Err(std::fs::TryLockError::Error(_)) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on::block_on;
    use crate::id::{IdSource, RandomIdsForTests};

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        block_on(f).expect("FileLocks resuelve al instante")
    }

    fn holder(pid: u32, name: &str) -> LockHolder {
        LockHolder { pid, instance_id: name.to_string(), started_at: UtcMillis(1_700_000_000_000) }
    }

    /// Un almacén con un proyecto (solo la carpeta: el bloqueo no mira dentro).
    fn setup() -> (tempfile::TempDir, ProjectId, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let id = RandomIdsForTests::new(11).new_id();
        let dir = d.path().join(id.as_dir_name());
        std::fs::create_dir(&dir).unwrap();
        (d, id, dir)
    }

    #[test]
    fn dos_handles_el_segundo_recibe_locked_con_el_titular_de_lock_json() {
        let (d, id, _) = setup();
        let a = FileLocks::new(d.path(), holder(111, "ventana-a"));
        let b = FileLocks::new(d.path(), holder(222, "ventana-b"));
        run(a.acquire(id)).unwrap();
        assert_eq!(
            run(b.acquire(id)),
            Err(StoreError::Locked { holder: "proceso 111".to_string() })
        );
        // Al soltar, el otro puede.
        run(a.release(id));
        run(b.acquire(id)).unwrap();
        // Y ahora el titular es B.
        assert_eq!(
            run(a.acquire(id)),
            Err(StoreError::Locked { holder: "proceso 222".to_string() })
        );
    }

    #[test]
    fn adquirir_dos_veces_con_el_mismo_handle_es_idempotente() {
        let (d, id, _) = setup();
        let a = FileLocks::new(d.path(), holder(1, "a"));
        run(a.acquire(id)).unwrap();
        run(a.acquire(id)).unwrap();
    }

    #[test]
    fn lock_json_lleva_pid_instancia_y_hora_y_se_borra_al_soltar() {
        let (d, id, dir) = setup();
        let a = FileLocks::new(d.path(), holder(4242, "ventana-a"));
        run(a.acquire(id)).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(LOCK_INFO_FILE)).unwrap()).unwrap();
        assert_eq!(json["pid"], 4242);
        assert_eq!(json["instance_id"], "ventana-a");
        assert_eq!(json["started_at"], 1_700_000_000_000i64);
        assert!(dir.join(LOCK_FILE).exists());
        run(a.release(id));
        assert!(!dir.join(LOCK_INFO_FILE).exists(), "lock.json se borra al soltar");
    }

    /// Muerte del proceso: el SO suelta el bloqueo pero `lock.json` se queda.
    /// Un `lock.json` sin bloqueo vivo detrás NO es un titular: se ignora.
    #[test]
    fn un_lock_json_obsoleto_sin_bloqueo_vivo_se_ignora() {
        let (d, id, dir) = setup();
        let muerto = FileLocks::new(d.path(), holder(999, "muerto"));
        run(muerto.acquire(id)).unwrap();
        muerto.drop_handle_without_cleanup(id); // como si el proceso hubiera muerto
        assert!(dir.join(LOCK_INFO_FILE).exists(), "el rastro sigue ahí");

        let vivo = FileLocks::new(d.path(), holder(1, "vivo"));
        assert!(!run(vivo.is_locked_elsewhere(id)), "sin bloqueo vivo no hay titular");
        run(vivo.acquire(id)).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(LOCK_INFO_FILE)).unwrap()).unwrap();
        assert_eq!(json["pid"], 1, "el nuevo titular reescribe lock.json");
    }

    /// El bloqueo no crea carpetas: un proyecto que no existe no se puede
    /// bloquear, y no deja nada en disco.
    #[test]
    fn bloquear_un_proyecto_inexistente_es_not_found_y_no_toca_el_disco() {
        let d = tempfile::tempdir().unwrap();
        let id = RandomIdsForTests::new(5).new_id();
        let a = FileLocks::new(d.path(), holder(1, "a"));
        assert_eq!(run(a.acquire(id)), Err(StoreError::NotFound));
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn la_insignia_ve_el_bloqueo_ajeno_y_no_el_propio_ni_toma_nada() {
        let (d, id, dir) = setup();
        let a = FileLocks::new(d.path(), holder(1, "a"));
        let b = FileLocks::new(d.path(), holder(2, "b"));
        assert!(!run(b.is_locked_elsewhere(id)));
        assert!(!dir.join(LOCK_FILE).exists(), "mirar no crea el archivo de bloqueo");

        run(a.acquire(id)).unwrap();
        assert!(run(b.is_locked_elsewhere(id)));
        assert!(!run(a.is_locked_elsewhere(id)), "el propio no es «otra ventana»");

        run(a.release(id));
        assert!(!run(b.is_locked_elsewhere(id)));
        // Las miradas no dejaron nada tomado.
        run(b.acquire(id)).unwrap();
    }

    #[test]
    fn soltar_lo_que_no_se_tiene_no_toca_el_bloqueo_ajeno() {
        let (d, id, dir) = setup();
        let a = FileLocks::new(d.path(), holder(1, "a"));
        let b = FileLocks::new(d.path(), holder(2, "b"));
        run(a.acquire(id)).unwrap();
        run(b.release(id));
        assert!(dir.join(LOCK_INFO_FILE).exists(), "el lock.json de A sigue");
        assert!(run(b.is_locked_elsewhere(id)));
    }

    #[test]
    fn al_destruir_el_handle_el_bloqueo_se_libera() {
        let (d, id, _) = setup();
        {
            let a = FileLocks::new(d.path(), holder(1, "a"));
            run(a.acquire(id)).unwrap();
        }
        let b = FileLocks::new(d.path(), holder(2, "b"));
        run(b.acquire(id)).unwrap();
    }

    #[test]
    fn sin_lock_json_legible_el_titular_es_generico() {
        let (d, id, dir) = setup();
        let a = FileLocks::new(d.path(), holder(1, "a"));
        run(a.acquire(id)).unwrap();
        std::fs::write(dir.join(LOCK_INFO_FILE), b"basura").unwrap();
        let b = FileLocks::new(d.path(), holder(2, "b"));
        assert_eq!(
            run(b.acquire(id)),
            Err(StoreError::Locked { holder: "otra ventana".to_string() })
        );
    }
}
