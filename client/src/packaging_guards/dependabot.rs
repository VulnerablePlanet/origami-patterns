//! Guarda de `.github/dependabot.yml` (change `correcciones-v0-1-1`, P9).
//!
//! Las acciones de `ci.yml` y `release.yml` van fijadas por SHA (otra guarda), asi que no se
//! actualizan solas: Dependabot propone el cambio de SHA una vez al mes, en UN solo PR, contra
//! `staging` (el flujo es rama -> `staging` -> `main`; sin `target-branch` iria a `main`). Solo
//! `github-actions`: las dependencias de `cargo` se suben a mano, con su propio change.

use super::{lf, read};

const DEPENDABOT: &str = ".github/dependabot.yml";

/// Lineas de codigo del YAML: sin comentarios de linea completa ni lineas vacias.
fn codigo(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim_end().to_string())
        .filter(|l| !l.trim_start().is_empty() && !l.trim_start().starts_with('#'))
        .collect()
}

/// Valores de la clave `clave:` (con o sin `- ` delante), sin comillas.
fn valores(code: &[String], clave: &str) -> Vec<String> {
    let pref = format!("{clave}:");
    code.iter()
        .filter_map(|l| {
            let t = l.trim_start();
            let t = t.strip_prefix("- ").unwrap_or(t);
            t.strip_prefix(pref.as_str()).map(|v| v.trim().trim_matches('"').to_string())
        })
        .collect()
}

/// Un unico ecosistema (`github-actions`), mensual, agrupado, contra `staging`, prefijo `ci`.
pub(super) fn solo_github_actions(text: &str) -> Result<(), String> {
    let code = codigo(text);
    let ecosistemas = valores(&code, "package-ecosystem");
    if ecosistemas != ["github-actions"] {
        return Err(format!("debe declarar solo `github-actions`, declara {ecosistemas:?}"));
    }
    for (clave, esperado) in
        [("interval", "monthly"), ("target-branch", "staging"), ("prefix", "ci")]
    {
        let v = valores(&code, clave);
        if v != [esperado] {
            return Err(format!("`{clave}` debe ser `{esperado}` (una vez), es {v:?}"));
        }
    }
    if !code.iter().any(|l| l.trim() == "groups:") {
        return Err("falta `groups:` (las actualizaciones van juntas en un solo PR)".into());
    }
    Ok(())
}

fn muta(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "la mutacion no aplica: `{from}` no esta en {DEPENDABOT}");
    text.replacen(from, to, 1)
}

#[test]
fn dependabot_solo_github_actions() {
    solo_github_actions(&read(DEPENDABOT)).unwrap_or_else(|e| panic!("{DEPENDABOT}: {e}"));
}

#[test]
fn mutacion_otro_ecosistema_otra_frecuencia_u_otra_rama_rompe_la_guarda() {
    let t = lf(&read(DEPENDABOT));
    let con_cargo = format!("{t}\n  - package-ecosystem: \"cargo\"\n    directory: \"/\"\n");
    let mutadas = [
        con_cargo,
        muta(&t, "interval: \"monthly\"", "interval: \"weekly\""),
        muta(&t, "target-branch: \"staging\"", "target-branch: \"main\""),
        muta(&t, "target-branch: \"staging\"\n", ""),
        muta(&t, "groups:", "agrupar:"),
        muta(&t, "package-ecosystem: \"github-actions\"", "package-ecosystem: \"cargo\""),
        muta(&t, "prefix: \"ci\"", "prefix: \"chore\""),
    ];
    for (i, m) in mutadas.iter().enumerate() {
        assert!(solo_github_actions(m).is_err(), "la mutacion {i} debe romper la guarda");
    }
}
