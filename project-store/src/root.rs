//! Dónde vive la carpeta de proyectos en escritorio: resolución al arrancar y
//! validación de una carpeta nueva que elige el usuario.
//!
//! Toca el disco (existencia, escritura, `canonicalize`), así que solo existe
//! fuera de wasm32. Las carpetas del sistema (`data_dir`, `config_dir`,
//! `document_dir`) las da el CLIENTE con la crate `dirs`; aquí llegan en
//! [`PlatformDirs`], y por eso `project-store` no depende de `dirs`.
//!
//! Dos reglas de fondo:
//! - NUNCA se crea una raíz «de repuesto» en silencio: si la carpeta guardada
//!   ya no está (un USB desconectado), se devuelve `Unavailable` y es el
//!   usuario quien decide.
//! - NUNCA la carpeta de instalación: no es escribible sin administrador y se
//!   borra al desinstalar o actualizar.

use crate::settings::AppSettings;
use std::path::{Path, PathBuf};

/// Carpeta de la aplicación dentro de las carpetas del sistema.
pub const APP_DIR: &str = "Origami Patterns";
/// Subcarpeta de proyectos dentro de la de datos de la aplicación.
pub const PROJECTS_SUBDIR: &str = "proyectos";

/// Las carpetas del sistema que sabe dar el sistema operativo (`None` si no).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlatformDirs {
    pub data_dir: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
    pub document_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootError {
    /// El sistema no sabe dónde guardar los datos de la aplicación.
    NoDataDir,
}

impl std::fmt::Display for RootError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RootError::NoDataDir => write!(
                f,
                "No se encuentra la carpeta de datos de la aplicación en este sistema. \
                 Elige una carpeta para tus proyectos."
            ),
        }
    }
}

impl std::error::Error for RootError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootResolution {
    /// La de por defecto (`<datos>/Origami Patterns/proyectos`); `init` la crea.
    Default(PathBuf),
    /// La elegida por el usuario, que existe y se puede escribir.
    Custom(PathBuf),
    /// La elegida ya no existe o no se puede usar: hay que preguntar.
    Unavailable { path: PathBuf, reason: String },
}

/// `<datos>/Origami Patterns/proyectos`.
pub fn default_projects_dir(dirs: &PlatformDirs) -> Result<PathBuf, RootError> {
    let data = dirs.data_dir.as_ref().ok_or(RootError::NoDataDir)?;
    Ok(data.join(APP_DIR).join(PROJECTS_SUBDIR))
}

/// Carpeta donde va `config.json`: `<config>/Origami Patterns`.
pub fn config_dir_for_settings(dirs: &PlatformDirs) -> Option<PathBuf> {
    dirs.config_dir.as_ref().map(|c| c.join(APP_DIR))
}

/// Nombre del archivo con el que se prueba si una carpeta admite escritura.
/// Termina en `.tmp`: si algún día queda uno, el barrido de `init` lo borra.
pub(crate) fn write_probe_path(dir: &Path) -> PathBuf {
    dir.join(format!(".origami-prueba-{}.tmp", std::process::id()))
}

/// ¿Se puede crear (y borrar) un archivo en `dir`?
fn check_writable(dir: &Path) -> Result<(), String> {
    let probe = write_probe_path(dir);
    let created = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe);
    match created {
        Ok(file) => {
            drop(file);
            std::fs::remove_file(&probe).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Decide qué carpeta usar al arrancar. No crea NADA.
pub fn resolve_root(
    settings: &AppSettings,
    dirs: &PlatformDirs,
) -> Result<RootResolution, RootError> {
    let Some(chosen) = &settings.projects_dir else {
        return Ok(RootResolution::Default(default_projects_dir(dirs)?));
    };
    // La carpeta ELEGIDA se comprueba tal cual; si falla, no hay plan B en silencio.
    let usable = match std::fs::metadata(chosen) {
        Ok(m) if m.is_dir() => {
            check_writable(chosen).map_err(|e| format!("no se puede escribir en ella ({e})"))
        }
        Ok(_) => Err("la ruta guardada no es una carpeta".to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err("la carpeta ya no existe (¿una unidad desconectada?)".to_string())
        }
        Err(e) => Err(format!("no se puede acceder a ella ({e})")),
    };
    Ok(match usable {
        Ok(()) => RootResolution::Custom(chosen.clone()),
        Err(reason) => RootResolution::Unavailable { path: chosen.clone(), reason },
    })
}

/// Como [`resolve_root`], pero revalida la carpeta ELEGIDA con las reglas de
/// `validate_projects_dir` que no dependen de «la carpeta actual» (INV-8): un
/// `config.json` editado a mano que apunta dentro de la instalación se rechaza al
/// arrancar igual que se rechazaría en el selector. Una carpeta rechazada es
/// `Unavailable` con la causa; no se crea, ni se mueve, ni se borra nada.
pub fn resolve_root_checked(
    settings: &AppSettings,
    dirs: &PlatformDirs,
    install_dir: &Path,
) -> Result<RootResolution, RootError> {
    let resolution = resolve_root(settings, dirs)?;
    if let RootResolution::Custom(path) = &resolution {
        if let Err(rejection) = validate_core(path, None, install_dir, is_network_path) {
            return Ok(RootResolution::Unavailable {
                path: path.clone(),
                reason: rejection.to_string(),
            });
        }
    }
    Ok(resolution)
}

/// Por qué una carpeta candidata no sirve (mensajes en español para la UI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathRejection {
    Invalid(String),
    NotADirectory,
    InsideInstallDir,
    /// Es la carpeta actual de proyectos o está dentro de ella.
    InsideCurrentRoot,
    /// Contiene la carpeta actual: copiar sería recursivo.
    ContainsCurrentRoot,
    NotWritable(String),
}

impl std::fmt::Display for PathRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PathRejection::Invalid(why) => write!(f, "La ruta no es válida: {why}."),
            PathRejection::NotADirectory => write!(f, "Esa ruta no es una carpeta."),
            PathRejection::InsideInstallDir => write!(
                f,
                "No puedes guardar tus proyectos dentro de la carpeta de instalación: se \
                 borraría al actualizar o desinstalar."
            ),
            PathRejection::InsideCurrentRoot => {
                write!(f, "Esa carpeta es la actual o está dentro de ella.")
            }
            PathRejection::ContainsCurrentRoot => {
                write!(f, "Esa carpeta contiene a la actual; elige una que esté fuera.")
            }
            PathRejection::NotWritable(why) => {
                write!(f, "No se puede escribir en esa carpeta ({why}).")
            }
        }
    }
}

impl std::error::Error for PathRejection {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathWarning {
    /// Unidad de red: los bloqueos de archivo pueden no ser fiables.
    NetworkDrive,
}

/// Una carpeta aceptada, con sus advertencias (que no la rechazan).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathVerdict {
    pub warnings: Vec<PathWarning>,
}

/// ¿Es una ruta de red (UNC de Windows)? Las letras de unidad mapeadas no se
/// distinguen sin llamar al sistema (`GetDriveType`): limitación conocida.
pub fn is_network_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.starts_with(r"\\?\UNC\")
        || (text.starts_with(r"\\") && !text.starts_with(r"\\?\") && !text.starts_with(r"\\.\"))
}

/// Valida una carpeta que el usuario propone para sus proyectos.
pub fn validate_projects_dir(
    candidate: &Path,
    current_root: &Path,
    install_dir: &Path,
) -> Result<PathVerdict, PathRejection> {
    validate_with(candidate, current_root, install_dir, is_network_path)
}

/// Como `validate_projects_dir` con la detección de red inyectable (para probarla).
pub(crate) fn validate_with(
    candidate: &Path,
    current_root: &Path,
    install_dir: &Path,
    is_network: impl Fn(&Path) -> bool,
) -> Result<PathVerdict, PathRejection> {
    validate_core(candidate, Some(current_root), install_dir, is_network)
}

/// El cuerpo común. Sin `current_root` (la carpeta ya ELEGIDA, al arrancar) solo
/// rigen las reglas que no dependen de «la carpeta actual».
fn validate_core(
    candidate: &Path,
    current_root: Option<&Path>,
    install_dir: &Path,
    is_network: impl Fn(&Path) -> bool,
) -> Result<PathVerdict, PathRejection> {
    use std::io::ErrorKind;

    if candidate.as_os_str().is_empty() {
        return Err(PathRejection::Invalid("está vacía".to_string()));
    }
    if candidate.to_string_lossy().contains('\0') {
        return Err(PathRejection::Invalid("contiene un carácter nulo".to_string()));
    }
    let absolute = std::path::absolute(candidate)
        .map_err(|e| PathRejection::Invalid(format!("no se puede completar la ruta: {e}")))?;

    // El ancestro más cercano que EXISTE (sin crear nada) y lo que falta debajo.
    let mut existing = absolute.clone();
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    loop {
        match std::fs::metadata(&existing) {
            Ok(m) => {
                if !m.is_dir() {
                    return Err(PathRejection::NotADirectory);
                }
                break;
            }
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                // Un archivo en medio (`f.txt/sub`) hace saltar aquí también: se
                // sigue subiendo hasta ese archivo y se rechaza arriba.
                let (Some(name), Some(parent)) = (existing.file_name(), existing.parent()) else {
                    return Err(PathRejection::Invalid(
                        "no existe ninguna carpeta superior".to_string(),
                    ));
                };
                missing.push(name.to_os_string());
                existing = parent.to_path_buf();
            }
            Err(e) => return Err(PathRejection::Invalid(format!("no se puede acceder: {e}"))),
        }
    }
    let mut resolved = existing
        .canonicalize()
        .map_err(|e| PathRejection::Invalid(format!("no se puede resolver la ruta: {e}")))?;
    for name in missing.iter().rev() {
        resolved.push(name);
    }

    // Comparación por COMPONENTES sobre rutas canónicas: `app2` no está dentro
    // de `app`, y `app/../app/x` sí lo está.
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let install = canon(install_dir);
    let root = current_root.map(canon);
    // Sin carpeta de instalación conocida (ruta vacía) no hay regla que aplicar:
    // una ruta vacía es prefijo de TODAS.
    if !install_dir.as_os_str().is_empty() && resolved.starts_with(&install) {
        return Err(PathRejection::InsideInstallDir);
    }
    if root.as_ref().is_some_and(|root| resolved.starts_with(root)) {
        return Err(PathRejection::InsideCurrentRoot);
    }
    if root.as_ref().is_some_and(|root| root.starts_with(&resolved)) {
        return Err(PathRejection::ContainsCurrentRoot);
    }
    // Si la carpeta aún no existe, lo que importa es poder crearla: se prueba
    // en el ancestro que sí existe.
    check_writable(&existing).map_err(PathRejection::NotWritable)?;

    let mut verdict = PathVerdict::default();
    if is_network(&resolved) {
        verdict.warnings.push(PathWarning::NetworkDrive);
    }
    Ok(verdict)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;
    use std::fs;

    fn settings(dir: Option<&Path>) -> AppSettings {
        AppSettings { projects_dir: dir.map(Path::to_path_buf), ..Default::default() }
    }

    fn dirs_with_data(data: &Path) -> PlatformDirs {
        PlatformDirs { data_dir: Some(data.to_path_buf()), ..Default::default() }
    }

    fn count(dir: &Path) -> usize {
        fs::read_dir(dir).unwrap().count()
    }

    // ------------------------------------------------------ resolve_root

    #[test]
    fn sin_ajuste_es_la_de_datos_de_la_app_y_no_se_crea() {
        let t = tempfile::tempdir().unwrap();
        let r = resolve_root(&settings(None), &dirs_with_data(t.path())).unwrap();
        let esperada = t.path().join("Origami Patterns").join("proyectos");
        assert_eq!(r, RootResolution::Default(esperada.clone()));
        assert_eq!(default_projects_dir(&dirs_with_data(t.path())), Ok(esperada));
        assert_eq!(count(t.path()), 0, "resolver no crea carpetas");
    }

    #[test]
    fn sin_carpeta_de_datos_es_un_error_claro() {
        let r = resolve_root(&settings(None), &PlatformDirs::default());
        assert_eq!(r, Err(RootError::NoDataDir));
        assert!(RootError::NoDataDir.to_string().contains("Elige una carpeta"));
    }

    #[test]
    fn la_config_va_en_la_carpeta_de_config_de_la_app() {
        let d = PlatformDirs { config_dir: Some(PathBuf::from("/cfg")), ..Default::default() };
        assert_eq!(config_dir_for_settings(&d), Some(Path::new("/cfg").join("Origami Patterns")));
        assert_eq!(config_dir_for_settings(&PlatformDirs::default()), None);
    }

    #[test]
    fn una_ruta_guardada_que_existe_y_se_escribe_es_custom() {
        let t = tempfile::tempdir().unwrap();
        let mia = t.path().join("mis proyectos");
        fs::create_dir(&mia).unwrap();
        let r = resolve_root(&settings(Some(&mia)), &dirs_with_data(t.path())).unwrap();
        assert_eq!(r, RootResolution::Custom(mia.clone()));
        assert_eq!(count(&mia), 0, "la prueba de escritura no deja rastro");
    }

    /// PM-LOC-4: la ruta guardada ya no está ⇒ `Unavailable`. NUNCA se crea ni
    /// esa carpeta ni la de por defecto.
    #[test]
    fn una_ruta_guardada_inexistente_es_unavailable_y_no_se_crea_nada() {
        let t = tempfile::tempdir().unwrap();
        let datos = t.path().join("datos");
        fs::create_dir(&datos).unwrap();
        let usb = t.path().join("USB-desconectado").join("proyectos");
        let r = resolve_root(&settings(Some(&usb)), &dirs_with_data(&datos)).unwrap();
        let RootResolution::Unavailable { path, reason } = r else { panic!("{r:?}") };
        assert_eq!(path, usb);
        assert!(reason.contains("no existe"), "{reason}");
        assert!(!usb.exists() && !usb.parent().unwrap().exists());
        assert_eq!(count(&datos), 0, "no se creó la raíz por defecto");
    }

    // ------------------------------------------- S3: revalidar al arrancar

    #[test]
    fn una_carpeta_guardada_dentro_de_la_instalacion_se_rechaza_al_arrancar() {
        let t = tempfile::tempdir().unwrap();
        let instalacion = t.path().join("programa");
        let dentro = instalacion.join("mis-proyectos");
        fs::create_dir_all(&dentro).unwrap();
        let datos = t.path().join("datos");
        let r =
            resolve_root_checked(&settings(Some(&dentro)), &dirs_with_data(&datos), &instalacion)
                .unwrap();
        let RootResolution::Unavailable { path, reason } = r else { panic!("{r:?}") };
        assert_eq!(path, dentro);
        assert!(reason.contains("instalación"), "{reason}");
        assert_eq!(count(&dentro), 0, "no se tocó nada");
        assert!(!datos.exists(), "ni se creó otra raíz");
    }

    #[test]
    fn la_propia_carpeta_de_instalacion_tambien_se_rechaza() {
        let t = tempfile::tempdir().unwrap();
        let instalacion = t.path().join("programa");
        fs::create_dir_all(&instalacion).unwrap();
        let r = resolve_root_checked(
            &settings(Some(&instalacion)),
            &dirs_with_data(t.path()),
            &instalacion,
        )
        .unwrap();
        assert!(matches!(r, RootResolution::Unavailable { .. }), "{r:?}");
    }

    #[test]
    fn una_carpeta_valida_fuera_de_la_instalacion_sigue_siendo_custom() {
        let t = tempfile::tempdir().unwrap();
        let instalacion = t.path().join("programa");
        // `programa2` NO está dentro de `programa` (se compara por componentes).
        let hermana = t.path().join("programa2");
        fs::create_dir_all(&instalacion).unwrap();
        fs::create_dir_all(&hermana).unwrap();
        let r = resolve_root_checked(
            &settings(Some(&hermana)),
            &dirs_with_data(t.path()),
            &instalacion,
        )
        .unwrap();
        assert_eq!(r, RootResolution::Custom(hermana));
    }

    #[test]
    fn sin_carpeta_de_instalacion_conocida_no_se_rechaza_nada_por_ella() {
        let t = tempfile::tempdir().unwrap();
        let mia = t.path().join("mis proyectos");
        fs::create_dir(&mia).unwrap();
        let r =
            resolve_root_checked(&settings(Some(&mia)), &dirs_with_data(t.path()), Path::new(""))
                .unwrap();
        assert_eq!(r, RootResolution::Custom(mia));
    }
    #[test]
    fn sin_ajuste_o_con_ruta_ausente_se_comporta_como_resolve_root() {
        let t = tempfile::tempdir().unwrap();
        let instalacion = t.path().join("programa");
        let sin = resolve_root_checked(&settings(None), &dirs_with_data(t.path()), &instalacion);
        assert_eq!(sin, resolve_root(&settings(None), &dirs_with_data(t.path())));
        let usb = t.path().join("usb");
        let ausente =
            resolve_root_checked(&settings(Some(&usb)), &dirs_with_data(t.path()), &instalacion);
        assert_eq!(ausente, resolve_root(&settings(Some(&usb)), &dirs_with_data(t.path())));
    }
    #[test]
    fn una_ruta_guardada_que_es_un_archivo_es_unavailable() {
        let t = tempfile::tempdir().unwrap();
        let archivo = t.path().join("archivo.txt");
        fs::write(&archivo, b"x").unwrap();
        let r = resolve_root(&settings(Some(&archivo)), &dirs_with_data(t.path())).unwrap();
        let RootResolution::Unavailable { reason, .. } = r else { panic!("{r:?}") };
        assert!(reason.contains("no es una carpeta"), "{reason}");
    }

    #[test]
    fn una_ruta_guardada_no_escribible_es_unavailable() {
        let t = tempfile::tempdir().unwrap();
        let mia = t.path().join("solo-lectura");
        fs::create_dir(&mia).unwrap();
        // Un DIRECTORIO con el nombre de la prueba impide crear ese archivo:
        // la carpeta se comporta como no escribible en cualquier sistema.
        fs::create_dir(write_probe_path(&mia)).unwrap();
        let r = resolve_root(&settings(Some(&mia)), &dirs_with_data(t.path())).unwrap();
        let RootResolution::Unavailable { path, reason } = r else { panic!("{r:?}") };
        assert_eq!(path, mia);
        assert!(reason.contains("escribir"), "{reason}");
    }

    /// Aunque no haya carpeta de datos, una ruta guardada se resuelve sola.
    #[test]
    fn una_ruta_guardada_no_necesita_la_carpeta_de_datos() {
        let t = tempfile::tempdir().unwrap();
        let r = resolve_root(&settings(Some(t.path())), &PlatformDirs::default()).unwrap();
        assert_eq!(r, RootResolution::Custom(t.path().to_path_buf()));
    }

    // ------------------------------------------------ validate_projects_dir

    /// Un escenario: `<t>/app` (instalación), `<t>/datos/proyectos` (raíz actual).
    struct Escenario {
        t: tempfile::TempDir,
        install: PathBuf,
        root: PathBuf,
    }

    fn escenario() -> Escenario {
        let t = tempfile::tempdir().unwrap();
        let install = t.path().join("app");
        let root = t.path().join("datos").join("proyectos");
        fs::create_dir_all(&install).unwrap();
        fs::create_dir_all(&root).unwrap();
        Escenario { t, install, root }
    }

    impl Escenario {
        fn validar(&self, candidata: &Path) -> Result<PathVerdict, PathRejection> {
            validate_projects_dir(candidata, &self.root, &self.install)
        }
    }

    #[test]
    fn acepta_una_carpeta_vacia() {
        let e = escenario();
        let nueva = e.t.path().join("Documentos");
        fs::create_dir(&nueva).unwrap();
        assert_eq!(e.validar(&nueva), Ok(PathVerdict::default()));
    }

    #[test]
    fn acepta_una_carpeta_que_ya_tiene_proyectos() {
        let e = escenario();
        let otra = e.t.path().join("OtraMaquina");
        fs::create_dir_all(otra.join("00000000-0000-4000-8000-000000000001")).unwrap();
        fs::write(otra.join("00000000-0000-4000-8000-000000000001").join("project.origami"), b"{}")
            .unwrap();
        assert!(e.validar(&otra).is_ok());
    }

    /// «Existe o se puede crear»: una carpeta que aún no existe se acepta si
    /// se podría crear, y validar NO la crea.
    #[test]
    fn acepta_una_carpeta_nueva_sin_crearla() {
        let e = escenario();
        let nueva = e.t.path().join("nuevo").join("Origami Patterns");
        assert!(e.validar(&nueva).is_ok());
        assert!(!nueva.exists() && !e.t.path().join("nuevo").exists(), "validar no crea nada");
    }

    #[test]
    fn rechaza_una_ruta_con_nul_o_vacia() {
        let e = escenario();
        let con_nul = e.t.path().join("mal\0nombre");
        // El motivo importa: el usuario lo lee en pantalla.
        assert!(
            matches!(e.validar(&con_nul), Err(PathRejection::Invalid(m)) if m.contains("nulo"))
        );
        assert!(
            matches!(e.validar(Path::new("")), Err(PathRejection::Invalid(m)) if m.contains("vacía"))
        );
    }

    #[test]
    fn rechaza_un_archivo_o_algo_bajo_un_archivo() {
        let e = escenario();
        let archivo = e.t.path().join("f.txt");
        fs::write(&archivo, b"x").unwrap();
        assert_eq!(e.validar(&archivo), Err(PathRejection::NotADirectory));
        assert_eq!(e.validar(&archivo.join("sub")), Err(PathRejection::NotADirectory));
    }

    #[test]
    fn rechaza_dentro_de_la_instalacion_por_componentes() {
        let e = escenario();
        assert_eq!(e.validar(&e.install), Err(PathRejection::InsideInstallDir), "ella misma");
        let dentro = e.install.join("datos");
        fs::create_dir(&dentro).unwrap();
        assert_eq!(e.validar(&dentro), Err(PathRejection::InsideInstallDir));
        // Una que aún no existe pero cuelga de la instalación también.
        assert_eq!(
            e.validar(&e.install.join("nueva").join("x")),
            Err(PathRejection::InsideInstallDir)
        );
        // `app2` empieza con el MISMO TEXTO que `app` pero no está dentro:
        // se compara por componentes, no por prefijo de texto.
        let hermana = e.t.path().join("app2");
        fs::create_dir(&hermana).unwrap();
        assert!(e.validar(&hermana).is_ok(), "app2 no está dentro de app");
    }

    /// Una ruta con `..` que sale de la instalación por otro lado no la burla.
    #[test]
    fn el_canonicalize_desenmascara_los_puntos_punto() {
        let e = escenario();
        let truco = e.t.path().join("app").join("..").join("app").join("dentro");
        fs::create_dir(e.install.join("dentro")).unwrap();
        assert_eq!(e.validar(&truco), Err(PathRejection::InsideInstallDir));
    }

    #[test]
    fn rechaza_la_raiz_actual_y_lo_que_hay_dentro_de_ella() {
        let e = escenario();
        assert_eq!(e.validar(&e.root), Err(PathRejection::InsideCurrentRoot), "la misma");
        let dentro = e.root.join("sub");
        fs::create_dir(&dentro).unwrap();
        assert_eq!(e.validar(&dentro), Err(PathRejection::InsideCurrentRoot));
        // `proyectos2` hermana: no está dentro.
        let hermana = e.root.parent().unwrap().join("proyectos2");
        fs::create_dir(&hermana).unwrap();
        assert!(e.validar(&hermana).is_ok());
    }

    #[test]
    fn rechaza_una_carpeta_que_contiene_a_la_raiz_actual() {
        let e = escenario();
        let datos = e.root.parent().unwrap().to_path_buf();
        assert_eq!(e.validar(&datos), Err(PathRejection::ContainsCurrentRoot));
        assert_eq!(e.validar(e.t.path()), Err(PathRejection::ContainsCurrentRoot));
    }

    #[test]
    fn rechaza_una_carpeta_no_escribible() {
        let e = escenario();
        let mala = e.t.path().join("solo-lectura");
        fs::create_dir(&mala).unwrap();
        fs::create_dir(write_probe_path(&mala)).unwrap(); // impide la prueba de escritura
        let r = e.validar(&mala);
        assert!(matches!(r, Err(PathRejection::NotWritable(_))), "{r:?}");
        // También si es una carpeta nueva cuyo padre no admite escritura.
        let hija = mala.join("nueva");
        assert!(matches!(e.validar(&hija), Err(PathRejection::NotWritable(_))));
    }

    #[test]
    fn la_prueba_de_escritura_no_deja_rastro() {
        let e = escenario();
        let nueva = e.t.path().join("limpia");
        fs::create_dir(&nueva).unwrap();
        e.validar(&nueva).unwrap();
        assert_eq!(count(&nueva), 0);
    }

    #[test]
    fn una_unidad_de_red_se_advierte_pero_no_se_rechaza() {
        let e = escenario();
        let nueva = e.t.path().join("red");
        fs::create_dir(&nueva).unwrap();
        let v = validate_with(&nueva, &e.root, &e.install, |_| true).unwrap();
        assert_eq!(v.warnings, vec![PathWarning::NetworkDrive]);
        let v = validate_with(&nueva, &e.root, &e.install, |_| false).unwrap();
        assert!(v.warnings.is_empty());
    }

    #[test]
    fn detecta_rutas_unc_de_windows() {
        for red in [r"\\servidor\recurso\proyectos", r"\\?\UNC\servidor\recurso"] {
            assert!(is_network_path(Path::new(red)), "{red}");
        }
        for local in [r"C:\Users\ana", r"\\?\C:\Users\ana", r"\\.\C:\x", "/home/ana", "relativa"] {
            assert!(!is_network_path(Path::new(local)), "{local}");
        }
    }

    #[test]
    fn los_mensajes_estan_en_castellano() {
        for r in [
            PathRejection::Invalid("x".into()),
            PathRejection::NotADirectory,
            PathRejection::InsideInstallDir,
            PathRejection::InsideCurrentRoot,
            PathRejection::ContainsCurrentRoot,
            PathRejection::NotWritable("x".into()),
        ] {
            assert!(r.to_string().chars().count() > 15, "{r:?}");
        }
        assert!(PathRejection::InsideInstallDir.to_string().contains("instalación"));
    }
}
