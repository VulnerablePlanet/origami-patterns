//! Registros a archivo del escritorio (change `instalador-escritorio`, lote 1).
//!
//! La lógica (ruta, nombre, poda, formato del pánico) es PURA y se prueba sin
//! E/S. El adaptador (`init_log_file`, `file_fmt_layer`, `install_panic_hook`)
//! solo abre el archivo y encadena el hook. Un fallo del registro NUNCA es
//! fatal: la aplicación sigue sin archivo. Los registros viven fuera de la
//! carpeta de instalación y el desinstalador no los toca.

use std::backtrace::Backtrace;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::log::BoxedFmtLayer;
use bevy::prelude::App;

/// Carpetas del sistema que intervienen en la ruta de registros.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogDirs {
    /// `dirs::state_dir()` (solo Linux).
    pub state_dir: Option<PathBuf>,
    /// `dirs::data_local_dir()`.
    pub data_local_dir: Option<PathBuf>,
}

const APP_DIR: &str = "Origami Patterns";
const FILE_PREFIX: &str = "origami-patterns-";
const FILE_SUFFIX: &str = ".log";

/// Extrae `(ms, pid)` de un nombre propio; `None` si el archivo es ajeno.
fn parse_log_name(name: &str) -> Option<(u128, u32)> {
    let core = name.strip_prefix(FILE_PREFIX)?.strip_suffix(FILE_SUFFIX)?;
    let (ms, pid) = core.split_once('-')?;
    Some((ms.parse().ok()?, pid.parse().ok()?))
}

/// Cuántos registros se conservan (los más recientes).
pub const KEEP_LOGS: usize = 10;

/// `…/Origami Patterns/logs`: `state_dir` si existe (Linux), si no `data_local_dir`.
pub fn log_dir(d: &LogDirs) -> Option<PathBuf> {
    let base = d.state_dir.as_ref().or(d.data_local_dir.as_ref())?;
    Some(base.join(APP_DIR).join("logs"))
}

/// `origami-patterns-<ms>-<pid>.log`.
pub fn log_file_name(epoch_ms: u128, pid: u32) -> String {
    format!("{FILE_PREFIX}{epoch_ms}-{pid}{FILE_SUFFIX}")
}

/// Nombres a borrar para dejar `keep` registros propios: los más viejos por `ms`.
pub fn files_to_prune(names: &[String], keep: usize) -> Vec<String> {
    let mut own: Vec<(u128, u32, &String)> =
        names.iter().filter_map(|n| parse_log_name(n).map(|(ms, pid)| (ms, pid, n))).collect();
    own.sort_unstable();
    let excess = own.len().saturating_sub(keep);
    own.into_iter().take(excess).map(|(_, _, n)| n.clone()).collect()
}

/// Con lo que empieza un pánico en el registro.
const PANIC_HEAD: &str = "PÁNICO: ";

/// Texto que el hook de pánico escribe en el registro.
pub fn panic_report(payload: &str, location: Option<&str>, backtrace: &str) -> String {
    format!(
        "{PANIC_HEAD}{payload}
ubicación: {}
traza:
{backtrace}
",
        location.unwrap_or("ubicación desconocida")
    )
}

/// Del texto de un registro, el ÚLTIMO pánico: su mensaje y dónde fue, sin la traza (en una versión
/// publicada no trae nombres, y sí carpetas).
fn crash_in(log: &str) -> Option<String> {
    let last = &log[log.rfind(PANIC_HEAD)?..];
    let head = last.split("\ntraza:").next().unwrap_or(last);
    Some(head.chars().take(600).collect())
}

/// El fallo con el que terminó el arranque ANTERIOR, si terminó así. `own_pid` es este proceso, cuyo
/// registro ya existe. Solo mira el más reciente: de un fallo ya superado no se vuelve a preguntar.
pub fn last_crash(d: &LogDirs, own_pid: u32) -> Option<String> {
    let dir = log_dir(d)?;
    let (.., name) = fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| parse_log_name(&n).map(|(ms, pid)| (ms, pid, n)))
        .filter(|(_, pid, _)| *pid != own_pid)
        .max()?;
    crash_in(&String::from_utf8_lossy(&fs::read(dir.join(name)).ok()?))
}

impl LogDirs {
    /// Las carpetas reales del sistema.
    pub fn from_system() -> Self {
        Self { state_dir: dirs::state_dir(), data_local_dir: dirs::data_local_dir() }
    }
}

/// El registro de este arranque, una vez abierto.
static LOG_FILE: OnceLock<Mutex<File>> = OnceLock::new();

/// Escribe en el registro global; sin registro abierto descarta en silencio.
struct LogWriter;

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match LOG_FILE.get() {
            Some(file) => file.lock().unwrap_or_else(|e| e.into_inner()).write(buf),
            None => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match LOG_FILE.get() {
            Some(file) => file.lock().unwrap_or_else(|e| e.into_inner()).flush(),
            None => Ok(()),
        }
    }
}

/// Crea la carpeta, poda a [`KEEP_LOGS`] y abre el registro de este arranque.
///
/// Devuelve `Err` (nunca entra en pánico) si no hay carpeta o no se puede
/// escribir: quien llama sigue sin archivo.
pub fn init_log_file(d: &LogDirs) -> io::Result<PathBuf> {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis());
    init_log_file_at(d, ms, std::process::id())
}

/// Crea `origami-patterns-<ms>-<pid>.log` sin pisar ninguno: si el nombre existe, prueba `ms+1`.
fn create_unique(dir: &std::path::Path, mut ms: u128, pid: u32) -> io::Result<(PathBuf, File)> {
    loop {
        let path = dir.join(log_file_name(ms, pid));
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => ms += 1,
            Err(e) => return Err(e),
        }
    }
}

/// [`init_log_file`] con el reloj y el pid inyectados (para probar la colision de nombres).
fn init_log_file_at(d: &LogDirs, ms: u128, pid: u32) -> io::Result<PathBuf> {
    let dir = log_dir(d).ok_or_else(|| io::Error::other("sin carpeta de datos local"))?;
    fs::create_dir_all(&dir)?;
    let existing: Vec<String> =
        fs::read_dir(&dir)?.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
    // Se deja sitio para el archivo nuevo: quedan KEEP_LOGS en total.
    for name in files_to_prune(&existing, KEEP_LOGS.saturating_sub(1)) {
        let _ = fs::remove_file(dir.join(name));
    }
    // `create_new`: el archivo nuevo NUNCA reabre uno existente. Dos arranques en el mismo
    // milisegundo y pid daban el mismo nombre; se sube `ms` hasta dar con uno libre.
    let (path, file) = create_unique(&dir, ms, pid)?;
    // Un segundo arranque en el mismo proceso (tests) no sustituye al primero.
    let _ = LOG_FILE.set(Mutex::new(file));
    Ok(path)
}

/// Capa de formato a archivo para `LogPlugin::fmt_layer`; `None` (consola de
/// Bevy) si el registro no se pudo abrir.
pub fn file_fmt_layer(_app: &mut App) -> Option<BoxedFmtLayer> {
    LOG_FILE.get()?;
    Some(Box::new(
        tracing_subscriber::fmt::Layer::default().with_ansi(false).with_writer(|| LogWriter),
    ))
}

/// Encadena el hook previo y escribe el pánico (mensaje, ubicación, traza) en el registro.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(sin mensaje)".to_string());
        let location = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
        let backtrace = Backtrace::force_capture().to_string();
        let mut w = LogWriter;
        let _ = w.write_all(panic_report(&message, location.as_deref(), &backtrace).as_bytes());
        let _ = w.flush();
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(state: Option<&str>, local: Option<&str>) -> LogDirs {
        LogDirs { state_dir: state.map(PathBuf::from), data_local_dir: local.map(PathBuf::from) }
    }

    fn names(ms: &[u128]) -> Vec<String> {
        ms.iter().map(|m| log_file_name(*m, 1)).collect()
    }

    #[test]
    fn log_dir_por_plataforma() {
        // Windows: solo data_local_dir.
        assert_eq!(
            log_dir(&dirs(None, Some("L"))),
            Some(PathBuf::from("L").join("Origami Patterns").join("logs"))
        );
        // Linux: state_dir manda sobre data_local_dir.
        assert_eq!(
            log_dir(&dirs(Some("S"), Some("L"))),
            Some(PathBuf::from("S").join("Origami Patterns").join("logs"))
        );
        // Linux sin state_dir: cae a data_local_dir.
        assert_eq!(
            log_dir(&dirs(None, Some("L"))),
            Some(PathBuf::from("L").join("Origami Patterns").join("logs"))
        );
        // Sin ninguna: no hay registro.
        assert_eq!(log_dir(&dirs(None, None)), None);
    }

    #[test]
    fn nombre_lleva_marca_y_pid() {
        assert_eq!(log_file_name(1700000000123, 42), "origami-patterns-1700000000123-42.log");
    }

    #[test]
    fn poda_ignora_ajenos_y_ordena_por_ms_no_por_texto() {
        // Por texto «9» > «10»; por ms 9 es el más viejo.
        let mut n = names(&[9, 10, 100]);
        n.push("config.json".into());
        n.push("origami-patterns-x-1.log".into());
        n.push("otra-cosa.log".into());
        assert_eq!(files_to_prune(&n, 2), vec![log_file_name(9, 1)]);
        // Los ajenos no se tocan ni con keep = 0.
        let borrados = files_to_prune(&n, 0);
        assert_eq!(borrados.len(), 3);
        assert!(!borrados.contains(&"config.json".to_string()));
    }

    #[test]
    fn exceso_de_archivos_deja_n() {
        let n = names(&(1..=(KEEP_LOGS as u128 + 3)).collect::<Vec<_>>());
        let borrar = files_to_prune(&n, KEEP_LOGS);
        assert_eq!(borrar, names(&[1, 2, 3]));
        assert!(files_to_prune(&n[..KEEP_LOGS], KEEP_LOGS).is_empty());
    }

    #[test]
    fn panic_report_incluye_mensaje_y_ubicacion() {
        let r = panic_report("se rompio", Some("src/a.rs:3:5"), "frame 0");
        assert!(r.contains("se rompio"));
        assert!(r.contains("src/a.rs:3:5"));
        assert!(r.contains("frame 0"));
        let sin = panic_report("x", None, "bt");
        assert!(sin.contains("ubicación desconocida"));
    }

    /// GARANTIZA: se recuerda el fallo del arranque anterior (mensaje y sitio, sin traza) y solo
    /// ese: ni el de este proceso, ni uno más viejo que un arranque que fue bien.
    #[test]
    fn solo_cuenta_el_fallo_del_arranque_anterior() {
        let tmp = tempfile::tempdir().unwrap();
        let d = LogDirs { state_dir: None, data_local_dir: Some(tmp.path().to_path_buf()) };
        assert_eq!(last_crash(&d, 9), None, "sin carpeta");
        let logs = log_dir(&d).unwrap();
        std::fs::create_dir_all(&logs).unwrap();
        let write = |ms, pid, text: &str| {
            std::fs::write(logs.join(log_file_name(ms, pid)), text).unwrap();
        };
        let panic = |m| format!("INFO hola\n{}", panic_report(m, Some("src/a.rs:3:5"), "frame 0"));
        write(20, 2, &panic("se rompió"));
        write(30, 9, &panic("este proceso"));
        let crash = last_crash(&d, 9).expect("el anterior falló");
        assert!(crash.contains("se rompió") && crash.contains("src/a.rs:3:5"), "{crash}");
        assert!(!crash.contains("frame 0") && !crash.contains("hola"), "{crash}");
        write(25, 3, "INFO todo bien");
        assert_eq!(last_crash(&d, 9), None, "después hubo un arranque sano");
    }

    fn marca(dir: &std::path::Path, ms: u128) {
        std::fs::write(dir.join(log_file_name(ms, 1)), b"x").unwrap();
    }

    #[test]
    fn init_log_file_crea_carpeta_y_poda() {
        let tmp = tempfile::tempdir().unwrap();
        let d = LogDirs { state_dir: None, data_local_dir: Some(tmp.path().to_path_buf()) };
        let logs = log_dir(&d).unwrap();
        // La carpeta no existe: se crea sin error.
        let path = init_log_file(&d).expect("crea la carpeta y el archivo");
        assert!(path.starts_with(&logs) && path.is_file());
        // Con N+3 previos quedan N (incluido el nuevo) y los ajenos intactos.
        for ms in 1..=(KEEP_LOGS as u128 + 3) {
            marca(&logs, ms);
        }
        std::fs::write(logs.join("ajeno.txt"), b"a").unwrap();
        let nuevo = init_log_file(&d).unwrap();
        let propios = std::fs::read_dir(&logs)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| parse_log_name(n).is_some())
            .count();
        assert_eq!(propios, KEEP_LOGS);
        assert!(nuevo.is_file(), "el registro nuevo sobrevive a la poda");
        assert!(logs.join("ajeno.txt").is_file());
    }

    /// Dos arranques en el MISMO milisegundo y con el mismo pid (visto en Linux, donde el reloj y
    /// la E/S son rapidos) daban el mismo nombre: la poda dejaba el primero y `File::create` lo
    /// reabria, asi que quedaba UN archivo menos de los KEEP_LOGS esperados.
    #[test]
    fn dos_arranques_en_el_mismo_milisegundo_y_pid_no_comparten_archivo() {
        let tmp = tempfile::tempdir().unwrap();
        let d = LogDirs { state_dir: None, data_local_dir: Some(tmp.path().to_path_buf()) };
        let logs = log_dir(&d).unwrap();
        std::fs::create_dir_all(&logs).unwrap();
        for ms in 1..KEEP_LOGS as u128 {
            marca(&logs, ms);
        }
        let a = init_log_file_at(&d, 1_000, 7).unwrap();
        let b = init_log_file_at(&d, 1_000, 7).unwrap();
        assert_ne!(a, b, "el archivo nuevo nunca reutiliza uno existente");
        assert!(a.is_file() && b.is_file(), "los dos sobreviven");
        let propios = std::fs::read_dir(&logs)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| parse_log_name(n).is_some())
            .count();
        assert_eq!(propios, KEEP_LOGS);
    }

    #[test]
    fn destino_no_escribible_no_es_fatal() {
        let tmp = tempfile::tempdir().unwrap();
        // `data_local_dir` es un ARCHIVO: no se puede crear carpeta debajo.
        let bloqueo = tmp.path().join("bloqueo");
        std::fs::write(&bloqueo, b"x").unwrap();
        let d = LogDirs { state_dir: None, data_local_dir: Some(bloqueo) };
        assert!(init_log_file(&d).is_err(), "devuelve Err, no entra en pánico");
        // Sin ninguna carpeta del sistema: también Err.
        assert!(init_log_file(&LogDirs::default()).is_err());
    }
}
