//! Guardas del empaquetado (change `instalador-escritorio`, lote 0).
//!
//! Leen archivos del repositorio (vía `CARGO_MANIFEST_DIR`) y fallan si la
//! configuración de licencia y versión se desvía de lo especificado. No hay
//! lógica de producción: son la red que impide que un manifiesto nuevo o un
//! `.gitignore` editado a la ligera rompan el empaquetado en silencio.

use std::fs;
use std::path::PathBuf;

/// Raíz del workspace: el padre de la carpeta del crate `client`.
fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().expect("client/ tiene padre").to_path_buf()
}

fn read(rel: &str) -> String {
    let path = repo_root().join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", path.display()))
}

/// Miembros del workspace, leídos de la línea `members = [...]` del raíz.
fn workspace_members() -> Vec<String> {
    let root = read("Cargo.toml");
    let start = root.find("members").expect("el raíz declara members");
    let open = root[start..].find('[').expect("members abre con [") + start;
    let close = root[open..].find(']').expect("members cierra con ]") + open;
    root[open + 1..close]
        .split(',')
        .map(|m| m.trim().trim_matches('"').to_string())
        .filter(|m| !m.is_empty())
        .collect()
}

/// `true` si `manifest` tiene la línea exacta `key.workspace = true` dentro de
/// `[package]` (se corta en la siguiente sección para no confundir con
/// `[dependencies]`).
fn package_inherits(manifest: &str, key: &str) -> bool {
    let want = format!("{key}.workspace = true");
    let Some(start) = manifest.find("[package]") else {
        return false;
    };
    let body = &manifest[start + "[package]".len()..];
    let end = body.find("\n[").unwrap_or(body.len());
    body[..end].lines().any(|l| l.trim() == want)
}

#[test]
fn los_10_manifiestos_heredan_version_y_licencia() {
    let members = workspace_members();
    assert_eq!(members.len(), 10, "el workspace tiene 10 miembros: {members:?}");
    for m in &members {
        let manifest = read(&format!("{m}/Cargo.toml"));
        assert!(
            package_inherits(&manifest, "version"),
            "{m}/Cargo.toml debe usar `version.workspace = true`"
        );
        assert!(
            package_inherits(&manifest, "license"),
            "{m}/Cargo.toml debe usar `license.workspace = true`"
        );
    }
}

#[test]
fn el_raiz_fija_version_y_licencia_apache() {
    let root = read("Cargo.toml");
    let start = root.find("[workspace.package]").expect("el raíz declara [workspace.package]");
    let body = &root[start..];
    let end = body[1..].find("\n[").map_or(body.len(), |i| i + 1);
    let body = &body[..end];
    assert!(body.contains("license = \"Apache-2.0\""), "licencia Apache-2.0");
    assert!(
        body.lines().any(|l| l.trim_start().starts_with("version = \"")),
        "versión única del workspace"
    );
}

#[test]
fn license_es_el_texto_completo_de_apache_2() {
    let text = read("LICENSE");
    assert!(text.contains("Apache License"));
    assert!(text.contains("Version 2.0, January 2004"));
    assert!(text.contains("TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION"));
    assert!(text.contains("END OF TERMS AND CONDITIONS"));
    assert!(text.contains("APPENDIX: How to apply the Apache License to your work."));
}

#[test]
fn third_party_licenses_no_se_versiona() {
    let ignore = read(".gitignore");
    assert!(
        ignore
            .lines()
            .any(|l| matches!(l.trim(), "packaging/generated/" | "/packaging/generated/")),
        "`packaging/generated/` (donde cargo-about escribe THIRD_PARTY_LICENSES) va al .gitignore"
    );
}

#[test]
fn about_toml_acepta_la_lista_del_diseno_y_los_dos_targets() {
    let about = read("packaging/about/about.toml");
    for lic in [
        "Apache-2.0",
        "Apache-2.0 WITH LLVM-exception",
        "MIT",
        "BSD-2-Clause",
        "BSD-3-Clause",
        "ISC",
        "Zlib",
        "BSL-1.0",
        "CC0-1.0",
        "Unicode-3.0",
        "MPL-2.0",
        "OFL-1.1",
        "Ubuntu-font-1.0",
        "CDLA-Permissive-2.0",
    ] {
        assert!(about.contains(&format!("\"{lic}\"")), "falta la licencia aceptada {lic}");
    }
    assert!(about.contains("x86_64-pc-windows-msvc"));
    assert!(about.contains("x86_64-unknown-linux-gnu"));
    assert!(read("packaging/about/about.hbs").contains("{{#each overview}}"));
}

/// Etiqueta `<link data-trunk rel="rust" href="Cargo.toml" …>` del cliente (la del propio
/// paquete, no la del worker, que apunta a `../figure-worker/Cargo.toml`). Se inspecciona SOLO
/// ella: el comentario del archivo menciona `data-bin` como texto.
fn client_trunk_link(html: &str) -> Option<&str> {
    html.match_indices("<link").find_map(|(start, _)| {
        let rest = &html[start..];
        let tag = &rest[..rest.find('>')? + 1];
        (tag.contains("data-trunk")
            && tag.contains("rel=\"rust\"")
            && tag.contains("href=\"Cargo.toml\""))
        .then_some(tag)
    })
}

#[test]
fn la_guarda_distingue_la_etiqueta_del_cliente_de_comentarios_y_worker() {
    let html = concat!(
        "<!-- no se declara `data-bin` -->
",
        "<link data-trunk rel=\"rust\" href=\"Cargo.toml\" data-target-name=\"x\" />
",
        "<link data-trunk rel=\"rust\" href=\"../figure-worker/Cargo.toml\" data-bin=\"w\" />
",
    );
    let tag = client_trunk_link(html).expect("encuentra la etiqueta del cliente");
    assert!(tag.contains("data-target-name"), "ve los atributos de SU etiqueta");
    assert!(!tag.contains("data-bin"), "ni los del worker ni los del comentario");
    assert_eq!(client_trunk_link("<html></html>"), None);
}

#[test]
fn index_html_no_declara_nombre_de_binario_para_trunk() {
    let html = read("client/index.html");
    let tag = client_trunk_link(&html).expect("index.html enlaza el Cargo.toml del cliente");
    for attr in ["data-target-name", "data-bin"] {
        assert!(
            !tag.contains(attr),
            "`{attr}` rompe `trunk build` (D7, medido en el spike): Trunk nombra              `client-<hash>.js` por el paquete, así que `index.html` no se toca"
        );
    }
}
