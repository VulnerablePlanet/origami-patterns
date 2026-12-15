//! `DirStore`: TODAS las reglas del almacén, escritas una sola vez sobre el
//! puerto [`Vfs`].
//!
//! Layout (relativo a la raíz del `Vfs`):
//!
//! ```text
//! <uuid>/project.origami   FUENTE DE VERDAD (formato v1 de `formats`)
//! <uuid>/meta.json         caché reconstruible
//! <uuid>/thumb.png         caché reconstruible
//! ```
//!
//! Principios:
//! - `project.origami` manda. `meta.json` y `thumb.png` se reconstruyen o se
//!   ignoran: un cartel caído se repone mirando la estructura, nunca al revés.
//! - Orden de escritura en `save`: `project.origami` (atómico) → `meta.json`.
//!   Un corte entre los dos deja `modified_at` antiguo con documento nuevo:
//!   aceptado, es una fecha de caché.
//! - `list` nunca falla por un proyecto concreto: un proyecto roto aparece
//!   como «dañado» y el resto sigue.
//! - Sin `panic`/`unwrap` ante entrada de usuario o de disco.

use crate::clock::{Clock, UtcMillis};
use crate::error::StoreError;
use crate::fingerprint::Fingerprint;
use crate::id::{IdSource, ProjectId};
use crate::locks::Locks;
use crate::meta::{Health, ListedProject, ProjectMeta, ProjectName};
use crate::thumb::{render_png, Thumb, ThumbPolicy};
use crate::vfs::Vfs;
use crate::vpath::VPath;
use editor_core::document::EditorDocument;
use formats::project::{
    load_project, save_project, version_for, ProjectError, ProjectFile, ViewPrefs,
    PROJECT_VERSION_BASE,
};
use formats::raster::decode_png_rgba8;
use std::collections::BTreeSet;

pub const PROJECT_FILE: &str = "project.origami";
pub const META_FILE: &str = "meta.json";
pub const THUMB_FILE: &str = "thumb.png";

/// Tope de importación (D, spec): 64 MiB. Se comprueba ANTES de parsear.
pub const MAX_IMPORT_BYTES: usize = 64 * 1024 * 1024;

/// Prefijo de los nombres automáticos: «Sin título N».
/// Un `.tmp` más reciente que esto puede ser una escritura EN VUELO de otra
/// instancia: el barrido de `init`/`save` no lo toca (T14.0a). 5 minutos.
pub const TMP_GRACE_MS: i64 = 5 * 60 * 1000;

pub const UNTITLED: &str = "Sin título";
/// Base de los proyectos reconstruidos o migrados: «Recuperado», «Recuperado 2»…
pub const RECOVERED: &str = "Recuperado";
/// Nombre de un proyecto cuyo `.origami` no se puede leer (no hay otro mejor).
pub const DAMAGED_NAME: &str = "Proyecto dañado";

/// Nombres que escribía la app antigua (`proyecto.origami`, `autosave`): no
/// dicen nada del contenido, así que se sustituyen al reconstruir.
const JUNK_NAMES: [&str; 2] = ["proyecto", "autosave"];

#[derive(Debug, Clone, PartialEq)]
pub struct OpenedProject {
    pub file: ProjectFile,
    pub fingerprint: Fingerprint,
    pub meta: ProjectMeta,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub fingerprint: Fingerprint,
    pub meta: ProjectMeta,
    /// `true` si el `.origami` quedó guardado pero `meta.json` no se pudo
    /// actualizar: el documento está a salvo, solo la caché del listado quedó
    /// atrás (se reconstruye sola).
    pub cache_stale: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InitReport {
    /// `.tmp` huérfanos barridos (restos de una escritura interrumpida).
    pub swept_tmp: usize,
    /// Proyectos de la papelera que ya llevaban 30 días y se eliminaron.
    pub purged: usize,
}

pub struct DirStore<V: Vfs, C: Clock, I: IdSource> {
    vfs: V,
    clock: C,
    ids: I,
}

fn is_junk(name: &str) -> bool {
    let t = name.trim();
    t.is_empty() || JUNK_NAMES.iter().any(|j| t.eq_ignore_ascii_case(j))
}

/// Primer `base`, `base 2`, `base 3`… que no está en `taken`.
fn first_free(base: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(base) {
        return base.to_string();
    }
    (2u64..).map(|n| format!("{base} {n}")).find(|c| !taken.contains(c)).expect("rango infinito")
}

/// Menor N ≥ 1 con «Sin título N» libre.
fn first_untitled(taken: &BTreeSet<String>) -> String {
    (1u64..)
        .map(|n| format!("{UNTITLED} {n}"))
        .find(|c| !taken.contains(c))
        .expect("rango infinito")
}

fn damaged_meta(id: ProjectId, at: UtcMillis) -> ProjectMeta {
    ProjectMeta {
        id,
        name: ProjectName::parse(DAMAGED_NAME).expect("nombre constante válido"),
        created_at: at,
        modified_at: at,
        trashed_at: None,
        format_version: PROJECT_VERSION_BASE,
        revision: 0,
    }
}

impl<V: Vfs, C: Clock, I: IdSource> DirStore<V, C, I> {
    pub fn new(vfs: V, clock: C, ids: I) -> Self {
        DirStore { vfs, clock, ids }
    }

    /// El adaptador de archivos (los tests lo usan para inyectar fallos o
    /// preparar escenarios).
    pub fn vfs(&self) -> &V {
        &self.vfs
    }

    pub fn clock(&self) -> &C {
        &self.clock
    }

    fn dir(id: ProjectId) -> Result<VPath, StoreError> {
        Ok(VPath::root().join(&id.as_dir_name())?)
    }

    fn file(id: ProjectId, name: &str) -> Result<VPath, StoreError> {
        Ok(Self::dir(id)?.join(name)?)
    }

    // ---------------------------------------------------------------- init

    /// Prepara el almacén: crea la raíz y barre los `.tmp` huérfanos (de la
    /// raíz y de cada proyecto).
    pub async fn init(&self) -> Result<InitReport, StoreError> {
        let root = VPath::root();
        self.vfs.create_dir_all(&root).await?;
        let mut swept = self.sweep_tmp(&root).await;
        for id in self.project_ids().await? {
            swept += self.sweep_tmp(&Self::dir(id)?).await;
            swept += self.sweep_empty_origami(id).await;
        }
        // Lo vencido en la papelera se elimina al arrancar. Un fallo aquí no impide
        // arrancar: se reintenta la próxima vez.
        let purged = self.purge_expired().await.map_or(0, |p| p.len());
        Ok(InitReport { swept_tmp: swept, purged })
    }

    /// Borra los `*.tmp` (archivos) huérfanos de un directorio. Mejor esfuerzo: un
    /// resto que no se puede borrar no impide nada. Solo toca lo que lleva más de
    /// [`TMP_GRACE_MS`] escrito: uno reciente puede ser la escritura en vuelo de
    /// OTRA instancia (su `rename` fallaría con `NotFound`), y uno con fecha
    /// futura (reloj raro) tampoco se toca.
    async fn sweep_tmp(&self, dir: &VPath) -> usize {
        let now = self.clock.now();
        let Ok(entries) = self.vfs.list_dir(dir).await else { return 0 };
        let mut swept = 0;
        for e in entries.into_iter().filter(|e| !e.is_dir && e.name.ends_with(".tmp")) {
            if let Ok(path) = dir.join(&e.name) {
                let age = match self.vfs.modified_ms(&path).await {
                    Ok(Some(m)) => now.0 - m.0,
                    _ => continue,
                };
                if age < TMP_GRACE_MS {
                    continue;
                }
                if self.vfs.remove_file(&path).await.is_ok() {
                    swept += 1;
                }
            }
        }
        swept
    }

    /// Retira el `project.origami` de 0 bytes de un proyecto SIN `meta.json` válido
    /// (S1): el resto de una creación cuya pestaña murió antes de cerrar el archivo.
    /// Mismo plazo de gracia que los `.tmp` (podría ser la creación EN VUELO de otra
    /// pestaña) y nunca si hay `meta.json` válido: ahí hay un proyecto truncado
    /// que el usuario ve «dañado» y decide él. Mejor esfuerzo; devuelve 1 si lo retiró.
    async fn sweep_empty_origami(&self, id: ProjectId) -> usize {
        let Ok(path) = Self::file(id, PROJECT_FILE) else { return 0 };
        let age = match self.vfs.modified_ms(&path).await {
            Ok(Some(m)) => self.clock.now().0 - m.0,
            _ => return 0,
        };
        if age < TMP_GRACE_MS || self.read_meta(id).await.is_some() {
            return 0;
        }
        match self.vfs.read(&path).await {
            Ok(Some(b)) if b.is_empty() => usize::from(self.vfs.remove_file(&path).await.is_ok()),
            _ => 0,
        }
    }

    /// Ids de las carpetas con nombre válido (lo demás no es un proyecto).
    async fn project_ids(&self) -> Result<Vec<ProjectId>, StoreError> {
        let entries = match self.vfs.list_dir(&VPath::root()).await {
            Ok(e) => e,
            Err(crate::error::VfsError::NotFound) => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let mut ids: Vec<ProjectId> = entries
            .iter()
            .filter(|e| e.is_dir)
            .filter_map(|e| ProjectId::parse(&e.name).ok())
            .collect();
        ids.sort();
        Ok(ids)
    }

    // ---------------------------------------------------------------- meta

    /// Lee `meta.json` si existe, se entiende y su `id` es el de la carpeta.
    async fn read_meta(&self, id: ProjectId) -> Option<ProjectMeta> {
        let bytes = self.vfs.read(&Self::file(id, META_FILE).ok()?).await.ok()??;
        let meta = ProjectMeta::from_json(std::str::from_utf8(&bytes).ok()?)?;
        (meta.id == id).then_some(meta)
    }

    async fn write_meta(&self, meta: &ProjectMeta) -> Result<(), StoreError> {
        let path = Self::file(meta.id, META_FILE)?;
        self.vfs.write_atomic(&path, meta.to_json().as_bytes()).await?;
        Ok(())
    }

    /// Reconstruye los metadatos de un proyecto SIN `meta.json` válido a partir
    /// de su `project.origami` (PS-META-2). `taken` = nombres ya en uso.
    /// `Health::Damaged` si el archivo no se entiende. NO escribe nada.
    /// `None` si el archivo está VACÍO (0 bytes): sin `meta.json` válido (el caso
    /// de aquí) es el resto de una creación que murió antes de escribirlo, no un
    /// proyecto (S1).
    async fn rebuild_meta(
        &self,
        id: ProjectId,
        file_mtime: UtcMillis,
        taken: &BTreeSet<String>,
    ) -> Option<(ProjectMeta, Health)> {
        let bytes = match self.vfs.read(&Self::file(id, PROJECT_FILE).unwrap_or_default()).await {
            Ok(Some(b)) if b.is_empty() => return None,
            Ok(Some(b)) => b,
            Ok(None) => {
                return Some((
                    damaged_meta(id, file_mtime),
                    Health::Damaged("falta el archivo".into()),
                ))
            }
            Err(e) => return Some((damaged_meta(id, file_mtime), Health::Damaged(e.to_string()))),
        };
        let parsed = std::str::from_utf8(&bytes)
            .map_err(|_| ProjectError::Json("el archivo no es texto UTF-8".to_string()))
            .and_then(load_project);
        let file = match parsed {
            Ok(f) => f,
            Err(e) => return Some((damaged_meta(id, file_mtime), Health::Damaged(e.to_string()))),
        };
        let name = if is_junk(&file.name) { None } else { ProjectName::clamp(&file.name) }
            .unwrap_or_else(|| {
                ProjectName::parse(&first_free(RECOVERED, taken)).expect("nombre constante válido")
            });
        let meta = ProjectMeta {
            id,
            name,
            created_at: file_mtime,
            modified_at: file_mtime,
            trashed_at: None,
            format_version: file.version,
            revision: 0,
        };
        // NO se escribe: `list` solo lee (ver `persist_rebuilt_meta`).
        Some((meta, Health::Ok))
    }

    /// Metadatos del proyecto: `None` si la carpeta no tiene `project.origami`
    /// (no es un proyecto). Camino rápido = leer `meta.json`; si no sirve, se
    /// reconstruye pasando por `list` (que conoce los nombres en uso).
    async fn resolve(&self, id: ProjectId) -> Result<Option<(ProjectMeta, Health)>, StoreError> {
        if self.vfs.modified_ms(&Self::file(id, PROJECT_FILE)?).await?.is_none() {
            return Ok(None);
        }
        if let Some(meta) = self.read_meta(id).await {
            return Ok(Some((meta, Health::Ok)));
        }
        let all = self.list().await?;
        Ok(all.into_iter().find(|p| p.meta.id == id).map(|p| (p.meta, p.health)))
    }

    /// Persiste los `meta.json` que `list` reconstruyó en memoria (los marcados
    /// `cache_stale`). Operación APARTE de `list` (que solo lee) y SIN fsync
    /// (`write_atomic_cache`): son una caché reconstruible, el `rename` sigue
    /// siendo atómico. Devuelve cuántos escribió.
    ///
    /// Entre la lista y esta llamada el proyecto pudo cambiar: se omite todo
    /// meta cuyo `meta.json` YA exista y se entienda (otro `save` lo escribió: no
    /// se pisa) o cuyo `.origami` ya no tenga la fecha con la que se reconstruyó
    /// (cambió: el meta está viejo). Un fallo de escritura es de caché: no
    /// detiene a los demás.
    pub async fn persist_rebuilt_meta(&self, metas: &[ProjectMeta]) -> usize {
        let mut written = 0;
        for meta in metas {
            let Ok(origami) = Self::file(meta.id, PROJECT_FILE) else { continue };
            if !matches!(self.vfs.modified_ms(&origami).await, Ok(Some(t)) if t == meta.modified_at)
            {
                continue;
            }
            if self.read_meta(meta.id).await.is_some() {
                continue;
            }
            let Ok(path) = Self::file(meta.id, META_FILE) else { continue };
            if self.vfs.write_atomic_cache(&path, meta.to_json().as_bytes()).await.is_ok() {
                written += 1;
            }
        }
        written
    }

    // ---------------------------------------------------------------- list

    /// Todos los proyectos (activos Y en la papelera: `meta.trashed_at` lo
    /// dice), del más reciente al más antiguo. Lee `meta.json` de cada uno y
    /// NO abre ningún `.origami` mientras el `meta.json` sea válido. Solo LEE: lo
    /// reconstruido en memoria sale con `cache_stale` y se persiste aparte con
    /// `persist_rebuilt_meta` (consulta sin efectos, CQS).
    pub async fn list(&self) -> Result<Vec<ListedProject>, StoreError> {
        let mut listed: Vec<ListedProject> = Vec::new();
        let mut to_rebuild: Vec<(ProjectId, UtcMillis)> = Vec::new();

        for id in self.project_ids().await? {
            let origami = Self::file(id, PROJECT_FILE)?;
            let mtime = match self.vfs.modified_ms(&origami).await {
                Ok(Some(t)) => t,
                Ok(None) => continue, // carpeta sin `.origami`: no es un proyecto, ni se lista ni se borra
                Err(e) => {
                    let health = Health::Damaged(e.to_string());
                    let meta = damaged_meta(id, self.clock.now());
                    listed.push(ListedProject {
                        meta,
                        health,
                        locked_elsewhere: false,
                        cache_stale: false,
                    });
                    continue;
                }
            };
            match self.read_meta(id).await {
                Some(meta) => listed.push(ListedProject {
                    meta,
                    health: Health::Ok,
                    locked_elsewhere: false,
                    cache_stale: false,
                }),
                None => to_rebuild.push((id, mtime)),
            }
        }

        let mut taken: BTreeSet<String> =
            listed.iter().map(|p| p.meta.name.as_str().to_string()).collect();
        for (id, mtime) in to_rebuild {
            let Some((meta, health)) = self.rebuild_meta(id, mtime, &taken).await else {
                continue; // `.origami` vacío y sin `meta.json`: resto de una creación truncada
            };
            taken.insert(meta.name.as_str().to_string());
            let cache_stale = health == Health::Ok;
            listed.push(ListedProject { meta, health, locked_elsewhere: false, cache_stale });
        }

        listed.sort_by(|a, b| {
            b.meta.modified_at.cmp(&a.meta.modified_at).then_with(|| a.meta.id.cmp(&b.meta.id))
        });
        Ok(listed)
    }

    /// Como `list`, pero marca `locked_elsewhere` en los proyectos que OTRA
    /// instancia tiene abiertos para editar. Solo MIRA los bloqueos.
    pub async fn list_with_locks<L: Locks>(
        &self,
        locks: &L,
    ) -> Result<Vec<ListedProject>, StoreError> {
        let mut listed = self.list().await?;
        for p in &mut listed {
            p.locked_elsewhere = locks.is_locked_elsewhere(p.meta.id).await;
        }
        Ok(listed)
    }

    // -------------------------------------------------------------- create

    /// Un id que no colisiona con ninguna carpeta existente.
    async fn fresh_id(&self) -> Result<ProjectId, StoreError> {
        for _ in 0..16 {
            let id = self.ids.new_id();
            if self.vfs.modified_ms(&Self::dir(id)?).await?.is_none() {
                return Ok(id);
            }
        }
        Err(StoreError::Io("no se pudo generar un identificador libre".to_string()))
    }

    async fn taken_names(&self) -> Result<BTreeSet<String>, StoreError> {
        Ok(self.list().await?.into_iter().map(|p| p.meta.name.as_str().to_string()).collect())
    }

    /// Escribe un proyecto NUEVO: carpeta, `project.origami`, `meta.json` y
    /// miniatura. Si algo falla, borra la carpeta (sin residuos).
    async fn write_new(
        &self,
        name: ProjectName,
        origami_bytes: &[u8],
        file_version: u32,
        thumb_doc: &EditorDocument,
    ) -> Result<ProjectMeta, StoreError> {
        let id = self.fresh_id().await?;
        let now = self.clock.now();
        let meta = ProjectMeta {
            id,
            name,
            created_at: now,
            modified_at: now,
            trashed_at: None,
            format_version: file_version,
            revision: 0,
        };
        let dir = Self::dir(id)?;
        let result: Result<(), StoreError> = async {
            self.vfs.create_dir_all(&dir).await?;
            self.vfs.write_atomic(&Self::file(id, PROJECT_FILE)?, origami_bytes).await?;
            self.write_meta(&meta).await
        }
        .await;
        if let Err(e) = result {
            let _ = self.vfs.remove_dir_all(&dir).await;
            return Err(e);
        }
        self.write_thumb(id, thumb_doc, ThumbPolicy::regenerate()).await;
        Ok(meta)
    }

    /// Crea un proyecto vacío. `None` → «Sin título N» (menor N ≥ 1 libre entre
    /// activos Y papelera); `Some` → ese nombre (validado).
    pub async fn create(&self, name: Option<&str>) -> Result<ProjectMeta, StoreError> {
        let name = match name {
            Some(n) => ProjectName::parse(n)?,
            None => {
                let taken = self.taken_names().await?;
                ProjectName::parse(&first_untitled(&taken))?
            }
        };
        let doc = EditorDocument::default();
        let bytes = save_project(name.as_str(), &doc, None).into_bytes();
        self.write_new(name, &bytes, version_for(&doc), &doc).await
    }

    // ----------------------------------------------------------- open/save

    pub async fn open(&self, id: ProjectId) -> Result<OpenedProject, StoreError> {
        let bytes =
            self.vfs.read(&Self::file(id, PROJECT_FILE)?).await?.ok_or(StoreError::NotFound)?;
        if bytes.is_empty() && self.read_meta(id).await.is_none() {
            return Err(StoreError::NotFound); // resto de una creación truncada (S1)
        }
        let fingerprint = Fingerprint::of(&bytes);
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| ProjectError::Json("el archivo no es texto UTF-8".to_string()))?;
        let file = load_project(text)?;
        let (meta, _) = self.resolve(id).await?.ok_or(StoreError::NotFound)?;
        Ok(OpenedProject { file, fingerprint, meta })
    }

    /// Guarda el documento. `expected` = la huella con la que se abrió: si el
    /// disco ya no la tiene, otra ventana guardó antes ⇒ `Conflict` SIN escribir.
    /// El nombre del `.origami` es el del `meta.json` (el nombre es del almacén).
    pub async fn save(
        &self,
        id: ProjectId,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
        expected: Option<Fingerprint>,
        thumb: ThumbPolicy,
    ) -> Result<Saved, StoreError> {
        let (mut meta, health) = self.resolve(id).await?.ok_or(StoreError::NotFound)?;
        if let Health::Damaged(reason) = health {
            return Err(StoreError::Format(ProjectError::CorruptDocument(reason)));
        }
        if meta.trashed_at.is_some() {
            return Err(StoreError::InTrash);
        }
        let origami = Self::file(id, PROJECT_FILE)?;
        let current = self.vfs.read(&origami).await?.ok_or(StoreError::NotFound)?;
        let current_fp = Fingerprint::of(&current);
        if let Some(expected) = expected {
            if expected != current_fp {
                return Err(StoreError::Conflict { current: current_fp });
            }
        }

        let bytes = save_project(meta.name.as_str(), document, view).into_bytes();
        if bytes == current {
            // Bytes idénticos = nada cambió: ni `.origami`, ni `meta.json`, ni
            // `revision`/`modified_at` (abrir y cerrar sin tocar no es una edición).
            // La miniatura sí sigue su política (puede faltar) y se barren los residuos.
            // Efecto aceptado: un `meta.json` atrasado (`cache_stale`) no se repara
            // aquí; se repara con el siguiente cambio real.
            self.write_thumb(id, document, thumb).await;
            self.sweep_tmp(&Self::dir(id)?).await;
            return Ok(Saved { fingerprint: current_fp, meta, cache_stale: false });
        }
        self.vfs.write_atomic(&origami, &bytes).await?;
        let fingerprint = Fingerprint::of(&bytes);

        meta.modified_at = self.clock.now();
        meta.revision += 1;
        meta.format_version = version_for(document);
        // El documento YA está a salvo: si la caché no se puede escribir, se avisa
        // con `cache_stale` en vez de fallar (un error aquí haría creer que se
        // perdió el trabajo y descuadraría la huella que lleva el cliente).
        let cache_stale = self.write_meta(&meta).await.is_err();
        self.write_thumb(id, document, thumb).await;
        self.sweep_tmp(&Self::dir(id)?).await;
        Ok(Saved { fingerprint, meta, cache_stale })
    }

    async fn write_thumb(&self, id: ProjectId, document: &EditorDocument, policy: ThumbPolicy) {
        let ThumbPolicy::Regenerate { max_bytes } = policy else { return };
        let Some(png) = render_png(document, max_bytes) else { return };
        if let Ok(path) = Self::file(id, THUMB_FILE) {
            let _ = self.vfs.write_atomic(&path, &png).await;
        }
    }

    // -------------------------------------------------------------- rename

    /// Cambia el nombre. NO toca `modified_at` (decisión de la spec); el
    /// `.origami` recoge el nombre en el siguiente `save`.
    pub async fn rename(&self, id: ProjectId, name: &str) -> Result<ProjectMeta, StoreError> {
        let name = ProjectName::parse(name)?;
        let (mut meta, _) = self.resolve(id).await?.ok_or(StoreError::NotFound)?;
        meta.name = name;
        self.write_meta(&meta).await?;
        Ok(meta)
    }

    // ------------------------------------------------------ export/import

    /// Los bytes de `project.origami` de un proyecto activo, en la papelera o dañado.
    /// TAL CUAL, salvo un caso: si el proyecto se renombró después de su último
    /// guardado, la COPIA exportada lleva el nombre actual por dentro (si no, al
    /// reimportarla mandaría el nombre viejo). Solo cambia ese campo (`with_name`); el
    /// archivo del almacén no se toca (no cambia su huella ni molesta a otra ventana).
    pub async fn export(&self, id: ProjectId) -> Result<Vec<u8>, StoreError> {
        let bytes =
            self.vfs.read(&Self::file(id, PROJECT_FILE)?).await?.ok_or(StoreError::NotFound)?;
        // Sin meta (o ilegible) no hay nombre fiable: se entregan los bytes tal cual.
        let Some(meta) = self.read_meta(id).await else { return Ok(bytes) };
        let patched = std::str::from_utf8(&bytes).ok().and_then(|text| {
            let current = formats::project::load_project(text).ok()?;
            (current.name != meta.name.as_str())
                .then(|| formats::project::with_name(text, meta.name.as_str()))
                .flatten()
        });
        Ok(patched.map_or(bytes, String::into_bytes))
    }

    /// Crea un proyecto NUEVO (id nuevo, nunca sobrescribe) desde los bytes de
    /// un `.origami`. Nombre: el interno si lo hay; si no, `suggested`; si
    /// tampoco, «Sin título N». Un archivo inválido NO deja carpeta.
    pub async fn import(&self, bytes: &[u8], suggested: &str) -> Result<ProjectMeta, StoreError> {
        if bytes.len() > MAX_IMPORT_BYTES {
            return Err(StoreError::TooLarge);
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|_| ProjectError::Json("el archivo no es texto UTF-8".to_string()))?;
        let file = load_project(text)?;
        let internal = if is_junk(&file.name) { None } else { ProjectName::clamp(&file.name) };
        let name = match internal.or_else(|| ProjectName::clamp(suggested)) {
            Some(n) => n,
            None => {
                let taken = self.taken_names().await?;
                ProjectName::parse(&first_untitled(&taken))?
            }
        };
        self.write_new(name, bytes, file.version, &file.document).await
    }

    // ----------------------------------------------------------- thumbnail

    /// La miniatura decodificada, o `None` si falta o no se entiende (es una caché).
    pub async fn thumbnail(&self, id: ProjectId) -> Result<Option<Thumb>, StoreError> {
        let Some(bytes) = self.vfs.read(&Self::file(id, THUMB_FILE)?).await? else {
            return Ok(None);
        };
        Ok(decode_png_rgba8(&bytes).ok().map(|(width, height, rgba)| Thumb { width, height, rgba }))
    }
}

mod lifecycle;
pub use lifecycle::{
    trash_days_left, MigrationOutcome, Prefs, SessionState, MIGRATED_FILE, PREFS_FILE,
    SESSION_FILE, TRASH_RETENTION_MS,
};

#[cfg(test)]
mod tests;
