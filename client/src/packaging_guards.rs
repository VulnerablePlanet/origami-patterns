//! Guardas del empaquetado (change `instalador-escritorio`, lote 0).
//!
//! Leen archivos del repositorio (vía `CARGO_MANIFEST_DIR`) y fallan si la
//! configuración de licencia y versión se desvía de lo especificado. No hay
//! lógica de producción: son la red que impide que un manifiesto nuevo o un
//! `.gitignore` editado a la ligera rompan el empaquetado en silencio.

use std::fs;
use std::path::PathBuf;

/// El ADR-0016 y la marca «Superado en parte» de los ADR que supera.
mod adr;
/// Las herramientas con las que se crea el AppImage, fijadas por suma.
mod appimage_tools;
/// El paso que busca el literal de prueba en el ejecutable (`.sh` y `.ps1`).
mod check_binary;
/// `.github/dependabot.yml`: solo `github-actions`, mensual, contra `staging`.
mod dependabot;
/// El icono: maestro, derivados y cada destino que lo usa.
mod iconos;
/// El desinstalador de la plantilla NSIS: desasociar sin la macro y modo pasivo.
mod nsis_desinstalador;
/// Las herramientas con las que se crea el instalador NSIS, fijadas por suma.
mod nsis_tools;
/// `main.rs` instala el gancho de panico tras abrir el registro (P7).
mod panic_hook;
/// Las guardas de la firma y del feed (`sign`, `sign-rehearsal`, `publish`, `publish-feed`).
mod release_update;
/// Ningun archivo del repositorio (publico) nombra la carpeta personal de nadie.
mod rutas_personales;
/// Los scripts de `packaging/ci/`, ejecutados de verdad con `bash`.
#[cfg(unix)]
mod scripts;
/// `web.yml`: la web se publica solo a mano y desde `main`.
mod web;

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
fn los_13_manifiestos_heredan_version_y_licencia() {
    let members = workspace_members();
    assert_eq!(members.len(), 13, "el workspace tiene 13 miembros: {members:?}");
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
        "MIT-0",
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

// ---------------------------------------------------------------------------------------
// Lote 5: plantilla NSIS propia (spec desktop-packaging, design «Plantilla NSIS propia»).
// ---------------------------------------------------------------------------------------

const NSIS_TEMPLATE: &str = "packaging/nsis/installer.nsi";
const NSIS_PRISTINE: &str = "packaging/nsis/installer-0.11.8.nsi";

/// Extensiones de «Abrir con»: todas las que acepta `launch_args` menos `origami`, que tiene
/// asociación propia (`file-associations`). Las demás son de otros programas: NUNCA se vuelven
/// predeterminadas.
fn open_with_extensions() -> Vec<&'static str> {
    crate::launch_args::LAUNCH_EXTENSIONS.iter().copied().filter(|e| *e != "origami").collect()
}

/// Líneas de `text` sin espacios laterales y sin comentarios NSIS (`;`) ni líneas vacías.
fn nsis_code_lines(text: &str) -> Vec<&str> {
    text.lines().map(str::trim).filter(|l| !l.starts_with(';') && !l.is_empty()).collect()
}

/// Extensiones `X` de cada `Software\Classes\.X\OpenWithProgids` que aparece en `text`.
fn open_with_progids_extensions(text: &str) -> std::collections::BTreeSet<String> {
    const OPEN: &str = r"Software\Classes\.";
    const CLOSE: &str = r"\OpenWithProgids";
    let mut out = std::collections::BTreeSet::new();
    for line in nsis_code_lines(text) {
        let mut rest = line;
        while let Some(i) = rest.find(OPEN) {
            let after = &rest[i + OPEN.len()..];
            if let Some(j) = after.find(CLOSE) {
                if !after[..j].contains(['\\', '"', ' ']) {
                    out.insert(after[..j].to_string());
                }
            }
            rest = after;
        }
    }
    out
}

#[test]
fn la_plantilla_pristina_es_la_base_documentada_de_0_11_8() {
    // Los defectos que la plantilla propia corrige tienen que seguir presentes en la copia de
    // referencia: si alguien «arregla» la prístina, el `diff` de la próxima subida miente.
    let base = read(NSIS_PRISTINE);
    assert!(base.contains(r#"StrCpy $INSTDIR "$LOCALAPPDATA\${PRODUCTNAME}""#));
    assert!(base.contains("{{#each association.ext as |ext| ~}}"), "bug H4 intacto");
    assert!(base.contains("{{#if appdata_paths}}"));
    assert!(!base.contains("; BASE: cargo-packager"), "la prístina no lleva encabezado propio");
}

#[test]
fn la_plantilla_declara_su_base_y_difiere_de_la_pristina() {
    let own = read(NSIS_TEMPLATE);
    assert!(
        own.starts_with("; BASE: cargo-packager 0.11.8 installer.nsi"),
        "el encabezado fija la versión base del packager (la guarda del CI la compara)"
    );
    assert_ne!(own, read(NSIS_PRISTINE), "la plantilla propia debe aplicar la tabla del diseño");
}

#[test]
fn la_plantilla_instala_por_usuario_en_local_programs() {
    let own = read(NSIS_TEMPLATE);
    let lines = nsis_code_lines(&own);
    assert!(
        lines.contains(&r#"StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${PRODUCTNAME}""#),
        r"INSTDIR por usuario debe ser `$LOCALAPPDATA\Programs\${{PRODUCTNAME}}`"
    );
    assert!(
        !own.contains(r#""$LOCALAPPDATA\${PRODUCTNAME}""#),
        r"queda el INSTDIR de 0.11.8 (`$LOCALAPPDATA\${{PRODUCTNAME}}`, sin Programs)"
    );
}

#[test]
fn desinstalar_nunca_borra_datos_del_usuario() {
    let own = read(NSIS_TEMPLATE);
    let code = nsis_code_lines(&own).join("\n").to_ascii_lowercase();
    for banned in ["rmdir /r ", "appdata_paths", "deleteappdata"] {
        assert!(
            !code.contains(banned),
            "la plantilla contiene `{banned}`: el desinstalador no puede tocar proyectos, \
             config.json, caché ni registros"
        );
    }
}

/// Comando de apertura bien formado, tal como se escribe en NSIS: `"exe" "%1"`.
const QUOTED_OPEN_COMMAND: &str = r#""$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\"""#;

#[test]
fn el_comando_de_apertura_entrecomilla_el_ejecutable() {
    let own = read(NSIS_TEMPLATE);
    // `INSTDIR` lleva espacios («Origami Patterns»): sin comillas el shell parte la ruta.
    assert!(
        !own.contains(r#".exe $\"%1"#),
        r#"el comando de `.origami` pasa el exe SIN comillas (`...exe $\"%1$\"`)"#
    );
    assert!(
        own.contains(r#"APP_ASSOCIATE "{{ext}}""#) && own.contains(QUOTED_OPEN_COMMAND),
        "falta el comando `\"exe\" \"%1\"` entrecomillado en APP_ASSOCIATE"
    );
}

#[test]
fn abrir_con_cubre_exactamente_las_extensiones_de_launch_args() {
    let own = read(NSIS_TEMPLATE);
    let expected: std::collections::BTreeSet<String> =
        open_with_extensions().into_iter().map(String::from).collect();
    assert_eq!(
        open_with_progids_extensions(&own),
        expected,
        "las extensiones de `OpenWithProgids` deben ser las de `launch_args` menos `origami`"
    );
    let lines = nsis_code_lines(&own);
    for ext in &expected {
        let key = format!(r#""Software\Classes\.{ext}\OpenWithProgids""#);
        assert!(
            lines.iter().any(|l| l.starts_with("WriteRegStr SHCTX")
                && l.contains(&key)
                && l.contains(r#""OrigamiPatterns.Import""#)),
            ".{ext}: falta registrar `OrigamiPatterns.Import` en OpenWithProgids"
        );
        assert!(
            lines.iter().any(|l| l.starts_with("DeleteRegValue SHCTX")
                && l.contains(&key)
                && l.contains(r#""OrigamiPatterns.Import""#)),
            ".{ext}: falta la limpieza del valor en el desinstalador"
        );
        // NUNCA el valor predeterminado de la extensión: es del programa que el usuario eligió.
        let bare = format!(r#""Software\Classes\.{ext}""#);
        assert!(
            !lines.iter().any(|l| l.starts_with("WriteRegStr") && l.contains(&bare)),
            ".{ext}: la plantilla escribe en la clave de la extensión (predeterminado)"
        );
    }
}

#[test]
fn abrir_con_registra_progid_y_lo_limpia() {
    let own = read(NSIS_TEMPLATE);
    let lines = nsis_code_lines(&own);
    let has = |prefix: &str, needle: &str| {
        lines.iter().any(|l| l.starts_with(prefix) && l.contains(needle))
    };
    assert!(has(
        "WriteRegStr SHCTX",
        r#""Software\Classes\OrigamiPatterns.Import\shell\open\command""#
    ));
    assert!(has("DeleteRegKey SHCTX", r#""Software\Classes\OrigamiPatterns.Import""#));
    assert!(has("DeleteRegKey SHCTX", r#""Software\Classes\Applications\origami-patterns.exe""#));
    assert!(own.contains("SHChangeNotify") || own.contains("UPDATEFILEASSOC"));
}

#[test]
fn el_desinstalador_itera_las_extensiones_de_cada_asociacion() {
    let own = read(NSIS_TEMPLATE);
    // 0.11.8 itera `association.ext` (no existe): el bloque de desasociar sale VACÍO (H4).
    assert!(
        !own.contains("association.ext as"),
        "itera `association.ext`, que no existe en el modelo de datos del packager"
    );
    assert_eq!(
        own.matches("{{#each association.extensions as |ext| ~}}").count(),
        2,
        "una iteración al instalar y otra al desinstalar"
    );
}

// ---------------------------------------------------------------------------------------
// Lote 5: `[package.metadata.packager]` de `client/Cargo.toml` (claves verificadas contra
// cargo-packager 0.11.8: `deny_unknown_fields`, una clave mal escrita aborta TODO el packager).
// ---------------------------------------------------------------------------------------

/// Texto de `[package.metadata.packager]` y sus subtablas (`.nsis`, `.deb`), sin comentarios.
/// Vacío si la tabla no existe.
fn packager_metadata() -> String {
    let manifest = read("client/Cargo.toml");
    let mut out = String::new();
    let mut inside = false;
    for line in manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t.starts_with("[package.metadata.packager");
        }
        if inside && !t.starts_with('#') {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Versión de cargo-packager que declara el encabezado `; BASE: cargo-packager X.Y.Z ...`.
fn nsis_base_version(template: &str) -> Option<&str> {
    template.lines().next()?.strip_prefix("; BASE: cargo-packager ")?.split_whitespace().next()
}

/// Versiones fijadas con `cargo install cargo-packager ... --version X` en un workflow.
fn ci_packager_versions(ci: &str) -> Vec<String> {
    ci.lines()
        .filter(|l| l.contains("cargo install") && l.contains("cargo-packager"))
        .filter_map(|l| {
            let rest = l.split("--version").nth(1)?;
            Some(rest.split_whitespace().next()?.trim_matches(['"', '\'']).to_string())
        })
        .collect()
}

#[test]
fn la_metadata_del_empaquetado_existe() {
    assert!(
        packager_metadata().contains("[package.metadata.packager]"),
        "client/Cargo.toml no declara `[package.metadata.packager]`"
    );
}

#[test]
fn la_metadata_no_declara_appdata_paths() {
    let meta = packager_metadata();
    assert!(!meta.is_empty(), "sin metadata del packager");
    for banned in ["appdata-paths", "appdata_paths", "appdataPaths"] {
        assert!(!meta.contains(banned), "`{banned}` haría que el desinstalador borrase datos");
    }
}

#[test]
fn file_associations_solo_declara_origami() {
    let meta = packager_metadata();
    assert!(meta.contains("file-associations"), "falta `file-associations` (la de `.origami`)");
    assert_eq!(meta.matches("extensions").count(), 1, "una sola asociación");
    assert!(
        meta.contains(r#"extensions = ["origami"]"#),
        "`.cp/.fold/.svg/.pdf` son de otros programas: solo van en «Abrir con» de la plantilla"
    );
}

#[test]
fn el_instalador_es_por_usuario_con_la_plantilla_propia() {
    let meta = packager_metadata();
    assert!(
        meta.contains(r#"installer-mode = "currentUser""#),
        "la clave es `installer-mode` (NO `install-mode`, que aborta el packager)"
    );
    assert!(!meta.contains("install-mode"), "`install-mode` no existe en 0.11.8");
    assert!(meta.contains(r#"template = "../packaging/nsis/installer.nsi""#));
}

#[test]
fn el_identificador_es_fijo_y_no_depende_del_autor() {
    let meta = packager_metadata();
    // Sin `identifier` el packager lo deriva del primer autor: cambiaría al cambiar `authors`.
    assert!(meta.contains(r#"identifier = "com.origamipatterns.editor""#));
    assert!(meta.contains(r#"product-name = "Origami Patterns""#));
}

#[test]
fn el_deb_declara_dependencias_plantilla_desktop_y_archivos() {
    let meta = packager_metadata();
    for dep in [r#""libc6 (>= 2.35)""#, r#""libgcc-s1""#, r#""libwayland-client0""#] {
        assert!(meta.contains(dep), "falta la dependencia {dep} en `deb.depends`");
    }
    assert!(meta.contains(r#"desktop-template = "../packaging/linux/origami-patterns.desktop""#));
    assert!(meta.contains(
        r#""../packaging/linux/origami-patterns.xml" = "usr/share/mime/packages/origami-patterns.xml""#
    ));
    assert!(
        meta.contains(r#""../LICENSE" = "usr/share/doc/origami-patterns/copyright""#),
        "el .deb sale sin copyright si no se declara en `deb.files`"
    );
}

/// Sin `long-description` el packager escribe una segunda linea ` (none)` en `Description:` del
/// `.deb` (`package/deb/mod.rs` de 0.11.8). La clave es `long-description` (alias de serde del
/// `Config`; los structs llevan `deny_unknown_fields`).
#[test]
fn el_deb_lleva_descripcion_larga_y_no_sale_con_none() {
    let meta = packager_metadata();
    let long = meta
        .lines()
        .find_map(|l| l.trim().strip_prefix("long-description = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .expect("falta `long-description = \"...\"` en `[package.metadata.packager]`");
    assert!(long.trim().len() >= 40, "la descripcion larga debe describir el editor: {long:?}");
    assert!(!long.contains("(none)"), "{long:?}");
}

#[test]
fn el_comentario_de_bevy_no_fija_la_version_de_la_toolchain() {
    // Un numero en el comentario se quedo viejo (decia 1.94.1 con la toolchain en 1.97.1): la
    // fuente de verdad es `rust-toolchain.toml`.
    let manifest = read("client/Cargo.toml");
    assert!(!manifest.contains("1.94.1"), "numero de toolchain obsoleto en client/Cargo.toml");
    assert!(
        manifest.contains("rust-toolchain.toml"),
        "el comentario de Bevy debe remitir a `rust-toolchain.toml`"
    );
}

#[test]
fn el_maintainer_del_deb_sale_de_authors_del_workspace() {
    // El packager rellena `authors` con los del paquete y los escribe en `Maintainer:`; el spike
    // lo vio VACÍO porque el cliente no tenía `authors`.
    let manifest = read("client/Cargo.toml");
    assert!(package_inherits(&manifest, "authors"), "`authors.workspace = true`");
    assert!(read("Cargo.toml").contains("authors = [\""), "el workspace declara al menos un autor");
    assert!(!packager_metadata().contains("authors"), "no se pisa `authors` en la metadata");
}

#[test]
fn las_rutas_de_la_metadata_apuntan_a_archivos_versionados() {
    let meta = packager_metadata();
    // Relativas a `client/` (donde está el Cargo.toml). `packaging/generated/` lo crea el CI.
    for rel in [
        "packaging/icons/icon.png",
        "packaging/nsis/installer.nsi",
        "packaging/linux/origami-patterns.desktop",
        "packaging/linux/origami-patterns.xml",
        "LICENSE",
        "THIRD_PARTY_NOTICES.md",
    ] {
        assert!(meta.contains(&format!("../{rel}")), "la metadata no referencia `../{rel}`");
        assert!(repo_root().join(rel).is_file(), "`{rel}` no existe en el repositorio");
    }
    assert!(
        meta.contains("../packaging/generated/THIRD_PARTY_LICENSES.html"),
        "el HTML de licencias de terceros va como recurso (lo genera el CI)"
    );
}

#[test]
fn la_base_de_la_plantilla_coincide_con_la_version_del_packager_de_la_ci() {
    let template = read(NSIS_TEMPLATE);
    let base =
        nsis_base_version(&template).expect("la plantilla declara `; BASE: cargo-packager X`");
    assert!(
        repo_root().join(format!("packaging/nsis/installer-{base}.nsi")).is_file(),
        "falta la copia prístina `installer-{base}.nsi` de la base declarada"
    );
    // Subir el packager sin rehacer la plantilla en el mismo commit rompe esto.
    let versiones = ci_packager_versions(&read(WF_REL));
    assert!(!versiones.is_empty(), "`{WF_REL}` no instala cargo-packager: la guarda iria en vacio");
    for v in versiones {
        assert_eq!(v, base, "`{WF_REL}` instala cargo-packager {v}, la plantilla es de {base}");
    }
}

#[test]
fn la_guarda_de_version_lee_encabezado_y_ci() {
    assert_eq!(
        nsis_base_version("; BASE: cargo-packager 0.11.8 installer.nsi\n; x"),
        Some("0.11.8")
    );
    assert_eq!(nsis_base_version("; otra cosa"), None);
    let ci = "script:\n  - cargo install cargo-packager --locked --version 0.11.9\n  - cargo install cargo-about\n  - cargo packager --release\n";
    assert_eq!(ci_packager_versions(ci), vec!["0.11.9".to_string()]);
    assert!(ci_packager_versions("script:\n  - cargo build\n").is_empty());
}

/// Posiciones de cada `{{` precedido por UNA sola barra (`\{{x}}`): en Handlebars eso es una
/// expresión ESCAPADA, que sale literal en el `.nsi` en vez de sustituirse. La ruta de NSIS
/// necesita `\\{{x}}` (la primera barra es el separador, la segunda escapa a la expresión).
fn escaped_mustaches(template: &str) -> Vec<usize> {
    let bytes = template.as_bytes();
    (2..bytes.len().saturating_sub(1))
        .filter(|&i| {
            bytes[i] == b'{'
                && bytes[i + 1] == b'{'
                && bytes[i - 1] == b'\\'
                && bytes[i - 2] != b'\\'
        })
        .collect()
}

#[test]
fn ninguna_expresion_handlebars_queda_escapada_por_una_barra() {
    let own = read(NSIS_TEMPLATE);
    let bad: Vec<_> = escaped_mustaches(&own)
        .into_iter()
        .map(|i| own[i.saturating_sub(40)..(i + 30).min(own.len())].replace('\n', " "))
        .collect();
    assert!(
        bad.is_empty(),
        r"`\{{{{x}}}}` sale LITERAL en el .nsi (se escribe `\\{{{{x}}}}`): {bad:?}"
    );
}

#[test]
fn la_guarda_de_expresiones_escapadas_distingue_una_y_dos_barras() {
    assert_eq!(escaped_mustaches(r"a\{{x}}").len(), 1);
    assert!(escaped_mustaches(r"a\\{{x}}").is_empty());
    assert!(escaped_mustaches(r"a.{{x}}").is_empty());
}

/// Spec update-notice, «solo escritorio»: la web NO compila el modulo de consulta ni lo registra.
/// La linea anterior a `pub mod update_check;` (lib.rs) y a la del plugin (main.rs) debe ser el
/// `cfg` que excluye wasm32. El codigo de produccion de `update_check` no nombra `ehttp` en
/// ningun archivo (el transporte es `ureq`, solo en `transport.rs`).
#[test]
fn el_aviso_de_actualizacion_no_compila_en_la_web() {
    let previous_line = |text: &str, needle: &str| {
        let lines: Vec<&str> = text.lines().collect();
        let i = lines.iter().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle}"));
        lines[i - 1].trim().to_string()
    };
    let gate = r#"#[cfg(not(target_arch = "wasm32"))]"#;
    assert_eq!(previous_line(&read("client/src/lib.rs"), "pub mod update_check;"), gate);
    assert_eq!(previous_line(&read("client/src/main.rs"), "UpdateCheckPlugin"), gate);
    for (name, production) in archivos_de_update_check() {
        assert!(!production.contains("ehttp"), "`{name}` no es el adaptador de red");
    }
}

// --- Guardas del motor de actualizacion (change `actualizacion-automatica`, lote 1, 1.14) ------
//
// El motor vive en `client/src/update_check/`. Estas guardas fijan lo que NO debe volver a
// aparecer (la API de Releases, el nombre del repositorio, `ehttp`, una salida abrupta), que
// `ureq` solo se nombre en el transporte y que las dependencias de red de la actualizacion solo
// vivan en la tabla NATIVA (la web no las compila). Cada una se prueba contra el archivo real y,
// por MUTACION, contra una copia estropeada: si la mutacion no hiciera fallar la guarda, la
// guarda no estaria guardando nada.

const UPDATE_CHECK_DIR: &str = "client/src/update_check";
const ENDPOINTS_RS: &str = "client/src/update_check/endpoints.rs";
const TRANSPORT_RS: &str = "client/src/update_check/transport.rs";
const TABLA_NATIVA: &str = r#"[target.'cfg(not(target_arch = "wasm32"))'.dependencies]"#;

/// El codigo de PRODUCCION de un archivo: lo anterior al modulo de tests.
fn produccion(src: &str) -> &str {
    src.split("#[cfg(test)]").next().unwrap_or(src)
}

/// Los `.rs` de `update_check/` con su codigo de produccion, ordenados por nombre.
fn archivos_de_update_check() -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = fs::read_dir(repo_root().join(UPDATE_CHECK_DIR))
        .expect("existe client/src/update_check")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let src = fs::read_to_string(&p).unwrap();
            (name, produccion(&src).to_string())
        })
        .collect();
    files.sort();
    files
}

/// Valor entre comillas de `pub const <nombre>: &str = "...";` (la cadena puede ir en la linea
/// siguiente).
fn constante_str(src: &str, nombre: &str) -> Option<String> {
    let start = src.find(&format!("pub const {nombre}"))?;
    let decl = &src[start..start + src[start..].find(';')?];
    Some(decl.split('"').nth(1)?.to_string())
}

/// `UPDATE_FEED_URL`: `https`, sin credenciales ni puerto, con ruta, con el host de
/// `UPDATE_FEED_HOST`, y declarada en UN solo archivo (`otros` son los demas, ya sin tests).
fn feed_url_ok(endpoints: &str, otros: &[(String, String)]) -> Result<(), String> {
    let url = constante_str(produccion(endpoints), "UPDATE_FEED_URL")
        .ok_or("endpoints.rs no declara `pub const UPDATE_FEED_URL`")?;
    let host = constante_str(produccion(endpoints), "UPDATE_FEED_HOST")
        .ok_or("endpoints.rs no declara `pub const UPDATE_FEED_HOST`")?;
    let resto = url.strip_prefix("https://").ok_or_else(|| format!("{url:?} no es https"))?;
    let (autoridad, ruta) =
        resto.split_once('/').ok_or_else(|| format!("{url:?} no lleva ruta"))?;
    if autoridad.contains(['@', ':']) {
        return Err(format!("{url:?} lleva credenciales o puerto"));
    }
    if autoridad != host || host.is_empty() || ruta.is_empty() {
        return Err(format!("{url:?} no es del host {host:?}"));
    }
    for (name, src) in otros {
        if name != "endpoints.rs" && (src.contains("const UPDATE_FEED_") || src.contains(&host)) {
            return Err(format!("`{name}` repite la URL o el host del feed: un solo sitio"));
        }
    }
    Ok(())
}

/// Lo que NO puede aparecer en el codigo de produccion de `update_check/`.
const PROHIBIDO_EN_UPDATE_CHECK: [&str; 8] = [
    "api.github.com",
    "RELEASE_REPO",
    "LATEST_RELEASE_URL",
    "GITHUB_API_VERSION",
    "parse_latest_release",
    "VulnerablePlanet/origami-patterns",
    "ehttp",
    "process::exit",
];

fn sin_rastro_prohibido(files: &[(String, String)]) -> Result<(), String> {
    for (name, src) in files {
        for term in PROHIBIDO_EN_UPDATE_CHECK {
            if src.contains(term) {
                return Err(format!("`{name}` (produccion) contiene `{term}`"));
            }
        }
    }
    Ok(())
}

/// ¿El codigo usa la crate `ureq` (`ureq::...` o `use ureq`)? Nombrarla en un comentario o dentro de
/// un identificador propio (`ureq_http`) no cuenta: lo que se vigila es el uso de la crate.
fn usa_ureq(src: &str) -> bool {
    src.contains("ureq::") || src.contains("use ureq")
}

/// `ureq` solo se usa en `transport.rs` (y ahi SI, o la guarda no vigilaria nada).
fn ureq_solo_en_transport(files: &[(String, String)]) -> Result<(), String> {
    for (name, src) in files {
        let nombra = usa_ureq(src);
        if name == "transport.rs" && !nombra {
            return Err("`transport.rs` ya no usa `ureq`: la guarda no vigila nada".to_string());
        }
        if name != "transport.rs" && nombra {
            return Err(format!("`{name}` usa `ureq`: solo el transporte"));
        }
    }
    Ok(())
}

/// Dependencias del actualizador que la web NO compila: SOLO en la tabla nativa.
const DEPS_SOLO_NATIVAS: [&str; 3] = ["ureq", "base64", "minisign-verify"];

/// `ureq`, `base64` y `minisign-verify` en `client/Cargo.toml`: SOLO bajo la tabla nativa, y en ella.
fn deps_solo_en_tabla_nativa(cargo_cliente: &str) -> Result<(), String> {
    let mut tabla = String::new();
    let mut vistas: Vec<(String, String)> = Vec::new();
    for line in cargo_cliente.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            tabla = l.to_string();
        } else if !l.starts_with('#') {
            for dep in DEPS_SOLO_NATIVAS {
                if l.strip_prefix(dep).is_some_and(|r| r.trim_start().starts_with('=')) {
                    vistas.push((dep.to_string(), tabla.clone()));
                }
            }
        }
    }
    for dep in DEPS_SOLO_NATIVAS {
        let donde: Vec<&String> = vistas.iter().filter(|(d, _)| d == dep).map(|(_, t)| t).collect();
        if donde != [&TABLA_NATIVA.to_string()] {
            return Err(format!("`{dep}` debe estar SOLO en {TABLA_NATIVA}: esta en {donde:?}"));
        }
    }
    Ok(())
}

fn ok_en_update_check(r: Result<(), String>) {
    if let Err(e) = r {
        panic!("update_check: {e}");
    }
}

#[test]
fn update_feed_url_tiene_su_forma_y_se_declara_en_un_solo_archivo() {
    ok_en_update_check(feed_url_ok(&read(ENDPOINTS_RS), &archivos_de_update_check()));
}

#[test]
fn mutacion_estropear_la_url_del_feed_hace_fallar_la_guarda() {
    let endpoints = read(ENDPOINTS_RS);
    let otros = archivos_de_update_check();
    feed_url_ok(&endpoints, &otros).unwrap_or_else(|e| panic!("{e}"));
    let url = constante_str(&endpoints, "UPDATE_FEED_URL").unwrap();
    for (nombre, mala) in [
        ("http", url.replacen("https://", "http://", 1)),
        ("puerto", url.replacen("github.io/", "github.io:8443/", 1)),
        ("credenciales", url.replacen("https://", "https://usuario@", 1)),
        ("otro host", url.replacen("vulnerableplanet", "otro", 1)),
        ("sin ruta", "https://vulnerableplanet.github.io".to_string()),
    ] {
        let mutada = endpoints.replacen(&url, &mala, 1);
        assert_ne!(mutada, endpoints, "{nombre}: la mutacion no cambio nada");
        assert!(feed_url_ok(&mutada, &otros).is_err(), "{nombre}");
    }
    // Declarada en un segundo archivo: tambien falla.
    let mut dos = otros.clone();
    dos.push(("otro.rs".to_string(), "pub const UPDATE_FEED_URL: &str = \"x\";".to_string()));
    assert!(feed_url_ok(&endpoints, &dos).is_err());
    let mut host = otros;
    host.push((
        "otro.rs".to_string(),
        "const H: &str = \"vulnerableplanet.github.io\";".to_string(),
    ));
    assert!(feed_url_ok(&endpoints, &host).is_err());
}

#[test]
fn update_check_no_nombra_la_api_ni_el_repo_ni_ehttp_ni_sale_de_golpe() {
    ok_en_update_check(sin_rastro_prohibido(&archivos_de_update_check()));
}

#[test]
fn mutacion_cada_termino_prohibido_hace_fallar_la_guarda() {
    let limpios = archivos_de_update_check();
    sin_rastro_prohibido(&limpios).unwrap_or_else(|e| panic!("{e}"));
    for term in PROHIBIDO_EN_UPDATE_CHECK {
        let mut sucios = limpios.clone();
        sucios[0].1.push_str(&format!("\nconst X: &str = \"{term}\";\n"));
        assert!(sin_rastro_prohibido(&sucios).is_err(), "{term}");
    }
}

#[test]
fn un_termino_prohibido_en_los_tests_no_cuenta() {
    // La guarda mira SOLO la produccion: `produccion` corta en el modulo de tests.
    let src = "fn x() {}\n#[cfg(test)]\nmod tests { const X: &str = \"api.github.com\"; }\n";
    let files = vec![("a.rs".to_string(), produccion(src).to_string())];
    assert_eq!(sin_rastro_prohibido(&files), Ok(()));
    let en_produccion = "const X: &str = \"api.github.com\";\n#[cfg(test)]\nmod tests {}\n";
    let files = vec![("a.rs".to_string(), produccion(en_produccion).to_string())];
    assert!(sin_rastro_prohibido(&files).is_err());
}

#[test]
fn ureq_solo_se_nombra_en_el_transporte() {
    ok_en_update_check(ureq_solo_en_transport(&archivos_de_update_check()));
}

#[test]
fn mutacion_nombrar_ureq_fuera_del_transporte_o_quitarlo_de_el_falla() {
    let limpios = archivos_de_update_check();
    ureq_solo_en_transport(&limpios).unwrap_or_else(|e| panic!("{e}"));
    assert!(limpios.iter().any(|(n, _)| n == "transport.rs"));
    for i in 0..limpios.len() {
        if limpios[i].0 == "transport.rs" {
            continue;
        }
        let mut sucios = limpios.clone();
        sucios[i].1.push_str("\nuse ureq::Agent;\n");
        assert!(ureq_solo_en_transport(&sucios).is_err(), "{}", limpios[i].0);
    }
    let sin = limpios
        .iter()
        .map(|(n, s)| {
            (n.clone(), if n == "transport.rs" { s.replace("ureq", "xx") } else { s.clone() })
        })
        .collect::<Vec<_>>();
    assert!(ureq_solo_en_transport(&sin).is_err(), "transport.rs sin ureq");
    // Y el codigo real del transporte esta ahi.
    assert!(read(TRANSPORT_RS).contains("ureq::config::Config"));
}

#[test]
fn ureq_y_base64_solo_estan_en_la_tabla_nativa() {
    ok_en_update_check(deps_solo_en_tabla_nativa(&read("client/Cargo.toml")));
}

#[test]
fn mutacion_mover_ureq_o_base64_fuera_de_la_tabla_nativa_falla() {
    // Con LF: en Windows el checkout puede traer CRLF y las sustituciones de abajo no casarian.
    let cargo = read("client/Cargo.toml").replace("\r\n", "\n");
    deps_solo_en_tabla_nativa(&cargo).unwrap_or_else(|e| panic!("{e}"));
    for dep in ["ureq", "base64", "minisign-verify"] {
        let linea = cargo
            .lines()
            .find(|l| l.starts_with(&format!("{dep} =")))
            .unwrap_or_else(|| panic!("`{dep}` no esta en Cargo.toml"))
            .to_string();
        // Fuera: movido a `[dependencies]` (la tabla comun, que la web SI compila).
        let comun = cargo.replacen(&format!("{linea}\n"), "", 1).replacen(
            "[dependencies]\n",
            &format!("[dependencies]\n{linea}\n"),
            1,
        );
        assert!(deps_solo_en_tabla_nativa(&comun).is_err(), "{dep} en [dependencies]");
        // Duplicado en la tabla de wasm.
        let wasm = cargo.replacen(
            "[target.'cfg(target_arch = \"wasm32\")'.dependencies]\n",
            &format!("[target.'cfg(target_arch = \"wasm32\")'.dependencies]\n{linea}\n"),
            1,
        );
        assert!(deps_solo_en_tabla_nativa(&wasm).is_err(), "{dep} en la tabla wasm");
        // Quitado del todo.
        let sin = cargo.replacen(&format!("{linea}\n"), "", 1);
        assert!(deps_solo_en_tabla_nativa(&sin).is_err(), "{dep} ausente");
    }
}

// --- Guardas de la firma y las claves (change `actualizacion-automatica`, lote 2, 2.11) ----------
//
// Fijan que la confianza del actualizador es EXACTAMENTE lo versionado: las dos claves publicas de
// `packaging/keys/`, ninguna privada en el repositorio, y que el modo de depuracion del E2E (las
// variables `ORIGAMI_UPDATE_TEST_*`) no pueda existir en una build de release. Como el resto, cada
// una se prueba contra los archivos reales y, por MUTACION, contra una copia estropeada.

const KEYS_RS: &str = "client/src/update_check/keys.rs";
const CLAVES_DIR: &str = "packaging/keys";
const TESTDATA_DIR: &str = "client/src/update_check/testdata";
/// IDs de las dos claves reales (tarea 0.2): los que minisign imprime al generarlas.
const ID_PRINCIPAL: &str = "AF05B142A5A6D8FB";
const ID_RESERVA: &str = "6B836BABA0B8FACB";
const INCLUDE_PRINCIPAL: &str = "../../../packaging/keys/principal.pub";
const INCLUDE_RESERVA: &str = "../../../packaging/keys/reserva.pub";

fn base64_de(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Rutas de los `include_str!("...")` del texto, en orden.
fn includes_de(src: &str) -> Vec<String> {
    const ABRE: &str = "include_str!(\"";
    let mut out = Vec::new();
    let mut resto = src;
    while let Some(i) = resto.find(ABRE) {
        resto = &resto[i + ABRE.len()..];
        let Some(fin) = resto.find('"') else { break };
        out.push(resto[..fin].to_string());
        resto = &resto[fin..];
    }
    out
}

/// `keys.rs` embebe EXACTAMENTE las dos `.pub` versionadas (principal y luego reserva) y la carpeta
/// no guarda ninguna otra: `nombres` son los `.pub` que hay en `packaging/keys/`.
fn keys_embebe_las_dos_pub(keys_rs: &str, nombres: &[String]) -> Result<(), String> {
    let prod = produccion(keys_rs);
    let includes = includes_de(prod);
    if includes != [INCLUDE_PRINCIPAL, INCLUDE_RESERVA] {
        return Err(format!(
            "keys.rs debe embeber exactamente [{INCLUDE_PRINCIPAL}, {INCLUDE_RESERVA}], embebe {includes:?}"
        ));
    }
    // Y cada constante lleva SU archivo (no la una por la otra).
    for (constante, ruta) in
        [("PRINCIPAL_PUB", INCLUDE_PRINCIPAL), ("RESERVA_PUB", INCLUDE_RESERVA)]
    {
        let decl = prod
            .find(&format!("pub const {constante}"))
            .ok_or_else(|| format!("keys.rs no declara `pub const {constante}`"))?;
        let primera = includes_de(&prod[decl..]).into_iter().next();
        if primera.as_deref() != Some(ruta) {
            return Err(format!("`{constante}` debe embeber {ruta}, embebe {primera:?}"));
        }
    }
    if nombres != ["principal.pub", "reserva.pub"] {
        return Err(format!(
            "{CLAVES_DIR}/ debe tener solo principal.pub y reserva.pub: {nombres:?}"
        ));
    }
    Ok(())
}

/// ID (hexadecimal, como lo imprime minisign) de una clave publica, leido de SUS BYTES.
fn id_de_clave(texto: &str) -> Result<String, String> {
    use base64::Engine as _;
    let cuerpo = texto.lines().nth(1).ok_or("falta la segunda linea (la clave)")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(cuerpo.trim())
        .map_err(|e| format!("la clave no es base64: {e}"))?;
    if bytes.len() != 42 || &bytes[..2] != b"Ed" {
        return Err(format!("no es una clave publica Ed25519 de minisign ({} bytes)", bytes.len()));
    }
    // Los 8 bytes del ID van en little-endian; minisign los imprime del ultimo al primero.
    Ok(bytes[2..10].iter().rev().map(|b| format!("{b:02X}")).collect())
}

/// Las dos claves reales: sus IDs son los esperados (el del comentario y el de los bytes), son
/// distintas entre si y ninguna es una de las de prueba (`de_prueba`, texto de cada `.pub`).
fn claves_reales_ok(principal: &str, reserva: &str, de_prueba: &[String]) -> Result<(), String> {
    let cuerpo = |t: &str| t.lines().nth(1).unwrap_or("").trim().to_string();
    for (nombre, texto, esperado) in
        [("principal", principal, ID_PRINCIPAL), ("reserva", reserva, ID_RESERVA)]
    {
        let de_bytes = id_de_clave(texto).map_err(|e| format!("{nombre}: {e}"))?;
        if de_bytes != esperado {
            return Err(format!(
                "{nombre}: los bytes son de la clave {de_bytes}, no de {esperado}"
            ));
        }
        let comentario = texto.lines().next().unwrap_or("");
        if comentario != format!("untrusted comment: minisign public key {esperado}") {
            return Err(format!(
                "{nombre}: el comentario no declara el ID {esperado}: {comentario:?}"
            ));
        }
    }
    if cuerpo(principal) == cuerpo(reserva) {
        return Err("la principal y la reserva son la misma clave".to_string());
    }
    for (i, prueba) in de_prueba.iter().enumerate() {
        let c = cuerpo(prueba);
        if c == cuerpo(principal) || c == cuerpo(reserva) {
            return Err(format!("la clave de prueba #{i} es una de las dos claves reales"));
        }
    }
    Ok(())
}

/// Los `.pub` embebidos van en LF (`bytes` sin `\r`) y `.gitattributes` lo impone, y deja los datos
/// de prueba sin traducir (`-text`) y el script en LF.
fn pub_en_lf(bytes: &[(String, Vec<u8>)], gitattributes: &str) -> Result<(), String> {
    for (nombre, contenido) in bytes {
        if contenido.contains(&b'\r') {
            return Err(format!("{nombre} tiene CRLF: el binario embeberia otros bytes"));
        }
    }
    // Atributos de la regla que empieza por `patron` (la ultima manda en git; aqui solo hay una).
    let atributos = |patron: &str| -> Option<Vec<String>> {
        gitattributes
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.strip_prefix(patron))
            .find(|resto| resto.starts_with(char::is_whitespace))
            .map(|resto| resto.split_whitespace().map(str::to_string).collect())
    };
    let tiene = |attrs: &[String], a: &str| attrs.iter().any(|x| x == a);
    let claves = atributos("packaging/keys/*.pub")
        .ok_or(".gitattributes no tiene regla para packaging/keys/*.pub")?;
    if !tiene(&claves, "text") || !tiene(&claves, "eol=lf") {
        return Err(format!("las claves necesitan `text eol=lf`: {claves:?}"));
    }
    let datos = atributos("client/src/update_check/testdata/*")
        .ok_or(".gitattributes no tiene regla para los datos de prueba")?;
    if !tiene(&datos, "-text") {
        return Err(format!("los datos de prueba necesitan `-text`: {datos:?}"));
    }
    let script = atributos("client/src/update_check/testdata/generar.sh")
        .ok_or(".gitattributes no tiene regla para generar.sh")?;
    if !tiene(&script, "text") || !tiene(&script, "eol=lf") {
        return Err(format!("generar.sh necesita `text eol=lf`: {script:?}"));
    }
    Ok(())
}

/// Ninguna clave PRIVADA minisign en `files` (nombre, contenido). Sin excepciones: ni siquiera de
/// prueba (`generar.sh` las crea en un directorio temporal del contenedor).
fn sin_claves_privadas(files: &[(String, Vec<u8>)]) -> Result<(), String> {
    // El cuerpo de una clave secreta empieza por `Ed` + el algoritmo de derivacion (`Sc` con
    // contrasena, dos ceros sin ella: `-W`) + `B2`. Se calcula, no se escribe, para que este
    // archivo no contenga lo que busca. NO depende del comentario, que se puede editar.
    let prefijos = [
        base64_de(&[0x45, 0x64, 0x53, 0x63, 0x42, 0x32]),
        base64_de(&[0x45, 0x64, 0x00, 0x00, 0x42, 0x32]),
    ];
    // Una clave real son 212 caracteres; la prosa que la menciona no llega ni de lejos.
    const LARGO_MINIMO: usize = 150;
    let es_base64 = |l: &str| l.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b));
    let frase = frase_de_clave_secreta();
    for (nombre, bytes) in files {
        let texto = String::from_utf8_lossy(bytes);
        let lineas: Vec<&str> = texto.lines().map(str::trim).collect();
        for (i, l) in lineas.iter().enumerate() {
            if l.len() >= LARGO_MINIMO && prefijos.iter().any(|p| l.starts_with(p.as_str())) {
                return Err(format!(
                    "{nombre}:{}: parece el cuerpo de una clave privada minisign",
                    i + 1
                ));
            }
            // Con el comentario de minisign encima: la siguiente linea larga en base64 es la clave.
            if l.contains(&frase) {
                let siguiente = lineas[i + 1..].iter().find(|s| !s.is_empty());
                if siguiente.is_some_and(|s| s.len() >= LARGO_MINIMO && es_base64(s)) {
                    return Err(format!(
                        "{nombre}:{}: comentario de clave privada minisign",
                        i + 1
                    ));
                }
            }
        }
    }
    Ok(())
}

/// `ORIGAMI_UPDATE_TEST_` solo aparece dentro de items bajo `#[cfg(debug_assertions)]` en el
/// codigo de PRODUCCION de `files`, y aparece al menos una vez (si no, la guarda no vigila nada).
fn test_env_solo_bajo_cfg(files: &[(String, String)]) -> Result<(), String> {
    const NOMBRE: &str = concat!("ORIGAMI_UPDATE_", "TEST_");
    let mut vistas = 0;
    for (archivo, src) in files {
        let regiones = regiones_cfg_debug(src);
        for (i, _) in src.match_indices(NOMBRE) {
            vistas += 1;
            if !regiones.iter().any(|&(desde, hasta)| desde <= i && i < hasta) {
                let linea = src[..i].matches('\n').count() + 1;
                return Err(format!(
                    "{archivo}:{linea}: `{NOMBRE}*` fuera de un item `#[cfg(debug_assertions)]`"
                ));
            }
        }
    }
    if vistas == 0 {
        return Err(format!("ningun `{NOMBRE}*` en el codigo: la guarda no vigila nada"));
    }
    Ok(())
}

/// Tramos `[desde, hasta)` del texto que son un item (o un bloque) con la linea EXACTA
/// `#[cfg(debug_assertions)]` encima (`cfg(not(debug_assertions))` no cuenta).
fn regiones_cfg_debug(src: &str) -> Vec<(usize, usize)> {
    let mut regiones = Vec::new();
    let mut desplazamiento = 0;
    for linea in src.split_inclusive('\n') {
        if linea.trim() == "#[cfg(debug_assertions)]" {
            if let Some(fin) = fin_del_item(src, desplazamiento + linea.len()) {
                regiones.push((desplazamiento, fin));
            }
        }
        desplazamiento += linea.len();
    }
    regiones
}

/// Donde acaba el item que empieza en `desde`: en el `;` de nivel 0 o en la `}` que cierra su
/// primera `{`. Salta comentarios de linea y cadenas (las llaves de `format!` van entre comillas).
fn fin_del_item(src: &str, desde: usize) -> Option<usize> {
    let b = src.as_bytes();
    let (mut i, mut nivel) = (desde, 0i32);
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' => nivel += 1,
            b'}' => {
                nivel -= 1;
                if nivel == 0 {
                    return Some(i + 1);
                }
            }
            b';' if nivel == 0 => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

fn nombres_pub(dir: &str) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(repo_root().join(dir))
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "pub"))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Texto de cada `.pub` de los datos de prueba.
fn pub_de_prueba() -> Vec<String> {
    nombres_pub(TESTDATA_DIR).iter().map(|n| read(&format!("{TESTDATA_DIR}/{n}"))).collect()
}

/// Todos los archivos del repositorio (versionados o nuevos y no ignorados), con su contenido.
/// Hasta 1 MiB cada uno: una clave privada ocupa unos 300 bytes.
fn archivos_del_repo() -> Vec<(String, Vec<u8>)> {
    let out = std::process::Command::new("git")
        .args(["ls-files", "--cached", "--others", "--exclude-standard", "-z"])
        .current_dir(repo_root())
        .output()
        .expect("`git` esta disponible (las guardas lo usan para listar los archivos)");
    assert!(out.status.success(), "git ls-files fallo");
    String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|n| !n.is_empty())
        .filter_map(|n| {
            let path = repo_root().join(n);
            let small = fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= 1 << 20)?;
            let _ = small;
            Some((n.to_string(), fs::read(&path).ok()?))
        })
        .collect()
}

/// Los `.rs` de `client/src/` (recursivo) con su codigo de produccion, SIN `packaging_guards.rs`:
/// es un archivo solo de pruebas y cita la variable a proposito para vigilarla.
fn fuentes_de_client_en_produccion() -> Vec<(String, String)> {
    fn recorre(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for e in fs::read_dir(dir).expect("client/src").filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                recorre(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs")
                && p.file_name().is_some_and(|n| n != "packaging_guards.rs")
            {
                let src = fs::read_to_string(&p).unwrap();
                let rel = p.strip_prefix(repo_root()).unwrap().to_string_lossy().replace('\\', "/");
                out.push((rel, produccion(&src).to_string()));
            }
        }
    }
    let mut out = Vec::new();
    recorre(&repo_root().join("client/src"), &mut out);
    out.sort();
    out
}

fn ok_o_panico(r: Result<(), String>) {
    if let Err(e) = r {
        panic!("{e}");
    }
}

/// Con LF: en Windows el checkout puede traer CRLF y las sustituciones no casarian.
fn lf(texto: &str) -> String {
    texto.replace("\r\n", "\n")
}

#[test]
fn keys_rs_embebe_exactamente_las_dos_pub_versionadas() {
    ok_o_panico(keys_embebe_las_dos_pub(&read(KEYS_RS), &nombres_pub(CLAVES_DIR)));
    assert_eq!(nombres_pub(CLAVES_DIR), ["principal.pub", "reserva.pub"]);
}

#[test]
fn mutacion_cambiar_lo_que_embebe_keys_rs_falla() {
    let keys = lf(&read(KEYS_RS));
    let nombres = nombres_pub(CLAVES_DIR);
    ok_o_panico(keys_embebe_las_dos_pub(&keys, &nombres));
    assert_eq!(includes_de(produccion(&keys)), [INCLUDE_PRINCIPAL, INCLUDE_RESERVA]);
    let mut casos: Vec<(&str, String, Vec<String>)> = vec![
        // La principal apunta a la reserva (dos veces la misma).
        ("misma clave dos veces", keys.replacen(INCLUDE_PRINCIPAL, INCLUDE_RESERVA, 1), nombres.clone()),
        // Una ruta que ya no es la versionada.
        (
            "otra ruta",
            keys.replacen(INCLUDE_RESERVA, "testdata/prueba-reserva.pub", 1),
            nombres.clone(),
        ),
        (
            "ruta de la principal cambiada",
            keys.replacen(INCLUDE_PRINCIPAL, "../../../packaging/keys/principal-vieja.pub", 1),
            nombres.clone(),
        ),
        // Un tercer include.
        (
            "tercer include",
            keys.replacen(
                "/// Las claves de produccion",
                "const EXTRA: &str = include_str!(\"../../../packaging/keys/otra.pub\");\n/// Las claves de produccion",
                1,
            ),
            nombres.clone(),
        ),
        // Una `.pub` de mas, o de menos, en la carpeta.
        ("pub de mas", keys.clone(), [nombres.clone(), vec!["otra.pub".to_string()]].concat()),
        ("pub de menos", keys.clone(), nombres[..1].to_vec()),
    ];
    // Los cuerpos de los tests tambien cuentan: un include SOLO dentro de `mod tests` no vale
    // como include de produccion.
    casos.push((
        "sin includes en produccion",
        keys.replace("include_str!", "concat!"),
        nombres.clone(),
    ));
    for (nombre, texto, carpeta) in casos {
        assert!((&texto, &carpeta) != (&keys, &nombres), "{nombre}: la mutacion no cambio nada");
        assert!(keys_embebe_las_dos_pub(&texto, &carpeta).is_err(), "{nombre}");
    }
}

#[test]
fn las_dos_claves_reales_tienen_su_id_son_distintas_y_no_son_las_de_prueba() {
    let principal = read(&format!("{CLAVES_DIR}/principal.pub"));
    let reserva = read(&format!("{CLAVES_DIR}/reserva.pub"));
    let prueba = pub_de_prueba();
    assert!(prueba.len() >= 3, "las claves de prueba existen: {}", prueba.len());
    ok_o_panico(claves_reales_ok(&principal, &reserva, &prueba));
    assert_eq!(id_de_clave(&principal).unwrap(), ID_PRINCIPAL);
    assert_eq!(id_de_clave(&reserva).unwrap(), ID_RESERVA);
}

#[test]
fn mutacion_estropear_las_claves_reales_hace_fallar_la_guarda() {
    let principal = lf(&read(&format!("{CLAVES_DIR}/principal.pub")));
    let reserva = lf(&read(&format!("{CLAVES_DIR}/reserva.pub")));
    let prueba = pub_de_prueba();
    ok_o_panico(claves_reales_ok(&principal, &reserva, &prueba));
    let cuerpo = |t: &str| t.lines().nth(1).unwrap().to_string();
    let casos: Vec<(&str, String, String)> = vec![
        ("la principal es la reserva", reserva.clone(), reserva.clone()),
        ("la reserva es la principal", principal.clone(), principal.clone()),
        ("intercambiadas", reserva.clone(), principal.clone()),
        (
            "comentario con otro ID",
            principal.replacen(ID_PRINCIPAL, "0000000000000000", 1),
            reserva.clone(),
        ),
        (
            "bytes de otra clave bajo el ID de la principal",
            principal.replacen(&cuerpo(&principal), &cuerpo(&reserva), 1),
            reserva.clone(),
        ),
        ("la principal es una de prueba", prueba[0].clone(), reserva.clone()),
        ("la reserva es una de prueba", principal.clone(), prueba[1].clone()),
        ("clave ilegible", "no es una clave".to_string(), reserva.clone()),
    ];
    for (nombre, p, r) in casos {
        assert!(claves_reales_ok(&p, &r, &prueba).is_err(), "{nombre}");
    }
}

#[test]
fn los_pub_embebidos_van_en_lf_y_gitattributes_lo_impone() {
    let bytes: Vec<(String, Vec<u8>)> = nombres_pub(CLAVES_DIR)
        .into_iter()
        .map(|n| {
            let path = format!("{CLAVES_DIR}/{n}");
            (path.clone(), fs::read(repo_root().join(path)).unwrap())
        })
        .collect();
    assert_eq!(bytes.len(), 2);
    ok_o_panico(pub_en_lf(&bytes, &read(".gitattributes")));
}

#[test]
fn mutacion_crlf_o_sin_regla_en_gitattributes_falla() {
    let bytes: Vec<(String, Vec<u8>)> = nombres_pub(CLAVES_DIR)
        .into_iter()
        .map(|n| {
            let path = format!("{CLAVES_DIR}/{n}");
            (path.clone(), fs::read(repo_root().join(path)).unwrap())
        })
        .collect();
    let ga = lf(&read(".gitattributes"));
    ok_o_panico(pub_en_lf(&bytes, &ga));
    // Un `.pub` con CRLF (lo que escribe minisign en Windows).
    let mut con_crlf = bytes.clone();
    con_crlf[1].1 =
        String::from_utf8(con_crlf[1].1.clone()).unwrap().replace('\n', "\r\n").into_bytes();
    assert_ne!(con_crlf, bytes);
    assert!(pub_en_lf(&con_crlf, &ga).is_err(), "CRLF");
    // La regla de las claves, quitada o debilitada.
    let regla = "packaging/keys/*.pub text eol=lf";
    assert!(ga.contains(regla));
    for (nombre, mala) in [
        ("sin regla", ga.replace(regla, "")),
        ("sin eol=lf", ga.replace(regla, "packaging/keys/*.pub text")),
        ("-text", ga.replace(regla, "packaging/keys/*.pub -text")),
        ("eol=crlf", ga.replace(regla, "packaging/keys/*.pub text eol=crlf")),
        // Los datos de prueba: sin `-text`, un checkout con autocrlf los corromperia.
        (
            "testdata traducible",
            ga.replace(
                "client/src/update_check/testdata/* -text",
                "client/src/update_check/testdata/* text",
            ),
        ),
        (
            "script sin LF",
            ga.replace("testdata/generar.sh text eol=lf", "testdata/generar.sh text"),
        ),
    ] {
        assert_ne!(mala, ga, "{nombre}: la mutacion no cambio nada");
        assert!(pub_en_lf(&bytes, &mala).is_err(), "{nombre}");
    }
}

/// Una clave privada minisign de EJEMPLO (los mismos 158 bytes de forma que la real, con el
/// relleno que sea): se construye en tiempo de ejecucion para que este archivo no contenga el
/// texto que la guarda busca. `kdf` es `Sc` con contrasena y `00 00` sin ella (`-W`).
fn clave_privada_de_ejemplo(kdf: [u8; 2], comentario: Option<&str>) -> Vec<u8> {
    let mut cuerpo = vec![0x45, 0x64, kdf[0], kdf[1], 0x42, 0x32];
    cuerpo.resize(158, 7);
    let mut texto = String::new();
    if let Some(c) = comentario {
        texto.push_str(&format!("untrusted comment: {c}\n"));
    }
    texto.push_str(&base64_de(&cuerpo));
    texto.push('\n');
    texto.into_bytes()
}

/// Lo que minisign escribe como comentario de una clave secreta (con o sin contrasena). Partido
/// en dos para que no aparezca entero en este archivo.
fn frase_de_clave_secreta() -> String {
    concat!("minisign encrypted ", "secret key").to_string()
}

#[test]
fn el_repositorio_no_contiene_ninguna_clave_privada() {
    let files = archivos_del_repo();
    // Sin excepciones: esta guarda tambien lee su propio archivo y los datos de prueba.
    for esperado in
        ["client/src/packaging_guards.rs", "client/src/update_check/testdata/generar.sh"]
    {
        assert!(files.iter().any(|(n, _)| n == esperado), "{esperado} se escanea");
    }
    ok_o_panico(sin_claves_privadas(&files));
}

#[test]
fn mutacion_una_clave_privada_en_cualquier_forma_hace_fallar_la_guarda() {
    let limpios = vec![("a.txt".to_string(), b"nada".to_vec())];
    ok_o_panico(sin_claves_privadas(&limpios));
    let frase = frase_de_clave_secreta();
    let casos: Vec<(&str, Vec<u8>)> = vec![
        ("con contrasena", clave_privada_de_ejemplo(*b"Sc", Some(&frase))),
        ("sin contrasena (-W)", clave_privada_de_ejemplo([0, 0], Some(&frase))),
        // El comentario se puede editar: el cuerpo la delata igual.
        ("comentario editado", clave_privada_de_ejemplo(*b"Sc", Some("mi clave"))),
        ("sin comentario", clave_privada_de_ejemplo([0, 0], None)),
        // El cuerpo con otro algoritmo de derivacion: la frase del comentario la delata.
        ("kdf desconocida bajo el comentario", clave_privada_de_ejemplo(*b"XX", Some(&frase))),
        // Con CRLF (minisign en Windows).
        (
            "con CRLF",
            String::from_utf8(clave_privada_de_ejemplo(*b"Sc", Some(&frase)))
                .unwrap()
                .replace('\n', "\r\n")
                .into_bytes(),
        ),
        // Dentro de un archivo mas grande.
        (
            "dentro de otro archivo",
            [
                b"# notas\n\n".to_vec(),
                clave_privada_de_ejemplo([0, 0], Some(&frase)),
                b"\nfin\n".to_vec(),
            ]
            .concat(),
        ),
    ];
    for (nombre, bytes) in casos {
        let mut sucios = limpios.clone();
        sucios.push(("secreta.key".to_string(), bytes));
        assert!(sin_claves_privadas(&sucios).is_err(), "{nombre}");
    }
}

#[test]
fn la_guarda_de_claves_privadas_no_se_dispara_con_lo_que_no_lo_es() {
    let frase = frase_de_clave_secreta();
    let publica = lf(&read(&format!("{CLAVES_DIR}/principal.pub")));
    let no_son: Vec<(&str, Vec<u8>)> = vec![
        ("clave publica", publica.into_bytes()),
        // La documentacion menciona la frase: sin el cuerpo de una clave detras no es una clave.
        (
            "prosa con la frase",
            format!("el comentario es `{frase}` en ambas formas\n").into_bytes(),
        ),
        ("la frase y una linea corta", format!("untrusted comment: {frase}\nRWQ=\n").into_bytes()),
        ("una firma", b"untrusted comment: signature from minisign secret key\nRUQabc\n".to_vec()),
        ("binario", vec![0u8, 255, 10, 13, 0, 1, 2]),
    ];
    for (nombre, bytes) in no_son {
        ok_o_panico(
            sin_claves_privadas(&[(nombre.to_string(), bytes)])
                .map_err(|e| format!("{nombre}: {e}")),
        );
    }
}

#[test]
fn la_variable_de_prueba_solo_existe_bajo_cfg_debug_assertions() {
    ok_o_panico(test_env_solo_bajo_cfg(&fuentes_de_client_en_produccion()));
}

#[test]
fn mutacion_la_variable_de_prueba_fuera_del_cfg_hace_fallar_la_guarda() {
    let limpios = fuentes_de_client_en_produccion();
    ok_o_panico(test_env_solo_bajo_cfg(&limpios));
    let i = limpios.iter().position(|(n, _)| n.ends_with("update_check/keys.rs")).unwrap();
    let keys = lf(&limpios[i].1);
    let con = |texto: String| {
        let mut v = limpios.clone();
        v[i].1 = texto;
        v
    };
    // Quitar el `cfg` del modulo que lee las variables (el caso de la spec).
    let sin_cfg =
        keys.replacen("\n#[cfg(debug_assertions)]\npub mod prueba", "\npub mod prueba", 1);
    assert_ne!(sin_cfg, keys, "la mutacion no cambio nada");
    assert!(test_env_solo_bajo_cfg(&con(sin_cfg)).is_err(), "sin cfg");
    // Un `cfg` de otra cosa no cuenta.
    let otro_cfg = keys.replacen(
        "\n#[cfg(debug_assertions)]\npub mod prueba",
        "\n#[cfg(not(debug_assertions))]\npub mod prueba",
        1,
    );
    assert_ne!(otro_cfg, keys);
    assert!(test_env_solo_bajo_cfg(&con(otro_cfg)).is_err(), "cfg(not(debug_assertions))");
    // La variable citada fuera de cualquier region, aunque sea en un comentario o en otro archivo.
    let literal = concat!("ORIGAMI_UPDATE_", "TEST_FEED");
    for (nombre, extra) in [
        ("constante suelta", format!("\nconst X: &str = \"{literal}\";\n")),
        ("comentario suelto", format!("\n// {literal}\n")),
        ("lectura directa", format!("\nfn f() {{ let _ = std::env::var(\"{literal}\"); }}\n")),
    ] {
        let mut suelto = limpios.clone();
        let j = suelto.iter().position(|(n, _)| n.ends_with("update_check/driver.rs")).unwrap();
        suelto[j].1.push_str(&extra);
        assert!(test_env_solo_bajo_cfg(&suelto).is_err(), "{nombre}");
    }
    // Y la guarda no vigila nada si la variable desaparece del todo.
    let sin_variable: Vec<(String, String)> = limpios
        .iter()
        .map(|(n, s)| (n.clone(), s.replace("ORIGAMI_UPDATE_TEST_", "OTRA_")))
        .collect();
    assert!(test_env_solo_bajo_cfg(&sin_variable).is_err(), "sin la variable");
}

#[test]
fn la_guarda_de_cfg_acepta_la_variable_dentro_de_un_item_con_cfg() {
    let literal = concat!("ORIGAMI_UPDATE_", "TEST_FEED");
    let src = format!(
        "#[cfg(debug_assertions)]\npub const A: &str = \"{literal}\";\n\n#[cfg(debug_assertions)]\npub mod prueba {{\n    pub fn f() {{ let _ = \"{literal}\"; }}\n}}\n"
    );
    assert_eq!(test_env_solo_bajo_cfg(&[("a.rs".to_string(), src)]), Ok(()));
    // Un item con cfg NO cubre al siguiente.
    let dos = format!(
        "#[cfg(debug_assertions)]\npub const A: &str = \"{literal}\";\npub const B: &str = \"{literal}\";\n"
    );
    assert!(test_env_solo_bajo_cfg(&[("a.rs".to_string(), dos)]).is_err());
}

/// Spec desktop-logging, «sin consola en release»: el subsistema `windows` solo con
/// `debug_assertions` apagado. Pura para poder probar la variante SIN la línea.
fn has_windows_subsystem(src: &str) -> bool {
    src.lines().any(|l| {
        l.trim() == r#"#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]"#
    })
}

#[test]
fn la_guarda_del_subsistema_detecta_la_ausencia_de_la_linea() {
    let sin_la_linea = "fn main() {}\n// windows_subsystem = \"windows\" solo en un comentario\n";
    assert!(!has_windows_subsystem(sin_la_linea));
    let con_la_linea = "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]\n";
    assert!(has_windows_subsystem(con_la_linea));
    // Sin `not(debug_assertions)` el desarrollo perdería la consola.
    assert!(!has_windows_subsystem("#![cfg_attr(windows, windows_subsystem = \"windows\")]\n"));
}

#[test]
fn main_conserva_el_subsistema_windows_en_release() {
    assert!(
        has_windows_subsystem(&read("client/src/main.rs")),
        "main.rs perdió `#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]`: \
         el .exe de release abriría una consola"
    );
}

#[test]
fn el_deb_instala_las_licencias_de_terceros_en_la_ruta_estandar_de_debian() {
    assert!(
        packager_metadata().contains(
            r#""../packaging/generated/THIRD_PARTY_LICENSES.html" = "usr/share/doc/origami-patterns/THIRD_PARTY_LICENSES.html""#
        ),
        "el .deb debe llevar THIRD_PARTY_LICENSES.html en usr/share/doc/origami-patterns/"
    );
}

// ---------------------------------------------------------------------------------------------
// GUARDAS DE `.github/workflows/*.yml` (change `migracion-github`, lote 1).
//
// Sin parser YAML (no hay dependencia y no se justifica una por esto), se trocea el texto por indentacion. Un workflow de Actions tiene
// DOS niveles que importan: las claves de columna 0 (`on`, `permissions`, `concurrency`, `jobs`)
// y, bajo `jobs:`, las de DOS espacios (los jobs). Cada guarda mira el texto de SU bloque.
// ---------------------------------------------------------------------------------------------

const WF_CI: &str = ".github/workflows/ci.yml";

/// Lineas utiles de un workflow: sin lineas vacias ni comentarios de linea completa.
fn wf_lines(wf: &str) -> Vec<&str> {
    wf.lines()
        .map(str::trim_end)
        .filter(|l| !l.trim_start().is_empty() && !l.trim_start().starts_with('#'))
        .collect()
}

/// Bloques de columna 0 `(clave, texto)`; el texto incluye la linea de la clave.
fn wf_top(wf: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in wf_lines(wf) {
        let top = !line.starts_with(' ') && !line.starts_with('-') && !line.starts_with('\t');
        match line.split_once(':') {
            Some((key, _)) if top => {
                out.push((key.trim().trim_matches('"').to_string(), format!("{line}\n")));
            }
            _ => {
                if let Some((_, body)) = out.last_mut() {
                    body.push_str(line);
                    body.push('\n');
                }
            }
        }
    }
    out
}

/// Jobs `(nombre, texto)`: las claves de DOS espacios bajo `jobs:`.
fn wf_jobs(wf: &str) -> Vec<(String, String)> {
    let Some((_, jobs)) = wf_top(wf).into_iter().find(|(k, _)| k == "jobs") else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = Vec::new();
    for line in jobs.lines().skip(1) {
        let key = line
            .strip_prefix("  ")
            .filter(|r| !r.starts_with(' ') && !r.starts_with('-'))
            .and_then(|r| r.split_once(':'));
        if let Some((name, _)) = key {
            out.push((name.trim().to_string(), format!("{line}\n")));
        } else if let Some((_, body)) = out.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    out
}

#[test]
fn el_lector_de_workflows_separa_claves_de_columna_0_y_jobs_de_dos_espacios() {
    let wf = "# c\nname: CI\non:\n  push:\n    branches: [main]\n\njobs:\n  uno:\n    runs-on: x\n    steps:\n      - run: a\n  # otro\n  dos:\n    runs-on: y\npermissions:\n  contents: read\n";
    let top: Vec<_> = wf_top(wf).into_iter().map(|(k, _)| k).collect();
    assert_eq!(top, ["name", "on", "jobs", "permissions"]);
    let jobs = wf_jobs(wf);
    let names: Vec<_> = jobs.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(names, ["uno", "dos"]);
    assert!(jobs[0].1.contains("- run: a"), "el cuerpo de `uno` incluye sus pasos");
    assert!(!jobs[0].1.contains("runs-on: y"), "no se cuela el cuerpo de `dos`");
    // Una clave de dos espacios FUERA de `jobs:` (la de `on`) no es un job.
    assert!(!names.contains(&"push"));
    assert!(wf_jobs("name: x\n").is_empty());
}

// --- `ci.yml`: guardas (tareas 1.8 y 1.10) ---------------------------------------------------
//
// Cada regla es una funcion PURA `wf -> Result<(), String>` (el texto del workflow entra, el
// motivo del fallo sale). Asi cada una se prueba dos veces: contra el `ci.yml` real y contra una
// COPIA MUTADA de el que debe hacerla fallar. Una guarda que nunca ha fallado no demuestra nada.

/// Los jobs de `ci.yml`: los 9 de la antigua `.gitlab-ci.yml` (D4 del diseno, en su orden) y
/// `client-trunk-build` (change `correcciones-v0-1-1`, P6). La cifra vive SOLO aqui.
const WF_JOBS_DE_CI: [&str; 10] = [
    "engine-test",
    "lint-fmt",
    "lint-clippy",
    "lint-clippy-client",
    "client-test",
    "client-wasm-build",
    "figure-worker-wasm-build",
    "persistence-test",
    "db-migrate",
    "client-trunk-build",
];

/// Comando de la puerta matematica: la que NO compila el cliente.
const WF_COMANDO_MOTOR: &str = "cargo test --workspace --exclude client --profile ci";

/// Texto de un job de un workflow por nombre.
fn wf_job(wf: &str, name: &str) -> Result<String, String> {
    wf_jobs(wf)
        .into_iter()
        .find(|(k, _)| k == name)
        .map(|(_, body)| body)
        .ok_or_else(|| format!("el workflow no declara el job `{name}`"))
}

/// Comandos de un bloque: cada linea sin el `- ` de lista ni el `run: ` (cubre `run: cmd` y los
/// bloques `run: |`, donde el comando va solo en su linea).
fn wf_comandos(block: &str) -> Vec<String> {
    block
        .lines()
        .map(|l| l.trim())
        .map(|l| l.strip_prefix("- ").unwrap_or(l))
        .map(|l| l.strip_prefix("run: ").unwrap_or(l).trim().to_string())
        .collect()
}

fn wf_comprueba_jobs_de_ci(wf: &str) -> Result<(), String> {
    let names: Vec<String> = wf_jobs(wf).into_iter().map(|(k, _)| k).collect();
    for want in WF_JOBS_DE_CI {
        if !names.iter().any(|n| n == want) {
            return Err(format!("falta el job `{want}` (hay {names:?})"));
        }
    }
    if names.len() != WF_JOBS_DE_CI.len() {
        return Err(format!(
            "`ci.yml` debe tener exactamente {} jobs, tiene {names:?}",
            WF_JOBS_DE_CI.len()
        ));
    }
    Ok(())
}

/// El job que construye la web con `trunk`: independiente, con el binario fijado por SHA256 y con
/// `dist/` comprobado (spec ci-pipeline «los jobs de CI con los mismos comandos»).
fn wf_comprueba_trunk(wf: &str) -> Result<(), String> {
    let job = wf_job(wf, "client-trunk-build")?;
    if job.lines().any(|l| l.trim_start().starts_with("needs:")) {
        return Err("`client-trunk-build` no depende de otro job (corre en paralelo)".into());
    }
    let cmds = wf_comandos(&job);
    let hay = |p: &str| cmds.iter().any(|c| c.contains(p));
    if hay("cargo install") {
        return Err("trunk se baja precompilado, no con `cargo install`".into());
    }
    if !hay("/releases/download/v0.21.14/") {
        return Err("la URL de trunk debe llevar la version fija `/v0.21.14/`".into());
    }
    if !cmds.iter().any(|c| c.contains("sha256sum -c") && !c.contains("||")) {
        return Err("falta `sha256sum -c` (sin `||`) sobre el binario de trunk".into());
    }
    let es_suma = |w: &str| {
        let w = w.trim_matches('"');
        w.len() == 64 && w.chars().all(|ch| matches!(ch, '0'..='9' | 'a'..='f'))
    };
    if !cmds.iter().any(|c| c.split_whitespace().any(es_suma)) {
        return Err("falta la suma SHA256 fija (64 hex) de trunk".into());
    }
    if !hay("trunk build --release") {
        return Err("falta `trunk build --release`".into());
    }
    for nombre in [
        "client-*.js",
        "client-*_bg.wasm",
        "figure-worker.js",
        "figure-worker_bg.wasm",
        "figure-worker_loader.js",
    ] {
        if !hay(nombre) {
            return Err(format!("`dist/` se comprueba sin `{nombre}`"));
        }
    }
    Ok(())
}

fn wf_comprueba_puerta_matematica(wf: &str) -> Result<(), String> {
    let job = wf_job(wf, "engine-test")?;
    if wf_comandos(&job).iter().any(|c| c == WF_COMANDO_MOTOR) {
        Ok(())
    } else {
        Err(format!("`engine-test` debe ejecutar exactamente `{WF_COMANDO_MOTOR}`"))
    }
}

fn wf_comprueba_disparadores(wf: &str) -> Result<(), String> {
    let on = wf_top(wf)
        .into_iter()
        .find(|(k, _)| k == "on")
        .map(|(_, b)| b)
        .ok_or("`ci.yml` no declara `on:`")?;
    for need in ["pull_request:", "push:", "workflow_dispatch:"] {
        if !on.lines().any(|l| l.trim() == need) {
            return Err(format!("`on:` debe declarar `{need}`"));
        }
    }
    // Ni etiquetas (la verificacion de una etiqueta es la de su rama) ni `pull_request_target`
    // (corre con secretos y permisos de escritura sobre codigo de un fork).
    if on.lines().any(|l| l.trim().starts_with("tags")) {
        return Err("`ci.yml` no debe dispararse con etiquetas (`tags`)".into());
    }
    if wf_lines(wf).iter().any(|l| l.contains("pull_request_target")) {
        return Err("`ci.yml` no debe usar `pull_request_target`".into());
    }
    Ok(())
}

fn wf_comprueba_runners_hospedados(wf: &str) -> Result<(), String> {
    for line in wf_lines(wf) {
        if line.contains("self-hosted") {
            return Err(format!("runner propio prohibido: `{}`", line.trim()));
        }
        let runs_on = line.trim().strip_prefix("runs-on:").unwrap_or("");
        if runs_on.contains("-latest") {
            return Err(format!("`runs-on` debe fijar version, no `*-latest`: `{}`", line.trim()));
        }
    }
    Ok(())
}

fn wf_comprueba_permisos(wf: &str) -> Result<(), String> {
    let perms = wf_top(wf)
        .into_iter()
        .find(|(k, _)| k == "permissions")
        .map(|(_, b)| b)
        .ok_or("falta `permissions:` a nivel de workflow")?;
    if perms == "permissions:\n  contents: read\n" {
        Ok(())
    } else {
        Err(format!("`permissions` debe ser solo `contents: read`, es:\n{perms}"))
    }
}

/// Versiones `x.y.z` de una linea (fragmentos de digitos con exactamente dos puntos).
fn wf_versiones(line: &str) -> Vec<String> {
    line.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|t| t.trim_matches('.'))
        .filter(|t| t.split('.').count() == 3 && t.split('.').all(|p| p.parse::<u32>().is_ok()))
        .map(str::to_string)
        .collect()
}

/// Ninguna linea de Rust fija una version distinta del canal ni uno flotante.
fn wf_comprueba_versiones_rust(wf: &str, channel: &str) -> Result<(), String> {
    for line in wf_lines(wf) {
        let low = line.to_lowercase();
        if low.contains("uses:") {
            continue;
        }
        let es_rust = low.contains("toolchain") || low.contains("rustc") || low.contains("rust:");
        if !es_rust {
            continue;
        }
        for flotante in ["stable", "latest", "nightly", "beta"] {
            if low.contains(flotante) {
                return Err(format!("toolchain flotante `{flotante}`: `{}`", line.trim()));
            }
        }
        for v in wf_versiones(line) {
            if v != channel {
                return Err(format!("version de Rust {v} != {channel}: `{}`", line.trim()));
            }
        }
    }
    Ok(())
}

fn wf_comprueba_toolchain(wf: &str, channel: &str) -> Result<(), String> {
    wf_comprueba_versiones_rust(wf, channel)?;
    // `rust-toolchain.toml` es la UNICA fuente: todo job que invoca cargo la instala sin
    // argumentos (rustup lee el archivo) como primer paso de Rust.
    for (name, body) in wf_jobs(wf) {
        let usa_cargo = wf_comandos(&body).iter().any(|c| c.starts_with("cargo "));
        let instala = wf_comandos(&body).iter().any(|c| c == "rustup toolchain install");
        if usa_cargo && !instala {
            return Err(format!("`{name}` usa cargo sin `rustup toolchain install` a secas"));
        }
    }
    Ok(())
}

/// Valor de cada `uses:` sin el comentario final.
fn wf_usos(wf: &str) -> Vec<(String, bool)> {
    wf_lines(wf)
        .into_iter()
        .filter_map(|l| l.trim().strip_prefix("- ").unwrap_or(l.trim()).strip_prefix("uses:"))
        .map(|rest| {
            let (value, comment) = match rest.split_once('#') {
                Some((v, c)) => (v.trim(), c.trim()),
                None => (rest.trim(), ""),
            };
            (value.to_string(), !comment.is_empty())
        })
        .collect()
}

fn wf_comprueba_acciones_fijadas(wf: &str) -> Result<(), String> {
    for (value, con_version) in wf_usos(wf) {
        let sha = value.split_once('@').map(|(_, s)| s).unwrap_or("");
        let es_sha = sha.len() == 40 && sha.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        if !es_sha {
            return Err(format!("`uses: {value}` no esta fijado por SHA de 40 hex"));
        }
        if !con_version {
            return Err(format!("`uses: {value}` no anota la version en un comentario"));
        }
    }
    Ok(())
}

fn wf_comprueba_sin_secretos(wf: &str) -> Result<(), String> {
    for line in wf_lines(wf) {
        for (i, _) in line.match_indices("secrets.") {
            let name: String = line[i + "secrets.".len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if name != "GITHUB_TOKEN" {
                return Err(format!("`secrets.{name}` prohibido en ci.yml (forks sin secretos)"));
            }
        }
    }
    Ok(())
}

fn wf_comprueba_concurrencia(wf: &str) -> Result<(), String> {
    let c = wf_top(wf)
        .into_iter()
        .find(|(k, _)| k == "concurrency")
        .map(|(_, b)| b)
        .ok_or("falta `concurrency:`")?;
    if c.lines().any(|l| l.trim() == "cancel-in-progress: true") && c.contains("group:") {
        Ok(())
    } else {
        Err("`concurrency` debe tener `group:` y `cancel-in-progress: true`".into())
    }
}

/// Las imagenes oficiales de Docker se bajan de su copia en ECR Public, que publica Docker mismo:
/// la descarga ANONIMA de Docker Hub desde los runners de GitHub falla por la IP compartida
/// («too many failed login attempts», «unauthorized»), y `ci.yml` no puede llevar credenciales
/// (requisito «forks sin secretos»).
const ECR_LIBRARY: &str = "public.ecr.aws/docker/library/";
const PG_IMAGE: &str = "public.ecr.aws/docker/library/postgres:16";
const LINUX_IMAGE: &str = "public.ecr.aws/docker/library/ubuntu:22.04";

/// Toda `image:`/`container:` con una imagen oficial va por [`ECR_LIBRARY`], nunca por el nombre
/// corto de Docker Hub.
fn wf_comprueba_imagenes_sin_docker_hub(wf: &str) -> Result<(), String> {
    for line in wf_lines(wf) {
        let t = line.trim();
        for key in ["image:", "container:"] {
            if let Some(img) = t.strip_prefix(key).map(str::trim) {
                if !img.is_empty() && !img.starts_with(ECR_LIBRARY) {
                    return Err(format!("`{key} {img}` sale de Docker Hub: usa `{ECR_LIBRARY}`"));
                }
            }
        }
    }
    Ok(())
}

fn wf_comprueba_postgres(wf: &str) -> Result<(), String> {
    let p = wf_job(wf, "persistence-test")?;
    if !p.contains(&format!("image: {PG_IMAGE}")) || !p.contains("DATABASE_URL:") {
        return Err(format!("`persistence-test` necesita `services.postgres` ({PG_IMAGE})"));
    }
    let d = wf_job(wf, "db-migrate")?;
    if !d.contains(&format!("container: {PG_IMAGE}")) || !d.contains(&format!("image: {PG_IMAGE}"))
    {
        return Err(format!("`db-migrate` corre en `container: {PG_IMAGE}` con su servicio"));
    }
    wf_comprueba_imagenes_sin_docker_hub(wf)?;
    if wf_comandos(&d).iter().filter(|c| c.starts_with("psql -v ON_ERROR_STOP=1 ")).count() != 3 {
        return Err("`db-migrate` aplica up, seed y down con `psql -v ON_ERROR_STOP=1`".into());
    }
    Ok(())
}

fn wf_channel() -> String {
    read("rust-toolchain.toml")
        .lines()
        .find_map(|l| l.trim().strip_prefix("channel"))
        .and_then(|v| v.split('"').nth(1))
        .expect("rust-toolchain.toml fija channel")
        .to_string()
}

/// Copia de `wf` con `from` sustituido por `to`; falla si `from` no esta (una mutacion que no
/// cambia nada probaria que la guarda pasa, no que detecta).
fn muta(wf: &str, from: &str, to: &str) -> String {
    // Solo en lineas de codigo: la cabecera de comentarios cita los mismos comandos y mutarla no
    // cambiaria nada que la guarda lea.
    let mut hecho = false;
    let lines: Vec<String> = wf
        .lines()
        .map(|l| {
            if !hecho && !l.trim_start().starts_with('#') && l.contains(from) {
                hecho = true;
                l.replacen(from, to, 1)
            } else {
                l.to_string()
            }
        })
        .collect();
    assert!(hecho, "la mutacion no aplica: `{from}` no esta en el codigo de ci.yml");
    lines.join("\n")
}

fn ok_en_ci(r: Result<(), String>) {
    if let Err(e) = r {
        panic!("{WF_CI}: {e}");
    }
}

#[test]
fn ci_declara_los_jobs_de_la_lista() {
    ok_en_ci(wf_comprueba_jobs_de_ci(&read(WF_CI)));
}

#[test]
fn ci_construye_la_web_con_trunk_fijado_y_comprueba_dist() {
    ok_en_ci(wf_comprueba_trunk(&read(WF_CI)));
}

#[test]
fn ci_la_puerta_matematica_no_compila_el_cliente() {
    ok_en_ci(wf_comprueba_puerta_matematica(&read(WF_CI)));
}

#[test]
fn ci_se_dispara_en_pr_y_push_a_main_y_staging_sin_etiquetas() {
    ok_en_ci(wf_comprueba_disparadores(&read(WF_CI)));
}

#[test]
fn ci_solo_usa_runners_hospedados_con_version() {
    ok_en_ci(wf_comprueba_runners_hospedados(&read(WF_CI)));
}

#[test]
fn ci_solo_concede_contents_read() {
    ok_en_ci(wf_comprueba_permisos(&read(WF_CI)));
}

#[test]
fn ci_la_toolchain_es_la_de_rust_toolchain_toml() {
    ok_en_ci(wf_comprueba_toolchain(&read(WF_CI), &wf_channel()));
}

#[test]
fn ci_toda_accion_va_fijada_por_sha() {
    ok_en_ci(wf_comprueba_acciones_fijadas(&read(WF_CI)));
}

#[test]
fn ci_no_referencia_secretos() {
    ok_en_ci(wf_comprueba_sin_secretos(&read(WF_CI)));
}

#[test]
fn ci_cancela_la_ejecucion_anterior() {
    ok_en_ci(wf_comprueba_concurrencia(&read(WF_CI)));
}

#[test]
fn ci_declara_postgres_para_persistencia_y_migraciones() {
    ok_en_ci(wf_comprueba_postgres(&read(WF_CI)));
}

// --- Mutaciones: cada guarda DEBE fallar ante una copia rota del `ci.yml` real ---------------

#[test]
fn mutacion_un_job_borrado_o_sobrante_rompe_la_guarda_de_la_lista() {
    let wf = read(WF_CI);
    assert!(wf_comprueba_jobs_de_ci(&muta(&wf, "  db-migrate:", "  db-migrar:")).is_err());
    let con_extra = format!("{wf}  extra:\n    runs-on: ubuntu-24.04\n");
    assert!(wf_comprueba_jobs_de_ci(&con_extra).is_err());
    // Sin el job de trunk la lista tampoco coincide.
    assert!(
        wf_comprueba_jobs_de_ci(&muta(&wf, "  client-trunk-build:", "  client-trunk:")).is_err()
    );
}

#[test]
fn mutacion_cada_pieza_del_job_de_trunk_rompe_su_guarda() {
    let wf = read(WF_CI);
    let suma = "f2b4680cd239693a646a2795e4633c625328d7b2a044fbe749fa3a2fe9e7036b";
    for (from, to) in [
        ("sha256sum -c -", "echo sin-comprobar"),
        ("sha256sum -c -", "sha256sum -c - || true"),
        (suma, "abc"),
        ("/releases/download/v0.21.14/", "/releases/download/v0.21.13/"),
        ("trunk build --release --locked", "trunk build --locked"),
        ("trunk --version", "cargo install trunk"),
        ("key: client-trunk-build", "key: client-trunk-build\n    needs: engine-test"),
        ("client-*_bg.wasm", "client-*.wasm"),
        ("figure-worker_loader.js", "figure-worker_cargador.js"),
    ] {
        assert!(
            wf_comprueba_trunk(&muta(&wf, from, to)).is_err(),
            "la mutacion `{from}` -> `{to}` debe romper la guarda de trunk"
        );
    }
}

#[test]
fn mutacion_quitar_las_banderas_de_la_puerta_matematica_la_rompe() {
    let wf = read(WF_CI);
    for (from, to) in [
        ("--workspace --exclude client --profile ci", "--workspace --profile ci"),
        ("--workspace --exclude client --profile ci", "--workspace --exclude client"),
    ] {
        assert!(wf_comprueba_puerta_matematica(&muta(&wf, from, to)).is_err());
    }
}

#[test]
fn mutacion_etiquetas_y_pull_request_target_rompen_los_disparadores() {
    let wf = read(WF_CI);
    let con_tags = muta(&wf, "push:", "push:\n    tags: ['v*']");
    assert!(wf_comprueba_disparadores(&con_tags).is_err());
    let con_target = muta(&wf, "pull_request:", "pull_request_target:");
    assert!(wf_comprueba_disparadores(&con_target).is_err());
    let sin_manual = muta(&wf, "workflow_dispatch:", "workflow_call:");
    assert!(wf_comprueba_disparadores(&sin_manual).is_err());
}

#[test]
fn mutacion_runner_propio_o_latest_rompe_la_guarda_de_runners() {
    let wf = read(WF_CI);
    assert!(wf_comprueba_runners_hospedados(&muta(&wf, "ubuntu-24.04", "self-hosted")).is_err());
    assert!(wf_comprueba_runners_hospedados(&muta(&wf, "ubuntu-24.04", "ubuntu-latest")).is_err());
}

#[test]
fn mutacion_permisos_de_mas_o_ausentes_rompen_la_guarda() {
    let wf = read(WF_CI);
    let escritura = muta(&wf, "contents: read", "contents: write");
    assert!(wf_comprueba_permisos(&escritura).is_err());
    let extra = muta(&wf, "contents: read", "contents: read\n  packages: write");
    assert!(wf_comprueba_permisos(&extra).is_err());
    assert!(wf_comprueba_permisos(&muta(&wf, "permissions:", "permisos:")).is_err());
}

#[test]
fn mutacion_toolchain_distinta_o_flotante_rompe_la_guarda() {
    let wf = read(WF_CI);
    let channel = wf_channel();
    let fija_otra = muta(&wf, "rustup toolchain install", "rustup toolchain install 1.96.0");
    assert!(wf_comprueba_toolchain(&fija_otra, &channel).is_err());
    let estable = muta(&wf, "rustup toolchain install", "rustup toolchain install stable");
    assert!(wf_comprueba_toolchain(&estable, &channel).is_err());
    // La misma version que el canal es valida, pero sin `rustup toolchain install` a secas el
    // job deja de leer `rust-toolchain.toml`.
    let con_canal =
        muta(&wf, "rustup toolchain install", &format!("rustup toolchain install {channel}"));
    assert!(wf_comprueba_toolchain(&con_canal, &channel).is_err());
    // Y un canal de referencia distinto del declarado en el workflow no puede colarse.
    let imagen = format!("{wf}\n# nota\n    image: rust:1.1.1\n");
    assert!(wf_comprueba_toolchain(&imagen, &channel).is_err());
}

#[test]
fn mutacion_accion_sin_sha_o_sin_version_rompe_la_guarda() {
    let wf = read(WF_CI);
    let sha = wf_usos(&wf).first().and_then(|(v, _)| v.split_once('@').map(|(_, s)| s.to_string()));
    let sha = sha.expect("ci.yml usa al menos una accion");
    assert!(wf_comprueba_acciones_fijadas(&muta(&wf, &sha, "v4")).is_err());
    assert!(wf_comprueba_acciones_fijadas(&muta(&wf, &sha, &sha[..39])).is_err());
    // Quitar el comentario con la version tambien la rompe.
    let borrado: String = wf
        .lines()
        .map(|l| if l.contains(&sha) { l.split(" #").next().unwrap_or(l) } else { l })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(wf_comprueba_acciones_fijadas(&borrado).is_err());
}

#[test]
fn mutacion_un_secreto_rompe_la_guarda_pero_github_token_no() {
    let wf = read(WF_CI);
    let con_secreto = format!("{wf}\n    env:\n      X: ${{{{ secrets.GITLAB_MIRROR_TOKEN }}}}\n");
    assert!(wf_comprueba_sin_secretos(&con_secreto).is_err());
    let con_token = format!("{wf}\n    env:\n      X: ${{{{ secrets.GITHUB_TOKEN }}}}\n");
    assert!(wf_comprueba_sin_secretos(&con_token).is_ok());
}

#[test]
fn mutacion_concurrencia_sin_cancelar_rompe_la_guarda() {
    let wf = read(WF_CI);
    let sin_cancelar = muta(&wf, "cancel-in-progress: true", "cancel-in-progress: false");
    assert!(wf_comprueba_concurrencia(&sin_cancelar).is_err());
    assert!(wf_comprueba_concurrencia(&muta(&wf, "concurrency:", "concurrencia:")).is_err());
}

#[test]
fn mutacion_postgres_mal_declarado_rompe_la_guarda() {
    let wf = read(WF_CI);
    assert!(wf_comprueba_postgres(&muta(
        &wf,
        "container: public.ecr.aws/docker/library/postgres:16",
        "container: public.ecr.aws/docker/library/postgres:15"
    ))
    .is_err());
    assert!(wf_comprueba_postgres(&muta(
        &wf,
        "psql -v ON_ERROR_STOP=1 -f db/seed.sql",
        "psql -f db/seed.sql"
    ))
    .is_err());
    assert!(wf_comprueba_postgres(&muta(&wf, "DATABASE_URL:", "DB_URL:")).is_err());
}

#[test]
fn el_lector_de_versiones_distingue_x_y_z_de_otros_numeros() {
    assert_eq!(wf_versiones("rustup 1.97.1 y 2.0 y v4.2.2"), ["1.97.1", "4.2.2"]);
}

// ---------------------------------------------------------------------------------------------
// GUARDAS DE `.github/workflows/release.yml` y de `packaging/ci/upload.*` (change
// `migracion-github`, lote 2, tareas 2.1 y 2.2).
//
// Mismo patron que las de `ci.yml`: cada regla es una funcion pura `wf -> Result<(), String>` que
// se prueba contra el archivo real y contra copias mutadas. Las mutaciones tocan CODIGO (nunca
// comentarios: ver `muta`), porque una mutacion que no cambia lo que la guarda lee no prueba nada.
// ---------------------------------------------------------------------------------------------

const WF_REL: &str = ".github/workflows/release.yml";

/// Los 8 jobs de `release.yml` (D12 del diseno de `actualizacion-automatica`). Ninguno mas.
const WF_JOBS_DE_RELEASE: [&str; 8] = [
    "check-tag",
    "licenses",
    "package-windows",
    "package-linux",
    "sign",
    "sign-rehearsal",
    "publish",
    "publish-feed",
];

/// Condicion que solo se cumple al empujar una etiqueta: un `workflow_dispatch` nunca la cumple.
const WF_SOLO_ETIQUETA: [&str; 2] = ["github.event_name == 'push'", "github.ref_type == 'tag'"];

/// Copia de `wf` con `from` sustituido por `to` en la primera linea de CODIGO que lo contiene a
/// partir de la linea exacta `ancla` (el encabezado de un job). Falla si no aplica.
fn muta_desde(wf: &str, ancla: &str, from: &str, to: &str) -> String {
    let mut dentro = ancla.is_empty();
    let mut hecho = false;
    let lines: Vec<String> = wf
        .lines()
        .map(|l| {
            if l == ancla {
                dentro = true;
            }
            if dentro && !hecho && !l.trim_start().starts_with('#') && l.contains(from) {
                hecho = true;
                l.replacen(from, to, 1)
            } else {
                l.to_string()
            }
        })
        .collect();
    assert!(hecho, "la mutacion no aplica: `{from}` no esta en el codigo tras `{ancla}`");
    lines.join("\n")
}

fn rel_comprueba_ocho_jobs(wf: &str) -> Result<(), String> {
    let names: Vec<String> = wf_jobs(wf).into_iter().map(|(k, _)| k).collect();
    for want in WF_JOBS_DE_RELEASE {
        if !names.iter().any(|n| n == want) {
            return Err(format!("falta el job `{want}` (hay {names:?})"));
        }
    }
    if names.len() != WF_JOBS_DE_RELEASE.len() {
        return Err(format!("`release.yml` debe tener exactamente 8 jobs, tiene {names:?}"));
    }
    Ok(())
}

fn rel_comprueba_disparadores(wf: &str) -> Result<(), String> {
    let on = wf_top(wf)
        .into_iter()
        .find(|(k, _)| k == "on")
        .map(|(_, b)| b)
        .ok_or("`release.yml` no declara `on:`")?;
    let tags: Vec<&str> = on.lines().filter(|l| l.trim().starts_with("tags")).collect();
    if tags.len() != 1 || tags[0].trim() != "tags: ['v[0-9]+.[0-9]+.[0-9]+']" {
        return Err(format!("`push` debe filtrar SOLO `v[0-9]+.[0-9]+.[0-9]+`, hay {tags:?}"));
    }
    if !on.lines().any(|l| l.trim() == "push:") {
        return Err("`on:` debe declarar `push:`".into());
    }
    if !on.lines().any(|l| l.trim() == "workflow_dispatch:") {
        return Err("`on:` debe declarar `workflow_dispatch:` sin nada detras".into());
    }
    // Sin `inputs` no hay `dry_run` que pueda hacer publicar a un disparo manual, y sin ramas ni
    // PR el release no corre en un push de rama.
    for prohibido in ["inputs", "branches", "pull_request", "schedule", "workflow_call"] {
        if on.lines().any(|l| l.trim().starts_with(prohibido)) {
            return Err(format!("`on:` no puede declarar `{prohibido}`"));
        }
    }
    Ok(())
}

fn rel_comprueba_etiqueta_obligatoria(wf: &str) -> Result<(), String> {
    // La condicion ENTERA la compara `release_update::condiciones`.
    for job in ["check-tag", "sign", "publish", "publish-feed"] {
        let body = wf_job(wf, job)?;
        let cond = body.lines().find(|l| l.trim().starts_with("if:")).unwrap_or("");
        for need in WF_SOLO_ETIQUETA {
            if !cond.contains(need) {
                return Err(format!("`{job}` debe exigir `{need}` en su `if:`, tiene `{cond}`"));
            }
        }
    }
    Ok(())
}

fn rel_comprueba_dependencias(wf: &str) -> Result<(), String> {
    for (job, deps) in [
        ("package-windows", &["check-tag", "licenses"][..]),
        ("package-linux", &["check-tag", "licenses"][..]),
        // `publish` ya no depende de los paquetes a solas, sino de que esten FIRMADOS (la cadena
        // exacta la fija `release_update::cadena`).
        ("sign", &["check-tag", "package-windows", "package-linux"][..]),
        ("publish", &["sign"][..]),
        ("publish-feed", &["publish"][..]),
    ] {
        let body = wf_job(wf, job)?;
        let needs = body.lines().find(|l| l.trim().starts_with("needs:")).unwrap_or("");
        for dep in deps {
            if !needs.contains(dep) {
                return Err(format!("`{job}` debe depender de `{dep}`, tiene `{needs}`"));
            }
        }
    }
    // Los paquetes corren aunque `check-tag` este omitido (ensayo), pero NO sin las licencias.
    for job in ["package-windows", "package-linux"] {
        let body = wf_job(wf, job)?;
        let cond = body.lines().find(|l| l.trim().starts_with("if:")).unwrap_or("");
        if !cond.contains("needs.licenses.result == 'success'")
            || !cond.contains("needs.check-tag.result")
        {
            return Err(format!("`{job}` debe condicionar a `licenses` y a `check-tag`: `{cond}`"));
        }
    }
    Ok(())
}

fn rel_comprueba_permisos(wf: &str) -> Result<(), String> {
    wf_comprueba_permisos(wf)?;
    let publish = wf_job(wf, "publish")?;
    if !publish.lines().any(|l| l.trim() == "contents: write") {
        return Err("`publish` necesita `contents: write` para crear la Release".into());
    }
    for (name, body) in wf_jobs(wf) {
        for line in body.lines().filter(|l| l.contains(": write")) {
            if name != "publish" || line.trim() != "contents: write" {
                return Err(format!("`{name}` concede `{}`: solo `publish` escribe", line.trim()));
            }
        }
    }
    Ok(())
}

fn rel_comprueba_contenedor_linux(wf: &str) -> Result<(), String> {
    let body = wf_job(wf, "package-linux")?;
    if !body.lines().any(|l| l.trim() == format!("container: {LINUX_IMAGE}")) {
        return Err(format!(
            "`package-linux` debe declarar `container: {LINUX_IMAGE}` (glibc 2.35)"
        ));
    }
    wf_comprueba_imagenes_sin_docker_hub(wf)?;
    if wf_lines(wf).iter().any(|l| l.trim().starts_with("runs-on:") && l.contains("ubuntu-22.04")) {
        return Err(
            "ningun job usa `runs-on: ubuntu-22.04`: el suelo de glibc va por contenedor".into()
        );
    }
    Ok(())
}

/// Cadenas que delatarian un resto del mecanismo anterior. Se buscan en TODO el texto, comentarios
/// incluidos: ni una explicacion debe nombrar el token del registro anterior.
const WF_RESTOS_PROHIBIDOS: [&str; 8] = [
    "CI_JOB_TOKEN",
    "RELEASE_TOKEN",
    "JOB-TOKEN",
    "CI_API_V4_URL",
    "packages/generic",
    "self-hosted",
    "glab",
    "curl --header",
];

fn sin_restos_prohibidos(nombre: &str, texto: &str) -> Result<(), String> {
    for p in WF_RESTOS_PROHIBIDOS {
        if texto.contains(p) {
            return Err(format!("`{nombre}` no puede mencionar `{p}`"));
        }
    }
    Ok(())
}

fn rel_comprueba_sin_restos(wf: &str) -> Result<(), String> {
    sin_restos_prohibidos("release.yml", wf)?;
    // Los unicos secretos son los de la firma y el feed, cada uno en su paso.
    release_update::secretos(wf)
}

fn rel_comprueba_packager(wf: &str, base: &str) -> Result<(), String> {
    for job in ["package-windows", "package-linux"] {
        let v = ci_packager_versions(&wf_job(wf, job)?);
        if v != [base] {
            return Err(format!(
                "`{job}` debe instalar cargo-packager {base} una vez, instala {v:?}"
            ));
        }
    }
    let total = ci_packager_versions(wf).len();
    if total != 2 {
        return Err(format!("solo los dos jobs de paquete instalan cargo-packager, hay {total}"));
    }
    Ok(())
}

/// Posicion de `needle` en `body`, o error con el nombre del trozo que falta.
fn rel_posicion(body: &str, needle: &str) -> Result<usize, String> {
    body.find(needle).ok_or_else(|| format!("falta `{needle}`"))
}

fn rel_comprueba_package_linux(wf: &str, channel: &str) -> Result<(), String> {
    let b = wf_job(wf, "package-linux")?;
    for need in [
        format!("--default-toolchain {channel}"),
        format!("RUSTUP_TOOLCHAIN: \"{channel}\""),
        "rustup/archive/1.29.3/".to_string(),
        "sha256sum -c".to_string(),
        "--formats deb,appimage".to_string(),
        "APPIMAGE_EXTRACT_AND_RUN".to_string(),
    ] {
        if !b.contains(&need) {
            return Err(format!("`package-linux` no contiene `{need}`"));
        }
    }
    for dep in [
        "build-essential",
        "pkg-config",
        "libwayland-dev",
        "file",
        "curl",
        "ca-certificates",
        "git",
    ] {
        if !b.split_whitespace().any(|w| w == dep) {
            return Err(format!("falta `{dep}` en el apt-get de `package-linux`"));
        }
    }
    // `actions/checkout` hace un clon real solo si `git` ya existe; sin el cae a la descarga REST.
    if rel_posicion(&b, "apt-get install")? > rel_posicion(&b, "actions/checkout@")? {
        return Err("`git` se instala ANTES de `actions/checkout` en `package-linux`".into());
    }
    Ok(())
}

fn rel_comprueba_package_windows(wf: &str) -> Result<(), String> {
    let b = wf_job(wf, "package-windows")?;
    // CADA paso de `run:` usa PowerShell 5.1 y fija `Continue`: un solo paso sin ello abortaria con
    // el primer aviso que cargo escriba en stderr.
    let pasos = b.lines().filter(|l| l.trim().starts_with("run:")).count();
    let shells = b.lines().filter(|l| l.trim() == "shell: powershell").count();
    let continues =
        b.lines().filter(|l| l.trim() == "$ErrorActionPreference = \"Continue\"").count();
    if b.lines().any(|l| l.trim().starts_with("shell:") && l.trim() != "shell: powershell") {
        return Err("`package-windows` solo usa `shell: powershell`".into());
    }
    if pasos == 0 || shells != pasos {
        return Err(format!("{pasos} pasos `run:` pero {shells} con `shell: powershell`"));
    }
    // Los pasos que llaman a un script con `powershell -File` (las sumas y el binario) no necesitan
    // la variable: los demas si.
    const SCRIPT: &str = "run: powershell -NoProfile -ExecutionPolicy Bypass -File packaging/ci/";
    let scripts = b.lines().filter(|l| l.trim().starts_with(SCRIPT)).count();
    if continues + scripts != pasos {
        return Err(format!(
            "{continues} pasos fijan `Continue` de {pasos} ({scripts} llaman a un script)"
        ));
    }
    for need in [
        "runs-on: windows-2022",
        "cargo build --release -p client --locked",
        "cargo packager --release --formats nsis -p client",
        "packaging/ci/upload.ps1",
    ] {
        if !b.contains(need) {
            return Err(format!("`package-windows` no contiene `{need}`"));
        }
    }
    Ok(())
}

fn rel_comprueba_check_tag(wf: &str) -> Result<(), String> {
    let b = wf_job(wf, "check-tag")?;
    let path = "client/src/update_check/version.rs";
    for need in ["rustc --edition 2021 --test", path, "CI_COMMIT_TAG: ${{ github.ref_name }}"] {
        if !b.contains(need) {
            return Err(format!("`check-tag` no contiene `{need}`"));
        }
    }
    Ok(())
}

fn rel_comprueba_licencias(wf: &str) -> Result<(), String> {
    let b = wf_job(wf, "licenses")?;
    for need in [
        "cargo install cargo-about --locked --version 0.8.4",
        "packaging/about/about.toml",
        "packaging/about/about.hbs",
        "packaging/generated/THIRD_PARTY_LICENSES.html",
        "retention-days: 7",
        "actions/upload-artifact@",
    ] {
        if !b.contains(need) {
            return Err(format!("`licenses` no contiene `{need}`"));
        }
    }
    for job in ["package-windows", "package-linux"] {
        let b = wf_job(wf, job)?;
        if !b.contains("actions/download-artifact@") || !b.contains("path: packaging/generated") {
            return Err(format!("`{job}` debe recibir las licencias en `packaging/generated`"));
        }
    }
    Ok(())
}

fn rel_comprueba_publish(wf: &str) -> Result<(), String> {
    let b = wf_job(wf, "publish")?;
    if b.contains("actions/checkout@") {
        return Err("`publish` no hace checkout: tiene permiso de escritura".into());
    }
    let crea = rel_posicion(&b, "gh release create")?;
    let sube = rel_posicion(&b, "gh release upload")?;
    let publica = rel_posicion(&b, "gh release edit")?;
    if !(crea < sube && sube < publica) {
        return Err("`publish` crea el borrador, sube los assets y SOLO entonces publica".into());
    }
    for need in [
        "--draft --verify-tag",
        "--clobber",
        "--draft=false --latest",
        "cat dist-release/*.sha256 > dist-release/SHA256SUMS",
        "GH_TOKEN: ${{ github.token }}",
        // La lista incluye los borradores y distingue «no hay» de «no se pudo preguntar».
        "gh api --paginate \"repos/$GH_REPO/releases?per_page=100\"",
    ] {
        if !b.contains(need) {
            return Err(format!("`publish` no contiene `{need}`"));
        }
    }
    Ok(())
}

/// Cada regla de `release.yml` junta, para el unico test contra el archivo real y las mutaciones.
fn rel_comprueba_todo(wf: &str, channel: &str, base: &str) -> Result<(), String> {
    rel_comprueba_ocho_jobs(wf)?;
    rel_comprueba_disparadores(wf)?;
    rel_comprueba_etiqueta_obligatoria(wf)?;
    rel_comprueba_dependencias(wf)?;
    rel_comprueba_permisos(wf)?;
    rel_comprueba_contenedor_linux(wf)?;
    rel_comprueba_sin_restos(wf)?;
    wf_comprueba_runners_hospedados(wf)?;
    wf_comprueba_acciones_fijadas(wf)?;
    wf_comprueba_versiones_rust(wf, channel)?;
    rel_comprueba_packager(wf, base)?;
    rel_comprueba_package_linux(wf, channel)?;
    rel_comprueba_package_windows(wf)?;
    rel_comprueba_check_tag(wf)?;
    rel_comprueba_licencias(wf)?;
    rel_comprueba_publish(wf)?;
    release_update::todo(wf)?;
    appimage_tools::pasos_del_job(wf)?;
    nsis_tools::pasos_del_job(wf)
}

fn ok_en_rel(r: Result<(), String>) {
    if let Err(e) = r {
        panic!("{WF_REL}: {e}");
    }
}

fn nsis_base() -> String {
    nsis_base_version(&read(NSIS_TEMPLATE)).expect("la plantilla declara su base").to_string()
}

#[test]
fn release_declara_exactamente_los_ocho_jobs() {
    ok_en_rel(rel_comprueba_ocho_jobs(&read(WF_REL)));
}

#[test]
fn release_solo_se_dispara_con_etiqueta_vxyz_o_a_mano_sin_entradas() {
    ok_en_rel(rel_comprueba_disparadores(&read(WF_REL)));
}

#[test]
fn release_publish_y_check_tag_exigen_push_de_etiqueta() {
    ok_en_rel(rel_comprueba_etiqueta_obligatoria(&read(WF_REL)));
}

#[test]
fn release_los_paquetes_y_publish_dependen_de_check_tag_y_licenses() {
    ok_en_rel(rel_comprueba_dependencias(&read(WF_REL)));
}

#[test]
fn release_contents_write_solo_en_publish() {
    ok_en_rel(rel_comprueba_permisos(&read(WF_REL)));
}

#[test]
fn release_package_linux_va_en_contenedor_ubuntu_22_04() {
    ok_en_rel(rel_comprueba_contenedor_linux(&read(WF_REL)));
}

#[test]
fn release_no_deja_restos_de_gitlab_ni_runner_propio() {
    ok_en_rel(rel_comprueba_sin_restos(&read(WF_REL)));
}

#[test]
fn release_usa_runners_hospedados_y_acciones_fijadas_por_sha() {
    let wf = read(WF_REL);
    ok_en_rel(wf_comprueba_runners_hospedados(&wf));
    ok_en_rel(wf_comprueba_acciones_fijadas(&wf));
}

#[test]
fn release_la_toolchain_es_la_de_rust_toolchain_toml() {
    ok_en_rel(wf_comprueba_versiones_rust(&read(WF_REL), &wf_channel()));
}

#[test]
fn release_los_dos_jobs_de_paquete_instalan_el_packager_de_la_plantilla() {
    ok_en_rel(rel_comprueba_packager(&read(WF_REL), &nsis_base()));
}

#[test]
fn release_package_linux_fija_toolchain_rustup_dependencias_y_formatos() {
    ok_en_rel(rel_comprueba_package_linux(&read(WF_REL), &wf_channel()));
}

#[test]
fn release_package_windows_usa_powershell_en_windows_2022() {
    ok_en_rel(rel_comprueba_package_windows(&read(WF_REL)));
}

#[test]
fn release_check_tag_compila_version_rs_suelto_y_este_es_std_puro() {
    ok_en_rel(rel_comprueba_check_tag(&read(WF_REL)));
    let path = "client/src/update_check/version.rs";
    let src = read(path);
    let code: Vec<_> = src.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
    assert!(
        !code.iter().any(|l| l.contains("crate::")),
        "`{path}` lo compila `rustc --test` suelto: no puede usar `crate::`"
    );
    assert!(src.contains("fn la_etiqueta_de_ci_coincide"), "el test que lee CI_COMMIT_TAG");
}

#[test]
fn release_yml_licenses_escribe_donde_el_empaquetado_lo_lee() {
    ok_en_rel(rel_comprueba_licencias(&read(WF_REL)));
    for path in ["packaging/about/about.toml", "packaging/about/about.hbs"] {
        assert!(repo_root().join(path).is_file(), "`{path}` no existe");
    }
    assert!(
        read("client/Cargo.toml").contains("../packaging/generated/THIRD_PARTY_LICENSES.html"),
        "el empaquetado debe leer el mismo archivo que genera el job"
    );
}

#[test]
fn release_publish_crea_borrador_sube_y_solo_entonces_publica() {
    ok_en_rel(rel_comprueba_publish(&read(WF_REL)));
}

#[test]
fn release_cumple_todas_las_reglas_juntas() {
    ok_en_rel(rel_comprueba_todo(&read(WF_REL), &wf_channel(), &nsis_base()));
}

/// `.gitignore` ignora el archivo por NOMBRE (no solo la carpeta donde hoy se genera). Una linea
/// de comentario que lo nombre no cuenta.
fn gitignore_ignora_licencias(text: &str) -> bool {
    text.lines().map(str::trim).any(|l| {
        !l.starts_with('#')
            && matches!(l, "THIRD_PARTY_LICENSES.html" | "**/THIRD_PARTY_LICENSES.html")
    })
}

#[test]
fn third_party_licenses_html_esta_en_gitignore() {
    assert!(
        gitignore_ignora_licencias(&read(".gitignore")),
        "`THIRD_PARTY_LICENSES.html` va al .gitignore: se genera en `release.yml`, no se versiona"
    );
}

/// Scripts `upload.*`: calculan el SHA-256, escriben el `.sha256` y dejan los paquetes en
/// `dist-release/`; ya NO suben nada (la publicacion es del job `publish`).
fn script_comprueba_sumas(nombre: &str, texto: &str, hash: &str) -> Result<(), String> {
    for need in [hash, ".sha256", "dist-release"] {
        if !texto.contains(need) {
            return Err(format!("`{nombre}` debe contener `{need}`"));
        }
    }
    for prohibido in ["curl", "JOB-TOKEN", "CI_API_V4_URL"] {
        if texto.contains(prohibido) {
            return Err(format!("`{nombre}` no puede contener `{prohibido}`: no sube nada"));
        }
    }
    sin_restos_prohibidos(nombre, texto)
}

const SCRIPTS_DE_SUMAS: [(&str, &str); 2] =
    [("packaging/ci/upload.sh", "sha256sum"), ("packaging/ci/upload.ps1", "Get-FileHash")];

#[test]
fn los_scripts_de_paquete_calculan_sumas_y_no_suben_nada() {
    for (script, hash) in SCRIPTS_DE_SUMAS {
        if let Err(e) = script_comprueba_sumas(script, &read(script), hash) {
            panic!("{e}");
        }
    }
}

// --- Mutaciones de las guardas de release ------------------------------------------------------

#[test]
fn mutacion_un_job_borrado_o_sobrante_rompe_la_guarda_de_los_ocho() {
    let wf = read(WF_REL);
    assert!(rel_comprueba_ocho_jobs(&muta(&wf, "  publish:", "  publicar:")).is_err());
    let con_extra = format!("{wf}\n  extra:\n    runs-on: ubuntu-24.04\n");
    assert!(rel_comprueba_ocho_jobs(&con_extra).is_err());
}

#[test]
fn mutacion_entradas_ramas_y_filtro_roto_rompen_los_disparadores() {
    let wf = read(WF_REL);
    let con_entrada =
        muta(&wf, "workflow_dispatch:", "workflow_dispatch:\n    inputs:\n      dry_run:");
    assert!(rel_comprueba_disparadores(&con_entrada).is_err());
    let con_ramas = muta(&wf, "push:", "push:\n    branches: [main]");
    assert!(rel_comprueba_disparadores(&con_ramas).is_err());
    let con_pr = muta(&wf, "push:", "pull_request:\n  push:");
    assert!(rel_comprueba_disparadores(&con_pr).is_err());
    let filtro = muta(&wf, "'v[0-9]+.[0-9]+.[0-9]+'", "'v*'");
    assert!(rel_comprueba_disparadores(&filtro).is_err());
    let sin_manual = muta(&wf, "workflow_dispatch:", "workflow_call:");
    assert!(rel_comprueba_disparadores(&sin_manual).is_err());
}

#[test]
fn mutacion_publish_o_check_tag_sin_etiqueta_rompen_la_guarda() {
    let wf = read(WF_REL);
    let solo_push = WF_SOLO_ETIQUETA.join(" && ");
    let sin_etiqueta = muta_desde(&wf, "  publish:", &solo_push, WF_SOLO_ETIQUETA[0]);
    assert!(rel_comprueba_etiqueta_obligatoria(&sin_etiqueta).is_err());
    let a_mano = muta_desde(
        &wf,
        "  check-tag:",
        WF_SOLO_ETIQUETA[0],
        "github.event_name == 'workflow_dispatch'",
    );
    assert!(rel_comprueba_etiqueta_obligatoria(&a_mano).is_err());
}

#[test]
fn mutacion_quitar_una_dependencia_rompe_la_guarda() {
    let wf = read(WF_REL);
    let sin_check =
        muta_desde(&wf, "  package-linux:", "needs: [check-tag, licenses]", "needs: [licenses]");
    assert!(rel_comprueba_dependencias(&sin_check).is_err());
    let sin_paquetes = muta_desde(
        &wf,
        "  sign:",
        "needs: [check-tag, package-windows, package-linux]",
        "needs: [check-tag, package-windows]",
    );
    assert!(rel_comprueba_dependencias(&sin_paquetes).is_err());
    let sin_firma = muta_desde(&wf, "  publish:", "needs: [sign]", "needs: [package-linux]");
    assert!(rel_comprueba_dependencias(&sin_firma).is_err());
    let sin_licencias =
        muta_desde(&wf, "  package-windows:", "needs.licenses.result == 'success'", "true");
    assert!(rel_comprueba_dependencias(&sin_licencias).is_err());
}

#[test]
fn mutacion_permisos_de_mas_o_de_menos_rompen_la_guarda() {
    let wf = read(WF_REL);
    assert!(rel_comprueba_permisos(&muta(&wf, "contents: read", "contents: write")).is_err());
    let sin_escritura = muta_desde(&wf, "  publish:", "contents: write", "contents: read");
    assert!(rel_comprueba_permisos(&sin_escritura).is_err());
    let otro_job = muta_desde(
        &wf,
        "  licenses:",
        "runs-on: ubuntu-24.04",
        "runs-on: ubuntu-24.04\n    permissions:\n      contents: write",
    );
    assert!(rel_comprueba_permisos(&otro_job).is_err());
    let otro_permiso =
        muta_desde(&wf, "  publish:", "contents: write", "contents: write\n      packages: write");
    assert!(rel_comprueba_permisos(&otro_permiso).is_err());
}

#[test]
fn mutacion_otro_contenedor_o_runner_22_04_rompen_la_guarda() {
    let wf = read(WF_REL);
    let otro = muta(
        &wf,
        "container: public.ecr.aws/docker/library/ubuntu:22.04",
        "container: public.ecr.aws/docker/library/ubuntu:24.04",
    );
    assert!(rel_comprueba_contenedor_linux(&otro).is_err());
    let runner =
        muta_desde(&wf, "  package-linux:", "runs-on: ubuntu-24.04", "runs-on: ubuntu-22.04");
    assert!(rel_comprueba_contenedor_linux(&runner).is_err());
}

#[test]
fn mutacion_un_resto_de_gitlab_o_runner_propio_rompe_la_guarda() {
    let wf = read(WF_REL);
    let token =
        muta(&wf, "GH_TOKEN: ${{ github.token }}", "GH_TOKEN: ${{ secrets.RELEASE_TOKEN }}");
    assert!(rel_comprueba_sin_restos(&token).is_err());
    let propio = muta(&wf, "runs-on: windows-2022", "runs-on: self-hosted");
    assert!(rel_comprueba_sin_restos(&propio).is_err());
    let nombrado = format!("{wf}\n# usa CI_JOB_TOKEN\n");
    assert!(rel_comprueba_sin_restos(&nombrado).is_err());
    let secreto = muta(&wf, "GH_TOKEN: ${{ github.token }}", "GH_TOKEN: ${{ secrets.OTRO }}");
    assert!(rel_comprueba_sin_restos(&secreto).is_err());
    let latest = muta(&wf, "runs-on: windows-2022", "runs-on: windows-latest");
    assert!(wf_comprueba_runners_hospedados(&latest).is_err());
}

#[test]
fn mutacion_accion_sin_sha_rompe_la_guarda_de_release() {
    let wf = read(WF_REL);
    let sha = wf_usos(&wf).first().and_then(|(v, _)| v.split_once('@').map(|(_, s)| s.to_string()));
    let sha = sha.expect("release.yml usa al menos una accion");
    assert!(wf_comprueba_acciones_fijadas(&muta(&wf, &sha, "v4")).is_err());
}

#[test]
fn mutacion_toolchain_de_release_distinta_o_flotante_rompe_la_guarda() {
    let wf = read(WF_REL);
    let channel = wf_channel();
    let otra = muta(&wf, &format!("--default-toolchain {channel}"), "--default-toolchain 1.96.0");
    assert!(wf_comprueba_versiones_rust(&otra, &channel).is_err());
    let flotante =
        muta(&wf, &format!("--default-toolchain {channel}"), "--default-toolchain stable");
    assert!(wf_comprueba_versiones_rust(&flotante, &channel).is_err());
    assert!(rel_comprueba_package_linux(&otra, &channel).is_err());
}

#[test]
fn mutacion_el_packager_con_otra_version_o_sin_instalar_rompe_la_guarda() {
    let wf = read(WF_REL);
    let base = nsis_base();
    let otra = muta(&wf, &format!("--version {base}"), "--version 0.11.9");
    assert!(rel_comprueba_packager(&otra, &base).is_err());
    let sin_instalar = muta_desde(
        &wf,
        "  package-linux:",
        "cargo install cargo-packager",
        "cargo binstall cargo-packager",
    );
    assert!(rel_comprueba_packager(&sin_instalar, &base).is_err());
}

#[test]
fn mutacion_package_linux_pierde_una_pieza_y_la_guarda_lo_ve() {
    let wf = read(WF_REL);
    let channel = wf_channel();
    for (from, to) in [
        ("sha256sum -c", "sha256sum"),
        ("--formats deb,appimage", "--formats deb"),
        ("APPIMAGE_EXTRACT_AND_RUN", "APPIMAGE_OTRA"),
        ("rustup/archive/1.29.3/", "rustup/archive/1.29.4/"),
        ("libwayland-dev", "libwayland-client0"),
        (" git ", " "),
        (&format!("RUSTUP_TOOLCHAIN: \"{channel}\""), "RUSTUP_HOME: x"),
    ] {
        let m = muta_desde(&wf, "  package-linux:", from, to);
        assert!(rel_comprueba_package_linux(&m, &channel).is_err(), "no detecta `{to}`");
    }
}

#[test]
fn la_guarda_de_orden_exige_git_antes_del_checkout() {
    let bien = "steps:\n  - run: apt-get install git\n  - uses: actions/checkout@x\n";
    let mal = "steps:\n  - uses: actions/checkout@x\n  - run: apt-get install git\n";
    assert!(rel_posicion(bien, "apt-get install") < rel_posicion(bien, "actions/checkout@"));
    assert!(rel_posicion(mal, "apt-get install") > rel_posicion(mal, "actions/checkout@"));
    assert!(rel_posicion(bien, "no esta").is_err());
}

#[test]
fn mutacion_package_windows_pierde_una_pieza_y_la_guarda_lo_ve() {
    let wf = read(WF_REL);
    for (from, to) in [
        ("shell: powershell", "shell: pwsh"),
        ("$ErrorActionPreference = \"Continue\"", "$ErrorActionPreference = \"Stop\""),
        ("--formats nsis", "--formats msi"),
        ("runs-on: windows-2022", "runs-on: windows-2019"),
        ("packaging/ci/upload.ps1", "packaging/ci/otro.ps1"),
    ] {
        let m = muta_desde(&wf, "  package-windows:", from, to);
        assert!(rel_comprueba_package_windows(&m).is_err(), "no detecta `{to}`");
    }
}

#[test]
fn mutacion_check_tag_pierde_la_etiqueta_o_el_test_y_la_guarda_lo_ve() {
    let wf = read(WF_REL);
    let sin_tag = muta_desde(
        &wf,
        "  check-tag:",
        "CI_COMMIT_TAG: ${{ github.ref_name }}",
        "CI_COMMIT_TAG: v0.0.0",
    );
    assert!(rel_comprueba_check_tag(&sin_tag).is_err());
    let sin_test =
        muta_desde(&wf, "  check-tag:", "rustc --edition 2021 --test", "rustc --edition 2021");
    assert!(rel_comprueba_check_tag(&sin_test).is_err());
}

#[test]
fn mutacion_licenses_pierde_version_ruta_o_traspaso_y_la_guarda_lo_ve() {
    let wf = read(WF_REL);
    let sin_version = muta(
        &wf,
        "cargo install cargo-about --locked --version 0.8.4",
        "cargo install cargo-about",
    );
    assert!(rel_comprueba_licencias(&sin_version).is_err());
    let otra_ruta = muta_desde(&wf, "  licenses:", "packaging/about/about.toml", "otro/about.toml");
    assert!(rel_comprueba_licencias(&otra_ruta).is_err());
    let sin_recibir =
        muta_desde(&wf, "  package-linux:", "path: packaging/generated", "path: otro");
    assert!(rel_comprueba_licencias(&sin_recibir).is_err());
}

#[test]
fn mutacion_publish_pierde_una_pieza_y_la_guarda_lo_ve() {
    let wf = read(WF_REL);
    for (from, to) in [
        ("--draft --verify-tag", "--verify-tag"),
        ("--clobber", "--no-clobber"),
        ("--draft=false --latest", "--draft=false"),
        (
            "cat dist-release/*.sha256 > dist-release/SHA256SUMS",
            "cat dist-release/*.sha256 > dist-release/SUMAS",
        ),
        // El orden: publicar antes de crear/subir.
        ("previas=\"", "gh release edit \"$TAG\" --draft=false --latest\n          previas=\""),
        ("gh api --paginate", "gh api"),
    ] {
        let m = muta_desde(&wf, "  publish:", from, to);
        assert!(rel_comprueba_publish(&m).is_err(), "no detecta `{to}`");
    }
    let con_checkout = muta_desde(
        &wf,
        "  publish:",
        "steps:",
        "steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1",
    );
    assert!(rel_comprueba_publish(&con_checkout).is_err());
}

#[test]
fn mutacion_gitignore_sin_el_nombre_o_con_solo_un_comentario_rompe_la_guarda() {
    assert!(gitignore_ignora_licencias("/target\nTHIRD_PARTY_LICENSES.html\n"));
    assert!(gitignore_ignora_licencias("**/THIRD_PARTY_LICENSES.html\n"));
    assert!(!gitignore_ignora_licencias("/target\n"));
    assert!(!gitignore_ignora_licencias("# THIRD_PARTY_LICENSES.html\n/packaging/generated/\n"));
}

#[test]
fn mutacion_un_script_con_curl_o_sin_suma_rompe_la_guarda() {
    for (script, hash) in SCRIPTS_DE_SUMAS {
        let texto = read(script);
        // Solo es mutacion valida si parte de un script que la guarda ya acepta.
        script_comprueba_sumas(script, &texto, hash).unwrap_or_else(|e| panic!("{e}"));
        for anadido in
            ["\ncurl --fail x\n", "\n& curl.exe x\n", "\nJOB-TOKEN\n", "\n$CI_API_V4_URL\n"]
        {
            let con = format!("{texto}{anadido}");
            assert!(script_comprueba_sumas(script, &con, hash).is_err(), "{script} + {anadido}");
        }
        let sin_hash = texto.replace(hash, "otro-hash");
        assert!(script_comprueba_sumas(script, &sin_hash, hash).is_err());
        let sin_suma = texto.replace(".sha256", ".txt");
        assert!(script_comprueba_sumas(script, &sin_suma, hash).is_err());
        let sin_carpeta = texto.replace("dist-release", "salida");
        assert!(script_comprueba_sumas(script, &sin_carpeta, hash).is_err());
    }
}

// --- Coherencia del repositorio en los manifiestos (change `migracion-github`, 3.6) ------------
//
// El `repository` del `Cargo.toml` raiz (lo que ven `cargo` y el `.deb`) es el UNICO sitio que
// nombra el repositorio; el `homepage` del packager debe ser ese mismo valor. Desde el change
// `actualizacion-automatica` el binario ya NO nombra el repositorio (antes lo hacia
// `RELEASE_REPO` en `update_check/driver.rs`: la regla de enlaces es generica y el feed vive en
// Pages), asi que la coherencia se comprueba entre los dos manifiestos. Un cambio de repo que
// toque solo uno de los dos lo atrapa esto.

const GITHUB: &str = "https://github.com/";

/// Valor entre comillas de la primera linea que empieza por `clave = "..."`.
fn valor_de(texto: &str, clave: &str) -> Option<String> {
    texto
        .lines()
        .map(str::trim_start)
        .find(|l| l.strip_prefix(clave).is_some_and(|r| r.trim_start().starts_with('=')))
        .and_then(|l| l.split('"').nth(1))
        .map(str::to_string)
}

/// El `repository` del `[workspace.package]` raiz: `https://github.com/<owner>/<repo>`.
fn repositorio_de_github(cargo_raiz: &str) -> Result<String, String> {
    let repo = valor_de(cargo_raiz, "repository").ok_or("Cargo.toml no declara `repository`")?;
    let resto = repo.strip_prefix(GITHUB).ok_or_else(|| {
        format!("`repository` de Cargo.toml es {repo:?}; deberia ser de {GITHUB}")
    })?;
    let segmentos: Vec<&str> = resto.split('/').collect();
    if segmentos.len() != 2 || segmentos.iter().any(|s| s.is_empty()) {
        return Err(format!(
            "`repository` de Cargo.toml debe ser {GITHUB}<owner>/<repo>: {repo:?}"
        ));
    }
    Ok(repo)
}

/// El `homepage` de `[package.metadata.packager]` de `client/Cargo.toml` es ese mismo valor.
fn homepage_coherente(cargo_cliente: &str, cargo_raiz: &str) -> Result<(), String> {
    let esperado = repositorio_de_github(cargo_raiz)?;
    let seccion = cargo_cliente
        .split("\n[")
        .find(|s| s.starts_with("package.metadata.packager]"))
        .ok_or("client/Cargo.toml no tiene [package.metadata.packager]")?;
    match valor_de(seccion, "homepage") {
        Some(v) if v == esperado => Ok(()),
        otro => Err(format!("`homepage` del packager es {otro:?}; deberia ser {esperado:?}")),
    }
}

#[test]
fn el_repository_de_cargo_toml_es_el_de_github() {
    if let Err(e) = repositorio_de_github(&read("Cargo.toml")) {
        panic!("{e}");
    }
}

#[test]
fn el_homepage_del_packager_es_el_repository() {
    if let Err(e) = homepage_coherente(&read("client/Cargo.toml"), &read("Cargo.toml")) {
        panic!("{e}");
    }
}

#[test]
fn mutacion_cambiar_uno_de_los_dos_sitios_rompe_la_coherencia() {
    let (raiz, cliente) = (read("Cargo.toml"), read("client/Cargo.toml"));
    // Parten de copias que la guarda ya acepta: si no, la mutacion no probaria nada.
    homepage_coherente(&cliente, &raiz).unwrap_or_else(|e| panic!("{e}"));
    let repo = repositorio_de_github(&raiz).unwrap();
    // 1. otro `repository` (incluido el de GitLab de antes): el `homepage` ya no coincide.
    let gitlab = raiz.replace(&repo, "https://gitlab.com/recyclators/origami-patterns");
    assert!(repositorio_de_github(&gitlab).is_err());
    assert!(homepage_coherente(&cliente, &gitlab).is_err());
    // 2. otro `homepage`.
    let otro_home = cliente.replace(&repo, "https://github.com/otro/repo");
    assert!(homepage_coherente(&otro_home, &raiz).is_err());
    // 3. el `repository` cambia a otro repo de GitHub y el `homepage` no.
    let otro_repo = raiz.replace(&repo, "https://github.com/otro/repo");
    assert!(repositorio_de_github(&otro_repo).is_ok());
    assert!(homepage_coherente(&cliente, &otro_repo).is_err());
    // 4. falta la clave, o el `repository` no es `<owner>/<repo>`.
    assert!(repositorio_de_github("[workspace.package]\n").is_err());
    assert!(homepage_coherente("[package.metadata.packager]\nname = \"x\"\n", &raiz).is_err());
    for malo in
        ["https://github.com/solo-owner", "https://github.com/a/b/c", "https://github.com//b"]
    {
        let r = format!("repository = \"{malo}\"\n");
        assert!(repositorio_de_github(&r).is_err(), "{malo}");
    }
    // 5. un `homepage` fuera de la seccion del packager no cuenta.
    let fuera = format!("homepage = \"{repo}\"\n[package.metadata.packager]\nname = \"x\"\n");
    assert!(homepage_coherente(&fuera, &raiz).is_err());
}

// ---------------------------------------------------------------------------------------------
// GUARDAS DE `.github/workflows/mirror-gitlab.yml` (change `migracion-github`, lote 4, tarea 4.3).
//
// El espejo GitHub -> GitLab es el UNICO workflow que maneja un secreto con permiso de escritura
// en otro servicio, asi que sus guardas son las mas estrictas: solo se dispara con `push` (nunca
// con eventos de PR, que en un fork correrian con codigo ajeno), no escribe en GitHub, fija sus
// acciones por SHA, empuja solo ramas y etiquetas (nunca `refs/pull/*`) y NO fuerza: si GitLab
// divergiera, el push falla en voz alta en vez de pisar historia. El token entra solo por
// `secrets.GITLAB_MIRROR_TOKEN`, a una variable de entorno, y nunca se imprime.
// ---------------------------------------------------------------------------------------------

const WF_MIRROR: &str = ".github/workflows/mirror-gitlab.yml";
const MIRROR_SECRET: &str = "GITLAB_MIRROR_TOKEN";

fn ok_en_mirror(r: Result<(), String>) {
    if let Err(e) = r {
        panic!("{WF_MIRROR}: {e}");
    }
}

/// Lineas de COMANDO del workflow (las de `run:`), para no confundir un comentario con codigo.
fn mir_lineas_de_codigo(wf: &str) -> Vec<String> {
    wf_lines(wf).into_iter().map(|l| l.trim().to_string()).collect()
}

fn mir_comprueba_solo_push(wf: &str) -> Result<(), String> {
    let on = wf_top(wf)
        .into_iter()
        .find(|(k, _)| k == "on")
        .map(|(_, b)| b)
        .ok_or("`mirror-gitlab.yml` no declara `on:`")?;
    // Las claves de DOS espacios bajo `on:` son los eventos: debe haber exactamente `push`.
    let eventos: Vec<&str> = on
        .lines()
        .skip(1)
        .filter_map(|l| l.strip_prefix("  ").filter(|r| !r.starts_with(' ')))
        .filter_map(|r| r.split_once(':').map(|(k, _)| k.trim()))
        .collect();
    if eventos != ["push"] {
        return Err(format!("`on:` debe declarar SOLO `push`, declara {eventos:?}"));
    }
    // Defensa en profundidad: ni siquiera nombrado en el codigo (`on: [push, pull_request]`).
    for prohibido in ["pull_request", "pull_request_target", "workflow_run", "issue_comment"] {
        if wf_lines(wf).iter().any(|l| l.contains(prohibido)) {
            return Err(format!("el espejo no puede mencionar `{prohibido}`"));
        }
    }
    Ok(())
}

fn mir_comprueba_permisos(wf: &str) -> Result<(), String> {
    wf_comprueba_permisos(wf)?;
    // Ningun job sube privilegios: el espejo no escribe en GitHub.
    for (name, body) in wf_jobs(wf) {
        if body.lines().any(|l| l.trim().starts_with("permissions:")) {
            return Err(format!(
                "`{name}` redeclara `permissions:`: el espejo no escribe en GitHub"
            ));
        }
    }
    Ok(())
}

fn mir_comprueba_checkout(wf: &str) -> Result<(), String> {
    let lineas = mir_lineas_de_codigo(wf);
    if !wf_usos(wf).iter().any(|(v, _)| v.starts_with("actions/checkout@")) {
        return Err("el espejo necesita `actions/checkout` para tener todas las refs".into());
    }
    // Historia COMPLETA (sin ella GitLab recibiria ramas truncadas) y sin dejar el token de
    // GitHub en `.git/config` (el unico secreto del job es el de GitLab).
    for need in ["fetch-depth: 0", "persist-credentials: false"] {
        if !lineas.iter().any(|l| l == need) {
            return Err(format!("`actions/checkout` debe llevar `{need}`"));
        }
    }
    Ok(())
}

/// Texto de las instrucciones `git push` del workflow (la linea y sus continuaciones `\`).
fn mir_pushes(wf: &str) -> Vec<String> {
    let lineas = mir_lineas_de_codigo(wf);
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lineas.len() {
        if lineas[i].contains("git push") {
            let mut texto = lineas[i].trim_end_matches('\\').trim().to_string();
            while lineas[i].ends_with('\\') && i + 1 < lineas.len() {
                i += 1;
                texto.push(' ');
                texto.push_str(lineas[i].trim_end_matches('\\').trim());
            }
            out.push(texto);
        }
        i += 1;
    }
    out
}

fn mir_comprueba_refspecs(wf: &str) -> Result<(), String> {
    let pushes = mir_pushes(wf);
    if pushes.is_empty() {
        return Err("el espejo no ejecuta ningun `git push`".into());
    }
    let codigo = mir_lineas_de_codigo(wf);
    // Destinos explicitos: las ramas se componen en el script (`git push` no excluye `origin/HEAD`
    // con un refspec negativo: medido) y las etiquetas van como glob.
    if !codigo.iter().any(|l| l.contains(":refs/heads/")) {
        return Err("falta el refspec de ramas `...:refs/heads/...`".into());
    }
    for p in &pushes {
        if !p.contains("'refs/tags/*:refs/tags/*'") {
            return Err(format!("el `git push` debe llevar `'refs/tags/*:refs/tags/*'`: `{p}`"));
        }
        // Sin forzar ni espejar: GitHub es la fuente de verdad, pero un push NO fast-forward es
        // una senal (alguien escribio en GitLab) que debe romper el workflow, no borrarse.
        for prohibido in ["--force", "--mirror", "--prune", "--delete", "--all", " -f "] {
            if p.contains(prohibido) {
                return Err(format!("el espejo no usa `{}`: `{p}`", prohibido.trim()));
            }
        }
    }
    for l in &codigo {
        for prohibido in ["refs/pull", "refs/merge-requests", "refs/remotes/pull"] {
            if l.contains(prohibido) {
                return Err(format!("el espejo nunca empuja `{prohibido}`: `{l}`"));
            }
        }
        // Un refspec con `+` fuerza el push de esa ref.
        if ["\"+", "'+", " +refs", ":+"].iter().any(|f| l.contains(f)) {
            return Err(format!("un refspec con `+` fuerza el push: `{l}`"));
        }
    }
    Ok(())
}

fn mir_comprueba_token(wf: &str) -> Result<(), String> {
    let mut definido = false;
    for line in wf_lines(wf) {
        let t = line.trim();
        for (i, _) in t.match_indices("secrets.") {
            let name: String = t[i + "secrets.".len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if name != MIRROR_SECRET {
                return Err(format!("solo `secrets.{MIRROR_SECRET}` es admisible, hay `{t}`"));
            }
            // Solo como valor de una variable de `env:`: dentro de un `run:` quedaria en el texto
            // del script y, si alguien lo imprime, en el registro.
            if t != format!("{MIRROR_SECRET}: ${{{{ secrets.{MIRROR_SECRET} }}}}") {
                return Err(format!("el secreto entra solo por `env:` con su nombre: `{t}`"));
            }
            definido = true;
        }
        // Un token literal (`glpat-...`) o impreso por pantalla.
        if t.contains("glpat-") {
            return Err(format!("token literal en el workflow: `{t}`"));
        }
        let usa_variable = t.contains(&format!("${MIRROR_SECRET}"))
            || t.contains(&format!("${{{MIRROR_SECRET}}}"));
        if usa_variable
            && (t.starts_with("echo ") || t.starts_with("printf ") || t.contains("set -x"))
        {
            return Err(format!("el token no se imprime: `{t}`"));
        }
    }
    if !definido {
        return Err(format!("el espejo debe leer `secrets.{MIRROR_SECRET}` en un `env:`"));
    }
    // El push usa la variable, y la URL apunta al proyecto de GitLab (no a otro host).
    let pushes = mir_pushes(wf);
    if !pushes.iter().all(|p| {
        p.contains(&format!(
            "oauth2:${{{MIRROR_SECRET}}}@gitlab.com/recyclators/origami-patterns.git"
        ))
    }) {
        return Err("el `git push` debe ir a `oauth2:${GITLAB_MIRROR_TOKEN}@gitlab.com/recyclators/origami-patterns.git`".into());
    }
    if wf_lines(wf).iter().any(|l| l.trim().starts_with("set -x") || l.contains("--verbose")) {
        return Err("sin `set -x` ni `--verbose`: el registro no debe poder mostrar la URL".into());
    }
    Ok(())
}

fn mir_comprueba_concurrencia(wf: &str) -> Result<(), String> {
    let c = wf_top(wf)
        .into_iter()
        .find(|(k, _)| k == "concurrency")
        .map(|(_, b)| b)
        .ok_or("falta `concurrency:`")?;
    // Se encolan, no se cancelan: cada ejecucion empuja TODAS las refs, pero cancelar a mitad de
    // un push dejaria a GitLab con una rama a medias.
    if c.contains("group:") && c.lines().any(|l| l.trim() == "cancel-in-progress: false") {
        Ok(())
    } else {
        Err("`concurrency` debe tener `group:` y `cancel-in-progress: false`".into())
    }
}

fn mir_cumple_todo(wf: &str) -> Result<(), String> {
    mir_comprueba_solo_push(wf)?;
    mir_comprueba_permisos(wf)?;
    wf_comprueba_acciones_fijadas(wf)?;
    wf_comprueba_runners_hospedados(wf)?;
    mir_comprueba_checkout(wf)?;
    mir_comprueba_refspecs(wf)?;
    mir_comprueba_token(wf)?;
    mir_comprueba_concurrencia(wf)
}

#[test]
fn espejo_solo_se_dispara_con_push() {
    ok_en_mirror(mir_comprueba_solo_push(&read(WF_MIRROR)));
}

#[test]
fn espejo_solo_concede_contents_read() {
    ok_en_mirror(mir_comprueba_permisos(&read(WF_MIRROR)));
}

#[test]
fn espejo_fija_toda_accion_por_sha_y_usa_runner_hospedado() {
    let wf = read(WF_MIRROR);
    ok_en_mirror(wf_comprueba_acciones_fijadas(&wf));
    ok_en_mirror(wf_comprueba_runners_hospedados(&wf));
}

#[test]
fn espejo_hace_checkout_completo_sin_persistir_credenciales() {
    ok_en_mirror(mir_comprueba_checkout(&read(WF_MIRROR)));
}

#[test]
fn espejo_empuja_ramas_y_etiquetas_sin_forzar_ni_refs_de_pr() {
    ok_en_mirror(mir_comprueba_refspecs(&read(WF_MIRROR)));
}

#[test]
fn espejo_usa_el_token_solo_por_el_secreto_y_nunca_lo_imprime() {
    ok_en_mirror(mir_comprueba_token(&read(WF_MIRROR)));
}

#[test]
fn espejo_encola_las_ejecuciones_sin_cancelarlas() {
    ok_en_mirror(mir_comprueba_concurrencia(&read(WF_MIRROR)));
}

#[test]
fn espejo_cumple_todas_las_reglas_juntas() {
    ok_en_mirror(mir_cumple_todo(&read(WF_MIRROR)));
}

// --- Mutaciones: cada guarda DEBE fallar ante una copia rota del espejo real ------------------

#[test]
fn mutacion_otro_evento_rompe_la_guarda_de_solo_push() {
    let wf = read(WF_MIRROR);
    mir_comprueba_solo_push(&wf).unwrap_or_else(|e| panic!("{e}"));
    let con_pr = muta(&wf, "push:", "pull_request:\n  push:");
    assert!(mir_comprueba_solo_push(&con_pr).is_err());
    let con_target = muta(&wf, "push:", "pull_request_target:\n  push:");
    assert!(mir_comprueba_solo_push(&con_target).is_err());
    let con_manual = muta(&wf, "push:", "workflow_dispatch:\n  push:");
    assert!(mir_comprueba_solo_push(&con_manual).is_err());
    let sin_push = muta(&wf, "push:", "create:");
    assert!(mir_comprueba_solo_push(&sin_push).is_err());
}

#[test]
fn mutacion_permisos_de_mas_o_ausentes_rompen_la_guarda_del_espejo() {
    let wf = read(WF_MIRROR);
    mir_comprueba_permisos(&wf).unwrap_or_else(|e| panic!("{e}"));
    assert!(mir_comprueba_permisos(&muta(&wf, "contents: read", "contents: write")).is_err());
    assert!(mir_comprueba_permisos(&muta(&wf, "permissions:", "permisos:")).is_err());
    let en_job = muta(&wf, "    runs-on:", "    permissions:\n      contents: read\n    runs-on:");
    assert!(mir_comprueba_permisos(&en_job).is_err());
}

#[test]
fn mutacion_accion_sin_sha_o_sin_version_rompe_la_guarda_del_espejo() {
    let wf = read(WF_MIRROR);
    let sha = wf_usos(&wf).first().and_then(|(v, _)| v.split_once('@').map(|(_, s)| s.to_string()));
    let sha = sha.expect("el espejo usa al menos una accion");
    assert!(wf_comprueba_acciones_fijadas(&muta(&wf, &sha, "v7")).is_err());
    assert!(wf_comprueba_acciones_fijadas(&muta(&wf, &format!("{sha} # "), &format!("{sha} ")))
        .is_err());
    assert!(wf_comprueba_runners_hospedados(&muta(
        &wf,
        "runs-on: ubuntu-24.04",
        "runs-on: self-hosted"
    ))
    .is_err());
}

#[test]
fn mutacion_checkout_superficial_o_con_credenciales_rompe_la_guarda() {
    let wf = read(WF_MIRROR);
    mir_comprueba_checkout(&wf).unwrap_or_else(|e| panic!("{e}"));
    assert!(mir_comprueba_checkout(&muta(&wf, "fetch-depth: 0", "fetch-depth: 1")).is_err());
    assert!(mir_comprueba_checkout(&muta(&wf, "fetch-depth: 0", "ref: main")).is_err());
    let persiste = muta(&wf, "persist-credentials: false", "persist-credentials: true");
    assert!(mir_comprueba_checkout(&persiste).is_err());
}

#[test]
fn mutacion_refspecs_de_pr_forzados_o_incompletos_rompen_la_guarda() {
    let wf = read(WF_MIRROR);
    mir_comprueba_refspecs(&wf).unwrap_or_else(|e| panic!("{e}"));
    let con_pull = muta(
        &wf,
        "'refs/tags/*:refs/tags/*'",
        "'refs/tags/*:refs/tags/*' 'refs/pull/*:refs/pull/*'",
    );
    assert!(mir_comprueba_refspecs(&con_pull).is_err());
    assert!(mir_comprueba_refspecs(&muta(&wf, "git push", "git push --force")).is_err());
    assert!(mir_comprueba_refspecs(&muta(&wf, "git push", "git push --mirror")).is_err());
    assert!(mir_comprueba_refspecs(&muta(&wf, "git push", "git push --prune")).is_err());
    assert!(
        mir_comprueba_refspecs(&muta(&wf, "refs/tags/*:refs/tags/*", "refs/etiquetas/*")).is_err()
    );
    assert!(mir_comprueba_refspecs(&muta(&wf, ":refs/heads/", ":refs/ramas/")).is_err());
    let forzado = muta(&wf, "\"${ref}:refs/heads/", "\"+${ref}:refs/heads/");
    assert!(mir_comprueba_refspecs(&forzado).is_err());
    let etiquetas_forzadas = muta(&wf, "'refs/tags/*:refs/tags/*'", "'+refs/tags/*:refs/tags/*'");
    assert!(mir_comprueba_refspecs(&etiquetas_forzadas).is_err());
    assert!(mir_comprueba_refspecs(&muta(&wf, "git push", "git fetch")).is_err());
}

#[test]
fn mutacion_el_token_fuera_de_su_sitio_rompe_la_guarda() {
    let wf = read(WF_MIRROR);
    mir_comprueba_token(&wf).unwrap_or_else(|e| panic!("{e}"));
    let otro = muta(&wf, "secrets.GITLAB_MIRROR_TOKEN", "secrets.OTRO_TOKEN");
    assert!(mir_comprueba_token(&otro).is_err());
    let en_run = muta(
        &wf,
        "git push",
        "echo ${{ secrets.GITLAB_MIRROR_TOKEN }} >/dev/null\n          git push",
    );
    assert!(mir_comprueba_token(&en_run).is_err());
    let literal = muta(&wf, "oauth2:${GITLAB_MIRROR_TOKEN}", "oauth2:glpat-abcdef");
    assert!(mir_comprueba_token(&literal).is_err());
    let impreso = muta(&wf, "git push", "echo \"$GITLAB_MIRROR_TOKEN\"\n          git push");
    assert!(mir_comprueba_token(&impreso).is_err());
    let traza = muta(&wf, "git push", "set -x\n          git push");
    assert!(mir_comprueba_token(&traza).is_err());
    let otro_host = muta(&wf, "gitlab.com/recyclators", "ejemplo.org/recyclators");
    assert!(mir_comprueba_token(&otro_host).is_err());
    let sin_secreto = muta(
        &wf,
        "GITLAB_MIRROR_TOKEN: ${{ secrets.GITLAB_MIRROR_TOKEN }}",
        "GITLAB_MIRROR_TOKEN: x",
    );
    assert!(mir_comprueba_token(&sin_secreto).is_err());
}

#[test]
fn mutacion_concurrencia_que_cancela_o_ausente_rompe_la_guarda_del_espejo() {
    let wf = read(WF_MIRROR);
    mir_comprueba_concurrencia(&wf).unwrap_or_else(|e| panic!("{e}"));
    let cancela = muta(&wf, "cancel-in-progress: false", "cancel-in-progress: true");
    assert!(mir_comprueba_concurrencia(&cancela).is_err());
    assert!(mir_comprueba_concurrencia(&muta(&wf, "concurrency:", "concurrencia:")).is_err());
}

#[test]
fn el_lector_de_pushes_une_las_continuaciones_y_ignora_comentarios() {
    let wf = "jobs:\n  a:\n    steps:\n      - run: |\n          # git push comentado\n          git push url \\\n            'a:b' \\\n            'c:d'\n          echo hola\n";
    assert_eq!(mir_pushes(wf), ["git push url 'a:b' 'c:d'"]);
    assert!(mir_pushes("jobs:\n  a:\n    steps:\n      - run: echo\n").is_empty());
}

// ---------------------------------------------------------------------------------------------
// Lote 3 de `actualizacion-automatica`: instalacion. Cada guarda se prueba por MUTACION: la
// mutacion debe cambiar algo (`muta_desde` falla si no aplica) y la guarda debe dejar de pasar.
// ---------------------------------------------------------------------------------------------

const INSTANCES_RS: &str = "client/src/update_check/instances.rs";

/// El adaptador que ejecuta `tasklist` no abre una ventana de consola y lo llama por su ruta
/// absoluta de `System32`, no por el `PATH`.
fn tasklist_sin_ventana_y_absoluto(src: &str) -> Result<(), String> {
    // Solo codigo de produccion y sin comentarios: nombrarlo en uno no cuenta.
    let codigo: String = produccion(src)
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join(
            "
",
        );
    for (pide, motivo) in [
        (
            "const CREATE_NO_WINDOW: u32 = 0x0800_0000;",
            "la constante CREATE_NO_WINDOW (0x0800_0000)",
        ),
        (
            ".creation_flags(CREATE_NO_WINDOW)",
            "`.creation_flags(CREATE_NO_WINDOW)` en la llamada a tasklist",
        ),
        ("Command::new(tasklist_path(", "tasklist por su ruta absoluta (`tasklist_path`)"),
    ] {
        if !codigo.contains(pide) {
            return Err(format!("instances.rs: falta {motivo}"));
        }
    }
    if codigo.contains("Command::new(\"tasklist") {
        return Err("instances.rs: tasklist se busca en el PATH".to_string());
    }
    Ok(())
}

#[test]
fn el_adaptador_de_tasklist_no_abre_ventana_y_usa_ruta_absoluta() {
    ok_o_panico(tasklist_sin_ventana_y_absoluto(&lf(&read(INSTANCES_RS))));
}

#[test]
fn mutacion_tasklist_con_ventana_o_por_el_path_hace_fallar_la_guarda() {
    let src = lf(&read(INSTANCES_RS));
    let casos = [
        (
            "sin CREATE_NO_WINDOW en la llamada",
            ".creation_flags(CREATE_NO_WINDOW)",
            ".creation_flags(0)",
        ),
        (
            "otra constante",
            "const CREATE_NO_WINDOW: u32 = 0x0800_0000;",
            "const CREATE_NO_WINDOW: u32 = 0;",
        ),
        (
            "por el PATH",
            "Command::new(tasklist_path(std::env::var_os(\"SystemRoot\")))",
            "Command::new(\"tasklist\")",
        ),
        (
            "por el PATH con extension",
            "Command::new(tasklist_path(",
            "Command::new(\"tasklist.exe\"); Command::new(tasklist_path(",
        ),
    ];
    for (nombre, from, to) in casos {
        let mutado = muta_desde(&src, "", from, to);
        assert_ne!(mutado, src, "{nombre}: la mutacion no cambio nada");
        assert!(tasklist_sin_ventana_y_absoluto(&mutado).is_err(), "{nombre}");
    }
}

/// `VerifiedPackage` y `Proof` solo se construyen en `signature.rs`: si cualquier otro archivo
/// pudiera escribir `VerifiedPackage { .. }`, `stage` aceptaria bytes que nunca verificaron.
fn verified_package_solo_en_signature(files: &[(String, String)]) -> Result<(), String> {
    let mut hay_en_signature = false;
    for (name, src) in files {
        // La forma del constructor (campos), no cualquier `Proof {` (p. ej. el cuerpo de un `fn`).
        let forja = src.contains("VerifiedPackage { bytes") || src.contains("Proof { version");
        if name == "signature.rs" {
            hay_en_signature = forja;
        } else if forja {
            return Err(format!(
                "`{name}` construye un `VerifiedPackage`/`Proof`: solo `signature.rs`"
            ));
        }
    }
    if hay_en_signature {
        Ok(())
    } else {
        Err("`signature.rs` ya no construye `VerifiedPackage`: la guarda no vigila nada"
            .to_string())
    }
}

#[test]
fn verified_package_solo_se_construye_en_signature_rs() {
    ok_o_panico(verified_package_solo_en_signature(&archivos_de_update_check()));
}

#[test]
fn mutacion_construir_un_paquete_verificado_fuera_de_signature_hace_fallar_la_guarda() {
    let limpios = archivos_de_update_check();
    assert!(limpios
        .iter()
        .any(|(n, s)| n == "signature.rs" && s.contains("VerifiedPackage { bytes")));
    for (nombre, forja) in [
        (
            "paquete",
            "\nfn forja() -> VerifiedPackage { VerifiedPackage { bytes: vec![], proof, key } }\n",
        ),
        ("prueba", "\nfn forja() { let _ = Proof { version, signature }; }\n"),
    ] {
        let mut v = limpios.clone();
        let i = v.iter().position(|(n, _)| n == "stage.rs").unwrap();
        v[i].1.push_str(forja);
        assert!(verified_package_solo_en_signature(&v).is_err(), "{nombre}");
    }
}

// --- `main.rs`: la actualizacion se aplica cuando la aplicacion YA no existe (lote 4, 4.9) ----------

const MAIN_RS: &str = "client/src/main.rs";

/// El orden de `main`, en el CODIGO (los comentarios no cuentan):
///
/// - ninguna salida abrupta: se saltaria los `drop` (el hilo del almacen, los bloqueos);
/// - UNA llamada a `.run()`, y `apply_after_exit(` despues, nunca antes: con la aplicacion viva, el
///   instalador la mataria sin guardar;
/// - la limpieza del arranque va antes de `.run()`, y despues de la sonda de `from_system`, que crea y
///   borra el mismo `.part` que la limpieza mira.
fn main_aplica_tras_run(src: &str) -> Result<(), String> {
    let codigo: String =
        src.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|l| [l, "\n"]).collect();
    for salida in ["process::exit", "process::abort"] {
        if codigo.contains(salida) {
            return Err(format!("`main.rs` usa `{salida}`"));
        }
    }
    let unica = |needle: &str| match codigo.matches(needle).count() {
        1 => Ok(codigo.find(needle).unwrap()),
        n => Err(format!("`main.rs` debe tener una vez `{needle}` y lo tiene {n}")),
    };
    let sonda = unica("InstallFacts::from_system(")?;
    let limpieza = unica("spawn_cleanup(")?;
    let plugin = unica("UpdateCheckPlugin::new(")?;
    let run = unica("app.run();")?;
    let aplica = unica("apply_after_exit(")?;
    if !(sonda < limpieza && limpieza < run && plugin < run) {
        return Err("el orden debe ser sonda, limpieza y plugin antes de `app.run()`".to_string());
    }
    if aplica < run {
        return Err("`apply_after_exit` va DESPUES de `app.run()`".to_string());
    }
    Ok(())
}

#[test]
fn main_aplica_la_actualizacion_despues_de_run_y_sin_salidas_abruptas() {
    ok_o_panico(main_aplica_tras_run(&read(MAIN_RS)));
}

#[test]
fn mutacion_main_que_aplica_antes_o_sale_de_golpe_hace_fallar_la_guarda() {
    let bueno = read(MAIN_RS);
    ok_o_panico(main_aplica_tras_run(&bueno));
    let en_main = |from: &str, to: &str| muta_desde(&bueno, "fn main() {", from, to);
    for (nombre, malo) in [
        ("salida abrupta", en_main("app.run();", "app.run(); std::process::exit(0);")),
        ("aborta", en_main("app.run();", "app.run(); std::process::abort();")),
        ("aplica antes", en_main("let mut app", "apply_after_exit(); let mut app")),
        (
            "aplica SOLO antes",
            en_main("apply_after_exit(", "otra_cosa(").replacen(
                "let mut app",
                "client::update_check::apply::apply_after_exit(); let mut app",
                1,
            ),
        ),
        ("no aplica", en_main("apply_after_exit(", "no_aplica(")),
        ("no limpia", en_main("spawn_cleanup(", "no_limpia(")),
        ("no arranca", en_main("app.run();", "")),
        (
            "limpia antes de la sonda",
            en_main("spawn_cleanup(", "no_limpia(").replacen(
                "let mut app",
                "spawn_cleanup(); let mut app",
                1,
            ),
        ),
    ] {
        assert!(main_aplica_tras_run(&malo).is_err(), "{nombre}");
    }
}

#[test]
fn mutacion_una_imagen_de_docker_hub_rompe_la_guarda() {
    let ci = read(WF_CI);
    let corto = muta(&ci, "image: public.ecr.aws/docker/library/postgres:16", "image: postgres:16");
    assert!(wf_comprueba_postgres(&corto).is_err());
    let rel = read(WF_REL);
    let corto = muta(
        &rel,
        "container: public.ecr.aws/docker/library/ubuntu:22.04",
        "container: ubuntu:22.04",
    );
    assert!(rel_comprueba_contenedor_linux(&corto).is_err());
}
