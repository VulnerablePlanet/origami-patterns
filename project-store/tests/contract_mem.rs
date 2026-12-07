//! La batería de contrato sobre `MemVfs` (el primer adaptador del puerto).
//!
//! Es un test de INTEGRACIÓN a propósito: usa solo la API pública del crate con
//! la feature `contract` (activada por la auto-dependencia de desarrollo), igual
//! que la usarán los adaptadores de `client` y `StdVfs`.

use project_store::block_on::block_on;
use project_store::contract;
use project_store::MemVfs;
use std::future::Future;

fn run<T>(f: impl Future<Output = T>) -> T {
    block_on(f).expect("MemVfs resuelve al instante")
}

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

/// `run_all` es lo que ejecutará cada adaptador de una vez: tiene que cubrir
/// los mismos escenarios y funcionar con un `Vfs` nuevo por escenario.
#[test]
fn run_all_executes_the_whole_battery() {
    run(contract::run_all(MemVfs::new));
}
