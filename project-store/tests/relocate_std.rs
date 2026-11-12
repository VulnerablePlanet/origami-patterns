//! `relocate` entre dos carpetas REALES (`StdVfs` → `StdVfs`), con el bloqueo
//! del sistema operativo de `FileLocks` decidiendo qué proyectos se omiten.

#![cfg(not(target_arch = "wasm32"))]

use project_store::block_on::block_on;
use project_store::contract::{random_document, rich_document};
use project_store::relocate::{delete_old_copy, relocate, Confirmed};
use project_store::{
    DirStore, FileLocks, LockHolder, Locks, ManualClock, RandomIdsForTests, StdVfs, ThumbPolicy,
    UtcMillis,
};
use std::future::Future;

fn run<T>(f: impl Future<Output = T>) -> T {
    block_on(f).expect("StdVfs resuelve al instante")
}

fn holder(pid: u32) -> LockHolder {
    LockHolder { pid, instance_id: format!("i{pid}"), started_at: UtcMillis(1) }
}

fn store(dir: &std::path::Path, seed: u64) -> DirStore<StdVfs, ManualClock, RandomIdsForTests> {
    DirStore::new(
        StdVfs::new(dir),
        ManualClock::new(1_800_000_000_000),
        RandomIdsForTests::new(seed),
    )
}

#[test]
fn moves_between_two_real_folders_skipping_what_another_process_holds() {
    let origen = tempfile::tempdir().unwrap();
    let destino = tempfile::tempdir().unwrap();
    let src = store(origen.path(), 1);
    let dst = store(destino.path(), 2);
    let otra_ventana = FileLocks::new(origen.path(), holder(111));
    let yo = FileLocks::new(origen.path(), holder(222));

    run(async {
        src.init().await.unwrap();
        let a = src.create(Some("Grulla")).await.unwrap().id;
        let b = src.create(Some("Rana")).await.unwrap().id;
        let c = src.create(Some("Ocupado")).await.unwrap().id;
        src.save(a, &rich_document(), None, None, ThumbPolicy::regenerate()).await.unwrap();
        src.save(b, &random_document(3, 5), None, None, ThumbPolicy::regenerate()).await.unwrap();
        src.trash(b).await.unwrap();
        src.set_session(Some(a)).await.unwrap();
        otra_ventana.acquire(c).await.unwrap(); // deja `lock` y `lock.json` en la carpeta de c

        let informe = relocate(src.vfs(), dst.vfs(), &yo).await.unwrap();
        assert!(informe.succeeded(), "{informe:?}");
        assert_eq!(informe.skipped_locked, vec![c]);
        let mut copiados = informe.copied.clone();
        copiados.sort();
        let mut esperados = vec![a, b];
        esperados.sort();
        assert_eq!(copiados, esperados);

        // En el destino: mismos bytes, la papelera sigue siendo papelera y no
        // viajó ningún bloqueo.
        for id in [a, b] {
            let nombre = id.as_dir_name();
            for f in ["project.origami", "meta.json"] {
                assert_eq!(
                    std::fs::read(origen.path().join(&nombre).join(f)).unwrap(),
                    std::fs::read(destino.path().join(&nombre).join(f)).unwrap(),
                    "{nombre}/{f}"
                );
            }
        }
        assert!(!destino.path().join(c.as_dir_name()).exists());
        assert!(dst
            .list()
            .await
            .unwrap()
            .iter()
            .any(|p| p.meta.id == b && p.meta.trashed_at.is_some()));
        assert_eq!(dst.session().await.active, Some(a));
        assert_eq!(dst.open(a).await.unwrap().file.document, rich_document());

        // Borrar la copia antigua: solo lo copiado; el bloqueado y la raíz se quedan.
        let borrado = delete_old_copy(src.vfs(), &informe, Confirmed::by_explicit_user_action())
            .await
            .unwrap();
        assert!(borrado.failed.is_empty(), "{borrado:?}");
        assert!(!origen.path().join(a.as_dir_name()).exists());
        assert!(!origen.path().join(b.as_dir_name()).exists());
        assert!(origen.path().join(c.as_dir_name()).join("project.origami").is_file());
        assert!(origen.path().is_dir());
        assert!(!origen.path().join("session.json").exists(), "el archivo propio que viajó");
    });
}

/// S2 con carpetas reales: un proyecto que cambió en el origen tras la copia NO se borra.
#[test]
fn does_not_delete_a_project_edited_in_the_source_after_copying() {
    let origen = tempfile::tempdir().unwrap();
    let destino = tempfile::tempdir().unwrap();
    let src = store(origen.path(), 5);
    let dst = store(destino.path(), 6);
    let yo = FileLocks::new(origen.path(), holder(333));
    run(async {
        src.init().await.unwrap();
        let a = src.create(Some("Grulla")).await.unwrap().id;
        let b = src.create(Some("Rana")).await.unwrap().id;
        src.save(a, &rich_document(), None, None, ThumbPolicy::Skip).await.unwrap();
        src.save(b, &random_document(3, 5), None, None, ThumbPolicy::Skip).await.unwrap();
        let informe = relocate(src.vfs(), dst.vfs(), &yo).await.unwrap();
        assert!(informe.succeeded(), "{informe:?}");
        // Otra instancia que sigue apuntando a la carpeta vieja edita `a` despues.
        src.save(a, &random_document(7, 2), None, None, ThumbPolicy::Skip).await.unwrap();
        let borrado = delete_old_copy(src.vfs(), &informe, Confirmed::by_explicit_user_action())
            .await
            .unwrap();
        assert_eq!(borrado.kept_changed, vec![a]);
        assert_eq!(borrado.removed_projects, vec![b]);
        assert!(origen.path().join(a.as_dir_name()).join("project.origami").is_file());
        assert!(!origen.path().join(b.as_dir_name()).exists());
    });
}
