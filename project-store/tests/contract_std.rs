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
    rebuilt_projects_without_a_useful_name_are_recovered,
    list_rebuilds_a_foreign_or_future_meta,
    damaged_origami_is_listed_not_fatal,
    missing_thumbnail_never_blocks,
    save_and_open_roundtrip,
    save_and_open_keeps_every_f64_bit,
    save_rejects_missing_and_trashed,
    save_with_a_stale_fingerprint_conflicts,
    the_origami_carries_the_stores_name,
    rename_keeps_modified_at_and_validates,
    export_returns_the_stored_bytes,
    import_creates_a_new_project,
    import_of_invalid_files_leaves_no_residue,
    import_over_the_limit_is_too_large,
    thumbnails_respect_the_size_caps,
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
