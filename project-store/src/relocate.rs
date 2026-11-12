//! Cambiar la carpeta de proyectos: «Mover mis proyectos» (PM-LOC-3).
//!
//! `relocate` es genérica sobre DOS `Vfs` (origen y destino) y solo COPIA: el
//! origen no se toca. Cada proyecto se copia, se relee del destino y se compara
//! su huella con la del original; lo que no se puede verificar cuenta como
//! fallo. Quien llama (el cliente) cambia `config.json` SOLO si el informe
//! dice `succeeded()`, y borrar la copia antigua exige una confirmación
//! explícita (`delete_old_copy` pide un token [`Confirmed`]).
//!
//! Qué se copia de cada `<uuid>/`: `project.origami`, `meta.json` y
//! `thumb.png`. NUNCA `lock`, `lock.json` ni `*.tmp`, ni nada ajeno.

use crate::clock::UtcMillis;
use crate::error::{StoreError, VfsError};
use crate::fingerprint::Fingerprint;
use crate::id::ProjectId;
use crate::locks::Locks;
use crate::meta::ProjectMeta;
use crate::store::{META_FILE, MIGRATED_FILE, PREFS_FILE, PROJECT_FILE, SESSION_FILE, THUMB_FILE};
use crate::vfs::Vfs;
use crate::vpath::VPath;

/// Un proyecto que no se pudo copiar o verificar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelocateFailure {
    /// Qué se estaba copiando (un id de proyecto o el nombre de un archivo propio).
    pub what: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelocateReport {
    /// Copiados al destino y VERIFICADOS por huella.
    pub copied: Vec<ProjectId>,
    /// La huella de `project.origami` del ORIGEN en el momento de copiarlo. Al
    /// borrar la copia antigua se revalida: si otra instancia lo editó después, no
    /// se borra (S2).
    pub fingerprints: std::collections::BTreeMap<ProjectId, Fingerprint>,
    /// Abiertos por otra instancia: no se tocan (se enumeran para el usuario).
    pub skipped_locked: Vec<ProjectId>,
    /// Ya estaban en el destino con un `modified_at` igual o más reciente: se
    /// conserva el del destino.
    pub kept_destination: Vec<ProjectId>,
    /// Ya estaban en el destino pero más antiguos: los sustituye el del origen
    /// (también están en `copied`).
    pub replaced_destination: Vec<ProjectId>,
    pub failed: Vec<RelocateFailure>,
    /// `session.json`, `migrated.json`, `prefs.json` que viajaron.
    pub extras_copied: Vec<String>,
    /// Los que ya existían en el destino y se respetaron.
    pub extras_kept_destination: Vec<String>,
}

impl RelocateReport {
    /// ¿Se puede cambiar la ruta? Solo si NADA falló (los omitidos por bloqueo
    /// no son un fallo: se enumeran y el usuario decide).
    pub fn succeeded(&self) -> bool {
        self.failed.is_empty()
    }
}

/// Los archivos propios del almacén que viajan con los proyectos.
const EXTRAS: [&str; 3] = [SESSION_FILE, MIGRATED_FILE, PREFS_FILE];

fn failure(what: &str, reason: impl std::fmt::Display) -> RelocateFailure {
    RelocateFailure { what: what.to_string(), reason: reason.to_string() }
}

/// `modified_at` de un proyecto: el de su `meta.json`, o la fecha del archivo
/// si no hay (o no se entiende).
async fn modified_of<V: Vfs>(vfs: &V, dir: &VPath) -> Option<UtcMillis> {
    if let Ok(Some(bytes)) = vfs.read(&dir.join(META_FILE).ok()?).await {
        if let Some(meta) = std::str::from_utf8(&bytes).ok().and_then(ProjectMeta::from_json) {
            return Some(meta.modified_at);
        }
    }
    vfs.modified_ms(&dir.join(PROJECT_FILE).ok()?).await.ok().flatten()
}

/// Copia UN proyecto: `project.origami` (releído y comparado por huella), luego
/// `meta.json`, luego la miniatura (una caché: su fallo no cuenta).
async fn copy_one<A: Vfs, B: Vfs>(from: &A, to: &B, dir: &VPath) -> Result<Fingerprint, String> {
    let origami = dir.join(PROJECT_FILE).map_err(|e| e.to_string())?;
    let bytes = from
        .read(&origami)
        .await
        .map_err(|e| format!("no se pudo leer {PROJECT_FILE}: {e}"))?
        .ok_or_else(|| format!("{PROJECT_FILE} ya no existe"))?;
    to.create_dir_all(dir).await.map_err(|e| format!("no se pudo crear la carpeta: {e}"))?;
    to.write_atomic(&origami, &bytes)
        .await
        .map_err(|e| format!("no se pudo escribir {PROJECT_FILE}: {e}"))?;
    let written = to
        .read(&origami)
        .await
        .map_err(|e| format!("no se pudo releer {PROJECT_FILE}: {e}"))?
        .unwrap_or_default();
    let fingerprint = Fingerprint::of(&bytes);
    if Fingerprint::of(&written) != fingerprint {
        return Err("la huella del destino no coincide con la del original".to_string());
    }
    // `meta.json` lleva el nombre y la papelera: perderlo cambia el proyecto.
    let meta = dir.join(META_FILE).map_err(|e| e.to_string())?;
    if let Some(m) =
        from.read(&meta).await.map_err(|e| format!("no se pudo leer {META_FILE}: {e}"))?
    {
        to.write_atomic(&meta, &m)
            .await
            .map_err(|e| format!("no se pudo escribir {META_FILE}: {e}"))?;
    }
    let thumb = dir.join(THUMB_FILE).map_err(|e| e.to_string())?;
    if let Ok(Some(t)) = from.read(&thumb).await {
        let _ = to.write_atomic(&thumb, &t).await;
    }
    Ok(fingerprint)
}

/// Copia todos los proyectos (activos y en papelera) de `from` a `to`.
pub async fn relocate<A: Vfs, B: Vfs, L: Locks>(
    from: &A,
    to: &B,
    locks: &L,
) -> Result<RelocateReport, StoreError> {
    let root = VPath::root();
    let entries = match from.list_dir(&root).await {
        Ok(e) => e,
        Err(VfsError::NotFound) => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    to.create_dir_all(&root).await?;
    let mut ids: Vec<ProjectId> = entries
        .iter()
        .filter(|e| e.is_dir)
        .filter_map(|e| ProjectId::parse(&e.name).ok())
        .collect();
    ids.sort();

    let mut report = RelocateReport::default();
    for id in ids {
        let dir = root.join(&id.as_dir_name())?;
        let origami = dir.join(PROJECT_FILE)?;
        // Una carpeta sin `.origami` no es un proyecto: ni se copia ni se toca.
        match from.modified_ms(&origami).await {
            Ok(Some(_)) => {}
            Ok(None) => continue,
            Err(e) => {
                report.failed.push(failure(&id.as_dir_name(), e));
                continue;
            }
        }
        if locks.is_locked_elsewhere(id).await {
            report.skipped_locked.push(id);
            continue;
        }
        let existed = matches!(to.modified_ms(&dir.join(PROJECT_FILE)?).await, Ok(Some(_)));
        if existed {
            // Mismo `ProjectId` en el destino: gana el más reciente (a igualdad,
            // el del destino: no se pisa lo que ya estaba).
            let (src, dst) = (modified_of(from, &dir).await, modified_of(to, &dir).await);
            if dst >= src {
                report.kept_destination.push(id);
                continue;
            }
        }
        match copy_one(from, to, &dir).await {
            Ok(fingerprint) => {
                report.fingerprints.insert(id, fingerprint);
                report.copied.push(id);
                if existed {
                    report.replaced_destination.push(id);
                }
            }
            Err(reason) => {
                report.failed.push(failure(&id.as_dir_name(), reason));
                if !existed {
                    // Sin carpetas a medias en el destino. Si ya había una (más
                    // vieja), cada archivo se escribe atómico: sigue íntegra.
                    let _ = to.remove_dir_all(&dir).await;
                }
            }
        }
    }

    for name in EXTRAS {
        let path = root.join(name)?;
        let bytes = match from.read(&path).await {
            Ok(Some(b)) => b,
            Ok(None) => continue,
            Err(e) => {
                report.failed.push(failure(name, e));
                continue;
            }
        };
        if matches!(to.modified_ms(&path).await, Ok(Some(_))) {
            report.extras_kept_destination.push(name.to_string());
        } else {
            match to.write_atomic(&path, &bytes).await {
                Ok(()) => report.extras_copied.push(name.to_string()),
                Err(e) => report.failed.push(failure(name, e)),
            }
        }
    }
    Ok(report)
}

/// Prueba de que el usuario confirmó borrar la copia antigua. No hay otra
/// forma de obtenerla que pedirla explícitamente: ningún camino automático
/// puede llamar a `delete_old_copy` «sin querer».
#[derive(Debug, Clone, Copy)]
pub struct Confirmed(());

impl Confirmed {
    /// Se llama SOLO desde la acción explícita del usuario en la interfaz.
    pub fn by_explicit_user_action() -> Self {
        Confirmed(())
    }
}

/// Lo que `delete_old_copy` borró.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeleteReport {
    pub removed_projects: Vec<ProjectId>,
    pub removed_files: Vec<String>,
    /// Copiados que NO se borraron porque el original cambió (o no se pudo
    /// comprobar) desde que se copió: el usuario los sigue teniendo en la carpeta antigua.
    pub kept_changed: Vec<ProjectId>,
    pub failed: Vec<RelocateFailure>,
}

/// Borra del ORIGEN lo que `relocate` copió y verificó: las carpetas
/// `<uuid>` de `report.copied` y los archivos propios que viajaron. No borra
/// la raíz, ni archivos ajenos, ni proyectos omitidos o que se conservaron del
/// destino, y NO los que cambiaron en el origen tras copiarlos (S2). Exige un
/// movimiento sin fallos.
pub async fn delete_old_copy<A: Vfs>(
    from: &A,
    report: &RelocateReport,
    _confirmed: Confirmed,
) -> Result<DeleteReport, StoreError> {
    if !report.succeeded() {
        return Err(StoreError::Io(
            "el movimiento no terminó bien: no se borra la copia antigua".to_string(),
        ));
    }
    let mut out = DeleteReport::default();
    for id in &report.copied {
        let dir = VPath::root().join(&id.as_dir_name())?;
        // Otra instancia que siga apuntando a la carpeta vieja pudo editar el
        // proyecto DESPUÉS de copiarlo: si la huella ya no es la copiada (o no
        // consta cuál era), borrarlo perdería esa edición. Se conserva y se dice.
        match from.read(&dir.join(PROJECT_FILE)?).await {
            Ok(Some(now)) => {
                if report.fingerprints.get(id) != Some(&Fingerprint::of(&now)) {
                    out.kept_changed.push(*id);
                    continue;
                }
            }
            Ok(None) | Err(VfsError::NotFound) => {}
            Err(e) => {
                out.failed.push(failure(&id.as_dir_name(), e));
                continue;
            }
        }
        match from.remove_dir_all(&dir).await {
            Ok(()) => out.removed_projects.push(*id),
            Err(VfsError::NotFound) => {}
            Err(e) => out.failed.push(failure(&id.as_dir_name(), e)),
        }
    }
    for name in &report.extras_copied {
        // Solo los tres archivos propios, aunque el informe diga otra cosa.
        let Some(name) = EXTRAS.iter().find(|n| **n == name.as_str()) else { continue };
        match from.remove_file(&VPath::root().join(name)?).await {
            Ok(()) => out.removed_files.push((*name).to_string()),
            Err(VfsError::NotFound) => {}
            Err(e) => out.failed.push(failure(name, e)),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on::block_on;
    use crate::clock::Clock;
    use crate::contract::{new_store, random_document, rich_document, TestStore};
    use crate::error::VfsError;
    use crate::locks::MemLocks;
    use crate::mem_vfs::{Fault, MemVfs, Op};
    use crate::store::{PREFS_FILE, SESSION_FILE};
    use crate::thumb::ThumbPolicy;
    use crate::vfs::DirEntry;
    use crate::vpath::VPath;
    use std::future::Future;

    fn run<T>(f: impl Future<Output = T>) -> T {
        block_on(f).expect("MemVfs resuelve al instante")
    }

    fn file(id: ProjectId, name: &str) -> VPath {
        VPath::root().join(&id.as_dir_name()).unwrap().join(name).unwrap()
    }

    fn root_file(name: &str) -> VPath {
        VPath::root().join(name).unwrap()
    }

    struct Fixture {
        src: TestStore<MemVfs>,
        src_clock: crate::contract::SharedClock,
        dst: TestStore<MemVfs>,
        dst_clock: crate::contract::SharedClock,
        activo: ProjectId,
        papelera: ProjectId,
    }

    /// Origen con un proyecto activo y otro en la papelera; destino vacío.
    async fn fixture() -> Fixture {
        let (src, src_clock) = new_store(MemVfs::new()).await;
        let (dst, dst_clock) = new_store(MemVfs::new()).await;
        let activo = src.create(Some("Grulla")).await.unwrap().id;
        src.save(activo, &rich_document(), None, None, ThumbPolicy::regenerate()).await.unwrap();
        let papelera = src.create(Some("Rana")).await.unwrap().id;
        src.save(papelera, &random_document(5, 4), None, None, ThumbPolicy::regenerate())
            .await
            .unwrap();
        src_clock.0.advance(1_000);
        src.trash(papelera).await.unwrap();
        Fixture { src, src_clock, dst, dst_clock, activo, papelera }
    }

    fn sorted(mut v: Vec<ProjectId>) -> Vec<ProjectId> {
        v.sort();
        v
    }

    async fn bytes(vfs: &MemVfs, path: &VPath) -> Option<Vec<u8>> {
        vfs.read(path).await.unwrap()
    }

    fn no_locks() -> MemLocks {
        MemLocks::new("yo")
    }

    /// Copia activos y papelera; los archivos son idénticos byte a byte.
    #[test]
    fn copia_activos_y_papelera_verificados() {
        run(async {
            let f = fixture().await;
            f.src.set_session(Some(f.activo)).await.unwrap();
            f.src
                .set_prefs(&crate::store::Prefs {
                    sort: Some("nombre".into()),
                    durability_ack: true,
                })
                .await
                .unwrap();
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();

            assert!(r.succeeded());
            assert_eq!(sorted(r.copied.clone()), sorted(vec![f.activo, f.papelera]));
            assert!(r.skipped_locked.is_empty() && r.kept_destination.is_empty());
            for id in [f.activo, f.papelera] {
                for name in ["project.origami", "meta.json", "thumb.png"] {
                    let a = bytes(f.src.vfs(), &file(id, name)).await;
                    assert!(a.is_some(), "{name} existe en el origen");
                    assert_eq!(a, bytes(f.dst.vfs(), &file(id, name)).await, "{name} idéntico");
                }
            }
            // El destino los entiende: el de la papelera sigue en la papelera.
            let listado = f.dst.list().await.unwrap();
            assert_eq!(listado.len(), 2);
            assert!(listado
                .iter()
                .find(|p| p.meta.id == f.papelera)
                .unwrap()
                .meta
                .trashed_at
                .is_some());
            assert!(listado
                .iter()
                .find(|p| p.meta.id == f.activo)
                .unwrap()
                .meta
                .trashed_at
                .is_none());
            assert_eq!(f.dst.open(f.activo).await.unwrap().file.document, rich_document());
            // Los datos propios del almacén viajan.
            assert_eq!(f.dst.session().await.active, Some(f.activo));
            assert_eq!(f.dst.prefs().await.sort.as_deref(), Some("nombre"));
            assert_eq!(r.extras_copied.len(), 2, "{:?}", r.extras_copied);
            // El origen queda intacto.
            assert_eq!(f.src.list().await.unwrap().len(), 2);
        });
    }

    #[test]
    fn omite_y_enumera_los_bloqueados_por_otra_instancia() {
        run(async {
            let f = fixture().await;
            let otra = MemLocks::new("otra ventana");
            let yo = otra.peer("yo");
            otra.acquire(f.activo).await.unwrap();
            let r = relocate(f.src.vfs(), f.dst.vfs(), &yo).await.unwrap();
            assert_eq!(r.skipped_locked, vec![f.activo]);
            assert_eq!(r.copied, vec![f.papelera]);
            assert!(r.succeeded(), "omitir no es fallar");
            let dir = VPath::root().join(&f.activo.as_dir_name()).unwrap();
            assert_eq!(f.dst.vfs().modified_ms(&dir).await.unwrap(), None, "ni la carpeta");
            // Lo suyo propio NO es «bloqueado por otra».
            let r = relocate(f.src.vfs(), f.dst.vfs(), &otra).await.unwrap();
            assert!(r.skipped_locked.is_empty());
            assert_eq!(r.kept_destination, vec![f.papelera], "ya estaba (igual de reciente)");
        });
    }

    /// Nunca viajan `lock`, `lock.json`, `*.tmp` ni lo ajeno.
    #[test]
    fn no_copia_bloqueos_temporales_ni_archivos_ajenos() {
        run(async {
            let f = fixture().await;
            let v = f.src.vfs();
            for name in ["lock", "lock.json", "project.origami.1-0.tmp", "notas.txt"] {
                v.put(&file(f.activo, name), b"x");
            }
            v.put(&root_file("suelto.tmp"), b"x");
            v.put(&root_file("ajeno.txt"), b"x");
            v.put(&VPath::root().join("no-es-un-proyecto").unwrap().join("a").unwrap(), b"x");
            // Un uuid válido pero SIN `.origami` (un resto): ni se copia ni cuenta como fallo.
            let huerfano = crate::id::RandomIdsForTests::new(99);
            let huerfano = crate::id::IdSource::new_id(&huerfano);
            v.put(&file(huerfano, "meta.json"), b"{}");
            let informe = relocate(v, f.dst.vfs(), &no_locks()).await.unwrap();
            assert!(informe.succeeded() && informe.copied.len() == 2, "{informe:?}");
            let mut llegados = f.dst.vfs().file_keys();
            llegados.sort();
            for k in &llegados {
                let nombre = k.rsplit('/').next().unwrap();
                assert!(
                    ["project.origami", "meta.json", "thumb.png", SESSION_FILE, PREFS_FILE]
                        .contains(&nombre)
                        || nombre == "migrated.json",
                    "llegó algo que no debía: {k}"
                );
            }
            assert!(!llegados.iter().any(|k| k.contains("no-es-un-proyecto")));
        });
    }

    /// PM-LOC-3: mismo `ProjectId` en el destino ⇒ gana el `modified_at` más
    /// reciente, y se informa.
    #[test]
    fn con_el_mismo_id_conserva_el_mas_reciente_e_informa() {
        run(async {
            let f = fixture().await;
            relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();

            // (a) El ORIGEN es más nuevo: sustituye al del destino.
            f.src_clock.0.advance(10_000);
            let nuevo = random_document(9, 6);
            f.src.save(f.activo, &nuevo, None, None, ThumbPolicy::Skip).await.unwrap();
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert_eq!(r.replaced_destination, vec![f.activo]);
            assert!(r.copied.contains(&f.activo));
            assert_eq!(f.dst.open(f.activo).await.unwrap().file.document, nuevo);

            // (b) El DESTINO es más nuevo: se conserva, el origen no lo pisa.
            f.dst_clock.0.set(f.src_clock.now().0 + 50_000);
            let ganador = random_document(10, 3);
            f.dst.save(f.activo, &ganador, None, None, ThumbPolicy::Skip).await.unwrap();
            let antes = bytes(f.dst.vfs(), &file(f.activo, "project.origami")).await;
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert!(r.kept_destination.contains(&f.activo));
            assert!(!r.copied.contains(&f.activo) && r.replaced_destination.is_empty());
            assert_eq!(bytes(f.dst.vfs(), &file(f.activo, "project.origami")).await, antes);
            assert_eq!(f.dst.open(f.activo).await.unwrap().file.document, ganador);
            assert!(r.succeeded());
        });
    }

    /// Los datos propios del destino que ya existen se respetan.
    #[test]
    fn no_pisa_los_datos_propios_que_ya_hay_en_el_destino() {
        run(async {
            let f = fixture().await;
            f.src.set_session(Some(f.activo)).await.unwrap();
            f.dst.set_session(Some(f.papelera)).await.unwrap();
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert_eq!(f.dst.session().await.active, Some(f.papelera));
            assert_eq!(r.extras_kept_destination, vec![SESSION_FILE.to_string()]);
        });
    }

    /// Un fallo a mitad ⇒ informe de copia PARCIAL, sin declarar éxito, y la
    /// carpeta a medias no se queda en el destino.
    #[test]
    fn un_fallo_a_mitad_se_informa_y_no_declara_exito() {
        run(async {
            let f = fixture().await;
            // El destino se queda sin espacio al escribir el PRIMER .origami.
            f.dst.vfs().inject(Op::Write, "project.origami", Fault::Quota, Some(1));
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert!(!r.succeeded());
            assert_eq!(r.failed.len(), 1, "{:?}", r.failed);
            assert_eq!(r.copied.len(), 1, "el otro sí se copió");
            let fallido =
                [f.activo, f.papelera].into_iter().find(|id| !r.copied.contains(id)).unwrap();
            assert_eq!(r.failed[0].what, fallido.as_dir_name());
            let dir = VPath::root().join(&fallido.as_dir_name()).unwrap();
            assert_eq!(f.dst.vfs().modified_ms(&dir).await.unwrap(), None, "sin carpeta a medias");
            // Reintentar completa lo que faltaba.
            let r2 = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert!(r2.succeeded());
            assert_eq!(f.dst.list().await.unwrap().len(), 2);
        });
    }

    /// Perder el `meta.json` al copiar (el nombre, la papelera) también es un fallo.
    #[test]
    fn un_fallo_al_copiar_el_meta_tambien_es_un_fallo() {
        run(async {
            let f = fixture().await;
            f.dst.vfs().inject(Op::Write, "meta.json", Fault::Io("x".into()), Some(1));
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert!(!r.succeeded());
            assert_eq!(r.failed.len(), 1);
        });
    }

    /// Un fallo con la miniatura (una caché) NO impide el éxito.
    #[test]
    fn la_miniatura_es_una_cache_y_su_fallo_no_es_un_fallo() {
        run(async {
            let f = fixture().await;
            f.dst.vfs().inject(Op::Write, "thumb.png", Fault::Io("x".into()), None);
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert!(r.succeeded(), "{:?}", r.failed);
            assert_eq!(r.copied.len(), 2);
        });
    }

    /// Un `Vfs` que corrompe en silencio lo que se escribe en `project.origami`:
    /// solo la RELECTURA con huella lo delata.
    struct Corrupting(MemVfs);

    impl Vfs for Corrupting {
        async fn read(&self, p: &VPath) -> Result<Option<Vec<u8>>, VfsError> {
            self.0.read(p).await
        }
        async fn write_atomic(&self, p: &VPath, b: &[u8]) -> Result<(), VfsError> {
            let mut b = b.to_vec();
            if p.file_name() == Some("project.origami") {
                if let Some(last) = b.last_mut() {
                    *last ^= 1;
                }
            }
            self.0.write_atomic(p, &b).await
        }
        async fn list_dir(&self, d: &VPath) -> Result<Vec<DirEntry>, VfsError> {
            self.0.list_dir(d).await
        }
        async fn create_dir_all(&self, d: &VPath) -> Result<(), VfsError> {
            self.0.create_dir_all(d).await
        }
        async fn remove_file(&self, p: &VPath) -> Result<(), VfsError> {
            self.0.remove_file(p).await
        }
        async fn remove_dir_all(&self, d: &VPath) -> Result<(), VfsError> {
            self.0.remove_dir_all(d).await
        }
        async fn modified_ms(
            &self,
            p: &VPath,
        ) -> Result<Option<crate::clock::UtcMillis>, VfsError> {
            self.0.modified_ms(p).await
        }
    }

    #[test]
    fn relee_el_destino_y_compara_la_huella() {
        run(async {
            let f = fixture().await;
            let malo = Corrupting(MemVfs::new());
            let r = relocate(f.src.vfs(), &malo, &no_locks()).await.unwrap();
            assert!(!r.succeeded());
            assert_eq!(r.failed.len(), 2);
            assert!(r.failed[0].reason.contains("huella"), "{}", r.failed[0].reason);
            assert!(r.copied.is_empty(), "lo no verificado no cuenta como copiado");
            // Y sin verificar no se deja basura en el destino.
            assert!(malo.0.file_keys().iter().all(|k| !k.ends_with("project.origami")));
        });
    }

    #[test]
    fn un_origen_vacio_o_inexistente_no_falla() {
        run(async {
            let (dst, _) = new_store(MemVfs::new()).await;
            let r = relocate(&MemVfs::new(), dst.vfs(), &no_locks()).await.unwrap();
            assert!(r.succeeded() && r.copied.is_empty());
        });
    }

    // ---------------------------------------------------- delete_old_copy

    #[test]
    fn borra_solo_lo_copiado_y_verificado() {
        run(async {
            let f = fixture().await;
            let v = f.src.vfs();
            v.put(&root_file("ajeno.txt"), b"mio");
            v.put(&VPath::root().join("carpeta-ajena").unwrap().join("a.txt").unwrap(), b"mio");
            f.src.set_session(Some(f.activo)).await.unwrap();
            // Uno bloqueado por otra instancia: no se copia, así que NO se borra.
            let otra = MemLocks::new("otra");
            let yo = otra.peer("yo");
            otra.acquire(f.activo).await.unwrap();
            let r = relocate(v, f.dst.vfs(), &yo).await.unwrap();

            let d = delete_old_copy(v, &r, Confirmed::by_explicit_user_action()).await.unwrap();
            assert_eq!(d.removed_projects, vec![f.papelera]);
            assert!(d.failed.is_empty());
            let activo_dir = VPath::root().join(&f.activo.as_dir_name()).unwrap();
            let papelera_dir = VPath::root().join(&f.papelera.as_dir_name()).unwrap();
            assert!(v.modified_ms(&activo_dir).await.unwrap().is_some(), "el omitido sigue");
            assert_eq!(v.modified_ms(&papelera_dir).await.unwrap(), None, "el copiado se borró");
            // Ni la raíz ni lo ajeno.
            assert!(v.modified_ms(&VPath::root()).await.unwrap().is_some());
            assert!(bytes(v, &root_file("ajeno.txt")).await.is_some());
            assert!(v
                .read(&VPath::root().join("carpeta-ajena").unwrap().join("a.txt").unwrap())
                .await
                .unwrap()
                .is_some());
            // Los datos propios que viajaron se borran; lo que no viajó (migrated.json no existía) no.
            assert!(d.removed_files.contains(&SESSION_FILE.to_string()));
            assert_eq!(bytes(v, &root_file(SESSION_FILE)).await, None);
        });
    }

    /// Un informe fabricado no puede hacer borrar archivos ajenos: solo los tres propios.
    #[test]
    fn un_informe_con_archivos_ajenos_no_borra_nada_ajeno() {
        run(async {
            let f = fixture().await;
            f.src.vfs().put(&root_file("ajeno.txt"), b"mio");
            f.src.vfs().put(&root_file(PREFS_FILE), b"{}");
            let forjado = RelocateReport {
                extras_copied: vec!["ajeno.txt".into(), PREFS_FILE.into(), "../x".into()],
                ..Default::default()
            };
            let d = delete_old_copy(f.src.vfs(), &forjado, Confirmed::by_explicit_user_action())
                .await
                .unwrap();
            assert_eq!(d.removed_files, vec![PREFS_FILE.to_string()]);
            assert!(bytes(f.src.vfs(), &root_file("ajeno.txt")).await.is_some());
        });
    }

    #[test]
    fn no_borra_nada_si_el_movimiento_fallo() {
        run(async {
            let f = fixture().await;
            f.dst.vfs().inject(Op::Write, "project.origami", Fault::Quota, Some(1));
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert!(!r.succeeded());
            let e = delete_old_copy(f.src.vfs(), &r, Confirmed::by_explicit_user_action()).await;
            assert!(e.is_err());
            assert_eq!(f.src.list().await.unwrap().len(), 2, "el origen sigue entero");
        });
    }

    // ------------------------------------------------ S2: revalidar la huella

    #[test]
    fn el_informe_guarda_la_huella_del_origen_de_cada_copiado() {
        run(async {
            let f = fixture().await;
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert_eq!(r.fingerprints.len(), r.copied.len());
            for id in [f.activo, f.papelera] {
                let origen = bytes(f.src.vfs(), &file(id, PROJECT_FILE)).await.unwrap();
                assert_eq!(r.fingerprints.get(&id), Some(&Fingerprint::of(&origen)), "{id:?}");
            }
        });
    }

    /// Otra instancia apuntando a la raíz vieja editó el proyecto DESPUÉS de copiarlo:
    /// borrar la carpeta antigua lo perdería. No se borra y se dice.
    #[test]
    fn no_borra_un_proyecto_que_cambio_en_el_origen_despues_de_copiarlo() {
        run(async {
            let f = fixture().await;
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            f.src
                .save(f.activo, &random_document(9, 3), None, None, ThumbPolicy::Skip)
                .await
                .unwrap();
            let d = delete_old_copy(f.src.vfs(), &r, Confirmed::by_explicit_user_action())
                .await
                .unwrap();
            assert_eq!(d.kept_changed, vec![f.activo]);
            assert_eq!(d.removed_projects, vec![f.papelera], "el que no cambió sí se borra");
            assert!(f.src.open(f.activo).await.is_ok(), "lo editado sigue en el origen");
        });
    }

    #[test]
    fn sin_huella_registrada_no_se_borra_lo_que_no_se_puede_comprobar() {
        run(async {
            let f = fixture().await;
            let forjado = RelocateReport { copied: vec![f.activo], ..Default::default() };
            let d = delete_old_copy(f.src.vfs(), &forjado, Confirmed::by_explicit_user_action())
                .await
                .unwrap();
            assert_eq!(d.kept_changed, vec![f.activo]);
            assert!(d.removed_projects.is_empty());
            assert!(f.src.open(f.activo).await.is_ok());
        });
    }

    #[test]
    fn un_original_ya_desaparecido_no_es_un_cambio() {
        run(async {
            let f = fixture().await;
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            f.src
                .vfs()
                .remove_dir_all(&VPath::root().join(&f.activo.as_dir_name()).unwrap())
                .await
                .unwrap();
            let d = delete_old_copy(f.src.vfs(), &r, Confirmed::by_explicit_user_action())
                .await
                .unwrap();
            assert!(d.kept_changed.is_empty());
            assert!(d.failed.is_empty());
        });
    }

    #[test]
    fn no_borra_los_que_se_conservaron_del_destino() {
        run(async {
            let f = fixture().await;
            relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            // El destino ahora es más nuevo para `activo`: se conserva y NO está en `copied`.
            f.dst_clock.0.set(f.src_clock.now().0 + 99_000);
            f.dst
                .save(f.activo, &random_document(2, 2), None, None, ThumbPolicy::Skip)
                .await
                .unwrap();
            let r = relocate(f.src.vfs(), f.dst.vfs(), &no_locks()).await.unwrap();
            assert!(r.kept_destination.contains(&f.activo));
            let d = delete_old_copy(f.src.vfs(), &r, Confirmed::by_explicit_user_action())
                .await
                .unwrap();
            assert!(
                !d.removed_projects.contains(&f.activo),
                "la versión del origen era la vieja: se conserva"
            );
            assert!(f.src.open(f.activo).await.is_ok());
        });
    }
}
