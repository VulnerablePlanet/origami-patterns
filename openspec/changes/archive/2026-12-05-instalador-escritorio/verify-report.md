# Informe de verificacion: instalador-escritorio

**Cambio**: instalador-escritorio (proyecto origami-patterns)
**Rama / HEAD**: `feat/instalador-escritorio` @ 71f43e8 (base `staging` = b5da74d, 22 commits)
**Modo**: STRICT TDD (runner `cargo test -p client --lib` y `cargo test -p project-store`)
**Artefactos**: openspec (7 specs, design, tasks, apply-progress)
**Veredicto global**: **LISTO CON AVISOS** (listo para MR a `staging`; 0 criticos)

---

## 1. Ejecucion real (CARGO_TARGET_DIR=/f/cargo-target/instalador, nunca release)

| Comando | Resultado |
|---------|-----------|
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy -p client --all-targets -- -D warnings` | exit 0, 0 avisos |
| `cargo clippy --workspace --exclude client --all-targets -- -D warnings` | exit 0, 0 avisos |
| `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client --all-targets -- -D warnings` | exit 0, 0 avisos (rama release de `main.rs`) |
| `cargo check --target wasm32-unknown-unknown -p client` | exit 0 |
| `cargo test -p client --lib` | **1314 passed, 0 failed, 7 ignored** (61,45 s). `packaging_guards`: 49/49 |
| `cargo test -p project-store` | **216 + 37 + 41 + 1 + 2 passed, 0 failed** (2 ignored: doc/bench) |
| `rustc --edition 2021 --test client/src/update_check/version.rs` (job `release:check-tag`) | compila suelto; 13/13 sin `CI_COMMIT_TAG`; con `CI_COMMIT_TAG=v0.2.0` y version 0.1.0 FALLA `la_etiqueta_de_ci_coincide` (el caso «etiqueta distinta» de la spec) |
| `glab ci lint` | «CI/CD YAML is valid!» |
| Pipeline 3109322002 sobre f0bd51b (consultado por API) | `success`, 9/9 jobs (persistence:test, db:migrate, figure-worker:wasm-build, client:wasm-build, client:test, lint:clippy-client, lint:clippy, lint:fmt, engine:test) |
| Tests del engine en debug | NO ejecutados (instruccion; cubiertos por el pipeline anterior) |
| `git diff --stat f0bd51b..HEAD` | 12 archivos, 592+/44-: docs (ADR-0014, READMEs, openspec), `client/Cargo.toml` (long-description y comentarios), aviso sin caducidad (`toasts.rs`, `driver.rs`, `paint.rs` y sus tests) y 2 guardas. Nada en el engine ni en `.gitlab-ci.yml`: el 9/9 sigue siendo valido para el CI del engine |

Nota: el cliente compilo en Linux en el CI (`client:test`, `lint:clippy-client` verdes sobre f0bd51b), lo que cubre el adaptador `cfg(target_os = "linux")` de `linux_integration.rs` que apply-progress 3.7 daba por «sin compilar». Lo posterior a f0bd51b (aviso sin caducidad) no toca codigo Linux.

---

## 2. Completitud (tasks.md)

Tareas con `[x]`: todas las de lotes 0-8 salvo las listadas abajo. Contraste `[x]` frente a codigo: verificado para cada lote (archivos, funciones y tests existen y pasan; ver matriz). Ninguna `[x]` sin respaldo. Las pendientes estan correctamente sin marcar:

| Tarea | Tipo | Estado |
|-------|------|--------|
| 0.2 | [USUARIO] leer informe gitleaks, rotar secretos, visibilidad del repo | Pendiente |
| 1.9 | [M] `trunk build` conserva `client-<hash>.js` (los 9 jobs [CI] ya verificados) | Parcial, bien marcada |
| 2.7 | [M] `cargo run -p client -- <archivo>` (6 casos a-f) | Pendiente |
| 6.5 | [CI] ensayo `RELEASE_DRY_RUN=1` | Pendiente (requiere 6.6) |
| 6.6 | [USUARIO] registrar runner Windows (7 pasos) | Pendiente |
| 6.7 | [USUARIO] `RELEASE_TOKEN` solo si `glab` rechaza `CI_JOB_TOKEN` | Pendiente (condicional) |
| 7.7 | [M] sin red / casilla apagada / repo publico con aviso | Pendiente |
| 9.1-9.4 | [USUARIO] verificacion final Windows y Ubuntu 22.04 limpio, `trunk build` | Pendiente |

Tareas hechas por mocion propia y verificables: 5.7 (Docker ubuntu:22.04, `.deb` y AppImage inspeccionados; consta en apply-progress), 1.9 [CI] (verificado arriba por API).

---

## 3. Evidencia TDD (strict-tdd-verify)

Las tablas «TDD Cycle Evidence» existen para los lotes 0-7 y 9, con RED por test. Clasificacion:

| Lote | Tipo de RED | Valoracion |
|------|-------------|------------|
| 0, 5 (guardas) | RED real sobre el repo (panic/assert con mensaje citado) | OK |
| 1 (logging) | Cuerpos escritos antes y sustituidos por `todo!()` para comprobar el RED (reconocido en la nota del lote) | RED SIMULADO, reconocido. Los tests si fallaron por `todo!`, pero el orden fue implementar-luego-simular |
| 2 (launch_args, `classify`, `plan_launch`, `resolve_targets`) | Idem `todo!()` tras escribir el cuerpo (reconocido) | RED SIMULADO, reconocido |
| 2.6 (4 tests de `ProjectsScreenRes`, 2 de `dispatch_launch_args`) | Sin RED propio, escritos junto a la implementacion (reconocido) | **Sin RED**. Mitigado: la correccion c5a2b11 aporto RED real de comportamiento para el defecto que ocultaban (lote de arranque + arrastre) |
| 3, 4, 7, 6.1 | RED de compilacion (API inexistente: E0425/E0433) | Aceptable pero debil: no prueba que el assert falle, solo que el simbolo no existe. Reconocido. Los tests de `quote_exec_arg` llevan un decodificador-oraculo de la spec, lo que descarta verde trivial |
| 5.3 `la_plantilla_pristina_es_la_base_documentada_de_0_11_8`, 5.5 (4 invariantes), 7.5 `el_aviso_de_actualizacion_no_compila_en_la_web` | Nacen verdes, con justificacion (guardas de estado) | Justificado |
| 9A: `cerrar_el_aviso_sin_no_avisar_de_esta_...`, `si_apagar_la_casilla_no_se_puede_guardar_...`, `retirar_los_avisos_de_version_no_toca_los_demas` | Nacen verdes (guardas de regresion; el tercero «escrito tras el RED de comportamiento») | Justificado |
| 1.8 `index_html_no_declara_nombre_de_binario_para_trunk` | Verde sobre el HTML real; su RED es el test sintetico | Justificado |
| Rama release de `request_inference` (`None` => return) y rama release de `main.rs` | No ejercitables en debug; solo cubiertos por clippy con `debug_assertions` apagadas y por [M] | Hueco reconocido |

Mutacion: apply-progress cita una mutacion real (quitar `if !panel.check_updates()` rompe `si_el_usuario_apaga_los_avisos_mientras_se_consulta...`). No se re-ejecuto.

---

## 4. Matriz de cumplimiento (requisito -> codigo -> test -> estado)

Estado: CUMPLE = hay test que pasa (o guarda/CI verde) que prueba el comportamiento; MANUAL = depende de un [M]/[CI]/[USUARIO] pendiente.

### desktop-packaging
| Requisito / escenario | Codigo | Test / evidencia | Estado |
|---|---|---|---|
| Instalacion sin admin / nivel usuario | `client/Cargo.toml` `installer-mode = "currentUser"`; `packaging/nsis/installer.nsi:395` (`$LOCALAPPDATA\Programs`), `:81` `RequestExecutionLevel user` | `packaging_guards`: `la_plantilla_instala_por_usuario_en_local_programs`, `el_instalador_es_por_usuario_con_la_plantilla_propia`; render real con makensis 3.09 (apply-progress lote 5) | CUMPLE (guarda); instalacion real sin UAC = MANUAL 9.1 |
| `.origami` tipo propio, doble clic | `client/Cargo.toml` `file-associations` solo `origami`; `installer.nsi:488` comando con exe entrecomillado | `file_associations_solo_declara_origami`, `el_comando_de_apertura_entrecomilla_el_ejecutable` | CUMPLE (guarda); doble clic real MANUAL 9.1 |
| `.cp/.fold/.svg/.pdf` solo «Abrir con» | `installer.nsi:492-509` (solo `OpenWithProgids`, nunca valor por defecto), limpieza `:619-624` | `abrir_con_cubre_exactamente_las_extensiones_de_launch_args`, `abrir_con_registra_progid_y_lo_limpia` | CUMPLE (guarda); `.svg` conserva predeterminado MANUAL 9.1 |
| Desinstalar sin tocar datos | `installer.nsi` sin `RMDir /r` ni `appdata_paths`; `client/Cargo.toml` sin `appdata-paths`; `RMDir` solo de recursos de INSTDIR (`:639-646`) | `desinstalar_nunca_borra_datos_del_usuario`, `la_metadata_no_declara_appdata_paths` | CUMPLE (guarda); desinstalacion real MANUAL 9.2 |
| Licencias en el paquete | `client/Cargo.toml` `resources` (`LICENSE`, `THIRD_PARTY_NOTICES.md`, `THIRD_PARTY_LICENSES.html`); `release:licenses` | `license_es_el_texto_completo_de_apache_2`, `about_toml_acepta_...`; `.deb` real inspeccionado en 5.7 (con relleno) | PARCIAL: el archivo se llama `THIRD_PARTY_LICENSES.html` (la spec dice `THIRD_PARTY_LICENSES`); cargo-about nunca ejecutado => MANUAL 6.5 |
| Version unica y nombre del binario | `Cargo.toml` raiz `[workspace.package]`, 10 manifiestos `.workspace = true`, `[[bin]] origami-patterns` | `los_10_manifiestos_heredan_version_y_licencia`, `index_html_no_declara_nombre_de_binario_para_trunk`; 9/9 CI | CUMPLE; `trunk build` MANUAL 1.9/9.4 |

### desktop-launch
| Requisito / escenario | Codigo | Test | Estado |
|---|---|---|---|
| `files_from_args`: mixtos, sin argumentos | `launch_args.rs:79` | 9 tests (mixtos, solo argv0, banderas, `file://`, espacios, no UTF-8...) | CUMPLE |
| Proyecto en la raiz, `..`, nieta | `launch_args.rs:118` `classify`, `:165` `resolve_targets` (canonicaliza) | 3 de `classify` + 2 de `resolve_targets` | CUMPLE |
| Archivo fuera: `.origami` externo, `.cp` | `dispatch_launch_args` `:194`, `projects_ui.rs` `import_batch`/`open_after_import_if_ready` | `tests_import_hilo` (4) + `un_arrastre_junto_al_arranque_no_deja_colgada_la_apertura_del_siguiente` | CUMPLE (puro); flujo completo MANUAL 2.7 |
| Varios archivos: no abrir | `plan_launch` `:149`, `decide_abrir_tras_importar` | `decide_abrir_solo_con_un_archivo_y_un_proyecto`, 4 de `plan_launch` | CUMPLE |
| Proyecto bloqueado => solo lectura | `open_project` -> `Locked` (ADR-0013, codigo previo) | Sin test propio del cambio | MANUAL 2.7(d) |
| Orden de arranque H9 | `file_drop.rs` `deliver_dropped`: cliente antes de `take_ready()` | `deliver_dropped_sin_cliente_conserva_los_archivos` | CUMPLE |

### desktop-logging
| Requisito / escenario | Codigo | Test | Estado |
|---|---|---|---|
| Sin consola en release | `main.rs:4` `windows_subsystem` bajo `not(debug_assertions)` | Solo clippy con `debug_assertions` apagadas; sin guarda de texto | MANUAL 9.1 (ver AVISO A3) |
| Ruta del registro | `logging.rs:48` `log_dir`, `:54` `log_file_name` | `log_dir_por_plataforma`, `nombre_lleva_marca_y_pid` | CUMPLE con matiz (AVISO A2: spec dice `data_local_dir`, codigo usa `state_dir` en Linux, design D3 lo permite) |
| Rotacion; carpeta inexistente | `files_to_prune` `:59`, `init_log_file_at` `:125` | `poda_ignora_ajenos_...`, `exceso_de_archivos_deja_n`, `init_log_file_crea_carpeta_y_poda`, `dos_arranques_en_el_mismo_milisegundo_...` | CUMPLE |
| Hook de panico | `install_panic_hook` `:178` | `panic_report_incluye_mensaje_y_ubicacion` (el hook como tal no se prueba) | PARCIAL (puro OK; hook MANUAL 9.1) |
| Fallo del registro no fatal | `main.rs` (si `init_log_file` falla: sin hook, consola Bevy), `file_fmt_layer` devuelve `None` sin archivo | `destino_no_escribible_no_es_fatal` | CUMPLE |

### linux-desktop-integration
| Requisito / escenario | Codigo | Test | Estado |
|---|---|---|---|
| Plan: primera vez, idempotencia, AppImage movido | `linux_integration.rs:113` `plan_registration` | 5 tests de `plan_registration` | CUMPLE |
| Citado de `Exec` (espacios, `%`) | `:48` `quote_exec_arg` | 5 tests + oraculo `decode_exec` | CUMPLE |
| Solo en AppImage / fuente unica MIME | `:129` `register_appimage_from_env`, `appimage_from_env`; `MIME_XML` por `include_str!` | `sin_appimage_o_con_ruta_inutilizable...`, guardas de XML unico | CUMPLE (puro); adaptador sin test (AVISO A4); ejecucion real MANUAL 9.3 |
| No robar predeterminados | codigo sin `mimeapps`/`xdg-mime` | `nunca_se_escribe_en_mimeapps_list`, guarda `.desktop` con mismos `MIME_TYPES` | CUMPLE |

### update-notice
| Requisito / escenario | Codigo | Test | Estado |
|---|---|---|---|
| Comparacion (nueva, igual/anterior, invalida, prerrelease, `v`) | `update_check/version.rs` `Version`, `is_newer` | 5 tests de 7.1 (13/13 suelto con rustc) | CUMPLE |
| Silencio sin red / malformada | `driver.rs:140-148` (todo `Err` => `Stage::Done` + `debug!`), `feed.rs` | 5 fallos de red/JSON/enlace = silencio; 6 de `feed` | CUMPLE; «sin red» real MANUAL 7.7 |
| Ajuste desactivable, config antigua | `project-store/src/settings.rs:29` `serde(default = "yes")` | `config_antiguo_sin_check_updates_vale_activo` y 3 mas; `ajuste apagado = 0 peticiones` | CUMPLE |
| Aviso con enlace, sin accion automatica | `toasts.rs`, `paint.rs`, `open_release_url` (solo `https://`) | `el_aviso_de_version_nueva_ensena_la_version_y_sus_dos_botones`, 5 de `tests_actualizacion` | CUMPLE; con repo publico MANUAL 7.7 |
| No caduca, espera a la lista, cerrar no descarta, apagar casilla | `toasts.rs` `NO_EXPIRY`, `remove_updates`; `driver.rs` `apply_requests` | 4 tests del lote 9A + 2 guardas de regresion | CUMPLE |
| Solo escritorio | `lib.rs` `cfg(not(wasm32))`, `main.rs` | `el_aviso_de_actualizacion_no_compila_en_la_web`; wasm check exit 0 | CUMPLE |

### release-pipeline
| Requisito / escenario | Codigo | Test | Estado |
|---|---|---|---|
| `tag_matches` coincide / no coincide / ajena | `version.rs` + `release:check-tag` | 4 de `tag_matches`, verificacion con `CI_COMMIT_TAG=v0.2.0` | CUMPLE (puro); fallo antes de empaquetar visto solo en etiqueta real => MANUAL |
| Rama: 9 jobs, sin `package:*`/`release:*` | `.gitlab-ci.yml` `.no_en_etiqueta`, workflow | 17+ guardas; pipeline 3109322002 9/9 | CUMPLE |
| Etiqueta: package + publish | `.release`, `.release_solo_etiqueta` | guardas; simulacion de matriz en apply-progress | CUMPLE (config); ejecucion MANUAL 6.5/6.6 |
| Paquetes por plataforma | `package:windows` (tags `windows`), `package:linux` (ubuntu:22.04) | guardas (`tags: [windows]`, packager 0.11.8, toolchain); `.deb`/AppImage con relleno en Docker | CUMPLE (config); artefactos reales MANUAL [CI] 6.5 |
| Licencias vigiladas | `release:licenses` + `about.toml`; `/packaging/generated/` en `.gitignore` | `third_party_licenses_no_se_versiona`, `about_toml_acepta_...` | PARCIAL: cargo-about nunca ejecutado => [CI] |
| Release con sumas | `release:publish`, `upload.{sh,ps1}` | scripts probados en carpeta temporal con paquetes falsos | MANUAL ([CI]; P7 `CI_JOB_TOKEN` sin verificar) |
| Runner protegido | `package:windows` `tags: [windows]` | guarda; registro del runner es 6.6 | MANUAL 6.6 |

### inference-availability
| Requisito / escenario | Codigo | Test | Estado |
|---|---|---|---|
| Resolucion (variable, debug, release, vacia) | `app.rs:77-110` `inference_endpoint`, `build_inference_endpoint` | 5 de `tests_inference_endpoint` | CUMPLE |
| Interfaz oculta y sin peticion | `ui_panel.rs` `ai_available`, `actions_in_with`, `palette_matches_with`, `help_lines_with`; `app.rs:1115` `request_inference` sale con `None` | `sin_ia_el_catalogo_no_ofrece_generar`, `sin_ia_la_ayuda_no_menciona_la_tecla_g` | CUMPLE (puro); la rama `None` de `request_inference` y el release real solo por clippy/[M] |
| La web no cambia / `/infer` sin variable / variable vacia | `WEB_INFERENCE_ENDPOINT`, parametro `wasm` | `la_web_sin_variable_usa_infer_mismo_origen`, `variable_vacia_...` | CUMPLE (cambio de comportamiento documentado, decision del usuario) |

**Resumen**: de ~55 escenarios, ~38 CUMPLE con test verde, ~12 CUMPLE en la parte pura con la parte real MANUAL, 4 PARCIAL (licencias, hook de panico, cargo-about, consola), 0 NO CUMPLE.

---

## 5. Coherencia spec <-> design <-> codigo

Desviaciones documentadas en apply-progress y razonadas (no son fallos): `decide_abrir_tras_importar` en `projects_ui.rs`; `files_from_args` exige existencia; `LAUNCH_EXTENSIONS` fijadas; origen del lote viajando por el canal (supera la expectativa por tamano); firma `inference_endpoint(var, dev, wasm)`; `Version` con `pre`; `is_newer(remote, local)`; `FeedError::{UnsafeUrl, Upcoming}`; `commit_settings` ahora lee antes de escribir; `.release_solo_etiqueta`; `needs optional`; artefacto `dist-release/` completo; `Maintainer` sale de `authors`; plantilla NSIS con restauracion condicional; aviso sin caducidad (lote 9A, spec actualizada).

Divergencias NO cubiertas: ver AVISOS A2 y A5.

---

## 6. Reglas duras del proyecto

| Regla | Resultado | Evidencia |
|-------|-----------|-----------|
| Desinstalar nunca borra datos | **OK** | `installer.nsi` sin `RMDir /r` ni `appdata_paths` (grep); `RMDir` solo de `$INSTDIR`, recursos y Menu Inicio; guarda `desinstalar_nunca_borra_datos_del_usuario` pasa |
| `.cp/.fold/.svg/.pdf` solo «Abrir con» | **OK** | NSIS: solo `OpenWithProgids` + `Applications\...`, `file-associations` solo `origami`; Linux: sin `mimeapps`/`xdg-mime` en codigo de produccion (grep) y test `nunca_se_escribe_en_mimeapps_list` |
| La web no compila modulos nativos | **OK** | `lib.rs`: `launch_args`, `logging`, `linux_integration`, `update_check` bajo `cfg(not(wasm32))`; `tracing-subscriber` en `[target.'cfg(not(wasm32))']`; wasm check exit 0 |
| Un fallo de registro / XDG / aviso nunca impide arrancar | **OK** | `main.rs`: `init_log_file().is_ok()` y `LogPlugin` con `None` sin archivo; `register_appimage_from_env` devuelve `Result` y `main` hace `warn!`; aviso: todo `Err` => `Stage::Done` + `debug!`. Sin `unwrap` en esos caminos (solo `rx.lock().expect` en `driver.rs`, ver S3) |
| `version.rs` std puro | **OK** | sin `use` ni `crate::` (grep); compila suelto con `rustc --test` |
| Commits sin atribucion de IA | **OK** | `git log b5da74d..HEAD --format=%B` sin `Co-Authored-By`, `claude`, `anthropic`, `generated with`; 22 commits, autor unico |

---

## 7. Hallazgos

### CRITICO
Ninguno.

### AVISO
- **A1. Verificaciones de extremo a extremo sin hacer (riesgo de integracion, no de codigo).** `package:windows`, `package:linux`, `release:publish`, cargo-about, el runner Windows y la creacion de la Release con `CI_JOB_TOKEN` (P7) nunca se han ejecutado. `.gitlab-ci.yml:385-412` (`package:windows`) depende de `cargo install cargo-packager` bajo `CARGO_HOME=$CI_PROJECT_DIR/.cargo` en un runner shell Windows; apply-progress lo marca «no verificado». Escenario de fallo: el ensayo `RELEASE_DRY_RUN=1` (6.5) es la unica prueba real; hasta entonces el MR no la ejercita. Mitigacion existente: ensayo que solo empaqueta y `release:publish` nunca corre en el.
- **A2. Spec y codigo difieren en la ruta del registro en Linux.** Spec `desktop-logging` «ruta del registro»: `<data_local_dir>/Origami Patterns/logs/<marca>.log`. Codigo `logging.rs:48-51`: usa `state_dir()` primero (Linux) y el test `log_dir_por_plataforma` lo exige. Esta documentado en design D3 pero la spec no se actualizo (la regla del proyecto: spec que dice algo distinto del codigo es fallo). Arreglo: editar la spec para recoger `state_dir` en Linux.
- **A3. Sin guarda sobre `windows_subsystem`.** `main.rs:4` es la unica garantia de «sin consola en release» y ningun test la protege (la guarda del lote 1 solo vigila `index.html`). Escenario: alguien borra el atributo en un refactor y nada falla hasta la verificacion manual 9.1. Sugerencia: guarda de texto en `packaging_guards.rs`.
- **A4. El adaptador XDG no tiene test de E/S.** `linux_integration.rs:129-171` (`register_appimage_from_env`, `write_atomic`, `refresh_database`) se compila en el CI de Linux pero no se ejecuta en ningun test: lee `dirs::data_dir()` y `APPIMAGE` del entorno reales. Un test con `XDG_DATA_HOME` temporal y `APPIMAGE` falso cubriria idempotencia real, escritura atomica y ausencia de `update-*-database`. Hoy solo lo cubre MANUAL 9.3.
- **A5. Nombre del archivo de licencias.** Spec `desktop-packaging` exige `THIRD_PARTY_LICENSES`; el empaquetado entrega `THIRD_PARTY_LICENSES.html` (+ `THIRD_PARTY_NOTICES.md`). Razonable, pero la spec no lo dice. Ademas el `.deb` situa los recursos en `usr/lib/origami-patterns/` y apply-progress (5.7) anota que `deb.files` no declara `THIRD_PARTY_LICENSES` en `usr/share/doc`: un verificador estricto de la spec «contiene ambos archivos» lo encontrara, pero no en la ruta de documentacion de Debian.
- **A6. RED simulado o ausente en parte de lotes 1-2 (TDD).** Reconocido por apply-progress: lote 1 (5 funciones con cuerpo previo sustituido por `todo!()`), lote 2 (`files_from_args`, `classify`, `plan_launch`, `resolve_targets`) y 6 tests del lote 2.6 sin RED propio. RED de compilacion en lotes 3, 4, 6.1 y 7 (debil: prueba la existencia del simbolo, no el fallo del assert). No bloquea; la calidad de los tests se sostiene por el oraculo `decode_exec`, la mutacion citada y el bug real hallado en 7.5.
- **A7. Cosmetico conocido del `.deb`.** Modo 0755 en `copyright` y en el XML MIME (Debian policy pide 0644; `lintian` avisaria, `dpkg` instala igual). Reconocido en 5.7, sin arreglar.

### SUGERENCIA
- **S1.** El `.desktop` registrado por el AppImage (`desktop_entry`, `linux_integration.rs:93`) no lleva `Icon=`; la plantilla del `.deb` si. En el menu del escritorio el AppImage saldra sin icono. (No lo exige ninguna spec.)
- **S2.** `refresh_database` (`linux_integration.rs:164`) ejecuta `update-mime-database` y `update-desktop-database` de forma sincrona en el hilo principal, solo cuando el plan no esta vacio (primera ejecucion o AppImage movido). Aceptable; podria hacerse en un hilo si se mide latencia.
- **S3.** `driver.rs:136` usa `rx.lock().expect(...)`: solo falla con un mutex envenenado (otro hilo entro en panico con el candado), que aqui nunca se mantiene a traves de un panico. Teorico; `unwrap_or_else(|e| e.into_inner())` seria coherente con `logging.rs`.
- **S4.** `open_release_url` (`driver.rs:78`) valida solo el esquema `https://`; no restringe el host a `gitlab.com`. El enlace llega por TLS desde la API de GitLab, asi que el riesgo es bajo; un `starts_with("https://gitlab.com/")` lo cerraria.
- **S5.** `install_panic_hook` (`logging.rs:178`) escribe a traves del mismo `Mutex<File>` que el registro: si un panico ocurriera dentro de `LogWriter::write` en el mismo hilo se bloquearia en `lock()`. Muy improbable (la capa de formato no entra en panico) y marcado como ESPECULATIVO.
- **S6.** Aviso de version: en una primera ejecucion sin `config.json` el aviso esta activo y hace una peticion a gitlab.com (spec «config antigua» y apply-progress lo recogen; el README lo documenta). Considerar mostrarlo en el primer arranque si la politica de privacidad lo pide.

---

## 8. Pendientes

**Manuales / [USUARIO]**: 0.2, 1.9 (`trunk build`), 2.7 (a-f), 6.6, 6.7 (condicional), 7.7 (4 casos), 9.1, 9.2, 9.3, 9.4.
**[CI]**: 6.5 (ensayo `RELEASE_DRY_RUN=1` en rama protegida; descargar `.exe/.deb/.AppImage`, `dpkg-deb -c`, comprobar `LICENSE` y `THIRD_PARTY_LICENSES.html` dentro), primer `release:publish` real (P7), cargo-about con la lista de licencias.
**Antes del MR (opcional, corto)**: actualizar la spec `desktop-logging` (A2) y, si se quiere, guardas A3/A4.

---

## 9. Veredicto

**LISTO CON AVISOS.** 1314 + 216 tests en verde, fmt/clippy (3 variantes) y wasm limpios, YAML valido, pipeline previo 9/9, todas las reglas duras OK y ningun hallazgo critico. Los avisos son documentales (A2, A5), de cobertura (A3, A4), de TDD ya reconocido (A6) y de verificacion pendiente del CI/usuario (A1). Apto para MR a `staging`; el ensayo 6.5 es la prueba real que falta antes de la primera etiqueta.

skill_resolution: none-applicable


---

## 10. Verificación manual con los paquetes oficiales de v0.1.0 (2026-12-05)

El usuario ejecutó las tareas [USUARIO] con los paquetes OFICIALES de la Release `v0.1.0` (bajados con `gh release download`; los tres verifican contra `SHA256SUMS`). Esta sección cierra los pendientes manuales de la sección 8.

| Tarea | Resultado | Resumen |
|-------|-----------|---------|
| 9.1 | PARCIAL (`[x]`) | Instalador sin UAC en `%LOCALAPPDATA%\Programs\Origami Patterns`; `.origami` predeterminado, `.cp/.fold/.svg/.pdf` solo en `OpenWithProgids`; sin consola; registro con INFO. El pánico en el registro no se pudo provocar: trasladado. |
| 9.2 | OK (`[x]`) | Desinstalar quita INSTDIR, `Uninstall`, ProgIDs y `OpenWithProgids`; ningún dato de usuario borrado. Dos hallazgos menores trasladados. |
| 9.3 | OK (`[x]`) | `.deb` con todas las dependencias resueltas y ventana vista por WSLg; AppImage con solo `fuse3`, registro XDG idempotente, reescritura del `.desktop` al mover, arranque sin red. Límite: doble clic y «Abrir con» de GNOME no probables en WSLg. |
| 2.7 | OK con un bug (`[x]`) | a, c, d, e, f correctos; (b) el aviso de importación NO se ve (trasladado). Hecho con el `.exe` instalado, no con `cargo run`. |
| 7.7 | OK (`[x]`) | Puntos 1 y 2: 1 conexión con avisos activos; 0 con `ORIGAMI_NO_UPDATE_CHECK=1`, con la casilla desmarcada y sin red. Punto 3 en la C.4 de `actualizacion-automatica`. |
| 1.9 | TRASLADADA (`[-]`) | El CI no ejecuta `trunk build`; se añade en la v0.1.1. |
| 9.4 | TRASLADADA (`[-]`) | Va con 1.9. |
| 0.2 | TRASLADADA (`[-]`) | Visibilidad `PUBLIC` hecha (2026-12-05); sin evidencia de revisión/rotación de secretos (gitleaks: 0 hallazgos). |

### Hallazgos (todos trasladados a `correcciones-v0-1-1`)

1. La app instalada ejecuta la migración heredada de `origami-autosave.origami` desde el directorio actual (lanzada desde un shell en el repo, importó ese archivo como proyecto y escribió `proyectos/migrated.json`).
2. Aviso de importación perdido al abrir un `.origami` de fuera de R: `report_to_editor` descarta el resumen si la pantalla no es Editor y los toasts de la lista no se pintan en el editor.
3. Avisos de la lista de proyectos: no ajustan línea y exponen jerga interna (p. ej. nota de rejilla de `crane.fold`).
4. Abrir y cerrar un proyecto sin cambios sube `revision` y `modified_at` en `meta.json`.
5. Desinstalador: `(default)` de `.origami` huérfano; `uninstall.exe /P` no es pasivo.
6. `trunk build` ausente del CI.
7. Prueba real del pánico en el registro pendiente.
8. Revisión/rotación de secretos pendiente ([USUARIO]).

Nota de método: con la app abierta, el tamaño que lista el Explorador sale 0; leer el registro tras cerrar la app.

**Veredicto actualizado**: los pendientes manuales de la sección 8 quedan cerrados o trasladados; sin hallazgos críticos.
