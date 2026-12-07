//! BATERÍA DE CONTRATO: lo que debe cumplir `DirStore` sobre CUALQUIER `Vfs`.
//!
//! Un adaptador del puerto (`MemVfs`, `StdVfs`, el de OPFS) no está terminado
//! hasta que pasa esta batería completa. Cada escenario es una función genérica
//! `async fn escenario<V: Vfs>(vfs: V)` que arma su propio almacén (reloj manual
//! e ids deterministas) sobre el `Vfs` recibido y hace `assert!` de lo que la
//! spec promete; los tests de cada adaptador son una línea por escenario
//! (`block_on(contract::escenario(MemVfs::new()))`) y `run_all` los encadena
//! todos con un `Vfs` nuevo cada vez.
//!
//! Los escenarios solo usan la API pública del almacén y el propio `Vfs` (para
//! preparar casos: un `.origami` roto, un `meta.json` ajeno…), así que valen
//! igual en memoria, en disco y en el navegador. Lo que necesita inyectar
//! fallos o contar lecturas es de `MemVfs` y vive en sus tests.
//!
//! Los `assert!` de aquí son a propósito: este módulo ES un test.

use crate::clock::{Clock, ManualClock, UtcMillis};
use crate::error::StoreError;
use crate::id::{IdSource, ProjectId, RandomIdsForTests};
use crate::locks::{Locks, MemLocks};
use crate::meta::{Health, ProjectMeta};
use crate::store::{DirStore, META_FILE, PROJECT_FILE, THUMB_FILE};
use crate::thumb::ThumbPolicy;
use crate::vfs::Vfs;
use crate::vpath::VPath;
use editor_core::document::{EditorDocument, GridFamilies, GridSpec, GuideAxis};
use engine::planar::SegmentAssignment;
use formats::project::{load_project, save_project, ProjectError, ViewPrefs};
use std::rc::Rc;

/// Reloj compartido: el escenario conserva una copia para avanzar el tiempo.
#[derive(Clone)]
pub struct SharedClock(pub Rc<ManualClock>);

impl Clock for SharedClock {
    fn now(&self) -> UtcMillis {
        self.0.now()
    }
}

pub type TestStore<V> = DirStore<V, SharedClock, RandomIdsForTests>;

/// Hora de partida de todos los escenarios (arbitraria pero > 0).
pub const T0: i64 = 1_800_000_000_000;

/// Almacén de prueba sobre `vfs`, ya inicializado.
pub async fn new_store<V: Vfs>(vfs: V) -> (TestStore<V>, SharedClock) {
    let clock = SharedClock(Rc::new(ManualClock::new(T0)));
    let store = DirStore::new(vfs, clock.clone(), RandomIdsForTests::new(0xC0FFEE));
    store.init().await.expect("init");
    (store, clock)
}

/// Un documento con de todo: pliegues, referencia, grupo, capa bloqueada, guía.
pub fn rich_document() -> EditorDocument {
    let mut d = EditorDocument::new(2.0, 16).unwrap();
    let a = d.add_crease((0.7, 0.0), (0.7, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
    let b = d.add_crease((0.0, 0.7), (2.0, 0.7), SegmentAssignment::Valley).unwrap().unwrap();
    d.add_reference((0.0, 0.0), (2.0, 2.0)).unwrap().unwrap();
    d.group(&[a, b]).unwrap();
    let extra = d.add_layer("Detalle");
    d.set_layer_locked(extra, true).unwrap();
    d.add_guide(GuideAxis::Vertical, 0.7).unwrap();
    d.set_grid_spec(GridSpec::Explicit(GridFamilies::uniform(12)));
    assert_eq!(d.grid_families(), GridFamilies::uniform(12));
    d
}

/// Documento con `creases` pliegues aleatorios (semilla fija): coordenadas de
/// mantisa llena, el caso que estropea un lector de `f64` impreciso.
pub fn random_document(seed: u64, creases: usize) -> EditorDocument {
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        state ^ (state >> 29)
    };
    let mut unit = move || (next() >> 11) as f64 / (1u64 << 53) as f64;
    let mut d = EditorDocument::new(2.0, 16).unwrap();
    let mut added = 0;
    while added < creases {
        let a = (unit() * 2.0, unit() * 2.0);
        let b = (unit() * 2.0, unit() * 2.0);
        let assignment =
            if added % 2 == 0 { SegmentAssignment::Mountain } else { SegmentAssignment::Valley };
        if let Ok(Some(_)) = d.add_crease(a, b, assignment) {
            added += 1;
        }
    }
    d
}

fn project_path(id: ProjectId, name: &str) -> VPath {
    VPath::root().join(&id.as_dir_name()).unwrap().join(name).unwrap()
}

/// Un id válido que no es de ningún proyecto del almacén (otra semilla).
fn foreign_id(n: u64) -> ProjectId {
    RandomIdsForTests::new(0xF00D + n).new_id()
}

/// Planta un proyecto «a mano» (carpeta + `.origami`), sin pasar por el almacén.
async fn plant<V: Vfs>(vfs: &V, id: ProjectId, origami: &[u8], meta: Option<&ProjectMeta>) {
    let dir = VPath::root().join(&id.as_dir_name()).unwrap();
    vfs.create_dir_all(&dir).await.unwrap();
    vfs.write_atomic(&project_path(id, PROJECT_FILE), origami).await.unwrap();
    if let Some(m) = meta {
        vfs.write_atomic(&project_path(id, META_FILE), m.to_json().as_bytes()).await.unwrap();
    }
}

/// Reescribe el `meta.json` de un proyecto (para simular la papelera en F1,
/// cuando `trash` aún no existe).
async fn rewrite_meta<V: Vfs>(
    store: &TestStore<V>,
    id: ProjectId,
    change: impl FnOnce(&mut ProjectMeta),
) {
    let path = project_path(id, META_FILE);
    let bytes = store.vfs().read(&path).await.unwrap().expect("meta.json existe");
    let mut meta = ProjectMeta::from_json(std::str::from_utf8(&bytes).unwrap()).expect("meta");
    change(&mut meta);
    store.vfs().write_atomic(&path, meta.to_json().as_bytes()).await.unwrap();
}

// ------------------------------------------------------------------ T4.1

/// PS-CT-1 / PM-NEW-1: crear y «Sin título N».
pub async fn create_and_untitled_numbering<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    assert!(store.list().await.unwrap().is_empty(), "almacén vacío");

    let a = store.create(None).await.unwrap();
    let b = store.create(None).await.unwrap();
    let c = store.create(None).await.unwrap();
    assert_eq!(
        [a.name.as_str(), b.name.as_str(), c.name.as_str()],
        ["Sin título 1", "Sin título 2", "Sin título 3"]
    );
    assert!(a.id != b.id && b.id != c.id && a.id != c.id, "ids distintos");
    assert_eq!(a.created_at, a.modified_at);
    assert_eq!((a.trashed_at, a.revision), (None, 0));

    // `open` da un documento vacío y válido, con el nombre del almacén.
    let opened = store.open(a.id).await.unwrap();
    assert_eq!(opened.file.document, EditorDocument::default());
    assert_eq!(opened.file.name, "Sin título 1");
    assert_eq!(opened.meta, a);

    // El menor N libre entre los ACTIVOS: con 1 y 3, toca 2.
    store.vfs().remove_dir_all(&VPath::root().join(&b.id.as_dir_name()).unwrap()).await.unwrap();
    assert_eq!(store.create(None).await.unwrap().name.as_str(), "Sin título 2");
}

/// PM-NEW-1: «Sin título 1» en la PAPELERA también cuenta como usado.
pub async fn untitled_numbering_counts_the_trash<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let a = store.create(None).await.unwrap();
    rewrite_meta(&store, a.id, |m| m.trashed_at = Some(clock.now())).await;
    let listed = store.list().await.unwrap();
    assert_eq!(listed.len(), 1, "la papelera se lista (trashed_at lo dice)");
    assert!(listed[0].meta.trashed_at.is_some());
    assert_eq!(store.create(None).await.unwrap().name.as_str(), "Sin título 2");
}

/// PS-CT-1 / PS-DOM-2: nombre explícito, recorte e `InvalidName` sin efectos.
pub async fn create_with_explicit_names<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    assert_eq!(store.create(Some("  Grulla  ")).await.unwrap().name.as_str(), "Grulla");
    assert_eq!(store.create(Some("Grulla")).await.unwrap().name.as_str(), "Grulla", "no único");
    for malo in ["", "   ", &"x".repeat(121)] {
        assert_eq!(store.create(Some(malo)).await, Err(StoreError::InvalidName), "`{malo}`");
    }
    assert!(store.create(Some(&"ñ".repeat(120))).await.is_ok(), "120 caracteres caben");
    assert_eq!(store.list().await.unwrap().len(), 3, "los rechazos no crearon nada");
}

// ------------------------------------------------------------------ T4.2

/// PS-META-2: `list` ignora lo que no es un proyecto.
pub async fn list_ignores_what_is_not_a_project<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let ok = store.create(Some("Real")).await.unwrap();

    // Carpeta con id válido pero SIN `.origami`: ni se lista ni se borra.
    let vacia = foreign_id(1);
    let dir = VPath::root().join(&vacia.as_dir_name()).unwrap();
    store.vfs().create_dir_all(&dir).await.unwrap();
    store.vfs().write_atomic(&dir.join(META_FILE).unwrap(), b"{}").await.unwrap();
    // Carpetas y archivos que no tienen forma de id.
    store.vfs().create_dir_all(&VPath::root().join("notas personales").unwrap()).await.unwrap();
    store.vfs().write_atomic(&VPath::root().join("prefs.json").unwrap(), b"{}").await.unwrap();

    let listed = store.list().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].meta.id, ok.id);
    assert!(
        store.vfs().read(&dir.join(META_FILE).unwrap()).await.unwrap().is_some(),
        "no se borra"
    );
    assert_eq!(store.open(vacia).await, Err(StoreError::NotFound));
}

/// PS-META-2: sin `meta.json` se reconstruye desde el `.origami` (en memoria:
/// `list` solo lee; ver `list_never_writes_and_the_rebuilt_meta_is_persisted_apart`).
pub async fn list_rebuilds_a_missing_meta<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let m = store.create(Some("Grulla")).await.unwrap();
    store.vfs().remove_file(&project_path(m.id, META_FILE)).await.unwrap();

    let listed = store.list().await.unwrap();
    assert_eq!(listed.len(), 1);
    let r = &listed[0];
    assert_eq!(r.health, Health::Ok);
    assert_eq!(r.meta.id, m.id);
    assert_eq!(r.meta.name.as_str(), "Grulla", "el nombre sale del .origami");
    assert_eq!(r.meta.created_at, r.meta.modified_at, "las dos, la fecha del archivo");
    assert_eq!((r.meta.trashed_at, r.meta.revision), (None, 0));
    assert!(r.cache_stale, "se señala como pendiente de persistir");
    assert!(
        store.vfs().read(&project_path(m.id, META_FILE)).await.unwrap().is_none(),
        "list no escribe el meta.json"
    );
}

/// PS-META-2: sin nombre útil → «Recuperado», «Recuperado 2»…; los nombres
/// basura de la app antigua (`proyecto`, `autosave`) cuentan como sin nombre.
pub async fn rebuilt_projects_without_a_useful_name_are_recovered<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let doc = EditorDocument::default();
    for (i, nombre) in ["", "proyecto", "autosave", "  Proyecto  "].iter().enumerate() {
        plant(
            store.vfs(),
            foreign_id(10 + i as u64),
            save_project(nombre, &doc, None).as_bytes(),
            None,
        )
        .await;
    }
    let mut nombres: Vec<String> =
        store.list().await.unwrap().iter().map(|p| p.meta.name.as_str().to_string()).collect();
    nombres.sort();
    assert_eq!(nombres, ["Recuperado", "Recuperado 2", "Recuperado 3", "Recuperado 4"]);
    // Persistidos los metas, una segunda lista no cambia los nombres.
    let pendientes: Vec<_> = store.list().await.unwrap().into_iter().map(|p| p.meta).collect();
    assert_eq!(store.persist_rebuilt_meta(&pendientes).await, 4);
    let mut otra: Vec<String> =
        store.list().await.unwrap().iter().map(|p| p.meta.name.as_str().to_string()).collect();
    otra.sort();
    assert_eq!(otra, nombres);
}

/// Decisión A (gate T10.1): `list` NO escribe. Los `meta.json` reconstruidos se
/// devuelven en memoria marcados `cache_stale` y una operación aparte los
/// persiste; esa operación no pisa un `meta.json` que otro `save` escribió
/// entre medias.
pub async fn list_never_writes_and_the_rebuilt_meta_is_persisted_apart<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let m = store.create(Some("Grulla")).await.unwrap();
    let meta_path = project_path(m.id, META_FILE);
    store.vfs().remove_file(&meta_path).await.unwrap();

    let listed = store.list().await.unwrap();
    assert!(listed[0].cache_stale);
    assert!(store.vfs().read(&meta_path).await.unwrap().is_none(), "list no escribió");
    let pendientes: Vec<ProjectMeta> =
        listed.iter().filter(|p| p.cache_stale).map(|p| p.meta.clone()).collect();

    assert_eq!(store.persist_rebuilt_meta(&pendientes).await, 1);
    assert!(store.vfs().read(&meta_path).await.unwrap().is_some(), "ahora sí está en disco");
    let otra = store.list().await.unwrap();
    assert!(!otra[0].cache_stale, "la segunda lista ya no reconstruye");
    assert_eq!(otra[0].meta, pendientes[0]);

    // Se pierde otra vez; entre la lista y la persistencia llega un `save`.
    store.vfs().remove_file(&meta_path).await.unwrap();
    let viejos: Vec<ProjectMeta> =
        store.list().await.unwrap().into_iter().map(|p| p.meta).collect();
    // Un cambio REAL (bytes distintos): un guardado idéntico ya no toca el meta.json.
    let guardado = store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
    assert_eq!(store.persist_rebuilt_meta(&viejos).await, 0, "no pisa el meta.json nuevo");
    let en_disco = store.vfs().read(&meta_path).await.unwrap().unwrap();
    assert_eq!(en_disco, guardado.meta.to_json().into_bytes());
}

/// PS-META-2: `meta` con `id` distinto de la carpeta, o de un `schema` mayor,
/// se trata como ilegible y se reconstruye.
pub async fn list_rebuilds_a_foreign_or_future_meta<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let a = store.create(Some("A")).await.unwrap();
    let doc = EditorDocument::default();

    // B: su meta.json es el de A (id ≠ carpeta).
    let b = foreign_id(20);
    plant(store.vfs(), b, save_project("B", &doc, None).as_bytes(), Some(&a)).await;
    // C: meta de un esquema futuro.
    let c = foreign_id(21);
    let mut meta_c = a.clone();
    meta_c.id = c;
    plant(store.vfs(), c, save_project("C", &doc, None).as_bytes(), None).await;
    let futuro = meta_c.to_json().replace("\"schema\": 1", "\"schema\": 2");
    assert_ne!(futuro, meta_c.to_json());
    store.vfs().write_atomic(&project_path(c, META_FILE), futuro.as_bytes()).await.unwrap();

    let listed = store.list().await.unwrap();
    let nombre = |id: ProjectId| {
        listed.iter().find(|p| p.meta.id == id).map(|p| p.meta.name.as_str().to_string())
    };
    assert_eq!(nombre(a.id).as_deref(), Some("A"));
    assert_eq!(nombre(b).as_deref(), Some("B"));
    assert_eq!(nombre(c).as_deref(), Some("C"));
    assert_eq!(listed.len(), 3, "A no se «robó» la carpeta de B");
}

/// PS-META-3: un `.origami` roto aparece «dañado», NO tumba la lista y NO se borra;
/// `open` da el error tipado; se puede exportar en bruto.
pub async fn damaged_origami_is_listed_not_fatal<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let ok = store.create(Some("Sano")).await.unwrap();

    let roto = foreign_id(30);
    plant(store.vfs(), roto, b"{ esto no es un proyecto", None).await;
    let no_utf8 = foreign_id(31);
    plant(store.vfs(), no_utf8, &[0xff, 0xfe, 0x00, 0x9f], None).await;
    let futuro = foreign_id(32);
    let doc = EditorDocument::default();
    let v99 = save_project("x", &doc, None).replacen("\"version\": 1", "\"version\": 99", 1);
    plant(store.vfs(), futuro, v99.as_bytes(), None).await;

    let listed = store.list().await.unwrap();
    assert_eq!(listed.len(), 4);
    assert_eq!(listed.iter().find(|p| p.meta.id == ok.id).unwrap().health, Health::Ok);
    for id in [roto, no_utf8, futuro] {
        let p = listed.iter().find(|p| p.meta.id == id).expect("listado");
        assert!(
            matches!(p.health, Health::Damaged(ref r) if !r.is_empty()),
            "{id}: {:?}",
            p.health
        );
        assert!(matches!(store.open(id).await, Err(StoreError::Format(_))), "open da error tipado");
    }
    assert!(matches!(
        store.open(futuro).await,
        Err(StoreError::Format(ProjectError::UnsupportedVersion { found: 99, .. }))
    ));
    // No se borra y se exporta en bruto, byte a byte.
    assert_eq!(store.export(roto).await.unwrap(), b"{ esto no es un proyecto".to_vec());
    assert_eq!(store.export(no_utf8).await.unwrap(), vec![0xff, 0xfe, 0x00, 0x9f]);
}

/// Un `project.origami` de 0 bytes SIN `meta.json` es el resto de una creación
/// que murió entre abrir el archivo y escribirlo (OPFS: `getFileHandle(create)`
/// y la pestaña cerrada antes de `close()`): no es un proyecto «dañado» para
/// siempre, es una carpeta sin proyecto (se ignora, como PS-META-3). Con
/// `meta.json` válido, en cambio, SÍ hay un proyecto: truncado, y se lista (abrirlo da el error tipado).
pub async fn empty_origami_without_meta_is_not_a_project<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let ok = store.create(Some("Real")).await.unwrap();

    let resto = foreign_id(40);
    plant(store.vfs(), resto, b"", None).await;
    let truncado = foreign_id(41);
    let meta = ProjectMeta {
        id: truncado,
        name: crate::meta::ProjectName::parse("Truncado").unwrap(),
        created_at: UtcMillis(T0),
        modified_at: UtcMillis(T0),
        trashed_at: None,
        format_version: 1,
        revision: 0,
    };
    plant(store.vfs(), truncado, b"", Some(&meta)).await;

    let listed = store.list().await.unwrap();
    assert!(listed.iter().all(|p| p.meta.id != resto), "el resto vacío no se lista");
    assert!(listed.iter().any(|p| p.meta.id == truncado), "con meta sí se lista");
    assert_eq!(listed.iter().filter(|p| p.meta.id == ok.id).count(), 1);
    assert_eq!(listed.len(), 2);

    assert_eq!(store.open(resto).await, Err(StoreError::NotFound));
    assert!(matches!(store.open(truncado).await, Err(StoreError::Format(_))));
    // No se borra en `list` ni en `open`.
    assert_eq!(store.vfs().read(&project_path(resto, PROJECT_FILE)).await.unwrap(), Some(vec![]));
}

/// PS-META-2: la miniatura ausente no bloquea nada.
pub async fn missing_thumbnail_never_blocks<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let m = store.create(None).await.unwrap();
    store.vfs().remove_file(&project_path(m.id, THUMB_FILE)).await.unwrap();
    assert_eq!(store.list().await.unwrap().len(), 1);
    assert_eq!(store.thumbnail(m.id).await, Ok(None));
    assert!(store.open(m.id).await.is_ok());
    // Una miniatura ilegible tampoco.
    store.vfs().write_atomic(&project_path(m.id, THUMB_FILE), b"no soy un png").await.unwrap();
    assert_eq!(store.thumbnail(m.id).await, Ok(None));
    assert_eq!(store.list().await.unwrap().len(), 1);
}

/// `list` ordena del más reciente al más antiguo (`modified_at`), y los empates
/// por id (determinista).
pub async fn list_is_most_recent_first<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let a = store.create(Some("A")).await.unwrap();
    clock.0.advance(1_000);
    let b = store.create(Some("B")).await.unwrap();
    clock.0.advance(1_000);
    let c = store.create(Some("C")).await.unwrap();
    let orden = |l: &[crate::meta::ListedProject]| -> Vec<String> {
        l.iter().map(|p| p.meta.name.as_str().to_string()).collect()
    };
    assert_eq!(orden(&store.list().await.unwrap()), ["C", "B", "A"]);

    // Guardar A la hace la más reciente.
    clock.0.advance(1_000);
    store.save(a.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
    assert_eq!(orden(&store.list().await.unwrap()), ["A", "C", "B"]);

    // Empate exacto de fecha: manda el id.
    clock.0.advance(1_000);
    store.save(b.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
    rewrite_meta(&store, c.id, |m| m.modified_at = UtcMillis(T0 + 4_000)).await;
    let l = store.list().await.unwrap();
    let (primero, segundo) = (&l[0].meta, &l[1].meta);
    assert_eq!(primero.modified_at, segundo.modified_at);
    assert!(primero.id < segundo.id, "empate resuelto por id");
}

// ------------------------------------------------------------------ T4.3

/// PS-CT-2: ida y vuelta de un documento rico, fechas con el reloj inyectado y
/// `revision`.
pub async fn save_and_open_roundtrip<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let m = store.create(Some("Cruz")).await.unwrap();
    let doc = rich_document();
    let view = Some(ViewPrefs { center: (0.7, 0.7), half_extent: 0.4 });

    clock.0.advance(60_000);
    let saved = store.save(m.id, &doc, view, None, ThumbPolicy::Skip).await.unwrap();
    assert_eq!(saved.meta.modified_at, UtcMillis(T0 + 60_000), "avanza con el reloj inyectado");
    assert_eq!(saved.meta.created_at, m.created_at, "la creación no se mueve");
    assert_eq!(saved.meta.revision, 1);
    assert!(!saved.cache_stale);

    let opened = store.open(m.id).await.unwrap();
    assert_eq!(opened.file.document, doc, "documento igual (PartialEq)");
    assert_eq!(opened.file.view, view);
    assert_eq!(opened.fingerprint, saved.fingerprint);
    assert_eq!(opened.meta, saved.meta);

    clock.0.advance(1);
    let again =
        store.save(m.id, &doc, view, Some(saved.fingerprint), ThumbPolicy::Skip).await.unwrap();
    assert_eq!(again.meta.revision, 1, "bytes iguales: no es un cambio");
    assert_eq!(again.fingerprint, saved.fingerprint, "mismo contenido, misma huella");
    let listed = store.list().await.unwrap();
    assert_eq!(listed[0].meta.modified_at, UtcMillis(T0 + 60_000), "meta.json intacto");
}

/// PS-CT-2: la fidelidad del `f64` por el almacén completo (el lector exacto).
pub async fn save_and_open_keeps_every_f64_bit<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let m = store.create(None).await.unwrap();
    let doc = random_document(7, 40);
    let saved = store.save(m.id, &doc, None, None, ThumbPolicy::Skip).await.unwrap();
    let opened = store.open(m.id).await.unwrap();
    assert_eq!(opened.file.document, doc, "40 pliegues aleatorios vuelven bit a bit");
    assert_eq!(opened.fingerprint, saved.fingerprint);
}

/// P4: guardar los MISMOS bytes no es un cambio. No sube `revision`, no mueve
/// `modified_at` ni reescribe `.origami`/`meta.json`, pero la política de
/// miniatura se sigue aplicando (volver al listado regenera la que faltaba).
pub async fn saving_identical_bytes_keeps_revision_and_dates_but_applies_the_thumbnail<V: Vfs>(
    vfs: V,
) {
    let (store, clock) = new_store(vfs).await;
    let m = store.create(Some("Quieto")).await.unwrap();
    let doc = rich_document();
    let primero = store.save(m.id, &doc, None, None, ThumbPolicy::Skip).await.unwrap();
    assert_eq!(primero.meta.revision, 1);
    let origami_antes = store.vfs().read(&project_path(m.id, PROJECT_FILE)).await.unwrap();
    let meta_antes = store.vfs().read(&project_path(m.id, META_FILE)).await.unwrap();

    // La miniatura falta antes del guardado idéntico…
    store.vfs().remove_file(&project_path(m.id, THUMB_FILE)).await.unwrap();
    assert_eq!(store.thumbnail(m.id).await, Ok(None));

    clock.0.advance(60_000);
    let otra = store
        .save(m.id, &doc, None, Some(primero.fingerprint), ThumbPolicy::regenerate())
        .await
        .unwrap();
    assert_eq!(otra.meta.revision, 1, "bytes iguales: la revisión no sube");
    assert_eq!(otra.meta.modified_at, primero.meta.modified_at, "ni se mueve la fecha");
    assert_eq!(otra.fingerprint, primero.fingerprint);
    assert!(!otra.cache_stale);
    assert_eq!(otra.meta, primero.meta);
    assert_eq!(
        store.vfs().read(&project_path(m.id, PROJECT_FILE)).await.unwrap(),
        origami_antes,
        ".origami intacto"
    );
    assert_eq!(
        store.vfs().read(&project_path(m.id, META_FILE)).await.unwrap(),
        meta_antes,
        "meta.json intacto"
    );
    // …y la política de miniatura SÍ se aplicó.
    assert!(store.thumbnail(m.id).await.unwrap().is_some(), "la miniatura se regeneró");
}

/// P4, el inverso: un cambio real sigue avanzando `revision` y `modified_at`.
pub async fn a_real_change_still_advances_the_revision<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let m = store.create(Some("Cambia")).await.unwrap();
    let a = store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
    clock.0.advance(5_000);
    let b = store
        .save(m.id, &random_document(3, 6), None, Some(a.fingerprint), ThumbPolicy::Skip)
        .await
        .unwrap();
    assert_eq!(b.meta.revision, a.meta.revision + 1);
    assert_eq!(b.meta.modified_at, UtcMillis(T0 + 5_000));
    assert_ne!(b.fingerprint, a.fingerprint);
    // Un cambio solo de la vista también son bytes distintos.
    clock.0.advance(1);
    let view = Some(ViewPrefs { center: (0.1, 0.2), half_extent: 0.3 });
    let c = store
        .save(m.id, &random_document(3, 6), view, Some(b.fingerprint), ThumbPolicy::Skip)
        .await
        .unwrap();
    assert_eq!(c.meta.revision, a.meta.revision + 2);
}

/// PS-CT-2: `save` de algo que no existe o que está en la papelera.
pub async fn save_rejects_missing_and_trashed<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let doc = EditorDocument::default();
    assert_eq!(
        store.save(foreign_id(40), &doc, None, None, ThumbPolicy::Skip).await,
        Err(StoreError::NotFound),
        "no se crea implícito"
    );
    assert!(store.vfs().list_dir(&VPath::root()).await.unwrap().is_empty(), "sin carpeta residual");

    let m = store.create(None).await.unwrap();
    rewrite_meta(&store, m.id, |meta| meta.trashed_at = Some(clock.now())).await;
    let antes = store.export(m.id).await.unwrap();
    assert_eq!(
        store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await,
        Err(StoreError::InTrash)
    );
    assert_eq!(store.export(m.id).await.unwrap(), antes, "no se escribió nada");
}

/// PS-CT-2: huella distinta de la esperada ⇒ `Conflict` SIN escribir.
pub async fn save_with_a_stale_fingerprint_conflicts<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let m = store.create(Some("Compartido")).await.unwrap();
    let a = store.open(m.id).await.unwrap(); // dos ventanas abren la misma versión
    let b = store.open(m.id).await.unwrap();

    let guardado_a = store
        .save(m.id, &rich_document(), None, Some(a.fingerprint), ThumbPolicy::Skip)
        .await
        .unwrap();

    let doc_b = random_document(1, 5);
    let err = store.save(m.id, &doc_b, None, Some(b.fingerprint), ThumbPolicy::Skip).await;
    assert_eq!(err, Err(StoreError::Conflict { current: guardado_a.fingerprint }));
    let en_disco = store.open(m.id).await.unwrap();
    assert_eq!(en_disco.file.document, rich_document(), "lo de A sigue intacto");
    assert_eq!(en_disco.meta.revision, 1, "B no avanzó la revisión");

    // «Guardar como copia»: crear + guardar conserva las dos.
    let copia = store.create(Some("Compartido (copia)")).await.unwrap();
    store.save(copia.id, &doc_b, None, None, ThumbPolicy::Skip).await.unwrap();
    assert_eq!(store.open(copia.id).await.unwrap().file.document, doc_b);
    // «Sobrescribir» = `expected: None`.
    store.save(m.id, &doc_b, None, None, ThumbPolicy::Skip).await.unwrap();
    assert_eq!(store.open(m.id).await.unwrap().file.document, doc_b);
}

/// El nombre del `.origami` lo fija el `meta.json` (el nombre es del almacén).
pub async fn the_origami_carries_the_stores_name<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let m = store.create(Some("Original")).await.unwrap();
    store.rename(m.id, "Renombrado").await.unwrap();
    store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
    let bytes = store.export(m.id).await.unwrap();
    let file = load_project(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(file.name, "Renombrado");
    assert_eq!(store.open(m.id).await.unwrap().meta.name.as_str(), "Renombrado");
}

// ------------------------------------------------------------------ T4.5

/// PS-CT-3: `rename`.
pub async fn rename_keeps_modified_at_and_validates<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let m = store.create(Some("Viejo")).await.unwrap();
    clock.0.advance(5_000);

    let r = store.rename(m.id, "  Nuevo  ").await.unwrap();
    assert_eq!(r.name.as_str(), "Nuevo");
    assert_eq!(r.modified_at, m.modified_at, "renombrar no toca modified_at");
    assert_eq!(r.revision, m.revision);
    assert_eq!(store.list().await.unwrap()[0].meta.name.as_str(), "Nuevo");

    for malo in ["", "   ", &"y".repeat(121)] {
        assert_eq!(store.rename(m.id, malo).await, Err(StoreError::InvalidName));
    }
    assert_eq!(store.list().await.unwrap()[0].meta.name.as_str(), "Nuevo", "sin cambios");
    assert_eq!(store.rename(foreign_id(50), "x").await, Err(StoreError::NotFound));
}

// ------------------------------------------------------------------ T4.6

/// PS-CT-5: `export` entrega los bytes TAL CUAL.
pub async fn export_returns_the_stored_bytes<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let m = store.create(Some("Exportable")).await.unwrap();
    store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
    let bytes = store.export(m.id).await.unwrap();
    assert_eq!(
        Some(bytes.clone()),
        store.vfs().read(&project_path(m.id, PROJECT_FILE)).await.unwrap(),
        "ni un byte re-serializado"
    );
    assert_eq!(store.export(foreign_id(60)).await, Err(StoreError::NotFound));
}

/// M1 (L19c): tras renombrar, el `.origami` EXPORTADO lleva el nombre actual por dentro
/// (si no, al reimportarlo manda el nombre interno viejo). Solo cambia ese campo: el
/// documento y la vista salen idénticos, y sin renombrar los bytes son TAL CUAL.
pub async fn export_carries_the_current_name<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let m = store.create(Some("Original")).await.unwrap();
    let doc = rich_document();
    store.save(m.id, &doc, None, None, ThumbPolicy::Skip).await.unwrap();
    let stored = store.vfs().read(&project_path(m.id, PROJECT_FILE)).await.unwrap().unwrap();
    assert_eq!(store.export(m.id).await.unwrap(), stored, "sin renombrar, tal cual");

    store.rename(m.id, "Renombrado").await.unwrap();
    let bytes = store.export(m.id).await.unwrap();
    let file = load_project(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(file.name, "Renombrado", "el nombre interno es el actual");
    assert_eq!(file.document, doc, "el documento, intacto");
    // El almacén NO reescribe su propio archivo: solo la copia exportada.
    let after = store.vfs().read(&project_path(m.id, PROJECT_FILE)).await.unwrap().unwrap();
    assert_eq!(after, stored, "export no escribe en el almacén");
    // Ida y vuelta: al reimportarlo manda el nombre NUEVO.
    let again = store.import(&bytes, "Original").await.unwrap();
    assert_eq!(again.name.as_str(), "Renombrado");
}

/// PS-CT-5: `import` crea un proyecto NUEVO.
pub async fn import_creates_a_new_project<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let doc = rich_document();
    let con_nombre = save_project("Del archivo", &doc, None);

    let a = store.import(con_nombre.as_bytes(), "sugerido").await.unwrap();
    assert_eq!(a.name.as_str(), "Del archivo", "el nombre interno manda");
    let b = store.import(con_nombre.as_bytes(), "sugerido").await.unwrap();
    assert_ne!(a.id, b.id, "id nuevo cada vez: nunca sobrescribe");
    assert_eq!(store.open(a.id).await.unwrap().file.document, doc, "documento igual");
    assert_eq!(store.export(a.id).await.unwrap(), con_nombre.as_bytes(), "bytes intactos");

    let sin_nombre = save_project("", &doc, None);
    assert_eq!(
        store.import(sin_nombre.as_bytes(), " Mi patrón ").await.unwrap().name.as_str(),
        "Mi patrón"
    );
    let c = store.import(sin_nombre.as_bytes(), "   ").await.unwrap();
    assert_eq!(c.name.as_str(), "Sin título 1", "ni interno ni sugerido");
    assert_eq!(store.list().await.unwrap().len(), 4);
}

/// PS-CT-5: lo inválido NO deja proyecto ni carpeta.
pub async fn import_of_invalid_files_leaves_no_residue<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let doc = EditorDocument::default();
    let v99 = save_project("x", &doc, None).replacen("\"version\": 1", "\"version\": 99", 1);
    let corrupto =
        save_project("x", &doc, None).replacen("\"grid_divisions\": 8", "\"grid_divisions\": 0", 1);
    assert_ne!(corrupto, save_project("x", &doc, None));

    assert!(matches!(
        store.import(v99.as_bytes(), "x").await,
        Err(StoreError::Format(ProjectError::UnsupportedVersion { found: 99, .. }))
    ));
    assert!(matches!(
        store.import(b"{ roto", "x").await,
        Err(StoreError::Format(ProjectError::Json(_)))
    ));
    assert!(matches!(store.import(&[0xff, 0xfe], "x").await, Err(StoreError::Format(_))));
    assert!(matches!(
        store.import(corrupto.as_bytes(), "x").await,
        Err(StoreError::Format(ProjectError::CorruptDocument(_)))
    ));
    assert!(store.vfs().list_dir(&VPath::root()).await.unwrap().is_empty(), "sin carpeta residual");
}

/// PS-CT-5: más de 64 MiB ⇒ `TooLarge` ANTES de parsear.
pub async fn import_over_the_limit_is_too_large<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    // Ni siquiera es JSON: si se parseara, daría `Format`, no `TooLarge`.
    let enorme = vec![b'x'; crate::store::MAX_IMPORT_BYTES + 1];
    assert_eq!(store.import(&enorme, "x").await, Err(StoreError::TooLarge));
    assert!(store.vfs().list_dir(&VPath::root()).await.unwrap().is_empty());
}

// ------------------------------------------------------------------ T4.7

/// PS-SIZE-2: miniatura ≤ 256 px y ≤ 64 KiB; si pasa, 128 px; nunca omite el guardado.
pub async fn thumbnails_respect_the_size_caps<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;

    // Documento vacío: papel con contorno (no un lienzo en blanco liso).
    let m = store.create(None).await.unwrap();
    let t = store.thumbnail(m.id).await.unwrap().expect("miniatura al crear");
    assert!(t.width <= 256 && t.height <= 256 && t.width > 0 && t.height > 0);
    assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize);
    let tinta = t.rgba.chunks_exact(4).filter(|p| p[..3] != [255, 255, 255]).count();
    assert!(tinta > 0, "el contorno del papel se dibuja");

    // Peor caso: 900 pliegues. A 256 px pesa ~92 KB > 64 KiB ⇒ cae a 128 px.
    let grande = random_document(9, 900);
    let saved = store
        .save(m.id, &grande, None, None, ThumbPolicy::regenerate())
        .await
        .expect("el guardado NUNCA depende de la miniatura");
    assert_eq!(saved.meta.revision, 1);
    let png = store.vfs().read(&project_path(m.id, THUMB_FILE)).await.unwrap().unwrap();
    assert!(png.len() <= 64 * 1024, "{} bytes", png.len());
    let t = store.thumbnail(m.id).await.unwrap().unwrap();
    assert!(t.width <= 256 && t.height <= 256);
    assert!(t.width == 256 || t.width == 128, "256 o la caída a 128: {}", t.width);

    // El tope se aplica de verdad: con un máximo ENTRE el peso de 128 px y el de
    // 256 px, se elige la de 128 (y con uno mayor que las dos, la de 256).
    let peso = |side: u32| {
        let o = formats::raster::RasterOptions { width_px: side, ..Default::default() };
        formats::raster::to_png(&grande, &o).unwrap().len()
    };
    let (p128, p256) = (peso(128), peso(256));
    assert!(p128 < p256, "128 px pesa menos que 256 px ({p128} < {p256})");
    let medio = ThumbPolicy::Regenerate { max_bytes: (p128 + p256) / 2 };
    store.save(m.id, &grande, None, None, medio).await.unwrap();
    assert_eq!(store.thumbnail(m.id).await.unwrap().unwrap().width, 128, "cae a 128 px");
    let holgado = ThumbPolicy::Regenerate { max_bytes: p256 + 1 };
    store.save(m.id, &grande, None, None, holgado).await.unwrap();
    assert_eq!(store.thumbnail(m.id).await.unwrap().unwrap().width, 256);

    // Si no cabe ni a 128 px, se omite la miniatura pero el proyecto SE GUARDA.
    let antes = store.vfs().read(&project_path(m.id, THUMB_FILE)).await.unwrap();
    let pequeno = ThumbPolicy::Regenerate { max_bytes: 100 };
    let s2 = store.save(m.id, &grande, None, None, pequeno).await.unwrap();
    assert_eq!(s2.meta.revision, 1, "los bytes no cambiaron: solo la politica de miniatura");
    assert_eq!(store.vfs().read(&project_path(m.id, THUMB_FILE)).await.unwrap(), antes);

    // `Skip` (autosave) no la toca; sin miniatura, `thumbnail` da `None`.
    store.vfs().remove_file(&project_path(m.id, THUMB_FILE)).await.unwrap();
    store.save(m.id, &grande, None, None, ThumbPolicy::Skip).await.unwrap();
    assert_eq!(store.thumbnail(m.id).await, Ok(None));
}

// ------------------------------------------------------------- F2: bloqueo

/// PS-LOCK-3 (T7.3): `list_with_locks` marca los proyectos abiertos por OTRA
/// instancia; `list`, `export` y `save` no toman ni exigen el bloqueo.
pub async fn list_marks_locked_projects_without_taking_the_lock<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let a = store.create(None).await.unwrap();
    let b = store.create(None).await.unwrap();
    let ventana_a = MemLocks::new("ventana A");
    let ventana_b = ventana_a.peer("ventana B");
    ventana_a.acquire(a.id).await.unwrap();

    let flags = |listed: Vec<crate::meta::ListedProject>| {
        let mut f: Vec<(ProjectId, bool)> =
            listed.iter().map(|p| (p.meta.id, p.locked_elsewhere)).collect();
        f.sort();
        f
    };
    let mut esperado_b = vec![(a.id, true), (b.id, false)];
    esperado_b.sort();
    assert_eq!(flags(store.list_with_locks(&ventana_b).await.unwrap()), esperado_b);
    // Quien lo tiene no lo ve «ocupado»: es suyo.
    let mut esperado_a = vec![(a.id, false), (b.id, false)];
    esperado_a.sort();
    assert_eq!(flags(store.list_with_locks(&ventana_a).await.unwrap()), esperado_a);
    // `list` a secas no consulta bloqueos.
    assert!(store.list().await.unwrap().iter().all(|p| !p.locked_elsewhere));

    // Mirar no tomó nada: el proyecto libre sigue libre para quien lo pida.
    assert!(!ventana_a.is_locked_elsewhere(b.id).await);
    // `export` y `save` funcionan con el proyecto bloqueado por otro y no lo tocan.
    store.export(a.id).await.unwrap();
    store.save(a.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
    assert!(ventana_b.is_locked_elsewhere(a.id).await, "A sigue siendo el titular");
    ventana_a.release(a.id).await;
    ventana_b.acquire(a.id).await.unwrap();
}

/// PS-LOCK-2 (T7.4): A y B abren el mismo proyecto («Abrir igualmente»), A
/// guarda y B recibe `Conflict` SIN que se escriba nada; B puede conservar los
/// dos trabajos («copia») o sobrescribir con `expected: None`.
pub async fn optimistic_concurrency_end_to_end<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let m = store.create(Some("Grulla")).await.unwrap();
    let abierto_a = store.open(m.id).await.unwrap();
    let abierto_b = store.open(m.id).await.unwrap();
    assert_eq!(abierto_a.fingerprint, abierto_b.fingerprint);

    // A guarda primero.
    let doc_a = random_document(1, 3);
    let guardado_a = store
        .save(m.id, &doc_a, None, Some(abierto_a.fingerprint), ThumbPolicy::Skip)
        .await
        .unwrap();
    let en_disco = store.export(m.id).await.unwrap();

    // B, con la huella VIEJA, choca. Nada se escribe.
    let doc_b = random_document(2, 5);
    let r = store.save(m.id, &doc_b, None, Some(abierto_b.fingerprint), ThumbPolicy::Skip).await;
    assert_eq!(r, Err(StoreError::Conflict { current: guardado_a.fingerprint }));
    assert_eq!(store.export(m.id).await.unwrap(), en_disco, "el conflicto no escribió");

    // «Guardar como copia»: ni A ni B pierden nada.
    let copia = store.create(Some("Grulla (copia)")).await.unwrap();
    store.save(copia.id, &doc_b, None, None, ThumbPolicy::Skip).await.unwrap();
    assert_eq!(store.open(m.id).await.unwrap().file.document, doc_a);
    assert_eq!(store.open(copia.id).await.unwrap().file.document, doc_b);

    // «Sobrescribir»: `expected: None` no comprueba y gana B.
    store.save(m.id, &doc_b, None, None, ThumbPolicy::Skip).await.unwrap();
    assert_eq!(store.open(m.id).await.unwrap().file.document, doc_b);
}

// ----------------------------------------------- F2: papelera, sesión, migración

use crate::store::{MIGRATED_FILE, PREFS_FILE, SESSION_FILE, TRASH_RETENTION_MS};

/// PS-TRASH-2/3 (T8.1): `trash` y `restore` son estados; la carpeta no se mueve.
pub async fn trash_and_restore_keep_the_folder_and_the_dates<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let a = store.create(Some("Grulla")).await.unwrap();
    let b = store.create(Some("Rana")).await.unwrap();
    clock.0.advance(5_000);
    store.save(a.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
    let antes = store.list().await.unwrap().into_iter().find(|p| p.meta.id == a.id).unwrap().meta;
    clock.0.advance(7_000);

    let t = store.trash(a.id).await.unwrap();
    assert_eq!(t.trashed_at, Some(clock.now()));
    assert_eq!(t.modified_at, antes.modified_at, "papelera no cuenta como modificación");
    let dir = VPath::root().join(&a.id.as_dir_name()).unwrap();
    assert!(store.vfs().modified_ms(&dir).await.unwrap().is_some(), "la carpeta NO se mueve");
    // Sigue en el listado (la vista de activos filtra por `trashed_at`), exportable y abrible.
    let listado = store.list().await.unwrap();
    let la = listado.iter().find(|p| p.meta.id == a.id).unwrap();
    assert_eq!(la.meta.trashed_at, Some(clock.now()));
    assert!(listado.iter().find(|p| p.meta.id == b.id).unwrap().meta.trashed_at.is_none());
    assert_eq!(
        store.export(a.id).await.unwrap(),
        store.vfs().read(&project_path(a.id, PROJECT_FILE)).await.unwrap().unwrap()
    );
    assert!(store.open(a.id).await.is_ok());
    // En la papelera no se guarda.
    assert_eq!(
        store.save(a.id, &rich_document(), None, None, ThumbPolicy::Skip).await,
        Err(StoreError::InTrash)
    );
    // Repetir no cambia la fecha original.
    clock.0.advance(1_000);
    assert_eq!(store.trash(a.id).await.unwrap().trashed_at, t.trashed_at);

    // Restaurar: vuelve igual que estaba.
    clock.0.advance(1_000);
    let r = store.restore(a.id).await.unwrap();
    assert_eq!(r.trashed_at, None);
    assert_eq!((r.name.as_str(), r.modified_at), ("Grulla", antes.modified_at));
    assert_eq!(r.revision, antes.revision);
    store.save(a.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();

    // Errores tipados.
    assert_eq!(store.restore(a.id).await, Err(StoreError::NotInTrash));
    assert_eq!(store.trash(foreign_id(1)).await, Err(StoreError::NotFound));
    assert_eq!(store.restore(foreign_id(1)).await, Err(StoreError::NotFound));
}

/// PS-TRASH-5 (T8.1): `purge` solo desde la papelera; borra por completo.
pub async fn purge_only_works_from_the_trash<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let a = store.create(None).await.unwrap();
    assert_eq!(store.purge(a.id).await, Err(StoreError::NotInTrash));
    assert_eq!(store.list().await.unwrap().len(), 1, "el activo sigue ahí");
    assert_eq!(store.purge(foreign_id(2)).await, Err(StoreError::NotFound));

    store.trash(a.id).await.unwrap();
    store.purge(a.id).await.unwrap();
    assert!(store.list().await.unwrap().is_empty());
    assert_eq!(store.export(a.id).await, Err(StoreError::NotFound));
    let dir = VPath::root().join(&a.id.as_dir_name()).unwrap();
    assert_eq!(store.vfs().modified_ms(&dir).await.unwrap(), None, "ni la carpeta queda");
}

/// PS-TRASH-4 (T8.2): el límite es EXACTO, `T+30d−1ms` sigue y `T+30d` purga.
pub async fn purge_expired_boundary_is_exact<V: Vfs>(vfs: V) {
    assert_eq!(TRASH_RETENTION_MS, 2_592_000_000, "30 × 24 h en ms");
    let (store, clock) = new_store(vfs).await;
    let vencido = store.create(Some("Vencido")).await.unwrap();
    let activo = store.create(Some("Activo")).await.unwrap();
    store.trash(vencido.id).await.unwrap();
    let t0 = clock.now().0;
    // Otro que entra en la papelera más tarde: no vence con el primero.
    clock.0.set(t0 + 1_000);
    let tardio = store.create(Some("Tardío")).await.unwrap();
    store.trash(tardio.id).await.unwrap();

    clock.0.set(t0 + TRASH_RETENTION_MS - 1);
    assert_eq!(store.purge_expired().await.unwrap(), vec![], "29 d 23 h 59 min… sigue");
    assert_eq!(store.list().await.unwrap().len(), 3);

    clock.0.set(t0 + TRASH_RETENTION_MS);
    assert_eq!(store.purge_expired().await.unwrap(), vec![vencido.id], "justo 30 d: purga");
    let quedan: Vec<ProjectId> = store.list().await.unwrap().iter().map(|p| p.meta.id).collect();
    assert!(quedan.contains(&activo.id) && quedan.contains(&tardio.id) && quedan.len() == 2);
    assert_eq!(store.export(vencido.id).await, Err(StoreError::NotFound));

    // El tardío vence 1 s después.
    clock.0.set(t0 + 1_000 + TRASH_RETENTION_MS);
    assert_eq!(store.purge_expired().await.unwrap(), vec![tardio.id]);
    assert_eq!(store.purge_expired().await.unwrap(), vec![], "nada más que purgar");
}

/// PS-TRASH-4 (T8.2): un reloj atrasado NUNCA purga.
pub async fn a_backwards_clock_never_purges<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let a = store.create(None).await.unwrap();
    store.trash(a.id).await.unwrap();
    let t0 = clock.now().0;
    for ahora in [t0 - 1, t0 - TRASH_RETENTION_MS, t0 - 10 * TRASH_RETENTION_MS, i64::MIN / 2] {
        clock.0.set(ahora);
        assert_eq!(store.purge_expired().await.unwrap(), vec![], "reloj en {ahora}");
    }
    assert_eq!(store.list().await.unwrap().len(), 1);
}

/// PS-TRASH-4 (T8.2): lo que no es un proyecto vencido no se toca.
pub async fn purge_expired_only_sweeps_what_is_provably_expired<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let vfs = store.vfs();
    let t0 = clock.now().0;
    let en_papelera = |id: ProjectId, desde: i64| ProjectMeta {
        id,
        name: crate::meta::ProjectName::parse("Resto").unwrap(),
        created_at: UtcMillis(t0),
        modified_at: UtcMillis(t0),
        trashed_at: Some(UtcMillis(desde)),
        format_version: 1,
        revision: 0,
    };
    let solo_meta = |n: u64| {
        let id = foreign_id(10 + n);
        let dir = VPath::root().join(&id.as_dir_name()).unwrap();
        (id, dir)
    };

    // (1) Sin `.origami` y SIN `meta.json`: ajeno, no se toca.
    let (_, dir1) = solo_meta(1);
    vfs.create_dir_all(&dir1).await.unwrap();
    vfs.write_atomic(&dir1.join("notas.txt").unwrap(), b"mio").await.unwrap();
    // (2) Sin `.origami`, meta de papelera VENCIDA: resto de una purga a medias, se barre.
    let (id2, dir2) = solo_meta(2);
    vfs.create_dir_all(&dir2).await.unwrap();
    let vencida = en_papelera(id2, t0 - TRASH_RETENTION_MS);
    vfs.write_atomic(&dir2.join(META_FILE).unwrap(), vencida.to_json().as_bytes()).await.unwrap();
    // (3) Sin `.origami`, meta de papelera NO vencida: no se toca.
    let (id3, dir3) = solo_meta(3);
    vfs.create_dir_all(&dir3).await.unwrap();
    let reciente = en_papelera(id3, t0);
    vfs.write_atomic(&dir3.join(META_FILE).unwrap(), reciente.to_json().as_bytes()).await.unwrap();
    // (4) Sin `.origami`, meta ACTIVA (sin papelera): no se toca.
    let (id4, dir4) = solo_meta(4);
    vfs.create_dir_all(&dir4).await.unwrap();
    let mut activa = en_papelera(id4, t0 - TRASH_RETENTION_MS);
    activa.trashed_at = None;
    vfs.write_atomic(&dir4.join(META_FILE).unwrap(), activa.to_json().as_bytes()).await.unwrap();

    store.purge_expired().await.unwrap();
    assert!(vfs.modified_ms(&dir1.join("notas.txt").unwrap()).await.unwrap().is_some());
    assert_eq!(vfs.modified_ms(&dir2).await.unwrap(), None, "el resto vencido se barre");
    assert!(vfs.modified_ms(&dir3.join(META_FILE).unwrap()).await.unwrap().is_some());
    assert!(vfs.modified_ms(&dir4.join(META_FILE).unwrap()).await.unwrap().is_some());
}

/// `init` purga lo vencido al arrancar (PS-TRASH-4) y lo cuenta.
pub async fn init_purges_expired_projects<V: Vfs>(vfs: V) {
    let (store, clock) = new_store(vfs).await;
    let a = store.create(None).await.unwrap();
    store.trash(a.id).await.unwrap();
    clock.0.advance(TRASH_RETENTION_MS);
    let report = store.init().await.unwrap();
    assert_eq!(report.purged, 1);
    assert!(store.list().await.unwrap().is_empty());
}

/// L19c: `clear_session_if` solo borra el «proyecto activo» si es el que se cierra: otra
/// ventana con OTRO proyecto abierto conserva su marcador de «Reanudar».
pub async fn clear_session_only_clears_its_own_project<V: Vfs>(vfs: V) {
    let (store, _) = new_store(vfs).await;
    let a = store.create(None).await.unwrap();
    let b = store.create(None).await.unwrap();
    store.set_session(Some(a.id)).await.unwrap();
    store.clear_session_if(b.id).await.unwrap();
    assert_eq!(store.session().await.active, Some(a.id), "el de otra ventana sigue");
    store.clear_session_if(a.id).await.unwrap();
    assert_eq!(store.session().await.active, None);
    // Sin marcador no escribe nada ni falla.
    store.clear_session_if(a.id).await.unwrap();
}

/// T8.3: `session.json` y `prefs.json`; lo corrupto da el valor por defecto.
pub async fn session_and_prefs_roundtrip_and_tolerate_garbage<V: Vfs>(vfs: V) {
    use crate::store::{Prefs, SessionState};
    let (store, _) = new_store(vfs).await;
    assert_eq!(store.session().await, SessionState::default());
    assert_eq!(store.prefs().await, Prefs::default());

    let a = store.create(None).await.unwrap();
    store.set_session(Some(a.id)).await.unwrap();
    assert_eq!(store.session().await.active, Some(a.id));
    store.set_session(None).await.unwrap();
    assert_eq!(store.session().await.active, None);

    let prefs = Prefs { sort: Some("nombre".to_string()), durability_ack: true };
    store.set_prefs(&prefs).await.unwrap();
    assert_eq!(store.prefs().await, prefs);

    // Basura, JSON de otra forma o un id peligroso: valor por defecto, sin error.
    for basura in [&b"no es json"[..], b"[]", b"{\"active\": \"../x\"}", b"", b"\xff\xfe"] {
        let s = VPath::root().join(SESSION_FILE).unwrap();
        store.vfs().write_atomic(&s, basura).await.unwrap();
        assert_eq!(store.session().await, SessionState::default(), "{basura:?}");
    }
    for basura in [&b"no es json"[..], b"[1]", b"{\"durability_ack\": 3}"] {
        let p = VPath::root().join(PREFS_FILE).unwrap();
        store.vfs().write_atomic(&p, basura).await.unwrap();
        assert_eq!(store.prefs().await, Prefs::default(), "{basura:?}");
    }
    // Campos desconocidos y faltantes se toleran.
    let p = VPath::root().join(PREFS_FILE).unwrap();
    store.vfs().write_atomic(&p, b"{\"sort\":\"creado\",\"futuro\":1}").await.unwrap();
    assert_eq!(store.prefs().await, Prefs { sort: Some("creado".into()), durability_ack: false });
    // Estos archivos no son proyectos.
    assert_eq!(store.list().await.unwrap().len(), 1);
}

fn legacy_bytes(creases: usize) -> Vec<u8> {
    save_project("autosave", &random_document(77, creases), None).into_bytes()
}

/// PM-MIG-1 (T8.4): válido y no vacío ⇒ «Recuperado»; idempotente; el
/// contenido cambiado ⇒ «Recuperado 2».
pub async fn migrate_legacy_creates_recovered_projects_once<V: Vfs>(vfs: V) {
    use crate::fingerprint::Fingerprint;
    use crate::store::MigrationOutcome;
    let (store, clock) = new_store(vfs).await;
    let v1 = legacy_bytes(4);

    let MigrationOutcome::Migrated(m) = store.migrate_legacy("cwd:autosave", &v1).await.unwrap()
    else {
        panic!("debía migrar");
    };
    assert_eq!(m.name.as_str(), "Recuperado");
    assert_eq!(store.open(m.id).await.unwrap().file.document, random_document(77, 4));

    // `migrated.json` apunta al proyecto con la huella y la longitud del original.
    let bytes =
        store.vfs().read(&VPath::root().join(MIGRATED_FILE).unwrap()).await.unwrap().unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let e = &json.as_array().unwrap()[0];
    assert_eq!(e["origin"], "cwd:autosave");
    assert_eq!(e["hash"], Fingerprint::of(&v1).to_string());
    assert_eq!(e["len"], v1.len());
    assert_eq!(e["project"], m.id.as_dir_name());
    assert_eq!(e["at"], clock.now().0);

    // Lo mismo desde el mismo origen: nada nuevo.
    assert_eq!(
        store.migrate_legacy("cwd:autosave", &v1).await.unwrap(),
        MigrationOutcome::AlreadyMigrated
    );
    assert_eq!(store.list().await.unwrap().len(), 1);

    // Contenido cambiado (el usuario siguió trabajando con la build vieja).
    let v2 = legacy_bytes(6);
    let MigrationOutcome::Migrated(m2) = store.migrate_legacy("cwd:autosave", &v2).await.unwrap()
    else {
        panic!("debía migrar");
    };
    assert_eq!(m2.name.as_str(), "Recuperado 2");
    // El mismo contenido desde OTRO origen es otra pareja (origen, huella).
    let MigrationOutcome::Migrated(m3) = store.migrate_legacy("exe:autosave", &v1).await.unwrap()
    else {
        panic!("otro origen migra");
    };
    assert_eq!(m3.name.as_str(), "Recuperado 3");
    assert_eq!(store.list().await.unwrap().len(), 3);
}

/// PM-MIG-1 (T8.4): corrupto ⇒ `Damaged`, vacío ⇒ `Empty`; en ambos casos no
/// se crea nada ni se registra (se podrá reintentar).
pub async fn migrate_legacy_rejects_damaged_and_empty<V: Vfs>(vfs: V) {
    use crate::store::MigrationOutcome;
    let (store, _) = new_store(vfs).await;
    for roto in [&b"no es un proyecto"[..], b"", b"{\"version\": 99}", b"\xff\xfe\x00"] {
        let r = store.migrate_legacy("cwd:autosave", roto).await.unwrap();
        assert!(matches!(r, MigrationOutcome::Damaged(_)), "{roto:?}: {r:?}");
    }
    let vacio = save_project("autosave", &EditorDocument::default(), None).into_bytes();
    assert_eq!(
        store.migrate_legacy("cwd:autosave", &vacio).await.unwrap(),
        MigrationOutcome::Empty
    );
    assert!(store.list().await.unwrap().is_empty(), "no se creó nada");
    // Lo dañado se anota como VISTO (S4: el aviso sale una vez), sin proyecto; lo
    // vacío no se anota (no hay aviso que callar).
    let bytes =
        store.vfs().read(&VPath::root().join(MIGRATED_FILE).unwrap()).await.unwrap().unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let entries = json.as_array().unwrap();
    assert_eq!(entries.len(), 4, "las cuatro dañadas, ni la vacía: {json}");
    assert!(entries.iter().all(|e| e["project"].is_null()), "sin proyecto: {json}");
    assert!(entries.iter().all(|e| e["origin"] == "cwd:autosave"));
    // Demasiado grande: se rechaza antes de parsear.
    let enorme = vec![b' '; crate::store::MAX_IMPORT_BYTES + 1];
    assert_eq!(store.migrate_legacy("cwd:autosave", &enorme).await, Err(StoreError::TooLarge));
}

/// S4: una copia automática corrupta avisa UNA vez («dañada»), no en cada carga: se
/// anota como vista por (origen, huella). El original no se toca (el almacén solo
/// recibe sus bytes) y otro origen o contenido distinto vuelve a avisar.
pub async fn migrate_legacy_warns_once_about_a_damaged_copy<V: Vfs>(vfs: V) {
    use crate::store::MigrationOutcome;
    let (store, _) = new_store(vfs).await;
    let roto = b"no es un proyecto";
    assert!(matches!(
        store.migrate_legacy("cwd:autosave", roto).await.unwrap(),
        MigrationOutcome::Damaged(_)
    ));
    assert_eq!(
        store.migrate_legacy("cwd:autosave", roto).await.unwrap(),
        MigrationOutcome::AlreadyMigrated,
        "la segunda vez no avisa"
    );
    // Otro origen, o el mismo origen con otro contenido roto: avisa de nuevo.
    assert!(matches!(
        store.migrate_legacy("exe:autosave", roto).await.unwrap(),
        MigrationOutcome::Damaged(_)
    ));
    assert!(matches!(
        store.migrate_legacy("cwd:autosave", b"sigue roto").await.unwrap(),
        MigrationOutcome::Damaged(_)
    ));
    assert!(store.list().await.unwrap().is_empty(), "nunca crea nada");

    // Y una copia que se REPARA (mismo origen, contenido bueno) sí se migra.
    let bueno = legacy_bytes(3);
    assert!(matches!(
        store.migrate_legacy("cwd:autosave", &bueno).await.unwrap(),
        MigrationOutcome::Migrated(_)
    ));
}

// ----------------------------------------------------------------- todo

/// Todos los escenarios, cada uno con un `Vfs` nuevo de `make`.
pub async fn run_all<V: Vfs>(make: impl Fn() -> V) {
    create_and_untitled_numbering(make()).await;
    untitled_numbering_counts_the_trash(make()).await;
    create_with_explicit_names(make()).await;
    list_is_most_recent_first(make()).await;
    list_ignores_what_is_not_a_project(make()).await;
    list_rebuilds_a_missing_meta(make()).await;
    list_never_writes_and_the_rebuilt_meta_is_persisted_apart(make()).await;
    rebuilt_projects_without_a_useful_name_are_recovered(make()).await;
    list_rebuilds_a_foreign_or_future_meta(make()).await;
    damaged_origami_is_listed_not_fatal(make()).await;
    empty_origami_without_meta_is_not_a_project(make()).await;
    missing_thumbnail_never_blocks(make()).await;
    save_and_open_roundtrip(make()).await;
    save_and_open_keeps_every_f64_bit(make()).await;
    saving_identical_bytes_keeps_revision_and_dates_but_applies_the_thumbnail(make()).await;
    a_real_change_still_advances_the_revision(make()).await;
    save_rejects_missing_and_trashed(make()).await;
    save_with_a_stale_fingerprint_conflicts(make()).await;
    the_origami_carries_the_stores_name(make()).await;
    rename_keeps_modified_at_and_validates(make()).await;
    export_returns_the_stored_bytes(make()).await;
    export_carries_the_current_name(make()).await;
    import_creates_a_new_project(make()).await;
    import_of_invalid_files_leaves_no_residue(make()).await;
    import_over_the_limit_is_too_large(make()).await;
    thumbnails_respect_the_size_caps(make()).await;
    list_marks_locked_projects_without_taking_the_lock(make()).await;
    optimistic_concurrency_end_to_end(make()).await;
    trash_and_restore_keep_the_folder_and_the_dates(make()).await;
    purge_only_works_from_the_trash(make()).await;
    purge_expired_boundary_is_exact(make()).await;
    a_backwards_clock_never_purges(make()).await;
    purge_expired_only_sweeps_what_is_provably_expired(make()).await;
    init_purges_expired_projects(make()).await;
    session_and_prefs_roundtrip_and_tolerate_garbage(make()).await;
    clear_session_only_clears_its_own_project(make()).await;
    migrate_legacy_creates_recovered_projects_once(make()).await;
    migrate_legacy_rejects_damaged_and_empty(make()).await;
    migrate_legacy_warns_once_about_a_damaged_copy(make()).await;
}
