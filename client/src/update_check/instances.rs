//! ¿Hay OTRA instancia de la app en ejecucion? (change `actualizacion-automatica`, lote 3).
//!
//! Importa porque el instalador NSIS en modo pasivo (`/P`) MATA todas las instancias de
//! `origami-patterns.exe` sin preguntar (`CheckIfAppIsRunning`): una segunda ventana con cambios
//! sin guardar se perderia. Antes de salir para actualizar la app lo comprueba y, si hay otra, no
//! sale y pide cerrar las otras ventanas.
//!
//! La logica (parsear `tasklist /FO CSV /NH`) es PURA y se prueba en cualquier plataforma; el
//! adaptador que ejecuta `tasklist` es solo Windows.
//!
//! Dos respuestas que NO son lo mismo: «0 otras instancias» (seguro) y «no se pudo comprobar»
//! (`Err`, NO seguro): el lote 4 debe tratar el segundo como el primero JAMAS.

/// El ejecutable de la app en Windows (el `MAINBINARYNAME` del instalador NSIS).
pub const EXE_NAME: &str = "origami-patterns.exe";

/// No se pudo saber cuantas instancias hay: no es seguro lanzar el instalador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unverifiable(pub String);

/// Cuantas instancias DISTINTAS de la actual (`my_pid`) llamadas `exe_name` lista `output`
/// (la salida de `tasklist /FO CSV /NH` SIN filtrar).
///
/// La salida depende del idioma y de la pagina de codigos (no esta garantizada como UTF-8): se
/// decodifica CON PERDIDA y solo se miran, de las lineas CSV validas, el nombre del ejecutable y el
/// PID. El nombre se compara sin distinguir mayusculas (Windows no las distingue).
///
/// Como la propia app SIEMPRE esta en la lista, una salida donde no aparece `my_pid` (vacia, el
/// «INFO: no hay tareas» localizado, truncada, ilegible) no prueba nada: es `Err`, nunca 0.
pub fn other_instances_from_output(
    output: &[u8],
    exe_name: &str,
    my_pid: u32,
) -> Result<usize, Unverifiable> {
    let text = String::from_utf8_lossy(output);
    let mut saw_self = false;
    let mut others = 0;
    for (name, pid) in rows(&text) {
        if pid == my_pid {
            saw_self = true;
        } else if name.eq_ignore_ascii_case(exe_name) {
            others += 1;
        }
    }
    if saw_self {
        Ok(others)
    } else {
        Err(Unverifiable("tasklist no lista el proceso actual".to_string()))
    }
}

/// Las filas CSV validas: `"nombre.exe","1234","Console","1","55.000 KB"` -> (nombre, pid).
fn rows(text: &str) -> impl Iterator<Item = (&str, u32)> {
    text.lines().filter_map(|line| {
        let inner = line.trim().strip_prefix('"')?.strip_suffix('"')?;
        let mut fields = inner.split("\",\"");
        let name = fields.next().filter(|n| !n.is_empty())?;
        let pid = fields.next()?.parse().ok()?;
        Some((name, pid))
    })
}

/// Para que la consola de `tasklist` no parpadee (la app es de ventana, sin consola).
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Cuanto se espera a `tasklist` como maximo antes de darlo por no comprobable.
#[cfg(windows)]
const TASKLIST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// La ruta ABSOLUTA de `tasklist.exe` (`<SystemRoot>\System32`), no la del `PATH`: un `tasklist`
/// puesto antes en el `PATH` (o en la carpeta actual) responderia lo que quisiera. `SystemRoot` es
/// una variable del sistema; si falta o no es absoluta, se usa `C:\Windows`.
#[cfg(windows)]
pub fn tasklist_path(system_root: Option<std::ffi::OsString>) -> std::path::PathBuf {
    use std::path::PathBuf;
    let root = system_root
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join("tasklist.exe")
}

/// Cuantas OTRAS instancias de la app hay, ejecutando `tasklist /FO CSV /NH` (sin filtro: hace
/// falta ver tambien el proceso actual, ver [`other_instances_from_output`]). Cualquier fallo
/// (no arranca, tarda mas de 15 s, sale con error, salida inservible) es `Err`: NO es «0».
#[cfg(windows)]
pub fn other_instances(my_pid: u32) -> Result<usize, Unverifiable> {
    use std::io::Read as _;
    use std::os::windows::process::CommandExt as _;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    let fail = |what: &str, e: &dyn std::fmt::Display| Unverifiable(format!("{what}: {e}"));
    let mut child = Command::new(tasklist_path(std::env::var_os("SystemRoot")))
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| fail("no se pudo ejecutar tasklist", &e))?;
    // Se lee en otro hilo para que una salida grande no bloquee al hijo mientras se espera.
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(out) = stdout.as_mut() {
            let _ = out.read_to_end(&mut bytes);
        }
        bytes
    });
    let deadline = Instant::now() + TASKLIST_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Unverifiable("tasklist tardo demasiado".to_string()));
            }
            Err(e) => return Err(fail("no se pudo esperar a tasklist", &e)),
        }
    };
    if !status.success() {
        return Err(Unverifiable(format!("tasklist termino con {status}")));
    }
    let bytes = reader.join().map_err(|_| Unverifiable("fallo al leer tasklist".to_string()))?;
    other_instances_from_output(&bytes, EXE_NAME, my_pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una salida realista: la propia app (PID 4242) y procesos ajenos.
    fn salida(extra: &[&str]) -> Vec<u8> {
        let mut lineas = vec![
            "\"System\",\"4\",\"Services\",\"0\",\"140 KB\"".to_string(),
            "\"explorer.exe\",\"900\",\"Console\",\"1\",\"80.000 KB\"".to_string(),
            "\"origami-patterns.exe\",\"4242\",\"Console\",\"1\",\"250.000 KB\"".to_string(),
        ];
        lineas.extend(extra.iter().map(|l| l.to_string()));
        lineas.join("\r\n").into_bytes()
    }

    #[test]
    fn solo_la_propia_es_cero_otras_instancias() {
        assert_eq!(other_instances_from_output(&salida(&[]), EXE_NAME, 4242), Ok(0));
    }

    #[test]
    fn una_y_dos_otras_instancias_se_cuentan() {
        let una = salida(&["\"origami-patterns.exe\",\"5000\",\"Console\",\"1\",\"9 KB\""]);
        assert_eq!(other_instances_from_output(&una, EXE_NAME, 4242), Ok(1));
        let dos = salida(&[
            "\"origami-patterns.exe\",\"5000\",\"Console\",\"1\",\"9 KB\"",
            "\"origami-patterns.exe\",\"5100\",\"RDP-Tcp#0\",\"2\",\"9 KB\"",
        ]);
        assert_eq!(other_instances_from_output(&dos, EXE_NAME, 4242), Ok(2));
    }

    #[test]
    fn el_nombre_se_compara_sin_distinguir_mayusculas_y_exacto() {
        let s = salida(&[
            "\"ORIGAMI-PATTERNS.EXE\",\"5000\",\"Console\",\"1\",\"9 KB\"",
            // Parecidos que NO son la app.
            "\"origami-patterns.exe.bak\",\"5001\",\"Console\",\"1\",\"9 KB\"",
            "\"origami-patterns\",\"5002\",\"Console\",\"1\",\"9 KB\"",
            "\"mi-origami-patterns.exe\",\"5003\",\"Console\",\"1\",\"9 KB\"",
        ]);
        assert_eq!(other_instances_from_output(&s, EXE_NAME, 4242), Ok(1));
    }

    #[test]
    fn si_la_propia_no_aparece_no_se_puede_comprobar() {
        // Salida vacia, el aviso localizado de «sin tareas» y una lista sin la propia: ninguna prueba nada.
        for (nombre, bytes) in [
            ("vacia", Vec::new()),
            (
                "info ingles",
                b"INFO: No tasks are running which match the specified criteria.".to_vec(),
            ),
            ("info espanol", b"INFORMACI\xA2N: no hay tareas ejecut\xA0ndose".to_vec()),
            (
                "sin la propia",
                salida(&[]).split(|b| *b == b'\n').take(2).flatten().copied().collect(),
            ),
        ] {
            assert!(other_instances_from_output(&bytes, EXE_NAME, 4242).is_err(), "{nombre}");
        }
        // Y aunque haya otras instancias, sin la propia no se cuenta nada fiable.
        let ajena = b"\"origami-patterns.exe\",\"5000\",\"Console\",\"1\",\"9 KB\"".to_vec();
        assert!(other_instances_from_output(&ajena, EXE_NAME, 4242).is_err());
    }

    #[test]
    fn las_lineas_basura_se_ignoran_sin_panico() {
        let mut bytes =
            b"\xFF\xFE basura \x00\x80\r\n\"\r\n\"\"\r\n\",\"\r\n\"a\",\"no-es-pid\"\r\n\"b\"\r\n"
                .to_vec();
        bytes.extend_from_slice(&salida(&[
            "\"origami-patterns.exe\",\"5000\",\"x\",\"1\",\"9 KB\"",
        ]));
        bytes.extend_from_slice(b"\r\n\"origami-patterns.exe\",\"99999999999999999999\",\"x\"");
        assert_eq!(other_instances_from_output(&bytes, EXE_NAME, 4242), Ok(1));
    }

    #[test]
    fn con_la_pagina_de_codigos_del_sistema_las_columnas_ajenas_no_importan() {
        // «Consola» con acento en OEM (CP850: 0xA2 = o con tilde) no es UTF-8: se decodifica con
        // perdida y el nombre y el PID siguen valiendo.
        let mut s =
            b"\"origami-patterns.exe\",\"4242\",\"Consola \xA2\",\"1\",\"250.000 KB\"\r\n".to_vec();
        s.extend_from_slice(
            b"\"origami-patterns.exe\",\"5000\",\"Consola \xA2\",\"1\",\"9 KB\"\r\n",
        );
        assert_eq!(other_instances_from_output(&s, EXE_NAME, 4242), Ok(1));
    }

    #[test]
    fn terminadores_de_linea_de_unix_y_de_windows_valen() {
        let s = "\"explorer.exe\",\"1\",\"C\",\"1\",\"1 KB\"\n\"origami-patterns.exe\",\"4242\",\"C\",\"1\",\"1 KB\"\n\"origami-patterns.exe\",\"7\",\"C\",\"1\",\"1 KB\"\n";
        assert_eq!(other_instances_from_output(s.as_bytes(), EXE_NAME, 4242), Ok(1));
    }

    #[cfg(windows)]
    #[test]
    fn tasklist_se_busca_en_system32_con_ruta_absoluta() {
        use std::ffi::OsString;
        use std::path::PathBuf;
        assert_eq!(
            tasklist_path(Some(OsString::from(r"D:\WINNT"))),
            PathBuf::from(r"D:\WINNT\System32\tasklist.exe")
        );
        // Sin `SystemRoot`, o con una ruta que no es absoluta, la de siempre; nunca el `PATH`.
        let por_defecto = PathBuf::from(r"C:\Windows\System32\tasklist.exe");
        assert_eq!(tasklist_path(None), por_defecto);
        assert_eq!(tasklist_path(Some(OsString::from(""))), por_defecto);
        assert_eq!(tasklist_path(Some(OsString::from(r"Windows"))), por_defecto);
    }

    #[cfg(windows)]
    #[test]
    fn el_adaptador_real_no_ve_otras_instancias_desde_el_ejecutable_de_prueba() {
        // El ejecutable de los tests no se llama `origami-patterns.exe`: 0 otras instancias, y que
        // llegue un `Ok` prueba que `tasklist` corrio y que lista el proceso actual.
        assert_eq!(other_instances(std::process::id()), Ok(0));
    }
}
