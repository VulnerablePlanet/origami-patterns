# Apply-progress: instalador-escritorio

Modo: Strict TDD. Artefactos: openspec.

## Lote 0 (completo salvo 0.2, del usuario)

- [x] 0.1 gitleaks v8.30.1 (Docker, `--redact`, `--log-opts=--all`) sobre un espejo con todas las referencias: 657 commits con diff, 0 hallazgos. Informe FUERA del repo (scratchpad de la sesión).
- [ ] 0.2 [USUARIO] pendiente.
- [x] 0.3 `LICENSE` (texto oficial Apache-2.0, 11358 bytes).
- [x] 0.4–0.5 `[workspace.package]` y herencia en los 10 manifiestos.
- [x] 0.6 `packaging/about/about.{toml,hbs}`; `/packaging/generated/` en `.gitignore`.
- [x] 0.7 guarda `third_party_licenses_no_se_versiona`.
- [x] 0.8 cierre de lote.

### TDD Cycle Evidence

| Tarea | Test | RED | GREEN | REFACTOR |
|-------|------|-----|-------|----------|
| 0.4/0.5 | los_10_manifiestos_heredan_version_y_licencia, el_raiz_fija_version_y_licencia_apache | falló (engine sin `version.workspace`) | pasa | fmt |
| 0.3 | license_es_el_texto_completo_de_apache_2 | falló (sin LICENSE) | pasa | - |
| 0.6 | about_toml_acepta_la_lista_del_diseno_y_los_dos_targets | falló (sin about.toml) | pasa | - |
| 0.7 | third_party_licenses_no_se_versiona | falló | pasa | guarda acepta `/` inicial |

Puertas: fmt OK, clippy `-D warnings` OK, `cargo check --target wasm32-unknown-unknown -p client` OK, `cargo test -p client --lib packaging_guards` 5/5.

Verificación de cargo-about: no instalado; su configuración se verifica en el job `release:licenses` (lote 6) y por la guarda de la lista aceptada.

## Lote 1: binario, consola y registros (completo salvo verificaciones [M]/[CI] de 1.9)

- [x] 1.1-1.6 `client/src/logging.rs` (nativo, `cfg(not(wasm32))` en `lib.rs`): `LogDirs` (+`from_system`), `log_dir`, `log_file_name`, `KEEP_LOGS`, `files_to_prune` (ordena por ms numérico, ignora ajenos), `panic_report`, `init_log_file`, `file_fmt_layer`, `install_panic_hook` (encadena el hook previo; traza con `Backtrace::force_capture`).
- [x] 1.7 `[[bin]] name = "origami-patterns"` + `tracing-subscriber = "0.3"` nativa en `client/Cargo.toml`; `main.rs`: `windows_subsystem` bajo `not(debug_assertions)`, `LogPlugin { fmt_layer }` + hook solo en `all(not(wasm32), not(debug_assertions))`; si `init_log_file` falla, sigue con la consola de Bevy (sin hook).
- [x] 1.8 guarda sobre la etiqueta `<link data-trunk rel="rust" href="Cargo.toml">` (`client_trunk_link`), no sobre el archivo entero; `index.html` sin tocar.
- [ ] 1.9 PARCIAL. Hecho: `cargo metadata` expone el único bin `origami-patterns` (`cargo run -p client` lo elige); ningún script/README/CI nombra `client.exe` ni `target/release/client`. PENDIENTE del usuario: `trunk build` conserva `client-<hash>.js` [M] y los 9 jobs de CI [CI].
- [x] 1.10 puertas de cierre (abajo).

### TDD Cycle Evidence (lote 1)

| Tarea | Test | RED | GREEN | REFACTOR |
|-------|------|-----|-------|----------|
| 1.1/1.2 | log_dir_por_plataforma, nombre_lleva_marca_y_pid | `todo!()` en las 5 funciones: 5 fallos | pasa | - |
| 1.3/1.4 | poda_ignora_ajenos_y_ordena_por_ms_no_por_texto, exceso_de_archivos_deja_n | falla (todo!) | pasa | `parse_log_name` compartido |
| 1.5 | panic_report_incluye_mensaje_y_ubicacion | falla (todo!) | pasa | - |
| 1.6 | init_log_file_crea_carpeta_y_poda, destino_no_escribible_no_es_fatal | fallan (todo!) | pasan | poda deja KEEP_LOGS-1 + el nuevo |
| 1.8 | la_guarda_distingue_la_etiqueta_del_cliente_de_comentarios_y_worker, index_html_no_declara_nombre_de_binario_para_trunk | fallan (todo!) | pasan | - |

Nota: `index_html_no_declara...` nace verde contra el HTML real (la guarda protege un estado ya correcto); su RED honesto es el test sintético, que prueba que la guarda SÍ ve `data-target-name` en la etiqueta del cliente y NO ve `data-bin` del comentario ni del worker.

### Puertas de cierre del lote 1
- `cargo fmt --all -- --check` OK.
- `cargo clippy --workspace -- -D warnings` OK; además la rama release de `main.rs` (invisible en debug) comprobada con `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client -- -D warnings` en un target-dir aparte (borrado): OK, sin compilar release.
- `cargo check --target wasm32-unknown-unknown -p client` OK.
- `cargo test -p client --lib`: 1149 passed, 0 failed, 7 ignored (incluye logging 7/7 y packaging_guards 7/7).

### Hallazgos
- API real bevy_log 0.18.1: `LogPlugin::fmt_layer: fn(&mut App) -> Option<BoxedFmtLayer>`, `BoxedFmtLayer = Box<dyn Layer<PreFmtSubscriber> + Send + Sync>` exportado como `bevy::log::BoxedFmtLayer`; `None` = formateador por defecto (stderr).
- El disco C: se llenó (0 bytes): rompió el enlazado con `LNK1318` (falso «PDB LIMIT») y `rustc-LLVM ERROR: no space on device`. No es un fallo del código.

## Lote 2: argumentos de arranque (completo salvo 2.7 [M], del usuario)

- [x] 2.1/2.2 H9: `deliver_dropped` comprueba el cliente ANTES de `take_ready()`. Causa raiz: el orden antiguo (`take_ready()` y luego `let Some(client) = client else { return }`) sacaba los archivos del canal y los tiraba en silencio si el almacen aun no existia; con los argumentos de arranque eso es el caso normal en los primeros fotogramas.
- [x] 2.3 `client/src/launch_args.rs` (nativo, `cfg(not(wasm32))`): `LaunchFiles`, `files_from_args` (usa `args_os`; ignora argv[0], `-*`/`--appimage-*`/`--`; `file://` con percent-decoding, `localhost` y `/C:/` de Windows; extension sin distinguir mayusculas; solo existentes).
- [x] 2.4 `LaunchTarget`, `classify` (`<raiz>/<uuid-v4>/project.origami`, hija directa, `ProjectId::parse`).
- [x] 2.5 `decide_abrir_tras_importar(files, created)`: UN archivo y UN proyecto.
- [x] 2.6 `LaunchPlan`/`plan_launch` (puro), `resolve_targets` (canonicaliza, adaptador), `LaunchArgsRes`, `dispatch_launch_args` (una vez, espera `StoreClientRes` y `FolderSettingsRes`), `open_after_import`, `LaunchArgsPlugin`; `main.rs` lee `args_os` y registra el plugin (argumentos ignorados a `warn!`). `ProjectsScreenRes`: `expect_open_after_import`, `open_after_import_if_ready`, aviso «Se importo una copia de ...» y apertura tras importar.
- [ ] 2.7 [M] PENDIENTE (usuario). Probar con `cargo run -p client -- <archivo>` (carpeta de proyectos configurada = R): (a) `R/<uuid>/project.origami` se abre como proyecto; (b) un `.origami` fuera de R se importa, se abre y sale el aviso «copia»; (c) un `.cp` (y `.fold/.svg/.pdf`) igual que arrastrarlo; (d) con el mismo proyecto abierto en otra instancia, abre en solo lectura con aviso; (e) dos archivos: lista con ambos destacados y ninguno abierto; (f) ruta con espacios y `file:///...%20...`.
- [x] 2.8 puertas de cierre (abajo).

### TDD Cycle Evidence (lote 2)

| Tarea | Test | RED | GREEN | REFACTOR |
|-------|------|-----|-------|----------|
| 2.1/2.2 | file_drop::deliver_dropped_sin_cliente_conserva_los_archivos | fallo real: «se perdio al entregar sin cliente» (left vacio) | pasa | comentario H9 |
| 2.3 | 9 tests de `files_from_args`/`path_from_file_url` (mixtos, solo argv0, banderas, mayusculas, espacios, file://, malformada, letra de unidad, no UTF-8) | `todo!()` en la funcion: fallan | pasan | fmt |
| 2.4 | 3 de `classify` + 2 de `resolve_targets` | `todo!()`: fallan | pasan | - |
| 2.5 | decide_abrir_solo_con_un_archivo_y_un_proyecto | `todo!()` | pasa | movida a `projects_ui` (portable) y reexportada |
| 2.6 | 4 de `plan_launch`, 2 de `dispatch_launch_args` (espera al almacen y una sola vez; abre el proyecto de la raiz), 4 en `tests_import_hilo` (listo para abrir, varios no abren, soltar no abre, fallo no abre) | `plan_launch`/`resolve_targets` en `todo!()`; los de `ProjectsScreenRes` se escribieron junto a la implementacion (honestidad: sin RED propio) | pasan | - |

Nota TDD: los cuerpos de `files_from_args`, `classify`, `plan_launch` y `resolve_targets` se escribieron antes que los tests y se reemplazaron por `todo!()` para comprobar el RED de los tests (fallan por `todo!`), luego se restauraron. Los 4 tests de `ProjectsScreenRes` y los 2 del despacho no tuvieron RED independiente.

### Desviaciones del diseno
- `decide_abrir_tras_importar` vive en `projects_ui.rs` (compila tambien a wasm) y `launch_args` la reexporta; el diseno la ponia en `launch_args`.
- `files_from_args` SI exige que el archivo exista (el diseno decia «no exige existencia»; la spec y las notas del orquestador mandan: solo existentes). `LaunchFiles.ignored` lista lo descartado.
- Extensiones fijadas en `LAUNCH_EXTENSIONS` (origami, cp, fold, svg, pdf = la spec), no las del registro de `formats` (que incluye png).
- El «abrir tras importar» usa una expectativa `expect_open_after` (numero de archivos) en vez de pasar el marcador por el canal de `DropRes`: lo consume el siguiente `import_files` de ese tamano. Riesgo teorico: un arrastre del mismo tamano en la ventana de milisegundos del arranque.
- Varios archivos con `.origami` de la raiz: no se abre ninguno; el proyecto se avisa con enlace «abrir» en la lista.
- Bloqueado: no se reinventa nada; `open_project` ya cae en `Locked` -> solo lectura con aviso (ADR-0013).

### Puertas de cierre del lote 2
- `cargo fmt --all -- --check` OK.
- `cargo clippy --workspace -- -D warnings` OK.
- `cargo check --target wasm32-unknown-unknown -p client` OK.
- `cargo test -p client --lib`: 1175 passed, 0 failed, 7 ignored (antes 1149: +26).
