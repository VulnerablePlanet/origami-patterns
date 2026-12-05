//! Preparar el paquete verificado en disco (change `actualizacion-automatica`, lote 3). Solo
//! escritorio. Aqui solo se ESCRIBE y se limpia: lanzar el instalador o renombrar el AppImage es
//! del lote 4, despues de que `app.run()` haya vuelto.
//!
//! Regla comun: lo que se escribe NUNCA aparece con su nombre definitivo a medias. Se escribe con
//! otro nombre en la MISMA carpeta (mismo sistema de archivos) y se renombra, o se borra si algo
//! falla.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use bevy::log::debug;
use minisign_verify::PublicKey;

use super::signature::{Proof, SigError, VerifiedPackage};

/// Carpeta, dentro de la temporal del sistema, donde se deja el instalador NSIS.
pub const NSIS_DIR: &str = "origami-patterns-update";

/// Por que no se pudo preparar el paquete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageError {
    /// Fallo de entrada/salida (texto del sistema; los `io::Error` no se comparan).
    Io(String),
    /// Lo escrito no verifica al releerlo del disco.
    Verify(SigError),
    /// El destino no es lo que se esperaba (p. ej. un archivo donde va la carpeta).
    Unsafe(String),
}

fn io_err(what: &str, e: &io::Error) -> StageError {
    StageError::Io(format!("{what}: {e}"))
}

/// El sistema de archivos que necesita preparar un paquete, MINIMO para poder inyectar un fallo
/// en el punto exacto (escribir a medias, leer algo distinto).
pub trait StageFs {
    /// Crea `path` NUEVO (no pisa nada ni sigue un enlace), escribe todo, le pone `mode` si se da
    /// (solo unix) y lo sincroniza a disco.
    fn write_new(&self, path: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()>;
    /// Lee el archivo entero (el re-verificado se hace sobre lo que HAY en disco).
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    /// Borra un archivo (o un enlace, sin seguirlo).
    fn remove_file(&self, path: &Path) -> io::Result<()>;
}

/// El sistema de archivos real.
pub struct RealFs;

impl StageFs for RealFs {
    fn write_new(&self, path: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
        // `create_new` = O_EXCL: falla si ya hay algo y NO sigue un enlace simbolico plantado.
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(bytes)?;
        #[cfg(unix)]
        if let Some(mode) = mode {
            use std::os::unix::fs::PermissionsExt;
            // Tras crear, no en `open`: el `umask` recortaria el modo del original.
            file.set_permissions(fs::Permissions::from_mode(mode & 0o777))?;
        }
        #[cfg(not(unix))]
        let _ = mode;
        file.sync_all()
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }
}

/// Borra `path` si existe; que no exista no es un error.
fn remove_if_exists(fs: &dyn StageFs, path: &Path) -> io::Result<()> {
    match fs.remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Quita `path` si es un enlace simbolico, SIN seguirlo (en Windows un enlace a carpeta se borra
/// con `remove_dir`).
fn remove_link(path: &Path) -> io::Result<()> {
    fs::remove_file(path).or_else(|_| fs::remove_dir(path))
}

/// `.<nombre>.update.part` en la MISMA carpeta que el AppImage (mismo sistema de archivos: el
/// `rename` posterior es atomico). Puro.
pub fn part_path(appimage: &Path) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(appimage.file_name().unwrap_or_default());
    name.push(".update.part");
    appimage.with_file_name(name)
}

/// `origami-patterns-<X.Y.Z>-setup.exe`. El nombre sale de la `Version` VERIFICADA (tres numeros):
/// ni la URL ni el manifiesto aportan una sola letra, asi que no hay nombre que escape de la carpeta.
pub fn nsis_file_name(version: crate::update_check::version::Version) -> String {
    format!("origami-patterns-{}.{}.{}-setup.exe", version.major, version.minor, version.patch)
}

/// El instalador NSIS ya escrito.
#[derive(Debug, Clone)]
pub struct StagedNsis {
    pub path: PathBuf,
    proof: Proof,
}

impl StagedNsis {
    /// Para re-verificar el archivo justo antes de lanzarlo (4.5).
    pub fn proof(&self) -> &Proof {
        &self.proof
    }
}

/// Escribe el instalador verificado en `<temp_root>/origami-patterns-update/<nombre>`.
///
/// Solo acepta un [`VerifiedPackage`]: los bytes que no verificaron no tienen forma de llegar aqui.
/// Se escribe `<nombre>.tmp` en la misma carpeta y se renombra al nombre definitivo; si algo falla
/// se borra el temporal, de modo que NUNCA queda un `setup.exe` parcial. Un resto previo (del mismo
/// nombre o su `.tmp`) se sustituye. La temporal se inyecta: los tests no tocan la real.
pub fn stage_nsis(
    pkg: &VerifiedPackage,
    temp_root: &Path,
    fs: &dyn StageFs,
) -> Result<StagedNsis, StageError> {
    let dir = temp_root.join(NSIS_DIR);
    prepare_dir(&dir)?;
    let name = nsis_file_name(pkg.version());
    let path = dir.join(&name);
    let tmp = dir.join(format!("{name}.tmp"));

    remove_if_exists(fs, &tmp).map_err(|e| io_err("no se pudo limpiar el temporal previo", &e))?;
    let written = fs
        .write_new(&tmp, pkg.bytes(), None)
        .map_err(|e| io_err("no se pudo escribir el instalador", &e))
        .and_then(|()| {
            remove_if_exists(fs, &path)
                .map_err(|e| io_err("no se pudo sustituir el instalador previo", &e))
        })
        .and_then(|()| {
            std::fs::rename(&tmp, &path).map_err(|e| io_err("no se pudo colocar el instalador", &e))
        });
    if let Err(e) = written {
        // Nada parcial: si el temporal no se pudo borrar, la limpieza del arranque lo recoge.
        let _ = remove_if_exists(fs, &tmp);
        return Err(e);
    }
    Ok(StagedNsis { path, proof: pkg.proof().clone() })
}

/// El AppImage nuevo ya escrito junto al original, a la espera del `rename`.
#[derive(Debug, Clone)]
pub struct StagedAppImage {
    /// `.<nombre>.update.part`, en la misma carpeta.
    pub part: PathBuf,
    /// El archivo que el `rename` sustituira (el `APPIMAGE` actual).
    pub target: PathBuf,
    proof: Proof,
}

impl StagedAppImage {
    /// Para re-verificar el `.part` justo antes del `rename` (4.6).
    pub fn proof(&self) -> &Proof {
        &self.proof
    }
}

/// Prepara `.<nombre>.update.part` junto a `appimage`: misma carpeta (mismo sistema de archivos),
/// con el modo del original, sincronizado a disco y RE-VERIFICADO leyendolo de nuevo.
///
/// El original no se toca en ningun momento: el cambio es el `rename` del lote 4, atomico, asi que
/// no hay estado intermedio que restaurar. Cualquier fallo antes (escribir, releer, verificar)
/// borra el `.part` y devuelve el error.
///
/// El `.part` se crea sin seguir un enlace plantado en su lugar: se borra lo que haya (el enlace
/// mismo, no su destino) y se crea con `create_new`.
pub fn stage_appimage(
    pkg: &VerifiedPackage,
    appimage: &Path,
    keys: &[PublicKey],
    fs: &dyn StageFs,
) -> Result<StagedAppImage, StageError> {
    let mode = original_mode(appimage)?;
    let part = part_path(appimage);
    let staged = write_and_recheck(pkg, &part, mode, keys, fs);
    if staged.is_err() {
        // Si ni el borrado puede, lo recoge la limpieza del arranque.
        let _ = remove_if_exists(fs, &part);
    }
    staged?;
    Ok(StagedAppImage { part, target: appimage.to_path_buf(), proof: pkg.proof().clone() })
}

fn write_and_recheck(
    pkg: &VerifiedPackage,
    part: &Path,
    mode: Option<u32>,
    keys: &[PublicKey],
    fs: &dyn StageFs,
) -> Result<(), StageError> {
    remove_if_exists(fs, part).map_err(|e| io_err("no se pudo limpiar el .part previo", &e))?;
    fs.write_new(part, pkg.bytes(), mode)
        .map_err(|e| io_err("no se pudo escribir el .part", &e))?;
    // Lo que cuenta es lo que HAY en disco, no lo que se creyo escribir.
    let on_disk = fs.read(part).map_err(|e| io_err("no se pudo releer el .part", &e))?;
    pkg.proof().recheck(&on_disk, keys).map_err(StageError::Verify)
}

/// El modo (`rwx`) del AppImage actual; `None` fuera de unix. Si no se puede mirar, el original no
/// esta donde se decia y no hay nada que sustituir: error.
fn original_mode(appimage: &Path) -> Result<Option<u32>, StageError> {
    let meta = fs::metadata(appimage).map_err(|e| io_err("no se pudo mirar el AppImage", &e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Ok(Some(meta.permissions().mode() & 0o777))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        Ok(None)
    }
}

/// Cuanto debe llevar un resto en disco para que la limpieza lo borre. Otra instancia de la app
/// puede estar PREPARANDO una actualizacion justo ahora (escribiendo el `.part` o el instalador, o
/// esperando a cerrar para lanzarlo): lo que se modifico hace poco no es un resto.
pub const LEFTOVER_MIN_AGE: Duration = Duration::from_secs(10 * 60);

/// Lo que hizo la limpieza (informativo: nunca es un error).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CleanupReport {
    /// Restos borrados.
    pub removed: usize,
    /// Restos que se dejan por ser recientes (pueden ser de otra instancia).
    pub kept_recent: usize,
    /// Restos que no se pudieron borrar (p. ej. el instalador sigue en ejecucion en Windows).
    pub failed: usize,
}

/// Limpieza al arrancar: borra los restos de un intento anterior y NADA mas.
///
/// - el `.<nombre>.update.part` del AppImage PROPIO (`appimage`), si lo hay;
/// - los archivos que creo `stage_nsis` dentro de `<temp_root>/origami-patterns-update` (y la
///   carpeta, si queda vacia).
///
/// Nunca toca proyectos, ajustes, cache ni registros, ni se sale de esos dos sitios. Un enlace
/// simbolico se quita SIN seguirlo. Lo reciente (menos de `min_age`) se deja: puede ser de otra
/// instancia que esta preparando una actualizacion. Un fallo al borrar se cuenta y se sigue: en
/// Windows el instalador de la actualizacion que acaba de terminar puede seguir en ejecucion y no
/// dejarse borrar; se borrara en el siguiente arranque. NO devuelve `Result`: nada de esto debe
/// poder impedir que la app arranque.
pub fn cleanup_leftovers(
    appimage: Option<&Path>,
    temp_root: &Path,
    now: SystemTime,
    min_age: Duration,
) -> CleanupReport {
    let mut report = CleanupReport::default();
    if let Some(appimage) = appimage {
        sweep(&part_path(appimage), now, min_age, &mut report);
    }
    let dir = temp_root.join(NSIS_DIR);
    match fs::symlink_metadata(&dir) {
        Ok(meta) if meta.file_type().is_symlink() => sweep(&dir, now, min_age, &mut report),
        Ok(meta) if meta.is_dir() => {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    if is_nsis_leftover(&entry.file_name()) {
                        sweep(&entry.path(), now, min_age, &mut report);
                    }
                }
            }
            // Solo si la propia carpeta tampoco es reciente (otra instancia pudo acabar de
            // crearla) y esta vacia: `remove_dir` falla si no lo esta, y eso esta bien.
            if is_old(&dir, now, min_age) == Some(true) {
                let _ = fs::remove_dir(&dir);
            }
        }
        _ => {}
    }
    report
}

/// La limpieza del arranque, en su propio hilo: la ventana no espera al disco (una temporal enorme o un
/// AppImage en red) y un fallo, sea el que sea, se queda en ese hilo. `None` si no arranco: se limpiara
/// otro dia. Llamarla DESPUES de `InstallFacts::from_system`, cuya sonda crea y borra el mismo `.part`.
pub fn spawn_cleanup(
    appimage: Option<PathBuf>,
    temp_root: PathBuf,
) -> Option<JoinHandle<CleanupReport>> {
    let clean = move || {
        let now = SystemTime::now();
        let report = cleanup_leftovers(appimage.as_deref(), &temp_root, now, LEFTOVER_MIN_AGE);
        if report != CleanupReport::default() {
            debug!("restos de una actualizacion anterior: {report:?}");
        }
        report
    };
    match std::thread::Builder::new().name("update-cleanup".to_string()).spawn(clean) {
        Ok(handle) => Some(handle),
        Err(why) => {
            debug!("no se pudo lanzar la limpieza de restos: {why}");
            None
        }
    }
}

/// Lo que `stage_nsis` deja en su carpeta: el instalador y su temporal.
fn is_nsis_leftover(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(|n| {
        n.starts_with("origami-patterns-") && (n.ends_with("-setup.exe") || n.ends_with(".exe.tmp"))
    })
}

/// `Some(true)` si `path` (sin seguir enlaces) lleva al menos `min_age` sin modificarse. `None` si
/// no se puede saber; un reloj que va por detras de la modificacion cuenta como RECIENTE.
fn is_old(path: &Path, now: SystemTime, min_age: Duration) -> Option<bool> {
    let modified = fs::symlink_metadata(path).ok()?.modified().ok()?;
    Some(now.duration_since(modified).is_ok_and(|age| age >= min_age))
}

/// Borra un resto si es un archivo (o un enlace) viejo; las carpetas no se tocan.
fn sweep(path: &Path, now: SystemTime, min_age: Duration, report: &mut CleanupReport) {
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    let is_link = meta.file_type().is_symlink();
    if meta.is_dir() && !is_link {
        return;
    }
    match is_old(path, now, min_age) {
        Some(true) => {
            let gone = if is_link { remove_link(path) } else { fs::remove_file(path) };
            if gone.is_ok() {
                report.removed += 1;
            } else {
                report.failed += 1;
            }
        }
        Some(false) => report.kept_recent += 1,
        None => report.failed += 1,
    }
}

/// Deja `dir` listo: carpeta real y existente. Un enlace simbolico (plantado en la temporal
/// compartida) se QUITA sin seguirlo y se crea la carpeta de verdad; un archivo no se toca.
fn prepare_dir(dir: &Path) -> Result<(), StageError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_symlink() => {
            remove_link(dir)
                .map_err(|e| io_err("no se pudo quitar el enlace de la carpeta", &e))?;
        }
        Ok(meta) if meta.is_dir() => return Ok(()),
        Ok(_) => {
            return Err(StageError::Unsafe(format!(
                "{} existe y no es una carpeta",
                dir.display()
            )));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(io_err("no se pudo mirar la carpeta", &e)),
    }
    fs::create_dir_all(dir).map_err(|e| io_err("no se pudo crear la carpeta", &e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update_check::signature::verify_into_package;
    use crate::update_check::version::Version;
    use minisign_verify::PublicKey;
    use std::cell::RefCell;

    pub(super) const CARGA: &[u8] = include_bytes!("testdata/carga.bin");
    const SIG_020: &str = include_str!("testdata/prueba-principal-v0.2.0.sig");
    const SIG_030: &str = include_str!("testdata/prueba-principal-v0.3.0.sig");

    pub(super) fn keys() -> Vec<PublicKey> {
        vec![
            PublicKey::decode(include_str!("testdata/prueba-principal.pub")).unwrap(),
            PublicKey::decode(include_str!("testdata/prueba-reserva.pub")).unwrap(),
        ]
    }

    pub(super) fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    pub(super) fn paquete(sig: &str, version: &str) -> VerifiedPackage {
        verify_into_package(CARGA.to_vec(), sig, &keys(), v(version)).expect("paquete de prueba")
    }

    /// Nombres de lo que hay en una carpeta, ordenados.
    pub(super) fn nombres(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// Un sistema de archivos que falla donde se le dice. `escribe_a_medias`: crea el archivo con
    /// la mitad de los bytes y DESPUES falla (el peor caso: queda un parcial en disco).
    #[derive(Default)]
    pub(super) struct Falla {
        pub escribe_a_medias: bool,
        pub lee_otra_cosa: Option<Vec<u8>>,
        pub no_borra: bool,
        pub llamadas: RefCell<Vec<String>>,
    }

    impl StageFs for Falla {
        fn write_new(&self, path: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
            self.llamadas.borrow_mut().push(format!("write {}", path.display()));
            if self.escribe_a_medias {
                RealFs.write_new(path, &bytes[..bytes.len() / 2], mode)?;
                return Err(io::Error::other("disco lleno (simulado)"));
            }
            RealFs.write_new(path, bytes, mode)
        }
        fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
            match &self.lee_otra_cosa {
                Some(otra) => Ok(otra.clone()),
                None => RealFs.read(path),
            }
        }
        fn remove_file(&self, path: &Path) -> io::Result<()> {
            self.llamadas.borrow_mut().push(format!("remove {}", path.display()));
            // Lo que no existe da `NotFound` como siempre; lo que existe, no se deja borrar.
            if self.no_borra && path.exists() {
                return Err(io::Error::other("no se puede borrar (simulado)"));
            }
            RealFs.remove_file(path)
        }
    }

    #[test]
    fn el_part_vive_junto_al_appimage_y_oculto() {
        assert_eq!(
            part_path(Path::new("/home/ana/Apps/Origami.AppImage")),
            PathBuf::from("/home/ana/Apps/.Origami.AppImage.update.part")
        );
        assert_eq!(part_path(Path::new("x")), PathBuf::from(".x.update.part"));
    }

    // --- 3.3: NSIS -----------------------------------------------------------------------------

    #[test]
    fn el_instalador_se_escribe_con_el_nombre_de_la_version_verificada() {
        let raiz = tempfile::tempdir().unwrap();
        let staged = stage_nsis(&paquete(SIG_020, "0.2.0"), raiz.path(), &RealFs).unwrap();
        assert_eq!(
            staged.path,
            raiz.path().join("origami-patterns-update").join("origami-patterns-0.2.0-setup.exe")
        );
        assert_eq!(fs::read(&staged.path).unwrap(), CARGA);
        assert_eq!(nombres(&raiz.path().join(NSIS_DIR)), ["origami-patterns-0.2.0-setup.exe"]);
        // El nombre sale de la version verificada, no de nada mas.
        let otra = stage_nsis(&paquete(SIG_030, "0.3.0"), raiz.path(), &RealFs).unwrap();
        assert_eq!(otra.path.file_name().unwrap(), "origami-patterns-0.3.0-setup.exe");
        // La prueba que se entrega sirve para re-verificar el archivo escrito.
        assert_eq!(staged.proof().recheck(&fs::read(&staged.path).unwrap(), &keys()), Ok(()));
    }

    #[test]
    fn un_resto_previo_se_sustituye() {
        let raiz = tempfile::tempdir().unwrap();
        let dir = raiz.path().join(NSIS_DIR);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("origami-patterns-0.2.0-setup.exe"), b"resto viejo").unwrap();
        fs::write(dir.join("origami-patterns-0.2.0-setup.exe.tmp"), b"parcial viejo").unwrap();
        let staged = stage_nsis(&paquete(SIG_020, "0.2.0"), raiz.path(), &RealFs).unwrap();
        assert_eq!(fs::read(&staged.path).unwrap(), CARGA);
        assert_eq!(nombres(&dir), ["origami-patterns-0.2.0-setup.exe"]);
    }

    #[test]
    fn un_error_al_escribir_no_deja_archivo_parcial() {
        let raiz = tempfile::tempdir().unwrap();
        let falla = Falla { escribe_a_medias: true, ..Falla::default() };
        let err = stage_nsis(&paquete(SIG_020, "0.2.0"), raiz.path(), &falla).unwrap_err();
        assert!(matches!(err, StageError::Io(_)), "{err:?}");
        // Ni el definitivo ni el temporal: la carpeta queda vacia.
        assert_eq!(nombres(&raiz.path().join(NSIS_DIR)), Vec::<String>::new());
    }

    #[test]
    fn un_error_al_sustituir_borra_el_temporal_y_no_toca_otra_cosa() {
        let raiz = tempfile::tempdir().unwrap();
        let dir = raiz.path().join(NSIS_DIR);
        // Donde va el instalador hay una carpeta con contenido: ni se borra ni se renombra encima.
        let estorbo = dir.join("origami-patterns-0.2.0-setup.exe");
        fs::create_dir_all(&estorbo).unwrap();
        fs::write(estorbo.join("dentro"), b"x").unwrap();
        let err = stage_nsis(&paquete(SIG_020, "0.2.0"), raiz.path(), &RealFs).unwrap_err();
        assert!(matches!(err, StageError::Io(_)), "{err:?}");
        assert_eq!(nombres(&dir), ["origami-patterns-0.2.0-setup.exe"]);
        assert_eq!(fs::read(estorbo.join("dentro")).unwrap(), b"x");
    }

    #[test]
    fn si_la_ruta_de_la_carpeta_es_un_archivo_no_se_escribe() {
        let raiz = tempfile::tempdir().unwrap();
        fs::write(raiz.path().join(NSIS_DIR), b"soy un archivo").unwrap();
        let err = stage_nsis(&paquete(SIG_020, "0.2.0"), raiz.path(), &RealFs).unwrap_err();
        assert!(matches!(err, StageError::Unsafe(_)), "{err:?}");
        assert_eq!(fs::read(raiz.path().join(NSIS_DIR)).unwrap(), b"soy un archivo");
    }

    #[cfg(unix)]
    #[test]
    fn si_la_carpeta_es_un_enlace_simbolico_se_quita_el_enlace_y_no_se_sigue() {
        let raiz = tempfile::tempdir().unwrap();
        let ajena = tempfile::tempdir().unwrap();
        fs::write(ajena.path().join("importante"), b"no tocar").unwrap();
        std::os::unix::fs::symlink(ajena.path(), raiz.path().join(NSIS_DIR)).unwrap();
        let staged = stage_nsis(&paquete(SIG_020, "0.2.0"), raiz.path(), &RealFs).unwrap();
        // Se escribio en una carpeta REAL nueva, y la ajena sigue como estaba.
        assert!(!fs::symlink_metadata(raiz.path().join(NSIS_DIR))
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&staged.path).unwrap(), CARGA);
        assert_eq!(nombres(ajena.path()), ["importante"]);
        assert_eq!(fs::read(ajena.path().join("importante")).unwrap(), b"no tocar");
    }

    // --- 3.4: AppImage -------------------------------------------------------------------------

    /// Un AppImage «instalado» con contenido conocido; devuelve su carpeta y su ruta.
    fn appimage_instalado() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("Origami.AppImage");
        fs::write(&ruta, b"version vieja del appimage").unwrap();
        (dir, ruta)
    }

    const VIEJO: &[u8] = b"version vieja del appimage";

    #[test]
    fn el_part_se_escribe_junto_al_original_verificado_y_el_original_no_se_toca() {
        let (dir, ruta) = appimage_instalado();
        let staged = stage_appimage(&paquete(SIG_020, "0.2.0"), &ruta, &keys(), &RealFs).unwrap();
        assert_eq!(staged.part, dir.path().join(".Origami.AppImage.update.part"));
        assert_eq!(staged.target, ruta);
        assert_eq!(fs::read(&staged.part).unwrap(), CARGA);
        assert_eq!(fs::read(&ruta).unwrap(), VIEJO);
        assert_eq!(nombres(dir.path()), [".Origami.AppImage.update.part", "Origami.AppImage"]);
        assert_eq!(staged.proof().recheck(&fs::read(&staged.part).unwrap(), &keys()), Ok(()));
    }

    #[cfg(unix)]
    #[test]
    fn el_part_conserva_el_modo_del_original() {
        use std::os::unix::fs::PermissionsExt;
        // Dos modos distintos: uno que el `umask` habitual (022) recortaria y uno estandar.
        for modo in [0o775, 0o750] {
            let (_dir, ruta) = appimage_instalado();
            fs::set_permissions(&ruta, fs::Permissions::from_mode(modo)).unwrap();
            let staged =
                stage_appimage(&paquete(SIG_020, "0.2.0"), &ruta, &keys(), &RealFs).unwrap();
            let del_part = fs::metadata(&staged.part).unwrap().permissions().mode() & 0o777;
            assert_eq!(del_part, modo, "modo {modo:o}");
        }
    }

    #[test]
    fn un_fallo_al_escribir_deja_el_original_intacto_y_limpia_el_part() {
        let (dir, ruta) = appimage_instalado();
        let falla = Falla { escribe_a_medias: true, ..Falla::default() };
        let err = stage_appimage(&paquete(SIG_020, "0.2.0"), &ruta, &keys(), &falla).unwrap_err();
        assert!(matches!(err, StageError::Io(_)), "{err:?}");
        assert_eq!(fs::read(&ruta).unwrap(), VIEJO);
        assert_eq!(nombres(dir.path()), ["Origami.AppImage"]);
    }

    #[test]
    fn si_lo_releido_no_verifica_el_original_queda_intacto_y_el_part_se_limpia() {
        let (dir, ruta) = appimage_instalado();
        // El disco «devuelve» otra cosa que lo escrito (corrupcion, antivirus...).
        let mut otra = CARGA.to_vec();
        otra[5] ^= 0x10;
        let falla = Falla { lee_otra_cosa: Some(otra), ..Falla::default() };
        let err = stage_appimage(&paquete(SIG_020, "0.2.0"), &ruta, &keys(), &falla).unwrap_err();
        assert_eq!(err, StageError::Verify(SigError::Invalid));
        assert_eq!(fs::read(&ruta).unwrap(), VIEJO);
        assert_eq!(nombres(dir.path()), ["Origami.AppImage"]);
        // Sin claves tampoco se da por bueno.
        let err = stage_appimage(&paquete(SIG_020, "0.2.0"), &ruta, &[], &RealFs).unwrap_err();
        assert_eq!(err, StageError::Verify(SigError::NoKeys));
        assert_eq!(nombres(dir.path()), ["Origami.AppImage"]);
    }

    #[test]
    fn un_part_de_un_intento_anterior_se_sustituye() {
        let (dir, ruta) = appimage_instalado();
        fs::write(dir.path().join(".Origami.AppImage.update.part"), b"resto de antes").unwrap();
        let staged = stage_appimage(&paquete(SIG_020, "0.2.0"), &ruta, &keys(), &RealFs).unwrap();
        assert_eq!(fs::read(&staged.part).unwrap(), CARGA);
    }

    #[test]
    fn si_el_original_no_existe_no_se_escribe_nada() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("Origami.AppImage");
        let err = stage_appimage(&paquete(SIG_020, "0.2.0"), &ruta, &keys(), &RealFs).unwrap_err();
        assert!(matches!(err, StageError::Io(_)), "{err:?}");
        assert_eq!(nombres(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn si_el_part_no_se_puede_borrar_el_error_se_devuelve_igualmente() {
        let (dir, ruta) = appimage_instalado();
        let falla = Falla { escribe_a_medias: true, no_borra: true, ..Falla::default() };
        let err = stage_appimage(&paquete(SIG_020, "0.2.0"), &ruta, &keys(), &falla).unwrap_err();
        assert!(matches!(err, StageError::Io(_)), "{err:?}");
        // El original sigue igual; el parcial que no se pudo borrar lo recoge la limpieza del arranque.
        assert_eq!(fs::read(&ruta).unwrap(), VIEJO);
        assert!(dir.path().join(".Origami.AppImage.update.part").exists());
    }

    #[cfg(unix)]
    #[test]
    fn un_enlace_simbolico_en_el_lugar_del_part_se_sustituye_sin_seguirlo() {
        let (dir, ruta) = appimage_instalado();
        let ajeno = tempfile::tempdir().unwrap();
        let victima = ajeno.path().join("importante");
        fs::write(&victima, b"no tocar").unwrap();
        std::os::unix::fs::symlink(&victima, dir.path().join(".Origami.AppImage.update.part"))
            .unwrap();
        let staged = stage_appimage(&paquete(SIG_020, "0.2.0"), &ruta, &keys(), &RealFs).unwrap();
        assert!(!fs::symlink_metadata(&staged.part).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&staged.part).unwrap(), CARGA);
        assert_eq!(fs::read(&victima).unwrap(), b"no tocar");
    }

    // --- 3.5: limpieza al arrancar -------------------------------------------------------------

    /// Una hora despues de crearlo todo: con el tope de 10 minutos, todo es un resto viejo.
    fn dentro_de_una_hora() -> SystemTime {
        SystemTime::now() + Duration::from_secs(3600)
    }

    fn escribe(ruta: &Path, texto: &str) {
        fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        fs::write(ruta, texto).unwrap();
    }

    #[test]
    fn borra_el_part_huerfano_junto_al_appimage_y_no_toca_nada_mas() {
        let apps = tempfile::tempdir().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let appimage = apps.path().join("Origami.AppImage");
        escribe(&appimage, "el appimage");
        escribe(&apps.path().join(".Origami.AppImage.update.part"), "huerfano");
        // Del AppImage de OTRO nombre y archivos sueltos: no son suyos.
        escribe(&apps.path().join(".Otro.AppImage.update.part"), "de otro");
        escribe(&apps.path().join("notas.txt"), "mis notas");
        let r =
            cleanup_leftovers(Some(&appimage), temp.path(), dentro_de_una_hora(), LEFTOVER_MIN_AGE);
        assert_eq!(r, CleanupReport { removed: 1, kept_recent: 0, failed: 0 });
        assert_eq!(
            nombres(apps.path()),
            [".Otro.AppImage.update.part", "Origami.AppImage", "notas.txt"]
        );
        assert_eq!(fs::read(&appimage).unwrap(), b"el appimage");
    }

    #[test]
    fn borra_la_carpeta_temporal_nsis_vieja_y_solo_esa() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join(NSIS_DIR);
        escribe(&dir.join("origami-patterns-0.2.0-setup.exe"), "instalador");
        escribe(&dir.join("origami-patterns-0.3.0-setup.exe.tmp"), "parcial");
        // Vecinos que NO son suyos: otra carpeta, otra con nombre parecido, un archivo suelto.
        escribe(&temp.path().join("otra-cosa").join("x.txt"), "x");
        escribe(&temp.path().join("origami-patterns-update-otra").join("y.txt"), "y");
        escribe(&temp.path().join("origami-patterns-0.2.0-setup.exe"), "fuera de la carpeta");
        let r = cleanup_leftovers(None, temp.path(), dentro_de_una_hora(), LEFTOVER_MIN_AGE);
        assert_eq!(r, CleanupReport { removed: 2, kept_recent: 0, failed: 0 });
        assert_eq!(
            nombres(temp.path()),
            ["origami-patterns-0.2.0-setup.exe", "origami-patterns-update-otra", "otra-cosa"]
        );
        assert_eq!(fs::read(temp.path().join("otra-cosa").join("x.txt")).unwrap(), b"x");
    }

    #[test]
    fn dentro_de_la_carpeta_solo_borra_lo_que_el_creo() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join(NSIS_DIR);
        escribe(&dir.join("origami-patterns-0.2.0-setup.exe"), "instalador");
        escribe(&dir.join("notas.txt"), "no es del actualizador");
        // Con el prefijo de la app pero sin ser un instalador ni su temporal: tampoco.
        escribe(&dir.join("origami-patterns-notas.txt"), "tampoco");
        escribe(&dir.join("subcarpeta").join("z"), "z");
        let r = cleanup_leftovers(None, temp.path(), dentro_de_una_hora(), LEFTOVER_MIN_AGE);
        assert_eq!(r.removed, 1);
        // La carpeta se queda: no esta vacia.
        assert_eq!(nombres(&dir), ["notas.txt", "origami-patterns-notas.txt", "subcarpeta"]);
    }

    #[test]
    fn un_resto_reciente_podria_ser_de_otra_instancia_y_se_deja() {
        let apps = tempfile::tempdir().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let appimage = apps.path().join("Origami.AppImage");
        escribe(&appimage, "el appimage");
        escribe(&apps.path().join(".Origami.AppImage.update.part"), "se esta escribiendo");
        escribe(&temp.path().join(NSIS_DIR).join("origami-patterns-0.2.0-setup.exe"), "preparado");
        // `ahora` de verdad: lo recien escrito tiene segundos, no 10 minutos.
        let r =
            cleanup_leftovers(Some(&appimage), temp.path(), SystemTime::now(), LEFTOVER_MIN_AGE);
        assert_eq!(r, CleanupReport { removed: 0, kept_recent: 2, failed: 0 });
        assert!(apps.path().join(".Origami.AppImage.update.part").exists());
        assert!(temp.path().join(NSIS_DIR).join("origami-patterns-0.2.0-setup.exe").exists());
        // Con un reloj ANTERIOR a la modificacion (reloj retrasado) tampoco se borra: ante la duda, se deja.
        let pasado = SystemTime::now() - Duration::from_secs(3600);
        let r = cleanup_leftovers(Some(&appimage), temp.path(), pasado, LEFTOVER_MIN_AGE);
        assert_eq!(r.removed, 0);
    }

    #[test]
    fn sin_nada_que_limpiar_no_hace_nada_ni_falla() {
        let temp = tempfile::tempdir().unwrap();
        let r = cleanup_leftovers(None, temp.path(), dentro_de_una_hora(), LEFTOVER_MIN_AGE);
        assert_eq!(r, CleanupReport::default());
        let r = cleanup_leftovers(
            Some(&temp.path().join("no-existe").join("X.AppImage")),
            &temp.path().join("tampoco"),
            dentro_de_una_hora(),
            LEFTOVER_MIN_AGE,
        );
        assert_eq!(r, CleanupReport::default());
    }

    #[test]
    fn una_carpeta_con_el_nombre_del_part_no_se_borra() {
        let apps = tempfile::tempdir().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let appimage = apps.path().join("Origami.AppImage");
        escribe(&appimage, "x");
        escribe(&apps.path().join(".Origami.AppImage.update.part").join("dentro"), "d");
        let r =
            cleanup_leftovers(Some(&appimage), temp.path(), dentro_de_una_hora(), LEFTOVER_MIN_AGE);
        assert_eq!(r.removed, 0);
        assert!(apps.path().join(".Origami.AppImage.update.part").join("dentro").exists());
    }

    #[cfg(unix)]
    #[test]
    fn un_enlace_simbolico_se_quita_sin_seguirlo() {
        let apps = tempfile::tempdir().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let ajena = tempfile::tempdir().unwrap();
        escribe(&ajena.path().join("origami-patterns-0.2.0-setup.exe"), "de otro, no tocar");
        escribe(&ajena.path().join("victima"), "no tocar");
        // La carpeta NSIS es un enlace a una carpeta ajena; el `.part` es un enlace a un archivo ajeno.
        std::os::unix::fs::symlink(ajena.path(), temp.path().join(NSIS_DIR)).unwrap();
        let appimage = apps.path().join("Origami.AppImage");
        escribe(&appimage, "x");
        std::os::unix::fs::symlink(ajena.path().join("victima"), part_path(&appimage)).unwrap();
        let r =
            cleanup_leftovers(Some(&appimage), temp.path(), dentro_de_una_hora(), LEFTOVER_MIN_AGE);
        assert_eq!(r, CleanupReport { removed: 2, kept_recent: 0, failed: 0 });
        assert_eq!(nombres(ajena.path()), ["origami-patterns-0.2.0-setup.exe", "victima"]);
        assert_eq!(nombres(temp.path()), Vec::<String>::new());
        assert_eq!(nombres(apps.path()), ["Origami.AppImage"]);
    }

    #[cfg(windows)]
    #[test]
    fn un_instalador_aun_en_ejecucion_no_se_puede_borrar_y_se_ignora() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join(NSIS_DIR).join("origami-patterns-0.2.0-setup.exe");
        escribe(&exe, "en uso");
        // `share_mode(0)`: nadie mas puede abrirlo ni borrarlo, como un ejecutable en marcha.
        let _en_uso = fs::OpenOptions::new().read(true).share_mode(0).open(&exe).unwrap();
        let r = cleanup_leftovers(None, temp.path(), dentro_de_una_hora(), LEFTOVER_MIN_AGE);
        assert_eq!(r, CleanupReport { removed: 0, kept_recent: 0, failed: 1 });
        assert!(exe.exists());
    }

    // --- 4.9: la limpieza del arranque ------------------------------------------------------------

    #[test]
    fn la_limpieza_del_arranque_borra_lo_viejo_deja_lo_reciente_y_no_toca_el_appimage() {
        let (dir, appimage) = appimage_instalado();
        let temp = dir.path().join("temp");
        let carpeta = temp.join(NSIS_DIR);
        fs::create_dir_all(&carpeta).unwrap();
        let viejo = carpeta.join("origami-patterns-0.2.0-setup.exe");
        let reciente = carpeta.join("origami-patterns-0.3.0-setup.exe");
        let part = part_path(&appimage);
        for p in [&viejo, &reciente, &part] {
            fs::write(p, b"resto").unwrap();
        }
        // El limite es el de produccion: justo pasado se borra, muy por debajo se queda.
        let hace = SystemTime::now() - LEFTOVER_MIN_AGE - Duration::from_secs(60);
        for p in [&viejo, &part] {
            fs::File::options().write(true).open(p).unwrap().set_modified(hace).unwrap();
        }
        let hilo = spawn_cleanup(Some(appimage.clone()), temp).expect("el hilo arranca");
        let informe = hilo.join().expect("y termina");
        assert_eq!(informe, CleanupReport { removed: 2, kept_recent: 1, failed: 0 });
        assert!(!viejo.exists() && !part.exists() && reciente.exists());
        assert_eq!(fs::read(&appimage).unwrap(), VIEJO);
    }

    #[test]
    fn la_limpieza_del_arranque_sin_nada_que_mirar_no_falla() {
        let dir = tempfile::tempdir().unwrap();
        let nada = dir.path().join("no-existe");
        let hilo = spawn_cleanup(Some(nada.join("App.AppImage")), nada.clone()).expect("arranca");
        assert_eq!(hilo.join().expect("termina"), CleanupReport::default());
        assert!(!nada.exists(), "ni crea nada");
    }
}
