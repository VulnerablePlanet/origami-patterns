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

// ---------------------------------------------------------------------------------------------
// CI de release (lote 6): guardas sobre `.gitlab-ci.yml`.
//
// No se parsea el YAML entero (no hay dependencia de YAML en el arbol y no se añade una para
// esto): el fichero es plano, con claves de primer nivel (jobs, plantillas, `workflow`...) y todo
// lo demas indentado. Se trocea por esas claves y cada guarda mira el texto de SU bloque. La
// validacion de sintaxis la hace `glab ci lint`/un parser real fuera de los tests.
// ---------------------------------------------------------------------------------------------

const CI_FILE: &str = ".gitlab-ci.yml";
/// Claves de primer nivel que NO son jobs.
const CI_RESERVED: [&str; 6] = ["stages", "workflow", "default", "variables", "include", "cache"];
/// Los jobs de verificacion que existian antes del lote 6 (los nombres, no un numero).
const CI_JOBS_DE_PRUEBA: [&str; 9] = [
    "engine:test",
    "lint:fmt",
    "lint:clippy",
    "lint:clippy-client",
    "client:test",
    "client:wasm-build",
    "figure-worker:wasm-build",
    "persistence:test",
    "db:migrate",
];
const CI_JOBS_DE_RELEASE: [&str; 5] = [
    "release:check-tag",
    "release:licenses",
    "package:windows",
    "package:linux",
    "release:publish",
];

/// Bloques de primer nivel `(clave, texto)`; el texto incluye la linea de la clave y omite los
/// comentarios de linea completa y las lineas vacias.
fn ci_blocks(ci: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in ci.lines() {
        let t = line.trim_end();
        if t.trim_start().is_empty() || t.trim_start().starts_with('#') {
            continue;
        }
        let top_level = !t.starts_with(' ') && !t.starts_with('-') && !t.starts_with('\t');
        // El `:` de la clave es el que cierra la linea o va seguido de espacio: los nombres de job
        // llevan `:` dentro (`engine:test`).
        let key_end = if t.ends_with(':') { Some(t.len() - 1) } else { t.find(": ") };
        match key_end {
            Some(end) if top_level => out.push((t[..end].trim().to_string(), format!("{t}\n"))),
            _ => {
                if let Some((_, body)) = out.last_mut() {
                    body.push_str(t);
                    body.push('\n');
                }
            }
        }
    }
    out
}

fn ci_block(ci: &str, name: &str) -> String {
    ci_blocks(ci)
        .into_iter()
        .find(|(k, _)| k == name)
        .unwrap_or_else(|| panic!("`{CI_FILE}` no declara `{name}`"))
        .1
}

/// Nombres de job: claves de primer nivel que no son reservadas ni plantillas (`.x`).
fn ci_job_names(ci: &str) -> Vec<String> {
    ci_blocks(ci)
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| !k.starts_with('.') && !CI_RESERVED.contains(&k.as_str()))
        .collect()
}

/// Plantillas de `extends:` de un bloque (`extends: .a` o `extends: [.a, .b]`).
fn ci_extends(block: &str) -> Vec<String> {
    block
        .lines()
        .filter_map(|l| l.trim().strip_prefix("extends:"))
        .flat_map(|v| {
            v.trim()
                .trim_matches(['[', ']'])
                .split(',')
                .map(|s| s.trim().to_string())
                .collect::<Vec<_>>()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn ci_tiene_rules_propias(block: &str) -> bool {
    block.lines().any(|l| l.starts_with("  rules:"))
}

fn es_job_de_release(name: &str) -> bool {
    name.starts_with("release:") || name.starts_with("package:")
}

#[test]
fn el_lector_de_bloques_separa_trabajos_y_plantillas() {
    let ci = "# c\nstages:\n  - test\n\n.t:\n  rules:\n    - when: always\njob:a:\n  extends: .t\n  script:\n    - x: y\n";
    let keys: Vec<_> = ci_blocks(ci).into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, ["stages", ".t", "job:a"]);
    assert_eq!(ci_job_names(ci), ["job:a"]);
    assert_eq!(ci_extends(&ci_block(ci, "job:a")), [".t"]);
    assert_eq!(ci_extends("j:\n  extends: [.a, .b]\n"), [".a", ".b"]);
    assert!(ci_tiene_rules_propias(&ci_block(ci, ".t")));
    assert!(!ci_tiene_rules_propias(&ci_block(ci, "job:a")));
}

#[test]
fn las_etapas_son_test_package_release() {
    let stages = ci_block(&read(CI_FILE), "stages");
    let items: Vec<_> =
        stages.lines().skip(1).map(|l| l.trim().trim_start_matches("- ").to_string()).collect();
    assert_eq!(items, ["test", "package", "release"]);
}

#[test]
fn el_workflow_acepta_etiquetas_de_release_y_conserva_sus_reglas() {
    let wf = ci_block(&read(CI_FILE), "workflow");
    for rule in [
        r#"$CI_PIPELINE_SOURCE == "merge_request_event""#,
        "$CI_COMMIT_BRANCH == $CI_DEFAULT_BRANCH",
        r#"$CI_PIPELINE_SOURCE == "web" || $CI_PIPELINE_SOURCE == "api""#,
        r"$CI_COMMIT_TAG =~ /^v\d+\.\d+\.\d+$/",
    ] {
        assert!(wf.contains(rule), "`workflow:rules` perdio `{rule}`:\n{wf}");
    }
}

#[test]
fn la_plantilla_no_en_etiqueta_excluye_etiquetas_y_deja_pasar_el_resto() {
    let t = ci_block(&read(CI_FILE), ".no_en_etiqueta");
    let tag = t.find("if: $CI_COMMIT_TAG").expect("excluye las etiquetas");
    let never = t.find("when: never").expect("con `when: never`");
    let resto = t.rfind("when: on_success").expect("y deja pasar el resto");
    assert!(tag < never && never < resto, "orden de reglas incorrecto:\n{t}");
}

#[test]
fn los_jobs_de_prueba_existen_y_no_corren_en_etiquetas() {
    let ci = read(CI_FILE);
    let names = ci_job_names(&ci);
    for job in CI_JOBS_DE_PRUEBA {
        assert!(names.iter().any(|n| n == job), "falta el job existente `{job}`");
    }
    // Todo job que no es de release es de prueba (los reales, no un numero fijo).
    for job in names.iter().filter(|n| !es_job_de_release(n)) {
        let block = ci_block(&ci, job);
        if job == "db:migrate" {
            continue; // lleva sus propias reglas, ver la guarda de abajo
        }
        assert!(
            ci_extends(&block).iter().any(|e| e == ".no_en_etiqueta"),
            "`{job}` debe llevar `extends: .no_en_etiqueta` (no corre en etiquetas)"
        );
        assert!(!ci_tiene_rules_propias(&block), "`{job}` pisaria las reglas de la plantilla");
    }
}

#[test]
fn db_migrate_no_corre_en_etiquetas_y_conserva_su_regla_de_cambios() {
    let b = ci_block(&read(CI_FILE), "db:migrate");
    let tag = b.find("if: $CI_COMMIT_TAG").expect("excluye las etiquetas");
    let never = b.find("when: never").expect("con `when: never`");
    let changes = b.find("changes:").expect("conserva `changes:`");
    assert!(b.contains("db/**/*"), "perdio la regla `changes: db/**/*`");
    assert!(tag < never && never < changes, "la exclusion va ANTES de `changes`:\n{b}");
}

/// Decision del usuario (2026-11-23): el ensayo `RELEASE_DRY_RUN=1` SOLO empaqueta. Se lanza sobre
/// `staging` (las pruebas ya pasaron en el MR) y en el mismo Docker `engine:test` competiria con
/// el empaquetado. Los jobs de prueba y `db:migrate` quedan fuera del ensayo.
#[test]
fn el_ensayo_solo_empaqueta_y_no_corre_pruebas_ni_db_migrate() {
    let ci = read(CI_FILE);
    let dry = r#"if: $RELEASE_DRY_RUN == "1""#;
    let plantilla = ci_block(&ci, ".no_en_etiqueta");
    let d = plantilla.find(dry).expect("`.no_en_etiqueta` excluye el ensayo");
    let never = plantilla[d..].find("when: never").expect("con `when: never`") + d;
    let resto = plantilla.rfind("when: on_success").expect("y deja pasar el resto");
    assert!(never < resto, "la exclusion del ensayo va ANTES de `when: on_success`:\n{plantilla}");

    let b = ci_block(&ci, "db:migrate");
    let d = b.find(dry).expect("`db:migrate` excluye el ensayo");
    let never = b[d..].find("when: never").expect("con `when: never`") + d;
    let changes = b.find("changes:").expect("conserva `changes:`");
    assert!(never < changes, "la exclusion del ensayo va ANTES de `changes`:\n{b}");
}

#[test]
fn los_jobs_de_release_solo_corren_en_etiqueta_o_ensayo() {
    let ci = read(CI_FILE);
    let names = ci_job_names(&ci);
    for job in CI_JOBS_DE_RELEASE {
        assert!(names.iter().any(|n| n == job), "falta el job de release `{job}`");
        let block = ci_block(&ci, job);
        assert!(!ci_tiene_rules_propias(&block), "`{job}` pisaria las reglas de su plantilla");
    }
    // Ninguna otra cosa se llama release:/package: sin estar en la lista.
    for n in names.iter().filter(|n| es_job_de_release(n)) {
        assert!(CI_JOBS_DE_RELEASE.contains(&n.as_str()), "job de release no vigilado: `{n}`");
    }
    let release = ci_block(&ci, ".release");
    assert!(release.contains("if: $CI_COMMIT_TAG"), "{release}");
    assert!(
        release.contains(r#"$RELEASE_DRY_RUN == "1" && $CI_PIPELINE_SOURCE == "web""#),
        "el ensayo solo vale en un pipeline lanzado a mano:\n{release}"
    );
    for job in ["release:licenses", "package:windows", "package:linux"] {
        assert_eq!(ci_extends(&ci_block(&ci, job)), [".release"], "`{job}` debe extender .release");
    }
}

#[test]
fn check_tag_y_publish_nunca_corren_en_el_ensayo() {
    let ci = read(CI_FILE);
    let solo = ci_block(&ci, ".release_solo_etiqueta");
    assert!(solo.contains(r#"if: $CI_COMMIT_TAG && $RELEASE_DRY_RUN != "1""#), "{solo}");
    assert!(!solo.contains(r#"$RELEASE_DRY_RUN == "1""#), "{solo}");
    for job in ["release:check-tag", "release:publish"] {
        assert_eq!(
            ci_extends(&ci_block(&ci, job)),
            [".release_solo_etiqueta"],
            "`{job}` debe extender .release_solo_etiqueta"
        );
    }
}

#[test]
fn los_paquetes_no_exigen_check_tag_en_el_ensayo() {
    // En el ensayo `release:check-tag` no existe: un `needs` normal haria fallar el pipeline.
    let ci = read(CI_FILE);
    for job in ["package:windows", "package:linux"] {
        let b = ci_block(&ci, job);
        assert!(
            b.contains("job: release:check-tag") && b.contains("optional: true"),
            "`{job}` debe necesitar `release:check-tag` como opcional:\n{b}"
        );
        assert!(b.contains("release:licenses"), "`{job}` necesita las licencias");
    }
}

#[test]
fn package_windows_usa_el_runner_etiquetado_windows_y_linux_no() {
    let ci = read(CI_FILE);
    let win = ci_block(&ci, "package:windows");
    assert!(win.contains("tags: [windows]"), "package:windows va al runner shell:\n{win}");
    assert!(!ci_block(&ci, "package:linux").contains("tags:"), "package:linux va al runner Docker");
    assert!(ci_block(&ci, "package:linux").contains("image: ubuntu:22.04"));
}

#[test]
fn los_dos_jobs_de_paquete_instalan_el_packager_de_la_plantilla() {
    // Esta guarda hace REAL la comparacion de `la_base_de_la_plantilla_coincide...`: sin ella,
    // un CI sin la linea de instalacion la dejaria pasar en vacio.
    let ci = read(CI_FILE);
    let base = nsis_base_version(&read(NSIS_TEMPLATE)).unwrap().to_string();
    for job in ["package:windows", "package:linux"] {
        let v = ci_packager_versions(&ci_block(&ci, job));
        assert_eq!(v, std::slice::from_ref(&base), "`{job}` debe instalar cargo-packager {base}");
    }
    assert_eq!(ci_packager_versions(&ci).len(), 2, "solo los dos jobs de paquete lo instalan");
}

#[test]
fn package_linux_fija_la_toolchain_del_repo() {
    let toolchain = read("rust-toolchain.toml");
    let channel = toolchain
        .lines()
        .find_map(|l| l.trim().strip_prefix("channel"))
        .and_then(|v| v.split('"').nth(1))
        .expect("rust-toolchain.toml fija channel")
        .to_string();
    let b = ci_block(&read(CI_FILE), "package:linux");
    assert!(b.contains(&format!("--default-toolchain {channel}")), "rustup-init != {channel}");
    assert!(
        b.contains(&format!("RUSTUP_TOOLCHAIN: \"{channel}\"")),
        "RUSTUP_TOOLCHAIN != {channel}"
    );
    assert!(b.contains("sha256sum -c"), "rustup-init debe verificarse con su suma");
}

#[test]
fn package_linux_instala_las_dependencias_medidas_en_el_spike() {
    let b = ci_block(&read(CI_FILE), "package:linux");
    for dep in ["build-essential", "pkg-config", "libwayland-dev", "file", "curl"] {
        assert!(b.contains(dep), "falta `{dep}` en el apt-get de package:linux");
    }
    assert!(b.contains("--formats deb,appimage"));
    assert!(b.contains("APPIMAGE_EXTRACT_AND_RUN"), "el AppImage corre sin FUSE");
}

#[test]
fn release_publish_usa_glab_y_no_release_cli() {
    let ci = read(CI_FILE);
    let b = ci_block(&ci, "release:publish");
    assert!(b.contains("glab release create"), "{b}");
    assert!(b.contains("--assets-links"), "{b}");
    assert!(b.contains("RELEASE_TOKEN"), "plan B documentado si CI_JOB_TOKEN no basta");
    assert!(!ci.contains("release-cli"), "release-cli esta deprecado (design D12)");
    assert!(
        !b.lines().any(|l| l.starts_with("  release:")),
        "no usar la clave `release:` del YAML"
    );
}

#[test]
fn check_tag_compila_version_rs_suelto_y_este_es_std_puro() {
    let b = ci_block(&read(CI_FILE), "release:check-tag");
    let path = "client/src/update_check/version.rs";
    assert!(b.contains("rustc") && b.contains("--test") && b.contains(path), "{b}");
    let src = read(path);
    let code: Vec<_> = src.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
    assert!(
        !code.iter().any(|l| l.contains("crate::")),
        "`{path}` lo compila `rustc --test` suelto: no puede usar `crate::`"
    );
    assert!(src.contains("fn la_etiqueta_de_ci_coincide"), "el test que lee CI_COMMIT_TAG");
}

#[test]
fn release_licenses_escribe_donde_el_empaquetado_lo_lee() {
    let ci = read(CI_FILE);
    let b = ci_block(&ci, "release:licenses");
    for path in ["packaging/about/about.toml", "packaging/about/about.hbs"] {
        assert!(b.contains(path), "cargo about debe usar `{path}`");
        assert!(repo_root().join(path).is_file(), "`{path}` no existe");
    }
    assert!(b.contains("cargo install cargo-about --locked --version"), "{b}");
    assert!(b.contains("packaging/generated/THIRD_PARTY_LICENSES.html"), "{b}");
    assert!(
        read("client/Cargo.toml").contains("../packaging/generated/THIRD_PARTY_LICENSES.html"),
        "el empaquetado debe leer el mismo archivo que genera el job"
    );
    // Los paquetes lo reciben como artefacto del job (el repo no lo versiona).
    assert!(b.contains("packaging/generated/"), "artifacts de release:licenses");
}

#[test]
fn los_scripts_de_subida_calculan_sha256_y_solo_suben_con_etiqueta() {
    for (script, hash, tag) in [
        ("packaging/ci/upload.sh", "sha256sum", "CI_COMMIT_TAG"),
        ("packaging/ci/upload.ps1", "Get-FileHash", "CI_COMMIT_TAG"),
    ] {
        let s = read(script);
        assert!(s.contains(hash), "`{script}` debe calcular el SHA-256 con `{hash}`");
        assert!(s.contains(".sha256"), "`{script}` escribe un `.sha256` por paquete");
        assert!(
            s.contains(tag),
            "`{script}` solo sube a la Release con etiqueta (no en el ensayo)"
        );
        assert!(s.contains("JOB-TOKEN"), "`{script}` sube al registry con el token del job");
        assert!(s.contains("dist-release"), "`{script}` deja los paquetes en dist-release/");
    }
}

/// Spec update-notice, «solo escritorio»: la web NO compila el modulo de consulta ni lo registra.
/// La linea anterior a `pub mod update_check;` (lib.rs) y a la del plugin (main.rs) debe ser el
/// `cfg` que excluye wasm32. El codigo de produccion de `update_check` tampoco nombra `ehttp`
/// fuera de `driver.rs` (el unico adaptador).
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
    for file in ["feed", "policy", "version"] {
        let src = read(&format!("client/src/update_check/{file}.rs"));
        let production = src.split("#[cfg(test)]").next().unwrap();
        assert!(!production.contains("ehttp"), "`{file}.rs` no es el adaptador de red");
    }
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
