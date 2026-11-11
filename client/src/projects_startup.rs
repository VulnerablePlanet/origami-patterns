//! Arranque de ESCRITORIO con proyectos: decide dónde está la carpeta, levanta el
//! almacén en su hilo y deja la aplicación en la pantalla de proyectos.
//!
//! Va aparte de `ClientPlugin` a propósito: el plugin del cliente no toca el disco
//! (los tests lo montan sin ventana ni carpeta), y quien quiere proyectos de
//! verdad —`main.rs`— añade este además. En la web (F5 aún no existe) NO se
//! añade: el navegador sigue arrancando en el editor con su autoguardado de
//! `localStorage`, que es lo que hoy protege el trabajo de quien usa la web.
//!
//! Regla de fondo: si la carpeta elegida ya no está, NO se crea otra en
//! silencio. La pantalla de proyectos enseña «No se encuentra tu carpeta de
//! proyectos» y decide el usuario ([`RootChoice`]).

use bevy::prelude::*;
use project_store::root::PlatformDirs;

use crate::app_screen::{AppScreen, AppScreenRes, ScreenSet};
use crate::folder_settings::driver::{
    folder_settings_driver, folder_settings_ui, FolderInflight, FolderIo,
};
use crate::folder_settings::{FolderEnv, FolderSettingsRes};
use crate::project_store::startup::{platform_dirs, resolve_startup_root, StartupRoot};
use crate::project_store::StoreClientRes;
use crate::projects_ui::{Level, ProjectsScreenRes, RootChoice, RootProblem};

/// Las carpetas del sistema con las que se resuelve la raíz (inyectables en tests).
#[derive(Resource, Debug, Clone)]
pub struct RootDirsRes(pub PlatformDirs);

/// Levanta el almacén de proyectos de escritorio y empieza en la lista.
pub struct ProjectsStartupPlugin {
    root: StartupRoot,
    dirs: PlatformDirs,
}

impl ProjectsStartupPlugin {
    /// El arranque real: pregunta al sistema dónde están las carpetas.
    pub fn from_system() -> Self {
        // Corre en `Plugin::build`, antes de la ventana: no congela ningún fotograma (ver
        // ADR-0013, «Riesgos aceptados»).
        let dirs = platform_dirs();
        ProjectsStartupPlugin { root: resolve_startup_root(&dirs), dirs }
    }

    /// Con una decisión de raíz ya tomada (tests).
    pub fn new(root: StartupRoot, dirs: PlatformDirs) -> Self {
        ProjectsStartupPlugin { root, dirs }
    }
}

impl Plugin for ProjectsStartupPlugin {
    fn build(&self, app: &mut App) {
        // La app NO arranca en un documento anónimo: arranca en la lista.
        app.insert_resource(AppScreenRes::starting_at(AppScreen::Projects))
            .insert_resource(RootDirsRes(self.dirs.clone()))
            .insert_resource(FolderSettingsRes::new(
                folder_env(&self.root, &self.dirs),
                self.dirs.document_dir.as_deref(),
            ))
            .init_resource::<FolderIo>()
            .init_resource::<FolderInflight>()
            .add_systems(Update, projects_root_choice)
            .add_systems(Update, folder_settings_driver.after(projects_root_choice))
            .add_systems(
                bevy_egui::EguiPrimaryContextPass,
                folder_settings_ui
                    .in_set(ScreenSet::Projects)
                    .after(crate::projects_ui::projects_ui),
            );
        install_root(app.world_mut(), self.root.clone());
    }
}

/// El entorno del ajuste «Carpeta de proyectos…» a partir de lo que resolvió el arranque.
fn folder_env(root: &StartupRoot, dirs: &PlatformDirs) -> FolderEnv {
    use project_store::root::{config_dir_for_settings, default_projects_dir};
    let current_root = match root {
        StartupRoot::Ready { path, .. } | StartupRoot::Unavailable { path, .. } => path.clone(),
        StartupRoot::NoDataDir { .. } => std::path::PathBuf::new(),
    };
    let install_dir = crate::project_store::startup::install_dir();
    FolderEnv {
        current_root,
        default_dir: default_projects_dir(dirs).ok(),
        config_dir: config_dir_for_settings(dirs),
        install_dir,
    }
}

/// Pone en marcha el almacén sobre la raíz resuelta, o deja el problema a la vista.
pub fn install_root(world: &mut World, root: StartupRoot) {
    let problem = match root {
        StartupRoot::Ready { path, warning, .. } => match StoreClientRes::threaded(path.clone()) {
            Ok(client) => {
                world.insert_non_send_resource(client);
                if let Some(mut folder) = world.get_resource_mut::<FolderSettingsRes>() {
                    folder.switched(path.clone());
                }
                let mut state = world.get_resource_or_init::<ProjectsScreenRes>();
                state.set_root_problem(None);
                if let Some(warning) = warning {
                    state.push_notice(Level::Warning, warning, None);
                }
                crate::legacy_autosave::start_migration(world);
                return;
            }
            Err(e) => RootProblem {
                message: format!("No se pudo abrir la carpeta de proyectos «{}».", path.display()),
                detail: e.to_string(),
                default_dir: None,
                can_retry: true,
            },
        },
        StartupRoot::Unavailable { path, reason, default_dir } => RootProblem {
            message: format!(
                "La carpeta «{}» ya no está disponible: puede que se haya desconectado, \
                 movido o que no se pueda escribir en ella. No hemos creado otra por ti.",
                path.display()
            ),
            detail: reason,
            default_dir,
            can_retry: true,
        },
        StartupRoot::NoDataDir { message } => RootProblem {
            message: "El sistema no nos dice dónde guardar tus proyectos.".to_string(),
            detail: message,
            default_dir: None,
            can_retry: true,
        },
    };
    world.get_resource_or_init::<ProjectsScreenRes>().set_root_problem(Some(problem));
}

/// Ejecuta lo que el usuario eligió ante «No se encuentra tu carpeta».
pub fn projects_root_choice(world: &mut World) {
    let Some(choice) = world.resource_mut::<ProjectsScreenRes>().take_root_choice() else {
        return;
    };
    let root = match choice {
        RootChoice::Retry => {
            let dirs = world.resource::<RootDirsRes>().0.clone();
            resolve_startup_root(&dirs)
        }
        RootChoice::ChooseOther => {
            // El selector, la comprobación y el cambio de carpeta los lleva el conductor
            // del ajuste (`folder_settings`), que adopta la carpeta válida sin preguntar.
            world.resource_mut::<FolderSettingsRes>().begin_recovery();
            return;
        }
        RootChoice::UseDefault => {
            let default_dir = world
                .resource::<ProjectsScreenRes>()
                .root_problem()
                .and_then(|p| p.default_dir.clone());
            match default_dir {
                // Es una decisión del usuario: la carpeta por defecto se crea al
                // levantar el almacén. La configuración anterior NO se toca.
                Some(path) => StartupRoot::Ready { path, custom: false, warning: None },
                None => return,
            }
        }
    };
    install_root(world, root);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects_ui::RootProblem;
    use project_store::settings::AppSettings;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    struct Entorno {
        _raiz: tempfile::TempDir,
        dirs: PlatformDirs,
    }

    fn entorno() -> Entorno {
        let raiz = tempfile::tempdir().unwrap();
        let dirs = PlatformDirs {
            data_dir: Some(raiz.path().join("datos")),
            config_dir: Some(raiz.path().join("config")),
            document_dir: Some(raiz.path().join("docs")),
        };
        Entorno { _raiz: raiz, dirs }
    }

    fn por_defecto(e: &Entorno) -> PathBuf {
        e.dirs.data_dir.as_ref().unwrap().join("Origami Patterns").join("proyectos")
    }

    fn escribir_config(e: &Entorno, projects_dir: &std::path::Path) {
        let dir = e.dirs.config_dir.as_ref().unwrap().join("Origami Patterns");
        std::fs::create_dir_all(&dir).unwrap();
        let ajustes =
            AppSettings { projects_dir: Some(projects_dir.to_path_buf()), ..Default::default() };
        std::fs::write(dir.join("config.json"), ajustes.to_json()).unwrap();
    }

    fn app_con(e: &Entorno) -> App {
        let mut app = App::new();
        app.init_resource::<ProjectsScreenRes>();
        app.add_plugins(ProjectsStartupPlugin::new(resolve_startup_root(&e.dirs), e.dirs.clone()));
        app
    }

    fn hay_almacen(app: &App) -> bool {
        app.world().get_non_send_resource::<StoreClientRes>().is_some()
    }

    fn problema(app: &App) -> Option<RootProblem> {
        app.world().resource::<ProjectsScreenRes>().root_problem().cloned()
    }

    #[test]
    fn con_la_carpeta_lista_arranca_en_la_pantalla_de_proyectos_con_el_almacen() {
        let e = entorno();
        let app = app_con(&e);
        assert_eq!(app.world().resource::<AppScreenRes>().screen(), AppScreen::Projects);
        assert!(hay_almacen(&app));
        assert_eq!(problema(&app), None);
    }

    #[test]
    fn arrancar_levanta_el_hilo_que_crea_la_carpeta_por_defecto() {
        let e = entorno();
        let mut app = app_con(&e);
        let limite = Instant::now() + Duration::from_secs(20);
        while !por_defecto(&e).is_dir() {
            assert!(Instant::now() < limite, "el hilo no creo la carpeta");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Y cierra limpio.
        let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
        assert!(client.shutdown());
    }

    #[test]
    fn una_carpeta_inaccesible_arranca_con_el_problema_y_sin_almacen_ni_carpeta_nueva() {
        let e = entorno();
        let ida = e._raiz.path().join("usb-desconectado");
        escribir_config(&e, &ida);
        let app = app_con(&e);
        assert_eq!(app.world().resource::<AppScreenRes>().screen(), AppScreen::Projects);
        assert!(!hay_almacen(&app), "sin carpeta no hay almacen");
        let p = problema(&app).expect("hay problema");
        assert!(p.message.contains("usb-desconectado") && p.can_retry);
        assert_eq!(p.default_dir, Some(por_defecto(&e)));
        // NUNCA otra raiz en silencio.
        assert!(!ida.exists() && !por_defecto(&e).exists());
        assert!(!e.dirs.data_dir.as_ref().unwrap().exists());
    }

    #[test]
    fn sin_carpeta_de_datos_el_problema_solo_ofrece_reintentar() {
        let mut e = entorno();
        e.dirs.data_dir = None;
        let app = app_con(&e);
        let p = problema(&app).expect("hay problema");
        assert!(p.can_retry);
        assert_eq!(p.default_dir, None);
        assert!(!hay_almacen(&app));
    }

    /// «Reintentar» vuelve a mirar: si la carpeta ya esta (el USB se reconecto),
    /// el almacen arranca y el problema desaparece.
    #[test]
    fn reintentar_con_la_carpeta_de_vuelta_arranca_el_almacen() {
        let e = entorno();
        let ida = e._raiz.path().join("usb");
        escribir_config(&e, &ida);
        let mut app = app_con(&e);
        assert!(!hay_almacen(&app));
        std::fs::create_dir_all(&ida).unwrap();
        app.world_mut().resource_mut::<ProjectsScreenRes>().choose_root(RootChoice::Retry);
        app.update();
        assert!(hay_almacen(&app));
        assert_eq!(problema(&app), None);
    }

    #[test]
    fn reintentar_sin_que_haya_vuelto_sigue_con_el_problema() {
        let e = entorno();
        let ida = e._raiz.path().join("usb");
        escribir_config(&e, &ida);
        let mut app = app_con(&e);
        app.world_mut().resource_mut::<ProjectsScreenRes>().choose_root(RootChoice::Retry);
        app.update();
        assert!(!hay_almacen(&app));
        assert!(problema(&app).is_some());
        assert!(!ida.exists());
    }

    /// «Usar la carpeta por defecto»: la elige el usuario, se crea, y la
    /// configuracion anterior queda intacta.
    #[test]
    fn usar_la_carpeta_por_defecto_arranca_ahi_sin_tocar_la_configuracion() {
        let e = entorno();
        let ida = e._raiz.path().join("usb");
        escribir_config(&e, &ida);
        let cfg = e.dirs.config_dir.as_ref().unwrap().join("Origami Patterns/config.json");
        let antes = std::fs::read_to_string(&cfg).unwrap();
        let mut app = app_con(&e);
        app.world_mut().resource_mut::<ProjectsScreenRes>().choose_root(RootChoice::UseDefault);
        app.update();
        assert!(hay_almacen(&app));
        assert_eq!(problema(&app), None);
        let limite = Instant::now() + Duration::from_secs(20);
        while !por_defecto(&e).is_dir() {
            assert!(Instant::now() < limite, "no se creo la carpeta por defecto");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(std::fs::read_to_string(&cfg).unwrap(), antes, "la configuracion sigue igual");
        assert!(!ida.exists());
    }

    #[test]
    fn un_aviso_del_config_llega_a_la_pantalla() {
        let e = entorno();
        let dir = e.dirs.config_dir.as_ref().unwrap().join("Origami Patterns");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), "{ esto no es json").unwrap();
        let app = app_con(&e);
        let avisos = app.world().resource::<ProjectsScreenRes>().notices();
        assert_eq!(avisos.len(), 1);
        assert_eq!(avisos[0].level, Level::Warning);
    }
}
