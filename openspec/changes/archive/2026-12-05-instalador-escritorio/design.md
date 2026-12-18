# Design: Instalador de escritorio (Windows y Linux)

> Base: `proposal.md` (lotes 0-8) y `exploration.md` (H1-H10). Las cuatro preguntas
> abiertas de la propuesta quedaron CERRADAS (ver «Decisiones»). La sección «Spike»
> recoge lo MEDIDO compilando en el PC; donde el spike contradice a la exploración,
> manda el spike.
>
> Nota de tamaño: este diseño supera las 800 palabras de la plantilla a propósito: el
> orquestador pidió además el YAML, la plantilla NSIS, los pasos del runner y los
> resultados del spike, que no caben en menos.

## Technical Approach

Cada lote separa una **función pura** (sin E/S, testeable con `cargo test -p client`
en el PC Windows del usuario, incluso la lógica de Linux) de un **adaptador** fino
que hace la E/S, igual que `file_io` (`plan_incoming` puro / `platform::*`) y
`project-store` (`DirStore` puro / `StdVfs`). Todo lo nuevo de escritorio va bajo
`#[cfg(not(target_arch = "wasm32"))]`; el bundle web solo cambia en el lote 4 (IA),
y ahí la web de producción fija `ORIGAMI_INFERENCE_ENDPOINT=/infer` y no ve
diferencia. `engine` no se toca.

**WASM:** `client` sigue compilando a `wasm32-unknown-unknown`. Módulos nuevos
nativos: `logging`, `launch_args`, `linux_integration`, `update_check` (salvo
`update_check::version`, std puro). Puerta por lote: `cargo check --target
wasm32-unknown-unknown -p client`.

## Architecture Decisions

| # | Tema | Elegido | Descartado | Por qué |
|---|------|---------|------------|---------|
| D1 | Frontera de la IA | `cfg(debug_assertions)`: debug y `--profile ci` conservan `http://127.0.0.1:8080/infer`; release sin `ORIGAMI_INFERENCE_ENDPOINT` → `None`, sin botón, sin tecla `G`, sin petición | opt-in explícito (`--features ai`) | No añade features ni cambia `cargo run`/`trunk serve`; la web de producción ya fija `/infer`. |
| D2 | `INSTDIR` Windows | `$LOCALAPPDATA\Programs\Origami Patterns` (plantilla propia) | Default 0.11.8 `$LOCALAPPDATA\Origami Patterns` | El default es la MISMA carpeta que `data_local_dir()/Origami Patterns` (registros): mezclaba programa y datos (H7). `Programs` es la convención de Windows para instalaciones por usuario. |
| D3 | Registros | `data_local_dir()/Origami Patterns/logs` (Win) · `state_dir()/Origami Patterns/logs` (Linux, cae a `data_local_dir`) | `tracing-appender`; junto al exe | Cero dependencias nuevas (solo `tracing-subscriber`, ya en el árbol); rotación por arranque pura y testeable. |
| D4 | «Dentro de la carpeta» | Canónico: `file == <raíz>/<uuid-v4>/project.origami` (padre hijo DIRECTO de la raíz, nombre `PROJECT_FILE`, carpeta que `ProjectId::parse` acepta) → abrir; bloqueado → solo lectura (camino `Locked` existente, ADR-0013) | prefijo de ruta sin canonizar | `starts_with` sin canonizar falla con `..`, enlaces y mayúsculas de unidad; `ProjectId::parse` ya es la barrera anti-traversal. |
| D5 | Fuera de la carpeta | Importar (tubería del arrastre) y, si el lote trae UN archivo y crea UN proyecto, abrirlo; aviso «se importó una copia» | abrir el archivo ajeno en su sitio | No existe «abrir sin copiar» y ADR-0013 da a la carpeta la propiedad de los proyectos. |
| D6 | Licencias de terceros | `THIRD_PARTY_LICENSES.html` generado por `cargo-about` en el CI de release (`about.toml` con lista aceptada; una no aceptada = job rojo); no se versiona | versionarlo con guarda | Un archivo generado versionado envejece en silencio a cada `Cargo.lock`. |
| D7 | Nombre del binario | `[[bin]] name = "origami-patterns"` y **`index.html` SIN cambios** | `data-target-name="client"` (exploración y propuesta) | **MEDIDO** (spike b): `data-target-name="client"` ROMPE `trunk build` («cargo artifacts not found»); sin atributos Trunk ya nombra `client-<hash>.js` (usa el nombre del paquete). |
| D8 | Asociaciones Windows | `.origami` por `file-associations`; `.cp/.fold/.svg/.pdf` solo en `OpenWithProgids` desde la plantilla | todo en `file-associations` | `APP_ASSOCIATE` sobrescribe el predeterminado de la extensión (H4): robaría `.pdf`/`.svg`. |
| D9 | Compilar vs empaquetar | `cargo build --release -p client --locked` y luego `cargo packager --release` (sin `before-packaging-command`) | compilar dentro del packager | Separa lo caro (y cacheable) de lo barato; el log del CI dice qué falló. |
| D10 | Comprobación etiqueta = versión | `update_check/version.rs` es std puro: el job `release:check-tag` lo compila SOLO con `rustc --test` (segundos, sin Bevy) y su test lee la versión con `include_str!("../../../Cargo.toml")` | `cargo test -p client` en el job (compila Bevy); scripts bash+PowerShell duplicados | Misma función con TDD en local y en CI; coste ~0. Restricción: ese archivo no puede usar `crate::`. |
| D11 | Imagen Linux | `ubuntu:22.04` + rustup 1.97.1 | `rust:1.97.1` (trixie, glibc 2.41, H3) | **MEDIDO** (spike c): el binario exige `GLIBC_2.35` (`hypot`): funciona en Ubuntu 22.04+, Debian 12+, Fedora 36+. Compila con solo `libwayland-dev` y saca `.deb` y AppImage sin FUSE. |
| D13 | Símbolos | NO stripear (136 MB → `.deb` 32 MB, AppImage 29 MB) | `strip = "symbols"` (83 MB) | El hook de pánico escribe la traza en el registro: sin símbolos no dice dónde. `[profile.release]` no se crea (además `[profile.ci]` hereda de él). |
| D12 | Publicación | Paquetes al *Generic Package Registry*; Release con `glab release create` y `--assets-links` | `release:` del YAML (`release-cli`, deprecado en 18.0) | Enlaces permanentes y públicos (con repo público, H1). |

## Data Flow

Arranque con archivo (lote 2):

    SO (doble clic / Abrir con) ──argv──> main.rs
      └─ launch_args::files_from_args(args_os) ──> LaunchArgsRes{paths, ignored}
    [Update, cuando existe StoreClientRes y la raíz está resuelta]
      dispatch_launch_args:
        adaptador: canonicalize(file), canonicalize(raíz)
        puro: classify(&file, &root) ──┬─ Open(id) ──> ProjectsScreenRes::open_project(id)
                                       │                 (Acquire → Locked → solo lectura)
                                       └─ Import ──> DropRes::start_reading(paths)
                                                       + open_after_import (1 archivo)
      deliver_dropped (H9: comprueba el cliente ANTES de drenar take_ready)

Aviso de actualización (lote 7):

    Startup ─ should_check(settings, env) ─no─> nada
                 │sí
                 └─ ehttp GET …/releases/permalink/latest (hilo) ──canal──>
    Update: parse_latest_release(body) ─err─> debug!, silencio
                 └─ decide(local, remota, descartada) ─ NewVersion ─> toast
                      [Descargar] → open_url   [No avisar de esta] → settings.dismissed_update

Release (lote 6):

    tag vX.Y.Z ─> .pre: release:check-tag (rustc --test) ∥ release:licenses (cargo-about)
              ─> package: package:windows (runner shell) ∥ package:linux (ubuntu:22.04)
                    └─ .exe / .deb / .AppImage + .sha256 ─> Generic Package Registry
              ─> release: release:publish (SHA256SUMS + glab release create)

## Módulos por lote (firmas públicas puras, adaptador, tests)

**Lote 0 — licencia y secretos.** `gitleaks git` (Docker `zricethezav/gitleaks`,
versión fijada, `--redact`, `--log-opts=--all`) sobre TODO el historial; el informe
REDACTADO va a `openspec/changes/instalador-escritorio/gitleaks-report.md`; el
usuario decide antes de tocar la visibilidad. `LICENSE` (Apache-2.0),
`[workspace.package] version/license/authors/repository/publish` y `x.workspace =
true` en los 10 `Cargo.toml`. `packaging/about/about.toml` (aceptadas: Apache-2.0,
Apache-2.0 WITH LLVM-exception, MIT, BSD-2-Clause, BSD-3-Clause, ISC, Zlib,
BSL-1.0, CC0-1.0, Unicode-3.0, MPL-2.0, OFL-1.1, Ubuntu-font-1.0,
CDLA-Permissive-2.0; `targets` Windows y Linux x86_64) y `packaging/about/about.hbs`.
Tests (guardas, `client/src/packaging_guards.rs`, `#[cfg(test)]`, leen archivos del
repo vía `CARGO_MANIFEST_DIR`): los 10 manifiestos heredan `version.workspace`.

**Lote 1 — binario, consola, registros.** `client/src/logging.rs`:

```rust
pub struct LogDirs { pub state_dir: Option<PathBuf>, pub data_local_dir: Option<PathBuf> }
pub fn log_dir(d: &LogDirs) -> Option<PathBuf>;                 // …/Origami Patterns/logs
pub fn log_file_name(epoch_ms: u128, pid: u32) -> String;      // origami-patterns-<ms>-<pid>.log
pub fn files_to_prune(names: &[String], keep: usize) -> Vec<String>; // solo los suyos, los más viejos
pub fn panic_report(payload: &str, location: Option<&str>, backtrace: &str) -> String;
pub const KEEP_LOGS: usize = 10;
// adaptador (nativo):
pub fn init_log_file(d: &LogDirs) -> io::Result<PathBuf>;      // crea, poda, abre → static OnceLock<Mutex<File>>
pub fn file_fmt_layer(app: &mut App) -> Option<BoxedFmtLayer>; // fn pointer para LogPlugin::fmt_layer
pub fn install_panic_hook();                                    // encadena el hook previo; escribe y hace flush
```

El `pid` en el nombre evita que dos instancias (permitidas por ADR-0013) escriban
el mismo archivo. `main.rs`: `#![cfg_attr(not(debug_assertions),
windows_subsystem = "windows")]`; en `all(not(wasm32), not(debug_assertions))`
monta `LogPlugin { fmt_layer: client::logging::file_fmt_layer, .. }` e instala el
hook; si `init_log_file` falla, sigue sin archivo (nunca impide arrancar). Debug y
`--profile ci` siguen con consola. Tests: tabla de `log_dir` por plataforma,
nombres, poda (ignora ajenos, orden por `ms` y no por texto), formato del pánico;
un test con `tempfile` de `init_log_file` (crea carpeta, poda a 10).

**Lote 2 — argumentos.** `client/src/launch_args.rs`:

```rust
pub struct LaunchFiles { pub paths: Vec<PathBuf>, pub ignored: Vec<String> }
pub fn files_from_args<I: IntoIterator<Item = OsString>>(args: I) -> LaunchFiles;
pub enum LaunchTarget { OpenProject(ProjectId), Import(PathBuf) }
pub fn classify(file_canon: &Path, root_canon: &Path) -> LaunchTarget;
```

`files_from_args`: salta `argv[0]`, descarta `-…`/`--appimage-*`/`--`, quita
`file://` (por `%U`), filtra por las extensiones del registro de `formats`
(`.origami` incluido), no exige existencia (eso lo reporta `read_dropped`).
Adaptador: `LaunchArgsRes` + sistema `dispatch_launch_args` (una sola vez, cuando
hay `StoreClientRes`). Arreglo H9 en `deliver_dropped`: `let Some(client) = … else
return;` ANTES de `take_ready()`. Tests: flags, `file://`, rutas con espacios y no
UTF-8 (Windows `OsString`), `classify` con raíz/uuid válido, uuid inválido, nieto,
nombre distinto de `project.origami`, fuera; test de regresión H9 (sin cliente, los
archivos siguen en el canal y se entregan al aparecer).

**Lote 3 — integración XDG.** `client/src/linux_integration.rs` (lo puro compila
en todas las plataformas nativas; el adaptador solo `cfg(target_os = "linux")`):

```rust
pub const MIME_XML: &str = include_str!("../../packaging/linux/origami-patterns.xml");
pub const MIME_TYPES: &[&str]; // application/x-origami, application/x-origami-cp,
                               // application/x-fold, image/svg+xml, application/pdf
pub fn quote_exec_arg(arg: &str) -> String;           // Desktop Entry Spec §Exec
pub fn desktop_entry(exec: &str) -> String;           // Exec=<quoted> %F, MimeType=…;
pub struct FileWrite { pub path: PathBuf, pub contents: String }
pub fn plan_registration(appimage: Option<&Path>, data_home: &Path,
                         existing: &dyn Fn(&Path) -> Option<String>) -> Vec<FileWrite>;
```

Sin `$APPIMAGE` → vacío (cubre el `.deb`). Solo escribe lo que difiere (idempotente;
reescribe si se movió el AppImage), escritura atómica y, si escribió algo,
`update-mime-database`/`update-desktop-database` ignorando fallos. Nunca `xdg-mime
default`. Tests: escapes (`"`, `` ` ``, `$`, `\`, espacios), idempotencia, cambio de
`$APPIMAGE`, guarda: `packaging/linux/origami-patterns.desktop` (plantilla del
`.deb`) lista los mismos `MIME_TYPES`; el XML declara `*.origami`, `*.cp`, `*.fold`.

**Lote 4 — IA.** En `app.rs`:

```rust
pub const fn inference_endpoint(compiled: Option<&'static str>, dev: bool) -> Option<&'static str>;
pub const INFERENCE_ENDPOINT: Option<&str> =
    inference_endpoint(option_env!("ORIGAMI_INFERENCE_ENDPOINT"), cfg!(debug_assertions));
```

`request_inference` sale sin hacer nada con `None`; `ui_panel` filtra el
`ButtonSpec` `Generate` y la línea `G` de la ayuda con un predicado puro
`ai_available()`. Tests: los cuatro casos de la tabla de verdad; el filtro de
botones/ayuda con IA y sin IA.

**Lote 5 — empaquetado.** `[package.metadata.packager]` en `client/Cargo.toml`
(ver spike para lo confirmado), `packaging/nsis/installer.nsi` (plantilla propia),
`packaging/nsis/installer-0.11.8.nsi` (copia PRÍSTINA de la base, para que subir de
versión sea un `diff` de tres vías), `packaging/linux/origami-patterns.{xml,desktop}`,
`packaging/icons/icon.png` (provisional, 256×256). Guardas: sin `appdata-paths`;
`file-associations` solo `origami`; la plantilla no contiene `RMDir /r` ni
`appdata_paths`; contiene `$LOCALAPPDATA\Programs`, las 4 extensiones de
`OpenWithProgids` (= `launch_args` menos `origami`/`png`) y su limpieza; la versión
base del encabezado coincide con la `--version` del packager en `.gitlab-ci.yml`.

**Lote 7 — aviso de actualización.** `client/src/update_check/`:

```rust
// version.rs — std puro, SIN `crate::` (lo compila `rustc --test` en el CI)
pub struct Version { pub major: u64, pub minor: u64, pub patch: u64 }
impl Version { pub fn parse(s: &str) -> Option<Version> } // acepta "v1.2.3" y "1.2.3"
pub fn is_newer(remote: Version, local: Version) -> bool;
pub fn tag_matches(tag: &str, version: &str) -> Result<(), TagError>;
pub fn workspace_version(cargo_toml: &str) -> Option<&str>; // [workspace.package] version
// feed.rs
pub struct ReleaseInfo { pub tag: String, pub url: String }
pub fn parse_latest_release(json: &str) -> Result<ReleaseInfo, FeedError>; // tag_name, _links.self
// policy.rs
pub fn should_check(enabled: bool, env_opt_out: Option<&str>) -> bool;
pub enum Notice { Nothing, NewVersion(ReleaseInfo) }
pub fn decide(local: Version, fetched: Result<ReleaseInfo, FeedError>, dismissed: Option<&str>) -> Notice;
```

`AppSettings` gana `#[serde(default = "yes")] check_updates: bool` y
`#[serde(default, skip_serializing_if = "Option::is_none")] dismissed_update:
Option<String>`; `SETTINGS_SCHEMA` sigue en 1 (serde ignora lo desconocido: un
`config.json` nuevo lo lee un binario viejo). Interruptor «Avisar de versiones
nuevas» en `folder_settings/panel.rs`; `ORIGAMI_NO_UPDATE_CHECK=1` lo apaga.
`toasts.rs` gana una acción de enlace. Test con CI: `la_etiqueta_de_ci_coincide`
(no-op sin `CI_COMMIT_TAG`). Tests: SemVer (orden, `v`, basura, prerrelease
rechazado), JSON real de GitLab (fixture), descartada, desactivado, error de red =
`Nothing`; `config.json` viejo → `check_updates = true`.

## Plantilla NSIS propia (frente a 0.11.8)

| Cambio | 0.11.8 | Propia |
|--------|--------|--------|
| `INSTDIR` | `StrCpy $INSTDIR "$LOCALAPPDATA\${PRODUCTNAME}"` (l. 405) | `"$LOCALAPPDATA\Programs\${PRODUCTNAME}"` |
| Comando de `.origami` | `$INSTDIR\${MAINBINARYNAME}.exe $\"%1$\"` (exe SIN comillas, medido en el spike) | `$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\"` |
| «Abrir con» | — | En `Section Install`: ProgId `OrigamiPatterns.Import` (`DefaultIcon`, `shell\open\command` = `"$INSTDIR\origami-patterns.exe" "%1"`), un valor `OrigamiPatterns.Import` en `Software\Classes\.{cp,fold,svg,pdf}\OpenWithProgids` y `Software\Classes\Applications\origami-patterns.exe\SupportedTypes`. NUNCA el valor por defecto de la extensión. `SHChangeNotify` al final. |
| Desasociar | itera `association.ext` (no existe: H4) → no borra nada | itera `association.extensions`; borra `.origami` solo si su predeterminado sigue siendo nuestra clase; `DeleteRegValue` de cada `OpenWithProgids`, `DeleteRegKey` del ProgId y de `Applications\origami-patterns.exe`; `SHChangeNotify` |
| Datos de usuario | bloques `{{#if appdata_paths}}` (casilla + `RMDir /r`) | ELIMINADOS. Desinstalar nunca toca proyectos, `config.json`, caché de pista ni registros |

La plantilla se guarda en UTF-8; el packager la reescribe en UTF-16 LE al generar
(medido). Mantenimiento: encabezado `; BASE: cargo-packager 0.11.8 installer.nsi` + la copia
prístina; al subir el packager: `diff installer-0.11.8.nsi <nueva>` y reaplicar
los cambios de esta tabla; la guarda de versión obliga a hacerlo en el mismo commit.

## CI (lote 6)

```yaml
stages: [test, package, release]          # .pre existe implícitamente

workflow:
  rules:
    - if: $CI_PIPELINE_SOURCE == "merge_request_event"
    - if: $CI_COMMIT_BRANCH == $CI_DEFAULT_BRANCH
    - if: $CI_PIPELINE_SOURCE == "web" || $CI_PIPELINE_SOURCE == "api"
    - if: $CI_COMMIT_TAG =~ /^v\d+\.\d+\.\d+$/

.no_en_etiqueta:                           # extends en los 8 jobs sin rules
  rules:
    - if: $CI_COMMIT_TAG
      when: never
    - when: on_success
# db:migrate: anteponer «- if: $CI_COMMIT_TAG / when: never» a su regla changes.

.release:
  rules: [{ if: $CI_COMMIT_TAG }]
  interruptible: false

release:check-tag:
  extends: .release
  stage: .pre
  image: rust:1.97.1
  script:
    - rustc --edition 2021 --test client/src/update_check/version.rs -o /tmp/version-tests
    - /tmp/version-tests

release:licenses:
  extends: .release
  stage: .pre
  image: rust:1.97.1
  cache: { key: cargo-$CI_JOB_NAME, paths: [.cargo/bin/, .cargo/registry/] }
  script:
    - cargo install cargo-about --locked --version <fijada>
    - cargo about generate --manifest-path client/Cargo.toml -c packaging/about/about.toml
        packaging/about/about.hbs -o packaging/generated/THIRD_PARTY_LICENSES.html
  artifacts: { paths: [packaging/generated/], expire_in: 1 week }

package:windows:
  extends: .release
  stage: package
  tags: [windows]                          # runner shell, Protected, sin run_untagged
  needs: [release:check-tag, release:licenses]
  variables:
    GIT_CLEAN_FLAGS: -ffdx -e target/ -e .cargo/
  script:
    - cargo install cargo-packager --locked --version 0.11.8
    - cargo build --release -p client --locked
    - cargo packager --release --formats nsis
    - ./packaging/ci/upload.ps1            # Get-FileHash SHA256 + curl.exe JOB-TOKEN al registry
  artifacts: { paths: [dist-release/*.sha256] }

package:linux:
  extends: .release
  stage: package
  image: ubuntu:22.04
  needs: [release:check-tag, release:licenses]
  variables:
    RUSTUP_HOME: $CI_PROJECT_DIR/.rustup
    XDG_CACHE_HOME: $CI_PROJECT_DIR/.cache  # herramientas del AppImage (spike c)
    APPIMAGE_EXTRACT_AND_RUN: "1"           # basta sin FUSE (medido)
  cache: { key: cargo-$CI_JOB_NAME, paths: [target/, .cargo/registry/, .cargo/bin/, .rustup/, .cache/] }
  before_script:
    - apt-get update && apt-get install -y --no-install-recommends
        ca-certificates curl build-essential pkg-config libwayland-dev file   # medido
    - rustup-init (versión y sha256 fijados) --default-toolchain 1.97.1 --profile minimal
  script:
    - cargo install cargo-packager --locked --version 0.11.8
    - cargo build --release -p client --locked
    - cargo packager --release --formats deb,appimage
    - ./packaging/ci/upload.sh             # sha256sum + curl JOB-TOKEN al registry
  artifacts: { paths: [dist-release/*.sha256] }

release:publish:
  extends: .release
  stage: release
  image: alpine:<fijada>                   # apk add glab curl
  needs: [package:windows, package:linux]
  script:
    - cat dist-release/*.sha256 > SHA256SUMS   # y se sube al registry
    - glab release create "$CI_COMMIT_TAG" --name "Origami Patterns $CI_COMMIT_TAG"
        --notes-file … --assets-links "<json con .exe, .deb, .AppImage, SHA256SUMS>"
```

`.pre` corre antes que `test` aunque no se declare. El global
`CARGO_HOME: $CI_PROJECT_DIR/.cargo` aplica también al runner shell: por eso
`GIT_CLEAN_FLAGS` excluye `.cargo/` y `target/` (el executor shell no tiene caché
de GitLab; sin la exclusión, `-ffdx` borraría 2-3 GB en cada etiqueta). Autenticación
de `glab`: `GLAB_ENABLE_CI_AUTOLOGIN=true`; si la API de releases rechaza el
`CI_JOB_TOKEN` (pitfall de la exploración, P7), variable protegida y enmascarada
`RELEASE_TOKEN` (token de proyecto, scope `api`). `ORIGAMI_INFERENCE_ENDPOINT` NO se
define en estos jobs (D1: la IA no aparece).

### Registro del runner Windows (lo hace el usuario)

1. Descargar `gitlab-runner-windows-amd64.exe` (versión fijada) a
   `C:\GitLab-Runner\gitlab-runner.exe` (la carpeta ya existe, H10).
2. GitLab → Settings → CI/CD → Runners → *New project runner*: etiqueta `windows`,
   SIN «Run untagged jobs», CON «Protected», descripción `pc-sergio-windows-shell`.
   Copiar el `glrt-…`.
3. `gitlab-runner.exe register --url https://gitlab.com --token glrt-… --executor
   shell --shell powershell` (Windows PowerShell 5.1; `pwsh` no está instalado).
4. En `C:\GitLab-Runner\config.toml`: `concurrent = 1` y `builds_dir = "C:/gr/b"`
   (ruta corta: `target/` de Bevy roza `MAX_PATH`).
5. `gitlab-runner.exe install --user ".\<usuario>" --password …` y `gitlab-runner.exe
   start`: corre como el usuario para ver `rustup`, `~/.cargo/bin` y las Build Tools
   de MSVC (como `LocalSystem` no las vería).
6. Settings → Repository → *Protected tags*: `v*`, crear solo Maintainers.
7. Comprobar: `gitlab-runner.exe verify` y que el runner sale verde y «protected».

## Estrategia de actualización (3 etapas)

| Etapa | Qué | Requisitos | Estado |
|-------|-----|------------|--------|
| 1. Aviso | GET de la última Release; toast con enlace; descartar por versión; ajuste y variable para apagarlo | Repo público (H1) | **Se implementa ahora** |
| 2. Descarga asistida | La app descarga el paquete de su plataforma, lo comprueba contra `SHA256SUMS` y lanza el instalador (Windows) o sustituye el AppImage | Etapa 1; nombres de asset estables (ya los fija el CI) | Solo documentada (integridad, no autenticidad) |
| 3. Autoactualización | `cargo-packager-updater` con firmas minisign por artefacto y `latest.json`; clave privada en variable protegida | Gestión de claves; idealmente firma de código Authenticode | Solo documentada (ADR-0014) |

## File Changes

| Archivo | Acción | Lote |
|---------|--------|------|
| `LICENSE`, `packaging/about/about.{toml,hbs}` | Create | 0 |
| `Cargo.toml`, `*/Cargo.toml` (10) | Modify (`[workspace.package]`) | 0 |
| `openspec/changes/instalador-escritorio/gitleaks-report.md` | Create (redactado) | 0 |
| `client/Cargo.toml` | Modify (`[[bin]]`, dep nativa `tracing-subscriber`; metadata packager en 5) | 1, 5 |
| `client/src/main.rs` | Modify (subsistema, `LogPlugin`, hook, argumentos) | 1, 2 |
| `client/src/logging.rs`, `launch_args.rs`, `linux_integration.rs`, `update_check/{mod,version,feed,policy}.rs`, `packaging_guards.rs` | Create | 1, 2, 3, 7, 0-5 |
| `client/src/lib.rs` | Modify (módulos con `cfg`) | 1-7 |
| `client/src/file_drop.rs`, `projects_ui.rs` | Modify (H9, abrir tras importar) | 2 |
| `client/src/app.rs`, `ui_panel.rs`, `ui.rs` | Modify (IA) | 4 |
| `project-store/src/settings.rs`, `client/src/folder_settings/panel.rs`, `client/src/toasts.rs` | Modify | 7 |
| `packaging/nsis/installer{,-0.11.8}.nsi`, `packaging/linux/*`, `packaging/icons/icon.png`, `packaging/ci/upload.{ps1,sh}` | Create | 3, 5, 6 |
| `.gitlab-ci.yml`, `.gitignore` (`packaging/generated/`) | Modify | 6 |
| `README.md`, `client/README.md`, `docs/adr/0014-distribucion-de-escritorio.md` | Modify/Create | 8 |
| `client/index.html` | **Sin cambios** (D7) | — |

## Testing Strategy

| Capa | Qué | Cómo |
|------|-----|------|
| Unit | Todas las funciones puras de arriba | `cargo test -p client <módulo>` / `-p project-store`, TDD estricto |
| Guardas | Config del repo (manifiestos, plantilla NSIS, XML/desktop, CI) | `client/src/packaging_guards.rs` leyendo archivos con `CARGO_MANIFEST_DIR` |
| CI | Etiqueta = versión | `rustc --test` de `version.rs` en `release:check-tag` |
| Manual (verify) | Instalar/desinstalar el `.exe`, «Abrir con», doble clic, AppImage en Ubuntu 22.04, sin red | Lista de comprobación en `verify-report` |

## Migration / Rollout

Sin migración de datos: `AppSettings` solo añade campos con `serde(default)`.
Rollout por etiqueta; el primer release se verifica a mano antes de anunciarlo.
Revertir: ver la propuesta (lotes aditivos).

## Spike: resultados medidos

Hecho el 2026-11-23 en el worktree `feat/instalador-escritorio`, con cambios
TEMPORALES (`[[bin]]`, `windows_subsystem`, metadata del packager, plantilla e icono
de prueba en `packaging-spike/`) ya revertidos. Desviación consciente: `C:` tenía
10,2 GB libres, así que el `target/` del spike fue `F:\origami-spike\target-win`
(`CARGO_TARGET_DIR`, dedicado, no compartido con la copia principal; 2,1 GB tras el
build) y los de Linux, un volumen Docker propio (`origami-spike-cache`).

**a. Windows NSIS** (`cargo install cargo-packager --locked --version 0.11.8`: 366 s
en paralelo con los otros builds; queda en `~/.cargo/bin`).

| Medida | Resultado |
|--------|-----------|
| `cargo build --release -p client --locked` | OK, 0 avisos, **1271 s** (21 min, compartiendo CPU con el build de Linux y la instalación del packager) |
| Subsistema PE del `.exe` | **2 (GUI)**: `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` funciona en `--release` |
| `origami-patterns.exe` | 72 MB |
| `cargo packager --release --formats nsis` | OK, 51 s la 1.ª vez (descarga NSIS 3.09 con hash, `NSIS-ApplicationID.zip` SIN hash y `nsis_tauri_utils.dll` con hash, a `%LOCALAPPDATA%\.cargo-packager\NSIS`), 38 s después |
| Instalador | `target/release/origami-patterns_0.1.0_x64-setup.exe`, **15,8 MB** (LZMA). NO se ejecutó |
| `.nsi` generado | `target/release/.cargo-packager/nsis/x64/installer.nsi`, en **UTF-16 LE** |
| Clave de modo | **`installer-mode`** (o `installMode`). `install-mode` (exploración) da «unknown field» y aborta TODO el packager, Linux incluido |
| `INSTDIR` por defecto | `StrCpy $INSTDIR "$LOCALAPPDATA\${PRODUCTNAME}"` (l. 380 del generado). **Plantilla propia obligatoria** para `Programs` (no hay clave de config) |
| `nsis.template = "../packaging/…"` | Funciona: rutas relativas al `Cargo.toml` del paquete. Con la plantilla, la l. 380 sale `$LOCALAPPDATA\Programs\${PRODUCTNAME}` |
| Bug H4 | **Confirmado**: con la plantilla original el bloque «Delete app associations» sale VACÍO; con `association.extensions` sale `!insertmacro APP_UNASSOCIATE "origami" …` |
| Bug NUEVO | El comando de la asociación es `$INSTDIR\${MAINBINARYNAME}.exe $\"%1$\"`: la ruta del exe va **sin comillas** y `INSTDIR` tiene espacios. La plantilla propia la entrecomilla |
| `resources` relativos | `../THIRD_PARTY_NOTICES.md` se resuelve contra `client/` (`File /a "/oname=THIRD_PARTY_NOTICES.md" "C:\…\THIRD_PARTY_NOTICES.md"`) |
| Página de licencia | `!define LICENSE ""`: sin `license-file` no hay página (se deja así) |
| ProgId | `name` de la asociación es la clase del registro: usar `OrigamiPatterns.Project`, no un texto con espacios |

**b. Trunk / wasm** (Trunk 0.21.14; sonda mínima en el scratchpad con un paquete
`client`, `[[bin]] name = "origami-patterns"` y `wasm-bindgen 0.2.126`):

| `index.html` | Resultado |
|--------------|-----------|
| sin atributos | **OK: `client-<hash>.js` y `client-<hash>_bg.wasm`** (Trunk usa el nombre del PAQUETE; pasa `--out-name=client` a wasm-bindgen sobre `origami-patterns.wasm`) |
| `data-target-name="client"` | **FALLA**: «cargo artifacts not found for target crate» |
| `data-bin="origami-patterns"` | OK, pero renombra a `origami-patterns-<hash>.js` |
| `data-bin` + `data-target-name="client"` | **FALLA** igual |
| sin `[[bin]]` (línea base) | `client-<hash>.js`: mismos NOMBRES; el hash difiere (el crate del bin pasa a llamarse `origami_patterns`) |

Conclusión (D7): `client/index.html` NO se toca; los nombres del `dist/` no
cambian, los bytes del wasm sí (ADR-0011 no fija bytes; el otro repo fija versión).
`cargo check --target wasm32-unknown-unknown -p client --locked` con el `[[bin]]`:
**OK, 0 avisos, 131 s** (target propio).

**c. Linux en Docker** (`ubuntu:22.04`, rustup 1.97.1, worktree montado en solo
lectura, caché en volumen propio):

| Medida | Resultado |
|--------|-----------|
| Paquetes de sistema para COMPILAR | `ca-certificates curl build-essential pkg-config libwayland-dev` (+ `file` para linuxdeploy). **Sin `libxkbcommon-dev` ni `libudev-dev`** (H6 confirmado) |
| Tiempos | apt 207 s · rustup 121 s · `cargo install cargo-packager` 82 s · `cargo build --release` **521 s** (6 CPU) · packager 17 s (deb + AppImage) |
| `NEEDED` del binario | `libwayland-client.so.0`, `libgcc_s.so.1`, `libm.so.6`, `libc.so.6`, `ld-linux-x86-64.so.2` (`ldd` añade `libffi.so.8` vía wayland) |
| `dpkg-shlibdeps` | `libc6 (>= 2.35), libgcc-s1 (>= 4.2), libwayland-client0 (>= 1.11.0)` |
| glibc máxima | **GLIBC_2.35** por `hypot`/`hypotf` (libm). Mínimo real: Ubuntu 22.04, Debian 12, Fedora 36. Compilar en 22.04 NO es conservador: es el suelo |
| Tamaños | binario 136 MB (con símbolos; `strip` lo deja en 83 MB pero quita los nombres de las trazas de pánico: NO se stripea), `.deb` **32 MB**, AppImage **29 MB** |
| `.deb` | `Depends: libwayland-client0` (lo declarado), `Maintainer:` VACÍO (fijar `authors`), descripción = la del paquete (fijar `description` en la metadata), recursos en `usr/lib/origami-patterns/`, **sin** `usr/share/doc/…/copyright` |
| `.desktop` generado | `Exec=origami-patterns %F`, `Categories=` vacío, `MimeType=application/x-origami` solamente → hace falta `deb.desktop-template` para los demás tipos y las categorías |
| AppImage | **Acepta el PNG provisional** 256×256 (857 bytes). `APPIMAGE_EXTRACT_AND_RUN=1` basta sin FUSE ni `--privileged`. Empaqueta `libwayland-client.so.0` y `libffi.so.8` |
| Herramientas AppImage | se descargan a `~/.cache/.cargo-packager/AppImage`: linuxdeploy «1-alpha 659c9db (2024-07-26)», appimagetool «continuous build 295 (2025-12-04)» y el runtime de `type2-runtime/releases/continuous`: **sin versión ni hash** (riesgo de reproducibilidad, ya en la exploración). En CI: `XDG_CACHE_HOME=$CI_PROJECT_DIR/.cache` para cachearlas |
| Librerías por `dlopen` (no visibles a `ldd`) | X11/xkbcommon (winit) y Vulkan/EGL (wgpu): se declaran a mano en `deb.depends` y se comprueban en el `verify` arrancando en un Ubuntu 22.04 limpio |

Configuración resultante (lote 5, la parte confirmada):

```toml
[package.metadata.packager]
product-name = "Origami Patterns"
identifier = "com.origamipatterns.editor"
publisher = "Origami Patterns"
description = "Editor de patrones de origami"
icons = ["../packaging/icons/icon.png"]
resources = [
  { src = "../LICENSE", target = "LICENSE" },
  { src = "../THIRD_PARTY_NOTICES.md", target = "THIRD_PARTY_NOTICES.md" },
  { src = "../packaging/generated/THIRD_PARTY_LICENSES.html", target = "THIRD_PARTY_LICENSES.html" },
]
file-associations = [{ extensions = ["origami"], mime-type = "application/x-origami",
  description = "Proyecto de Origami Patterns", name = "OrigamiPatterns.Project" }]

[package.metadata.packager.nsis]
installer-mode = "currentUser"
template = "../packaging/nsis/installer.nsi"

[package.metadata.packager.deb]
depends = ["libc6 (>= 2.35)", "libgcc-s1", "libwayland-client0", "libxkbcommon-x11-0",
  "libx11-6", "libx11-xcb1", "libxcursor1", "libxrandr2", "libxi6", "libvulkan1 | libegl1"]
desktop-template = "../packaging/linux/origami-patterns.desktop"
files = { "../LICENSE" = "usr/share/doc/origami-patterns/copyright",
  "../packaging/linux/origami-patterns.xml" = "usr/share/mime/packages/origami-patterns.xml" }
```

(`deb.files` y `desktop-template` no se ejercitaron en el spike: los nombres salen
del esquema de 0.11.8 y los confirma la primera ejecución del lote 5; el error de
`install-mode` demuestra que una clave mal escrita aborta en el acto, no en silencio.)

## ADR-0014 propuesto (resumen)

**Distribución de escritorio.** cargo-packager 0.11.8 fijado; NSIS por usuario en
`$LOCALAPPDATA\Programs\Origami Patterns` con plantilla propia (Abrir con sin robar
predeterminados, desinstalación que limpia sus claves y nunca toca datos); `.deb` y
AppImage compilados en `ubuntu:22.04`; binario `origami-patterns` sin consola en
release y con registros a archivo; release por etiqueta `vX.Y.Z` en runners locales
(Docker y shell Windows protegido); licencias de terceros generadas por cargo-about
con lista cerrada; sin firma de código (SmartScreen avisará); actualizaciones en tres
etapas, solo el aviso implementado. Alternativas descartadas: cargo-dist, cargo-wix
(MSI), NSIS a mano, `tracing-appender`, IA por feature.

## Risks

| Riesgo | Mitigación |
|--------|------------|
| Repo privado: aviso y descargas no funcionan (H1) | Decisión del usuario tras el informe gitleaks; el aviso falla en silencio |
| Plantilla NSIS bifurcada | Copia prístina + guarda de versión |
| Hash del wasm web cambia con `[[bin]]` (nombres no) | Ver spike b; ADR-0011 no fija bytes |
| Runner shell ejecuta código en el PC | Protected + etiquetas protegidas + `rules` solo de etiqueta |
| AppImage descarga herramientas sin hash | Documentado; caché de `.cargo-packager` |
| Sin firma: SmartScreen | README |
| `glab` y `CI_JOB_TOKEN` | Plan B con `RELEASE_TOKEN` |
| Librerías por `dlopen` del `.deb` no medibles con `ldd` | `deb.depends` explícito + arranque en Ubuntu 22.04 limpio en el `verify` |
| Duración de los jobs | Medido: Windows 21 min con CPU compartida, Linux ~17 min en frío (apt+rustup+packager+build); ambos bajo el tope de 60 min; con caché, ~10 |
| Clave mal escrita en la metadata del packager | Aborta el empaquetado entero (medido con `install-mode`): falla visible, no silenciosa |

## Open Questions

- [ ] Ninguna bloqueante. A confirmar en el primer release real: autenticación de
  `glab` con `CI_JOB_TOKEN`, y la descarga pública de assets con el repo ya público.
- [x] Alinear con las specs D5 (abrir tras importar SOLO si el lote es de un archivo): hecho en
  `specs/desktop-launch/spec.md`.
- [ ] Seguimiento fuera de este cambio: `libxkbcommon-dev` y `libudev-dev` sobran en
  `client:test` y `lint:clippy-client` (medido en el spike), pero los 9 jobs no se tocan aquí.
