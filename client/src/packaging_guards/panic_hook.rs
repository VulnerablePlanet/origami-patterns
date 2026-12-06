//! Guarda de `client/src/main.rs` (change `correcciones-v0-1-1`, P7).
//!
//! El gancho de panico solo sirve si `main` lo instala, y solo tiene sentido DESPUES de abrir
//! el registro (sin archivo no hay donde escribir) y en la misma rama que lo abre: la de
//! escritorio en release. El test de proceso hijo (`client/tests/panic_log.rs`) prueba que el
//! gancho funciona; esta guarda prueba que `main` lo llama, que es lo que aquel no ve.

use super::{lf, read};

const MAIN: &str = "client/src/main.rs";
const RAMA: &str = "#[cfg(all(not(target_arch = \"wasm32\"), not(debug_assertions)))]";

/// Lineas de codigo (sin comentarios de linea completa ni vacias), recortadas.
fn codigo(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with("//"))
        .collect()
}

/// Tras `RAMA`, `install_panic_hook()` es la unica sentencia dentro del
/// `if ...init_log_file(...).is_ok() {` que abre el registro.
fn hook_tras_abrir_el_registro(src: &str) -> Result<(), String> {
    let code = codigo(&lf(src));
    let rama =
        code.iter().position(|l| l == RAMA).ok_or_else(|| format!("falta la rama `{RAMA}`"))?;
    let resto = &code[rama + 1..];
    let abre = resto
        .iter()
        .position(|l| l.starts_with("if ") && l.contains("init_log_file("))
        .ok_or("la rama no abre el registro con `if ...init_log_file(...)`")?;
    if !resto[abre].ends_with(".is_ok() {") {
        return Err(format!("el `if` debe terminar en `.is_ok() {{`: `{}`", resto[abre]));
    }
    if resto.get(abre + 1).map(String::as_str) != Some("client::logging::install_panic_hook();") {
        return Err(
            "tras abrir el registro debe ir `client::logging::install_panic_hook();`".into()
        );
    }
    if resto.get(abre + 2).map(String::as_str) != Some("}") {
        return Err("el gancho debe ser lo unico dentro del `if` (cierra con `}`)".into());
    }
    // Y no se instala ademas fuera del `if` (sin registro abierto).
    if code.iter().filter(|l| l.contains("install_panic_hook")).count() != 1 {
        return Err("`install_panic_hook` debe aparecer una sola vez en main.rs".into());
    }
    Ok(())
}

fn muta(text: &str, from: &str, to: &str) -> String {
    let t = lf(text);
    assert!(t.contains(from), "la mutacion no aplica: `{from}` no esta en {MAIN}");
    t.replacen(from, to, 1)
}

#[test]
fn main_instala_el_hook_tras_abrir_el_registro() {
    hook_tras_abrir_el_registro(&read(MAIN)).unwrap_or_else(|e| panic!("{MAIN}: {e}"));
}

#[test]
fn mutacion_el_hook_fuera_de_orden_o_ausente_rompe_la_guarda() {
    let t = read(MAIN);
    let hook = "client::logging::install_panic_hook();";
    let mutadas = [
        // quitado
        muta(&t, hook, ""),
        // antes de abrir el registro
        muta(&muta(&t, hook, ""), "        if client::logging::init_log_file", &format!("        {hook}\n        if client::logging::init_log_file")),
        // fuera del `if`
        muta(&muta(&t, hook, ""), "        DefaultPlugins\n            .set(window)\n            .set(LogPlugin", &format!("        {hook}\n        DefaultPlugins\n            .set(window)\n            .set(LogPlugin")),
        // el `if` ya no exige que el registro se abriera
        muta(&t, ".is_ok() {", ".is_err() {"),
        // otra rama: la de depuracion tambien lo instalaria
        muta(&t, RAMA, "#[cfg(not(target_arch = \"wasm32\"))]"),
        // instalado dos veces
        muta(&t, "DefaultPlugins\n            .set(window)\n            .set(LogPlugin", &format!("{hook}\n        DefaultPlugins\n            .set(window)\n            .set(LogPlugin")),
    ];
    for (i, m) in mutadas.iter().enumerate() {
        assert!(hook_tras_abrir_el_registro(m).is_err(), "la mutacion {i} debe romper la guarda");
    }
}
