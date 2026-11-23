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
