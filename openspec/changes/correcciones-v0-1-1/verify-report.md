# Verify-report: correcciones-v0-1-1

**Modo**: Strict TDD. **Backend**: openspec. **HEAD**: c67f8c5 (rama `fix/correcciones-v0-1-1`). **Fecha**: 2026-12-06.
**Veredicto**: PASS WITH WARNINGS

## Completitud
Tareas: 54 en total (A 17, B 7, C 8, D 4, P8 1, Cierre 8 = 45 + 9 sub; ver tasks.md). Hechas todas las de codigo. Pendientes ESPERADOS (no son fallos): A.16 [M], P8.1 [USUARIO], Z.1 caliente [CI], Z.3 [USUARIO][M], Z.4 a Z.8; C.6 se aplica al archivar.

## Ejecucion (`--profile ci`, CARGO_TARGET_DIR=F:\cargo-target\origami, sin build)
| Comando | Resultado |
|---|---|
| `-p project-store` | 218 + 39 (contract_mem) + 43 (contract_std) + 2 + 1 passed; 0 failed; 2 ignored (measure_*) |
| `-p client --test panic_log` | 1 passed, 1 ignored (el hijo, por diseno) |
| `-p client --lib packaging_guards` | 200 passed |
| `-p client --lib legacy_autosave` | 17 passed |
| `-p client --lib projects_ui` | 217 passed |
| `-p client --lib file_io` | 65 passed |
| `-p client --lib app_screen` | 37 passed |
| `-p client --lib status_bar_tests` | 3 passed |
| `-p client --lib volver_sin_cambios` | 2 passed |
CI (ejecucion 47620180962): success, 10/10 jobs (engine-test, lint-fmt, lint-clippy, lint-clippy-client, client-test, client-wasm-build, figure-worker-wasm-build, persistence-test, db-migrate, client-trunk-build). Evidencia para fmt, clippy, wasm y trunk. Cobertura: no disponible (no se midio).

## Cumplimiento TDD (strict)
Cada tarea de comportamiento tiene RED real en apply-progress.md: P1 (rojo de compilacion, justificado), P2 (`expect` sobre `None`; E2E por mutacion temporal), P2 barra (excedia 400 px, sin tooltip), P3a (1770 px), P3b/c (stub), P4 (`revision` left 2 right 1, x2), P5/P6/P9 (guardas fallan contra la plantilla/CI previa), P7 (mutacion de `write_all`, y guarda de main.rs contra un main sin hook). Excepciones declaradas y aceptables: invariantes verdes desde el inicio (`a_real_change_still_advances_the_revision`, `con_varios_archivos_...`, `volver_sin_cambios_...` renombrado) y `panic_log` verde a la primera, forzado por mutacion (D.2). Guardas [G] con copias mutadas en C.1, C.4, C.7, D.3, A.3.

## Matriz escenario -> evidencia
Leyenda: OK = test que pasa (arriba). CI/M = evidencia de CI o manual.

### project-store / pattern-import (P4, P1, P3)
| Escenario | Evidencia | R |
|---|---|---|
| guardar dos veces el mismo documento | `project-store/src/contract.rs:475` `saving_identical_bytes_keeps_revision_and_dates_but_applies_the_thumbnail` (en `run_all` y 3 listas `contract_tests!`) | OK |
| un cambio real sube la revision | `contract.rs:515` `a_real_change_still_advances_the_revision` | OK |
| abrir y cerrar sin cambios | `client/src/app_screen.rs:878` `abrir_y_volver_sin_cambios_no_toca_la_revision_ni_la_fecha` | OK |
| miniatura nueva con bytes identicos | mismo test de `contract.rs:475` | OK |
| volver sin cambios sigue enviando Save | `client/src/project_session.rs:2004` `volver_sin_cambios_envia_save_con_miniatura` | OK (OPFS manual) |
| release excluye el cwd / desarrollo lo incluye primero / no se duplica | `legacy_autosave.rs:155,161,167` | OK |
| la funcion de produccion delega con el perfil | `legacy_autosave.rs:185` (+2 copias mutadas) | OK |
| aviso largo con ajuste de linea | `projects_ui/tests_avisos.rs:322,332` (600 px) y `paint.rs:821` (400 px) | OK (desviacion conocida) |
| texto sin jerga ni espacios dobles | `file_io.rs:2171` | OK |
| el detalle tecnico va al registro | solo `info!` en `file_io.rs:1081`; sin test que capture el registro | PARCIAL (WARNING) |
| N coincide / otra escala, otro N | `file_io.rs:2214`, `file_io.rs:2186` | OK |
| solo fallan las diagonales | `file_io.rs:2229` (funcion pura; sin fixture de integracion) | PARCIAL (aceptado, [P]) |
| patron con rejilla inferida | `file_io.rs:2243` | OK |

### desktop-launch (P2)
| Escenario | Evidencia | R |
|---|---|---|
| .origami externo / .cp | tuberia previa de import + `tests_import_hilo.rs:111` y E2E `app_screen.rs:1305` | OK |
| varios archivos en un arranque | `app_screen.rs:1321` | OK |
| el resumen llega a la barra | `app_screen.rs:1305`, `tests_import_hilo.rs:111` (comprueba «Se importó una copia de», no la nota de rejilla en el E2E) | OK/PARCIAL menor |
| resumen largo no se corta sin remedio | `ui.rs` `status_bar_tests` (3 tests, 400 px, tooltip) | OK |
| con varios archivos nada se filtra | `tests_import_hilo.rs:147`, `app_screen.rs:1321` | OK |
| se conserva el aviso de solo lectura | `tests_import_hilo.rs:127` | OK |

### desktop-logging (P7)
| Escenario | Evidencia | R |
|---|---|---|
| panico / la traza queda registrada | `client/tests/panic_log.rs:42` (proceso hijo; afirma mensaje, `ubicacion`, `traza:`) | OK (usa hijo, no `catch_unwind`) |
| el test corre en proceso propio | `--test panic_log` | OK |
| el test detecta un hook roto | mutacion D.2 documentada (no automatizada) | OK por evidencia manual |
| main.rs instala el hook | `packaging_guards/panic_hook.rs:57` + mutaciones `:62` | OK |

### desktop-packaging (P5)
| Escenario | Evidencia | R |
|---|---|---|
| desinstalar con datos presentes / script sin borrados | `packaging_guards.rs:263` `desinstalar_nunca_borra_datos_del_usuario` | OK |
| `.origami` no queda huerfano; `(default)` ajeno se respeta; borra solo valores propios o vacios | `nsis_desinstalador.rs:118` `nsis_desasocia_sin_macro` + mutaciones `:128`; `packaging_guards.rs:343`; comportamiento real = Z.3 pasos 3 y 5 | OK estatico; real PENDIENTE [M] |
| desinstalar con /P; paginas se saltan en pasivo | `nsis_desinstalador.rs:123` + mutaciones `:149`; real = Z.3 paso 4 | OK estatico; PENDIENTE [M] |
| actualizacion pasiva no afectada; interactiva sigue disponible | guardas existentes (200 passed); real = Z.3 | PENDIENTE [M] |
| compilacion NSIS | ensayo release 47614365295 (package-windows verde) | CI |

### ci-pipeline (P6, P9)
| Escenario | Evidencia | R |
|---|---|---|
| PR / push sin PR / sin pull_request_target | guardas de disparadores (`packaging_guards.rs:2048` mutaciones) | OK |
| paridad de comandos | guarda `ci_...` de comandos de `ci.yml` | OK |
| la puerta matematica no compila el cliente | `packaging_guards.rs:2037` | OK |
| un job rojo tumba la puerta | [CI]; ver WARNING 3 | CI parcial |
| lista de jobs = guarda (10), trunk independiente | `packaging_guards.rs:1946`, mutaciones `:2003` | OK |
| trunk fijado por SHA256 | `packaging_guards.rs:1951`, mutaciones `:2015` | OK |
| artefactos web comprobados | job `client-trunk-build` verde en CI 47620180962 | CI |
| falta un artefacto | [CI]: no hay evidencia de un fallo provocado; cubierto solo por la guarda textual del paso de comprobacion | PARCIAL (SUGGESTION) |
| dependabot: existente y acotada / otro ecosistema | `packaging_guards/dependabot.rs:59` y mutaciones `:64`; `.github/dependabot.yml` verificado | OK |
| PR de Dependabot compatible con la guarda de SHA | [CI]: pendiente del primer PR de Dependabot | PENDIENTE (esperado) |

**Resumen**: 47 escenarios (contando 3 de eventos y 7 de CI): 36 con test pasando, 6 con evidencia CI/[M] pendiente o parcial, 3 PARCIAL aceptables, 0 sin ninguna cobertura, 0 fallando.

## Coherencia con la base de `ci-pipeline`
`openspec/specs/ci-pipeline/spec.md`: el requisito «eventos de disparo» existe (linea 9; su escenario PR dice «corren los 9 jobs», linea 16, que el MODIFIED sustituye) y «los 9 jobs con los mismos comandos» existe con ese titulo exacto (linea 28), asi que el REMOVED/ADDED es aplicable sin conflicto. El ADDED conserva los 4 escenarios de paridad/puerta/rojo y anade 3 nuevos. «mantenimiento mensual de las acciones» es nuevo (no existe en la base). Sin otras menciones del numero 9 fuera de esos dos puntos.

## Coherencia con el diseno
Seguido en todo salvo desviaciones ya aceptadas (ver abajo). Archivos del lote en las rutas previstas; guardas nuevas en submodulos (`nsis_desinstalador.rs`, `dependabot.rs`, `panic_hook.rs`), igual que `nsis_tools.rs`.

## Hallazgos
**CRITICAL**: ninguno.

**WARNING**
1. Escenario «el detalle tecnico va al registro» sin test que capture el registro (`client/src/file_io.rs:1081`, `info!`); solo se prueba la ausencia de jerga.
2. Desviaciones conocidas aceptadas, documentar al archivar: escape `\\{{` en `packaging/nsis/installer.nsi` (el diseno decia `\{{`; el diseno es el erroneo y debe corregirse); P3a a 600 px en `paint_projects` y 400 px solo con `paint_notices`; «Pluma:» puede salir de la barra con un resumen largo (decision (a)); hueco `cache_stale` de P4 (comentario en `DirStore::save`); C.5 sin cambios (no hay job agregador, queda a las reglas de rama del repo); test `4->1` movido a `thumbnails_respect_the_size_caps`.
3. Escenario «un job rojo tumba la puerta»: depende de las reglas de proteccion de rama (fuera del repo); sin job agregador no hay forma de comprobarlo en el repo.

**SUGGESTION**
1. D.2 (mutacion que prueba que `panic_log` detecta un hook roto) es manual; documentada pero no automatizada.
2. El spec de «la traza queda registrada» dice `catch_unwind`; la implementacion usa un proceso hijo (mejor aislamiento): ajustar el texto del spec al archivar.
3. «falta un artefacto» y «PR de Dependabot» sin evidencia viva; se vera en el primer PR real.
4. Medir coste del job de trunk en caliente (Z.1): hoy 11m19s/10m23s en frio, el job mas lento.
5. El E2E de arranque no afirma la nota de rejilla, solo «Se importó una copia de».
6. app_screen: 37 tests ahora frente a 36/38 anotados en apply-progress (diferencia de filtro, no regresion).

## Pendientes esperados
A.16 [M], P8.1 [USUARIO], Z.1 caliente, Z.3 (puerta de publicacion: sin el guion NO se publica), Z.4 a Z.8, ensayo release 47621496794 en curso, C.6 al archivar.

## Veredicto
PASS WITH WARNINGS: ningun CRITICAL, todos los tests ejecutados verdes, CI 10/10 verde; queda la puerta manual Z.3 antes de publicar.
