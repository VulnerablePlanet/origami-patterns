//! Salir PARA ACTUALIZAR (change `actualizacion-automatica`, 4.1 y 4.2): es la misma despedida que
//! cerrar la aplicación —guardar, soltar el proyecto y, si algo falla, quedarse con el trabajo
//! delante— y solo al TERMINAR anuncia `ExitForUpdate`.

use super::*;
use crate::project_store::StoreReplyMsg;
use engine::planar::SegmentAssignment;
use project_store::block_on::block_on;
use project_store::{Fault, IdSource, Op, RandomIdsForTests};
use std::time::Duration;

fn editado() -> EditorDocument {
    let mut doc = EditorDocument::default();
    doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
    doc
}

fn sesion() -> ProjectSessionRes {
    ProjectSessionRes::begin(
        RandomIdsForTests::new(11).new_id(),
        true,
        Fingerprint::of(b"abierto"),
        EditorDocument::default(),
        None,
    )
}

// --- 4.1: salir para actualizar ES salir -----------------------------------------------------------

#[test]
fn salen_el_cierre_y_la_actualizacion_y_no_volver_ni_el_proyecto_nuevo() {
    for (then, sale) in [
        (AfterLeave::Exit, true),
        (AfterLeave::ExitForUpdate, true),
        (AfterLeave::ToProjects, false),
        (AfterLeave::NewProject, false),
    ] {
        let mut s = sesion();
        assert!(s.begin_leave(then));
        assert_eq!(s.leaving().unwrap().exits(), sale, "{then:?}");
    }
}

/// Los dos destinos que cierran la aplicación ofrecen EXACTAMENTE lo mismo en cada momento.
#[test]
fn la_despedida_para_actualizar_ofrece_lo_mismo_que_la_de_cerrar() {
    let doc = editado();
    let mut vistos = Vec::new();
    for then in [AfterLeave::Exit, AfterLeave::ExitForUpdate] {
        let mut s = sesion();
        s.begin_leave(then);
        let LeaveStep::Submit(_) = s.leave_step(0.016, &doc, None) else { panic!("Save") };
        s.attach(ReqId(5));
        assert_eq!(s.leave_step(EXIT_WAIT_SECS, &doc, None), LeaveStep::Wait);
        assert!(s.leaving().unwrap().failed().is_some(), "{then:?}: avisa a los 2 s");
        let antes = (s.leave_dialog().unwrap(), s.action_label(HeaderAction::AskDiscard));
        s.ask_discard();
        let confirmando = (s.leave_dialog().unwrap(), s.action_label(HeaderAction::ConfirmDiscard));
        vistos.push((antes, confirmando));
    }
    assert_eq!(vistos[0], vistos[1]);
    // Y lo que se ofrece es lo de SALIR, no lo de volver a la lista.
    assert!(vistos[1].0 .0.actions.contains(&HeaderAction::ExportMine));
    assert_eq!(vistos[1].0 .1, "Salir sin guardar");
}

#[test]
fn sin_nada_que_perder_el_tope_tambien_deja_salir_para_actualizar() {
    let mut s = sesion();
    let id = s.id().unwrap();
    let limpio = EditorDocument::default();
    s.begin_leave(AfterLeave::ExitForUpdate);
    let LeaveStep::Submit(_) = s.leave_step(0.016, &limpio, None) else { panic!("Save") };
    s.attach(ReqId(5));
    assert_eq!(
        s.leave_step(EXIT_WAIT_SECS, &limpio, None),
        LeaveStep::Finish { id, then: AfterLeave::ExitForUpdate }
    );
}

#[test]
fn actualizar_mientras_se_vuelve_a_la_lista_cambia_el_destino() {
    for previo in [AfterLeave::ToProjects, AfterLeave::NewProject] {
        let mut s = sesion();
        s.begin_leave(previo);
        s.begin_leave(AfterLeave::ExitForUpdate);
        assert_eq!(s.leaving().map(Leaving::then), Some(AfterLeave::ExitForUpdate), "{previo:?}");
    }
}

#[test]
fn cerrar_la_ventana_no_degrada_la_salida_para_actualizar() {
    let mut s = sesion();
    s.begin_leave(AfterLeave::ExitForUpdate);
    for despues in [AfterLeave::Exit, AfterLeave::ToProjects, AfterLeave::NewProject] {
        s.begin_leave(despues);
        assert_eq!(s.leaving().map(Leaving::then), Some(AfterLeave::ExitForUpdate), "{despues:?}");
    }
}

/// Al reves tampoco: si el usuario YA esta cerrando, una descarga que termina en ese momento no
/// convierte su cierre en una instalacion.
#[test]
fn un_cierre_normal_en_marcha_no_se_convierte_en_actualizacion() {
    let mut s = sesion();
    s.begin_leave(AfterLeave::Exit);
    s.begin_leave(AfterLeave::ExitForUpdate);
    assert_eq!(s.leaving().map(Leaving::then), Some(AfterLeave::Exit));
}

// --- 4.2: de extremo a extremo, sin ventana --------------------------------------------------------

/// Lo que se anuncio en toda la prueba: los mensajes de Bevy solo viven dos fotogramas.
#[derive(Resource, Default)]
struct Anunciado {
    salidas: usize,
    para_actualizar: usize,
}

fn anota(
    mut a: ResMut<Anunciado>,
    mut exit: MessageReader<AppExit>,
    mut update: MessageReader<ExitForUpdate>,
) {
    for e in exit.read() {
        assert_eq!(*e, AppExit::Success, "el codigo de salida es el de siempre");
        a.salidas += 1;
    }
    a.para_actualizar += update.read().count();
}

fn app() -> (App, ProjectId) {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<Anunciado>()
        .init_resource::<EditorDocumentRes>()
        .init_resource::<EditorViewRes>()
        .add_message::<StoreReplyMsg>()
        .insert_non_send_resource(StoreClientRes::inline())
        .add_plugins(ProjectSessionPlugin)
        .add_systems(Update, poll_store_replies)
        .add_systems(Last, anota);
    let (id, fingerprint) = {
        let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
        client.submit(StoreRequest::Create { name: Some("Grulla".into()) });
        let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
            panic!("Create")
        };
        let opened = block_on(client.inline_store().unwrap().open(meta.id)).unwrap().unwrap();
        (meta.id, opened.fingerprint)
    };
    *app.world_mut().resource_mut::<ProjectSessionRes>() =
        ProjectSessionRes::begin(id, true, fingerprint, EditorDocument::default(), None);
    app.world_mut().resource_mut::<EditorDocumentRes>().0 = editado();
    (app, id)
}

fn frames(app: &mut App, n: usize) {
    for _ in 0..n {
        app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(16));
        app.update();
    }
}

fn anunciado(app: &App) -> (usize, usize) {
    let a = app.world().resource::<Anunciado>();
    (a.salidas, a.para_actualizar)
}

fn sesion_de(app: &mut App) -> Mut<'_, ProjectSessionRes> {
    app.world_mut().resource_mut::<ProjectSessionRes>()
}

fn averia_el_disco(app: &App, veces: Option<usize>) {
    let client = app.world().non_send_resource::<StoreClientRes>();
    let vfs = client.inline_store().unwrap().vfs();
    vfs.inject(Op::Write, "project.origami", Fault::Quota, veces);
}

#[test]
fn guarda_y_solo_entonces_anuncia_la_salida_para_actualizar_una_vez() {
    let (mut app, id) = app();
    sesion_de(&mut app).begin_leave(AfterLeave::ExitForUpdate);
    frames(&mut app, 1);
    assert_eq!(anunciado(&app), (0, 0), "el guardado aun no se confirmo");
    frames(&mut app, 6);
    assert_eq!(anunciado(&app), (1, 1), "una salida y un anuncio");
    let client = app.world().non_send_resource::<StoreClientRes>();
    let en_disco = block_on(client.inline_store().unwrap().open(id)).unwrap().unwrap();
    assert_eq!(en_disco.file.document, editado(), "salio DESPUES de guardar");
}

#[test]
fn cerrar_la_ventana_sin_mas_nunca_anuncia_una_actualizacion() {
    let (mut app, _) = app();
    sesion_de(&mut app).begin_leave(AfterLeave::Exit);
    frames(&mut app, 8);
    assert_eq!(anunciado(&app), (1, 0));
}

#[test]
fn la_x_durante_la_despedida_no_degrada_la_actualizacion() {
    let (mut app, _) = app();
    sesion_de(&mut app).begin_leave(AfterLeave::ExitForUpdate);
    let window = app.world_mut().spawn_empty().id();
    app.world_mut().write_message(WindowCloseRequested { window });
    frames(&mut app, 8);
    assert_eq!(anunciado(&app), (1, 1));
}

#[test]
fn si_la_despedida_falla_se_ve_el_aviso_y_no_se_anuncia_nada() {
    let (mut app, _) = app();
    averia_el_disco(&app, None);
    sesion_de(&mut app).begin_leave(AfterLeave::ExitForUpdate);
    frames(&mut app, 8);
    assert_eq!(anunciado(&app), (0, 0));
    let dialogo = sesion_de(&mut app).leave_dialog().expect("el aviso de despedida fallida");
    assert!(dialogo.actions.contains(&HeaderAction::KeepEditing), "{dialogo:?}");
    assert_eq!(app.world().resource::<EditorDocumentRes>().0, editado(), "el trabajo sigue ahi");
}

#[test]
fn seguir_editando_no_anuncia_nada_y_el_cierre_normal_posterior_tampoco() {
    let (mut app, _) = app();
    averia_el_disco(&app, Some(1));
    sesion_de(&mut app).begin_leave(AfterLeave::ExitForUpdate);
    frames(&mut app, 8);
    sesion_de(&mut app).apply(HeaderAction::KeepEditing);
    frames(&mut app, 8);
    assert_eq!(anunciado(&app), (0, 0));
    assert!(sesion_de(&mut app).is_active() && sesion_de(&mut app).leaving().is_none());
    // Mas tarde cierra la ventana como siempre: sale, y NO para actualizar.
    let window = app.world_mut().spawn_empty().id();
    app.world_mut().write_message(WindowCloseRequested { window });
    frames(&mut app, 8);
    assert_eq!(anunciado(&app), (1, 0));
}

#[test]
fn salir_sin_guardar_pide_confirmacion_y_entonces_si_anuncia() {
    let (mut app, _) = app();
    averia_el_disco(&app, None);
    sesion_de(&mut app).begin_leave(AfterLeave::ExitForUpdate);
    frames(&mut app, 8);
    sesion_de(&mut app).apply(HeaderAction::AskDiscard);
    frames(&mut app, 4);
    assert_eq!(anunciado(&app), (0, 0), "pedirlo no es confirmarlo");
    sesion_de(&mut app).apply(HeaderAction::ConfirmDiscard);
    frames(&mut app, 2);
    assert_eq!(anunciado(&app), (1, 1));
}

/// Con el almacen de ESCRITORIO de verdad (su hilo, sus bloqueos, en una carpeta temporal): cuando
/// la aplicacion se suelta, `lock.json` ya no esta y el bloqueo del sistema esta libre. Es el orden
/// del que depende aplicar la actualizacion en `main` despues de `app.run()`. El archivo vacio
/// `lock` se queda por diseno.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn al_soltar_la_app_el_bloqueo_del_proyecto_esta_libre_y_sin_lock_json() {
    use project_store::{FileLocks, LockHolder, Locks as _};

    let dir = tempfile::tempdir().unwrap();
    let mut client = StoreClientRes::threaded(dir.path().to_path_buf()).unwrap();
    let pide = |client: &mut StoreClientRes, request: StoreRequest| {
        let req = client.submit(request);
        let tope = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(e) = client.drain().into_iter().find(|e| e.id == req) {
                return e.result.expect("el almacen contesta");
            }
            assert!(std::time::Instant::now() < tope, "el almacen no contesto");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let StoreReply::Created(meta) =
        pide(&mut client, StoreRequest::Create { name: Some("Grulla".into()) })
    else {
        panic!("Created")
    };
    let abierto = pide(&mut client, StoreRequest::Open { id: meta.id });
    let StoreReply::Opened(opened) = abierto else { panic!("Opened: {abierto:?}") };
    pide(&mut client, StoreRequest::Acquire { id: meta.id });
    let otra = FileLocks::new(
        dir.path(),
        LockHolder {
            pid: 1,
            instance_id: "otra ventana".into(),
            started_at: project_store::UtcMillis(0),
        },
    );
    assert!(block_on(otra.is_locked_elsewhere(meta.id)).unwrap(), "abierto: bloqueado");
    assert!(walk(dir.path()).iter().any(|n| n == "lock.json"), "y con su titular anotado");
    let (mut app, _) = app();
    app.world_mut().insert_non_send_resource(client);
    *sesion_de(&mut app) = ProjectSessionRes::begin(
        meta.id,
        true,
        opened.fingerprint,
        EditorDocument::default(),
        None,
    );
    sesion_de(&mut app).begin_leave(AfterLeave::ExitForUpdate);
    let tope = std::time::Instant::now() + Duration::from_secs(20);
    while anunciado(&app) != (1, 1) {
        assert!(std::time::Instant::now() < tope, "{:?}", sesion_de(&mut app).leaving());
        frames(&mut app, 1);
        std::thread::sleep(Duration::from_millis(2));
    }
    drop(app); // lo que hace `app.run()` al volver
    assert!(!block_on(otra.is_locked_elsewhere(meta.id)).unwrap(), "bloqueo libre");
    let sueltos: Vec<_> = walk(dir.path()).into_iter().filter(|n| n == "lock.json").collect();
    assert!(sueltos.is_empty(), "{sueltos:?}");
}

/// Nombres de todos los archivos bajo `dir`.
#[cfg(not(target_arch = "wasm32"))]
fn walk(dir: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            out.extend(walk(&e.path()));
        } else {
            out.push(e.file_name().to_string_lossy().into_owned());
        }
    }
    out
}
