# Tasks: correcciones de la v0.1.1

> Etiquetas: [P] puro, [G] guarda (con copia mutada), [CI] solo en CI, [M] manual, **[USUARIO]** lo hace el usuario. STRICT TDD: RED (test que falla HOY, escenario citado) → GREEN → REFACTOR. Sin `cargo build`; tests solo `cargo test -p <crate> --profile ci <filtro>`; `CARGO_TARGET_DIR=F:\cargo-target\origami`.
> **Cierre de lote** (última tarea de cada lote): `cargo fmt --all -- --check`, `cargo clippy --workspace -- -D warnings`, `cargo check --target wasm32-unknown-unknown -p client`, tests DEL LOTE; commits convencionales en español, SIN atribución de IA; el push lo hace el orquestador y el árbol queda en verde.
> Este artefacto excede las 530 palabras de la plantilla a propósito (4 lotes, TDD, guardas y tareas del usuario). Tamaño aprox. en cada encabezado.
> Dependencias: A, B, C y D son independientes entre sí (se pueden aplicar en cualquier orden; C.* depende de que exista `.github/workflows/ci.yml` actual). El Cierre depende de A–D y P8 es paralelo.

## Lote A: cliente (~5 archivos, ~12 tests) — P1, P2, P3
- [ ] A.1 RED P1 `legacy_dirs_from_*` [P] en `client/src/` (spec project-store «release excluye el cwd», «desarrollo incluye el cwd primero», «el cwd no se duplica»). Rojo de COMPILACIÓN, justificado: hoy no existe punto comprobable.
- [ ] A.2 GREEN `legacy_dirs_from(cwd, exe_dir, include_cwd)`; `legacy_dirs()` le pasa `cfg!(debug_assertions)`.
- [ ] A.3 RED/GREEN guarda [G] P1 «la función de producción delega con el perfil» (`legacy_dirs` contiene `cfg!(debug_assertions)`), con copia mutada.
- [ ] A.4 RED P2 unidad en `projects_ui/tests_import_hilo.rs`: `import_batch([a.fold], true)` → `PendingOpen.message` contiene `Se importó una copia de «a.fold»` (spec pattern-import «el resumen llega a la barra»). Rojo: hoy `None`.
- [ ] A.5 GREEN campo `report_after_open: Option<(ProjectId, String)>` en `ProjectsScreenRes`; lo rellena `import_finished_if_done`, lo consume `on_reply` (`Tag::Open`) tras el aviso de solo lectura (escenario «se conserva el aviso de solo lectura»); `None` si falla `Acquire`/`Open`.
- [ ] A.6 RED/GREEN «con varios archivos nada se filtra al editor»: abrir uno a mano deja `FileStatusRes` sin resumen.
- [ ] A.7 RED E2E en `client/src/app_screen.rs` (`#[cfg(not(wasm32))]`, `app_en_proyectos` + `LaunchArgsPlugin`, `.fold` en `tempdir`, bucle `hasta` con condición, sin `sleep`): `FileStatusRes.0` contiene el resumen. Rojo hoy.
- [ ] A.8 RED P2 barra: test con ancho fijo (como A.10) para `ui.rs:697`; el mensaje largo no excede el ancho (spec «un resumen largo no se corta sin remedio»). Rojo: `horizontal` extiende.
- [ ] A.9 GREEN barra del editor con `Label::truncate()` y texto completo en tooltip (`on_hover_text`).
- [ ] A.10 RED P3a en `tests_avisos.rs`: `paint_projects` en `ctx.run` con `screen_rect` 400×300 y aviso de 300 caracteres; todo `Shape::Text` con `right() <= 400.0` (spec «aviso largo con ajuste de línea»). Rojo hoy.
- [ ] A.11 GREEN `paint.rs:47` `ui.horizontal` → `ui.horizontal_wrapped` («Detalles» sigue debajo).
- [ ] A.12 RED P3b/c en `file_io.rs` sobre el `.cp` a 22,5° de `ningun_aviso_del_import_se_traga`: la nota no contiene `denominador`, `tolerancia`, `ADR-`, `m.c.m.` ni `"  "`, y contiene `{v}×{h}` de `ensure_usable_grid(doc.clone())`; otra escala, otro N («N coincide», «otra escala»).
- [ ] A.13 RED caso «solo fallan las diagonales»: texto aprobado (design, decisión 1 del usuario) y «patrón con rejilla inferida» sin nota.
- [ ] A.14 GREEN `grid_note_for_user(families, de_escala) -> String` en `file_io.rs` (adiós al `format!` y a los 22 espacios de `file_io.rs:1069`); N leído de la copia con `ensure_usable_grid`; `reason` técnicos a `info!` (escenario «el detalle técnico va al registro»).
- [ ] A.15 Actualizar `file_io.rs:1790`: `"no es su rejilla"` → `"no es la suya"` (conservar `escala`, `sin rejilla`).
- [ ] A.16 [M] revisión visual de «Detalles» y de un aviso largo (se hace en el guion del Cierre).
- [ ] A.17 Cierre de lote A.

## Lote B: almacén (~6 archivos, ~8 tests) — P4
- [ ] B.1 RED en `crates/project-store` `contract.rs`: `saving_identical_bytes_keeps_revision_and_dates_but_applies_the_thumbnail` (miniatura borrada antes y presente después; specs «guardar dos veces», «miniatura nueva con bytes idénticos») y `a_real_change_still_advances_the_revision`. Rojo: hoy sube `revision`.
- [ ] B.2 GREEN `DirStore::save`: con `bytes == current` no escribe `.origami`, ni `meta.json`, ni `revision`/`modified_at`; sí `write_thumb` y `sweep_tmp`; devuelve `Saved { fingerprint: current_fp, meta, cache_stale: false }`.
- [ ] B.3 Actualizar tests cuyo significado cambia: `save_and_open_roundtrip` (`revision` 2→1, `modified_at` T0+60 000) y `save_and_open_keeps_every_f64_bit` (4→1); `store/tests.rs:164` no cambia.
- [ ] B.4 Registrar los escenarios nuevos en `run_all` y en las tres listas `contract_tests!` (`tests/contract_mem.rs`, `tests/contract_std.rs`, `src/store/tests.rs`). OPFS sigue manual (`client/src/project_store/web.rs:577`).
- [ ] B.5 Renombrar en el cliente `volver_sin_cambios_guarda_igualmente_para_regenerar_la_miniatura` → `volver_sin_cambios_envia_save_con_miniatura` (misma afirmación; spec «volver sin cambios sigue enviando Save»).
- [ ] B.6 RED E2E en `app_screen.rs`: crear, entrar, volver, entrar, volver; `revision` y `modified_at` iguales tras el segundo ciclo (spec «abrir y cerrar sin cambios»). Rojo hoy.
- [ ] B.7 Cierre de lote B (`cargo test -p project-store --profile ci`, `-p client --profile ci volver_sin_cambios`).

## Lote C: empaquetado y CI (~5 archivos, ~9 guardas) — P5, P6, P9
- [x] C.1 RED guardas [G] en `client/src/packaging_guards.rs`: `nsis_desasocia_sin_macro` y `nsis_desinstalador_pasivo`, cada una con copia mutada (specs desktop-packaging «la plantilla borra solo valores propios o vacíos», «las páginas del desinstalador se saltan en pasivo»). Fallan contra la plantilla actual. **Hecho**: `client/src/packaging_guards/nsis_desinstalador.rs`. RED observado: `nsis_desasocia_sin_macro` falla con «el desinstalador sigue usando la macro que envenena»; `nsis_desinstalador_pasivo` con «`un.onInit` no contiene `${GetOptions} $CMDLINE "/P" $PassiveMode`». Mutaciones en `mutacion_*` (6 del modo pasivo, 1+6 de desasociar).
- [x] C.2 GREEN `packaging/nsis/installer.nsi`: sustituir `APP_UNASSOCIATE` por el cuerpo por extensión del diseño (líneas 606-614); `un.onInit` con `${GetOptions} $CMDLINE "/P" $PassiveMode`; `!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive` antes de `MUI_UNPAGE_CONFIRM`; `Function un.SkipIfPassive`. **Hecho**: GREEN, las dos guardas pasan. DESVIACION: el `DeleteRegKey` lleva DOS barras invertidas antes de `{{` (como el original): con una sola Handlebars escapa la expresion; el YAML/NSIS del diseno tenia una.
- [x] C.3 Verificar que las guardas existentes de la plantilla (sin `RMDir /r`, sin `appdata_paths`, etc.) siguen verdes y que «desinstalación interactiva sigue disponible» y «actualización pasiva» no se rompen. **Hecho**: `cargo test -p client --profile ci packaging_guards` = 198 passed (incluye la guarda de expresiones escapadas, `desinstalar_nunca_borra_datos_del_usuario` e `el_desinstalador_itera_las_extensiones`). La actualizacion pasiva y la interactiva son [M] (Z.3).
- [x] C.4 RED guardas CI [G]: `WF_JOBS_DE_CI` pasa a `[&str; 10]` (+`client-trunk-build`); `wf_comprueba_nueve_jobs` usa `.len()`; renombrar `ci_declara_los_nueve_jobs` y `mutacion_…_de_los_nueve`; `wf_comprueba_trunk` exige `sha256sum -c`, URL con `/v0.21.14/`, `trunk build --release`, nombres de `dist` (specs ci-pipeline «la lista de jobs coincide», «trunk fijado por SHA256», «artefactos web comprobados», «falta un artefacto»), con mutaciones. **Hecho**: RED observado: `ci_declara_los_jobs_de_la_lista` falla con «falta el job `client-trunk-build`»; `ci_construye_la_web_con_trunk_fijado_y_comprueba_dist` con «no declara el job»; las dos mutaciones fallan por «la mutacion no aplica». Renombrados los tests de «nueve»; `wf_comprueba_trunk` + 9 mutaciones.
- [x] C.5 GREEN job `client-trunk-build` en `.github/workflows/ci.yml` (YAML del diseño: trunk 0.21.14 + SHA256, `--locked`, comprobación de `dist/`); incluirlo en la puerta que agrega jobs («un job rojo tumba la puerta»; la puerta matemática no compila el cliente). **Hecho**: job `client-trunk-build` en `ci.yml` (SHA256 completo de design.md, verificado contra el `.sha256` de la release). 198 passed. NOTA: `ci.yml` NO tiene job agregador ni «puerta» que enumere jobs (cada job es una comprobacion requerida por si mismo), asi que no hay donde «incluirlo»; queda a cargo de las reglas de rama del repo.
- [ ] C.6 Aplicar REMOVED/ADDED de `ci-pipeline` («los jobs de CI con los mismos comandos», sin cifra en el nombre) al sincronizar specs en el archivado (referencia, no tarea de código).
- [x] C.7 RED guarda [G] `dependabot_solo_github_actions` (un único `package-ecosystem` = `github-actions`, `interval: "monthly"`, `groups:`; mutaciones: añadir `cargo`, cambiar a `weekly`) → GREEN `.github/dependabot.yml` con `target-branch: "staging"` y `commit-message.prefix: "ci"`. **Hecho**: RED observado: `dependabot_solo_github_actions` falla con «no se pudo leer .github/dependabot.yml»; GREEN: `.github/dependabot.yml` creado. Mutaciones: cargo añadido, weekly, rama main, sin target-branch, sin groups, ecosistema cargo, prefijo chore.
- [x] C.8 Cierre de lote C (`cargo test -p client --profile ci packaging_guards`). **Hecho**: `packaging_guards` 198 passed; `cargo fmt --all -- --check` OK; `cargo clippy -p client --profile ci --all-targets -- -D warnings` limpio. Sin `cargo check --target wasm32` (el lote no toca codigo de produccion).

## Lote D: pánico (~2 archivos, ~2 tests) — P7
- [ ] D.1 Crear `client/tests/panic_log.rs`: `hijo_que_entra_en_panico` (`#[ignore]`, usa `PANIC_LOG_DIR`, `init_log_file`, `install_panic_hook`, `panic!("sentinela-panic-log")`) y `el_hook_escribe_el_panico_y_encadena_el_previo` (relanza `current_exe()` con `--exact … --include-ignored --nocapture`; afirma que el hijo NO termina bien, el `.log` contiene `PÁNICO: sentinela-panic-log`, `ubicación: ` con `panic_log.rs`, `traza:`, y el stderr contiene la sentinela). Specs logging «el test corre en proceso propio» y «la traza queda registrada».
- [ ] D.2 «RED» forzado por mutación (spec «el test detecta un hook roto»): quitar el `w.write_all` del hook, comprobar que el test falla y restaurar; documentarlo en el commit (probablemente verde a la primera).
- [ ] D.3 RED/GREEN guarda [G] `main_instala_el_hook_tras_abrir_el_registro(src)` sobre `client/src/main.rs` (`install_panic_hook()` después de `init_log_file(` y dentro de su `if … .is_ok() {`, rama `cfg(all(not(wasm32), not(debug_assertions)))`), con copias mutadas (spec «main.rs instala el hook»).
- [ ] D.4 Cierre de lote D (`cargo test -p client --profile ci --test panic_log`).

## P8 en paralelo
- [ ] P8.1 **[USUARIO]** Revisar los secretos (informe de gitleaks, `gitleaks-report.md`, tarea 0.2 de `instalador-escritorio`). NO rotar la clave del feed salvo filtración demostrada. Dejar evidencia en este archivo.

## Cierre (~8 pasos; depende de A–D)
- [ ] Z.1 [CI] Verificar el primer CI del PR: los 10 jobs verdes; medir el coste de `client-trunk-build` con `gh run view <id> --json jobs` (startedAt/completedAt) con caché fría y, en una segunda ejecución, caliente; anotar los dos tiempos aquí.
- [ ] Z.2 [CI] Ensayo `workflow_dispatch` de `release.yml` SIN publicar (valida la sintaxis NSIS de C.2 y entrega el instalador para Z.3).
- [ ] Z.3 **[USUARIO][M]** Guion de 5 pasos de P5 con el instalador de Z.2 (`reg query HKCU\Software\Classes\.origami`): (1) instalar → `(default)=OrigamiPatterns.Project`; (2) reinstalar; (3) desinstalar → sin `(default)` ni `OrigamiPatterns.Project`, datos intactos; (4) instalar y `uninstall.exe /P` con la app abierta → sin diálogos, se cierra sola; (5) `reg add … /ve /d Otro.Programa`, instalar y desinstalar → vuelve `Otro.Programa`. **PUERTA: sin este guion NO se publica.** Además [M] A.16 y abrir un archivo externo con el instalador.
- [ ] Z.4 PR de `fix/correcciones-v0-1-1` a `staging`, tras verde Z.1 (el push y el PR los hace el orquestador).
- [ ] Z.5 PR `staging` → `main` (decide el usuario).
- [ ] Z.6 Etiqueta `v0.1.1` (solo con Z.3 aprobado) y verificar release y feed.
- [ ] Z.7 Tareas C.4 y C.5 de `actualizacion-automatica` (se referencian aquí, NO se duplican; las ejecuta la v0.1.1 publicada).
- [ ] Z.8 `sdd-verify` y `sdd-archive` de `correcciones-v0-1-1` (sincroniza specs; cierra la tarea 1.9 y el bug 2.7(b) trasladados desde `instalador-escritorio`).
