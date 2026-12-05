//! «Actualizar ahora» de extremo a extremo, sin ventana: el aviso, el boton, el almacen en memoria,
//! la despedida y el relevo (change `actualizacion-automatica`, 4.4 y 4.8). La red, las otras ventanas
//! y las carpetas son de mentira; nada se instala: lo ultimo que se mira es el plan comprometido.

use super::*;
use crate::editor_ui::{EditorDocumentRes, EditorViewRes};
use crate::folder_settings::FolderEnv;
use crate::project_session::{HeaderAction, ProjectSessionPlugin};
use crate::project_store::{
    poll_store_replies, StoreClientRes, StoreReply, StoreReplyMsg, StoreRequest,
};
use crate::projects_ui::Intent;
use crate::toasts::ToastAction;
use crate::update_check::install_kind::{AppImageFile, Os};
use crate::update_check::stage::NSIS_DIR;
use crate::update_check::test_support::*;
use crate::update_check::transport::TransportError;
use bevy::window::WindowCloseRequested;
use editor_core::document::EditorDocument;
use engine::planar::SegmentAssignment;
use project_store::block_on::block_on;
use project_store::{Fault, Op, ProjectId};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const URL: &str = "https://github.com/o/r/releases/download/v0.2.0/paquete";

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
    a.salidas += exit.read().count();
    a.para_actualizar += update.read().count();
}

/// Los hechos de una instalacion de cada clase, con rutas de `dir` (absolutas en cualquier sistema).
fn hechos(kind: InstallKind, dir: &Path) -> InstallFacts {
    let montaje = dir.join("montaje").join("app");
    let appimage = dir.join("App.AppImage");
    let nadie = InstallFacts {
        os: Os::Linux,
        current_exe: Some(dir.join("suelto").join("origami-patterns")),
        uninstaller_beside_exe: false,
        appimage: None,
        appdir: None,
        appimage_file: None,
    };
    match kind {
        InstallKind::Nsis => {
            InstallFacts { os: Os::Windows, uninstaller_beside_exe: true, ..nadie }
        }
        InstallKind::AppImage => InstallFacts {
            current_exe: Some(montaje.join("usr").join("bin").join("origami-patterns")),
            appimage: Some(appimage),
            appdir: Some(montaje),
            appimage_file: Some(AppImageFile {
                is_file: true,
                read_only: false,
                dir_writable: true,
            }),
            ..nadie
        },
        InstallKind::Deb => {
            InstallFacts { current_exe: Some(PathBuf::from("/usr/bin/origami-patterns")), ..nadie }
        }
        InstallKind::Unmanaged => nadie,
    }
}

struct Banco {
    app: App,
    dir: tempfile::TempDir,
    descargas: Arc<AtomicUsize>,
    handoff: UpdateHandoff,
}

/// La aplicacion (sin ventana) instalada como `kind`, con el feed anunciando la 0.2.0.
fn banco(kind: InstallKind, red: fn() -> Result<Vec<u8>, TransportError>) -> Banco {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("temp")).unwrap();
    std::fs::write(dir.path().join("App.AppImage"), VIEJO).unwrap();
    let env = FolderEnv {
        current_root: dir.path().join("proyectos"),
        default_dir: None,
        config_dir: Some(dir.path().join("config")),
        install_dir: dir.path().join("programa"),
    };
    let formato = if kind == InstallKind::AppImage { "appimage" } else { "nsis" };
    let manifiesto = format!(
        r#"{{"version":"0.2.0","page":"{PAGE_020}","platforms":{{"{}":{{"url":"{URL}","signature":"{}","format":"{formato}"}}}}}}"#,
        platform_key(),
        SIG_020.trim()
    );
    let descargas = Arc::<AtomicUsize>::default();
    let handoff = UpdateHandoff::default();
    let cuenta = descargas.clone();
    let mut check = UpdateCheckRes::new(
        v("0.1.0"),
        None,
        Box::new(move |_| {
            let (tx, rx) = mpsc::channel();
            tx.send(Ok(manifiesto.clone())).unwrap();
            rx
        }),
        Arc::new(move |url: &str, _: &mut dyn FnMut(u64, Option<u64>), _: &AtomicBool| {
            assert_eq!(url, URL);
            cuenta.fetch_add(1, Ordering::SeqCst);
            red()
        }),
        Box::new(|_| Ok(())),
        InstallSetup {
            facts: hechos(kind, dir.path()),
            other_instances: Arc::new(|| Ok(0)),
            temp_root: dir.path().join("temp"),
            handoff: handoff.clone(),
        },
    );
    check.endpoints.keys = keys();
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<Anunciado>()
        .init_resource::<EditorDocumentRes>()
        .init_resource::<EditorViewRes>()
        .init_resource::<ProjectsScreenRes>()
        .insert_resource(FolderSettingsRes::new(env, None))
        .insert_resource(check)
        .add_message::<StoreReplyMsg>()
        .insert_non_send_resource(StoreClientRes::inline())
        .add_plugins(ProjectSessionPlugin)
        .add_systems(Update, poll_store_replies)
        .add_systems(Last, anota);
    add_update_systems(&mut app);
    let mut b = Banco { app, dir, descargas, handoff };
    b.frames(3); // consulta y aviso
    b
}

fn buena() -> Result<Vec<u8>, TransportError> {
    Ok(CARGA.to_vec())
}

fn editado() -> EditorDocument {
    let mut doc = EditorDocument::default();
    doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
    doc
}

impl Banco {
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(16));
            self.app.update();
        }
    }
    /// Fotogramas hasta que `ya` (el trabajo va en un hilo).
    fn hasta(&mut self, que: &str, ya: impl Fn(&mut Banco) -> bool) {
        let tope = Instant::now() + Duration::from_secs(30);
        while !ya(self) {
            assert!(Instant::now() < tope, "no llego a pasar: {que}");
            self.frames(1);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    /// Pulsa un boton del (unico) aviso.
    fn pulsa(&mut self, boton: fn(u64) -> Intent) {
        let mut projects = self.app.world_mut().resource_mut::<ProjectsScreenRes>();
        let id = projects.toasts.items().first().expect("un aviso").id;
        // Como el pintado: anota lo pedido. Aqui no corre `projects_actions` (tampoco en el editor).
        projects.request(boton(id));
    }
    fn aviso(&self) -> Option<(String, ToastAction)> {
        let projects = self.app.world().resource::<ProjectsScreenRes>();
        let toast = projects.toasts.items().first()?;
        Some((toast.text.clone(), toast.action.clone().expect("con accion")))
    }
    fn ofrece(&self) -> bool {
        matches!(self.aviso(), Some((_, ToastAction::Update { install: true, .. })))
    }
    fn error(&self) -> bool {
        matches!(self.aviso(), Some((_, ToastAction::UpdateFailed { .. })))
    }
    fn anunciado(&self) -> (usize, usize) {
        let a = self.app.world().resource::<Anunciado>();
        (a.salidas, a.para_actualizar)
    }
    fn sesion(&mut self) -> Mut<'_, ProjectSessionRes> {
        self.app.world_mut().resource_mut::<ProjectSessionRes>()
    }
    fn instaladores(&self) -> Vec<String> {
        nombres(&self.dir.path().join("temp").join(NSIS_DIR))
    }
    /// Abre un proyecto con un cambio sin guardar.
    fn abre_proyecto(&mut self) -> ProjectId {
        let (id, fingerprint) = {
            let mut client = self.app.world_mut().non_send_resource_mut::<StoreClientRes>();
            client.submit(StoreRequest::Create { name: Some("Grulla".into()) });
            let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
                panic!("Create")
            };
            let abierto = block_on(client.inline_store().unwrap().open(meta.id)).unwrap().unwrap();
            (meta.id, abierto.fingerprint)
        };
        *self.sesion() =
            ProjectSessionRes::begin(id, true, fingerprint, EditorDocument::default(), None);
        self.app.world_mut().resource_mut::<EditorDocumentRes>().0 = editado();
        id
    }
    fn en_disco(&self, id: ProjectId) -> EditorDocument {
        let client = self.app.world().non_send_resource::<StoreClientRes>();
        block_on(client.inline_store().unwrap().open(id)).unwrap().unwrap().file.document
    }
    fn averia_el_disco(&self, veces: usize) {
        let client = self.app.world().non_send_resource::<StoreClientRes>();
        let vfs = client.inline_store().unwrap().vfs();
        vfs.inject(Op::Write, "project.origami", Fault::Quota, Some(veces));
    }
    fn cierra_la_ventana(&mut self) {
        let window = self.app.world_mut().spawn_empty().id();
        self.app.world_mut().write_message(WindowCloseRequested { window });
    }
}

// --- La oferta, con la deteccion real --------------------------------------------------------------

#[test]
fn el_boton_sale_solo_en_una_instalacion_que_se_puede_actualizar() {
    for (kind, ofrece) in [
        (InstallKind::Nsis, true),
        (InstallKind::AppImage, true),
        (InstallKind::Deb, false),
        (InstallKind::Unmanaged, false),
    ] {
        let b = banco(kind, buena);
        let (_, accion) = b.aviso().expect("el aviso sale siempre");
        assert!(
            matches!(&accion, ToastAction::Update { install, page: Some(_), .. } if *install == ofrece),
            "{kind:?}: {accion:?}"
        );
    }
}

#[test]
fn en_un_deb_el_aviso_dice_como_instalarlo_y_en_los_demas_no() {
    for kind in [InstallKind::Nsis, InstallKind::AppImage, InstallKind::Deb, InstallKind::Unmanaged]
    {
        let (texto, _) = banco(kind, buena).aviso().unwrap();
        assert!(texto.starts_with("Hay una versión nueva: v0.2.0."), "{kind:?}: {texto}");
        let explica = texto.contains(".deb") && texto.contains("gestor de paquetes");
        assert_eq!(explica, kind == InstallKind::Deb, "{kind:?}: {texto}");
    }
}

// --- Sin proyecto abierto ---------------------------------------------------------------------------

#[test]
fn desde_la_lista_de_proyectos_prepara_compromete_y_cierra() {
    for kind in [InstallKind::Nsis, InstallKind::AppImage] {
        let mut b = banco(kind, buena);
        b.frames(20);
        assert_eq!((b.descargas.load(Ordering::SeqCst), b.anunciado()), (0, (0, 0)), "sin clic");
        b.pulsa(Intent::UpdateInstall);
        b.hasta("cerrar", |b| b.anunciado().0 > 0);
        assert_eq!(b.anunciado(), (1, 1), "{kind:?}");
        // Lo que hace `main`: la aplicacion se suelta y DESPUES se mira el relevo.
        let Banco { app, dir, handoff, .. } = b;
        drop(app);
        let plan = handoff.take_committed().expect("comprometido");
        assert_eq!(std::fs::read(plan.staged().file()).unwrap(), CARGA, "{kind:?}");
        assert_eq!(std::fs::read(dir.path().join("App.AppImage")).unwrap(), VIEJO, "sin aplicar");
    }
}

/// Un anuncio sin nada preparado (no deberia ocurrir) no compromete nada, y un cierre normal tampoco.
#[test]
fn sin_plan_preparado_no_hay_nada_que_aplicar() {
    let mut b = banco(InstallKind::Nsis, buena);
    b.app.world_mut().write_message(ExitForUpdate);
    b.frames(2);
    assert!(b.handoff.take_committed().is_none());
    b.cierra_la_ventana();
    b.frames(2);
    assert_eq!(b.anunciado(), (1, 1));
    drop(b.app);
    assert!(b.handoff.take_committed().is_none());
}

// --- Con un proyecto abierto ------------------------------------------------------------------------

#[test]
fn con_un_proyecto_abierto_guarda_antes_de_comprometer_y_cerrar() {
    let mut b = banco(InstallKind::Nsis, buena);
    let id = b.abre_proyecto();
    b.pulsa(Intent::UpdateInstall);
    b.hasta("empezar la despedida", |b| b.sesion().leaving().is_some());
    assert!(b.handoff.take_committed().is_none(), "con la despedida a medias, nada comprometido");
    b.hasta("cerrar", |b| b.anunciado().0 > 0);
    assert_eq!(b.anunciado(), (1, 1));
    assert_eq!(b.en_disco(id), editado(), "el trabajo esta guardado");
    drop(b.app);
    assert!(b.handoff.take_committed().is_some());
}

/// La secuencia que mas dano haria: se prepara, el guardado falla, el usuario sigue editando, y mas
/// tarde cierra la ventana como siempre. No se instala nada.
#[test]
fn preparar_seguir_editando_y_cerrar_normal_no_instala_nada() {
    let mut b = banco(InstallKind::Nsis, buena);
    let id = b.abre_proyecto();
    b.averia_el_disco(1);
    b.pulsa(Intent::UpdateInstall);
    b.hasta("que falle la despedida", |b| b.sesion().leave_dialog().is_some());
    assert_eq!(b.anunciado(), (0, 0));
    assert_eq!(b.instaladores().len(), 1, "el paquete estaba preparado");
    b.sesion().apply(HeaderAction::KeepEditing);
    b.frames(5);
    assert!(b.sesion().is_active() && b.sesion().leaving().is_none(), "se sigue editando");
    assert!(b.ofrece(), "y se puede volver a pedir: {:?}", b.aviso());
    b.cierra_la_ventana();
    b.hasta("cerrar", |b| b.anunciado().0 > 0);
    assert_eq!(b.anunciado(), (1, 0), "un cierre normal");
    assert_eq!(b.en_disco(id), editado());
    let Banco { app, dir, handoff, .. } = b;
    drop(app);
    assert!(handoff.take_committed().is_none(), "nada que instalar");
    assert_eq!(nombres(&dir.path().join("temp").join(NSIS_DIR)), Vec::<String>::new());
}

#[test]
fn tras_seguir_editando_se_puede_volver_a_pedir_y_entonces_si() {
    let mut b = banco(InstallKind::Nsis, buena);
    let id = b.abre_proyecto();
    b.averia_el_disco(1);
    b.pulsa(Intent::UpdateInstall);
    b.hasta("que falle la despedida", |b| b.sesion().leave_dialog().is_some());
    b.sesion().apply(HeaderAction::KeepEditing);
    b.frames(5);
    b.pulsa(Intent::UpdateInstall);
    b.hasta("cerrar", |b| b.anunciado().0 > 0);
    assert_eq!(b.anunciado(), (1, 1));
    assert_eq!(b.descargas.load(Ordering::SeqCst), 1, "sin volver a descargar");
    assert_eq!(b.en_disco(id), editado());
    drop(b.app);
    assert!(b.handoff.take_committed().is_some());
}

#[test]
fn un_fallo_de_descarga_se_ve_y_la_aplicacion_sigue_como_estaba() {
    let mut b = banco(InstallKind::Nsis, || Err(TransportError::Network("sin red".into())));
    b.abre_proyecto();
    b.frames(20);
    assert!(b.ofrece(), "antes del clic no hay ningun error");
    b.pulsa(Intent::UpdateInstall);
    b.hasta("ver el error", |b| b.error());
    assert_eq!(b.anunciado(), (0, 0));
    assert!(b.sesion().is_active() && b.sesion().leaving().is_none());
    assert_eq!(b.app.world().resource::<EditorDocumentRes>().0, editado());
    b.pulsa(Intent::UpdateInstall); // «Reintentar»
    b.hasta("el segundo intento", |b| b.descargas.load(Ordering::SeqCst) == 2 && b.error());
}

/// «Cancelar» en el mismo fotograma en que el resultado ya esta listo: gana el usuario.
#[test]
fn cancelar_gana_a_un_resultado_que_llega_a_la_vez() {
    let mut b = banco(InstallKind::Nsis, buena);
    b.pulsa(Intent::UpdateInstall);
    b.frames(1); // arranca el hilo
    if b.anunciado() != (0, 0) {
        return; // el hilo fue mas rapido que este fotograma: no hay nada que cancelar
    }
    let tope = Instant::now() + Duration::from_secs(30);
    // Sin dar fotogramas, el resultado se queda en el canal esperando a que lo lean.
    while b.instaladores().iter().all(|n| !n.ends_with("-setup.exe")) {
        assert!(Instant::now() < tope, "no llego a escribirlo");
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_millis(50));
    b.pulsa(Intent::UpdateCancel);
    b.frames(10);
    assert_eq!(b.anunciado(), (0, 0), "ni se cierra");
    assert_eq!(b.instaladores(), Vec::<String>::new(), "ni queda nada");
    assert!(b.ofrece());
}

#[test]
fn apagar_los_avisos_o_descartar_la_version_tira_el_paquete_que_esperaba() {
    let mut b = banco(InstallKind::Nsis, buena);
    b.abre_proyecto();
    b.averia_el_disco(1);
    b.pulsa(Intent::UpdateInstall);
    b.hasta("que falle la despedida", |b| b.sesion().leave_dialog().is_some());
    b.sesion().apply(HeaderAction::KeepEditing);
    b.frames(5);
    assert_eq!(b.instaladores().len(), 1);
    b.pulsa(Intent::UpdateDismiss);
    b.frames(2);
    assert_eq!(b.instaladores(), Vec::<String>::new());
    assert!(b.aviso().is_none());
}
