//! Guardas del icono de la aplicacion (change `logo`).
//!
//! El maestro es `packaging/icons/logo.png` y de el derivan, con `make-icons.py`, el resto de los
//! archivos. Estas guardas vigilan que cada destino (instalador, AppImage, recurso del `.exe`,
//! ventana, favicon web, README) apunte a un archivo que existe y tiene la forma que ese destino
//! exige: un icono de 255 px donde el AppImage pide 256 no falla en el CI, falla en el escritorio
//! del usuario.

use super::{read, repo_root};
use std::fs;

fn bytes(rel: &str) -> Vec<u8> {
    fs::read(repo_root().join(rel)).unwrap_or_else(|e| panic!("no se pudo leer {rel}: {e}"))
}

/// (ancho, alto, tipo de color) de un PNG, de su cabecera IHDR.
fn png_forma(rel: &str) -> (u32, u32, u8) {
    let b = bytes(rel);
    assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n", "`{rel}` no es un PNG");
    let be = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap());
    (be(16), be(20), b[25])
}

const RGBA: u8 = 6;

#[test]
fn el_maestro_es_un_png_rgba_de_1024() {
    assert_eq!(png_forma("packaging/icons/logo.png"), (1024, 1024, RGBA));
}

#[test]
fn el_icono_del_appimage_es_un_png_rgba_de_256() {
    assert_eq!(
        png_forma("packaging/icons/icon.png"),
        (256, 256, RGBA),
        "el AppImage exige un icono cuadrado de 256 px"
    );
}

#[test]
fn el_icono_de_ventana_y_el_favicon_tienen_su_tamano() {
    assert_eq!(png_forma("packaging/icons/icon-window.png"), (64, 64, RGBA));
    assert_eq!(png_forma("packaging/icons/favicon.png"), (48, 48, RGBA));
}

/// Tamanos del `.ico`, leidos del directorio (ancho 0 = 256).
fn tamanos_del_ico() -> Vec<u32> {
    let b = bytes("packaging/icons/icon.ico");
    assert_eq!(&b[..4], &[0, 0, 1, 0], "no es un .ico (ICONDIR)");
    let n = u16::from_le_bytes([b[4], b[5]]) as usize;
    let mut out: Vec<u32> = (0..n)
        .map(|i| {
            let e = 6 + 16 * i;
            assert_eq!(b[e], b[e + 1], "las entradas del .ico son cuadradas");
            if b[e] == 0 {
                256
            } else {
                u32::from(b[e])
            }
        })
        .collect();
    out.sort_unstable();
    out
}

#[test]
fn el_ico_lleva_los_seis_tamanos_de_windows() {
    assert_eq!(tamanos_del_ico(), [16, 24, 32, 48, 64, 256]);
}

#[test]
fn la_metadata_del_packager_usa_el_png_y_el_ico_definitivos() {
    let meta = super::packager_metadata();
    assert!(meta.contains("../packaging/icons/icon.png"), "falta el PNG para Linux");
    assert!(meta.contains("../packaging/icons/icon.ico"), "falta el .ico del instalador NSIS");
    let manifest = read("client/Cargo.toml");
    assert!(!manifest.contains("PROVISIONAL"), "el icono ya no es provisional");
}

/// El texto de la seccion `[package.metadata.packager.nsis]` de `client/Cargo.toml`.
fn seccion_nsis() -> String {
    let manifest = read("client/Cargo.toml");
    let inicio = manifest
        .find("[package.metadata.packager.nsis]")
        .expect("client/Cargo.toml tiene la seccion del packager para NSIS");
    let resto = &manifest[inicio + 1..];
    let fin = resto.find("\n[").map(|i| i + 1).unwrap_or(resto.len());
    manifest[inicio..inicio + fin].to_string()
}

/// MEDIDO en el ensayo de la v0.2.0: con el `.ico` solo en `icons`, el instalador y el desinstalador
/// salian con el icono generico de NSIS. cargo-packager 0.11.8 usa `icons` (`find_ico`) solo para
/// WiX; el instalador NSIS lo toma de `nsis.installer-icon` (`package/nsis/mod.rs`), que rellena
/// `{{installer_icon}}` en la plantilla.
#[test]
fn el_instalador_nsis_usa_el_ico_definitivo() {
    let nsis = seccion_nsis();
    assert!(
        nsis.contains("installer-icon = \"../packaging/icons/icon.ico\""),
        "sin `installer-icon` el instalador NSIS sale con el icono generico:\n{nsis}"
    );
}

/// El desinstalador tiene su propio icono en NSIS (`MUI_UNICON`): sin definirlo sale el generico
/// aunque el instalador lleve el logo.
#[test]
fn el_desinstalador_usa_el_mismo_icono_que_el_instalador() {
    let plantilla = read("packaging/nsis/installer.nsi");
    assert!(
        plantilla.contains("!define MUI_UNICON \"${INSTALLERICON}\""),
        "la plantilla NSIS no da icono al desinstalador"
    );
}

#[test]
fn el_ejecutable_de_windows_incrusta_el_ico() {
    let rc = read("client/icon.rc");
    assert!(rc.contains("../packaging/icons/icon.ico"), "el .rc apunta al .ico: {rc}");
    let build = read("client/build.rs");
    assert!(build.contains("icon.rc"), "build.rs compila el .rc");
    assert!(
        build.contains("CARGO_CFG_TARGET_OS"),
        "build.rs decide por el TARGET, no por el host (cross-compilacion)"
    );
    assert!(read("client/Cargo.toml").contains("embed-resource"), "dependencia de build");
}

#[test]
fn la_web_declara_el_favicon_y_trunk_lo_copia() {
    let html = read("client/index.html");
    assert!(
        html.contains("rel=\"icon\"") && html.contains("href=\"favicon.png\""),
        "index.html enlaza el favicon"
    );
    assert!(html.contains("data-trunk"), "sin `data-trunk` Trunk no copia el favicon al dist");
    assert_eq!(bytes("client/favicon.png"), bytes("packaging/icons/favicon.png"));
}

#[test]
fn el_readme_abre_con_el_logo() {
    let readme = read("README.md");
    let primeras: String = readme.lines().take(8).collect::<Vec<_>>().join("\n");
    assert!(primeras.contains("packaging/icons/logo.png"), "README sin logo arriba: {primeras}");
}

/// Alfa de un pixel (x, y) del PNG RGBA de 8 bits `rel`.
fn alfa(rel: &str, x: usize, y: usize) -> u8 {
    let px = crate::window_icon::decode_icon(&bytes(rel)).expect("PNG RGBA de 8 bits");
    px.rgba[(y * px.width as usize + x) * 4 + 3]
}

#[test]
fn el_maestro_es_una_baldosa_de_esquinas_redondeadas_y_centro_opaco() {
    // La grulla es marfil: sin la baldosa de color desapareceria sobre fondos claros.
    for (x, y) in [(0, 0), (1023, 0), (0, 1023), (1023, 1023)] {
        assert_eq!(alfa("packaging/icons/logo.png", x, y), 0, "esquina ({x},{y}) transparente");
    }
    for (x, y) in [(512, 512), (512, 2), (2, 512), (512, 1021), (1021, 512)] {
        assert_eq!(alfa("packaging/icons/logo.png", x, y), 255, "({x},{y}) opaco");
    }
}

#[test]
fn el_icono_del_appimage_conserva_la_baldosa() {
    assert_eq!(alfa("packaging/icons/icon.png", 0, 0), 0);
    assert_eq!(alfa("packaging/icons/icon.png", 128, 128), 255);
}

#[test]
fn el_repositorio_no_nombra_la_ruta_personal_del_original() {
    for rel in
        ["packaging/icons/make-icons.py", "README.md", "client/build.rs", "client/Cargo.toml"]
    {
        let t = read(rel);
        assert!(
            !t.contains("OneDrive") && !t.contains("Users\\sergi"),
            "`{rel}` nombra una ruta personal"
        );
    }
}
