//! Guardas de las herramientas con las que se crea el AppImage (change `actualizacion-automatica`,
//! 5.11b).
//!
//! `cargo-packager` baja, sin comprobar nada, las herramientas que no encuentra en su cache, y una de
//! ellas de una etiqueta MOVIL: lo que se firma y publica cambiaba sin que cambiara el repositorio (y
//! el 2026-12-01 dejo de funcionar). `packaging/ci/appimage-tools.sh` las pone antes, fijadas. Aqui se
//! vigila que siga siendo asi; lo que HACE el script lo prueba `scripts/appimage_tools.rs`.

use super::release_update::{codigo_sh, debe_cazar, guion, paso_con_orden, pasos};
use super::*;

pub(super) const SCRIPT: &str = "packaging/ci/appimage-tools.sh";
const PREPARA: &str = "bash packaging/ci/appimage-tools.sh prepare >> \"$GITHUB_ENV\"";
const EMPAQUETA: &str = "cargo packager --release --formats deb,appimage -p client";
const COMPRUEBA: &str =
    "bash packaging/ci/appimage-tools.sh check target/release/origami-patterns_*.AppImage";

/// Lo que cargo-packager busca en su cache (`package/appimage/mod.rs`) y, ademas, el runtime.
const NOMBRES: [&str; 4] = [
    "AppRun-x86_64",
    "linuxdeploy-x86_64.AppImage",
    "linuxdeploy-plugin-appimage.AppImage",
    "runtime-x86_64",
];

/// Una linea de la tabla del script.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Herramienta {
    pub nombre: String,
    pub suma: String,
    pub url: String,
}

/// La tabla `"<nombre> <SHA-256> <direccion>"` del script.
pub(super) fn tabla(script: &str) -> Vec<Herramienta> {
    codigo_sh(script)
        .iter()
        .filter_map(|l| l.trim().strip_prefix('"')?.strip_suffix('"'))
        .filter_map(|l| match l.split(' ').collect::<Vec<_>>()[..] {
            [nombre, suma, url] => {
                Some(Herramienta { nombre: nombre.into(), suma: suma.into(), url: url.into() })
            }
            _ => None,
        })
        .collect()
}

// --- Reglas ------------------------------------------------------------------------------------

/// `package-linux`: herramientas fijadas -> empaquetar -> comprobar lo empaquetado -> sumas. Y nada
/// en el job que apunte el empaquetado a otra cache o a otro runtime.
pub(super) fn pasos_del_job(wf: &str) -> Result<(), String> {
    let body = wf_job(wf, "package-linux")?;
    let orden = [PREPARA, EMPAQUETA, COMPRUEBA, "bash packaging/ci/upload.sh"];
    let mut sitios = Vec::new();
    for o in orden {
        sitios.push(paso_con_orden(&body, "package-linux", o)?);
    }
    if !sitios.windows(2).all(|p| p[0] < p[1]) {
        return Err(format!("`package-linux` va en este orden: {orden:?}"));
    }
    let pasos = pasos(&body);
    for &i in &sitios {
        if pasos[i].contains("if:") || pasos[i].contains("continue-on-error") {
            return Err(format!("`{}` no es opcional", guion(&pasos[i]).trim()));
        }
    }
    // El de NSIS y este: un tercero empaquetaria con lo que el packager quisiera bajar.
    let todos = wf_lines(wf).iter().filter(|l| l.contains("cargo packager")).count();
    if todos != 2 || body.matches("cargo packager").count() != 1 {
        return Err(format!("se empaqueta una vez por sistema, hay {todos} `cargo packager`"));
    }
    for p in ["LDAI_", "APPIMAGETOOL_", "XDG_CACHE_HOME", "HOME:", "HOME="] {
        if body.contains(p) {
            return Err(format!("`package-linux` cambia `{p}`: lo decide {SCRIPT}"));
        }
    }
    Ok(())
}

/// Las cuatro herramientas, cada una con su SHA-256 y su etiqueta FIJA, de las versiones del packager
/// que instala el CI (subirlo obliga a volver a leer que descarga).
pub(super) fn herramientas_fijadas(script: &str, packager: &str) -> Result<(), String> {
    let tabla = tabla(script);
    let nombres: Vec<&str> = tabla.iter().map(|h| h.nombre.as_str()).collect();
    if nombres != NOMBRES {
        return Err(format!("las herramientas son {NOMBRES:?}, hay {nombres:?}"));
    }
    for h in &tabla {
        activo_fijado(h)?;
    }
    let mut sumas: Vec<&str> = tabla.iter().map(|h| h.suma.as_str()).collect();
    sumas.sort();
    sumas.dedup();
    if sumas.len() != NOMBRES.len() {
        return Err("dos herramientas no pueden tener la misma suma".into());
    }
    if !script.contains(&format!("cargo-packager {packager}:")) {
        return Err(format!("{SCRIPT} no esta revisado para cargo-packager {packager}"));
    }
    if !codigo_sh(script).iter().any(|l| l.trim().starts_with("chmod 0755 -- ")) {
        return Err("las herramientas van con modo 0755".into());
    }
    Ok(())
}

/// Etiquetas que su dueño mueve de version en version.
const MOVILES: [&str; 4] = ["continuous", "latest", "nightly", "master"];

/// Un SHA-256 en hexadecimal: 64 digitos, en minusculas.
pub(super) fn es_sha256(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// La herramienta lleva su SHA-256 y es un activo de una Release con etiqueta FIJA. Devuelve el
/// nombre del archivo en la direccion.
pub(super) fn activo_fijado(h: &Herramienta) -> Result<&str, String> {
    if !es_sha256(&h.suma) {
        return Err(format!("{}: `{}` no es un SHA-256", h.nombre, h.suma));
    }
    let partes: Vec<&str> = h.url.split('/').collect();
    let ["https:", "", "github.com", _, _, "releases", "download", etiqueta, archivo] = partes[..]
    else {
        return Err(format!("{}: `{}` no es un activo de una Release", h.nombre, h.url));
    };
    if etiqueta.is_empty() || archivo.is_empty() || MOVILES.contains(&etiqueta) {
        return Err(format!("{}: la etiqueta `{etiqueta}` no es fija", h.nombre));
    }
    Ok(archivo)
}

/// Ninguna orden del workflow ni de los scripts baja nada de una etiqueta movil.
fn sin_etiquetas_moviles(nombre: &str, texto: &str) -> Result<(), String> {
    for l in codigo_sh(texto) {
        let l = l.to_lowercase();
        if l.contains("continuous")
            || l.contains("releases/latest")
            || l.contains("download/latest")
        {
            return Err(format!("{nombre} usa una version movil: `{}`", l.trim()));
        }
    }
    Ok(())
}

/// Los plugins de linuxdeploy que declare la app los baja el packager sin suma.
fn sin_plugins_del_packager(cargo_toml: &str) -> Result<(), String> {
    match codigo_sh(cargo_toml).iter().find(|l| l.contains("linuxdeploy")) {
        Some(l) => Err(format!("client/Cargo.toml: `{l}` haria bajar algo sin comprobar")),
        None => Ok(()),
    }
}

// --- Contra los archivos reales ----------------------------------------------------------------

#[test]
fn release_el_appimage_se_crea_con_las_herramientas_fijadas_y_se_comprueba_despues() {
    ok_en_rel(pasos_del_job(&read(WF_REL)));
}

#[test]
fn cada_herramienta_del_appimage_tiene_etiqueta_fija_suma_y_modo() {
    ok_o_panico(herramientas_fijadas(&lf(&read(SCRIPT)), &nsis_base()));
}

#[test]
fn ni_release_yml_ni_los_scripts_bajan_de_una_etiqueta_movil() {
    ok_o_panico(sin_etiquetas_moviles(WF_REL, &read(WF_REL)));
    let mut vistos = 0;
    for e in fs::read_dir(repo_root().join("packaging/ci")).unwrap() {
        let nombre = e.unwrap().file_name().into_string().unwrap();
        if nombre.ends_with(".sh") || nombre.ends_with(".ps1") {
            let ruta = format!("packaging/ci/{nombre}");
            ok_o_panico(sin_etiquetas_moviles(&ruta, &read(&ruta)));
            vistos += usize::from(ruta == SCRIPT);
        }
    }
    assert_eq!(vistos, 1, "no se miro {SCRIPT}");
}

#[test]
fn la_app_no_declara_plugins_que_el_packager_bajaria_sin_comprobar() {
    ok_o_panico(sin_plugins_del_packager(&read("client/Cargo.toml")));
}

// --- Mutaciones --------------------------------------------------------------------------------

#[test]
fn mutacion_de_los_pasos_del_appimage_rompe_la_guarda() {
    let prepara = format!("run: {PREPARA}");
    let comprueba = format!("run: {COMPRUEBA}");
    let empaqueta = format!("run: {EMPAQUETA}");
    let condicionado = format!("if: github.event_name == 'push'\n        {prepara}");
    let tolerado = format!("continue-on-error: true\n        {comprueba}");
    let otro_runtime = format!("env:\n          LDAI_RUNTIME_FILE: ''\n        {empaqueta}");
    let otra_cache = format!("env:\n          XDG_CACHE_HOME: /tmp/x\n        {empaqueta}");
    let otra_casa = format!("env:\n          HOME: /tmp/x\n        {empaqueta}");
    let dos_veces = format!("{empaqueta} && cargo packager --formats appimage");
    debe_cazar(
        pasos_del_job,
        &[
            ("package-linux", &prepara, "run: true"),
            ("package-linux", &comprueba, "run: true"),
            // La ruta del runtime no llega al packager.
            ("package-linux", " >> \"$GITHUB_ENV\"", ""),
            ("package-linux", &empaqueta, "run: true"),
            ("package-linux", "cargo build --release -p client --locked", EMPAQUETA),
            ("package-linux", &prepara, &condicionado),
            ("package-linux", &comprueba, &tolerado),
            ("package-linux", COMPRUEBA, &format!("{COMPRUEBA} || true")),
            ("package-linux", &empaqueta, &otro_runtime),
            ("package-linux", &empaqueta, &otra_cache),
            ("package-linux", &empaqueta, &otra_casa),
            ("package-linux", &empaqueta, &dos_veces),
            // Empaquetar en otro job, con las herramientas que el packager quiera bajar.
            ("licenses", "rustup toolchain install", "cargo packager --formats appimage"),
        ],
    );
    // Los mismos pasos en otro orden: preparar despues de empaquetar, comprobar antes de hacerlo o
    // despues de haber copiado los paquetes.
    let wf = read(WF_REL);
    let sumas = "bash packaging/ci/upload.sh";
    for (a, b) in [(PREPARA, EMPAQUETA), (EMPAQUETA, COMPRUEBA), (COMPRUEBA, sumas)] {
        let m = wf.replacen(a, "@@", 1).replacen(b, a, 1).replacen("@@", b, 1);
        assert_ne!(m, wf);
        assert!(pasos_del_job(&m).is_err(), "acepta `{b}` antes que `{a}`");
    }
}

#[test]
fn mutacion_de_una_herramienta_sin_fijar_rompe_la_guarda() {
    let sh = lf(&read(SCRIPT));
    let base = nsis_base();
    ok_o_panico(herramientas_fijadas(&sh, &base));
    let t = tabla(&sh);
    let mut casos: Vec<(String, String)> = Vec::new();
    for h in &t {
        let etiqueta = h.url.split('/').nth(7).unwrap();
        casos.extend([
            (h.url.clone(), h.url.replace(etiqueta, "continuous")),
            (h.url.clone(), h.url.replace("https:", "http:")),
            (h.url.clone(), h.url.replace("github.com", "github.com.example")),
            (h.suma.clone(), h.suma[1..].to_string()),
            (h.suma.clone(), h.suma.to_uppercase()),
            (h.suma.clone(), "x".repeat(64)),
            (h.nombre.clone(), format!("{}-otra", h.nombre)),
        ]);
    }
    casos.push((t[0].suma.clone(), t[1].suma.clone()));
    casos.push(("chmod 0755 -- ".into(), "chmod 0744 -- ".into()));
    for (de, a) in casos {
        assert!(herramientas_fijadas(&muta(&sh, &de, &a), &base).is_err(), "{de} -> {a}");
    }
    assert!(herramientas_fijadas(&sh, "0.11.9").is_err(), "subir el packager obliga a revisarlo");
    for mala in [
        "curl https://github.com/a/b/releases/download/continuous/x",
        "curl https://github.com/a/b/releases/latest/download/x",
        "  URL=https://x/download/latest/y",
    ] {
        assert!(sin_etiquetas_moviles("x", mala).is_err(), "{mala}");
    }
    ok_o_panico(sin_etiquetas_moviles("x", "# la etiqueta `continuous` es movil\necho continuo\n"));
    assert!(sin_plugins_del_packager("linuxdeploy-plugins = { gtk = \"https://x\" }").is_err());
}
