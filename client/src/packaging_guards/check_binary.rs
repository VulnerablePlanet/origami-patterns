//! Tests de `packaging/ci/check-binary.{sh,ps1}` (change `actualizacion-automatica`, 5.6): el paso
//! que busca en el ejecutable de release el literal del modo de prueba del actualizador.
//!
//! Los MISMOS casos para los dos: en Unix corre el `.sh` (package-linux) y en Windows el `.ps1`
//! (package-windows), cada uno con su interprete real.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use super::repo_root;

/// Partido para que este archivo no contenga lo que una guarda busca en `client/src`.
const PROHIBIDO: &str = concat!("ORIGAMI_UPDATE_", "TEST_");
const PRINCIPAL: &str = "RWprincipal+inventada/0123456789==";
const RESERVA: &str = "RWreserva+inventada/0123456789==";

fn comprobar(dir: &Path, binario: &str) -> Output {
    let mut c = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(repo_root().join("packaging/ci/check-binary.ps1"));
        c
    } else {
        let mut c = Command::new("bash");
        c.arg(repo_root().join("packaging/ci/check-binary.sh"));
        c
    };
    c.arg(binario).current_dir(dir).output().expect("el interprete arranca")
}

/// Una raiz de mentira con las dos publicas y un «ejecutable» que las lleva dentro.
fn raiz() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let claves = dir.path().join("packaging/keys");
    fs::create_dir_all(&claves).unwrap();
    for (nombre, cuerpo) in [("principal", PRINCIPAL), ("reserva", RESERVA)] {
        let texto = format!("untrusted comment: minisign public key X\n{cuerpo}\n");
        fs::write(claves.join(format!("{nombre}.pub")), texto).unwrap();
    }
    dir
}

/// Bytes de un ejecutable creible: cabecera, ceros, saltos de linea y bytes altos, con las claves.
fn ejecutable(extra: &[u8]) -> Vec<u8> {
    let mut v = b"MZ\x00\x01\x02\r\n\xff\xfe\x80\n".to_vec();
    v.extend(format!("untrusted comment\n{PRINCIPAL}\nxx{RESERVA}").into_bytes());
    v.extend([0, 0, 10, 13, 0xC3, 0x28]);
    v.extend(extra);
    v.extend([0u8; 64]);
    v
}

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn debe_fallar(dir: &Path, bytes: Option<&[u8]>, motivo: &str) {
    if let Some(b) = bytes {
        fs::write(dir.join("app.bin"), b).unwrap();
    }
    let o = comprobar(dir, "app.bin");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        !o.status.success() && err.contains(motivo),
        "debia fallar con {motivo:?}: {:?}\n{}\n{err}",
        o.status.code(),
        String::from_utf8_lossy(&o.stdout)
    );
}

#[test]
fn un_binario_sin_el_literal_y_con_las_dos_claves_pasa() {
    let dir = raiz();
    fs::write(dir.path().join("app.bin"), ejecutable(b"ORIGAMI_NO_UPDATE_CHECK")).unwrap();
    let o = comprobar(dir.path(), "app.bin");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("sin el literal de prueba"), "dice lo que comprobo: {out:?}");
}

#[test]
fn el_literal_de_prueba_se_encuentra_en_ascii_y_en_utf16() {
    let dir = raiz();
    let feed = format!("{PROHIBIDO}FEED");
    debe_fallar(dir.path(), Some(&ejecutable(feed.as_bytes())), "en ASCII");
    debe_fallar(dir.path(), Some(&ejecutable(&utf16le(&feed))), "en UTF-16LE");
    // En una posicion impar (los literales no van alineados) y con otro sufijo.
    let mut impar = vec![b'x'];
    impar.extend(utf16le(&format!("{PROHIBIDO}OTRA")));
    debe_fallar(dir.path(), Some(&ejecutable(&impar)), "en UTF-16LE");
    let mut par = vec![b'x', b'x'];
    par.extend(utf16le(&format!("{PROHIBIDO}OTRA")));
    debe_fallar(dir.path(), Some(&ejecutable(&par)), "en UTF-16LE");
}

#[test]
fn sin_binario_o_si_no_sabe_encontrar_las_claves_embebidas_falla() {
    // Control positivo: una busqueda que no encuentra lo que SI debe estar no prueba que el literal
    // falte (ruta equivocada, binario comprimido, instalador en vez de ejecutable...).
    let dir = raiz();
    debe_fallar(dir.path(), None, "no existe");
    debe_fallar(dir.path(), Some(b""), "no lleva la clave");
    let sin_reserva = String::from_utf8_lossy(&ejecutable(b"")).replace(RESERVA, "");
    debe_fallar(dir.path(), Some(sin_reserva.as_bytes()), "no lleva la clave");
    // Sin claves versionadas con las que controlar, tampoco pasa.
    let dir = raiz();
    fs::remove_dir_all(dir.path().join("packaging/keys")).unwrap();
    debe_fallar(dir.path(), Some(&ejecutable(b"")), "no hay claves publicas");
}
