//! P7: el gancho de panico escribe el panico en el registro Y encadena el previo.
//!
//! `install_panic_hook` sustituye el hook GLOBAL del proceso y la caida real mata
//! al proceso, asi que no se puede probar dentro del arnes de tests. El test lanza
//! a este mismo ejecutable como proceso hijo (sin ventana ni app grafica) y mira
//! lo que dejo: el archivo de registro y el stderr.

use client::logging::{init_log_file, install_panic_hook, LogDirs};
use std::path::{Path, PathBuf};
use std::process::Command;

const SENTINELA: &str = "sentinela-panic-log";
const VARIABLE: &str = "PANIC_LOG_DIR";

/// El hijo. `#[ignore]`: solo corre cuando lo lanza el test de abajo (con la
/// variable puesta); suelto no hace nada.
#[test]
#[ignore = "lo lanza el_hook_escribe_el_panico_y_encadena_el_previo en un proceso propio"]
fn hijo_que_entra_en_panico() {
    let Some(dir) = std::env::var_os(VARIABLE) else { return };
    init_log_file(&LogDirs { state_dir: Some(PathBuf::from(dir)), data_local_dir: None })
        .expect("abre el registro");
    install_panic_hook();
    panic!("sentinela-panic-log");
}

/// Los `.log` bajo `dir` (la carpeta de registros cuelga de un subdirectorio).
fn logs_bajo(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(logs_bajo(&p));
        } else if p.extension().is_some_and(|x| x == "log") {
            out.push(p);
        }
    }
    out
}

#[test]
fn el_hook_escribe_el_panico_y_encadena_el_previo() {
    let tmp = tempfile::tempdir().unwrap();
    let salida = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "hijo_que_entra_en_panico", "--include-ignored", "--nocapture"])
        .env(VARIABLE, tmp.path())
        .env("RUST_BACKTRACE", "0")
        .output()
        .expect("lanza el proceso hijo");

    assert!(!salida.status.success(), "el hijo debe terminar por el panico");

    let logs = logs_bajo(tmp.path());
    assert_eq!(logs.len(), 1, "un unico registro: {logs:?}");
    let log = std::fs::read_to_string(&logs[0]).unwrap();
    assert!(log.contains(&format!("PÁNICO: {SENTINELA}")), "mensaje en el registro: {log}");
    let linea = log.lines().find(|l| l.starts_with("ubicación: ")).expect("ubicacion");
    assert!(linea.contains("panic_log.rs"), "ubicacion del panico: {linea}");
    assert!(log.contains("traza:"), "traza en el registro: {log}");

    // El hook previo (el del arnes) tambien corrio: lo escribe en el stderr.
    let stderr = String::from_utf8_lossy(&salida.stderr);
    assert!(stderr.contains(SENTINELA), "el hook previo se encadena: {stderr}");
}
