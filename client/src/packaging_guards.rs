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

/// Versiones fijadas con `cargo install cargo-packager ... --version X` en un `.gitlab-ci.yml`.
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
fn el_icono_provisional_es_un_png_de_256() {
    let bytes = fs::read(repo_root().join("packaging/icons/icon.png")).expect("icon.png");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "no es un PNG");
    let be = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
    assert_eq!((be(16), be(20)), (256, 256), "el AppImage exige un icono cuadrado de 256 px");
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
    // Subir el packager sin rehacer la plantilla en el mismo commit rompe esto. Mientras el CI
    // de release no exista (lote 6) no hay versiones que comparar.
    for v in ci_packager_versions(&read(".gitlab-ci.yml")) {
        assert_eq!(
            v, base,
            "`.gitlab-ci.yml` instala cargo-packager {v}, la plantilla es de {base}"
        );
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
