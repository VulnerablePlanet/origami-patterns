# Tasks: Instalador de escritorio (Windows y Linux)

> Etiquetas: [P] puro, [G] guarda, [CI] solo en CI, [M] manual, **[USUARIO]** lo hace el usuario, **[SPIKE]** toca archivos que solo existen tras el spike (plantilla NSIS, `desktop-template`, XML MIME, icono). STRICT TDD: RED (test que falla, escenario citado) → GREEN → REFACTOR. Sin `cargo build`; nada compila en release en local (solo CI).
> **Cierre de lote** (última tarea de cada lote): `cargo fmt --all -- --check`, `cargo clippy --workspace -- -D warnings`, `cargo check --target wasm32-unknown-unknown -p client`, tests DEL LOTE (`cargo test -p client <módulo>`; nunca todo el motor en debug, si hace falta `--profile ci`); commit convencional en español, SIN atribución de IA ni Co-Authored-By; `git push -o ci.skip`.
> Tamaño (aprox.) por lote en el encabezado. Este artefacto excede las 530 palabras de la plantilla a propósito (9 lotes, TDD y tareas del usuario).

## Lote 0: licencia y secretos (~14 archivos, 1 test)
- [x] 0.1 Ejecutar gitleaks (Docker, versión fijada, `--redact`, `--log-opts=--all`) sobre TODO el historial; escribir `gitleaks-report.md` redactado.
- [-] 0.2 **[USUARIO]** Leer el informe, rotar secretos si los hay y decidir/hacer el cambio de visibilidad del repo (el agente NO lo toca). VISIBILIDAD HECHA (2026-12-05): repo `PUBLIC`, verificado con `gh repo view`; gitleaks 0 hallazgos (0.1, y 4.11 de `migracion-github`: 714 commits). La revisión/rotación de secretos NO tiene evidencia: TRASLADADA a `correcciones-v0-1-1` (tarea [USUARIO]).
- [x] 0.3 Crear `LICENSE` (Apache-2.0).
- [x] 0.4 RED `los_10_manifiestos_heredan_version_y_licencia` [G] en `client/src/packaging_guards.rs` (spec desktop-packaging «paquetes heredan versión»).
- [x] 0.5 GREEN `[workspace.package]` (version, license, authors, repository, publish) en `Cargo.toml` y `x.workspace = true` en los 10 `Cargo.toml`.
- [x] 0.6 Crear `packaging/about/about.toml` (lista aceptada, targets Windows/Linux) y `about.hbs`; añadir `packaging/generated/` a `.gitignore`.
- [x] 0.7 RED/GREEN guarda `third_party_licenses_no_se_versiona` [G] (`.gitignore` lo contiene).
- [x] 0.8 Cierre de lote 0.

## Lote 1: binario, consola y registros (~5 archivos, ~10 tests)
- [x] 1.1 RED `log_dir_por_plataforma` [P] (spec «ruta del registro»; `logging.rs` no existe).
- [x] 1.2 GREEN `LogDirs`, `log_dir`, `log_file_name`, `KEEP_LOGS`; `pub mod logging` con `cfg(not(wasm32))` en `lib.rs`.
- [x] 1.3 RED `poda_ignora_ajenos_y_ordena_por_ms_no_por_texto` + `exceso_de_archivos_deja_n` [P] (spec «rotación»).
- [x] 1.4 GREEN `files_to_prune`.
- [x] 1.5 RED `panic_report_incluye_mensaje_y_ubicacion` [P] (spec «hook de pánico») → GREEN `panic_report`.
- [x] 1.6 RED `init_log_file_crea_carpeta_y_poda` (con `tempfile`; spec «carpeta inexistente») y `destino_no_escribible_no_es_fatal` → GREEN `init_log_file`, `file_fmt_layer`, `install_panic_hook`.
- [x] 1.7 `client/Cargo.toml`: `[[bin]] name = "origami-patterns"` y dep nativa `tracing-subscriber`; `main.rs`: `windows_subsystem` bajo `not(debug_assertions)`, `LogPlugin{fmt_layer}` e instalación del hook solo en release nativo; fallo de log = seguir sin archivo.
- [x] 1.8 RED/GREEN guarda: `client/index.html` NO declara `data-target-name` ni `data-bin` (spec «web intacta», D7: el atributo rompe `trunk build`; el archivo NO se toca).
- [-] 1.9 (PARCIAL: renombrado verificado por `cargo metadata`/`clippy`; los 9 jobs [CI] VERIFICADOS) Verificación del renombrado con `cargo run -p client` y `trunk build`. TRASLADADA a `correcciones-v0-1-1`: el CI NO ejecuta `trunk build` (el job `client-wasm-build` de `.github/workflows/ci.yml` solo hace `cargo build --target wasm32-unknown-unknown -p client`). Decisión del usuario (2026-12-05): añadir `trunk build` al CI en la v0.1.1 comprobando que `dist/` conserva `client-<hash>.js` y `client-<hash>_bg.wasm`.
- [x] 1.10 Cierre de lote 1.

## Lote 2: argumentos de arranque (~5 archivos, ~12 tests)
- [x] 2.1 RED `deliver_dropped_sin_cliente_conserva_los_archivos` (H9, spec «orden de arranque») en `file_drop.rs`.
- [x] 2.2 GREEN `let Some(client) = … else { return }` ANTES de `take_ready()`.
- [x] 2.3 RED `files_from_args`: mixtos, solo argv[0], `file://`, espacios, no UTF-8, `--appimage-*` (spec «argumentos mixtos»/«sin argumentos») → GREEN `launch_args.rs` (`LaunchFiles`, `files_from_args`).
- [x] 2.4 RED `classify`: raíz/uuid válido, `..`, uuid inválido, nieta, otro nombre, fuera (spec «dentro de la carpeta») → GREEN `LaunchTarget`, `classify`.
- [x] 2.5 RED `decide_abrir_tras_importar` [P]: UN archivo y UN proyecto → abrir; varios → no abrir (D5, spec «varios archivos»).
- [x] 2.6 GREEN `LaunchArgsRes` + `dispatch_launch_args` (una vez, con `StoreClientRes`; canonicaliza en el adaptador; `projects_ui.rs` abre tras importar y avisa).
- [x] 2.7 Verificación [M] de argumentos de arranque. EVIDENCIA (2026-12-05): hecho con el `.exe` INSTALADO (`origami-patterns.exe <archivo>`, mismo código de argumentos de arranque) en vez de `cargo run -p client` (decisión del usuario: no compilar en local). (a) `R/<uuid>/project.origami` se abre directamente como proyecto: OK. (b) `.origami` fuera de R: se importa como proyecto nuevo y se abre, PERO el aviso «Se importó una copia de «X» en tu carpeta de proyectos.» NO se ve (bug TRASLADADO a `correcciones-v0-1-1`). (c) `.cp` (cuadrado con diagonal valle) y `.pdf` (dragon_drop_cp) se importan y abren correctamente; un `.svg` vectorizado (potrace) se rechaza con motivo claro (correcto). (d) mismo proyecto en otra instancia: «Este proyecto está abierto en otra ventana. Estás en modo solo lectura.» y el `lock.json` sigue siendo de la primera: OK. (e) dos archivos (`.fold` + `.cp`): la app se queda en la lista con los dos destacados y ninguno abierto: OK. (f) carpeta con espacios y `file:///F:/origami-e2e/prueba%202.7/cuadrado.cp`: se importa y abre: OK.
- [x] 2.8 Cierre de lote 2.

## Lote 3: integración XDG de Linux (~4 archivos, ~10 tests) [SPIKE: XML y `.desktop`]
- [x] 3.1 Crear `packaging/linux/origami-patterns.xml` (`*.origami`, `*.cp`, `*.fold`) [SPIKE].
- [x] 3.2 RED `quote_exec_arg`: espacios, `"`, `` ` ``, `$`, `\`, `%`→`%%` (spec «citado») → GREEN en `linux_integration.rs`.
- [x] 3.3 RED `plan_registration`: primera ejecución, idempotencia, AppImage movido, sin `APPIMAGE` vacío (spec «plan de registro») → GREEN `desktop_entry`, `FileWrite`, `plan_registration`.
- [x] 3.4 Crear `packaging/linux/origami-patterns.desktop` (plantilla del `.deb`) [SPIKE].
- [x] 3.5 RED/GREEN guardas [G]: un único XML incluido con `include_str!`; el `.desktop` lista los mismos `MIME_TYPES`; ninguna escritura a `mimeapps.list`.
- [x] 3.6 Adaptador `cfg(target_os="linux")`: escritura atómica, `update-*-database` ignorando fallos; invocar desde `main.rs` solo con `APPIMAGE`.
- [x] 3.7 Cierre de lote 3. (El adaptador Linux NO se ha compilado en local: pendiente de CI.)

## Lote 4: IA oculta sin endpoint (~3 archivos, ~6 tests)
- [x] 4.1 RED `inference_endpoint`: variable definida, debug sin variable, release sin variable (spec «resolución»).
- [x] 4.2 GREEN `inference_endpoint` const y `INFERENCE_ENDPOINT` en `app.rs`.
- [x] 4.3 RED `ai_available` filtra el botón `Generate` y la línea `G` de la ayuda → GREEN en `ui_panel.rs`/`ui.rs`; `request_inference` sale sin petición con `None`.
- [x] 4.4 Guarda [G]: el build web sigue usando `/infer` (spec «la web no cambia»).
- [x] 4.5 Cierre de lote 4.

## Lote 5: empaquetado (~8 archivos, ~8 guardas) [SPIKE: plantilla NSIS, `desktop-template`, XML, icono]
- [x] 5.1 Icono provisional `packaging/icons/icon.png` 256×256 [SPIKE].
- [x] 5.2 `packaging/nsis/installer-0.11.8.nsi`: copia PRÍSTINA del generado por 0.11.8 (en UTF-8) [SPIKE].
- [x] 5.3 RED guardas de la plantilla [G]: contiene `$LOCALAPPDATA\Programs`, no `RMDir /r` ni `appdata_paths`, comando `.origami` con exe entrecomillado, 4 extensiones de `OpenWithProgids` iguales a las de `launch_args` y su limpieza, itera `association.extensions`.
- [x] 5.4 GREEN `packaging/nsis/installer.nsi` aplicando la tabla del diseño (INSTDIR, comando, Abrir con, desasociar, sin datos) [SPIKE].
- [x] 5.5 RED guardas de `client/Cargo.toml` [G]: sin `appdata-paths`; `file-associations` solo `origami`; `installer-mode = "currentUser"`; versión base del encabezado NSIS = `--version` del CI.
- [x] 5.6 GREEN `[package.metadata.packager]` (+`nsis`, `deb`: depends, `desktop-template`, `files`) según el diseño [SPIKE].
- [x] 5.7 (VERIFICADO 2026-11-24, ver apply-progress) Verificación de claves de `deb.files` y `desktop-template` (no ejercitadas en el spike): primera ejecución real de `cargo packager --formats deb` en Docker `ubuntu:22.04` (no es compilación local en release: justificada, una vez, con volumen de caché propio) [M].
- [x] 5.8 Cierre de lote 5. (Pendiente 5.7 [M]: Docker no disponible al cerrar; ver apply-progress.)

## Lote 6: CI de release (~5 archivos, ~6 tests)
- [x] 6.1 RED `tag_matches`: coincide, `v0.2.1` vs `0.2.0`, `foo` (spec «etiqueta igual a versión») y `workspace_version` → GREEN `update_check/version.rs` (std puro, sin `crate::`).
- [x] 6.2 RED `la_etiqueta_de_ci_coincide` (no-op sin `CI_COMMIT_TAG`) → GREEN.
- [x] 6.3 RED guardas sobre `.gitlab-ci.yml` [G]: 8 jobs `extends .no_en_etiqueta`, `db:migrate` con `when: never` en etiqueta, jobs de release solo con `$CI_COMMIT_TAG` o con `$RELEASE_DRY_RUN == "1"` en un pipeline `web`, `release:check-tag` y `release:publish` NUNCA en el ensayo, `package:windows` con `tags: [windows]`.
- [x] 6.4 GREEN `.gitlab-ci.yml`: `workflow`, `.no_en_etiqueta`, `.release`, `release:check-tag`, `release:licenses`, `package:windows`, `package:linux`, `release:publish`; `packaging/ci/upload.{ps1,sh}`.
- [-] 6.5 [CI] ENSAYO (decisión del usuario, 2026-11-23: opción «dry run», NO etiquetas de prueba): solo tras 6.6, «Run pipeline» con `RELEASE_DRY_RUN=1` SOLO empaqueta: corre `release:licenses`, `package:windows` y `package:linux` (ningún job de prueba ni `db:migrate`, para no competir por Docker; el ensayo se lanza sobre `staging`, cuyas pruebas ya pasaron en el MR) y deja `.exe`, `.deb`, AppImage con `LICENSE` y `THIRD_PARTY_LICENSES` y los `.sha256` como ARTEFACTOS del job; `release:check-tag` y `release:publish` NO corren y no se crea ninguna Release. Ojo: el runner Windows es Protected y solo toma jobs de ramas o etiquetas protegidas, así que el ensayo se lanza sobre una rama protegida (p. ej. `staging` tras el MR) o protegiendo temporalmente la rama. La comprobación «etiqueta ≠ versión falla antes de empaquetar» queda cubierta por los tests de 6.1/6.2 y se confirma en el primer release real. **SUSTITUIDA por `migracion-github`**: el ensayo es ahora `workflow_dispatch` de `release.yml` sin entradas (tareas 2.6-2.9 de ese cambio, hechas: `.exe`, `.deb`, AppImage y `.sha256` como artefactos; `publish` omitido).
- [-] 6.6 **[USUARIO]** Registrar el runner Windows con los 7 pasos del diseño (descarga, runner de proyecto etiqueta `windows` + Protected + sin untagged, `register` shell powershell, `concurrent=1` y `builds_dir`, `install` como usuario, etiquetas protegidas `v*`, `verify`). **SUSTITUIDA por `migracion-github`: ya no hace falta.** Windows se empaqueta en el runner hospedado `windows-2022` de GitHub Actions; no hay runner propio que registrar (y el 57044373 se da de baja en la tarea 4.8 de ese cambio).
- [-] 6.7 **[USUARIO]** Si `glab` rechaza `CI_JOB_TOKEN`: crear la variable protegida y enmascarada `RELEASE_TOKEN` (scope `api`). **SUSTITUIDA por `migracion-github`**: `publish` usa el `GITHUB_TOKEN` del workflow con `contents: write`; no hay `glab` ni `RELEASE_TOKEN`.
- [x] 6.8 Cierre de lote 6 (la compilación en release ocurre SOLO en CI).

## Lote 7: aviso de actualización (~7 archivos, ~16 tests)
- [x] 7.1 RED `is_newer`: más nueva, igual/anterior, inválida, prerrelease, prefijo `v` (spec «comparación»); GREEN `Version`, `parse`, `is_newer` (ampliando `version.rs`).
- [x] 7.2 RED `parse_latest_release` con fixture JSON real de GitLab y JSON malformado (spec «respuesta malformada») → GREEN `feed.rs`.
- [x] 7.3 RED `should_check` (ajuste, `ORIGAMI_NO_UPDATE_CHECK`) y `decide` (nueva, descartada, error = `Nothing`) → GREEN `policy.rs`.
- [x] 7.4 RED `config_antiguo_sin_check_updates_vale_activo` en `project-store/src/settings.rs` (`cargo test -p project-store`) → GREEN `check_updates` y `dismissed_update` con `serde(default)`; `SETTINGS_SCHEMA` sigue en 1.
- [x] 7.5 Adaptador nativo (`ehttp` en hilo + canal), `cfg(not(wasm32))`; la web no compila el módulo (spec «solo escritorio») [G].
- [x] 7.6 Interruptor «Avisar de versiones nuevas» en `folder_settings/panel.rs`; acción de enlace y «No avisar de esta» en `toasts.rs`.
- [x] 7.7 Verificación [M] (puntos 1 y 2). EVIDENCIA (2026-12-05): con el `.exe` oficial midiendo conexiones TCP del proceso cada 100 ms durante 20 s: línea base con avisos activos = 1 conexión a `vulnerableplanet.github.io` (2606:50c0:8000::153:443); con `ORIGAMI_NO_UPDATE_CHECK=1` = 0; con la casilla «Avisar de versiones nuevas» desmarcada = 0 y `config.json` queda `{"schema":1,"projects_dir":null,"check_updates":false}`; sin red (Wi-Fi cortado, feed inalcanzable): arranca normal, sin avisos ni errores, 0 conexiones. Nota: la consulta ya no va a gitlab.com sino al feed de GitHub Pages (`actualizacion-automatica`). Punto 3 (aviso con una versión más nueva) se verifica en la C.4 de `actualizacion-automatica` (E2E v0.1.0 a v0.1.1).
- [x] 7.8 Cierre de lote 7 (incluye `cargo test -p project-store`).

## Lote 8: documentación (~4 archivos)
- [x] 8.1 `docs/adr/0014-distribucion-de-escritorio.md` (decisiones D1-D13, tres etapas de actualización; etapas 2 y 3 solo documentadas).
- [x] 8.2 `README.md` y `client/README.md`: instalación, SmartScreen sin firma, «Abrir con», pasos del runner, desactivar avisos.
- [x] 8.3 Comentario `x11`/`wayland` en `client/Cargo.toml`.
- [x] 8.4 Cierre de lote 8.

## Lote final: verificación manual
- [x] 9.1 **[USUARIO]** Instalador oficial. EVIDENCIA (2026-12-05, paquetes oficiales de la Release `v0.1.0` bajados con `gh release download`; los tres verifican contra `SHA256SUMS`): `origami-patterns_0.1.0_x64-setup.exe` con el asistente normal: SIN UAC (confirmado por el usuario); instala en `%LOCALAPPDATA%\Programs\Origami Patterns`, registra DisplayVersion 0.1.0; `.origami` a ProgID `OrigamiPatterns.Project` como predeterminado; `.cp/.fold/.svg/.pdf` SOLO en `OpenWithProgids` (`OrigamiPatterns.Import`), sin quitar a otros (`.svg` conserva VSCode, Zed, Brave...); doble clic en un `.origami` abre la app; «Abrir con» la ofrece en `.fold`; sin consola (subsistema PE = 2, GUI; sin hijo conhost). Registro: `%LOCALAPPDATA%\Origami Patterns\logs\origami-patterns-<ms>-<pid>.log` con INFO de bevy_render (AdapterInfo) y de `client::app`. PARCIAL: el pánico en el registro NO se pudo probar en real (el binario oficial no tiene forma de provocarlo); cubierto por los tests unitarios de `panic_report`/`install_panic_hook`; la prueba real se TRASLADA a `correcciones-v0-1-1`. Nota de método: con la app abierta, el tamaño que lista el Explorador/`Get-ChildItem` sale 0 (NTFS no actualiza la entrada de directorio de un archivo abierto): leer el registro tras cerrar la app.
- [x] 9.2 **[USUARIO]** Desinstalar. EVIDENCIA (2026-12-05): desaparecen INSTDIR, la clave `Uninstall\Origami Patterns`, los ProgIDs y las entradas de `OpenWithProgids`; foto de datos antes/después (`03-Foto-Datos.ps1`): ningún archivo de usuario borrado; los cambios en proyectos se explican por el uso (un renombrado hecho por el usuario). Hallazgos menores TRASLADADOS a `correcciones-v0-1-1`: `HKCU\Software\Classes\.origami` conserva `(default)=OrigamiPatterns.Project` tras desinstalar (asociación huérfana); `uninstall.exe /P` no es pasivo (muestra el asistente y espera «Desinstalar»).
- [x] 9.3 **[USUARIO]** Ubuntu 22.04 limpio. EVIDENCIA (2026-12-05): distro WSL NUEVA `origami-oficial-22` (Ubuntu 22.04.5, rootfs de `docker export ubuntu:22.04`). `.deb`: `apt install ./origami-patterns_0.1.0_amd64.deb` resuelve TODAS las dependencias (Depends: libc6 (>= 2.35), libgcc-s1, libwayland-client0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxrandr2, libxi6, libvulkan1 | libegl1); `ldd` sin «not found»; instala `/usr/bin/origami-patterns`, `.desktop`, MIME `origami-patterns.xml` e icono 256; la ventana se abre con WSLg (vista por el usuario; renderizado llvmpipe por software, propio de WSL); registro en `~/.local/state/Origami Patterns/logs`. AppImage: arranca con SOLO `fuse3` (sin `libfuse2`, como un Ubuntu 22.04 de escritorio de serie); 1.ª ejecución crea `~/.local/share/applications/origami-patterns.desktop` y `~/.local/share/mime/packages/origami-patterns.xml`; 2.ª ejecución NO reescribe (mtime idéntico al nanosegundo); tras moverlo a una carpeta con espacios reescribe SOLO el `.desktop` con `Exec="/root/Otra carpeta/origami-patterns_0.1.0_x86_64.AppImage" %F` entrecomillado; sin red (`unshare -n`, sin DNS) vive 25 s y su registro no tiene errores. Límite: doble clic y «Abrir con» de GNOME no se prueban en WSLg.
- [-] 9.4 **[USUARIO]** Confirmar que `trunk build` y `cargo run -p client` siguen igual y que el `dist/` web conserva nombres. TRASLADADA a `correcciones-v0-1-1` junto con 1.9: el CI no ejecuta `trunk build`; decisión del usuario (2026-12-05): añadirlo al CI en la v0.1.1 comprobando que `dist/` conserva `client-<hash>.js` y `client-<hash>_bg.wasm`; la parte `cargo run -p client` va con ese desarrollo.

## Lote de cierre (post-verify)
- [x] 10.1 A2: spec `desktop-logging` alineada con `log_dir` (`state_dir` primero, `data_local_dir` si no; 4 escenarios).
- [x] 10.2 A3: guarda `main_conserva_el_subsistema_windows_en_release` (+ función pura `has_windows_subsystem` con test de la variante sin la línea).
- [x] 10.3 A4: `register_appimage(appimage, data_home)` portable y probada con directorio temporal (escritura atómica, idempotencia, error en destino imposible).
- [x] 10.4 A5: specs a `THIRD_PARTY_LICENSES.html`; el `.deb` lo instala en `usr/share/doc/origami-patterns/` (`deb.files`) + guarda.
- [x] 10.5 `Icon=origami-patterns` en el `.desktop` del AppImage y PNG 256x256 en `hicolor/256x256/apps/` dentro del plan de registro.
- [x] 10.6 `update-*-database` fuera del hilo principal (`refresh_commands` pura + `spawn_refresh` en hilo).
- [x] 10.7 Sin `expect` en el candado de la consulta de actualización (candado envenenado = se recupera, no hay pánico).
- [x] 10.8 `open_release_url` restringe a `https://gitlab.com` exacto (`is_allowed_release_url`, pura).
