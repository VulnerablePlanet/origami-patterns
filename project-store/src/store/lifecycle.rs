//! Ciclo de vida de los proyectos dentro del almacén: papelera de 30 días,
//! sesión y preferencias, y migración del autosave global antiguo.
//!
//! Todo con el reloj INYECTADO (PS-TRASH-1): ningún código de aquí llama al
//! reloj del sistema.

use super::*;
use serde::{Deserialize, Serialize};

pub const SESSION_FILE: &str = "session.json";
pub const PREFS_FILE: &str = "prefs.json";
pub const MIGRATED_FILE: &str = "migrated.json";

/// Retención de la papelera: 30 × 24 h × 3.600.000 ms (decisión del usuario).
pub const TRASH_RETENTION_MS: i64 = 30 * 24 * 3_600_000;

const DAY_MS: i64 = 24 * 3_600_000;

/// ¿Ya cumplió la retención? `≥`: justo a los 30 días SE PURGA (un milisegundo
/// antes, no). Con el reloj atrasado (`now < trashed_at`) da `false`, y la suma
/// saturada evita el desbordamiento con relojes absurdos.
fn is_expired(trashed_at: UtcMillis, now: UtcMillis) -> bool {
    now.0 >= trashed_at.0.saturating_add(TRASH_RETENTION_MS)
}

/// Días que le quedan a un proyecto en la papelera (redondeados hacia arriba:
/// «Se elimina en 1 día» hasta el último milisegundo). Nunca negativo ni mayor
/// que la retención, aunque el reloj vaya atrasado.
pub fn trash_days_left(trashed_at: UtcMillis, now: UtcMillis) -> u32 {
    let remaining = trashed_at.0.saturating_add(TRASH_RETENTION_MS).saturating_sub(now.0);
    if remaining <= 0 {
        return 0;
    }
    let days = remaining.saturating_add(DAY_MS - 1) / DAY_MS;
    days.min(TRASH_RETENTION_MS / DAY_MS) as u32
}

/// El proyecto abierto al cerrar: lo que usa «Reanudar» tras un cierre inesperado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SessionState {
    pub active: Option<ProjectId>,
}

/// Preferencias que viajan con los proyectos (`prefs.json`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Orden elegido en la lista (texto libre: lo interpreta el cliente).
    pub sort: Option<String>,
    /// El usuario ya vio el aviso de durabilidad del navegador.
    pub durability_ack: bool,
}

/// Qué pasó con un autosave antiguo ofrecido para migrar.
#[derive(Debug, Clone, PartialEq)]
pub enum MigrationOutcome {
    /// Se importó como un proyecto «Recuperado».
    Migrated(ProjectMeta),
    /// Ya se había migrado ese mismo contenido desde ese mismo origen.
    AlreadyMigrated,
    /// No se entiende: no se migra y NO se toca (el aviso lo da el cliente).
    Damaged(String),
    /// Documento vacío: nada que recuperar, sin aviso.
    Empty,
}

/// Una línea de `migrated.json`: lo que ya se migró, para no repetirlo.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct MigratedEntry {
    origin: String,
    /// `fnv1a64:<hex>` (la misma huella que la concurrencia optimista).
    hash: String,
    len: u64,
    /// El proyecto creado; `None` si la copia estaba dañada y solo se anotó como vista
    /// (S4: su aviso sale una vez).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<ProjectId>,
    at: UtcMillis,
}

impl<V: Vfs, C: Clock, I: IdSource> DirStore<V, C, I> {
    // -------------------------------------------------------------- papelera

    /// Manda un proyecto a la papelera. La carpeta NO se mueve: `trashed_at`
    /// es un estado. Repetir no cambia la fecha original.
    pub async fn trash(&self, id: ProjectId) -> Result<ProjectMeta, StoreError> {
        let (mut meta, _) = self.resolve(id).await?.ok_or(StoreError::NotFound)?;
        if meta.trashed_at.is_some() {
            return Ok(meta);
        }
        meta.trashed_at = Some(self.clock.now());
        self.write_meta(&meta).await?;
        Ok(meta)
    }

    /// Lo saca de la papelera con su nombre y `modified_at` originales.
    pub async fn restore(&self, id: ProjectId) -> Result<ProjectMeta, StoreError> {
        let (mut meta, _) = self.resolve(id).await?.ok_or(StoreError::NotFound)?;
        if meta.trashed_at.is_none() {
            return Err(StoreError::NotInTrash);
        }
        meta.trashed_at = None;
        self.write_meta(&meta).await?;
        Ok(meta)
    }

    /// Eliminación definitiva y manual: SOLO desde la papelera.
    pub async fn purge(&self, id: ProjectId) -> Result<(), StoreError> {
        let (meta, _) = self.resolve(id).await?.ok_or(StoreError::NotFound)?;
        if meta.trashed_at.is_none() {
            return Err(StoreError::NotInTrash);
        }
        self.remove_project(id).await
    }

    /// Borra un proyecto. ORDEN: `project.origami` PRIMERO. Si eso falla no ha
    /// cambiado nada (sigue en la papelera, entero, y se reintenta). Si va
    /// bien, la carpeta ya no se lista como proyecto, y el resto (`meta.json`,
    /// miniatura…) es limpieza de mejor esfuerzo: lo que quede lo barre
    /// `purge_expired` cuando su `meta.json` diga «papelera vencida».
    async fn remove_project(&self, id: ProjectId) -> Result<(), StoreError> {
        match self.vfs.remove_file(&Self::file(id, PROJECT_FILE)?).await {
            Ok(()) | Err(crate::error::VfsError::NotFound) => {}
            Err(e) => return Err(e.into()),
        }
        let _ = self.vfs.remove_dir_all(&Self::dir(id)?).await;
        Ok(())
    }

    /// Elimina lo que lleva en la papelera 30 días o más (`now − trashed_at ≥
    /// 30 d`). Con el reloj atrasado no purga NADA. Un proyecto que no se pudo
    /// borrar se queda en la papelera y se reintenta la próxima vez. Devuelve
    /// los proyectos que han dejado de existir ahora.
    ///
    /// También barre los restos de una purga anterior a medias: una carpeta
    /// SIN `project.origami` pero con un `meta.json` de papelera vencida. Una
    /// carpeta sin `.origami` y sin `meta.json` legible no es nuestra y no se toca.
    pub async fn purge_expired(&self) -> Result<Vec<ProjectId>, StoreError> {
        let now = self.clock.now();
        // Primero los restos de purgas ANTERIORES: lo que se deje a medias ahora
        // se barre en la siguiente pasada («después»), no en esta.
        for id in self.project_ids().await? {
            if self.vfs.modified_ms(&Self::file(id, PROJECT_FILE)?).await?.is_some() {
                continue;
            }
            let expired = match self.read_meta(id).await {
                Some(meta) => meta.trashed_at.is_some_and(|t| is_expired(t, now)),
                None => false,
            };
            if expired {
                let _ = self.vfs.remove_dir_all(&Self::dir(id)?).await;
            }
        }
        let mut purged = Vec::new();
        for p in self.list().await? {
            let Some(trashed_at) = p.meta.trashed_at else { continue };
            if is_expired(trashed_at, now) && self.remove_project(p.meta.id).await.is_ok() {
                purged.push(p.meta.id);
            }
        }
        Ok(purged)
    }

    // ------------------------------------------------------ sesión y prefs

    /// Lee un JSON de la raíz; lo ilegible o de otra forma es «no hay».
    async fn read_root_json<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        let bytes = self.vfs.read(&VPath::root().join(name).ok()?).await.ok()??;
        serde_json::from_slice(&bytes).ok()
    }

    async fn write_root_json<T: Serialize>(&self, name: &str, value: &T) -> Result<(), StoreError> {
        let text = serde_json::to_string_pretty(value)
            .map_err(|e| StoreError::Io(format!("no se pudo serializar {name}: {e}")))?;
        self.vfs.write_atomic(&VPath::root().join(name)?, text.as_bytes()).await?;
        Ok(())
    }

    /// El proyecto que estaba abierto. Ausente o corrupto ⇒ ninguno, sin error.
    pub async fn session(&self) -> SessionState {
        self.read_root_json(SESSION_FILE).await.unwrap_or_default()
    }

    pub async fn set_session(&self, active: Option<ProjectId>) -> Result<(), StoreError> {
        self.write_root_json(SESSION_FILE, &SessionState { active }).await
    }

    /// Borra el «proyecto activo» SOLO si es `id` (al despedirse de él): el marcador
    /// que dejó otra ventana con otro proyecto abierto no se toca.
    pub async fn clear_session_if(&self, id: ProjectId) -> Result<(), StoreError> {
        if self.session().await.active == Some(id) {
            self.set_session(None).await?;
        }
        Ok(())
    }

    /// Preferencias. Ausentes o corruptas ⇒ las de por defecto, sin error.
    pub async fn prefs(&self) -> Prefs {
        self.read_root_json(PREFS_FILE).await.unwrap_or_default()
    }

    pub async fn set_prefs(&self, prefs: &Prefs) -> Result<(), StoreError> {
        self.write_root_json(PREFS_FILE, prefs).await
    }

    // ------------------------------------------------------------ migración

    /// Migra un autosave global antiguo (`origin` = de dónde salió, p. ej.
    /// `cwd:...`) a un proyecto «Recuperado». Idempotente por (origen, huella)
    /// y SIN tocar jamás el original: el almacén solo recibe sus bytes.
    pub async fn migrate_legacy(
        &self,
        origin: &str,
        bytes: &[u8],
    ) -> Result<MigrationOutcome, StoreError> {
        if bytes.len() > MAX_IMPORT_BYTES {
            return Err(StoreError::TooLarge);
        }
        let fingerprint = Fingerprint::of(bytes);
        let hash = fingerprint.to_string();
        // Un `migrated.json` ilegible se trata como vacío: peor es no recuperar nada.
        let mut entries: Vec<MigratedEntry> =
            self.read_root_json(MIGRATED_FILE).await.unwrap_or_default();
        if entries.iter().any(|e| e.origin == origin && e.hash == hash && e.len == fingerprint.len)
        {
            return Ok(MigrationOutcome::AlreadyMigrated);
        }

        let parsed = std::str::from_utf8(bytes)
            .map_err(|_| "el archivo no es texto UTF-8".to_string())
            .and_then(|t| load_project(t).map_err(|e| e.to_string()));
        let file = match parsed {
            Ok(f) => f,
            Err(why) => {
                // Dañada: se anota como VISTA (sin proyecto) para que el aviso salga una
                // sola vez. Si no se puede anotar, avisará otra vez: no es un error.
                entries.push(MigratedEntry {
                    origin: origin.to_string(),
                    hash,
                    len: fingerprint.len,
                    project: None,
                    at: self.clock.now(),
                });
                let _ = self.write_root_json(MIGRATED_FILE, &entries).await;
                return Ok(MigrationOutcome::Damaged(why));
            }
        };
        if file.document.is_empty() {
            return Ok(MigrationOutcome::Empty);
        }

        let name = ProjectName::parse(&first_free(RECOVERED, &self.taken_names().await?))?;
        let meta = self.write_new(name, bytes, file.version, &file.document).await?;
        entries.push(MigratedEntry {
            origin: origin.to_string(),
            hash,
            len: fingerprint.len,
            project: Some(meta.id),
            at: self.clock.now(),
        });
        if let Err(e) = self.write_root_json(MIGRATED_FILE, &entries).await {
            // Sin registro, el próximo arranque lo migraría otra vez: se deshace.
            let _ = self.vfs.remove_dir_all(&Self::dir(meta.id)?).await;
            return Err(e);
        }
        Ok(MigrationOutcome::Migrated(meta))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 3_600_000;

    #[test]
    fn dias_restantes_redondean_hacia_arriba_y_nunca_son_negativos() {
        let t = UtcMillis(1_000_000);
        let left = |ahora: i64| trash_days_left(t, UtcMillis(ahora));
        assert_eq!(left(t.0), 30);
        assert_eq!(left(t.0 + 1), 30, "29 d 23 h 59 min… = 30 días enteros por redondeo");
        assert_eq!(left(t.0 + DAY), 29);
        assert_eq!(left(t.0 + 29 * DAY), 1);
        assert_eq!(left(t.0 + 30 * DAY - 1), 1, "hasta el último milisegundo: 1 día");
        assert_eq!(left(t.0 + 30 * DAY), 0, "se elimina hoy");
        assert_eq!(left(t.0 + 90 * DAY), 0);
    }

    /// Un reloj atrasado ni da días negativos ni más de la retención, y los
    /// extremos de `i64` no desbordan.
    #[test]
    fn con_el_reloj_atrasado_o_en_los_extremos_no_hay_overflow() {
        let t = UtcMillis(1_000_000);
        for ahora in [t.0 - 1, t.0 - 365 * DAY, i64::MIN / 2, i64::MIN] {
            assert_eq!(trash_days_left(t, UtcMillis(ahora)), 30, "ahora = {ahora}");
        }
        assert_eq!(trash_days_left(UtcMillis(i64::MAX), UtcMillis(0)), 30);
        assert_eq!(trash_days_left(UtcMillis(i64::MIN), UtcMillis(i64::MAX)), 0);
    }
}
