//! Resolución de la carpeta de proyectos al ARRANCAR (escritorio).
//!
//! `project-store` decide (`resolve_root`) pero no conoce el sistema: las
//! carpetas del SO se las da el cliente con `dirs` en un [`PlatformDirs`]. Lo
//! que sale de aquí es el ESTADO que la pantalla de proyectos pinta; el
//! cliente nunca crea una raíz distinta de la que el usuario configuró.
//!
//! Regla de fondo (PM-LOC-4): si la carpeta guardada ya no está (un USB
//! desconectado), NO se cae en silencio a la de por defecto. Se muestra
//! «No se encuentra tu carpeta de proyectos» y decide el usuario: reintentar,
//! elegir otra o usar la de por defecto. La pantalla es de F4 (T18.5); aquí vive
//! el estado y su lógica.

use project_store::root::{
    config_dir_for_settings, default_projects_dir, resolve_root_checked, PlatformDirs, RootError,
    RootResolution,
};
use project_store::settings::load_settings;
use project_store::StdVfs;
use std::path::PathBuf;

/// Lo que el arranque sabe de la carpeta de proyectos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupRoot {
    /// Hay carpeta que usar. `custom` = la eligió el usuario (no la de por defecto).
    Ready { path: PathBuf, custom: bool, warning: Option<String> },
    /// La carpeta elegida ya no existe o no se puede usar. NO se ha creado nada.
    /// `default_dir` es lo que ofrecería «Usar la de por defecto».
    Unavailable { path: PathBuf, reason: String, default_dir: Option<PathBuf> },
    /// El sistema no dice dónde guardar los datos y el usuario no eligió carpeta.
    NoDataDir { message: String },
}

/// Las carpetas del sistema, tal como las da el SO.
pub fn platform_dirs() -> PlatformDirs {
    PlatformDirs {
        data_dir: dirs::data_dir(),
        config_dir: dirs::config_dir(),
        document_dir: dirs::document_dir(),
    }
}

/// Decide la carpeta de proyectos. Solo LEE `config.json` (no lo crea ni lo
/// toca) y no crea ninguna carpeta de proyectos.
pub fn resolve_startup_root(dirs: &PlatformDirs) -> StartupRoot {
    resolve_startup_root_in(dirs, &install_dir())
}

/// Como [`resolve_startup_root`] con la carpeta de instalación inyectable (para probarla).
/// Revalida la carpeta de `config.json` con las reglas de instalación (S3, INV-8).
pub fn resolve_startup_root_in(dirs: &PlatformDirs, install_dir: &std::path::Path) -> StartupRoot {
    let (settings, warning) = match config_dir_for_settings(dirs) {
        Some(config_dir) => {
            // Una carpeta de configuración inexistente se lee como «sin ajustes».
            match project_store::block_on::block_on(load_settings(&StdVfs::new(config_dir))) {
                Ok(loaded) => (loaded.settings, loaded.warning),
                Err(_) => (Default::default(), None),
            }
        }
        None => (Default::default(), None),
    };
    match resolve_root_checked(&settings, dirs, install_dir) {
        Ok(RootResolution::Default(path)) => StartupRoot::Ready { path, custom: false, warning },
        Ok(RootResolution::Custom(path)) => StartupRoot::Ready { path, custom: true, warning },
        Ok(RootResolution::Unavailable { path, reason }) => {
            StartupRoot::Unavailable { path, reason, default_dir: default_projects_dir(dirs).ok() }
        }
        Err(e @ RootError::NoDataDir) => StartupRoot::NoDataDir { message: e.to_string() },
    }
}

/// La carpeta donde está el ejecutable (la «carpeta de instalación»). Vacía si el
/// sistema no la da: entonces ninguna regla de instalación puede dispararse.
pub fn install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_store::settings::AppSettings;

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

    fn escribir_config(e: &Entorno, texto: &str) {
        let dir = e.dirs.config_dir.as_ref().unwrap().join("Origami Patterns");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), texto).unwrap();
    }

    fn por_defecto(e: &Entorno) -> PathBuf {
        e.dirs.data_dir.as_ref().unwrap().join("Origami Patterns").join("proyectos")
    }

    #[test]
    fn sin_config_es_la_carpeta_por_defecto_y_no_se_crea_nada() {
        let e = entorno();
        let r = resolve_startup_root(&e.dirs);
        assert_eq!(r, StartupRoot::Ready { path: por_defecto(&e), custom: false, warning: None });
        assert!(!e.dirs.data_dir.as_ref().unwrap().exists(), "resolver no crea carpetas");
        assert!(!e.dirs.config_dir.as_ref().unwrap().exists());
    }

    #[test]
    fn con_projects_dir_existente_es_custom() {
        let e = entorno();
        let elegida = e._raiz.path().join("mis-proyectos");
        std::fs::create_dir_all(&elegida).unwrap();
        let ajustes = AppSettings { projects_dir: Some(elegida.clone()), ..Default::default() };
        escribir_config(&e, &ajustes.to_json());
        let r = resolve_startup_root(&e.dirs);
        assert_eq!(r, StartupRoot::Ready { path: elegida, custom: true, warning: None });
    }

    /// S3 (INV-8): un `config.json` editado a mano que apunta DENTRO de la instalación
    /// no se acepta al arrancar: pantalla «No se encuentra tu carpeta…» con la causa,
    /// sin crear nada y sin tocar `config.json`.
    #[test]
    fn una_carpeta_dentro_de_la_instalacion_pide_decidir_con_la_causa_y_no_toca_nada() {
        let e = entorno();
        let instalacion = e._raiz.path().join("programa");
        let dentro = instalacion.join("mis-proyectos");
        std::fs::create_dir_all(&dentro).unwrap();
        let ajustes = AppSettings { projects_dir: Some(dentro.clone()), ..Default::default() };
        let json = ajustes.to_json();
        escribir_config(&e, &json);
        let r = resolve_startup_root_in(&e.dirs, &instalacion);
        let StartupRoot::Unavailable { path, reason, default_dir } = r else {
            panic!("se esperaba Unavailable, salió {r:?}")
        };
        assert_eq!(path, dentro);
        assert!(reason.contains("instalación"), "la causa: {reason}");
        assert_eq!(default_dir, Some(por_defecto(&e)));
        assert_eq!(std::fs::read_dir(&dentro).unwrap().count(), 0, "no se creó nada dentro");
        assert!(!e.dirs.data_dir.as_ref().unwrap().exists(), "ni otra raíz");
        let cfg = e.dirs.config_dir.as_ref().unwrap().join("Origami Patterns/config.json");
        assert_eq!(std::fs::read_to_string(cfg).unwrap(), json, "config.json intacto");
    }

    #[test]
    fn una_carpeta_fuera_de_la_instalacion_arranca_como_siempre() {
        let e = entorno();
        let instalacion = e._raiz.path().join("programa");
        std::fs::create_dir_all(&instalacion).unwrap();
        let elegida = e._raiz.path().join("mis-proyectos");
        std::fs::create_dir_all(&elegida).unwrap();
        let ajustes = AppSettings { projects_dir: Some(elegida.clone()), ..Default::default() };
        escribir_config(&e, &ajustes.to_json());
        assert_eq!(
            resolve_startup_root_in(&e.dirs, &instalacion),
            StartupRoot::Ready { path: elegida, custom: true, warning: None }
        );
    }
    #[test]
    fn una_carpeta_inaccesible_pide_decidir_y_no_crea_otra_raiz() {
        let e = entorno();
        let ida = e._raiz.path().join("usb-desconectado");
        let ajustes = AppSettings { projects_dir: Some(ida.clone()), ..Default::default() };
        let json = ajustes.to_json();
        escribir_config(&e, &json);
        let r = resolve_startup_root(&e.dirs);
        let StartupRoot::Unavailable { path, reason, default_dir } = r else {
            panic!("se esperaba Unavailable, salió {r:?}")
        };
        assert_eq!(path, ida);
        assert!(!reason.is_empty());
        assert_eq!(default_dir, Some(por_defecto(&e)), "lo que ofrecería «Usar la de por defecto»");
        // NUNCA otra raíz, ni la elegida resucitada ni la de por defecto.
        assert!(!ida.exists());
        assert!(!por_defecto(&e).exists());
        assert!(!e.dirs.data_dir.as_ref().unwrap().exists());
        // Y la configuración anterior sigue intacta.
        let cfg = e.dirs.config_dir.as_ref().unwrap().join("Origami Patterns/config.json");
        assert_eq!(std::fs::read_to_string(cfg).unwrap(), json);
    }

    #[test]
    fn sin_carpeta_de_datos_ni_ajuste_es_un_estado_claro() {
        let mut e = entorno();
        e.dirs.data_dir = None;
        let r = resolve_startup_root(&e.dirs);
        let StartupRoot::NoDataDir { message } = r else { panic!("NoDataDir, salió {r:?}") };
        assert!(message.contains("carpeta"));
    }

    #[test]
    fn un_config_corrupto_arranca_por_defecto_con_aviso_y_no_se_sobrescribe() {
        let e = entorno();
        escribir_config(&e, "{ esto no es json");
        let r = resolve_startup_root(&e.dirs);
        let StartupRoot::Ready { path, custom, warning } = r else { panic!("Ready, salió {r:?}") };
        assert_eq!((path, custom), (por_defecto(&e), false));
        assert!(warning.is_some());
        let cfg = e.dirs.config_dir.as_ref().unwrap().join("Origami Patterns/config.json");
        assert_eq!(std::fs::read_to_string(cfg).unwrap(), "{ esto no es json");
    }

    #[test]
    fn platform_dirs_pregunta_al_sistema() {
        // En CI sin HOME alguna puede faltar; lo que se exige es no hacer panic y
        // que, si hay datos, la raíz por defecto cuelgue de ellos.
        let d = platform_dirs();
        if let Some(data) = &d.data_dir {
            assert!(default_projects_dir(&d).unwrap().starts_with(data));
        }
    }
}
