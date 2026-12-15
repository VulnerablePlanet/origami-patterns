# Apply-progress: correcciones-v0-1-1

Modo: Strict TDD. Backend: openspec. Rama `fix/correcciones-v0-1-1`.

## Lote A (cliente: P1, P2, P3), aplicado

Hechas: A.1 a A.15 y A.17. Pendiente: A.16 [M] (revision visual de «Detalles» y de un aviso largo, en el guion Z.3). Commits (rama `fix/correcciones-v0-1-1`, SIN push): f796264 (P1), 1dd137f (P2 logica), 6de79ea (P2 E2E), 6ff0a1a (P2 barra), 96987c5 (P3a), 6810e9c (P3b/c).

### Tabla TDD

| Tarea | Test | RED observado | GREEN | Mutacion |
|-------|------|---------------|-------|----------|
| A.1/A.2 P1 | `legacy_dirs_from_release_excluye_el_cwd`, `..._desarrollo_incluye_el_cwd_primero`, `..._no_duplica_...` | rojo de COMPILACION (E0425 `legacy_dirs_from` no existe), justificado en tasks.md | 17 passed (`legacy_`) | n/a |
| A.3 P1 [G] | `legacy_dirs_pasa_cfg_debug_assertions_a_la_funcion_pura` | su 1.er fallo fue un bug del TEST (buscaba `"\n}\n"`; el archivo es CRLF); corregido a `"\n}"` | pasa | 2 copias: `cfg!(debug_assertions)`->`true`, y cuerpo que no delega |
| A.4/A.5 P2 | `el_resumen_de_un_archivo_de_arranque_viaja_con_el_proyecto_abierto` | `message.expect("el resumen llega al editor")` sobre `None` | pasa | n/a |
| A.6 P2 | `el_aviso_de_solo_lectura_va_primero_y_el_resumen_se_conserva`; `con_varios_archivos_el_resumen_no_se_filtra_...` | el primero: sin resumen en el mensaje (`expect("conserva el resumen")`); el segundo es verde desde el principio (es la guarda de la invariante, con `report_after_open == None` y `message == None`) | 214 passed (`projects_ui`) | n/a |
| A.7 P2 E2E | `un_archivo_de_arranque_deja_su_resumen_en_la_barra_de_estado_del_editor`, `dos_archivos_de_arranque_se_quedan_en_la_lista_sin_filtrar_nada_al_editor` | como el RED real de la logica ya estaba en GREEN, se observo con una mutacion temporal (`open_it` -> `false`): llega al editor y `FileStatusRes` queda vacio (app_screen.rs:1284); revertida | pasan | la propia mutacion temporal |
| A.8/A.9 P2 barra | `ui::status_bar_tests` (3: largo recortado a 400 px, corto no se corta, tooltip con el texto entero) | el largo pasaba de 400 px; el tooltip no existia (1 texto en vez de >= 2) | 3 passed | n/a |
| A.10/A.11 P3a | `tests_avisos::un_aviso_largo_se_ajusta_...`, `..._con_boton_abrir_cabe_...`, `paint::tests::la_lista_de_avisos_cabe_en_400_px_...` | «el aviso llega a 1770 px de 600» y el de 400 px panic en `paint.rs:849` (con `horizontal` temporal) | 217 passed (`projects_ui`) | RED reproducido revirtiendo `horizontal_wrapped` |
| A.12-A.15 P3b/c | `la_nota_de_sin_rejilla_no_lleva_jerga_...`, `otra_escala_otro_n_en_la_nota`, `la_nota_de_escala_es_el_texto_aprobado_...` (16x16, 8x8, 12x5), `la_nota_de_solo_diagonales_es_el_texto_aprobado`, `un_patron_con_rejilla_inferida_no_lleva_la_nota_...` | con un STUB `String::new()`: «denominador» en el texto de usuario y los textos exactos distintos; el de «rejilla inferida» es verde desde el principio (guarda negativa) | 65 passed (`file_io`) | n/a |

### Comandos y resultados (CARGO_TARGET_DIR=F:\cargo-target\origami, `--profile ci`, `--lib`)

| Comando | Resultado |
|---------|-----------|
| `cargo test -p client --profile ci --lib` con filtros `file_io`, `app_screen`, `projects_ui`, `legacy_autosave`, `launch_args`, `file_drop`, `ui::` | 65, 36, 217, 17, 22, 10 y 263 passed, 0 failed |
| `cargo fmt --all -- --check` | limpio |
| `cargo clippy -p client --profile ci --all-targets -- -D warnings` | limpio (19 s, cache caliente) |

Cada incremental de test tardo entre 20 s y ~1 min. No se ejecuto el workspace entero ni `cargo build`. WASM no compilado en local (lo valida `client-wasm-build` del PR #8).

### Desviaciones y hallazgos

1. **P3a, ancho de la prueba**: a 400 px de VENTANA la barra de herramientas de la lista (~480 px) desborda y egui AMPLIA el `max_rect` del panel (454 px de ancho disponible), asi que el aviso se ajustaba a 454, no a 400. Los dos tests de `paint_projects` usan 600 px de ventana (documentado en el codigo) y la escena de 400 px del spec se prueba con `paint_notices` aislado en `paint::tests` (cumple el escenario «ancho disponible de 400 px»).
2. **P3, causa raiz de los 22 espacios**: el literal tenia una `\` de continuacion de linea que Rust colapsa... y mi primera version del nuevo texto cayo en lo MISMO al generarlo (los `\` se perdieron y quedo una racha de espacios). Se uso `concat!` con literales separados, que no depende de continuaciones. Moraleja: una racha de espacios en un literal Rust es un olor a continuacion mal escrita.
3. **P3, «solo fallan las diagonales»**: con coordenadas racionales los desplazamientos diagonales siempre caen en la retícula de los ejes; no se encontro una fixture realista (salvo desbordar el m.c.m. de dos ejes con denominadores coprimos grandes). Se prueba el texto con la funcion pura (`grid_note_for_user(.., false)`), que es lo que el spec marca [P]. En produccion la rama `!de_escala` con notas no vacias solo ocurre con diagonales.
4. **P3, `otra_escala_otro_n_en_la_nota`**: su primera fixture daba la MISMA rejilla (4x4) que el `.cp`; se cambio a siete pliegues cada 1,2517 (8x4). Se detecto con el `assert_ne` de las dos rejillas antes de darlo por valido.
5. **P3, el `reason` al registro**: se escribe con `info!` (una linea por eje); NO hay test que capture el registro (el spec «el detalle tecnico va al registro» queda cubierto solo por la ausencia de jerga en el texto de usuario). Si se quiere, un test con un `Layer` de captura seria otro frente.
6. **P2, barra de estado**: `Label::truncate()` ocupa TODO el ancho restante, de modo que con un resumen largo la etiqueta «Pluma:» y lo que va detras de ella en la misma fila queda empujado fuera (ya pasaba antes: `horizontal` las extendia fuera igualmente). No se rediseño la fila (fuera de alcance); el texto completo sale al pasar el raton.
7. El tooltip se prueba con eventos de puntero y tiempo simulado de egui (`>= 2` textos con el resumen; en reposo hay exactamente 1). El nº exacto de textos del tooltip (2) depende de egui y no se fija.
8. Normalizacion de finales de linea: el worktree usa `core.autocrlf=true`; los archivos se editaron conservando CRLF/LF segun cada archivo y `cargo fmt` quedo limpio.

### Pendientes / riesgos

- A.16 [M]: revision visual de «Detalles» bajo `horizontal_wrapped` y de un aviso largo (Z.3).
- El job `client-wasm-build` debe validar P2/P3 (`file_io.rs`, `paint.rs`, `ui.rs`, `legacy_autosave.rs` compilan a wasm32; `LaunchArgsPlugin` solo en tests `#[cfg(not(wasm32))]`).
- P1: en debug sigue leyendose el cwd; en release (el instalador) ya no (verificable a mano con un `origami-autosave.origami` en el cwd).

## Lote B (almacen: P4), aplicado

Hechas: B.1 a B.7. Commits (SIN push): ff4e46c (project-store), e4a6f77 (cliente: rename + E2E).

| Tarea | Test | RED observado | GREEN | Mutacion |
|-------|------|---------------|-------|----------|
| B.1/B.2 | `saving_identical_bytes_keeps_revision_and_dates_but_applies_the_thumbnail` | `bytes iguales: la revisión no sube` (left 2, right 1) | `save` sale antes de escribir si `bytes == current` | n/a |
| B.1 | `a_real_change_still_advances_the_revision` | verde desde el principio (guarda de la invariante; cubre tambien un cambio solo de vista) | verde | n/a |
| B.3 | `save_and_open_roundtrip`, `thumbnails_respect_the_size_caps` (4 a 1), `list_never_writes_...`, `persisting_skips_a_meta_whose_origami_changed_in_between` | fallaban al aplicar B.2 (`no pisa el meta.json nuevo`, left 1) por re-guardar el mismo documento | ajustados | n/a |
| B.5 | rename `volver_sin_cambios_envia_save_con_miniatura` | n/a | pasa | n/a |
| B.6 | `abrir_y_volver_sin_cambios_no_toca_la_revision_ni_la_fecha` | con el early-return desactivado temporalmente: `la revision no sube` (left 2, right 1) | pasa con el codigo real | la propia desactivacion temporal (`if false && ...`), revertida |

Comandos (CARGO_TARGET_DIR=F:\cargo-target\origami, `--profile ci`): `-p project-store` completo 218+39+43 passed (cada incremental 19 s); `-p client --lib` filtros `project_session` 163, `projects_ui` 217, `project_store` 64, `app_screen` 38.

Desviaciones y hallazgos:
1. Design/tasks decian que el `revision 4->1` era de `save_and_open_keeps_every_f64_bit`; es de `thumbnails_respect_the_size_caps` (el f64 no cambia: un solo guardado).
2. DOS tests mas cambiaban de significado (no listados en el diseno): `list_never_writes_and_the_rebuilt_meta_is_persisted_apart` y `persisting_skips_a_meta_whose_origami_changed_in_between` re-guardaban `abierto.file.document` (bytes iguales); ahora guardan `rich_document()` para seguir probando un `save` real.
3. En el ciclo del E2E no hace falta distinguir el primer ciclo: se compara el 2.o contra lo que dejo el 1.o.
4. Hueco aceptado documentado en el comentario de `save`: un `meta.json` atrasado (`cache_stale`) no se repara con un guardado idéntico.
5. OPFS (`web.rs:577`) sigue manual; no se toco.

## Lote D (panico: P7), aplicado

Hechas: D.1 a D.4. Commits (SIN push): 45827cc (proceso hijo), b4799fe (guarda de main.rs).

| Tarea | Test | RED observado | GREEN | Mutacion |
|-------|------|---------------|-------|----------|
| D.1 | `el_hook_escribe_el_panico_y_encadena_el_previo` (+ `hijo_que_entra_en_panico`, `#[ignore]`) | verde a la primera (0.73 s), como preveia el diseno | pasa | D.2 |
| D.2 | (mismo) | forzado por mutacion: `w.write_all` comentado en `logging.rs` -> FALLA en `mensaje en el registro` (panic_log.rs:56) | restaurado, pasa | la propia |
| D.3 | `main_instala_el_hook_tras_abrir_el_registro` + `mutacion_el_hook_fuera_de_orden_o_ausente_rompe_la_guarda` | RED real contra un `main.rs` temporal sin el hook: `tras abrir el registro debe ir client::logging::install_panic_hook();` | pasa con el `main.rs` real | 6 copias: quitado, antes del registro, fuera del `if`, `.is_err()`, rama distinta, doble |

Comandos: `cargo test -p client --profile ci --test panic_log` (1 passed, 1 ignored, 26 s compilando); `--lib packaging_guards` 200 passed.

Decisiones: el hijo es el propio ejecutable de tests (sin ventana, sin bandera de produccion nueva); `LogDirs{state_dir: Some(tmp)}` fuerza la ruta en todas las plataformas; se busca el `.log` recursivamente (cuelga de `Origami Patterns/logs`); el hijo lleva `RUST_BACKTRACE=0` porque la traza sale de `force_capture`; el stderr se lee con `output()` (sin hilos ni `sleep`). La guarda de main.rs vive en un submodulo `packaging_guards/panic_hook.rs` (convencion de C).

## Cierre B+D

`cargo fmt --all -- --check` limpio; `cargo clippy -p client --profile ci --all-targets -- -D warnings` limpio; `cargo clippy -p project-store --profile ci --all-targets -- -D warnings` limpio. WASM sin compilar local (P4 es logica pura sobre `Vfs`; lo valida `client-wasm-build`). Tras el rustfmt de project-store se hizo `--amend` del commit ff4e46c (aun sin push).

## Lote C (empaquetado y CI: P5, P6, P9), aplicado (lote previo, intacto)

Hechas: C.1, C.2, C.3, C.4, C.5, C.7, C.8. Pendiente por diseno: C.6 (REMOVED/ADDED de `ci-pipeline`, se aplica al archivar, no es codigo).

### Tabla TDD

| Tarea | Test | RED observado | GREEN | Mutacion |
|-------|------|---------------|-------|----------|
| C.1/C.2 P5a | `nsis_desasocia_sin_macro` | falla: «el desinstalador sigue usando la macro que envenena: `!insertmacro APP_UNASSOCIATE ...`» | pasa tras sustituir la macro por el cuerpo por extension | `mutacion_volver_a_la_macro_o_quitar_una_pieza_...`: macro de vuelta + quitar cada una de 5 piezas (con 2 `DeleteRegValue ""` exigidos) |
| C.1/C.2 P5b | `nsis_desinstalador_pasivo` | falla: «`un.onInit` no contiene `${GetOptions} $CMDLINE "/P" $PassiveMode`» | pasa tras `un.onInit` + `un.SkipIfPassive` + `!define ..._PRE` | `mutacion_quitar_una_pieza_del_modo_pasivo_...`: 6 mutaciones (otra opcion, sin StrCpy, sin define, sin funcion, define tras la pagina, funcion sin Abort) |
| C.4/C.5 P6 | `ci_declara_los_jobs_de_la_lista`, `ci_construye_la_web_con_trunk_fijado_y_comprueba_dist` | «falta el job `client-trunk-build` (hay [9 jobs])» / «el workflow no declara el job» | pasan con el job nuevo | `mutacion_cada_pieza_del_job_de_trunk_rompe_su_guarda` (9 mutaciones) y `mutacion_un_job_borrado_o_sobrante_...` (3) |
| C.7 P9 | `dependabot_solo_github_actions` | «no se pudo leer .github/dependabot.yml» | pasa con el archivo | `mutacion_otro_ecosistema_otra_frecuencia_u_otra_rama_...` (7 mutaciones) |

Los RED de C.4 y C.7 se observaron en UNA misma ejecucion (`packaging_guards`: 191 passed, 7 failed); el de C.1 en otra previa (4 failed). Los fallos de las mutaciones en RED eran «la mutacion no aplica» (esperado: aun no existe lo que se muta). Un fallo REAL descubierto en esa ejecucion: la mutacion que quitaba `DeleteRegValue ... ""` no rompia la guarda porque la linea sale dos veces; se endurecio la guarda (minimo 2 y `${ElseIf} $R7 == ""`) y la mutacion pasa a detectar.

### Comandos y resultados (CARGO_TARGET_DIR=F:\cargo-target\origami)

| Comando | Resultado | Tiempo |
|---------|-----------|--------|
| `cargo test -p client --profile ci nsis_desinstalador` (RED C.1) | 4 failed (esperado) | compilacion en frio 23m16s |
| `cargo test -p client --profile ci packaging_guards` (RED C.4/C.7) | 191 passed, 7 failed (esperado) | 2m10s |
| `cargo test -p client --profile ci packaging_guards` (GREEN) | 198 passed, 0 failed | 2m10s |
| `cargo fmt --all -- --check` | limpio | |
| `cargo clippy -p client --profile ci --all-targets -- -D warnings` | limpio | 2m26s |

No se ejecuto `cargo check --target wasm32` (el lote solo toca `#[cfg(test)]`/plantillas/YAML, nada de produccion). No se lanzo ningun instalador, ni makensis, ni workflow.

### Desviaciones

1. Diseno P5: el cuerpo del `DeleteRegKey` del diseno lleva UNA barra antes de `{{or association.name ext}}`; en Handlebars `\{{` ESCAPA la expresion (la plantilla original ya usa `\\{{`, y hay una guarda que lo vigila). Se uso `\\{{`, como el original. El diseno debe corregirse.
2. C.5: «incluirlo en la puerta que agrega jobs»: `ci.yml` no tiene job agregador; cada job es una comprobacion por si mismo. No hay nada que modificar. Queda a las reglas de proteccion de rama (fuera del repo).
3. Guardas nuevas en submodulos (`nsis_desinstalador.rs`, `dependabot.rs`) en vez de en el archivo principal de 3500 lineas (misma convencion de `nsis_tools.rs`).
4. Se endurecio la guarda de desasociar (ver arriba) mas alla de lo escrito en el diseno.

### Pendientes / riesgos

- Z.2/Z.3: la sintaxis NSIS real (`makensis`) y el guion manual de 5 pasos NO se han ejecutado; es la puerta de publicacion.
- Z.1: medir el coste de `client-trunk-build` (fria y caliente) en el primer CI.
- C.6 al archivar.
- El comentario de `ci.yml` y la ruta `client/dist` del job asumen la configuracion actual de trunk (`index.html` en `client/`, `dist` por defecto); se valida solo en CI.
- La caché fria de `F:\cargo-target\origami` ya esta caliente tras este lote (compilaciones incrementales de ~2 min).
