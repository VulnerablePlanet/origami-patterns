//! `StoreClientRes`: la cara del almacén para la ECS.
//!
//! Es un recurso NO-`Send` (`NonSend`): el backend en memoria usa `Rc`/`RefCell`
//! y los futuros del navegador no son `Send`. Los systems que lo usan corren en
//! el hilo principal, que es donde ya corre todo el pintado de egui.

use super::env::{SystemClock, UuidIds};
use super::service::{follow_up, StoreService};
use super::{ReqId, StoreEnvelope, StoreRequest};
use bevy::prelude::*;
use project_store::block_on::block_on;
use project_store::{DirStore, MemLocks, MemVfs, StoreError};
use std::collections::VecDeque;

/// Una respuesta del almacén, ya como mensaje de Bevy.
#[derive(Message, Debug, Clone, PartialEq)]
pub struct StoreReplyMsg(pub StoreEnvelope);

type InlineService = StoreService<MemVfs, SystemClock, UuidIds, MemLocks>;

/// Backend en el mismo hilo sobre `MemVfs`: cada petición se resuelve al
/// instante y su respuesta espera en cola a que `poll_store_replies` la recoja.
struct InlineBackend {
    service: InlineService,
    replies: VecDeque<StoreEnvelope>,
}

enum Backend {
    Inline(Box<InlineBackend>),
    /// Hilo trabajador con el almacén en disco (solo escritorio).
    #[cfg(not(target_arch = "wasm32"))]
    Thread(super::native::ThreadBackend),
    /// OPFS del navegador (o memoria si no hay), con una cola FIFO (solo wasm32).
    #[cfg(target_arch = "wasm32")]
    Web(super::web::WebBackend),
}

pub struct StoreClientRes {
    backend: Backend,
    next_id: u64,
}

impl StoreClientRes {
    /// Almacén en memoria (tests y modo sin disco).
    pub fn inline() -> Self {
        let store = DirStore::new(MemVfs::new(), SystemClock, UuidIds);
        let service = StoreService::new(store, MemLocks::new("inline"));
        let _ = block_on(service.store.init());
        StoreClientRes {
            backend: Backend::Inline(Box::new(InlineBackend { service, replies: VecDeque::new() })),
            next_id: 1,
        }
    }

    /// Almacén en DISCO sobre la carpeta `root`, atendido por un hilo trabajador.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn threaded(root: std::path::PathBuf) -> std::io::Result<Self> {
        Ok(StoreClientRes {
            backend: Backend::Thread(super::native::ThreadBackend::spawn(root)?),
            next_id: 1,
        })
    }

    /// Almacén del NAVEGADOR: OPFS con cola FIFO, o memoria si el navegador no deja
    /// (el estado se consulta con [`StoreClientRes::web_status`]).
    #[cfg(target_arch = "wasm32")]
    pub fn web() -> Self {
        let backend = super::web::WebBackend::start();
        // Manejadores del DOM (avisos entre pestañas, guardado al ocultarse).
        super::web_events::install(backend.clone());
        StoreClientRes { backend: Backend::Web(backend), next_id: 1 }
    }

    /// El estado del almacenamiento del navegador; `None` si el backend no es el web.
    pub fn web_status(&self) -> Option<super::web_logic::WebStorageStatus> {
        #[cfg(target_arch = "wasm32")]
        if let Backend::Web(w) = &self.backend {
            return Some(w.status());
        }
        None
    }

    /// Encola una petición y devuelve su id.
    /// Reserva un id para una petición que enviará OTRO (el manejador del DOM de la
    /// web, que no puede tocar este recurso): el id no se reutiliza.
    pub fn reserve_id(&mut self) -> ReqId {
        let id = ReqId(self.next_id);
        self.next_id += 1;
        id
    }

    pub fn submit(&mut self, request: StoreRequest) -> ReqId {
        let id = ReqId(self.next_id);
        self.next_id += 1;
        match &mut self.backend {
            Backend::Inline(b) => b.run(id, request),
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Thread(t) => t.submit(id, request),
            #[cfg(target_arch = "wasm32")]
            Backend::Web(w) => w.submit(id, request),
        }
        id
    }

    /// Todas las respuestas llegadas desde la última vez, en orden de llegada.
    pub fn drain(&mut self) -> Vec<StoreEnvelope> {
        match &mut self.backend {
            Backend::Inline(b) => b.replies.drain(..).collect(),
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Thread(t) => t.drain(),
            #[cfg(target_arch = "wasm32")]
            Backend::Web(w) => w.drain(),
        }
    }

    /// Cierre limpio del backend (el hilo de disco termina y suelta sus
    /// bloqueos). Idempotente; el backend en memoria no tiene nada que cerrar.
    pub fn shutdown(&mut self) -> bool {
        match &mut self.backend {
            Backend::Inline(_) => true,
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Thread(t) => t.shutdown(),
            #[cfg(target_arch = "wasm32")]
            Backend::Web(_) => true,
        }
    }

    /// Jubila el almacén sin bloquear al que llama (ver `ThreadBackend::retire`): lo que
    /// ya estaba en cola se termina en otro hilo. Para cambiar de carpeta.
    pub fn retire(self) {
        match self.backend {
            Backend::Inline(_) => {}
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Thread(t) => t.retire(),
            #[cfg(target_arch = "wasm32")]
            Backend::Web(_) => {}
        }
    }

    /// Los bloqueos del backend en memoria: un test toma una `peer` para simular a
    /// OTRA ventana con el proyecto abierto.
    #[doc(hidden)]
    pub fn inline_locks(&self) -> Option<&MemLocks> {
        match &self.backend {
            Backend::Inline(b) => Some(&b.service.locks),
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Thread(_) => None,
            #[cfg(target_arch = "wasm32")]
            Backend::Web(_) => None,
        }
    }

    /// El almacén en memoria, para preparar o inspeccionar escenarios en tests.
    #[doc(hidden)]
    pub fn inline_store(&self) -> Option<&DirStore<MemVfs, SystemClock, UuidIds>> {
        match &self.backend {
            Backend::Inline(b) => Some(&b.service.store),
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Thread(_) => None,
            #[cfg(target_arch = "wasm32")]
            Backend::Web(_) => None,
        }
    }
}

impl InlineBackend {
    fn pending() -> StoreError {
        StoreError::Io("el almacén en memoria quedó pendiente".into())
    }

    fn run(&mut self, id: ReqId, request: StoreRequest) {
        // El «reloj del disco» de MemVfs sigue al del sistema.
        let now = project_store::Clock::now(self.service.store.clock()).0;
        self.service.store.vfs().set_now(now);
        let result =
            block_on(self.service.handle(request)).unwrap_or_else(|_| Err(Self::pending()));
        let extra = follow_up(&result);
        self.replies.push_back(StoreEnvelope { id, result });
        if let Some(extra) = extra {
            let result =
                block_on(self.service.handle(extra)).unwrap_or_else(|_| Err(Self::pending()));
            self.replies.push_back(StoreEnvelope { id: ReqId::BACKGROUND, result });
        }
    }
}

/// Recoge las respuestas del almacén y las publica como [`StoreReplyMsg`].
/// Corre SIEMPRE (también en la pantalla de proyectos): sin respuestas no hace nada.
pub fn poll_store_replies(
    client: Option<NonSendMut<StoreClientRes>>,
    mut out: MessageWriter<StoreReplyMsg>,
) {
    let Some(mut client) = client else { return };
    for envelope in client.drain() {
        out.write(StoreReplyMsg(envelope));
    }
}

#[cfg(test)]
mod tests {
    use super::super::StoreReply;
    use super::*;
    use project_store::{Health, RandomIdsForTests, VPath};
    use project_store::{IdSource, Vfs};

    #[derive(Resource, Default)]
    struct Collected(Vec<StoreEnvelope>);

    fn collect(mut reader: MessageReader<StoreReplyMsg>, mut got: ResMut<Collected>) {
        got.0.extend(reader.read().map(|m| m.0.clone()));
    }

    fn app_with(client: StoreClientRes) -> App {
        let mut app = App::new();
        app.add_message::<StoreReplyMsg>()
            .init_resource::<Collected>()
            .insert_non_send_resource(client)
            .add_systems(Update, (poll_store_replies, collect).chain());
        app
    }

    fn client_mut(app: &mut App) -> Mut<'_, StoreClientRes> {
        app.world_mut().non_send_resource_mut::<StoreClientRes>()
    }

    fn got(app: &App) -> &Vec<StoreEnvelope> {
        &app.world().resource::<Collected>().0
    }

    #[test]
    fn submit_y_update_dejan_la_respuesta_enrutada_con_su_id() {
        let mut app = app_with(StoreClientRes::inline());
        let id = client_mut(&mut app).submit(StoreRequest::Create { name: Some("Grulla".into()) });
        assert_eq!(got(&app).len(), 0, "nada llega hasta que corre el sistema");
        app.update();
        let respuestas = got(&app);
        assert_eq!(respuestas.len(), 1);
        assert_eq!(respuestas[0].id, id);
        let Ok(StoreReply::Created(meta)) = &respuestas[0].result else {
            panic!("se esperaba Created, llegó {:?}", respuestas[0].result)
        };
        assert_eq!(meta.name.as_str(), "Grulla");
    }

    #[test]
    fn un_id_reservado_no_se_reutiliza_ni_es_el_de_segundo_plano() {
        let mut c = StoreClientRes::inline();
        let a = c.reserve_id();
        let b = c.reserve_id();
        let enviado = c.submit(StoreRequest::List);
        assert!(a != ReqId::BACKGROUND && a < b && b < enviado);
    }

    #[test]
    fn las_respuestas_llegan_en_orden_fifo_con_ids_crecientes() {
        let mut app = app_with(StoreClientRes::inline());
        let (a, b, c) = {
            let mut c = client_mut(&mut app);
            (
                c.submit(StoreRequest::Create { name: None }),
                c.submit(StoreRequest::Create { name: None }),
                c.submit(StoreRequest::List),
            )
        };
        assert!(a < b && b < c && a != ReqId::BACKGROUND);
        app.update();
        let ids: Vec<ReqId> = got(&app).iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![a, b, c]);
        let Ok(StoreReply::Listed(lista)) = &got(&app)[2].result else { panic!("no es Listed") };
        assert_eq!(lista.len(), 2, "la lista ve lo creado antes");
    }

    #[test]
    fn un_error_del_almacen_llega_como_error_tipado() {
        let mut app = app_with(StoreClientRes::inline());
        let fantasma = RandomIdsForTests::new(1).new_id();
        let id = client_mut(&mut app).submit(StoreRequest::Open { id: fantasma });
        app.update();
        assert_eq!(got(&app)[0].id, id);
        assert_eq!(got(&app)[0].result, Err(StoreError::NotFound));
    }

    #[test]
    fn sin_peticiones_el_sistema_no_publica_nada() {
        let mut app = app_with(StoreClientRes::inline());
        app.update();
        app.update();
        assert!(got(&app).is_empty());
    }

    #[test]
    fn tras_un_list_con_pendientes_el_backend_persiste_los_metas_despues() {
        let mut app = app_with(StoreClientRes::inline());
        let creado = {
            let mut c = client_mut(&mut app);
            c.submit(StoreRequest::Create { name: Some("Grulla".into()) });
            c.drain()
        };
        let Ok(StoreReply::Created(meta)) = &creado[0].result else { panic!("Create") };
        let meta_json =
            VPath::root().join(&meta.id.as_dir_name()).unwrap().join("meta.json").unwrap();
        {
            let c = client_mut(&mut app);
            let vfs = c.inline_store().unwrap().vfs();
            block_on(vfs.remove_file(&meta_json)).unwrap().unwrap();
        }
        let id = client_mut(&mut app).submit(StoreRequest::List);
        app.update();

        let respuestas = got(&app);
        assert_eq!(respuestas.len(), 2, "la lista y, DESPUÉS, la persistencia");
        assert_eq!(respuestas[0].id, id);
        let Ok(StoreReply::Listed(lista)) = &respuestas[0].result else { panic!("Listed") };
        assert!(lista[0].cache_stale && lista[0].health == Health::Ok);
        assert_eq!(respuestas[1].id, ReqId::BACKGROUND);
        assert_eq!(respuestas[1].result, Ok(StoreReply::MetaPersisted { written: 1 }));

        // Y la lista siguiente ya no tiene nada pendiente (ni encola trabajo).
        let id2 = client_mut(&mut app).submit(StoreRequest::List);
        app.update();
        let nuevas = &got(&app)[2..];
        assert_eq!(nuevas.len(), 1);
        assert_eq!(nuevas[0].id, id2);
        let Ok(StoreReply::Listed(lista)) = &nuevas[0].result else { panic!("Listed") };
        assert!(!lista[0].cache_stale);
    }
}
