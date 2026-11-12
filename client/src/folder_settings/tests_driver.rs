//! El conductor del ajuste «Carpeta de proyectos…» de extremo a extremo: ECS real,
//! almacén en hilo sobre DISCO (tempdirs), selector y explorador sustituidos (T18.2,
//! T18.3, T18.5).

use super::driver::{explorer_command, FolderIo, Os};
use super::*;
use crate::app_screen::{AppScreen, AppScreenRes};
use crate::project_store::env::{SystemClock, UuidIds};
use crate::project_store::startup::resolve_startup_root;
use crate::project_store::{StoreClientRes, StoreReply, StoreRequest};
use crate::projects_startup::ProjectsStartupPlugin;
use crate::projects_ui::{Intent, ProjectsScreenRes, RootChoice};
use project_store::block_on::block_on;
use project_store::root::PlatformDirs;
use project_store::settings::AppSettings;
use project_store::DirStore;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[test]
fn el_explorador_de_cada_sistema() {
    let p = Path::new("/datos/mis proyectos");
    assert_eq!(explorer_command(Os::Windows, p), ("explorer", vec![p.into()]));
    assert_eq!(explorer_command(Os::Mac, p), ("open", vec![p.into()]));
    assert_eq!(explorer_command(Os::Linux, p), ("xdg-open", vec![p.into()]));
}

struct Entorno {
    _raiz: tempfile::TempDir,
    base: PathBuf,
    dirs: PlatformDirs,
}

impl Entorno {
    fn actual(&self) -> PathBuf {
        self.base.join("datos").join("Origami Patterns").join("proyectos")
    }
    fn destino(&self) -> PathBuf {
        self.base.join("docs").join("Origami Patterns")
    }
    fn config_json(&self) -> PathBuf {
        self.base.join("config").join("Origami Patterns").join("config.json")
    }
    fn configurada(&self) -> Option<PathBuf> {
        let json = std::fs::read_to_string(self.config_json()).ok()?;
        AppSettings::from_json(&json).ok()?.projects_dir
    }
}

fn entorno() -> Entorno {
    let raiz = tempfile::tempdir().unwrap();
    let base = raiz.path().to_path_buf();
    let dirs = PlatformDirs {
        data_dir: Some(base.join("datos")),
        config_dir: Some(base.join("config")),
        document_dir: Some(base.join("docs")),
    };
    Entorno { _raiz: raiz, base, dirs }
}

fn crea_proyectos(root: &Path, nombres: &[&str]) {
    let s = DirStore::new(project_store::StdVfs::new(root), SystemClock, UuidIds);
    block_on(s.init()).unwrap().unwrap();
    for n in nombres {
        block_on(s.create(Some(n))).unwrap().unwrap();
    }
}

/// La app de escritorio sobre `e`, con el selector y el explorador FALSOS.
struct Falsos {
    elegir: Arc<Mutex<Option<Option<PathBuf>>>>,
    exploradores: Arc<Mutex<Vec<PathBuf>>>,
}

fn app_con(e: &Entorno) -> (App, Falsos) {
    let mut app = App::new();
    app.init_resource::<ProjectsScreenRes>();
    app.add_plugins(ProjectsStartupPlugin::new(resolve_startup_root(&e.dirs), e.dirs.clone()));
    let falsos = Falsos {
        elegir: Arc::new(Mutex::new(None)),
        exploradores: Arc::new(Mutex::new(Vec::new())),
    };
    let (elegir, exploradores) = (falsos.elegir.clone(), falsos.exploradores.clone());
    app.insert_resource(FolderIo {
        pick: Box::new(move |_| {
            let (tx, rx) = channel();
            let respuesta = elegir.lock().unwrap().take().expect("nadie preparó la elección");
            tx.send(respuesta).unwrap();
            rx
        }),
        explorer: Box::new(move |p| {
            exploradores.lock().unwrap().push(p.to_path_buf());
            Ok(())
        }),
    });
    (app, falsos)
}

/// Repite fotogramas hasta que se cumpla `cond` (con tope: los hilos tardan).
fn hasta(app: &mut App, what: &str, cond: impl Fn(&App) -> bool) {
    let limite = Instant::now() + Duration::from_secs(30);
    while !cond(app) {
        assert!(Instant::now() < limite, "no se cumplió: {what}");
        app.update();
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Deja la pantalla de proyectos con una lista YA cargada (de otro almacén en memoria),
/// para comprobar después que el cambio de carpeta la vacía.
fn con_lista_cargada(app: &mut App) {
    let mut c = StoreClientRes::inline();
    c.submit(StoreRequest::Create { name: Some("De la carpeta anterior".into()) });
    c.drain();
    let mut state = ProjectsScreenRes::default();
    state.visit(&mut c);
    for e in c.drain() {
        state.on_reply(&e, &mut c);
    }
    assert!(state.is_loaded());
    *app.world_mut().resource_mut::<ProjectsScreenRes>() = state;
}

fn panel(app: &App) -> &FolderSettingsRes {
    app.world().resource::<FolderSettingsRes>()
}

fn panel_mut(app: &mut App) -> Mut<'_, FolderSettingsRes> {
    app.world_mut().resource_mut::<FolderSettingsRes>()
}

/// Los nombres que el almacén ACTUAL (el hilo del cliente) ve.
fn nombres_vistos(app: &mut App) -> Vec<String> {
    let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
    client.submit(StoreRequest::List);
    let limite = Instant::now() + Duration::from_secs(20);
    loop {
        for r in client.drain() {
            if let Ok(StoreReply::Listed(lista)) = r.result {
                let mut v: Vec<String> =
                    lista.iter().map(|p| p.meta.name.as_str().to_string()).collect();
                v.sort();
                return v;
            }
        }
        assert!(Instant::now() < limite, "el almacén no respondió");
        std::thread::sleep(Duration::from_millis(2));
    }
}

// ---- Abrir el panel y el explorador ----

#[test]
fn el_boton_de_la_lista_abre_el_panel_y_el_explorador_recibe_la_carpeta_actual() {
    let e = entorno();
    let (mut app, falsos) = app_con(&e);
    assert!(!panel(&app).is_open());
    let mut c = StoreClientRes::inline();
    app.world_mut().resource_mut::<ProjectsScreenRes>().apply_intent(
        Intent::OpenFolderSettings,
        0.0,
        &mut c,
    );
    app.update();
    assert!(panel(&app).is_open());
    assert_eq!(panel(&app).env().current_root, e.actual());
    panel_mut(&mut app).request_explorer();
    app.update();
    assert_eq!(*falsos.exploradores.lock().unwrap(), vec![e.actual()]);
}

// ---- Mover ----

#[test]
fn mover_cambia_la_carpeta_el_almacen_y_config_json_y_conserva_el_origen() {
    let e = entorno();
    crea_proyectos(&e.actual(), &["Grulla", "Rana"]);
    let (mut app, falsos) = app_con(&e);
    con_lista_cargada(&mut app);
    assert_eq!(nombres_vistos(&mut app), ["Grulla", "Rana"]);
    panel_mut(&mut app).open();
    *falsos.elegir.lock().unwrap() = Some(Some(e.destino()));
    panel_mut(&mut app).begin_choose();
    hasta(&mut app, "carpeta validada", |a| {
        matches!(panel(a).state(), FolderState::Picked { verdict: Ok(_), .. })
    });
    panel_mut(&mut app).choose_move();
    hasta(&mut app, "movimiento terminado", |a| matches!(panel(a).state(), FolderState::Done(_)));
    app.update(); // el cambio de almacén

    // config.json apunta a la nueva y el panel y el almacén la usan.
    assert_eq!(e.configurada(), Some(e.destino()));
    assert_eq!(panel(&app).env().current_root, e.destino());
    assert_eq!(nombres_vistos(&mut app), ["Grulla", "Rana"], "el almacén lee la raíz nueva");
    let pantalla = app.world().resource::<ProjectsScreenRes>();
    assert!(!pantalla.is_loaded() && pantalla.cards(project_store::UtcMillis(0)).is_empty());
    // El origen NO se tocó.
    let origen = DirStore::new(project_store::StdVfs::new(e.actual()), SystemClock, UuidIds);
    assert_eq!(block_on(origen.list()).unwrap().unwrap().len(), 2);
    // Y el informe está a la vista para el panel.
    let FolderState::Done(Done::Moved { report, .. }) = panel(&app).state() else {
        panic!("{:?}", panel(&app).state())
    };
    assert_eq!(report.copied.len(), 2);
}

#[test]
fn un_movimiento_que_falla_deja_el_almacen_y_config_json_como_estaban() {
    let e = entorno();
    crea_proyectos(&e.actual(), &["Grulla"]);
    let (mut app, falsos) = app_con(&e);
    // Estropeamos el proyecto para que no se pueda copiar (su .origami es una carpeta).
    let carpeta = std::fs::read_dir(e.actual()).unwrap().next().unwrap().unwrap().path();
    let origami = carpeta.join("project.origami");
    std::fs::remove_file(&origami).unwrap();
    std::fs::create_dir(&origami).unwrap();
    panel_mut(&mut app).open();
    *falsos.elegir.lock().unwrap() = Some(Some(e.destino()));
    panel_mut(&mut app).begin_choose();
    hasta(&mut app, "validada", |a| matches!(panel(a).state(), FolderState::Picked { .. }));
    panel_mut(&mut app).choose_move();
    hasta(&mut app, "fallo", |a| matches!(panel(a).state(), FolderState::Failed { .. }));
    app.update();
    assert_eq!(e.configurada(), None, "la ruta no cambia");
    assert_eq!(panel(&app).env().current_root, e.actual());
}

// ---- Empezar ----

#[test]
fn empezar_usa_la_carpeta_nueva_vacia_y_deja_el_origen_intacto() {
    let e = entorno();
    crea_proyectos(&e.actual(), &["Grulla"]);
    let (mut app, falsos) = app_con(&e);
    panel_mut(&mut app).open();
    panel_mut(&mut app).use_recommended();
    hasta(&mut app, "validada", |a| matches!(panel(a).state(), FolderState::Picked { .. }));
    let _ = falsos;
    panel_mut(&mut app).choose_start();
    hasta(&mut app, "empezada", |a| matches!(panel(a).state(), FolderState::Done(_)));
    app.update();
    assert_eq!(e.configurada(), Some(e.destino()));
    assert_eq!(nombres_vistos(&mut app), Vec::<String>::new(), "la carpeta nueva está vacía");
    let origen = DirStore::new(project_store::StdVfs::new(e.actual()), SystemClock, UuidIds);
    assert_eq!(block_on(origen.list()).unwrap().unwrap().len(), 1, "el origen sigue igual");
}

// ---- Borrar la copia antigua ----

#[test]
fn borrar_la_copia_antigua_solo_ocurre_tras_confirmar() {
    let e = entorno();
    crea_proyectos(&e.actual(), &["Grulla"]);
    let (mut app, falsos) = app_con(&e);
    panel_mut(&mut app).open();
    *falsos.elegir.lock().unwrap() = Some(Some(e.destino()));
    panel_mut(&mut app).begin_choose();
    hasta(&mut app, "validada", |a| matches!(panel(a).state(), FolderState::Picked { .. }));
    panel_mut(&mut app).choose_move();
    hasta(&mut app, "movida", |a| matches!(panel(a).state(), FolderState::Done(_)));
    app.update();
    let origen = DirStore::new(project_store::StdVfs::new(e.actual()), SystemClock, UuidIds);
    // Preguntar y esperar unos fotogramas NO borra nada.
    panel_mut(&mut app).ask_delete_old();
    for _ in 0..20 {
        app.update();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(block_on(origen.list()).unwrap().unwrap().len(), 1, "sin confirmar, se conserva");
    // Confirmar sí.
    panel_mut(&mut app).confirm_delete_old();
    hasta(&mut app, "borrada", |a| {
        matches!(
            panel(a).state(),
            FolderState::Done(Done::Moved { delete: DeleteStage::Deleted(_), .. })
        )
    });
    assert_eq!(block_on(origen.list()).unwrap().unwrap().len(), 0);
    assert_eq!(nombres_vistos(&mut app), ["Grulla"], "la copia nueva sigue entera");
}

// ---- «No se encuentra tu carpeta»: Elegir otra (T18.5) ----

/// Un config.json que apunta a una carpeta que no existe.
fn con_carpeta_perdida(e: &Entorno) -> PathBuf {
    let perdida = e.base.join("usb-desconectado");
    let dir = e.base.join("config").join("Origami Patterns");
    std::fs::create_dir_all(&dir).unwrap();
    let ajustes = AppSettings { projects_dir: Some(perdida.clone()), ..Default::default() };
    std::fs::write(dir.join("config.json"), ajustes.to_json()).unwrap();
    perdida
}

fn hay_almacen(app: &App) -> bool {
    app.world().get_non_send_resource::<StoreClientRes>().is_some()
}

#[test]
fn elegir_otra_con_una_carpeta_valida_arranca_ahi_y_la_guarda_en_la_configuracion() {
    let e = entorno();
    con_carpeta_perdida(&e);
    let (mut app, falsos) = app_con(&e);
    assert!(!hay_almacen(&app));
    *falsos.elegir.lock().unwrap() = Some(Some(e.destino()));
    app.world_mut().resource_mut::<ProjectsScreenRes>().choose_root(RootChoice::ChooseOther);
    hasta(&mut app, "almacén en la carpeta elegida", hay_almacen);
    assert!(app.world().resource::<ProjectsScreenRes>().root_problem().is_none());
    assert_eq!(e.configurada(), Some(e.destino()));
    assert_eq!(panel(&app).env().current_root, e.destino());
    assert_eq!(app.world().resource::<AppScreenRes>().screen(), AppScreen::Projects);
}

#[test]
fn elegir_otra_con_una_carpeta_rechazada_explica_la_causa_y_no_cambia_nada() {
    let e = entorno();
    let perdida = con_carpeta_perdida(&e);
    let antes = std::fs::read_to_string(e.config_json()).unwrap();
    let (mut app, falsos) = app_con(&e);
    // Dentro de la carpeta del ejecutable de los tests: la «instalación».
    let instalacion = std::env::current_exe().unwrap().parent().unwrap().join("mis-proyectos");
    *falsos.elegir.lock().unwrap() = Some(Some(instalacion));
    app.world_mut().resource_mut::<ProjectsScreenRes>().choose_root(RootChoice::ChooseOther);
    hasta(&mut app, "nota con la causa", |a| {
        a.world().resource::<ProjectsScreenRes>().root_note().is_some()
    });
    let nota = app.world().resource::<ProjectsScreenRes>().root_note().unwrap().to_string();
    assert!(nota.contains("instalación"), "{nota}");
    assert!(!hay_almacen(&app));
    assert!(app.world().resource::<ProjectsScreenRes>().root_problem().is_some());
    assert_eq!(std::fs::read_to_string(e.config_json()).unwrap(), antes);
    assert!(!perdida.exists());
}

#[test]
fn elegir_otra_y_cancelar_el_selector_no_cambia_nada() {
    let e = entorno();
    con_carpeta_perdida(&e);
    let antes = std::fs::read_to_string(e.config_json()).unwrap();
    let (mut app, falsos) = app_con(&e);
    *falsos.elegir.lock().unwrap() = Some(None);
    app.world_mut().resource_mut::<ProjectsScreenRes>().choose_root(RootChoice::ChooseOther);
    for _ in 0..10 {
        app.update();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!hay_almacen(&app));
    assert!(app.world().resource::<ProjectsScreenRes>().root_problem().is_some());
    assert_eq!(std::fs::read_to_string(e.config_json()).unwrap(), antes);
    // Y se puede volver a intentar.
    *falsos.elegir.lock().unwrap() = Some(Some(e.destino()));
    app.world_mut().resource_mut::<ProjectsScreenRes>().choose_root(RootChoice::ChooseOther);
    hasta(&mut app, "almacén", hay_almacen);
}
