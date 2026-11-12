//! Dos «pestañas» (dos `DirStore` independientes) sobre el MISMO almacén de archivos.
//!
//! L20 afirmó que, sin bloqueo entre pestañas, «la última gana». Este test mide qué
//! ocurre de verdad: cada pestaña lleva su propio `DirStore` y su propia huella, y
//! comparten solo los archivos (como dos pestañas sobre el mismo OPFS).

use project_store::block_on::block_on;
use project_store::contract::{random_document, rich_document};
use project_store::{
    DirEntry, DirStore, Fingerprint, ManualClock, MemVfs, RandomIdsForTests, StoreError,
    ThumbPolicy, UtcMillis, VPath, Vfs, VfsError,
};
use std::future::Future;
use std::rc::Rc;

fn run<T>(f: impl Future<Output = T>) -> T {
    block_on(f).expect("MemVfs resuelve al instante")
}

/// El mismo `MemVfs` visto desde dos almacenes.
#[derive(Clone)]
struct Shared(Rc<MemVfs>);

impl Vfs for Shared {
    async fn read(&self, p: &VPath) -> Result<Option<Vec<u8>>, VfsError> {
        self.0.read(p).await
    }
    async fn write_atomic(&self, p: &VPath, b: &[u8]) -> Result<(), VfsError> {
        self.0.write_atomic(p, b).await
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
    async fn modified_ms(&self, p: &VPath) -> Result<Option<UtcMillis>, VfsError> {
        self.0.modified_ms(p).await
    }
}

type Tab = DirStore<Shared, ManualClock, RandomIdsForTests>;

fn tab(vfs: &Shared, seed: u64) -> Tab {
    DirStore::new(vfs.clone(), ManualClock::new(1_000), RandomIdsForTests::new(seed))
}

/// Sin bloqueo entre pestañas, la que guarda con una huella VIEJA recibe
/// `Conflict` y NO escribe: «la última gana» era falso. Solo gana la última si
/// el usuario lo elige («Sobrescribir» = `expected: None`).
#[test]
fn the_stale_tab_conflicts_instead_of_overwriting() {
    run(async {
        let vfs = Shared(Rc::new(MemVfs::new()));
        let a = tab(&vfs, 1);
        let b = tab(&vfs, 2);
        a.init().await.unwrap();
        let meta = a.create(Some("Grulla")).await.unwrap();

        let abierto_a = a.open(meta.id).await.unwrap();
        let abierto_b = b.open(meta.id).await.unwrap();
        assert_eq!(abierto_a.fingerprint, abierto_b.fingerprint);

        let doc_a = random_document(1, 3);
        let guardado_a = a
            .save(meta.id, &doc_a, None, Some(abierto_a.fingerprint), ThumbPolicy::Skip)
            .await
            .unwrap();
        let en_disco = a.export(meta.id).await.unwrap();

        let r = b
            .save(meta.id, &rich_document(), None, Some(abierto_b.fingerprint), ThumbPolicy::Skip)
            .await;
        assert_eq!(r, Err(StoreError::Conflict { current: guardado_a.fingerprint }));
        assert_eq!(b.export(meta.id).await.unwrap(), en_disco, "el conflicto no escribió");
        assert_eq!(Fingerprint::of(&en_disco), guardado_a.fingerprint);
    });
}
