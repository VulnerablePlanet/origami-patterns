//! Guardas de las herramientas con las que se crea el instalador NSIS (change
//! `actualizacion-automatica`, 5.11c). Gemelas de las del AppImage (`appimage_tools.rs`, 5.11b).
//!
//! `cargo-packager` 0.11.8 baja NSIS y dos plugins cuando no encuentra su carpeta `NSIS` en la cache:
//! uno de ellos (`NSIS-ApplicationID.zip`) sin comprobar nada y los otros dos solo por SHA-1, y los
//! tres acaban DENTRO del instalador que firmamos. `packaging/ci/nsis-tools.ps1` deja antes esa
//! carpeta, hecha con archivos fijados por SHA-256, y comprueba despues que el packager no bajo nada.
//! Aqui se vigila que siga siendo asi; lo que HACE el script lo prueba `nsis_tools/script.rs`.

use super::appimage_tools::{activo_fijado, es_sha256, tabla};
use super::release_update::{codigo_sh, debe_cazar, guion, paso_con_orden, pasos};
use super::*;

/// `nsis-tools.ps1` ejecutado con el PowerShell de verdad.
#[cfg(windows)]
mod script;

pub(super) const SCRIPT: &str = "packaging/ci/nsis-tools.ps1";
const PREPARA: &str =
    "powershell -NoProfile -ExecutionPolicy Bypass -File packaging/ci/nsis-tools.ps1 prepare";
const EMPAQUETA: &str =
    "$ErrorActionPreference = \"Continue\"\ncargo packager --release --formats nsis -p client";
const COMPRUEBA: &str =
    "powershell -NoProfile -ExecutionPolicy Bypass -File packaging/ci/nsis-tools.ps1 check";
const SUMAS: &str = "powershell -NoProfile -ExecutionPolicy Bypass -File packaging/ci/upload.ps1";

/// Lo que baja cargo-packager (`package/nsis/mod.rs`), con el nombre de su direccion.
pub(super) const NOMBRES: [&str; 3] =
    ["nsis-3.09.zip", "NSIS-ApplicationID.zip", "nsis_tauri_utils.dll"];

/// La suma de la carpeta `NSIS` que resulta: `$Arbol = "<SHA-256>"`, una sola vez.
pub(super) fn suma_del_arbol(script: &str) -> Option<String> {
    let hay: Vec<&str> = codigo_sh(script)
        .into_iter()
        .filter_map(|l| l.trim().strip_prefix("$Arbol = \"")?.strip_suffix('"'))
        .collect();
    match hay[..] {
        [s] => Some(s.to_string()),
        _ => None,
    }
}

// --- Reglas ------------------------------------------------------------------------------------

/// `package-windows`: herramientas fijadas -> empaquetar -> comprobar la cache -> sumas. Y nada en el
/// job que lleve el script o el packager a otra cache.
pub(super) fn pasos_del_job(wf: &str) -> Result<(), String> {
    let body = wf_job(wf, "package-windows")?;
    let orden = [PREPARA, EMPAQUETA, COMPRUEBA, SUMAS];
    let mut sitios = Vec::new();
    for o in orden {
        sitios.push(paso_con_orden(&body, "package-windows", o)?);
    }
    if !sitios.windows(2).all(|p| p[0] < p[1]) {
        return Err(format!("`package-windows` va en este orden: {orden:?}"));
    }
    let pasos = pasos(&body);
    for &i in &sitios {
        if pasos[i].contains("if:") || pasos[i].contains("continue-on-error") {
            return Err(format!("`{}` no es opcional", guion(&pasos[i]).trim()));
        }
    }
    if body.matches("nsis-tools.ps1").count() != 2 || body.matches("cargo packager").count() != 1 {
        return Err("`package-windows` prepara, empaqueta y comprueba una vez cada cosa".into());
    }
    // La cache del packager es la carpeta conocida LocalAppData, que se lee del registro.
    for p in ["-Cache", "User Shell Folders", "Local AppData"] {
        if body.contains(p) {
            return Err(format!("`package-windows` cambia `{p}`: la cache la decide {SCRIPT}"));
        }
    }
    Ok(())
}

/// Las tres herramientas, cada una con su SHA-256 y su etiqueta FIJA, y la suma de la carpeta que
/// resulta, de la version del packager que instala el CI (subirlo obliga a volver a leer que baja).
pub(super) fn herramientas_fijadas(script: &str, packager: &str) -> Result<(), String> {
    let tabla = tabla(script);
    let nombres: Vec<&str> = tabla.iter().map(|h| h.nombre.as_str()).collect();
    if nombres != NOMBRES {
        return Err(format!("las herramientas son {NOMBRES:?}, hay {nombres:?}"));
    }
    let mut sumas = Vec::new();
    for h in &tabla {
        let archivo = activo_fijado(h)?;
        if archivo != h.nombre {
            return Err(format!("{}: la direccion baja `{archivo}`", h.nombre));
        }
        sumas.push(h.suma.clone());
    }
    let arbol = suma_del_arbol(script).ok_or("falta UNA linea `$Arbol = \"<SHA-256>\"`")?;
    if !es_sha256(&arbol) {
        return Err(format!("la carpeta NSIS: `{arbol}` no es un SHA-256"));
    }
    sumas.push(arbol);
    sumas.sort();
    sumas.dedup();
    if sumas.len() != NOMBRES.len() + 1 {
        return Err("dos sumas del script no pueden ser iguales".into());
    }
    if !script.contains(&format!("cargo-packager {packager}:")) {
        return Err(format!("{SCRIPT} no esta revisado para cargo-packager {packager}"));
    }
    Ok(())
}

// --- Contra los archivos reales ----------------------------------------------------------------

#[test]
fn release_el_instalador_se_crea_con_las_herramientas_fijadas_y_se_comprueba_despues() {
    ok_en_rel(pasos_del_job(&read(WF_REL)));
}

#[test]
fn cada_herramienta_de_nsis_tiene_etiqueta_fija_y_suma() {
    ok_o_panico(herramientas_fijadas(&lf(&read(SCRIPT)), &nsis_base()));
}

// --- Mutaciones --------------------------------------------------------------------------------

#[test]
fn mutacion_de_los_pasos_de_nsis_rompe_la_guarda() {
    let prepara = format!("run: {PREPARA}");
    let comprueba = format!("run: {COMPRUEBA}");
    let empaqueta = "cargo packager --release --formats nsis -p client";
    let condicionado = format!("if: github.event_name == 'push'\n        {prepara}");
    let tolerado = format!("continue-on-error: true\n        {comprueba}");
    let otra_cache = format!("{PREPARA} -Cache C:\\otra");
    let rustup = "rustup toolchain install";
    let tercera = format!("{rustup}; {PREPARA}");
    let a_mano = format!("{rustup}; {PREPARA} -Cache C:\\otra");
    let registro = format!(
        "reg add \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders\" /v \"Local AppData\" /d C:\\otra /f; {rustup}"
    );
    let dos_veces = format!("{empaqueta}; cargo packager --formats nsis");
    debe_cazar(
        pasos_del_job,
        &[
            ("package-windows", &prepara, "run: true"),
            ("package-windows", &comprueba, "run: true"),
            ("package-windows", empaqueta, "cargo build --release -p client --locked"),
            ("package-windows", &prepara, &condicionado),
            ("package-windows", &comprueba, &tolerado),
            ("package-windows", COMPRUEBA, &format!("{COMPRUEBA}; exit 0")),
            ("package-windows", PREPARA, &otra_cache),
            ("package-windows", rustup, &tercera),
            ("package-windows", rustup, &a_mano),
            ("package-windows", rustup, &registro),
            ("package-windows", empaqueta, &dos_veces),
        ],
    );
    // Los mismos pasos en otro orden: preparar despues de empaquetar, comprobar antes de hacerlo o
    // despues de haber copiado el instalador.
    let wf = lf(&read(WF_REL));
    for (a, b) in [(PREPARA, EMPAQUETA), (EMPAQUETA, COMPRUEBA), (COMPRUEBA, SUMAS)] {
        let m = wf.replacen(a, "@@", 1).replacen(b, a, 1).replacen("@@", b, 1);
        assert_ne!(m, wf);
        assert!(pasos_del_job(&m).is_err(), "acepta `{b}` antes que `{a}`");
    }
}

#[test]
fn mutacion_de_una_herramienta_de_nsis_sin_fijar_rompe_la_guarda() {
    let ps = lf(&read(SCRIPT));
    let base = nsis_base();
    ok_o_panico(herramientas_fijadas(&ps, &base));
    let t = tabla(&ps);
    let arbol = suma_del_arbol(&ps).unwrap();
    let mut casos: Vec<(String, String)> = Vec::new();
    for h in &t {
        let etiqueta = h.url.split('/').nth(7).unwrap();
        casos.extend([
            (h.url.clone(), h.url.replace(etiqueta, "continuous")),
            (h.url.clone(), h.url.replace(etiqueta, "latest")),
            (h.url.clone(), h.url.replace("https:", "http:")),
            (h.url.clone(), h.url.replace("github.com", "github.com.example")),
            (h.url.clone(), format!("{}.zip", h.url)),
            (h.suma.clone(), h.suma[1..].to_string()),
            (h.suma.clone(), h.suma.to_uppercase()),
            (h.suma.clone(), "x".repeat(64)),
            (h.nombre.clone(), format!("{}-otra", h.nombre)),
        ]);
    }
    casos.push((t[0].suma.clone(), t[1].suma.clone()));
    casos.extend([
        (arbol.clone(), arbol[1..].to_string()),
        (arbol.clone(), arbol.to_uppercase()),
        (arbol.clone(), t[2].suma.clone()),
        (format!("$Arbol = \"{arbol}\""), format!("$Arbol = \"{arbol}\"\n$Arbol = \"{arbol}\"")),
        (format!("$Arbol = \"{arbol}\""), format!("# $Arbol = \"{arbol}\"")),
    ]);
    for (de, a) in casos {
        assert!(herramientas_fijadas(&muta(&ps, &de, &a), &base).is_err(), "{de} -> {a}");
    }
    assert!(herramientas_fijadas(&ps, "0.11.9").is_err(), "subir el packager obliga a revisarlo");
}
