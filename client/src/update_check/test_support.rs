//! Utiles comunes de los tests del lote 4: paquetes de prueba YA preparados en una carpeta
//! temporal. Solo compila en los tests.
#![cfg(test)]

use std::fs;
use std::path::{Path, PathBuf};

use minisign_verify::PublicKey;

use super::handoff::{Staged, UpdatePlan};
use super::signature::{verify_into_package, VerifiedPackage};
use super::stage::{stage_appimage, stage_nsis, RealFs};
use super::version::Version;

pub const CARGA: &[u8] = include_bytes!("testdata/carga.bin");
pub const SIG_020: &str = include_str!("testdata/prueba-principal-v0.2.0.sig");
pub const SIG_030: &str = include_str!("testdata/prueba-principal-v0.3.0.sig");
pub const PAGE_020: &str = "https://github.com/o/r/releases/tag/v0.2.0";
/// El contenido del AppImage «instalado» antes de actualizar.
pub const VIEJO: &[u8] = b"version vieja del appimage";

pub fn keys() -> Vec<PublicKey> {
    vec![PublicKey::decode(include_str!("testdata/prueba-principal.pub")).unwrap()]
}

pub fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

pub fn paquete_020() -> VerifiedPackage {
    verify_into_package(CARGA.to_vec(), SIG_020, &keys(), v("0.2.0")).unwrap()
}

/// Un plan NSIS con su instalador ya escrito bajo `temp`, y la ruta del instalador.
pub fn plan_nsis(temp: &Path, page: Option<&str>) -> (UpdatePlan, PathBuf) {
    let staged = stage_nsis(&paquete_020(), temp, &RealFs).unwrap();
    let file = staged.path.clone();
    (UpdatePlan::new(Staged::Nsis(staged), keys(), page.map(str::to_string)), file)
}

/// Un AppImage «instalado» en `dir` y su plan, con el `.part` ya escrito. Devuelve (plan, AppImage,
/// `.part`).
pub fn plan_appimage(dir: &Path, page: Option<&str>) -> (UpdatePlan, PathBuf, PathBuf) {
    let target = dir.join("Origami Patterns.AppImage");
    fs::write(&target, VIEJO).unwrap();
    let staged = stage_appimage(&paquete_020(), &target, &keys(), &RealFs).unwrap();
    let part = staged.part.clone();
    (UpdatePlan::new(Staged::AppImage(staged), keys(), page.map(str::to_string)), target, part)
}

/// Nombres de lo que hay en una carpeta, ordenados (vacio si no existe).
pub fn nombres(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<String> =
        entries.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
