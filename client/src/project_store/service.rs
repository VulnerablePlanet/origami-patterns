//! El servicio que atiende las peticiones: una sola implementación, genérica
//! sobre el adaptador de archivos y el de bloqueos, que comparten el backend en
//! memoria y el hilo de escritorio.

use super::{StoreReply, StoreRequest};
use project_store::{Clock, DirStore, IdSource, Locks, StoreError, Vfs};

pub struct StoreService<V: Vfs, C: Clock, I: IdSource, L: Locks> {
    pub store: DirStore<V, C, I>,
    pub locks: L,
}

impl<V: Vfs, C: Clock, I: IdSource, L: Locks> StoreService<V, C, I, L> {
    pub fn new(store: DirStore<V, C, I>, locks: L) -> Self {
        StoreService { store, locks }
    }

    /// Atiende UNA petición.
    pub async fn handle(&self, request: StoreRequest) -> Result<StoreReply, StoreError> {
        use StoreRequest as Rq;
        let store = &self.store;
        Ok(match request {
            Rq::List => StoreReply::Listed(store.list_with_locks(&self.locks).await?),
            Rq::Create { name } => StoreReply::Created(store.create(name.as_deref()).await?),
            Rq::Open { id } => StoreReply::Opened(Box::new(store.open(id).await?)),
            Rq::Save { id, document, view, expected, thumb } => {
                StoreReply::Saved(store.save(id, &document, view, expected, thumb).await?)
            }
            Rq::Rename { id, name } => StoreReply::Renamed(store.rename(id, &name).await?),
            Rq::Trash { id } => StoreReply::Trashed(store.trash(id).await?),
            Rq::Restore { id } => StoreReply::Restored(store.restore(id).await?),
            Rq::Purge { id } => {
                store.purge(id).await?;
                StoreReply::Purged
            }
            Rq::Thumbnail { id } => StoreReply::Thumbnail(store.thumbnail(id).await?),
            Rq::Prefs => StoreReply::Prefs(store.prefs().await),
            Rq::SetSort { sort } => {
                let mut prefs = store.prefs().await;
                prefs.sort = Some(sort);
                store.set_prefs(&prefs).await?;
                StoreReply::PrefsSet
            }
            Rq::PurgeExpired => StoreReply::PurgedExpired(store.purge_expired().await?),
            Rq::Export { id } => StoreReply::Exported(store.export(id).await?),
            Rq::Import { bytes, suggested } => {
                StoreReply::Imported(store.import(&bytes, &suggested).await?)
            }
            Rq::Session => StoreReply::Session(store.session().await),
            Rq::ClearSession { id } => {
                store.clear_session_if(id).await?;
                StoreReply::SessionSet
            }
            Rq::SetSession { active } => {
                store.set_session(active).await?;
                StoreReply::SessionSet
            }
            Rq::AckDurability => {
                let mut prefs = store.prefs().await;
                prefs.durability_ack = true;
                store.set_prefs(&prefs).await?;
                StoreReply::PrefsSet
            }
            Rq::Acquire { id } => {
                self.locks.acquire(id).await?;
                StoreReply::Acquired
            }
            Rq::Release { id } => {
                self.locks.release(id).await;
                StoreReply::Released
            }
            Rq::MigrateLegacy { origin, bytes } => {
                StoreReply::Migrated(store.migrate_legacy(&origin, &bytes).await?)
            }
            Rq::PersistMeta { metas } => {
                StoreReply::MetaPersisted { written: store.persist_rebuilt_meta(&metas).await }
            }
        })
    }
}

/// Trabajo que el backend encola solo, DESPUÉS de responder: si un `List`
/// reconstruyó `meta.json` en memoria, se persisten aparte (decisión A: `list`
/// no escribe). `None` si no hay nada pendiente.
pub fn follow_up(result: &Result<StoreReply, StoreError>) -> Option<StoreRequest> {
    let Ok(StoreReply::Listed(projects)) = result else { return None };
    let metas: Vec<_> = projects.iter().filter(|p| p.cache_stale).map(|p| p.meta.clone()).collect();
    (!metas.is_empty()).then_some(StoreRequest::PersistMeta { metas })
}
