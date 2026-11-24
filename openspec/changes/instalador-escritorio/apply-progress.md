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


## Correccion del lote 2 (commit c5a2b11): el origen del lote viaja con los archivos

- Causa raiz: `DropRes::take_ready` fusionaba todos los lotes listos y el «abrir tras importar» se emparejaba por TAMANO (`expect_open_after.take_if(n == files.len())`). Con el lote de arranque (1) y un arrastre (1) en el mismo drenaje llegaban 2, la expectativa quedaba colgada y el siguiente arrastre de un archivo se abria solo (contra la spec).
- Arreglo: el canal transporta `ReadBatch { origin: BatchOrigin::{Drop, Launch{open_after}}, files }`; `start_reading` (Drop) y `start_reading_launch(paths, open_after)`; `take_ready` devuelve los lotes SIN fusionar; `deliver_dropped` llama a `ProjectsScreenRes::import_batch(files, open_after, client)` una vez por lote (`import_files` = `import_batch(.., false, ..)`). Eliminados `expect_open_after` y `expect_open_after_import`. H9 intacta. Esto SUPERA la desviacion del lote 2 sobre el marcador por expectativa.
- Evidencia RED real (ejecutada ANTES de tocar la implementacion):
  - `projects_ui::tests_import_hilo::un_arrastre_junto_al_arranque_no_deja_colgada_la_apertura_del_siguiente` (comportamiento, via `dispatch_launch_args` + `deliver_dropped`, dos lotes en el mismo drenaje): fallo `panicked ... el lote de ARRANQUE de un archivo se abre` (open_after_import == None con la API antigua). Un primer intento fallo por la razon equivocada (`cards` sin `listed`) y se corrigio el test antes de dar el RED por valido.
  - `file_drop::tests::take_ready_no_fusiona_lotes_y_conserva_origen_y_orden` y `los_hilos_de_lectura_etiquetan_el_origen`: RED de compilacion (E0433 `BatchOrigin`, E0422 `ReadBatch`, E0599 `start_reading_launch`; `take_ready` devolvia `Vec<IncomingFile>` sin `origin`).
- GREEN: los 3 pasan; tests antiguos adaptados (`deliver_dropped_sin_cliente...`, `los_bytes_leidos...`, `el_despacho_espera...`, 3 de `tests_import_hilo` ahora con `import_batch(.., true, ..)`).
- Puertas: fmt, clippy -D warnings, wasm check OK; `cargo test -p client --lib` 1178 passed (+3 sobre 1175).

## Lote 3: integracion XDG de Linux (completo; verificaciones [M]/[CI] pendientes)

- [x] 3.1 `packaging/linux/origami-patterns.xml` (`application/x-origami` `*.origami`, `application/x-origami-cp` `*.cp`, `application/x-fold` `*.fold`; PDF y SVG usan los del sistema).
- [x] 3.2 `quote_exec_arg`. Regla verificada en la spec (freedesktop, secciones 7 y 4): argumento con caracteres reservados (espacio, tab, salto, `"`, `'`, `\`, `>`, `<`, `~`, `|`, `&`, `;`, `$`, `*`, `?`, `#`, `(`, `)`, `` ` ``) entre comillas dobles; dentro, `"`, `` ` ``, `$`, `\` con una barra delante; ADEMAS el escape de cadenas se aplica antes, asi que cada barra se duplica: `$` se escribe con DOS barras delante (`\\$`), `"` y `` ` `` igual, y una `\` literal -> CUATRO barras (`\\\\`). `%` -> `%%`. Los argumentos sin reservados no se citan.
- [x] 3.3 `desktop_entry`, `FileWrite`, `plan_registration`, `appimage_from_env`. Ruta no UTF-8 o con caracteres de control -> plan vacio.
- [x] 3.4 `packaging/linux/origami-patterns.desktop` (plantilla del `.deb`, `{{name}}`/`{{exec}}`/`{{icon}}`; MimeType fijo con los 5 tipos). [SPIKE] las claves de la plantilla de cargo-packager NO se ejercitaron: las confirma 5.7.
- [x] 3.5 Guardas: un unico XML MIME en el repo y es el que incluye el cliente; plantilla `.desktop` y `desktop_entry` listan los mismos `MIME_TYPES`; el codigo de produccion no contiene `mimeapps`/`xdg-mime`.
- [x] 3.6 Adaptador `register_appimage_from_env` (`cfg(target_os = "linux")`): escritura atomica (tmp + rename), `update-mime-database`/`update-desktop-database` ignorando fallos; `main.rs` lo llama tras crear la app, solo en Linux, con `warn!` si falla.
- [x] 3.7 Cierre.

### TDD Cycle Evidence (lote 3)

| Tarea | Tests | RED | GREEN |
|-------|-------|-----|-------|
| 3.2 | 5 (`una_ruta_sin_caracteres_reservados_no_se_cita`, `una_ruta_con_espacios_es_un_unico_argumento`, `comilla_acento_grave_dolar_y_barra_se_escapan_dos_veces`, `el_porcentaje_sale_como_doble_porcentaje`, `el_citado_se_deshace_en_un_unico_argumento_para_rutas_dificiles` con un decodificador de la spec como oraculo) | no compila: E0425 `quote_exec_arg` (y `MIME_*`, `FileWrite`) sin definir; tests escritos y ejecutados ANTES de la implementacion | 14/14 |
| 3.3 | 5 (`primera_ejecucion...`, `con_todo_al_dia_el_plan_esta_vacio`, `un_appimage_movido...`, `un_xml_desactualizado...`, `sin_appimage_o_con_ruta_inutilizable...`) + `appimage_del_entorno_vacio_o_ausente_es_none` | E0425 `plan_registration`, `appimage_from_env` | pasan |
| 3.5 | 3 guardas | E0425 `MIME_XML`, `desktop_entry` | pasan |

Nota: el RED de este lote es de COMPILACION (el modulo no tenia ninguna funcion); no se uso `todo!()`. Los tests pasaron a la primera tras implementar; el oraculo de decodificacion da confianza de que no es un verde trivial.

### Puertas de cierre del lote 3
- fmt, clippy -D warnings, wasm check OK. `cargo test -p client --lib`: 1192 passed (+14 sobre 1178), 7 ignored.
- `cargo check --target x86_64-unknown-linux-gnu` NO ejecutado: el target no esta instalado y no se instala sin permiso. El adaptador Linux (`write_atomic`, `refresh_database`, `register_appimage_from_env`, la llamada de `main.rs`) queda SIN compilar localmente: verificacion pendiente del CI (job de Linux / `package:linux`).
- Pendiente [M] (usuario, 9.3): en Ubuntu 22.04, ejecutar el AppImage dos veces (segunda sin reescribir), moverlo y comprobar que el `Exec` cambia; doble clic en `.origami`.

## Lote 4: IA oculta sin endpoint (completo; verificacion [M] pendiente)

- [x] 4.1 RED `inference_endpoint` (5 tests en `app::tests_inference_endpoint`).
- [x] 4.2 GREEN: `inference_endpoint(var, dev, wasm)` PURA + `build_inference_endpoint()` (conecta con `option_env!`, `cfg!(debug_assertions)` y `cfg!(target_arch = "wasm32")`). Sustituye a la constante `&str` con caida a 127.0.0.1:8080.
- [x] 4.3 `ui_panel`: `ai_available()`, `actions_in_with`, `palette_matches_with`, `help_lines_with` (puras) y sus envoltorios; `ui.rs` pinta la ayuda con `help_lines()`. `request_inference` sale sin peticion si el endpoint es `None`. Puntos de la IA: boton (menu IA), palette Ctrl+K, linea `G` de la ayuda, tecla `G` (solo `request_inference`).
- [x] 4.4 Guarda web: `la_web_sin_variable_usa_infer_mismo_origen`.
- [x] 4.5 Cierre.

### TDD Cycle Evidence (lote 4)

| Tarea | Tests | RED | GREEN |
|-------|-------|-----|-------|
| 4.1 | `variable_definida_gana_en_cualquier_perfil`, `debug_sin_variable_conserva_el_valor_de_desarrollo`, `release_nativo_sin_variable_no_tiene_ia`, `variable_vacia_o_con_espacios_cuenta_como_no_definida`, `la_web_sin_variable_usa_infer_mismo_origen` | no compila: E0432 `inference_endpoint`, `DEV_INFERENCE_ENDPOINT`, `WEB_INFERENCE_ENDPOINT` sin definir (tests escritos y ejecutados ANTES; sin `todo!()`) | 5/5 |
| 4.3 | `sin_ia_el_catalogo_no_ofrece_generar`, `sin_ia_la_ayuda_no_menciona_la_tecla_g` | no compila: E0425 `actions_in_with`, `palette_matches_with`, `help_lines_with` en este ambito | 2/2 |

Nota: RED de COMPILACION (API inexistente), como en el lote 3. La rama release de `request_inference` (`None` -> return) no es ejercitable desde un test en debug; la cubre el clippy con `debug_assertions` apagadas (compila) y la verificacion [M].

### Desviaciones del diseno (lote 4)
- Firma: el design fija `const fn inference_endpoint(compiled, dev)`; se implementa `fn inference_endpoint(var, dev, wasm) -> Option<&str>` (NO const: `trim` para tratar vacio/espacios como no definida) y `build_inference_endpoint()` en lugar de la constante `INFERENCE_ENDPOINT`. La variable se sigue leyendo al COMPILAR (`option_env!`), como el design.
- Tercer parametro `wasm`: wasm release sin variable -> `/infer` (spec «la web no cambia», antes caia a 127.0.0.1:8080). wasm debug sin variable conserva el puerto de desarrollo (`trunk serve` igual que hoy).
- Variable vacia/solo espacios = no definida y el valor se recorta (el spec no lo fijaba).
- Solo `Generate` se oculta; candidatos (RePag/AvPag) y presets domo/puente siguen en el menu IA (no necesitan servicio).

### Puertas de cierre del lote 4
- `cargo fmt --all -- --check` OK; `cargo clippy --workspace -- -D warnings` OK; `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client -- -D warnings` OK; `cargo check --target wasm32-unknown-unknown -p client` OK.
- `cargo test -p client --lib`: 1199 passed (+7 sobre 1192), 0 failed, 7 ignored.
- Pendiente [M]: release nativo sin variable (en CI): sin boton «Generar», sin linea G, sin trafico a 127.0.0.1:8080. Se arregla ademas la regla de `Exec` del lote 3 (el texto mostraba una sola barra donde van dos).

## Lote 5: empaquetado (completo salvo 5.7 [M], pendiente)

- [x] 5.1 `packaging/icons/icon.png` PROVISIONAL (256x256 RGBA, hoja con esquina plegada) generado por `packaging/icons/make-icon.ps1` (System.Drawing, sin red, reproducible). Falta el icono definitivo (el usuario aun no lo tiene).
- [x] 5.2 `packaging/nsis/installer-0.11.8.nsi`: copia byte a byte (ASCII/UTF-8, LF) de `cargo-packager-0.11.8/src/package/nsis/installer.nsi` del registry de cargo. sha256 `3ff5fde09ae24dfc031ab91f939b290f394e2c6d3549f2c43c37414716a47b7a`.
- [x] 5.3 RED guardas de plantilla; [x] 5.4 GREEN `packaging/nsis/installer.nsi` (tabla del diseno).
- [x] 5.5 RED guardas de `client/Cargo.toml`; [x] 5.6 GREEN `[package.metadata.packager]` (+`.nsis`, `.deb`, `.deb.files`).
- [ ] 5.7 [M] `cargo packager --formats deb` en Docker ubuntu:22.04: NO LANZADO (ver mas abajo).
- [x] 5.8 Cierre de lote 5 (puertas).

### TDD Cycle Evidence (lote 5)

Procedimiento del RED de la plantilla: se copio la prístina tal cual a `installer.nsi` (plantilla propia aun sin parchear) y se ejecutaron las guardas. Sin `todo!()`.

| Tarea | Guardas | RED (mensaje real) | GREEN |
|-------|---------|--------------------|-------|
| 5.3/5.4 | `la_plantilla_declara_su_base_y_difiere_de_la_pristina` | `el encabezado fija la versión base del packager (la guarda del CI la compara)` | pasa |
| | `la_plantilla_instala_por_usuario_en_local_programs` | `INSTDIR por usuario debe ser $LOCALAPPDATA\Programs\${PRODUCTNAME}` | pasa |
| | `desinstalar_nunca_borra_datos_del_usuario` | `la plantilla contiene rmdir /r : el desinstalador no puede tocar proyectos, config.json, caché ni registros` | pasa |
| | `el_comando_de_apertura_entrecomilla_el_ejecutable` | `el comando de .origami pasa el exe SIN comillas (...exe $\"%1$\")` | pasa |
| | `abrir_con_cubre_exactamente_las_extensiones_de_launch_args` | `left: {} right: {"cp","fold","pdf","svg"}` (compara con `launch_args::LAUNCH_EXTENSIONS` menos `origami`) | pasa |
| | `abrir_con_registra_progid_y_lo_limpia` | `assertion failed: has("WriteRegStr SHCTX", ...OrigamiPatterns.Import\shell\open\command...)` | pasa |
| | `el_desinstalador_itera_las_extensiones_de_cada_asociacion` | `itera association.ext, que no existe en el modelo de datos del packager` | pasa |
| | `la_plantilla_pristina_es_la_base_documentada_de_0_11_8` | (verde desde el inicio a proposito: ancla la base; si alguien «arregla» la prístina falla) | pasa |
| 5.5/5.6 | `la_metadata_del_empaquetado_existe` | `client/Cargo.toml no declara [package.metadata.packager]` | pasa |
| | `la_metadata_no_declara_appdata_paths` | `sin metadata del packager` | pasa |
| | `file_associations_solo_declara_origami` | `falta file-associations (la de .origami)` | pasa |
| | `el_instalador_es_por_usuario_con_la_plantilla_propia` | `la clave es installer-mode (NO install-mode, que aborta el packager)` | pasa |
| | `el_identificador_es_fijo_y_no_depende_del_autor` | `assertion failed: meta.contains(identifier = "com.origamipatterns.editor")` | pasa |
| | `el_deb_declara_dependencias_plantilla_desktop_y_archivos` | `falta la dependencia "libc6 (>= 2.35)" en deb.depends` | pasa |
| | `las_rutas_de_la_metadata_apuntan_a_archivos_versionados` | `la metadata no referencia ../packaging/icons/icon.png` | pasa |
| | `el_maintainer_del_deb_sale_de_authors_del_workspace`, `el_icono_provisional_es_un_png_de_256`, `la_base_de_la_plantilla_coincide_con_la_version_del_packager_de_la_ci`, `la_guarda_de_version_lee_encabezado_y_ci` | verdes desde el inicio (invariantes del estado de partida: authors heredados, icono ya generado en 5.1, CI sin version fijada aun, helper puro) | pasan |
| Hallazgo | `ninguna_expresion_handlebars_queda_escapada_por_una_barra` (+ `la_guarda_de_expresiones_escapadas_distingue_una_y_dos_barras`) | Hallada al RENDERIZAR la plantilla con el packager (ver abajo): `\{{x}} sale LITERAL en el .nsi ...: ["   DeleteRegKey SHCTX \"Software\\Classes\\{{or association.name ext}}\"  "]` | pasa tras `\\{{...}}` |

### Verificacion adicional sin compilar en release (barata, real)
Se renderizo y COMPILO la plantilla con el propio `cargo packager` 0.11.8 usando el metadata real y un exe de relleno (`whoami.exe` copiado como `origami-patterns.exe`; `CARGO_TARGET_DIR=F:\cargo-target\fake-t`; `packaging/generated/THIRD_PARTY_LICENSES.html` de relleno, gitignored): `cargo packager --release --formats nsis -p client` -> makensis 3.09 OK, `origami-patterns_0.1.0_x64-setup.exe` de 1,46 MB (el instalador NO se ejecuto). Esto valida de paso los nombres de TODAS las claves del metadata (`deny_unknown_fields` rechazaria una mala, incluidas las de `deb`). Del `.nsi` generado: INSTDIR `$LOCALAPPDATA\Programs\${PRODUCTNAME}`, `APP_ASSOCIATE` con exe entrecomillado, `IDENTIFIER`/`COPYRIGHT`/`MANUFACTURER` esperados, sin `RmDir /r` ni `appdata`.

### Diff resumido prístina -> parcheada (52 inserciones, 35 borrados)
1. Encabezado `; BASE: cargo-packager 0.11.8 installer.nsi` + lista de cambios.
2. Pagina de confirmacion del desinstalador: eliminado el bloque `{{#if appdata_paths}}` (casilla `DeleteAppData*`, `un.ConfirmShow/Leave`).
3. `.onInit`: `$LOCALAPPDATA\Programs\${PRODUCTNAME}`.
4. `Section Install`: comando `"exe" "%1"` entrecomillado; bloque «Abrir con» (ProgId `OrigamiPatterns.Import` con DefaultIcon y `shell\open\command`; un valor en `OpenWithProgids` de `.cp/.fold/.svg/.pdf`; `Applications\origami-patterns.exe` con FriendlyAppName, comando y SupportedTypes; `UPDATEFILEASSOC`).
5. `Section Uninstall`: `association.ext` -> `association.extensions`; solo se restaura el predeterminado de `.origami` si sigue siendo nuestra clase, si no solo se borra la clase; limpieza de `_backup`; borrado de los 4 valores `OpenWithProgids`, ProgId y `Applications\origami-patterns.exe`; `UPDATEFILEASSOC`.
6. Eliminado el bloque final «Delete app data» (`RmDir /r`).

### Desviaciones del diseno (lote 5)
- `Maintainer` NO se fija en la metadata: sale de `authors` (el packager rellena `authors` con los del paquete, heredados del workspace; el spike lo vio vacio porque el cliente aun no tenia `authors`). Guarda `el_maintainer_del_deb_sale_de_authors_del_workspace`.
- `deb.files` se escribe como subtabla TOML `[package.metadata.packager.deb.files]` (una tabla inline no puede ocupar varias lineas); el mapa es el mismo.
- `copyright = "Copyright 2026 Sergio Andres Botero Castro. Licencia Apache-2.0"` (el diseno no fijaba el texto; el ejecutor propuso «Origami Patterns contributors» y el USUARIO decidio este, commit 49ffcb2).
- Anadido a la plantilla: `Applications\origami-patterns.exe\shell\open\command` y `FriendlyAppName` (el diseno solo pedia `SupportedTypes`; sin comando esa clave no abre nada), la restauracion condicional del predeterminado de `.origami` (la tabla del diseno la pedia; APP_UNASSOCIATE de 0.11.8 restaura SIEMPRE) y el borrado del valor `_backup`.
- La guarda «version base del encabezado = `--version` del CI»: `.gitlab-ci.yml` aun no instala cargo-packager (lote 6). La guarda compara encabezado con la copia `installer-<ver>.nsi` y, si el CI declara `cargo install cargo-packager --version X`, exige X = base; hoy no hay nada que comparar. LOTE 6: fijar `--version 0.11.8` en `package:windows`/`package:linux` (la guarda lo vigilara sola).

### Hallazgos no obvios
- Handlebars de cargo-packager: `\{{x}}` es una expresion ESCAPADA (sale literal). En rutas NSIS hay que escribir `\\{{x}}` (la plantilla prístina ya lo hace en `Delete "$INSTDIR\\{{this}}"`). Con `\.{{ext}}` si funciona porque el `.` separa. Lo cazo el render, no los tests de texto.
- `cargo packager` usa `cargo metadata`, asi que honra `CARGO_TARGET_DIR`; `--binaries-dir` NO prevalece sobre la ruta derivada. Permite ensayar la plantilla NSIS con un exe de relleno sin compilar el cliente en release.
- La clave de `NsisConfig` es `installer-mode` (alias `installer_mode`/`installMode`), confirmado en el struct (`deny_unknown_fields`).
- `Config.authors` y `Config.version` se rellenan desde el paquete; `identifier` sin fijar se deriva del primer autor.
- Nota de Windows: `.gitattributes` ausente y `core.autocrlf`: git avisa de LF->CRLF en las plantillas .nsi (se guardan en LF; sin efecto en el packager).

### 5.7 [M] NO lanzado (condiciones del orquestador no cumplidas)
- Pipeline 3105996302: status `pending` (creada 2026-11-23T23:51Z, sin runner), no ha terminado -> no se compite por Docker.
- Docker: `docker info` no respondio en 25 s (Docker Desktop WSL2 `docker-desktop` en `Running` segun `wsl -l -v`, pero el daemon no contesta). Disco: `wsl/disk` es un enlace a `F:\Docker\disk` (`docker_data.vhdx`, 166 GB; F: con 1,6 TB libres) -> el criterio de espacio SI se cumple; C: tiene 9 GB y no se toca.
- Comando preparado (volumenes en F:, worktree de solo lectura; tras crear `packaging/generated/THIRD_PARTY_LICENSES.html` de relleno en el worktree, esta ignorado por git). Para NO compilar el cliente, un `origami-patterns` ELF de relleno basta para verificar `deb.files`, `desktop-template`, `Depends`, `Maintainer` y copyright; el build real solo hace falta en el lote 6:
```
mkdir F:\cargo-target\docker-ubuntu\target\release F:\cargo-target\docker-ubuntu\cargo F:\cargo-target\docker-ubuntu\cache
docker run --rm -v "C:\Projects\origami-patterns-instalador:/src:ro" -v "F:\cargo-target\docker-ubuntu\target:/target" -v "F:\cargo-target\docker-ubuntu\cargo:/root/.cargo" -v "F:\cargo-target\docker-ubuntu\cache:/root/.cache" -e CARGO_TARGET_DIR=/target -w /src ubuntu:22.04 bash -c "set -e; apt-get update -qq; apt-get install -y -qq ca-certificates curl build-essential pkg-config libwayland-dev file dpkg-dev; curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal; . /root/.cargo/env; cargo install cargo-packager --locked --version 0.11.8; cp /bin/true /target/release/origami-patterns; cargo packager --release --formats deb -p client; dpkg-deb -I /target/release/*.deb; dpkg-deb -c /target/release/*.deb | grep -E 'desktop|mime|copyright|LICENSE'; dpkg-deb -x /target/release/*.deb /tmp/x; cat /tmp/x/usr/share/applications/*.desktop"
```
  (La copia del exe de relleno `/bin/true` a `/target/release` debe hacerse tras crear el directorio; con el cliente real, `cargo build --release -p client --locked` antes de `cargo packager`.) Comprobar: `Maintainer:` con el autor, `Depends:` completo, `usr/share/doc/origami-patterns/copyright`, `usr/share/mime/packages/origami-patterns.xml`, `.desktop` con las 5 MimeType y `Categories=Graphics;` (el `Exec=` lo pone el packager en lugar de `{{exec}}`).

### Puertas de cierre del lote 5
- `cargo fmt --all -- --check` OK; `cargo clippy --workspace -- -D warnings` OK; `cargo check --target wasm32-unknown-unknown -p client` OK.
- `cargo test -p client --lib`: 1220 passed (+21 sobre 1199), 0 failed, 7 ignored. (21 guardas nuevas, 28 en `packaging_guards` en total.)
- Pendientes: 5.7 [M]; el instalador NSIS no se ejecuto (9.1/9.2 del usuario); registro de «Abrir con» no verificado en Windows real.

## Lote 6: CI de release (6.1-6.4 y 6.8 hechos; 6.5, 6.6 y 6.7 son del usuario/CI)

- [x] 6.1/6.2 `client/src/update_check/{mod,version}.rs` (`cfg(not(wasm32))` en `lib.rs`): `tag_matches` (acepta SOLO `v<version>`; `TagError::{NotAReleaseTag, Mismatch}`), `workspace_version` (lee `[workspace.package]`, ignora otras secciones) y `la_etiqueta_de_ci_coincide` (no-op sin `CI_COMMIT_TAG`). std puro, sin `crate::`. VERIFICADO que el job funciona: `rustc --edition 2021 --test client/src/update_check/version.rs` compila suelto (8 tests); con `CI_COMMIT_TAG=v0.1.0` pasa y con `CI_COMMIT_TAG=v0.2.0` FALLA `la_etiqueta_de_ci_coincide` (el caso «etiqueta ≠ versión» de la spec, medido).
- [x] 6.3 17 guardas nuevas [G] en `client/src/packaging_guards.rs` (45 en total). Lector propio de bloques de primer nivel del YAML (sin dependencia nueva: el fichero es plano; la sintaxis la validan `glab ci lint` y PyYAML fuera de los tests). Los 8 jobs se calculan por NOMBRE (`CI_JOBS_DE_PRUEBA`, todo lo que no es `release:`/`package:`), no por un número.
- [x] 6.4 `.gitlab-ci.yml`: `stages [test, package, release]`; regla de etiqueta `vX.Y.Z` en `workflow`; plantillas `.no_en_etiqueta`, `.release`, `.release_solo_etiqueta`; los 8 jobs `extends .no_en_etiqueta`; `db:migrate` con `if $CI_COMMIT_TAG / when: never` antes de su `changes`; jobs `release:check-tag`, `release:licenses`, `package:windows`, `package:linux`, `release:publish`; `packaging/ci/upload.{ps1,sh}`.
- [ ] 6.5 [CI] ENSAYO: pendiente (ver pasos abajo).
- [ ] 6.6 [USUARIO] runner Windows: pendiente (7 pasos en `design.md`, sección «Registro del runner Windows»).
- [ ] 6.7 [USUARIO] `RELEASE_TOKEN` solo si `glab` rechaza `CI_JOB_TOKEN`.
- [x] 6.8 puertas de cierre (abajo).

### TDD Cycle Evidence (lote 6)

| Tarea | Test | RED (real) | GREEN | REFACTOR |
|-------|------|------------|-------|----------|
| 6.1/6.2 | tag_matches x4 (coincide, distinta, ajena, formato), workspace_version x3, la_etiqueta_de_ci_coincide | NO compila: 13 errores `E0425 cannot find function tag_matches/workspace_version` y `E0433 undeclared type TagError` (sin stubs `todo!()`) | 8/8 | `is_x_y_z` aparte |
| 6.3/6.4 | 16 guardas sobre `.gitlab-ci.yml`/scripts (workflow, `.no_en_etiqueta`, `db:migrate`, jobs de release, ensayo, `tags: [windows]`, packager 0.11.8 en los dos jobs, toolchain, glab, check-tag, licencias, scripts) | FALLAN 16 de 17 sobre el repo real: `workflow:rules` sin la etiqueta, stages `["test"]` en vez de `["test","package","release"]`, `` `.no_en_etiqueta` no declara `` etc. (panics en `ci_block`/asserts) | 17/17 | guarda `crate::` ignora comentarios |
| 6.3 (lector) | el_lector_de_bloques_separa_trabajos_y_plantillas | FALLÓ por un bug REAL del lector: cortaba la clave en el primer `:` (`job:a` → `job`); los nombres de job llevan `:` | pasa (la clave termina en `:` seguido de espacio o fin de línea) | - |

Nota: `la_base_de_la_plantilla_coincide_con_la_version_del_packager_de_la_ci` (lote 5) ya NO pasa en vacío: la guarda nueva `los_dos_jobs_de_paquete_instalan_el_packager_de_la_plantilla` exige 0.11.8 en `package:windows` y `package:linux` (y que solo esos dos lo instalen), y la antigua compara ahora esas dos líneas con la base `0.11.8` de la plantilla.

### Puertas de cierre del lote 6 (CARGO_TARGET_DIR en F:)
- `cargo fmt --all -- --check` OK; `cargo clippy --workspace -- -D warnings` OK; `cargo check --target wasm32-unknown-unknown -p client` OK.
- `cargo test -p client --lib`: 1245 passed (+25 sobre 1220: 8 de `update_check::version`, 17 guardas), 0 failed, 7 ignored.
- YAML: `glab ci lint` «CI/CD YAML is valid!»; `POST ci/lint?dry_run=true&include_jobs=true&ref=main` (solo valida, sin pipeline): `valid: true`, sin errores ni avisos, jobs = los 9 de siempre y ningún `release:*`/`package:*`; PyYAML `safe_load` OK.
- Scripts: `bash -n` OK; `upload.sh` y `upload.ps1` probados en un directorio temporal con paquetes falsos (filtran por versión del workspace, ignoran el de otra versión, escriben `.sha256` en formato sha256sum, no suben sin etiqueta).

### Matriz de jobs por tipo de pipeline (simulada con un evaluador de `rules` sobre el YAML parseado)

| Pipeline | Jobs |
|----------|------|
| MR | los 8 de prueba (+ `db:migrate` si cambia `db/`) |
| `main` | igual que MR |
| `web` / `api` | igual que MR |
| `web` + `RELEASE_DRY_RUN=1` (rama) | SOLO `release:licenses`, `package:windows`, `package:linux` (ajuste A, abajo: ningún job de prueba ni `db:migrate`); NO `release:check-tag` ni `release:publish` |
| etiqueta `vX.Y.Z` | `release:check-tag`, `release:licenses`, `package:windows`, `package:linux`, `release:publish`; NINGÚN job de prueba ni `db:migrate` |
| etiqueta `foo`, push a rama sin MR | sin pipeline (como antes) |
| `web` + `RELEASE_DRY_RUN=1` sobre una etiqueta | solo `release:licenses` y los dos `package:*` (nunca `check-tag` ni `publish`) |

### Desviaciones del diseño (lote 6)
- `.release_solo_etiqueta` (plantilla extra): el diseño usaba `.release` para los 5 jobs de release, pero `release:check-tag` y `release:publish` no pueden correr en el ensayo; `.release` ahora incluye la regla del ensayo y estos dos usan la plantilla estricta. Tampoco corren aunque el ensayo se lance sobre una etiqueta (`$RELEASE_DRY_RUN != "1"`).
- `needs` de `package:*` lleva `release:check-tag` como `optional: true` (en el ensayo no existe; un `needs` normal haría fallar la creación del pipeline).
- `cargo packager ... -p client` (workspace) y SIN `--out-dir`: los paquetes salen en `target/release/` (medido en el spike; `--out-dir` también movería la búsqueda de binarios). Los scripts de subida copian los de la versión a `dist-release/`, que es el artefacto de los jobs: contiene paquetes y `.sha256` (el ensayo lo necesita; el diseño solo listaba los `.sha256`).
- Los scripts se invocan con `bash packaging/ci/upload.sh` y `powershell -NoProfile -ExecutionPolicy Bypass -File ...` (git en Windows no guarda el bit de ejecución; y la política de ejecución por defecto impide `./upload.ps1`).
- `RUSTUP_TOOLCHAIN` en `package:linux` (evita que `rust-toolchain.toml` baje clippy, rustfmt y wasm); rustup-init 1.29.3 con su SHA-256 verificado (`b1c8cb14…`, medido de static.rust-lang.org); cargo-about 0.8.4; `alpine:3.21` (glab 1.50 en `community`). Guarda: toolchain de `package:linux` = `channel` de `rust-toolchain.toml`.
- `release:publish` instala `git` además de `glab` y `curl` y pasa `-R "$CI_PROJECT_PATH"`.
- `package:windows` abre con `$ErrorActionPreference = "Continue"` (el runner pone `Stop` y cargo escribe su progreso en stderr).

### Verificaciones PENDIENTES (nada de esto se ha podido ejecutar en local)
- `cargo about generate` con `about.toml`: nunca ejecutado (cargo-about no está instalado); si alguna dependencia exige `clarify` o tiene una licencia fuera de la lista, `release:licenses` fallará, que es lo previsto, pero habrá que ajustar la lista o añadir `clarify`.
- Ni `package:windows` ni `package:linux` ni `release:publish` se han ejecutado. Riesgos: `CARGO_HOME` en el proyecto con el runner shell (cargo busca subcomandos en `$CARGO_HOME/bin`, pero no está verificado en Windows); `GIT_CLEAN_FLAGS` con `-e`; `glab release create` con `CI_JOB_TOKEN` (P7).
- 5.7 [M] (`deb.files`/`desktop-template`) se verificará de paso en el primer `package:linux` real: comprobar `dpkg-deb -c` del `.deb` descargado del ensayo.

### Pasos EXACTOS para el usuario
1. **6.6** Registrar el runner Windows con los 7 pasos de `design.md` (sección «Registro del runner Windows (lo hace el usuario)»): descarga a `C:\GitLab-Runner`, runner de proyecto con etiqueta `windows` + Protected + sin untagged, `register` con `--executor shell --shell powershell`, `concurrent = 1` y `builds_dir = "C:/gr/b"`, `install` como usuario, etiquetas protegidas `v*` (solo Maintainers), `verify`.
2. Subir la rama (`git push -o ci.skip` ya hecho) y mergear el MR. El ensayo se lanza sobre una RAMA PROTEGIDA (el runner Windows es Protected): tras el merge, `main` ya lo es; si se quiere antes, proteger temporalmente la rama.
3. **6.5** CI/CD → Pipelines → Run pipeline, rama protegida, variable `RELEASE_DRY_RUN` = `1`. Deben salir SOLO `release:licenses`, `package:windows` y `package:linux` (ningún job de prueba), SIN `release:check-tag` ni `release:publish`. Descargar los artefactos `dist-release/` de ambos jobs: `.exe`, `.deb`, `.AppImage` y sus `.sha256`; `dpkg-deb -c` del `.deb` (5.7) y comprobar `LICENSE` y `THIRD_PARTY_LICENSES.html` dentro de los paquetes. No se crea Release ni se sube nada al registry.
4. **6.7** Solo si el primer `release:publish` real falla con 401/403 al crear la Release: crear la variable CI/CD `RELEASE_TOKEN` (token de proyecto, rol Maintainer, scope `api`), protegida y enmascarada.
5. Etiqueta real (primer release): `git tag vX.Y.Z` con la versión de `[workspace.package]` y subirla; `release:check-tag` falla antes de empaquetar si no coincide.

## Ajuste A del lote 6 (commit `ci(release): el ensayo RELEASE_DRY_RUN solo empaqueta`)

Decisión del usuario (2026-11-23): el ensayo SOLO empaqueta. Se lanza sobre `staging` (las pruebas ya pasaron en el MR) y en el mismo Docker `engine:test` competiría con el empaquetado. No cambia ninguna pipeline `web` existente (`RELEASE_DRY_RUN` es una variable nueva).

- `.no_en_etiqueta` y `db:migrate` llevan `if: $RELEASE_DRY_RUN == "1"` / `when: never` (en `db:migrate`, antes de `changes`). Los 8 jobs de prueba y `db:migrate` quedan fuera del ensayo; los `release:`/`package:` no cambian.
- RED real: `packaging_guards::el_ensayo_solo_empaqueta_y_no_corre_pruebas_ni_db_migrate` falló contra el YAML anterior con `` `.no_en_etiqueta` excluye el ensayo `` (panic en packaging_guards.rs:724). GREEN: pasa; `packaging_guards` 46/46.
- `glab ci lint` válido; PyYAML `safe_load` OK (reglas de ambos bloques leídas correctamente).
- La fila de la matriz de arriba y la tarea 6.5 quedan corregidas («solo empaqueta»). La spec `release-pipeline` y el design no describían qué jobs corren en el ensayo: sin cambios.

## Trabajo C (commit `fix(client): registro sin colision de nombre y clippy en tests`)

Origen: pipeline 3106710625 (sobre 7166343) fallo en dos jobs.

1. `lint:clippy-client` ejecuta `cargo clippy -p client --all-targets -- -D warnings` (y `--workspace --exclude client --all-targets`). La puerta local anterior no llevaba `--all-targets`, asi que el codigo de test no se lintaba. Error real: `clippy::cloned_ref_to_slice_refs` en `packaging_guards.rs` (`[base.clone()]` -> `std::slice::from_ref(&base)`). Con las tres puertas nuevas no aparecio ningun otro aviso en tests de lotes anteriores.
2. `client:test` en Linux: `logging::tests::init_log_file_crea_carpeta_y_poda` fallaba con `left: 9, right: 10`. Causa: dos `init_log_file` en el mismo milisegundo y pid daban el mismo nombre; la poda dejaba el primero y `File::create` lo reabria.
   - RED real (ejecutado en Windows antes de arreglar, tras separar `init_log_file_at(d, ms, pid)` con el reloj inyectado): `logging::tests::dos_arranques_en_el_mismo_milisegundo_y_pid_no_comparten_archivo` fallo con `assertion left != right failed: el archivo nuevo nunca reutiliza uno existente` (ambos `origami-patterns-1000-7.log`). Antes de la separacion el test era de compilacion (`E0425 init_log_file_at`).
   - GREEN en PRODUCCION: `create_unique` crea con `OpenOptions::create_new` y sube `ms` mientras de `AlreadyExists`. `logging::` 8/8.
3. Puertas de clippy que SUSTITUYEN a las anteriores: `cargo clippy -p client --all-targets -- -D warnings`; `cargo clippy --workspace --exclude client --all-targets -- -D warnings`; `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client --all-targets -- -D warnings`. Las tres OK.

## Lote 7: aviso de actualizacion (7.1-7.6 y 7.8 hechos; 7.7 [M] del usuario)

- [x] 7.1 `update_check/version.rs`: `Version {major, minor, patch, pre}`, `Version::parse` (`1.2.3`, `v1.2.3`, `1.2.3-rc1`; rechaza `latest`, `1.2`, `1.2.3.4`, `+build`, desbordes) e `is_newer(remote, local)` (un prelanzamiento es anterior a su final). SIGUE siendo std puro sin `crate::`: `rustc --edition 2021 --test client/src/update_check/version.rs` compila suelto (13 tests); con `CI_COMMIT_TAG=v0.2.0` FALLA `la_etiqueta_de_ci_coincide` (a proposito).
- [x] 7.2 `update_check/feed.rs`: `parse_latest_release` (tag_name, `_links.self`, `upcoming_release`) con `ReleaseInfo` y `FeedError {Malformed, MissingField, UnsafeUrl, Upcoming}`. Endpoint fijado: `GET /projects/:id/releases/permalink/latest` (docs.gitlab.com/api/releases, verificado con context7). El fixture JSON esta CONSTRUIDO a partir de la documentacion (todos los campos de una Release de GitLab 19), NO capturado del proyecto (repo privado, sin peticiones reales). El enlace debe ser `https://`.
- [x] 7.3 `update_check/policy.rs`: `OPT_OUT_ENV`, `should_check(enabled, env)` (cualquier valor de `ORIGAMI_NO_UPDATE_CHECK` apaga, salvo vacio/`0`/`false`), `Notice`, `decide` (error = `Nothing`; la descartada no vuelve a avisar, una mas nueva si).
- [x] 7.4 `project-store/src/settings.rs`: `check_updates` (`serde(default = "yes")`) y `dismissed_update` (`serde(default, skip_serializing_if)`); `SETTINGS_SCHEMA` sigue en 1.
- [x] 7.5 `update_check/driver.rs` (`cfg(not(wasm32))` por el modulo padre): `ehttp` 0.7.1 YA estaba en el arbol (cliente, `default-features = false`; en nativo trae `ureq` 3.3 con rustls y webpki-roots: HTTPS sin dependencia nueva). `fetch_with_ehttp` (hilo + canal, timeout 10 s, Accept y User-Agent), `response_body` (solo 2xx con texto), `UpdateCheckRes` con costuras inyectables (`FetchFn`, `OpenFn`), `update_check_step` (una consulta por arranque; espera al `FolderSettingsRes`; lee `config.json`) y `UpdateCheckPlugin` (registrado en `main.rs` solo nativo). Abrir el enlace: `open_release_url` (solo `https://`, reutiliza `open_in_explorer`). Guarda [G] `el_aviso_de_actualizacion_no_compila_en_la_web`.
- [x] 7.6 `folder_settings/panel.rs`: casilla «Avisar de versiones nuevas» (`FolderAction::SetCheckUpdates`); `FolderSettingsRes::{check_updates, set_check_updates, set_check_updates_loaded, take_check_updates_change, check_updates_not_saved}`. `toasts.rs`: `ToastAction::Update {tag, url}`, `push_update` (sin duplicados, 20 s), `UpdateRequest`. `projects_ui`: `Intent::{UpdateOpen, UpdateDismiss}`, `take_update_requests`; `paint.rs`: botones «Ver la versión» y «No avisar de esta».
- [ ] 7.7 [M] PENDIENTE (usuario), ver pasos abajo.
- [x] 7.8 cierre (puertas abajo).

### TDD Cycle Evidence (lote 7)

| Tarea | Tests | RED (real) | GREEN |
|-------|-------|-----------|-------|
| 7.1 | 5 (`una_version_remota_mayor...`, `una_version_igual_o_anterior...`, `un_prelanzamiento_es_anterior...`, `una_version_invalida...`, `el_prefijo_v_es_opcional...`) | no compila: 11x `E0425 cannot find function is_newer`, 5x `E0433/E0425 Version` | 13/13 (8 previos + 5) |
| 7.2 | 6 en `feed` | no compila: 9x `E0425 parse_latest_release`, 8x `E0433 FeedError`, `E0422 ReleaseInfo` (la primera version del fixture usaba `r#"` y chocaba con `"##` del texto: se paso a `r###"`) | 6/6 |
| 7.3 | 10 en `policy` | no compila: 7x `E0425 decide`, 5x `E0425 should_check`, 7x `E0433 Notice` | 10/10 |
| 7.4 | `config_antiguo_sin_check_updates_vale_activo`, `el_ajuste_de_avisos_y_la_version_descartada_hacen_ida_y_vuelta`, `sin_version_descartada_el_campo_no_se_escribe`, `el_esquema_sigue_en_1` | no compila: `E0560/E0609 no field check_updates / dismissed_update` | 216/216 en project-store (el test `ida_y_vuelta_de_una_ruta` se adapto con `..Default::default()`) |
| 7.5 (BUG hallado) | `folder_settings::tests_jobs::cambiar_de_carpeta_conserva_los_ajustes_de_avisos` | FALLO de comportamiento: `el interruptor apagado sobrevive al cambio de carpeta` (commit_settings escribia `AppSettings { projects_dir, ..Default::default() }` y perdia los ajustes nuevos) | pasa: `commit_settings` lee, cambia solo la ruta y escribe |
| 7.5 | 4 de `update_settings` (conserva carpeta, crea sin config, NO pisa ilegible/futuro, sin carpeta) | no compila: `E0425 update_settings` | pasan |
| 7.5 | 16 en `update_check::driver` (espera sin panel; aviso con etiqueta y enlace; una sola consulta; ajuste apagado = 0 peticiones; entorno; igual/anterior; descartada; 5 fallos de red/JSON/enlace = silencio; hilo muerto; apagar mientras se consulta; escritura del interruptor; fallo al escribir revierte y avisa; descartar; abrir; solo https; `response_body`) | no compila: 13 errores `E0425/E0433` (`FetchFn`, `OpenFn`, `UpdateCheckRes`, `update_check_step`, `response_body`, `open_release_url`) | 16/16. Mutacion: quitar el `if !panel.check_updates()` hace fallar `si_el_usuario_apaga_los_avisos_mientras_se_consulta...` |
| 7.6 | 6 de panel (casilla, pulsar activo/apagado, peticion una vez, leer no escribe, revertir) | no compila: `E0599 check_updates / set_check_updates_loaded / take_check_updates_change / check_updates_not_saved` y `E0599 SetCheckUpdates` | 74/74 en `folder_settings::` |
| 7.6 | 3 de `toasts` | no compila: `E0425 UPDATE_SECS`, `E0599 push_update`, `E0599 ToastAction::Update` | 11/11 |
| 7.6 | 5 de `projects_ui::tests_actualizacion` | no compila: `E0432 UpdateRequest`, `E0599 take_update_requests`, `Intent::UpdateOpen/UpdateDismiss` | 5/5 |
| 7.6 | 2 de `paint` (`el_aviso_de_version_nueva_enseña_la_version_y_sus_dos_botones`, `los_botones_del_aviso_de_version_piden_abrir_o_descartar`) | FALLO de comportamiento: `falta «Ver la versión»: [... "Hay una versión nueva: v0.2.0.", "🗙"]` y `sin «Ver la versión»` | pasan |
| 7.5 [G] | `el_aviso_de_actualizacion_no_compila_en_la_web` | nace verde a proposito (protege el estado: `cfg(not(wasm32))` en lib.rs y main.rs; `ehttp` solo en driver.rs) | pasa |

### Puertas de cierre del lote 7 (CARGO_TARGET_DIR en F:)
- `cargo fmt --all -- --check` OK.
- `cargo clippy -p client --all-targets -- -D warnings` OK; `cargo clippy --workspace --exclude client --all-targets -- -D warnings` OK; `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client --all-targets -- -D warnings` OK.
- `cargo check --target wasm32-unknown-unknown -p client` OK.
- `cargo test -p client --lib`: 1306 passed, 0 failed, 7 ignored (1245 al cerrar el lote 6: +1 ajuste A, +1 trabajo C, +59 del lote 7). `cargo test -p project-store`: 216 + 37 + 41 + 2 + 1 passed, 0 failed.
- `rustc --edition 2021 --test client/src/update_check/version.rs`: compila suelto, 13 passed.

### Desviaciones del diseno (lote 7)
- `Version` lleva un cuarto campo `pre: bool` y `parse` ACEPTA `-rc1` (el design decia «prerrelease rechazado»; la spec dice «anteriores a su version final»: prevalece la spec). Un prerrelease remoto NO se rechaza en `parse`, se ordena antes que su final.
- `is_newer(remote, local)` usa el orden del design (la spec escribe `(actual, remota)`).
- `FeedError` anade `UnsafeUrl` y `Upcoming` (un enlace no `https://` nunca se abre; una Release con `upcoming_release` no cuenta).
- El adaptador vive en `update_check/driver.rs` (no en `mod.rs`); es de escritorio por el `cfg` del modulo padre.
- `commit_settings` AHORA lee antes de escribir (bug real: perdia `check_updates` y `dismissed_update` al cambiar de carpeta). Sigue partiendo de valores por defecto si el archivo esta roto (elegir carpeta es como se repara). `update_settings` (interruptor y «no avisar») NUNCA pisa un `config.json` ilegible o de un esquema futuro.
- Abrir el enlace usa `explorer`/`open`/`xdg-open` (`open_in_explorer`), sin crate nueva. Solo `https://`.
- El aviso es un toast de la pantalla de proyectos con 20 s de vida: se pinta solo ahi (si el usuario ya esta en el editor cuando llega la respuesta, caduca sin verse). En la practica el arranque cae en la lista de proyectos.
- En una primera ejecucion sin `config.json`, el aviso esta ACTIVO (spec): hay una peticion a gitlab.com al arrancar. Documentarlo en el README (lote 8) junto con `ORIGAMI_NO_UPDATE_CHECK`.

### Verificaciones PENDIENTES (7.7 [M], usuario)
1. Sin red (modo avion o cable fuera): `cargo run -p client`: arranca igual y no sale ningun aviso ni error.
2. Con la casilla «Avisar de versiones nuevas» apagada (panel «Carpeta de proyectos…»): reiniciar y comprobar con un proxy o `netstat` que NO hay conexion a gitlab.com; `config.json` conserva `projects_dir` y lleva `"check_updates": false`. Igual con `ORIGAMI_NO_UPDATE_CHECK=1`.
3. Con el repo PUBLICO y una Release `vX.Y.Z` mayor que la del binario: al arrancar sale el aviso «Hay una versión nueva: vX.Y.Z.» con «Ver la versión» (abre la pagina de la Release en el navegador) y «No avisar de esta» (guarda `dismissed_update` y no vuelve a avisar de esa; una mas nueva si).
4. Ojo: mientras el repo siga privado, la API contesta 404 y NO hay aviso: es el comportamiento esperado (silencio), no un fallo.

## Lote 8: documentacion (8.1-8.4 hechos)

- [x] 8.1 `docs/adr/0014-distribucion-de-escritorio.md`: D1-D13 con contexto medido, decision y consecuencias; plantilla NSIS propia; tres etapas de actualizacion (aviso implementado; descarga verificada por SHA-256 y cargo-packager-updater + minisign solo documentadas); sin firma de codigo (SmartScreen); desviaciones reales recogidas (tercer parametro `wasm`, origen del lote, `commit_settings`, aviso de 20 s solo en la pantalla de proyectos). ADR-0011 citado por titulo, sin enlace (esta en otra rama). El numero 0014 estaba libre (0001-0010, 0012, 0013).
- [x] 8.2 `README.md`: requisito de Linux corregido (ya no pide `x11`/`wayland`), secciones «Instalar el editor de escritorio» (Windows, Linux, datos/registros/desinstalacion, abrir archivos, aviso de version, IA oculta), «Publicar un release» (etiqueta = version, ensayo `RELEASE_DRY_RUN=1`, `RELEASE_TOKEN`, resumen del runner Windows) y «Licencia». `client/README.md`: seccion del binario e instaladores y correccion del parrafo de `ORIGAMI_INFERENCE_ENDPOINT` (el default ya no es siempre 127.0.0.1:8080).
- [x] 8.3 Comentario `x11`/`wayland` de `client/Cargo.toml` reescrito (solo comentario). Verificado con `cargo tree -e features -i winit`: `bevy_winit/x11` activo por `bevy_egui`, sin `wayland`; `wayland-sys` entra por `rfd -> ashpd`.
- [x] 8.4 cierre.

### Incoherencias halladas al documentar (NO corregidas en codigo)
1. El comentario de `client/Cargo.toml` y el README decian que en Linux habia que anadir `x11`/`wayland`: era falso (H5). Corregido en los textos del lote.
2. El comentario de `client/Cargo.toml` sobre Bevy 0.18 sigue diciendo «la toolchain del proyecto es 1.94.1» (hoy 1.97.1 en `rust-toolchain.toml` y el CI). Fuera del alcance de 8.3; sin tocar.
3. `client/README.md` conserva otras cifras antiguas (p. ej. «93 tests», la propuesta de job CI `client:wasm-build` con `rust:latest`): historicas, no tocadas.
4. El design lista en `package:windows`/`package:linux` el artefacto `dist-release/*.sha256`; el CI real conserva `dist-release/` entero (ya anotado en el lote 6).

### Puertas de cierre del lote 8 (CARGO_TARGET_DIR en F:)
- `cargo fmt --all -- --check` OK; `cargo clippy -p client --all-targets -- -D warnings` OK; `cargo clippy --workspace --exclude client --all-targets -- -D warnings` OK.
- `cargo test -p client --lib`: 1306 passed, 0 failed, 7 ignored (sin cambio: lote sin logica; las guardas que leen `client/Cargo.toml` siguen verdes).


## 5.7 [M] VERIFICADO (2026-11-24, ubuntu:22.04 en Docker, cargo-packager 0.11.8 `--locked`)

- Comando: el del lote 5 con ELF de relleno (`/bin/true`, 26 936 bytes) en lugar del cliente, volumenes en `F:\cargo-target\docker-ubuntu`, worktree montado de solo lectura. Tiempo: primera pasada 21 min 41 s (compilar cargo-packager 4 min 24 s + `cargo metadata` descargando el arbol completo ~12 min por el volumen en F:; con la cache caliente, `.deb`+AppImage en 3 min).
- `.deb` (18 004 bytes): `Maintainer: Sergio Andres Botero Castro <...>` OK; `Depends: libc6 (>= 2.35), libgcc-s1, libwayland-client0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxrandr2, libxi6, libvulkan1 | libegl1` OK (sin duplicados); `usr/share/doc/origami-patterns/copyright` identico a `LICENSE` (diff vacio); `usr/share/mime/packages/origami-patterns.xml` presente; icono en `usr/share/icons/hicolor/256x256/apps/origami-patterns.png`; `.desktop` con `{{name}}`/`{{exec}}`/`{{icon}}` sustituidos (`Name=Origami Patterns`, `Exec=origami-patterns %F`, `Icon=origami-patterns`) y la `MimeType` completa (5 tipos). Las `resources` (LICENSE, THIRD_PARTY_NOTICES.md, THIRD_PARTY_LICENSES.html) aterrizan en `usr/lib/origami-patterns/`; `deb.files` no declara THIRD_PARTY_LICENSES (solo copyright y XML MIME).
- AppImage (973 304 bytes) OK con `APPIMAGE_EXTRACT_AND_RUN=1` (el que ya fija `package:linux`); SIN esa variable linuxdeploy falla con `subprocess failed (exit code 127)` (su plugin es otro AppImage y sin FUSE no arranca; medido con strace). Confirma que la variable del CI es necesaria.
- Observaciones no arregladas (cosmeticas): `Description:` sale con una segunda linea ` (none)` (descripcion larga vacia por defecto de cargo-packager); los ficheros de `deb.files`/resources salen con modo 0755 (el `copyright` y el XML deberian ser 0644 segun Debian policy; lintian se quejaria, dpkg instala igual).
- Sin cambios de codigo. Pendiente: arranque del binario REAL en un Ubuntu 22.04 limpio (los `Depends` por `dlopen` siguen sin probarse con el cliente verdadero).

## Lote 9 (A): el aviso de version espera a la lista y no caduca

Decision del usuario: el toast de 20 s se perdia si la respuesta llegaba con el usuario en el editor. Ahora el aviso queda pendiente sin caducar (el reloj `projects_clock` corre en cualquier pantalla, pero el aviso solo se PINTA en la lista), sigue ahi hasta «Ver la version», «No avisar de esta» o la X, y desaparece si se apaga la casilla.

- `toasts.rs`: `UPDATE_SECS` (20 s) sustituida por `NO_EXPIRY = f32::INFINITY` (su cuenta nunca llega a 0, igual que los errores se quedan); `push_update` la usa; nuevo `remove_updates()`.
- `update_check/driver.rs` (`apply_requests`): al apagar la casilla Y guardarse (`Ok`), `projects.toasts.remove_updates()`. Si el guardado falla el interruptor vuelve a «activo» y el aviso se queda.
- Los demas toasts (deshacer 8 s, informativos 5 s) no cambian.
- Documentado: spec `update-notice` (requisito «el aviso se ve y no caduca solo», 4 escenarios), ADR-0014 (desviacion del aviso), README raiz.

### TDD (lote 9 A)
| Test | RED real | GREEN |
|------|----------|-------|
| `toasts::tests::el_aviso_de_version_nueva_lleva_etiqueta_y_enlace_y_no_caduca_por_tiempo` | `assertion left == right failed: ni a los 20 s ni a la hora...  left: 0  right: 1` | si |
| `projects_ui::tests_actualizacion::el_aviso_sigue_ahi_con_el_usuario_en_el_editor_y_no_caduca_nunca` | `left: 0 right: 1` («diez minutos despues sigue pendiente») | si |
| `projects_ui::paint::tests::el_aviso_que_llega_en_el_editor_se_ve_al_volver_a_la_lista` | `falta «Hay una versión nueva: v0.2.0.»: ["Tus proyectos", ... "Cargando tus proyectos…"]` | si |
| `update_check::driver::tests::apagar_la_casilla_con_el_aviso_pendiente_lo_retira` | `left: 1 right: 0` («el usuario dijo que no quiere avisos») | si |
| `toasts::tests::retirar_los_avisos_de_version_no_toca_los_demas` | escrito tras el RED de comportamiento; cubre `remove_updates` | si |
| `driver::tests::cerrar_el_aviso_sin_no_avisar_de_esta_no_guarda_nada_y_el_siguiente_arranque_avisa` | NACE VERDE (guarda de regresion: el comportamiento ya era asi) | si |
| `driver::tests::si_apagar_la_casilla_no_se_puede_guardar_el_aviso_se_queda` | NACE VERDE (guarda: antes tampoco se retiraba) | si |
| `tests_actualizacion::un_boton_de_aviso_ya_retirado_no_hace_nada` | sustituye a `..._caducado_...` (ya no hay caducidad) | si |

`cargo test -p client --lib`: 1312 passed, 0 failed, 7 ignored (1306 + 6).

## Lote 9 (B): limpieza menor

- `client/Cargo.toml`: `long-description` en `[package.metadata.packager]` (clave verificada en el codigo de cargo-packager 0.11.8: `config/mod.rs` la declara como campo `long_description` con `alias = "long-description"`; `package/deb/mod.rs` escribe ` (none)` si falta). Comentario de Bevy: ya no cita «1.94.1», remite a `rust-toolchain.toml` (sin numero). Resuelve las incoherencias 2 y 3 del lote 8 y el cosmetico del `.deb` (`Description:` con ` (none)`). Queda el cosmetico de modo 0755 en copyright/XML.
- `client/README.md`: sin «93 tests» (no se cita recuento) y la seccion «CI (propuesta)» con `rust:latest` pasa a «CI» y describe `client:test`, `lint:clippy-client` y `client:wasm-build` reales (`rust:1.97.1`).

| Test | RED real | GREEN |
|------|----------|-------|
| `packaging_guards::el_deb_lleva_descripcion_larga_y_no_sale_con_none` | `falta \`long-description = "..."\` en [package.metadata.packager]` | si |
| `packaging_guards::el_comentario_de_bevy_no_fija_la_version_de_la_toolchain` | `numero de toolchain obsoleto en client/Cargo.toml` | si |

## Lote de cierre (post-verify)

Modo: Strict TDD. Rama `feat/instalador-escritorio` desde 6fed83f. Cubre los avisos A2-A5 y las 4 sugerencias del verify-report. El módulo de Linux compila en todos los nativos (la E/S de `register_appimage` es `std::fs` portable), así que los tests de E/S corren TAMBIÉN en Windows; solo `register_appimage_from_env`, `spawn_refresh` y `refresh_database` son `cfg(target_os = "linux")` y no se ejercitan en unitarios.

### Decisiones
- A2: solo spec (el código y D3 ya eran correctos). Sin test.
- A4: `register_appimage(appimage: Option<&Path>, data_home: &Path)` recibe la raíz por parámetro (sin mutar el entorno). `FileWrite.contents` pasó de `String` a `Vec<u8>` (el icono es un PNG); `existing` devuelve `Option<Vec<u8>>`.
- A5: se ajusta la spec al nombre `.html` y se añade `deb.files` -> `usr/share/doc/origami-patterns/THIRD_PARTY_LICENSES.html`. El `resource` homónimo se mantiene (Windows/AppImage y su ruta `usr/lib/...` en el .deb). El CI no cambia: `package:linux` ya depende de `release:licenses` por `needs` y lee `packaging/generated/THIRD_PARTY_LICENSES.html`, la misma fuente. Pendiente de confirmar en el primer `package:linux` real (no ejercitado localmente: la clave `deb.files` con origen generado solo existe en CI).
- Icono: nombre `origami-patterns`, PNG embebido con `include_bytes!` de `packaging/icons/icon.png` e instalado en `$XDG_DATA_HOME/icons/hicolor/256x256/apps/origami-patterns.png` como parte del plan (idempotente, atómico).
- Hilo de refresco: `refresh_commands` (pura, testeada) + `spawn_refresh` (`thread::Builder`, fallos ignorados). La comprobación de que se lanza en hilo es una guarda sobre el texto de producción (no se puede probar el hilo sin Linux).
- Candado: `unwrap_or_else(PoisonError::into_inner)`; es el único `expect` de producción de `driver.rs`.
- `open_release_url`: host exacto `gitlab.com` (case-insensitive), sin `userinfo`, puerto, espacios/control, `\`, ni punto final.

### TDD (lote de cierre)
| Test | RED real | GREEN |
|------|----------|-------|
| `packaging_guards::main_conserva_el_subsistema_windows_en_release` (+ `la_guarda_del_subsistema_detecta_la_ausencia_de_la_linea`) | mutación: con la línea 4 de `main.rs` comentada, `main.rs perdió #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]: el .exe de release abriría una consola` | si (la función pura nace verde: solo contiene la lógica que la guarda usa) |
| `packaging_guards::el_deb_instala_las_licencias_de_terceros_en_la_ruta_estandar_de_debian` | `el .deb debe llevar THIRD_PARTY_LICENSES.html en usr/share/doc/origami-patterns/` | si |
| `linux_integration::tests::el_desktop_del_appimage_declara_un_icono_que_el_plan_instala` | fallo de aserción sobre `\nIcon=origami-patterns\n` (el `.desktop` no emitía `Icon=`) | si |
| `linux_integration::tests::primera_ejecucion_escribe_desktop_y_xml` | `left: 2  right: 3` («desktop, xml e icono») | si |
| `linux_integration::tests::registrar_escribe_los_archivos_y_la_segunda_vez_no_hace_nada` | `left: 0  right: 3` (stub de `register_appimage` que devolvía `Ok(0)` sin escribir) | si |
| `linux_integration::tests::registrar_con_el_appimage_movido_reescribe_solo_el_desktop` | `left: 0  right: 1` | si |
| `linux_integration::tests::registrar_en_un_destino_imposible_devuelve_error_y_no_panica` | `assert!(r.is_err())` falla (stub devolvía `Ok(0)`) | si |
| `linux_integration::tests::el_refresco_de_caches_son_las_dos_herramientas_sobre_sus_carpetas` | `left: []  right: [("update-mime-database", ...mime), ("update-desktop-database", ...applications)]` | si |
| `linux_integration::tests::el_refresco_de_caches_se_lanza_en_un_hilo` | `el refresco corre en su propio hilo` | si |
| `update_check::driver::tests::el_candado_envenenado_de_la_consulta_no_tumba_la_app` | `panicked at driver.rs:142: candado de la consulta: PoisonError { .. }` | si |
| `update_check::driver::tests::solo_se_abren_enlaces_https_de_gitlab_com` | `"https://gitlab.com.evil.com/r"` (la validación solo miraba `https://`) | si |
| `linux_integration::tests::registrar_sin_appimage_no_crea_nada`, `el_icono_instalado_es_el_de_packaging` | nacen verdes (guardas de regresión) | si |

Rojos reales: stubs compilables con resultado incorrecto (`register_appimage` -> `Ok(0)`, `refresh_commands` -> vacío, `is_allowed_release_url` -> `starts_with("https://")`), nunca `todo!()`.

### Puertas (CARGO_TARGET_DIR=F:\cargo-target\instalador)
- `cargo fmt --all -- --check`: limpio.
- `cargo clippy -p client --all-targets -- -D warnings`: 0 avisos.
- `cargo clippy --workspace --exclude client --all-targets -- -D warnings`: 0 avisos.
- `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client --all-targets -- -D warnings`: 0 avisos.
- `cargo check --target wasm32-unknown-unknown -p client`: OK.
- `cargo test -p client --lib`: 1327 passed, 0 failed, 7 ignored (1312 previos + 15 nuevos). `project-store` no se tocó.

### Riesgo no cubierto
El código `cfg(target_os = "linux")` (`register_appimage_from_env`, `spawn_refresh`, `refresh_database`) no se compiló aquí (Windows): lo compila por primera vez el job `client:test`/lint en Linux del CI.
