//! `packaging/ci/appimage-tools.sh`, EJECUTADO (change `actualizacion-automatica`, 5.11b).
//!
//! Los bytes son inventados y los sirve el `curl` de mentira de `check-release.sh`, que ademas exige
//! `https` y tiempos acotados. Como las sumas versionadas son las de los archivos de verdad, corre una
//! COPIA del script con las de los inventados en su sitio; el resto es el script tal cual (no tiene
//! ninguna variable con la que cambiar una suma).

use std::os::unix::fs::{symlink, PermissionsExt as _};

use super::super::appimage_tools::{tabla, Herramienta, SCRIPT};
use super::super::read;
use super::*;

const APPRUN: usize = 0;
const LINUXDEPLOY: usize = 1;
const PLUGIN: usize = 2;
const RUNTIME: usize = 3;

/// Donde las busca cargo-packager, dentro de la carpeta de cache.
const CACHE: &str = ".cache/.cargo-packager/AppImage";

/// Un ELF de mentira con la marca de AppImage (`AI\x02`) en la posicion 8, como los de verdad.
fn bytes(h: &Herramienta) -> Vec<u8> {
    let mut v = b"\x7fELF\x02\x01\x01\x00AI\x02\x00\x00\x00\x00\x00".to_vec();
    v.extend(format!("contenido de {}\n", h.nombre).into_bytes());
    v.extend((0..200u8).chain([0, 10, 13]));
    v
}

/// Lo que hace el packager con linuxdeploy antes de usarlo: `dd ... count=3 seek=8`.
fn tras_el_dd(h: &Herramienta) -> Vec<u8> {
    let mut v = bytes(h);
    v[8..11].fill(0);
    v
}

/// La copia del script con las sumas de los bytes inventados, la tabla y la web que los sirve.
fn banco() -> (Banco, Vec<Herramienta>) {
    let b = Banco::nuevo();
    let mut script = read(SCRIPT);
    let tabla = tabla(&script);
    assert_eq!(tabla.len(), 4, "el script declara sus cuatro herramientas");
    for h in &tabla {
        sirve(&b, h, &bytes(h));
        let suma = sha256(&b.ruta("registro/web").join(&h.url["https://".len()..]));
        assert_eq!(script.matches(&h.suma).count(), 1);
        script = script.replace(&h.suma, &suma);
    }
    b.escribe("trabajo/tools.sh", script);
    b.doble("curl", CURL_FALSO);
    (b, tabla)
}

fn sirve(b: &Banco, h: &Herramienta, contenido: &[u8]) {
    b.escribe(&format!("registro/web/{}", &h.url["https://".len()..]), contenido);
}

fn ya_estaba(b: &Banco, h: &Herramienta, contenido: &[u8], modo: u32) {
    b.escribe(&format!("{CACHE}/{}", h.nombre), contenido);
    let p = b.ruta(CACHE).join(&h.nombre);
    fs::set_permissions(p, fs::Permissions::from_mode(modo)).unwrap();
}

fn preparar(b: &Banco) -> Salida {
    b.bash(&["tools.sh", "prepare"])
}

/// En `carpeta` estan las cuatro y nada mas, con modo 0755 y los bytes fijados.
fn todas_en(b: &Banco, carpeta: &str, tabla: &[Herramienta]) {
    let dir = b.ruta(carpeta);
    let mut esperado: Vec<String> = tabla.iter().map(|h| h.nombre.clone()).collect();
    esperado.sort();
    assert_eq!(nombres(&dir), esperado);
    for h in tabla {
        let meta = fs::symlink_metadata(dir.join(&h.nombre)).unwrap();
        assert!(meta.is_file(), "{} es un archivo normal", h.nombre);
        assert_eq!(meta.permissions().mode() & 0o7777, 0o755, "{}", h.nombre);
        assert_eq!(fs::read(dir.join(&h.nombre)).unwrap(), bytes(h), "{}", h.nombre);
    }
    let restos = nombres(dir.parent().unwrap());
    assert_eq!(restos, ["AppImage"], "quedan descargas a medias");
}

/// Fallo con `motivo` y lo que no se pudo fijar no quedo en la cache ni se anuncio el runtime.
fn sin_rastro(b: &Banco, s: Salida, h: &Herramienta, motivo: &str) {
    let s = s.mal(motivo);
    assert!(s.err.contains(&h.nombre), "dice cual es: {}", s.err);
    assert_eq!(s.out, "", "un fallo no anuncia ningun runtime");
    let p = b.ruta(CACHE).join(&h.nombre);
    assert!(fs::symlink_metadata(&p).is_err(), "{} sigue ahi", p.display());
    assert_eq!(nombres(&b.ruta(".cache/.cargo-packager")), ["AppImage"], "descarga a medias");
}

#[test]
fn appimage_tools_deja_las_cuatro_fijadas_y_anuncia_el_runtime_local() {
    let (b, tabla) = banco();
    let apunta = "echo \"$destino\" >> \"$REGISTRO/destinos\"";
    b.doble("curl", &format!("{CURL_FALSO}\n{apunta}\n"));
    let s = preparar(&b).bien();
    todas_en(&b, CACHE, &tabla);
    // Nada entra sin comprobar donde mira el packager, ni a medias si matan el script.
    let destinos = b.registro("destinos");
    assert_eq!(destinos.lines().count(), 4);
    assert!(!destinos.contains("/AppImage/"), "baja directamente a su sitio: {destinos}");
    let runtime = b.ruta(CACHE).join(&tabla[RUNTIME].nombre);
    assert_eq!(s.out, format!("LDAI_RUNTIME_FILE={}\n", runtime.display()), "solo eso");
    let urls: Vec<String> = tabla.iter().map(|h| h.url.clone()).collect();
    assert_eq!(b.registro("urls").lines().collect::<Vec<_>>(), urls);
}

#[test]
fn appimage_tools_usa_la_misma_cache_que_el_packager() {
    // `dirs::cache_dir()`: `$XDG_CACHE_HOME` solo si es absoluta; si no, `$HOME/.cache`.
    let (mut b, tabla) = banco();
    let otra = b.ruta("otra cache");
    b.pon("XDG_CACHE_HOME", otra.to_str().unwrap());
    let s = preparar(&b).bien();
    todas_en(&b, "otra cache/.cargo-packager/AppImage", &tabla);
    assert!(s.out.starts_with(&format!("LDAI_RUNTIME_FILE={}/", otra.display())), "{}", s.out);
    assert!(!b.ruta(".cache").exists());
    for relativa in ["", "relativa"] {
        let (mut b, tabla) = banco();
        b.pon("XDG_CACHE_HOME", relativa);
        preparar(&b).bien();
        todas_en(&b, CACHE, &tabla);
    }
    let (mut b, _) = banco();
    b.pon("HOME", "");
    preparar(&b).mal("falta HOME");
    assert_eq!(b.registro("urls"), "");
}

#[test]
fn appimage_tools_con_otra_suma_falla_y_no_deja_el_archivo() {
    let (_, tabla) = banco();
    for i in 0..tabla.len() {
        let (b, tabla) = banco();
        let mut otros = bytes(&tabla[i]);
        *otros.last_mut().unwrap() ^= 1;
        sirve(&b, &tabla[i], &otros);
        sin_rastro(&b, preparar(&b), &tabla[i], "no es el fijado");
    }
}

#[test]
fn appimage_tools_sin_descarga_o_con_una_a_medias_falla_y_no_deja_el_archivo() {
    for i in [APPRUN, LINUXDEPLOY, PLUGIN, RUNTIME] {
        let (b, tabla) = banco();
        fs::remove_file(b.ruta("registro/web").join(&tabla[i].url["https://".len()..])).unwrap();
        sin_rastro(&b, preparar(&b), &tabla[i], "no se pudo bajar");
    }
    let (b, tabla) = banco();
    // Se corta despues de escribir TODOS los bytes buenos: aun asi, curl dijo que fallo.
    b.doble("curl", &format!("{CURL_FALSO}\nexit 18\n"));
    sin_rastro(&b, preparar(&b), &tabla[APPRUN], "no se pudo bajar");
}

#[test]
fn appimage_tools_sustituye_lo_que_ya_hubiera_con_otra_suma() {
    for i in [APPRUN, LINUXDEPLOY, PLUGIN, RUNTIME] {
        let (b, tabla) = banco();
        ya_estaba(&b, &tabla[i], b"#!/bin/sh\necho otro\n", 0o764);
        preparar(&b).bien();
        todas_en(&b, CACHE, &tabla);
        // Y si no hay con que sustituirlo, no se queda: el packager usaria el que encuentre.
        let (b, tabla) = banco();
        ya_estaba(&b, &tabla[i], b"#!/bin/sh\necho otro\n", 0o764);
        fs::remove_file(b.ruta("registro/web").join(&tabla[i].url["https://".len()..])).unwrap();
        sin_rastro(&b, preparar(&b), &tabla[i], "no se pudo bajar");
    }
    // Un enlace a un archivo con los bytes buenos: quien controle el destino los cambia despues.
    let (b, tabla) = banco();
    b.escribe("fuera", bytes(&tabla[PLUGIN]));
    fs::create_dir_all(b.ruta(CACHE)).unwrap();
    symlink(b.ruta("fuera"), b.ruta(CACHE).join(&tabla[PLUGIN].nombre)).unwrap();
    preparar(&b).bien();
    todas_en(&b, CACHE, &tabla);
}

#[test]
fn appimage_tools_no_vuelve_a_bajar_lo_que_ya_es_lo_fijado_y_le_pone_el_modo() {
    let (b, tabla) = banco();
    for h in &tabla {
        ya_estaba(&b, h, &bytes(h), 0o764);
    }
    preparar(&b).bien();
    todas_en(&b, CACHE, &tabla);
    assert_eq!(b.registro("urls"), "", "no hacia falta bajar nada");
}

#[test]
fn appimage_tools_reconoce_el_linuxdeploy_que_el_packager_ya_modifico() {
    let (b, tabla) = banco();
    preparar(&b).bien();
    ya_estaba(&b, &tabla[LINUXDEPLOY], &tras_el_dd(&tabla[LINUXDEPLOY]), 0o755);
    assert_eq!(b.registro("urls").lines().count(), 4, "la primera vez baja las cuatro");
    fs::remove_file(b.ruta("registro/urls")).unwrap();
    preparar(&b).bien();
    assert_eq!(b.registro("urls"), "", "es el mismo salvo los 3 bytes del `dd`");
    let hay = fs::read(b.ruta(CACHE).join(&tabla[LINUXDEPLOY].nombre)).unwrap();
    assert_eq!(hay, tras_el_dd(&tabla[LINUXDEPLOY]));
    // Cualquier otro cambio no es el del packager: se sustituye. Y los demas no los toca nadie.
    let mut a_medias = bytes(&tabla[LINUXDEPLOY]);
    a_medias[8..10].fill(0);
    let mut otro_byte = tras_el_dd(&tabla[LINUXDEPLOY]);
    otro_byte[12] = 1;
    for (i, contenido) in [
        (LINUXDEPLOY, a_medias),
        (LINUXDEPLOY, otro_byte),
        (PLUGIN, tras_el_dd(&tabla[PLUGIN])),
        (RUNTIME, tras_el_dd(&tabla[RUNTIME])),
    ] {
        let (b, tabla) = banco();
        ya_estaba(&b, &tabla[i], &contenido, 0o755);
        preparar(&b).bien();
        todas_en(&b, CACHE, &tabla);
    }
}

// --- `check`, despues de empaquetar ------------------------------------------------------------

/// `readelf -SW` del runtime: `.digest_md5` en 0x20, 16 bytes. Solo del runtime fijado.
const READELF_FALSO: &str = r##"#!/usr/bin/env bash
[ "$1" = -SW ] && [[ "${!#}" == */runtime-x86_64 ]] || exit 64
cat <<'X'
  [ 1] .text             PROGBITS        0000000000000010 000010 000010 00  AX  0   0  1
  [22] .digest_md5       PROGBITS        0000000000000020 000020 000010 00  WA  0   0  1
  [23] .upd_info         PROGBITS        0000000000000030 000030 000010 00  WA  0   0  1
X
"##;

/// El packager ya paso: linuxdeploy modificado y un AppImage con el runtime fijado, el resumen MD5 que
/// le escribe `appimagetool` y, detras, el sistema de archivos.
fn empaquetado() -> (Banco, Vec<Herramienta>, Vec<u8>) {
    let (b, tabla) = banco();
    preparar(&b).bien();
    ya_estaba(&b, &tabla[LINUXDEPLOY], &tras_el_dd(&tabla[LINUXDEPLOY]), 0o755);
    b.doble("readelf", READELF_FALSO);
    let mut appimage = bytes(&tabla[RUNTIME]);
    appimage[0x20..0x30].copy_from_slice(b"RESUMEN-MD5-1234");
    appimage.extend(b"hsqs y el contenido de la app");
    (b, tabla, appimage)
}

fn comprobar_appimage(b: &Banco, contenido: &[u8]) -> Salida {
    b.escribe("trabajo/app.AppImage", contenido);
    b.bash(&["tools.sh", "check", "app.AppImage"])
}

#[test]
fn appimage_tools_check_acepta_el_appimage_con_el_runtime_fijado() {
    let (b, _, appimage) = empaquetado();
    let s = comprobar_appimage(&b, &appimage).bien();
    assert!(s.out.contains("app.AppImage: lleva el runtime fijado"), "{}", s.out);
}

#[test]
fn appimage_tools_check_rechaza_otro_runtime() {
    let (b, tabla, appimage) = empaquetado();
    let n = bytes(&tabla[RUNTIME]).len();
    // Un byte distinto: el primero, los que rodean el resumen y el ultimo del runtime.
    for i in [0, 0x1f, 0x30, n - 1] {
        let mut otro = appimage.clone();
        otro[i] ^= 1;
        comprobar_appimage(&b, &otro).mal("no lleva el runtime fijado");
    }
    comprobar_appimage(&b, &appimage[..n - 1]).mal("no lleva el runtime fijado");
    comprobar_appimage(&b, b"").mal("no lleva el runtime fijado");
    fs::remove_file(b.ruta("trabajo/app.AppImage")).unwrap();
    // El patron de release.yml sin ningun AppImage llega tal cual; con dos, no se sabe cual es.
    b.bash(&["tools.sh", "check", "app_*.AppImage"]).mal("no existe");
    b.bash(&["tools.sh", "check", "a", "b"]).mal("uso:");
}

#[test]
fn appimage_tools_check_rechaza_una_seccion_que_no_sabe_situar() {
    // Sin saber donde esta el resumen no se puede decir que lo demas sea igual.
    let (b, _, appimage) = empaquetado();
    for cuerpo in [
        "#!/bin/sh\nexit 0\n".to_string(),
        "#!/bin/sh\nexit 1\n".to_string(),
        // Una seccion que ocupase mas que un MD5 dejaria sin comparar parte del runtime.
        READELF_FALSO.replace("000020 000010 00  WA", "000020 000100 00  WA"),
    ] {
        b.doble("readelf", &cuerpo);
        comprobar_appimage(&b, &appimage).mal("digest_md5");
    }
}

#[test]
fn appimage_tools_check_rechaza_una_cache_que_no_es_la_que_se_preparo() {
    // El packager bajo algo mas (otra version, otro plugin): se uso codigo que nadie comprobo.
    let (b, _, appimage) = empaquetado();
    // Tambien con un nombre que es parte de otro, y oculto.
    for nombre in ["linuxdeploy-plugin-otro.sh", "AppRun", ".oculto"] {
        b.escribe(&format!("{CACHE}/{nombre}"), "x");
        comprobar_appimage(&b, &appimage).mal(&format!("uso tambien {nombre},"));
        fs::remove_file(b.ruta(CACHE).join(nombre)).unwrap();
    }
    comprobar_appimage(&b, &appimage).bien();
    for i in [APPRUN, LINUXDEPLOY, PLUGIN, RUNTIME] {
        let (b, tabla, appimage) = empaquetado();
        ya_estaba(&b, &tabla[i], b"otra cosa", 0o755);
        comprobar_appimage(&b, &appimage).mal(&tabla[i].nombre);
        fs::remove_file(b.ruta(CACHE).join(&tabla[i].nombre)).unwrap();
        comprobar_appimage(&b, &appimage).mal(&tabla[i].nombre);
    }
}

#[test]
fn appimage_tools_sin_una_orden_conocida_no_hace_nada() {
    let (b, _) = banco();
    for args in [&["tools.sh"][..], &["tools.sh", "otra"], &["tools.sh", "prepare", "x"]] {
        b.bash(args).mal("uso:");
    }
    assert!(!b.ruta(".cache").exists());
}
