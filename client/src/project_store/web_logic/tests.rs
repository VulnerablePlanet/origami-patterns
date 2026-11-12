//! Pruebas de la lógica del backend del navegador (se ejecutan en nativo).

use super::*;
use crate::project_store::env::{SystemClock, UuidIds};
use crate::project_store::service::StoreService;
use project_store::block_on::block_on;
use project_store::{DirStore, MemLocks, MemVfs, ThumbPolicy, VPath, Vfs};
use std::cell::Cell;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

// --- errores ---------------------------------------------------------------

#[test]
fn cada_domexception_se_traduce_a_su_error() {
    assert_eq!(map_dom_error("NotFoundError", "x"), VfsError::NotFound);
    assert_eq!(map_dom_error("QuotaExceededError", "x"), VfsError::QuotaExceeded);
    assert_eq!(map_dom_error("NotAllowedError", "x"), VfsError::PermissionDenied);
    assert_eq!(map_dom_error("SecurityError", "x"), VfsError::PermissionDenied);
}

#[test]
fn una_cuota_con_otro_nombre_sigue_siendo_cuota() {
    assert_eq!(
        map_dom_error("UnknownError", "The quota has been exceeded"),
        VfsError::QuotaExceeded
    );
    assert_eq!(map_dom_error("DataError", "QUOTA"), VfsError::QuotaExceeded);
}

#[test]
fn lo_desconocido_conserva_nombre_y_mensaje_en_io() {
    assert_eq!(
        map_dom_error("DataCloneError", "no se pudo copiar"),
        VfsError::Io("DataCloneError: no se pudo copiar".to_string())
    );
    // Un NotFound NO se confunde con otra cosa por el texto del mensaje.
    assert_eq!(map_dom_error("NotFoundError", "quota"), VfsError::NotFound);
}

/// S3: Firefox rechaza un `createWritable` concurrente con `NoModificationAllowedError`
/// (y otros con `InvalidStateError`): es otra pestaña escribiendo el mismo archivo,
/// pasa solo; no es un fallo de E/S.
#[test]
fn un_archivo_ocupado_por_otra_pestana_es_reintentable() {
    assert_eq!(map_dom_error("NoModificationAllowedError", "x"), VfsError::Busy);
    assert_eq!(map_dom_error("InvalidStateError", "archivo en uso"), VfsError::Busy);
}

// --- qué almacén ----------------------------------------------------------

#[test]
fn con_las_dos_capacidades_se_usa_opfs() {
    let caps = Capabilities { has_directory: true, has_create_writable: true };
    assert_eq!(choose_backend(&caps), BackendChoice::Opfs);
}

#[test]
fn sin_getdirectory_o_sin_createwritable_es_modo_memoria_con_causa() {
    for caps in [
        Capabilities { has_directory: false, has_create_writable: true },
        Capabilities { has_directory: false, has_create_writable: false },
        Capabilities { has_directory: true, has_create_writable: false },
    ] {
        let BackendChoice::Memory { reason } = choose_backend(&caps) else {
            panic!("{caps:?} debía caer a memoria")
        };
        assert!(!reason.is_empty());
    }
    let BackendChoice::Memory { reason } =
        choose_backend(&Capabilities { has_directory: true, has_create_writable: false })
    else {
        unreachable!()
    };
    assert!(reason.contains("createWritable"), "la causa nombra lo que falta: {reason}");
}

#[test]
fn si_abrir_opfs_falla_es_modo_memoria_con_la_causa_del_fallo() {
    let BackendChoice::Memory { reason } = memory_after_open_failure(&VfsError::PermissionDenied)
    else {
        panic!("debía ser memoria")
    };
    assert!(reason.contains("permiso denegado"), "{reason}");
}

// --- avisos -----------------------------------------------------------------

fn status(mode: StorageMode, alarm: bool) -> WebStorageStatus {
    WebStorageStatus {
        mode,
        durability: None,
        quota_alarm: alarm,
        persist_pending: false,
        persist_started_ms: None,
    }
}

#[test]
fn el_modo_memoria_da_el_aviso_rojo_con_el_texto_exacto() {
    let b = banner_for(&status(StorageMode::Memory { reason: "causa".into() }, false)).unwrap();
    assert_eq!(b.level, BannerLevel::Error);
    assert_eq!(b.text, "Tu navegador no permite guardar proyectos: exporta tu trabajo");
    assert_eq!(b.detail.as_deref(), Some("causa"));
}

#[test]
fn el_modo_memoria_manda_sobre_la_cuota() {
    let b = banner_for(&status(StorageMode::Memory { reason: "x".into() }, true)).unwrap();
    assert_eq!(b.level, BannerLevel::Error);
}

#[test]
fn la_cuota_alta_avisa_en_amarillo_y_sin_causa_tecnica() {
    let b = banner_for(&status(StorageMode::Opfs, true)).unwrap();
    assert_eq!(b.level, BannerLevel::Warning);
    assert!(b.detail.is_none());
}

#[test]
fn con_opfs_sano_o_comprobando_no_hay_aviso() {
    assert!(banner_for(&status(StorageMode::Opfs, false)).is_none());
    assert!(banner_for(&WebStorageStatus::default()).is_none());
    assert_eq!(WebStorageStatus::default().mode, StorageMode::Probing);
}

#[test]
fn la_lectura_de_cuota_enciende_y_apaga_el_aviso() {
    let mut s = status(StorageMode::Opfs, false);
    apply_estimate(&mut s, Some(85.0), Some(100.0));
    assert!(s.quota_alarm);
    apply_estimate(&mut s, Some(10.0), Some(100.0));
    assert!(!s.quota_alarm, "al liberar espacio el aviso se retira");
}

// --- persist() y estimate() ---------------------------------------------------

fn doc_save() -> StoreRequest {
    let id = project_store::RandomIdsForTests::new(1);
    let id = project_store::IdSource::new_id(&id);
    StoreRequest::Save {
        id,
        document: Box::default(),
        view: None,
        expected: None,
        thumb: ThumbPolicy::Skip,
    }
}

#[test]
fn crear_importar_y_guardar_con_exito_son_momentos_de_pedir_persist() {
    let ok: Result<StoreReply, StoreError> = Ok(StoreReply::Purged);
    assert_eq!(
        persist_trigger(&StoreRequest::Create { name: None }, &ok),
        Some(PersistTrigger::FirstProject)
    );
    assert_eq!(
        persist_trigger(&StoreRequest::Import { bytes: vec![], suggested: "x".into() }, &ok),
        Some(PersistTrigger::FirstProject)
    );
    assert_eq!(persist_trigger(&doc_save(), &ok), Some(PersistTrigger::FirstSave));
}

#[test]
fn listar_o_abrir_o_un_fallo_no_piden_persist() {
    let ok: Result<StoreReply, StoreError> = Ok(StoreReply::Purged);
    assert_eq!(persist_trigger(&StoreRequest::List, &ok), None);
    assert_eq!(persist_trigger(&StoreRequest::Prefs, &ok), None);
    let err: Result<StoreReply, StoreError> = Err(StoreError::QuotaExceeded);
    assert_eq!(persist_trigger(&doc_save(), &err), None, "nada que proteger si no se guardó");
}

#[test]
fn la_consulta_de_cuota_se_limita_pero_la_primera_siempre_toca() {
    let mut t = Throttle::new(60_000);
    assert!(t.due(1_000));
    assert!(!t.due(1_001));
    assert!(!t.due(60_999));
    assert!(t.due(61_000));
    assert!(!t.due(61_001));
}

#[test]
fn un_reloj_atrasado_o_un_reset_hacen_que_toque() {
    let mut t = Throttle::new(60_000);
    assert!(t.due(100_000));
    assert!(t.due(5_000), "el reloj retrocedió");
    assert!(!t.due(5_001));
    t.reset();
    assert!(t.due(5_002));
}

// --- la cola ------------------------------------------------------------------

/// Un futuro que espera a que el test abra su puerta (simula un OPFS lento).
struct Gate(Rc<Cell<bool>>);
impl Future for Gate {
    type Output = ();
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if self.0.get() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

/// El «ejecutor manual»: cada `poll` avanza todo lo que pueda sin esperar.
type Task = Pin<Box<dyn Future<Output = ()>>>;
fn poll(task: &mut Task) -> Poll<()> {
    task.as_mut().poll(&mut Context::from_waker(Waker::noop()))
}

type Svc = StoreService<MemVfs, SystemClock, UuidIds, MemLocks>;
fn service() -> Rc<Svc> {
    let store = DirStore::new(MemVfs::new(), SystemClock, UuidIds);
    let svc = StoreService::new(store, MemLocks::new("web"));
    block_on(svc.store.init()).unwrap().unwrap();
    Rc::new(svc)
}

fn parts() -> (Rc<RefCell<WebQueue>>, Replies) {
    (Rc::new(RefCell::new(WebQueue::new())), Rc::default())
}

fn ids(replies: &Replies) -> Vec<ReqId> {
    replies.borrow().iter().map(|e| e.id).collect()
}

#[test]
fn nada_se_atiende_hasta_que_el_almacen_esta_listo() {
    let (q, _) = parts();
    assert!(!q.borrow_mut().enqueue(ReqId(1), StoreRequest::List), "no listo: no hay conductor");
    assert!(!q.borrow_mut().enqueue(ReqId(2), StoreRequest::List));
    assert_eq!(q.borrow().len(), 2, "esperan sin perderse");
    assert!(q.borrow_mut().set_ready(), "al estar listo hay que lanzar UN conductor");
    assert!(!q.borrow_mut().set_ready(), "y no dos");
}

#[test]
fn sin_trabajo_al_estar_listo_no_se_lanza_conductor() {
    let (q, _) = parts();
    assert!(!q.borrow_mut().set_ready());
    assert!(q.borrow_mut().enqueue(ReqId(1), StoreRequest::List), "ahora sí");
}

#[test]
fn las_respuestas_salen_en_orden_fifo() {
    let (q, replies) = parts();
    q.borrow_mut().set_ready();
    for n in 1..=4 {
        q.borrow_mut().enqueue(ReqId(n), StoreRequest::Prefs);
    }
    let svc = service();
    block_on(drive(q.clone(), replies.clone(), |r| svc.handle(r))).unwrap();
    assert_eq!(ids(&replies), vec![ReqId(1), ReqId(2), ReqId(3), ReqId(4)]);
    assert!(q.borrow().is_empty());
}

#[test]
fn solo_hay_una_peticion_en_vuelo_y_la_siguiente_espera_a_la_anterior() {
    let (q, replies) = parts();
    q.borrow_mut().set_ready();
    let started = Rc::new(RefCell::new(Vec::<u64>::new()));
    let gates: Vec<Rc<Cell<bool>>> = (0..4).map(|_| Rc::new(Cell::new(false))).collect();
    let n = Rc::new(Cell::new(0usize));

    let handle = {
        let (started, gates, n) = (started.clone(), gates.clone(), n.clone());
        move |_req: StoreRequest| {
            let i = n.get();
            n.set(i + 1);
            let started = started.clone();
            let gate = gates[i].clone();
            async move {
                started.borrow_mut().push(i as u64);
                Gate(gate).await;
                Ok(StoreReply::Released)
            }
        }
    };
    for id in 1..=3 {
        q.borrow_mut().enqueue(ReqId(id), StoreRequest::Prefs);
    }
    let mut task: Task = Box::pin(drive(q.clone(), replies.clone(), handle));

    assert!(poll(&mut task).is_pending());
    assert_eq!(*started.borrow(), vec![0], "arrancó SOLO la primera");
    assert!(poll(&mut task).is_pending());
    assert_eq!(*started.borrow(), vec![0], "sigue esperando a la primera");
    assert!(replies.borrow().is_empty());

    gates[0].set(true);
    assert!(poll(&mut task).is_pending());
    assert_eq!(*started.borrow(), vec![0, 1], "al terminar la primera arranca la segunda");
    assert_eq!(ids(&replies), vec![ReqId(1)]);

    // Una petición nueva mientras hay conductor no lanza otro: se pone a la cola.
    assert!(!q.borrow_mut().enqueue(ReqId(4), StoreRequest::Prefs));

    gates[1].set(true);
    gates[2].set(true);
    gates[3].set(true);
    assert!(poll(&mut task).is_ready(), "vaciada la cola el conductor termina");
    assert_eq!(*started.borrow(), vec![0, 1, 2, 3]);
    assert_eq!(ids(&replies), vec![ReqId(1), ReqId(2), ReqId(3), ReqId(4)]);
}

#[test]
fn un_list_con_pendientes_persiste_los_metas_justo_despues_y_antes_de_lo_siguiente() {
    let svc = service();
    let (q, replies) = parts();
    q.borrow_mut().set_ready();

    // Prepara un proyecto sin `meta.json`.
    let creado = block_on(svc.handle(StoreRequest::Create { name: Some("Grulla".into()) }))
        .unwrap()
        .unwrap();
    let StoreReply::Created(meta) = creado else { panic!("Created") };
    let meta_json = VPath::root().join(&meta.id.as_dir_name()).unwrap().join("meta.json").unwrap();
    block_on(svc.store.vfs().remove_file(&meta_json)).unwrap().unwrap();

    q.borrow_mut().enqueue(ReqId(10), StoreRequest::List);
    q.borrow_mut().enqueue(ReqId(11), StoreRequest::Prefs);
    block_on(drive(q, replies.clone(), |r| svc.handle(r))).unwrap();

    assert_eq!(ids(&replies), vec![ReqId(10), ReqId::BACKGROUND, ReqId(11)]);
    assert_eq!(
        replies.borrow()[1].result,
        Ok(StoreReply::MetaPersisted { written: 1 }),
        "la persistencia va entre el List y la siguiente petición"
    );
}

#[test]
fn el_conductor_se_da_de_baja_al_vaciar_y_la_siguiente_peticion_lo_relanza() {
    let svc = service();
    let (q, replies) = parts();
    assert!(!q.borrow_mut().set_ready());
    assert!(q.borrow_mut().enqueue(ReqId(1), StoreRequest::Prefs));
    block_on(drive(q.clone(), replies.clone(), |r| svc.handle(r))).unwrap();
    assert!(q.borrow_mut().enqueue(ReqId(2), StoreRequest::Prefs), "conductor nuevo");
    block_on(drive(q, replies.clone(), |r| svc.handle(r))).unwrap();
    assert_eq!(ids(&replies), vec![ReqId(1), ReqId(2)]);
}

// --- importar varios archivos --------------------------------------------------

#[test]
fn el_lote_se_entrega_al_llegar_el_ultimo_en_el_orden_de_seleccion() {
    let mut c = BatchCollector::new(3);
    assert_eq!(c.put(2, "c"), None);
    assert_eq!(c.put(0, "a"), None);
    assert_eq!(c.put(1, "b"), Some(vec!["a", "b", "c"]));
}

#[test]
fn un_indice_repetido_o_fuera_de_rango_no_adelanta_ni_rompe_el_lote() {
    let mut c = BatchCollector::new(2);
    assert_eq!(c.put(0, "a"), None);
    assert_eq!(c.put(0, "otra"), None, "repetido: se ignora");
    assert_eq!(c.put(7, "z"), None, "fuera de rango: se ignora");
    assert_eq!(c.put(1, "b"), Some(vec!["a", "b"]));
}

#[test]
fn un_lote_de_uno_se_entrega_de_inmediato() {
    let mut c = BatchCollector::new(1);
    assert_eq!(c.put(0, 5), Some(vec![5]));
}

// --- Web Locks ---------------------------------------------------------------

fn pid(seed: u64) -> project_store::ProjectId {
    use project_store::IdSource;
    project_store::RandomIdsForTests::new(seed).new_id()
}

#[test]
fn el_nombre_del_bloqueo_lleva_el_prefijo_y_vuelve_al_id() {
    let id = pid(1);
    let name = lock_name(id);
    assert!(name.starts_with(LOCK_PREFIX));
    assert!(name.ends_with(&id.as_dir_name()));
    assert_eq!(project_of_lock(&name), Some(id));
}

#[test]
fn un_bloqueo_ajeno_o_mal_formado_no_es_un_proyecto() {
    assert_eq!(project_of_lock("otra-app/lo-que-sea"), None);
    assert_eq!(project_of_lock(LOCK_PREFIX), None);
    assert_eq!(project_of_lock(&format!("{LOCK_PREFIX}../x")), None);
    assert_eq!(project_of_lock(&format!("{LOCK_PREFIX}{}", "A".repeat(36))), None);
}

#[test]
fn el_prefijo_y_el_ttl_son_protocolo_y_se_fijan_con_su_valor_literal() {
    // Otras pestañas (y versiones) toman los bloqueos con ESTE nombre: cambiarlo
    // rompe la exclusión mutua sin que ningún test derivado de la constante lo vea.
    assert_eq!(LOCK_PREFIX, "origami-projects/");
    assert!(lock_name(pid(1)).starts_with("origami-projects/"));
    assert_eq!(HELD_TTL_MS, 500);
}

#[test]
fn un_uuid_sin_prefijo_o_con_el_prefijo_repetido_no_es_nuestro() {
    let id = pid(1);
    assert_eq!(project_of_lock(&id.as_dir_name()), None, "sin prefijo");
    let doble = format!("{LOCK_PREFIX}{LOCK_PREFIX}{}", id.as_dir_name());
    assert_eq!(project_of_lock(&doble), None, "prefijo repetido");
}

#[test]
fn basta_con_que_uno_de_los_bloqueos_sea_el_del_proyecto() {
    let (a, b) = (pid(1), pid(2));
    let held = vec!["otra-app/x".to_string(), lock_name(b), lock_name(a)];
    assert!(locked_elsewhere(&held, &HashSet::new(), a));
    assert!(locked_elsewhere(&held, &HashSet::new(), b));
}

#[test]
fn ocupado_en_otra_pestana_solo_si_lo_tiene_otro() {
    let (a, b) = (pid(1), pid(2));
    let held = vec![lock_name(a)];
    let none = HashSet::new();
    let mine_a: HashSet<_> = [a].into_iter().collect();
    assert!(locked_elsewhere(&held, &none, a), "lo tiene otra pestaña");
    assert!(!locked_elsewhere(&held, &mine_a, a), "lo tengo yo: no es de otra");
    assert!(!locked_elsewhere(&held, &none, b), "nadie tiene b");
}

#[test]
fn los_bloqueos_ajenos_a_la_aplicacion_se_ignoran() {
    let a = pid(1);
    let held = vec!["otra-app/x".to_string(), "otro".to_string()];
    assert!(!locked_elsewhere(&held, &HashSet::new(), a));
}

#[test]
fn la_consulta_de_bloqueos_vale_un_instante_y_se_puede_invalidar() {
    let mut snap = HeldSnapshot::default();
    assert!(snap.fresh(0).is_none(), "sin consulta no hay nada");
    snap.store(1_000, vec!["x".into()]);
    assert_eq!(snap.fresh(1_000), Some(&["x".to_string()][..]));
    assert!(snap.fresh(1_000 + HELD_TTL_MS - 1).is_some());
    assert!(snap.fresh(1_000 + HELD_TTL_MS).is_none(), "caduca justo en el TTL");
    snap.store(2_000, vec![]);
    snap.invalidate();
    assert!(snap.fresh(2_000).is_none());
}

#[test]
fn un_reloj_que_retrocede_invalida_la_consulta() {
    let mut snap = HeldSnapshot::default();
    snap.store(5_000, vec![]);
    assert!(snap.fresh(4_000).is_none());
}

// --- avisos entre pestañas -----------------------------------------------------

#[test]
fn lo_que_cambia_la_lista_de_otra_pestana_avisa() {
    let id = pid(3);
    let doc = Box::new(editor_core::document::EditorDocument::default());
    for r in [
        StoreRequest::Create { name: None },
        StoreRequest::Save {
            id,
            document: doc,
            view: None,
            expected: None,
            thumb: ThumbPolicy::Skip,
        },
        StoreRequest::Rename { id, name: "x".into() },
        StoreRequest::Trash { id },
        StoreRequest::Restore { id },
        StoreRequest::Purge { id },
        StoreRequest::PurgeExpired,
        StoreRequest::Import { bytes: vec![], suggested: "x".into() },
        StoreRequest::MigrateLegacy { origin: "o".into(), bytes: vec![] },
        StoreRequest::Acquire { id },
        StoreRequest::Release { id },
    ] {
        assert!(is_catalog_change(&r), "{r:?} debe avisar");
    }
}

#[test]
fn lo_que_solo_lee_o_es_propio_no_avisa() {
    let id = pid(3);
    for r in [
        StoreRequest::List,
        StoreRequest::Open { id },
        StoreRequest::Thumbnail { id },
        StoreRequest::Prefs,
        StoreRequest::SetSort { sort: "n".into() },
        StoreRequest::Export { id },
        StoreRequest::Session,
        StoreRequest::SetSession { active: Some(id) },
        StoreRequest::ClearSession { id },
        StoreRequest::PersistMeta { metas: vec![] },
    ] {
        assert!(!is_catalog_change(&r), "{r:?} no debe avisar");
    }
}

// --- persist() que no resuelve (S6) ----------------------------------------

fn esperando_persist(desde: i64) -> WebStorageStatus {
    let mut s = WebStorageStatus::default();
    begin_persist_wait(&mut s, desde);
    s
}

#[test]
fn begin_y_end_marcan_la_espera_de_persist() {
    let mut s = esperando_persist(1_000);
    assert!(s.persist_pending);
    assert_eq!(s.persist_started_ms, Some(1_000));
    end_persist_wait(&mut s);
    assert!(!s.persist_pending);
    assert_eq!(s.persist_started_ms, None);
}

#[test]
fn la_espera_de_persist_caduca_justo_al_cumplirse_el_tope() {
    let mut s = esperando_persist(1_000);
    expire_persist_wait(&mut s, 1_000 + PERSIST_WAIT_TIMEOUT_MS - 1);
    assert!(s.persist_pending, "a un milisegundo del tope sigue esperando");
    expire_persist_wait(&mut s, 1_000 + PERSIST_WAIT_TIMEOUT_MS);
    assert!(!s.persist_pending, "cumplido el tope deja de estar pendiente");
    assert_eq!(s.persist_started_ms, None);
}

#[test]
fn el_tope_de_persist_es_de_treinta_segundos() {
    assert_eq!(PERSIST_WAIT_TIMEOUT_MS, 30_000);
}

#[test]
fn un_reloj_que_retrocede_no_caduca_la_espera() {
    let mut s = esperando_persist(50_000);
    expire_persist_wait(&mut s, 10_000);
    assert!(s.persist_pending);
}

#[test]
fn sin_espera_en_curso_caducar_no_toca_nada() {
    let mut s = WebStorageStatus::default();
    let antes = s.clone();
    expire_persist_wait(&mut s, 10_000_000);
    assert_eq!(s, antes);
}

#[test]
fn caducada_la_espera_el_aviso_unico_puede_salir() {
    use crate::web_durability::durability_view;
    use project_store::Durability;
    let mut s = WebStorageStatus {
        mode: StorageMode::Opfs,
        durability: Some(Durability::BestEffort),
        ..WebStorageStatus::default()
    };
    begin_persist_wait(&mut s, 0);
    assert!(!durability_view(&s, Some(false), 2).notice, "mientras espera, no");
    expire_persist_wait(&mut s, PERSIST_WAIT_TIMEOUT_MS);
    assert!(durability_view(&s, Some(false), 2).notice, "tras el tope, sí");
}
