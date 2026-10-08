//! Backend de ESCRITORIO: un hilo trabajador dueño del almacén en disco.
//!
//! El hilo construye `DirStore<StdVfs>` + `FileLocks` DENTRO de sí mismo (los
//! bloqueos usan `RefCell`, no son `Send`): lo único que cruza la frontera son
//! peticiones y respuestas, por dos canales `mpsc`. El hilo principal nunca
//! toca el disco, así que ni un antivirus lento ni una unidad de red congelan
//! un frame.

use super::env::{SystemClock, UuidIds};
use super::service::{follow_up, StoreService};
use super::{ReqId, StoreEnvelope, StoreRequest};
use project_store::block_on::block_on;
use project_store::{Clock, DirStore, FileLocks, LockHolder, StdVfs, StoreError};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::JoinHandle;

enum Job {
    Request(ReqId, StoreRequest),
    Shutdown,
}

pub struct ThreadBackend {
    jobs: Sender<Job>,
    replies: Receiver<StoreEnvelope>,
    worker: Option<JoinHandle<()>>,
}

fn pending() -> StoreError {
    StoreError::Io("el almacén en disco quedó pendiente".into())
}

impl ThreadBackend {
    /// Lanza el hilo trabajador sobre la carpeta de proyectos `root`.
    pub fn spawn(root: PathBuf) -> std::io::Result<Self> {
        let (jobs, job_rx) = channel::<Job>();
        let (reply_tx, replies) = channel::<StoreEnvelope>();
        let worker = std::thread::Builder::new()
            .name("origami-project-store".into())
            .spawn(move || worker_loop(root, job_rx, reply_tx))?;
        Ok(ThreadBackend { jobs, replies, worker: Some(worker) })
    }

    pub fn submit(&self, id: ReqId, request: StoreRequest) {
        // Si el hilo ya terminó (cierre), la petición se pierde: no hay a quién
        // contestar. Nunca bloquea ni hace `panic`.
        let _ = self.jobs.send(Job::Request(id, request));
    }

    pub fn drain(&self) -> Vec<StoreEnvelope> {
        self.replies.try_iter().collect()
    }

    /// Cierre limpio: avisa al hilo, que termina lo que tenía en cola, y lo
    /// espera. Devuelve `true` si terminó sin `panic`. Idempotente.
    pub fn shutdown(&mut self) -> bool {
        let _ = self.jobs.send(Job::Shutdown);
        match self.worker.take() {
            Some(handle) => handle.join().is_ok(),
            None => true,
        }
    }
}

impl Drop for ThreadBackend {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker_loop(root: PathBuf, jobs: Receiver<Job>, replies: Sender<StoreEnvelope>) {
    let holder = LockHolder {
        pid: std::process::id(),
        instance_id: uuid::Uuid::new_v4().to_string(),
        started_at: SystemClock.now(),
    };
    let service = StoreService::new(
        DirStore::new(StdVfs::new(&root), SystemClock, UuidIds),
        FileLocks::new(&root, holder),
    );
    // Preparar la carpeta (crearla si es la de por defecto, barrer `.tmp`,
    // purgar la papelera vencida). Un fallo no impide arrancar: se avisa por el
    // canal de trabajo en segundo plano y cada petición dará su propio error.
    match block_on(service.store.init()) {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => {
            let _ = replies.send(StoreEnvelope { id: ReqId::BACKGROUND, result: Err(e) });
        }
        Err(_) => {
            let _ = replies.send(StoreEnvelope { id: ReqId::BACKGROUND, result: Err(pending()) });
        }
    }

    while let Ok(Job::Request(id, request)) = jobs.recv() {
        let result = block_on(service.handle(request)).unwrap_or_else(|_| Err(pending()));
        let extra = follow_up(&result);
        if replies.send(StoreEnvelope { id, result }).is_err() {
            return; // el cliente ya no escucha
        }
        // DESPUÉS de responder: el cliente ya tiene su lista; persistir los
        // `meta.json` reconstruidos (sin fsync) no la retrasa.
        if let Some(extra) = extra {
            let result = block_on(service.handle(extra)).unwrap_or_else(|_| Err(pending()));
            if replies.send(StoreEnvelope { id: ReqId::BACKGROUND, result }).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::client::StoreClientRes;
    use super::super::StoreReply;
    use super::*;
    use editor_core::document::EditorDocument;
    use project_store::ThumbPolicy;
    use std::time::{Duration, Instant};

    /// Espera (con tope) a tener `n` respuestas del hilo.
    fn esperar(client: &mut StoreClientRes, n: usize) -> Vec<StoreEnvelope> {
        let limite = Instant::now() + Duration::from_secs(20);
        let mut todas = Vec::new();
        while todas.len() < n {
            assert!(Instant::now() < limite, "el hilo no respondió: {todas:?}");
            todas.extend(client.drain());
            std::thread::sleep(Duration::from_millis(2));
        }
        todas
    }

    fn creado(client: &mut StoreClientRes) -> project_store::ProjectMeta {
        client.submit(StoreRequest::Create { name: None });
        let r = esperar(client, 1);
        let Ok(StoreReply::Created(meta)) = &r[0].result else { panic!("Created, no {:?}", r[0]) };
        meta.clone()
    }

    /// PS-DESK-1 en el cliente: crear, guardar, listar y abrir contra el DISCO
    /// real, sin que el hilo principal espere al disco más de un frame.
    #[test]
    fn crear_guardar_y_listar_en_disco_sin_bloquear_el_hilo_principal() {
        let dir = tempfile::tempdir().unwrap();
        let mut client = StoreClientRes::threaded(dir.path().to_path_buf()).unwrap();
        let mut peor = Duration::ZERO;
        let mut medir = |client: &mut StoreClientRes, req: StoreRequest| {
            let t = Instant::now();
            let id = client.submit(req);
            peor = peor.max(t.elapsed());
            id
        };

        let c = medir(&mut client, StoreRequest::Create { name: Some("Grulla".into()) });
        let respuestas = esperar(&mut client, 1);
        assert_eq!(respuestas[0].id, c);
        let Ok(StoreReply::Created(meta)) = &respuestas[0].result else { panic!("Created") };

        let s = medir(
            &mut client,
            StoreRequest::Save {
                id: meta.id,
                document: Box::new(EditorDocument::default()),
                view: None,
                expected: None,
                thumb: ThumbPolicy::regenerate(),
            },
        );
        let l = medir(&mut client, StoreRequest::List);
        let o = medir(&mut client, StoreRequest::Open { id: meta.id });
        let resp = esperar(&mut client, 3);
        assert_eq!(resp.iter().map(|e| e.id).collect::<Vec<_>>(), vec![s, l, o], "FIFO");
        assert!(matches!(resp[0].result, Ok(StoreReply::Saved(_))));
        let Ok(StoreReply::Listed(lista)) = &resp[1].result else { panic!("Listed") };
        assert_eq!(lista.len(), 1);
        assert!(matches!(resp[2].result, Ok(StoreReply::Opened(_))));
        assert!(dir.path().join(meta.id.as_dir_name()).join("project.origami").is_file());

        assert!(peor < Duration::from_millis(16), "submit tardó {peor:?}: bloquea un frame");
        assert!(client.shutdown(), "el hilo cierra limpio");
    }

    /// Los metas reconstruidos se persisten DESPUÉS de responder la lista.
    #[test]
    fn el_hilo_persiste_los_metas_reconstruidos_tras_responder_la_lista() {
        let dir = tempfile::tempdir().unwrap();
        let mut client = StoreClientRes::threaded(dir.path().to_path_buf()).unwrap();
        let meta = creado(&mut client);
        let meta_json = dir.path().join(meta.id.as_dir_name()).join("meta.json");
        std::fs::remove_file(&meta_json).unwrap();

        let l = client.submit(StoreRequest::List);
        let resp = esperar(&mut client, 2);
        assert_eq!(resp[0].id, l);
        assert_eq!(resp[1].id, ReqId::BACKGROUND);
        assert_eq!(resp[1].result, Ok(StoreReply::MetaPersisted { written: 1 }));
        assert!(meta_json.is_file());
    }

    /// El bloqueo es el REAL del sistema: otra instancia sobre la misma carpeta
    /// recibe `Locked`.
    #[test]
    fn dos_instancias_sobre_la_misma_carpeta_se_excluyen_con_el_bloqueo_del_so() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = StoreClientRes::threaded(dir.path().to_path_buf()).unwrap();
        let mut b = StoreClientRes::threaded(dir.path().to_path_buf()).unwrap();
        let meta = creado(&mut a);

        a.submit(StoreRequest::Acquire { id: meta.id });
        assert_eq!(esperar(&mut a, 1)[0].result, Ok(StoreReply::Acquired));
        b.submit(StoreRequest::Acquire { id: meta.id });
        let r = esperar(&mut b, 1);
        assert!(matches!(r[0].result, Err(StoreError::Locked { .. })), "{:?}", r[0].result);
    }

    /// T14.0a: una instancia que ARRANCA no puede romper los guardados de otra
    /// que ya trabaja. Causa raíz medida: `init` barría TODO `*.tmp`, también el
    /// de una escritura en vuelo de la otra instancia (su `rename` daba
    /// `NotFound`). Aquí hay una carrera de verdad: `a` crea proyectos mientras
    /// `b` arranca una y otra vez sobre la misma carpeta. Lento: `--ignored`.
    #[test]
    #[ignore = "reproductor de carrera: cientos de arranques concurrentes"]
    fn arrancar_otra_instancia_no_rompe_los_guardados_en_vuelo() {
        for ronda in 0..150 {
            let dir = tempfile::tempdir().unwrap();
            let mut a = StoreClientRes::threaded(dir.path().to_path_buf()).unwrap();
            for _ in 0..8 {
                a.submit(StoreRequest::Create { name: None });
            }
            let mut b = StoreClientRes::threaded(dir.path().to_path_buf()).unwrap();
            let respuestas = esperar(&mut a, 8);
            for r in &respuestas {
                assert!(
                    matches!(r.result, Ok(StoreReply::Created(_))),
                    "ronda {ronda}: {:?}",
                    r.result
                );
            }
            b.shutdown();
        }
    }

    /// Cierre limpio: tras `shutdown` el hilo terminó y soltó el bloqueo; pedir
    /// después no hace `panic`.
    #[test]
    fn el_cierre_termina_el_hilo_y_suelta_los_bloqueos() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = StoreClientRes::threaded(dir.path().to_path_buf()).unwrap();
        let meta = creado(&mut a);
        a.submit(StoreRequest::Acquire { id: meta.id });
        esperar(&mut a, 1);
        assert!(a.shutdown());
        assert!(a.shutdown(), "idempotente");
        a.submit(StoreRequest::List); // sin hilo: se pierde, sin panic
        assert!(a.drain().is_empty());

        let mut b = StoreClientRes::threaded(dir.path().to_path_buf()).unwrap();
        b.submit(StoreRequest::Acquire { id: meta.id });
        assert_eq!(esperar(&mut b, 1)[0].result, Ok(StoreReply::Acquired), "el bloqueo se soltó");
    }
}
