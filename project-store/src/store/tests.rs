//! Tests de `DirStore` sobre `MemVfs`: la batería de contrato (un test por
//! escenario) y lo que SOLO se puede comprobar con la inyección de fallos y los
//! contadores de `MemVfs`.

use super::*;
use crate::block_on::block_on;
use crate::contract::{self, new_store, random_document, rich_document, T0};
use crate::error::VfsError;
use crate::mem_vfs::{Fault, MemVfs, Op};
use crate::vpath::VPath;
use std::future::Future;

fn run<T>(f: impl Future<Output = T>) -> T {
    block_on(f).expect("MemVfs resuelve al instante")
}

fn path(id: ProjectId, name: &str) -> VPath {
    VPath::root().join(&id.as_dir_name()).unwrap().join(name).unwrap()
}

// ------------------------------------------------- contrato sobre MemVfs

macro_rules! contract_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                run(contract::$name(MemVfs::new()));
            }
        )*
    };
}

contract_tests!(
    create_and_untitled_numbering,
    untitled_numbering_counts_the_trash,
    create_with_explicit_names,
    list_is_most_recent_first,
    list_ignores_what_is_not_a_project,
    list_rebuilds_a_missing_meta,
    list_never_writes_and_the_rebuilt_meta_is_persisted_apart,
    rebuilt_projects_without_a_useful_name_are_recovered,
    list_rebuilds_a_foreign_or_future_meta,
    damaged_origami_is_listed_not_fatal,
    empty_origami_without_meta_is_not_a_project,
    missing_thumbnail_never_blocks,
    save_and_open_roundtrip,
    save_and_open_keeps_every_f64_bit,
    saving_identical_bytes_keeps_revision_and_dates_but_applies_the_thumbnail,
    a_real_change_still_advances_the_revision,
    save_rejects_missing_and_trashed,
    save_with_a_stale_fingerprint_conflicts,
    the_origami_carries_the_stores_name,
    rename_keeps_modified_at_and_validates,
    export_returns_the_stored_bytes,
    export_carries_the_current_name,
    import_creates_a_new_project,
    import_of_invalid_files_leaves_no_residue,
    import_over_the_limit_is_too_large,
    thumbnails_respect_the_size_caps,
    list_marks_locked_projects_without_taking_the_lock,
    optimistic_concurrency_end_to_end,
    trash_and_restore_keep_the_folder_and_the_dates,
    purge_only_works_from_the_trash,
    purge_expired_boundary_is_exact,
    a_backwards_clock_never_purges,
    purge_expired_only_sweeps_what_is_provably_expired,
    init_purges_expired_projects,
    session_and_prefs_roundtrip_and_tolerate_garbage,
    clear_session_only_clears_its_own_project,
    migrate_legacy_creates_recovered_projects_once,
    migrate_legacy_rejects_damaged_and_empty,
    migrate_legacy_warns_once_about_a_damaged_copy,
);

// ------------------------------------------------ solo con MemVfs: lecturas

/// PS-CT-1: con `meta.json` válido, `list` es O(N) lecturas de `meta.json` y NO
/// abre ningún `.origami` ni miniatura.
#[test]
fn list_with_valid_meta_never_opens_the_origami_files() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        for _ in 0..5 {
            store.create(None).await.unwrap();
        }
        store.vfs().reset_read_counts();
        let listed = store.list().await.unwrap();
        assert_eq!(listed.len(), 5);
        assert_eq!(store.vfs().read_count("project.origami"), 0, "ningún .origami abierto");
        assert_eq!(store.vfs().read_count("thumb.png"), 0);
        assert_eq!(store.vfs().read_count("meta.json"), 5, "una lectura de meta por proyecto");
    });
}

/// Un `.origami` con `meta.json` válido SÍ se abre cuando hace falta reconstruir.
#[test]
fn list_opens_the_origami_only_to_rebuild() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let a = store.create(None).await.unwrap();
        store.create(None).await.unwrap();
        store.vfs().remove_file(&path(a.id, META_FILE)).await.unwrap();
        store.vfs().reset_read_counts();
        store.list().await.unwrap();
        assert_eq!(store.vfs().read_count("project.origami"), 1, "solo el que perdió el meta");
    });
}

/// Un fallo de E/S en un proyecto concreto no tumba `list`: aparece «dañado».
#[test]
fn an_io_error_on_one_project_does_not_fail_the_list() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let ok = store.create(Some("Sano")).await.unwrap();
        let mal = store.create(Some("Enfermo")).await.unwrap();
        store.vfs().remove_file(&path(mal.id, META_FILE)).await.unwrap();
        store.vfs().inject(
            Op::Read,
            &format!("{}/project.origami", mal.id.as_dir_name()),
            Fault::Io("sector defectuoso".into()),
            None,
        );
        let listed = store.list().await.expect("la lista no falla");
        assert_eq!(listed.len(), 2);
        let p = listed.iter().find(|p| p.meta.id == mal.id).unwrap();
        assert!(matches!(&p.health, Health::Damaged(r) if r.contains("sector defectuoso")));
        assert_eq!(listed.iter().find(|p| p.meta.id == ok.id).unwrap().health, Health::Ok);
    });
}

// ------------------------------------------- T4.4: escritura interrumpida

/// PS-ATOM-1: un corte a mitad de escribir (`.tmp` truncado) o justo antes del
/// rename deja la ÚLTIMA versión íntegra; `init` barre el `.tmp` huérfano.
#[test]
fn an_interrupted_write_leaves_the_last_intact_version() {
    for fault in [Fault::TruncatedWrite { after_bytes: 50 }, Fault::BeforeRename] {
        run(async {
            let (store, clock) = new_store(MemVfs::new()).await;
            let m = store.create(Some("Cruz")).await.unwrap();
            let v1 = rich_document();
            clock.0.advance(1_000);
            let s1 = store.save(m.id, &v1, None, None, ThumbPolicy::Skip).await.unwrap();

            store.vfs().inject(Op::Write, "project.origami", fault.clone(), Some(1));
            clock.0.advance(1_000);
            let v2 = random_document(3, 20);
            let err = store.save(m.id, &v2, None, Some(s1.fingerprint), ThumbPolicy::Skip).await;
            assert!(matches!(err, Err(StoreError::Io(_))), "{fault:?}: {err:?}");

            let opened = store.open(m.id).await.expect("open devuelve la última versión íntegra");
            assert_eq!(opened.file.document, v1, "{fault:?}");
            assert_eq!(opened.fingerprint, s1.fingerprint);
            assert_eq!(store.list().await.unwrap()[0].meta.revision, 1, "meta sin tocar");
            assert!(store.vfs().file_keys().iter().any(|k| k.ends_with(".tmp")), "queda un .tmp");

            // El huérfano se barre en `init`.
            let report = store.init().await.unwrap();
            assert_eq!(report.swept_tmp, 1, "{fault:?}");
            assert!(!store.vfs().file_keys().iter().any(|k| k.ends_with(".tmp")));

            // Y se puede seguir guardando con la misma huella (nada cambió).
            let s2 = store.save(m.id, &v2, None, Some(s1.fingerprint), ThumbPolicy::Skip).await;
            assert_eq!(store.open(m.id).await.unwrap().file.document, v2);
            assert_eq!(s2.unwrap().meta.revision, 2);
        });
    }
}

/// El `save` siguiente también barre los `.tmp` de SU carpeta.
#[test]
fn the_next_save_sweeps_orphan_tmp_files() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let m = store.create(None).await.unwrap();
        store.vfs().inject(Op::Write, "project.origami", Fault::BeforeRename, Some(1));
        assert!(store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await.is_err());
        assert!(store.vfs().file_keys().iter().any(|k| k.ends_with(".tmp")));
        store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
        assert!(!store.vfs().file_keys().iter().any(|k| k.ends_with(".tmp")));
    });
}

/// INV-3 / PS-ATOM-1: disco lleno ⇒ `QuotaExceeded` y el `.origami` previo intacto.
#[test]
fn a_full_disk_keeps_the_previous_origami() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let m = store.create(None).await.unwrap();
        let s1 = store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
        store.vfs().inject(Op::Write, "project.origami", Fault::Quota, Some(1));
        let err = store.save(m.id, &random_document(1, 3), None, None, ThumbPolicy::Skip).await;
        assert_eq!(err, Err(StoreError::QuotaExceeded));
        let opened = store.open(m.id).await.unwrap();
        assert_eq!(opened.file.document, rich_document());
        assert_eq!(opened.fingerprint, s1.fingerprint);
    });
}

/// PS-CT-3: un fallo en `meta.json` DESPUÉS de escribir el `.origami`: el
/// documento está guardado, `open` abre y `list` no falla (la caché se atrasa).
#[test]
fn a_meta_failure_after_the_origami_still_opens_and_lists() {
    run(async {
        let (store, clock) = new_store(MemVfs::new()).await;
        let m = store.create(Some("Cruz")).await.unwrap();
        store.vfs().inject(Op::Write, "meta.json", Fault::Io("antivirus".into()), Some(1));
        clock.0.advance(9_000);
        let doc = rich_document();
        let saved = store.save(m.id, &doc, None, None, ThumbPolicy::Skip).await.expect("no falla");
        assert!(saved.cache_stale, "se avisa de que la caché quedó atrás");

        let opened = store.open(m.id).await.unwrap();
        assert_eq!(opened.file.document, doc, "el documento SÍ se guardó");
        assert_eq!(opened.fingerprint, saved.fingerprint, "la huella del cliente es la buena");
        let listed = store.list().await.expect("list no falla");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].meta.modified_at, UtcMillis(T0), "meta.json quedó con la fecha vieja");
        assert_eq!(listed[0].health, Health::Ok);
    });
}

/// 6.5: la versión que anota `meta.json` es la del archivo que se escribió: 1 sin trazos «sin
/// plegar» (como siempre) y 2 en cuanto hay alguno.
#[test]
fn the_meta_format_version_follows_the_written_file() {
    use editor_core::document::{FoldState, StrokeInfo};
    run(async {
        let (store, _clock) = new_store(MemVfs::new()).await;
        let m = store.create(Some("Cruz")).await.unwrap();
        assert_eq!(m.format_version, 1, "un proyecto nuevo es versión 1");
        let mut doc = rich_document();
        let s = store.save(m.id, &doc, None, None, ThumbPolicy::Skip).await.unwrap();
        assert_eq!(s.meta.format_version, 1);

        let id = doc
            .elements()
            .iter()
            .find(|e| matches!(e.kind, editor_core::document::ElementKind::Crease { .. }))
            .unwrap()
            .id;
        doc.set_stroke_info(id, StrokeInfo { fold: FoldState::Unfolded, ..StrokeInfo::default() })
            .unwrap();
        let s = store.save(m.id, &doc, None, Some(s.fingerprint), ThumbPolicy::Skip).await.unwrap();
        assert_eq!(s.meta.format_version, 2, "con «sin plegar» el archivo es v2");
        assert_eq!(store.open(m.id).await.unwrap().file.version, 2);
    });
}

/// PS-CT-3: un corte tras escribir `meta.json` del RENOMBRADO y antes de tocar
/// el `.origami`: el listado muestra el nombre nuevo y el proyecto abre.
#[test]
fn a_rename_without_touching_the_origami_lists_the_new_name_and_opens() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let m = store.create(Some("Viejo")).await.unwrap();
        store.rename(m.id, "Nuevo").await.unwrap();
        assert_eq!(store.list().await.unwrap()[0].meta.name.as_str(), "Nuevo");
        let opened = store.open(m.id).await.expect("abre sin error");
        assert_eq!(opened.file.name, "Viejo", "el .origami aún lleva el nombre viejo…");
        assert_eq!(opened.meta.name.as_str(), "Nuevo", "…pero el nombre del almacén es el nuevo");
    });
}

/// `rename` con el disco fallando devuelve el error y NO cambia el nombre.
#[test]
fn a_failed_rename_changes_nothing() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let m = store.create(Some("Viejo")).await.unwrap();
        store.vfs().inject(Op::Write, "meta.json", Fault::Quota, Some(1));
        assert_eq!(store.rename(m.id, "Nuevo").await, Err(StoreError::QuotaExceeded));
        assert_eq!(store.list().await.unwrap()[0].meta.name.as_str(), "Viejo");
    });
}

// ------------------------------------------- creación e importación atómicas

/// Si crear falla a medias, no queda carpeta (ni `.origami` suelto).
#[test]
fn a_failed_create_leaves_no_folder() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        store.vfs().inject(Op::Write, "meta.json", Fault::Quota, Some(1));
        assert_eq!(store.create(None).await, Err(StoreError::QuotaExceeded));
        assert!(store.vfs().file_keys().is_empty(), "{:?}", store.vfs().file_keys());
        assert!(store.vfs().dir_keys().is_empty(), "{:?}", store.vfs().dir_keys());
        // Y el siguiente crea «Sin título 1» (no quedó nada que cuente).
        assert_eq!(store.create(None).await.unwrap().name.as_str(), "Sin título 1");
    });
}

#[test]
fn a_failed_import_leaves_no_folder() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let bytes = rich_document_bytes();
        store.vfs().inject(Op::Write, "project.origami", Fault::Quota, Some(1));
        assert_eq!(store.import(&bytes, "x").await, Err(StoreError::QuotaExceeded));
        assert!(store.vfs().dir_keys().is_empty());
        assert!(store.vfs().file_keys().is_empty());
    });
}

fn rich_document_bytes() -> Vec<u8> {
    save_project("rico", &rich_document(), None).into_bytes()
}

// --------------------------------------------------------------- varios

/// Un `Vfs` que falla al listar la raíz no hace caer `init`/`list` con pánico.
#[test]
fn listing_errors_are_typed() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        store.vfs().inject(Op::ListDir, "", Fault::Permission, Some(1));
        assert!(matches!(store.list().await, Err(StoreError::Io(_))));
        assert!(store.list().await.unwrap().is_empty(), "y se recupera");
    });
}

/// `thumbnail` de un id sin carpeta da `None`, no error (es una caché).
#[test]
fn thumbnail_of_an_unknown_project_is_none() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let id = store.create(None).await.unwrap().id;
        store.vfs().remove_dir_all(&VPath::root().join(&id.as_dir_name()).unwrap()).await.unwrap();
        assert_eq!(store.thumbnail(id).await, Ok(None));
    });
}

/// La fecha de reconstrucción sale de la fecha del ARCHIVO (el «reloj del disco»).
#[test]
fn a_rebuilt_meta_uses_the_files_mtime() {
    run(async {
        let vfs = MemVfs::new();
        vfs.set_now(123_456);
        let (store, _) = new_store(vfs).await;
        let m = store.create(Some("Cruz")).await.unwrap();
        // Una escritura posterior del .origami cambia su mtime en el disco simulado.
        store.vfs().set_now(777_000);
        let bytes = store.export(m.id).await.unwrap();
        store.vfs().write_atomic(&path(m.id, PROJECT_FILE), &bytes).await.unwrap();
        store.vfs().remove_file(&path(m.id, META_FILE)).await.unwrap();
        let r = &store.list().await.unwrap()[0];
        assert_eq!(
            (r.meta.created_at, r.meta.modified_at),
            (UtcMillis(777_000), UtcMillis(777_000))
        );
    });
}

/// Los errores del puerto llegan como `StoreError` tipado, no como `panic`.
#[test]
fn vfs_errors_surface_as_store_errors() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let m = store.create(None).await.unwrap();
        store.vfs().inject(Op::Read, "project.origami", Fault::Permission, Some(1));
        assert!(matches!(store.open(m.id).await, Err(StoreError::Io(_))));
        let _ = VfsError::NotFound; // el tipo del puerto sigue siendo el de `Vfs`
    });
}

// ------------------------------------------------------ T8.2: purga a medias

/// Un fallo al borrar `project.origami` (lo PRIMERO que se borra) no cambia
/// nada: sigue en la papelera, entero, y la purga se reintenta.
#[test]
fn a_purge_that_fails_on_the_origami_changes_nothing_and_can_be_retried() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let m = store.create(Some("Cruz")).await.unwrap();
        store.trash(m.id).await.unwrap();
        store.vfs().inject(Op::Remove, "project.origami", Fault::Io("antivirus".into()), Some(1));

        assert!(matches!(store.purge(m.id).await, Err(StoreError::Io(_))));
        let listed = store.list().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].meta.trashed_at.is_some(), "sigue en la papelera");
        assert!(store.vfs().peek(&path(m.id, PROJECT_FILE)).is_some());
        assert!(store.vfs().peek(&path(m.id, META_FILE)).is_some());

        store.purge(m.id).await.expect("el reintento sí");
        assert!(store.list().await.unwrap().is_empty());
    });
}

/// Orden de borrado: `project.origami` primero. Si falla el resto, la carpeta
/// ya no se lista (no queda un «medio borrado» ACTIVO) y el siguiente arranque
/// la barre porque su `meta.json` dice «papelera vencida».
#[test]
fn a_purge_that_fails_after_the_origami_leaves_no_listed_half_project_and_is_swept_later() {
    run(async {
        let (store, clock) = new_store(MemVfs::new()).await;
        let m = store.create(Some("Cruz")).await.unwrap();
        store.trash(m.id).await.unwrap();
        clock.0.advance(TRASH_RETENTION_MS);
        // Falla el borrado de la CARPETA (la ruta termina en el uuid), no el del archivo.
        store.vfs().inject(Op::Remove, &m.id.as_dir_name(), Fault::Io("bloqueada".into()), Some(1));

        assert_eq!(store.purge_expired().await.unwrap(), vec![m.id], "el proyecto ya no existe");
        assert!(store.list().await.unwrap().is_empty(), "no se lista ni como activo ni como nada");
        assert!(
            store.vfs().peek(&path(m.id, PROJECT_FILE)).is_none(),
            "el .origami se borró primero"
        );
        assert!(store.vfs().peek(&path(m.id, META_FILE)).is_some(), "el resto sigue en disco");

        // Siguiente arranque: se barre el resto (y no se vuelve a contar).
        assert_eq!(store.purge_expired().await.unwrap(), vec![]);
        assert!(store.vfs().peek(&path(m.id, META_FILE)).is_none());
        assert!(store.vfs().dir_keys().is_empty(), "ni la carpeta queda");
    });
}

/// La purga manual de un proyecto cuya carpeta no se puede borrar del todo
/// también lo hace desaparecer (el `.origami` ya no está).
#[test]
fn a_manual_purge_removes_the_origami_even_if_the_folder_cleanup_fails() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let m = store.create(None).await.unwrap();
        store.trash(m.id).await.unwrap();
        store.vfs().inject(Op::Remove, &m.id.as_dir_name(), Fault::Io("x".into()), Some(1));
        store.purge(m.id).await.unwrap();
        assert!(store.list().await.unwrap().is_empty());
        assert_eq!(store.export(m.id).await, Err(StoreError::NotFound));
    });
}

/// PS-ATOM-1 / PS-META-2: un fallo al escribir `meta.json` al mandar a la
/// papelera no deja el proyecto a medias: el error sale y sigue activo.
#[test]
fn a_failed_trash_leaves_the_project_active() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let m = store.create(None).await.unwrap();
        store.vfs().inject(Op::Write, "meta.json", Fault::Quota, Some(1));
        assert_eq!(store.trash(m.id).await, Err(StoreError::QuotaExceeded));
        assert!(store.list().await.unwrap()[0].meta.trashed_at.is_none());
    });
}

/// La migración no deja un proyecto huérfano si no puede registrarse.
#[test]
fn a_migration_that_cannot_be_recorded_leaves_no_project_behind() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let bytes = save_project("autosave", &rich_document(), None).into_bytes();
        store.vfs().inject(Op::Write, "migrated.json", Fault::Quota, Some(1));
        assert_eq!(store.migrate_legacy("cwd:x", &bytes).await, Err(StoreError::QuotaExceeded));
        assert!(store.list().await.unwrap().is_empty(), "sin registro no hay proyecto");
        assert!(store.vfs().dir_keys().is_empty(), "ni carpeta");
        // Y se puede reintentar.
        assert!(matches!(
            store.migrate_legacy("cwd:x", &bytes).await,
            Ok(crate::store::MigrationOutcome::Migrated(_))
        ));
    });
}

/// La huella decide por sí sola: dos autoguardados del MISMO origen y de la MISMA
/// longitud pero distinto contenido son dos migraciones (la longitud no basta).
#[test]
fn migrate_legacy_same_origin_same_length_different_content_migrates_twice() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let a = save_project("autosave A", &rich_document(), None).into_bytes();
        let b = save_project("autosave B", &rich_document(), None).into_bytes();
        assert_eq!(a.len(), b.len(), "el fixture debe ser de la misma longitud");
        assert_ne!(a, b);
        assert!(matches!(
            store.migrate_legacy("web:x", &a).await,
            Ok(crate::store::MigrationOutcome::Migrated(_))
        ));
        assert!(matches!(
            store.migrate_legacy("web:x", &b).await,
            Ok(crate::store::MigrationOutcome::Migrated(_))
        ));
        assert_eq!(store.list().await.unwrap().len(), 2);
    });
}

// ------------------------------- decisión A: `list` no escribe (L10b)

/// (a) `list` con 3 `meta.json` perdidos: CERO escrituras de cualquier tipo y
/// los tres metas correctos, señalados como pendientes.
#[test]
fn list_without_meta_json_performs_zero_writes() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let mut perdidos = Vec::new();
        for n in ["Uno", "Dos", "Tres"] {
            let m = store.create(Some(n)).await.unwrap();
            store.vfs().remove_file(&path(m.id, META_FILE)).await.unwrap();
            perdidos.push(m.id);
        }
        store.vfs().reset_write_counts();
        let listed = store.list().await.unwrap();
        assert_eq!(store.vfs().total_writes(), 0, "list no escribe NADA");
        assert_eq!(listed.len(), 3);
        for p in &listed {
            assert!(p.cache_stale && p.health == Health::Ok);
            assert!(perdidos.contains(&p.meta.id));
        }
        let mut nombres: Vec<_> = listed.iter().map(|p| p.meta.name.as_str()).collect();
        nombres.sort();
        assert_eq!(nombres, ["Dos", "Tres", "Uno"]);
        // También `list_with_locks`.
        store.list_with_locks(&crate::locks::MemLocks::new("yo")).await.unwrap();
        assert_eq!(store.vfs().total_writes(), 0);
    });
}

/// Un proyecto dañado no se marca para persistir: no hay meta real que guardar.
#[test]
fn damaged_projects_are_not_flagged_for_persisting() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let m = store.create(None).await.unwrap();
        store.vfs().put(&path(m.id, PROJECT_FILE), b"{ esto no es un proyecto");
        store.vfs().remove_file(&path(m.id, META_FILE)).await.unwrap();
        let listed = store.list().await.unwrap();
        assert!(matches!(listed[0].health, Health::Damaged(_)));
        assert!(!listed[0].cache_stale);
    });
}

/// (b) La persistencia escribe los metas SIN durabilidad y la segunda `list`
/// ya no abre ningún `.origami`.
#[test]
fn persisting_writes_the_metas_without_durability_and_the_next_list_is_cheap() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        for _ in 0..3 {
            let m = store.create(None).await.unwrap();
            store.vfs().remove_file(&path(m.id, META_FILE)).await.unwrap();
        }
        let pendientes: Vec<ProjectMeta> =
            store.list().await.unwrap().into_iter().map(|p| p.meta).collect();
        store.vfs().reset_write_counts();
        assert_eq!(store.persist_rebuilt_meta(&pendientes).await, 3);
        assert_eq!(store.vfs().write_count("meta.json"), 3);
        assert_eq!(store.vfs().cache_write_count(), 3, "las tres, por la vía sin fsync");
        assert_eq!(store.vfs().total_writes(), 3, "y nada más");

        store.vfs().reset_read_counts();
        let listed = store.list().await.unwrap();
        assert!(listed.iter().all(|p| !p.cache_stale));
        assert_eq!(store.vfs().read_count(".origami"), 0, "ya no reconstruye");
    });
}

/// (c) Si entre la lista y la persistencia el `.origami` cambió (aunque su
/// `meta.json` siga ausente porque el del `save` falló), NO se escribe un meta
/// con la fecha vieja.
#[test]
fn persisting_skips_a_meta_whose_origami_changed_in_between() {
    run(async {
        let (store, clock) = new_store(MemVfs::new()).await;
        store.vfs().set_now(T0);
        let m = store.create(None).await.unwrap();
        store.vfs().remove_file(&path(m.id, META_FILE)).await.unwrap();
        let viejos: Vec<ProjectMeta> =
            store.list().await.unwrap().into_iter().map(|p| p.meta).collect();

        // Otro save: el .origami cambia (reloj del disco avanzado), pero su
        // meta.json falla y queda ausente.
        store.vfs().set_now(T0 + 5_000);
        clock.0.set(T0 + 5_000);
        // Documento DISTINTO: con bytes idénticos el guardado ya no escribe nada.
        store.vfs().inject(Op::Write, "meta.json", Fault::Quota, Some(1));
        let s = store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
        assert!(s.cache_stale);
        assert!(store.vfs().peek(&path(m.id, META_FILE)).is_none());

        assert_eq!(store.persist_rebuilt_meta(&viejos).await, 0);
        assert!(store.vfs().peek(&path(m.id, META_FILE)).is_none(), "no escribió el meta viejo");
    });
}

/// La persistencia es caché: un fallo de escritura no es un error y el resto se escribe.
#[test]
fn a_failing_cache_write_does_not_stop_the_others() {
    run(async {
        let (store, _) = new_store(MemVfs::new()).await;
        let a = store.create(None).await.unwrap();
        let b = store.create(None).await.unwrap();
        for m in [&a, &b] {
            store.vfs().remove_file(&path(m.id, META_FILE)).await.unwrap();
        }
        let pendientes: Vec<ProjectMeta> =
            store.list().await.unwrap().into_iter().map(|p| p.meta).collect();
        store.vfs().inject(Op::Write, "meta.json", Fault::Io("antivirus".into()), Some(1));
        assert_eq!(store.persist_rebuilt_meta(&pendientes).await, 1);
    });
}

// ------------------------------------- T14.0a: el barrido respeta lo reciente

/// Causa raíz de un fallo intermitente medido en el cliente: una segunda
/// instancia que ARRANCA barría el `.tmp` de una escritura EN VUELO de la
/// primera, y el `rename` de esta daba `NotFound`. `init` solo barre lo viejo
/// (más de `TMP_GRACE_MS`): un `.tmp` reciente puede ser de alguien que escribe.
#[test]
fn init_does_not_sweep_a_recent_tmp_that_may_be_an_inflight_write() {
    run(async {
        let (store, clock) = new_store(MemVfs::new()).await;
        let m = store.create(Some("Cruz")).await.unwrap();
        store.vfs().set_now(clock.0.now().0);
        store.vfs().inject(Op::Write, "project.origami", Fault::BeforeRename, Some(1));
        assert!(store.save(m.id, &rich_document(), None, None, ThumbPolicy::Skip).await.is_err());
        let hay_tmp = |s: &contract::TestStore<MemVfs>| {
            s.vfs().file_keys().iter().any(|k| k.ends_with(".tmp"))
        };
        assert!(hay_tmp(&store));

        // Recién escrito: podría ser de otra instancia que está guardando.
        clock.0.advance(TMP_GRACE_MS - 1);
        assert_eq!(store.init().await.unwrap().swept_tmp, 0);
        assert!(hay_tmp(&store), "un .tmp reciente no se barre");

        // Cumplido el plazo, ya es un huérfano.
        clock.0.advance(1);
        assert_eq!(store.init().await.unwrap().swept_tmp, 1);
        assert!(!hay_tmp(&store));
    });
}

// ------------- S1: el `.origami` vacío sin meta es un resto, y el barrido lo retira

/// Un `project.origami` de 0 bytes sin `meta.json` válido es lo que deja una
/// creación que murió entre abrir el archivo y cerrarlo. El barrido de `init` lo
/// retira, con el MISMO plazo de gracia que los `.tmp` (podría ser la creación EN
/// VUELO de otra pestaña), y NUNCA si hay `meta.json` válido (ahí hay un proyecto
/// truncado, que el usuario ve «dañado» y decide).
#[test]
fn init_sweeps_an_empty_origami_without_meta_only_after_the_grace_period() {
    run(async {
        let (store, clock) = new_store(MemVfs::new()).await;
        let resto = store.create(Some("Resto")).await.unwrap();
        let truncado = store.create(Some("Truncado")).await.unwrap();
        store.vfs().set_now(clock.0.now().0);
        for m in [&resto, &truncado] {
            store.vfs().write_atomic(&path(m.id, PROJECT_FILE), b"").await.unwrap();
        }
        store.vfs().remove_file(&path(resto.id, META_FILE)).await.unwrap();
        let vfs = store.vfs();
        let existe = |id| {
            let p = path(id, PROJECT_FILE);
            async move { vfs.read(&p).await.unwrap().is_some() }
        };

        clock.0.advance(TMP_GRACE_MS - 1);
        assert_eq!(store.init().await.unwrap().swept_tmp, 0);
        assert!(existe(resto.id).await, "reciente: puede ser una creación en vuelo");

        clock.0.advance(1);
        assert_eq!(store.init().await.unwrap().swept_tmp, 1);
        assert!(!existe(resto.id).await, "vencido y sin meta: se retira");
        assert!(existe(truncado.id).await, "con meta válido NO se toca");
        assert!(store.list().await.unwrap().iter().all(|p| p.meta.id != resto.id));
    });
}
