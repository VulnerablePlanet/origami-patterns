//! Incrusta el icono en el `.exe` de Windows (change `logo`).
//!
//! `cargo-packager` usa el `.ico` para el INSTALADOR, pero no toca el icono del ejecutable: sin
//! este recurso el Explorador, el acceso directo y la barra de tareas (antes de abrir la
//! ventana) muestran el icono generico. Se decide por el TARGET (`CARGO_CFG_TARGET_OS`) y no por
//! el host con `#[cfg(windows)]`: un build de Linux o de wasm no debe intentar compilar el `.rc`.
//! `embed-resource` enlaza el recurso solo a los binarios (`rustc-link-arg-bins`).

fn main() {
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=../packaging/icons/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("icon.rc", embed_resource::NONE).manifest_required().expect(
            "no se pudo incrustar el icono en el .exe (hace falta rc.exe del SDK de Windows)",
        );
    }
}
