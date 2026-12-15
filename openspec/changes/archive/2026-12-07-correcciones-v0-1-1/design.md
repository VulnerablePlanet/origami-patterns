# Diseño: correcciones de la v0.1.1

> Fase `sdd-design`, backend `openspec`. Entrada: `proposal.md` (c7c5f92), `exploration.md` (8dd858f) y la decisión posterior del usuario (spec nueva `project-store` para P1+P4; P3 como delta de `pattern-import`). Todo verificado contra el código del worktree y contra las fuentes de egui 0.33.3, bevy_log 0.18.1, cargo-packager 0.11.8, trunk v0.21.14 (GitHub) y la documentación de NSIS y Dependabot. No se ha compilado nada.

## Enfoque técnico

Ocho correcciones pequeñas y aisladas. Ninguna toca `engine` ni `editor-core`. Cada punto nace de un test en ROJO o de una guarda [G] probada contra una copia mutada (patrón de `client/src/packaging_guards.rs`).

## Decisiones

| # | Decisión | Alternativa descartada | Por qué |
|---|----------|------------------------|---------|
| P1 | `legacy_dirs_from(cwd: Option<PathBuf>, exe_dir: Option<PathBuf>, include_cwd: bool) -> Vec<PathBuf>`, pura; `legacy_dirs()` le pasa `cfg!(debug_assertions)` | `#[cfg]` en el cuerpo | Comprobable en los dos perfiles desde `cargo test` (debug). Precedente: `app.rs::build_inference_endpoint` |
| P2 | Campo `report_after_open: Option<(ProjectId, String)>` en `ProjectsScreenRes`. Lo rellena `import_finished_if_done` cuando `open_it`. Lo consume `on_reply` en `Tag::Open` y lo concatena en `PendingOpen.message` | Volcarlo en `adopt_opened`, o retrasar `report_to_editor` | `PendingOpen.message` ya llega a `FileStatusRes` DESPUÉS de `reset_session_resources` (`apply_screen_transition` → `adopt_opened`). No añade orden de sistemas nuevo y `adopt_opened` no cambia |
| P3a | `paint_notices`: `ui.horizontal` → `ui.horizontal_wrapped` | Etiqueta `.wrap()` dentro de `horizontal` | Verificado en `egui-0.33.3/src/ui.rs:703-725`: un `horizontal` sin `main_wrap` da `TextWrapMode::Extend`; `horizontal_wrapped` da `Wrap`, y el texto empieza tras el widget anterior (`label.rs:194-207`). Con `.wrap()` en `horizontal` la etiqueta ocupa todo el ancho y empuja los botones fuera |
| P3b | Función pura `grid_note_for_user(families, de_escala) -> String` en `file_io.rs` con el texto aprobado. Los `reason` técnicos van a `info!` (bevy_log, también en wasm) | Causa tipada en `editor-core` | La propuesta deja `editor-core` fuera; su spec y su test (`grid_inference.rs:454`) no cambian |
| P3c | N×N leído de `{ let mut d = doc.clone(); ensure_usable_grid(&mut d); d.grid_families() }` y escrito `{v}×{h}` | `doc.grid_families()` tal cual (lo que hace hoy) | `adopt_opened` aplica `ensure_usable_grid`, que recorta a 64 un eje inferido de hasta `MAX_DENOMINATOR = 512` en el caso mixto. La copia da exactamente la rejilla que verá el editor |
| P4 | `DirStore::save`: si `bytes == current`, no escribe el `.origami`, no toca `meta.json` ni sube `revision` ni `modified_at`. SÍ aplica `write_thumb` y `sweep_tmp`. Devuelve `Saved { fingerprint: current_fp, meta, cache_stale: false }` | No enviar `Save` desde el cliente si `!dirty` | Es la capa dueña de `revision`. `current` ya se lee para la huella (cero E/S extra). Un solo código para std, mem y OPFS |
| P5a | El desinstalador deja de usar `APP_UNASSOCIATE` y lleva su propia lógica (abajo) | Corregir también `APP_ASSOCIATE` | Fuera de alcance. La regla «propio o vacío ⇒ borrar» también tolera los `_backup` ya envenenados |
| P5b | `un.onInit` lee `/P`; `!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive` antes de `MUI_UNPAGE_CONFIRM`; nueva `Function un.SkipIfPassive` | Saltar también `INSTFILES` | Igual que el instalador: en modo pasivo se ve el progreso, sin interacción. Lo cierra el `SetAutoClose true` que ya existe |
| P6 | Job nuevo `client-trunk-build` con trunk **0.21.14** precompilado y verificado por SHA256 | `cargo install trunk` (+10 min); trunk 0.22.2 | 0.21.14 es la versión del desarrollo local y del README. Subir de versión es otro cambio |
| P7 | `client/tests/panic_log.rs`: el test padre relanza su propio binario como proceso HIJO, que entra en pánico SIN `catch_unwind` | Un `catch_unwind` en el mismo proceso | Prueba el pánico real (el proceso muere con 101) y el encadenado con `previous(info)` en el stderr del hijo. `LOG_FILE` es `OnceLock` y en el hijo se abre una sola vez |
| P9 | `dependabot.yml` con `target-branch: "staging"` | Rama por defecto (`main`) | Los PR entran por `staging` (PR #7). Las alertas de seguridad siguen yendo a `main` (documentación de GitHub, `target-branch`) |

## P2: flujo y orden

```
LaunchArgsPlugin   ProjectsScreenRes        Store     projects_replies   First: apply_screen_transition
dispatch ─start_reading_launch(open_after=true)
                   import_finished_if_done
                   ├ open_after_import=id
                   ├ report_after_open=(id, resumen+notas)
                   └ import_report=None   (report_to_editor no tira nada)
open_after_import ─► open_project ─Acquire/Open──► Opened
                   on_reply(Tag::Open id): message = [solo_lectura?, resumen] unidos con " "
                   report_after_open.take() (SIEMPRE; solo se usa si id coincide)
                                                  ─► PendingOpenRes + Transition::OpenProject
                                                                     reset_session_resources
                                                                     adopt_opened → FileStatusRes.0 = message
```

- Si falla `Acquire` u `Open` de ese id, `report_after_open = None`: el resumen ya está en los avisos de la lista.
- Con varios archivos, `open_it` es falso: el resumen no va al editor (se cumple la invariante de `report_to_editor`).
- El aviso de solo lectura va PRIMERO porque limita lo que el usuario puede hacer.

**Tests ROJOS:**
1. Unidad, en `projects_ui/tests_import_hilo.rs`: `import_batch([a.fold], true)` → `hasta_terminar` → `open_after_import_if_ready` → respuestas del almacén. Se afirma que `PendingOpen.message` contiene `Se importó una copia de «a.fold»`. Hoy es `None`.
2. Arranque completo, en `app_screen.rs`, con `#[cfg(not(target_arch = "wasm32"))]`. Reutiliza `app_en_proyectos` + `con_arrastre` + `LaunchArgsPlugin` + `FolderSettingsRes::new` (raíz distinta) y un `.fold` en un `tempdir`. Espera con `hasta(&mut app, |a| matches!(screen(a), AppScreen::Editor(_)))`: un bucle de 400 iteraciones con salida por condición, no un `sleep` como sincronización. Afirma `FileStatusRes.0`. Rojo hoy.
3. No fuga: con dos archivos, abrir uno a mano deja `FileStatusRes` sin el resumen.

## P3: texto y tests

- `paint.rs:47`: `ui.horizontal_wrapped(|ui| { colored_label; «Abrir»; «×» })`. «Detalles» sigue debajo.
- En `file_io.rs:1045-1078` desaparece el `format!` actual, con su racha de 22 espacios en la línea 1069. Con `de_escala` se usa el texto aprobado con `{v}×{h}`. Sin `de_escala` (solo fallan las diagonales) hace falta un texto: ver la pregunta 1.
- Test de ajuste, en `tests_avisos.rs`: `paint_projects` en `ctx.run` con `screen_rect` de 400×300 y un aviso de 300 caracteres. Se afirma que todo `Shape::Text` del aviso tiene `visual_bounding_rect().right() <= 400.0`. Rojo hoy porque la etiqueta se extiende.
- Test de jerga y N, sobre el `.cp` a 22,5° de `ningun_aviso_del_import_se_traga`: la nota no contiene `denominador`, `tolerancia`, `ADR-`, `m.c.m.` ni `"  "`, y sí contiene `{v}×{h}` de `ensure_usable_grid(doc.clone())`.
- Hay que actualizar `file_io.rs:1790`: `"no es su rejilla"` pasa a `"no es la suya"`. Las subcadenas `escala` y `sin rejilla` se conservan.

## P4: almacén

- Tests que cambian de significado en `contract.rs`:
  - `save_and_open_roundtrip`: `revision` 2→1 y `modified_at` T0+60 000.
  - `save_and_open_keeps_every_f64_bit`: `revision` 4→1. Ese test ya demuestra que la política de miniatura se aplica con bytes iguales.
  - `store/tests.rs:164` no cambia, porque v2 ≠ v1.
- Escenarios nuevos: `saving_identical_bytes_keeps_revision_and_dates_but_applies_the_thumbnail`, con miniatura borrada antes y presente después, y su inverso `a_real_change_still_advances_the_revision`. Se añaden a `run_all` y a las tres listas `contract_tests!` (`tests/contract_mem.rs`, `tests/contract_std.rs`, `src/store/tests.rs`). OPFS sigue en manual (`client/src/project_store/web.rs:577`).
- Cliente: `volver_sin_cambios_guarda_igualmente_para_regenerar_la_miniatura` pasa a llamarse `volver_sin_cambios_envia_save_con_miniatura`; la afirmación sigue igual. E2E nuevo en `app_screen.rs`: crear, entrar, volver (el primer guardado puede escribir la vista), entrar, volver. `revision` y `modified_at` quedan iguales. Rojo hoy.
- Consumidores: ningún código de producción lee `Saved.meta.revision`. La miniatura de la lista se cachea por `modified_at` (`projects_ui.rs:1543`). Bytes iguales implican documento igual y, por tanto, miniatura igual. El único hueco es una miniatura que faltaba: el guardado con `Skip` del autoguardado ya movió el sello.
- Efecto aceptado: si un `meta.json` quedó atrasado (`cache_stale`), un guardado idéntico ya no lo repara. Se repara con el siguiente cambio real.
- Vuelta atrás: revertir el lote B. `meta.json` no cambia de formato.

## P5: plantilla NSIS

Nuevo cuerpo por extensión en `Section Uninstall` (sustituye las líneas 606-614):

```nsis
ReadRegStr $R7 SHCTX "Software\Classes\.{{ext}}" ""
${If} $R7 == "{{or association.name ext}}"
  ReadRegStr $R6 SHCTX "Software\Classes\.{{ext}}" "{{or association.name ext}}_backup"
  ${If} $R6 == ""
  ${OrIf} $R6 == "{{or association.name ext}}"
    DeleteRegValue SHCTX "Software\Classes\.{{ext}}" ""
  ${Else}
    WriteRegStr SHCTX "Software\Classes\.{{ext}}" "" "$R6"
  ${EndIf}
${ElseIf} $R7 == ""
  DeleteRegValue SHCTX "Software\Classes\.{{ext}}" ""
${EndIf}
DeleteRegKey SHCTX "Software\Classes\\{{or association.name ext}}"
DeleteRegValue SHCTX "Software\Classes\.{{ext}}" "{{or association.name ext}}_backup"
```

ERRATA (archivo, 2026-12-07): el `DeleteRegKey` de la plantilla real lleva DOS barras invertidas antes de `{{` (`\\{{`); con una sola, Handlebars escapa la expresión (así está en `packaging/nsis/installer.nsi`).

`un.onInit` copia las tres líneas de `.onInit` (368-372). `${GetOptions}` ya se usa en `Section Uninstall` (línea 664), así que compila en el desinstalador. Con `$PassiveMode` correcto, `CheckIfAppIsRunning` deja de mostrar el MessageBox en el modo pasivo.

**Guardas [G]** (funciones puras, cada una con su copia mutada):
- `nsis_desasocia_sin_macro`: ninguna línea de código `!insertmacro APP_UNASSOCIATE`, y presentes el `DeleteRegValue … ""` y la lectura del `_backup`.
- `nsis_desinstalador_pasivo`: el bloque `Function un.onInit…FunctionEnd` contiene `${GetOptions} $CMDLINE "/P" $PassiveMode`; la línea de código anterior a `!insertmacro MUI_UNPAGE_CONFIRM` es el `!define … un.SkipIfPassive`, y existe `Function un.SkipIfPassive`.

Las dos fallan contra la plantilla actual.

**Prueba [M] del usuario (puerta de publicación).** Instalador de un `workflow_dispatch` de `release.yml` (no publica). Cada paso se comprueba con `reg query HKCU\Software\Classes\.origami`:
1. Instalar. Se espera `(default)=OrigamiPatterns.Project`.
2. Reinstalar el mismo instalador. El `_backup` envenenado es lo esperado.
3. Desinstalar desde Windows. No queda `(default)` ni `HKCU\Software\Classes\OrigamiPatterns.Project`, y los proyectos y registros siguen intactos.
4. Instalar y ejecutar `uninstall.exe /P` con la app abierta. No aparece confirmación ni MessageBox, la app se cierra y la ventana se cierra sola.
5. Hacer `reg add … /ve /d Otro.Programa`, instalar y desinstalar. Vuelve `Otro.Programa`.

**Vuelta atrás:** no se publica si la prueba falla. Revertir los commits de `installer.nsi`. Reparación manual: `reg delete HKCU\Software\Classes\.origami /ve /f`.

## P6: job de CI

```yaml
  client-trunk-build:
    runs-on: ubuntu-24.04
    timeout-minutes: 60
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
      - name: Liberar disco
        run: sudo rm -rf /usr/local/lib/android /usr/share/dotnet /opt/ghc /usr/local/.ghcup
      - name: Toolchain de rust-toolchain.toml
        run: rustup toolchain install
      - uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0 # v2.9.3
        with:
          key: client-trunk-build
          save-if: ${{ github.ref == 'refs/heads/main' || github.ref == 'refs/heads/staging' || github.event_name == 'workflow_dispatch' }}
      - name: Instalar trunk 0.21.14 (fijado por SHA256)
        run: |
          curl --proto '=https' --tlsv1.2 -sSfL -o /tmp/trunk.tar.gz https://github.com/trunk-rs/trunk/releases/download/v0.21.14/trunk-x86_64-unknown-linux-gnu.tar.gz
          echo "f2b4680cd239693a646a2795e4633c625328d7b2a044fbe749fa3a2fe9e7036b  /tmp/trunk.tar.gz" | sha256sum -c -
          tar -xzf /tmp/trunk.tar.gz -C /tmp && sudo install -m 0755 /tmp/trunk /usr/local/bin/trunk
          trunk --version
      - name: Construir la web
        working-directory: client
        run: trunk build --release --locked
      - name: Comprobar dist/
        working-directory: client/dist
        run: |
          set -euo pipefail
          test -f index.html
          js=(client-*.js); wasm=(client-*_bg.wasm)
          test ${#js[@]} -eq 1 && test -f "${js[0]}" && test ${#wasm[@]} -eq 1 && test -f "${wasm[0]}"
          for f in figure-worker.js figure-worker_bg.wasm figure-worker_loader.js; do test -f "$f"; done
          grep -q "${js[0]}" index.html
```

- SHA256 calculado sobre el asset y coincide con el `.sha256` publicado en la release (2025-05-08).
- `--locked` existe en 0.21.14 (`src/cmd/build.rs`).
- trunk toma wasm-bindgen **0.2.126** de `Cargo.lock` (`find_wasm_bindgen_version`). En `--release` ejecuta wasm-opt **version_123**, su versión por defecto (`tools.rs:111`), porque `index.html` no fija `data-wasm-opt`. Los dos se descargan SIN verificación de suma: es un riesgo residual aceptado.
- **Guardas [G]:**
  - `WF_JOBS_DE_CI` pasa a `[&str; 10]` (+`client-trunk-build`), y el mensaje de `wf_comprueba_nueve_jobs` usa `.len()`.
  - Se renombran `ci_declara_los_nueve_jobs` y `mutacion_…_de_los_nueve`.
  - `wf_comprueba_trunk` exige en el job `sha256sum -c`, la URL con `/v0.21.14/`, `trunk build --release` y los cinco nombres de `dist`. Se prueba con copias mutadas.
- **Coste:** `gh run view <id> --json jobs` (startedAt/completedAt) en la primera ejecución (caché fría) y en la segunda (caché caliente), anotado en `tasks.md`.

## P7: pánico

`client/tests/panic_log.rs` tiene dos tests:
- `hijo_que_entra_en_panico`, con `#[ignore]`. Si existe `PANIC_LOG_DIR`, llama a `init_log_file(LogDirs { state_dir: Some(dir), data_local_dir: None })`, después a `install_panic_hook()` y después a `panic!("sentinela-panic-log")`.
- `el_hook_escribe_el_panico_y_encadena_el_previo`. Lanza `current_exe()` con `--exact hijo_que_entra_en_panico --include-ignored --nocapture` y la variable puesta, y afirma:
  - el hijo NO termina bien;
  - el único `.log` del tempdir contiene `PÁNICO: sentinela-panic-log`, `ubicación: ` con `panic_log.rs` y `traza:`;
  - el stderr del hijo contiene `sentinela-panic-log`, lo que prueba el encadenado.

Probablemente salga verde a la primera. El rojo se fuerza por mutación (quitar el `w.write_all`) y se documenta.

[G] `main_instala_el_hook_tras_abrir_el_registro(src)` sobre `client/src/main.rs`: `install_panic_hook()` aparece después de `init_log_file(` y dentro de su `if … .is_ok() {`, en la rama `cfg(all(not(target_arch = "wasm32"), not(debug_assertions)))`. Se prueba con copias mutadas.

## P9: `.github/dependabot.yml`

```yaml
version: 2
updates:
  - package-ecosystem: "github-actions"
    directory: "/"
    target-branch: "staging"
    schedule:
      interval: "monthly"
    groups:
      acciones:
        patterns:
          - "*"
    commit-message:
      prefix: "ci"
```

[G] `dependabot_solo_github_actions`: un único `package-ecosystem`, que es `github-actions`, con `interval: "monthly"` y `groups:`. Mutaciones: añadir `cargo` o cambiar a `weekly`. Dependabot añade los dos puntos tras `ci` (documentación de `commit-message.prefix`).

## Compatibilidad WASM

| Punto | Compila a wasm32 | Cómo no rompe la web |
|-------|------------------|----------------------|
| P1 | Sí (`legacy_autosave` no lleva cfg) | Función pura. En la web, `current_dir` da `Err` y el comportamiento sigue siendo de escritorio |
| P2 | Sí (`projects_ui.rs`) | Rust puro. El test usa `LaunchArgsPlugin` (nativo) y lleva `#[cfg(not(target_arch = "wasm32"))]` |
| P3 | Sí (`paint.rs`, `file_io.rs`) | egui y `bevy::log::info!` funcionan en wasm (`bevy_log-0.18.1/src/lib.rs:35-46`) |
| P4 | Sí (`project-store` con OPFS) | Lógica pura sobre `Vfs` |
| P5, P6, P9, P7 | No (plantilla, CI, `tests/`) | `logging` ya es `cfg(not(wasm32))` |

## Estrategia de pruebas

| Capa | Qué |
|------|-----|
| Unidad | P1 `legacy_dirs_from` (rojo de compilación, justificado: hoy no existe un punto comprobable); P2 `PendingOpen.message`; P3 ajuste y texto; P4 escenarios de contrato |
| Integración | P2/P4 E2E Bevy en `app_screen.rs`; P7 proceso hijo |
| [G] | P1 (`legacy_dirs` pasa `cfg!(debug_assertions)`), P5 ×2, P6, P7, P9, cada una con su mutación |
| [M] | P5 (puerta), P3 revisión visual de «Detalles», abrir un archivo externo con la v0.1.1 |
| CI | `client-trunk-build` en verde, más `cargo fmt --check` y `clippy -D warnings` de siempre |

## Riesgos

- P5: la sintaxis NSIS solo se valida al empaquetar. Mitigación: el ensayo de `release.yml` y la puerta [M].
- P6: red externa y binarios de trunk sin suma.
- P4: el hueco de `cache_stale` descrito arriba.
- P2+P3: la barra de estado del editor (`ui.rs:697`) también usa `ui.horizontal`, así que el resumen largo saldrá cortado ahí (ver la pregunta 2).

## Decisiones del usuario (2026-12-05)

Resueltas las preguntas abiertas del diseño (todas según la recomendación):

1. P3, caso sin `de_escala` (solo fallan las diagonales): APROBADO el texto «Las diagonales de este patrón no encajan en una rejilla regular (es lo normal con ángulos como 22,5°); la rejilla se queda sin diagonales y puedes cambiarla en el panel Rejilla. El imán a extremos, cruces y puntos medios funciona igual sin rejilla.» (escenario en `specs/pattern-import`).
2. P2: ENTRA en el alcance, en pequeño: la barra de estado del editor (`ui.rs:697`, hoy `ui.horizontal`) muestra el mensaje con `Label::truncate()` (texto recortado al ancho disponible) y el texto completo al pasar el ratón (verificado en `label.rs:71`). Test en ROJO con ancho fijo, como el de P3. Motivo: arreglar que el aviso llegue al editor para que salga cortado reproduciría allí el fallo de la lista.
3. P9: `target-branch: "staging"` (respeta el flujo rama → `staging` → `main`).
4. `ci-pipeline`: el requisito «los 9 jobs con los mismos comandos» se sustituye por REMOVED + ADDED «los jobs de CI con los mismos comandos» (sin número en el nombre; la cifra vive solo en `WF_JOBS_DE_CI`). REMOVED autorizado por el usuario.
