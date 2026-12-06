//! La batería de contrato sobre `StdVfs` + tempdir (el adaptador de escritorio).
//!
//! Misma lista de escenarios que `contract_mem.rs`: un adaptador no está
//! terminado hasta pasar la batería completa, y aquí corre sobre disco real.
//! Más lo que solo se puede comprobar sobre disco: el barrido de `.tmp`.

#![cfg(not(target_arch = "wasm32"))]

use project_store::block_on::block_on;
use project_store::contract;
use project_store::{DirStore, ManualClock, RandomIdsForTests, StdVfs, ThumbPolicy};
use std::cell::RefCell;
use std::future::Future;

fn run<T>(f: impl Future<Output = T>) -> T {
    block_on(f).expect("StdVfs resuelve al instante")
}

macro_rules! contract_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let dir = tempfile::tempdir().unwrap();
                run(contract::$name(StdVfs::new(dir.path())));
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

#[test]
fn run_all_executes_the_whole_battery_on_disk() {
    let dirs = RefCell::new(Vec::new());
    run(contract::run_all(|| {
        let d = tempfile::tempdir().unwrap();
        let vfs = StdVfs::new(d.path());
        dirs.borrow_mut().push(d); // vivo hasta el final del test
        vfs
    }));
}

/// PS-ATOM-1: los `.tmp` huérfanos (restos de un corte) se barren en `init` y
/// en el siguiente `save`, y el proyecto sigue abriendo la última versión íntegra.
#[test]
fn orphan_tmp_files_are_swept_by_init_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let store = DirStore::new(
        StdVfs::new(dir.path()),
        ManualClock::new(1_800_000_000_000),
        RandomIdsForTests::new(7),
    );
    run(async {
        store.init().await.unwrap();
        let meta = store.create(Some("Grulla")).await.unwrap();
        let proyecto = dir.path().join(meta.id.as_dir_name());

        // Un corte a mitad de escritura: `.tmp` truncado junto al archivo bueno.
        std::fs::write(proyecto.join("project.origami.1-0.tmp"), b"{\"vers").unwrap();
        std::fs::write(dir.path().join("session.json.1-0.tmp"), b"{").unwrap();
        let opened = store.open(meta.id).await.unwrap();
        assert_eq!(opened.file.name, "Grulla", "lo íntegro sigue abriendo");

        let report = store.init().await.unwrap();
        assert_eq!(report.swept_tmp, 2);
        assert!(!proyecto.join("project.origami.1-0.tmp").exists());
        assert!(!dir.path().join("session.json.1-0.tmp").exists());

        std::fs::write(proyecto.join("meta.json.2-0.tmp"), b"{").unwrap();
        store.save(meta.id, &opened.file.document, None, None, ThumbPolicy::Skip).await.unwrap();
        assert!(!proyecto.join("meta.json.2-0.tmp").exists(), "save también barre");
    });
}

/// PS-LOCK-3 sobre disco: la insignia sale del bloqueo REAL del sistema
/// operativo, y mirar la lista no toma el bloqueo.
#[test]
fn list_with_locks_sees_the_real_os_lock() {
    use project_store::{FileLocks, LockHolder, Locks, UtcMillis};
    let dir = tempfile::tempdir().unwrap();
    let store = DirStore::new(
        StdVfs::new(dir.path()),
        ManualClock::new(1_800_000_000_000),
        RandomIdsForTests::new(9),
    );
    let holder = |pid| LockHolder { pid, instance_id: format!("i{pid}"), started_at: UtcMillis(1) };
    let ventana_a = FileLocks::new(dir.path(), holder(1));
    let ventana_b = FileLocks::new(dir.path(), holder(2));
    run(async {
        store.init().await.unwrap();
        let a = store.create(None).await.unwrap();
        let b = store.create(None).await.unwrap();
        ventana_a.acquire(a.id).await.unwrap();

        let vistos = store.list_with_locks(&ventana_b).await.unwrap();
        assert!(vistos.iter().find(|p| p.meta.id == a.id).unwrap().locked_elsewhere);
        assert!(!vistos.iter().find(|p| p.meta.id == b.id).unwrap().locked_elsewhere);
        // No se tomó nada: A sigue de titular, y B (libre) lo puede tomar B.
        assert!(ventana_b.acquire(a.id).await.is_err());
        ventana_b.acquire(b.id).await.unwrap();
        // `save` y `export` funcionan con el proyecto bloqueado por otro.
        store.export(a.id).await.unwrap();
        let abierto = store.open(a.id).await.unwrap();
        store.save(a.id, &abierto.file.document, None, None, ThumbPolicy::Skip).await.unwrap();
    });
}

/// PM-MIG-1: el autosave antiguo NUNCA se toca. El almacén solo recibe sus
/// bytes: tras migrar, el archivo original sigue idéntico, con la misma fecha.
#[test]
fn migrating_a_legacy_autosave_never_touches_the_original() {
    use project_store::MigrationOutcome;
    let dir = tempfile::tempdir().unwrap();
    let almacen = dir.path().join("proyectos");
    std::fs::create_dir(&almacen).unwrap();
    let original = dir.path().join("origami-autosave.origami");
    let bytes = formats::project::save_project("autosave", &contract::rich_document(), None);
    std::fs::write(&original, &bytes).unwrap();
    let antes = std::fs::metadata(&original).unwrap().modified().unwrap();

    let store = DirStore::new(
        StdVfs::new(&almacen),
        ManualClock::new(1_800_000_000_000),
        RandomIdsForTests::new(4),
    );
    run(async {
        store.init().await.unwrap();
        let leido = std::fs::read(&original).unwrap();
        let r = store.migrate_legacy("cwd:origami-autosave.origami", &leido).await.unwrap();
        assert!(matches!(r, MigrationOutcome::Migrated(_)));
        let otra_vez = store.migrate_legacy("cwd:origami-autosave.origami", &leido).await.unwrap();
        assert_eq!(otra_vez, MigrationOutcome::AlreadyMigrated);
    });
    assert_eq!(std::fs::read(&original).unwrap(), bytes.as_bytes(), "bytes idénticos");
    assert_eq!(std::fs::metadata(&original).unwrap().modified().unwrap(), antes, "misma fecha");
    assert!(almacen.join("migrated.json").is_file());
}
