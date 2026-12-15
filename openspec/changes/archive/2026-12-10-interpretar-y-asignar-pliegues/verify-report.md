# Informe de verificación: interpretar-y-asignar-pliegues

Fecha: 2026-12-08 · Rama `feat/asignacion-automatica-y-reparacion` · HEAD de partida `b200023` · Modo: Strict TDD · Persistencia: openspec + engram.

## Veredicto: PASS WITH WARNINGS

Todo lo ejecutable pasa y la implementación cubre todos los requisitos y escenarios de las 5 specs. No hay hallazgos CRITICAL. La única tarea abierta (10.6) lo está SOLO por la parte web de la prueba manual, DIFERIDA por decisión del usuario (2026-12-08: la v0.2.0 se cierra validada solo en escritorio); no cuenta como fallo. La prueba manual en escritorio la hace el usuario y queda fuera de esta verificación.

## 1. Ejecución real (`--profile ci`, `CARGO_TARGET_DIR=F:\cargo-target\origami-verify`, `-j 2`)

| Comando | Resultado |
|---|---|
| `cargo test --workspace --exclude client --profile ci` | 1655 passed, 0 failed, 81 ignored |
| `cargo test -p client --profile ci` | 1749 passed, 0 failed, 12 ignored |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace --all-targets --profile ci -- -D warnings` | exit 0 |
| `cargo check -p client --target wasm32-unknown-unknown --profile ci` | exit 0 (la web compila) |

Total: 3404 passed, 0 failed, 93 ignored. Coincide con la cuenta registrada en apply-progress (1655/0/81 y 1749/0/12).

Los `#[ignore]` del cambio, con `ORIGAMI_FIXTURES=...\scratchpad\fixtures-lote5` (solo `dragon.pdf`); `ORIGAMI_FOLD_DIR` y `CRANE_FOLD` toman sus valores por defecto, que existen en esta máquina (bookman, genericman16, hutao, grulla), así que el corpus corrió completo y no se saltó nada:

| Archivo | Tests | Resultado |
|---|---|---|
| `formats/tests/calibracion_test.rs` | `calibrar_ajuste_a_rejilla`, `comparar_rebanadas_del_sat`, `dragon_contornos_paridad_265`, `dragon_de_punta_a_punta`, `dragon_sin_aceptar_informe`, `hu_tao_veredicto`, `medir_sat_conflictos_reales`, `no_regresion_corpus` | 8 passed (104,6 s) |
| `formats/tests/dragon_interpretar_test.rs` | `medir_dragon_de_punta_a_punta` | 1 passed |
| `formats/tests/dragon_rejilla_test.rs` | `medir_rejilla_con_ruido_del_dragon` | 1 passed |
| `formats/tests/import_dragon_roles_test.rs` | `import_dragon_roles_y_coordenadas` | 1 passed |

Total ignorados del cambio: 11 passed, 0 failed. (El resto de `#[ignore]` del repo son medidas anteriores o ajenas al cambio y no se ejecutaron; `dragon_pdf_test`/`dragon_capas_test` necesitan otras variables y son previos.)

## 2. Evidencia Strict TDD

- `apply-progress.md` trae por lote una sección «Evidencia TDD» (lotes 0 a 11) con RED registrado (RED real o de compilación, y cuando el RED fue de compilación no puro lo dice: p. ej. 5.1) y GREEN posterior.
- Pruebas por mutación registradas por lote, de uno en uno y restaurando con md5/`git diff`: lote 2.x (N1-N4, M1-M3...), lote 4: 26 probados / 24 cazados / 1 equivalente / 1 superviviente declarado (S4); lote 5: 26/26; lote 6: 31/31; lote 7: 15/15; lote 8 y siguientes con 4-8 mutantes por tarea; 11.0c: 4 cazados + 1 equivalente (`floor`, volteo global); 11.5: 7 mutantes.
- Los mutantes supervivientes están declarados (S4 del lote 4 y C5 equivalente; B3 del lote 6 sobrevivió con el primer test y queda anotado en apply-progress, línea 701).

## 3. Matriz spec → test (tests citados en tasks.md/apply-progress; los 213 nombres que existen como `fn` se cruzaron con la salida real: todos los `#[test]` no ignorados figuran como `ok`; los que no, son funciones auxiliares o los `#[ignore]` del apartado 1)

| Spec / escenario | Test(s) que lo cubren | Estado |
|---|---|---|
| crease-roles · dragón por colores | `clasifica_roles_lang`, `detecta_lang_por_paleta_y_maekawa`, `import_dragon_roles_y_coordenadas` (ignore) | pasa |
| crease-roles · M/V real | `mv_real_en_fold_cp_svg_png`, `roles_none_y_mvreal_misma_asignacion` | pasa |
| crease-roles · colores ambiguos | `colores_ambiguos_son_libres`, `nota_no_mv_alimenta_roles_sin_mensaje` | pasa |
| crease-roles · invertir todo | `invertir_todo_es_el_espejo_y_sigue_plegando`, `invertir_todo_una_mutacion`, `invertir_todo_con_capa_bloqueada_no_toca_nada`, `ver_roles_e_invertir_todo` | pasa |
| crease-roles · regla de paridad medida | `dragon_contornos_paridad_265` (ignore) | pasa con fixtures |
| fold-proposals · nada aceptado | `calcular_sin_aceptar_no_cambia_nada`, `propuestas_atadas_al_hash` | pasa |
| fold-proposals · dragón / limpio | `completacion_minima_propone_ese_pliegue`, `ajuste_a_rejilla_una_propuesta`, `patron_limpio_sin_propuestas`, `dragon_sin_aceptar_informe` (ignore) | pasa |
| fold-proposals · aceptar y Ctrl+Z / rechazar | `aceptar_propuesta_y_ctrl_z_identico`, `aceptar_propuesta_una_entrada_de_historia`, `proposal_job_independiente_del_troceo` | pasa |
| mv · una entrada de menú | `una_sola_accion_de_asignar` | pasa |
| mv · dragón resuelto | `dragon_de_punta_a_punta` (ignore), `interpret_estructural_sintetico_solved` | pasa |
| mv · nogood necesario | `bisagras_unsat_global_itera`, `nogood_es_solido_fuerza_bruta`, `nogood_contraejemplo_minimo_traza_incompleta` | pasa |
| mv · referencia sin aceptar | `la_referencia_sin_aceptar_no_participa_y_se_menciona`, `referencia_sin_promover_no_participa` | pasa |
| mv · todo libre sin roles | `roles_none_ruta_de_hoy`, `sin_libres_con_el_tope_agotado_es_demasiado_caro_en_global` | pasa |
| mv · patrones que pliegan / Ctrl+Z | `no_regresion_generados`, `no_regresion_corpus` (ignore), `apply_assignment_unfolded_un_ctrl_z` | pasa |
| mv · reintento con MvReal (3 escenarios) | `sin_reintento_con_mvreal`, `recalcular_ignorando_mvreal`, `boton_recalcular_ignorando_solo_con_mvreal`, `sin_mvreal_reintento_de_estado_plano` | pasa |
| mv · informe, Hu Tao, tope | `informe_localiza_impares_y_clic_centra`, `hu_tao_veredicto` (ignore), `unsatisfiable_y_tope_agotado_por_roles`, `el_tope_de_rondas_no_se_confunde_con_unsatisfiable` | pasa |
| mv · aviso único / wasm | `aviso_unico_de_asignacion`, `cancelar_corta_y_no_aplica`, `las_propuestas_se_buscan_a_rebanadas`, `rebanadas_de_sat_no_cambian_el_veredicto_y_el_tope_corta`; wasm check verde | pasa (web manual diferida) |
| pattern-import · PDF estructural / FOLD con M/V | `roles_paralelos_a_creases`, `el_import_del_cliente_guarda_los_roles` | pasa |
| pattern-import · gris del dragón | `el_gris_neutro_es_auxiliar_y_no_pliega`, `gris_es_referencia_no_se_tira` | pasa |
| pattern-import · `.cp` con auxiliares | `cp_codigo_4_es_referencia` | pasa |
| pattern-import · un aviso | `nota_no_mv_sin_mensaje`, `avisos_de_asignacion` | pasa |
| unfolded · solución | `unfolded_sale_como_flat`, `planarize_unfolded_a_flat` | pasa |
| unfolded · ida y vuelta, v1/v2, antiguo | `ida_y_vuelta_unfolded_conserva_estado_y_rol`, `project_version_1_sin_unfolded`, `project_version_2_con_unfolded`, `json_antiguo_abre_igual`, `version_futura_avisa_no_pliega_en_silencio` | pasa |
| unfolded · exportar FOLD / `.cp` / SVG / PDF | `fold_exporta_unfolded_como_f`, `cp_exporta_unfolded_como_auxiliar`, `svg_y_pdf_exportan_unfolded_en_gris` | pasa |
| unfolded · reimportar | `reimportar_unfolded_vuelve_referencia`, `pdf_propio_reimporta_sin_perder_pliegues_ni_leer_la_leyenda`, `svg_impresion_reimporta_sin_perder_la_montana` | pasa |

Cobertura: todos los escenarios de las 5 specs tienen al menos un test que pasa; los que dependen de fixtures de terceros (dragón, corpus) lo hacen con `#[ignore]` y se ejecutaron con éxito en esta verificación.

## 4. Design (decisiones D1…)

- D5, contrato de `MvAssignJob`: `git diff` frente al merge-base de `engine/src/mv_assign.rs` muestra solo un cambio ADITIVO. `MvAssignJob::new(cp, free, params)` conserva firma y comportamiento, y delega en un `build` privado; la única adición es `pub(crate) new_checking` (comprueba la asignación fijada sin el atajo `NothingFree`). La fase global construye el CP' y llama al mismo `MvAssignJob`. CONFORME.
- Protocolo 7: `figure-protocol/src/lib.rs:84` `PROTOCOL = 7` (6 → 7 es el único cambio de esa línea); `protocol_es_7_y_veredictos_serializan` pasa. CONFORME.
- D6 (veredictos), D4 (topes `SAT_SLICE`=100 en `engine/src/assignment/job.rs:45`, `SAT_CONFLICT_CAP` 100000, `MAX_ROUNDS` 64): coherentes con el código y con la nota de la 11.2. D1/D2 (rol y estado en el documento, `PROJECT_VERSION` 2): cubiertos por los tests de persistencia.

## 5. Tasks

111 tareas `[x]` y 1 `[ ]` (10.6, solo la prueba manual web, diferida por decisión del usuario). Las notas de decisiones son coherentes con el código: PARADA C (ajuste por extremos de trazo, 11.1), Miura con `ceil` (11.0c; test `el_miura_por_defecto_del_dialogo_pliega` pasa), «Invertir todo» como espejo (11.5; `invertir_todo_es_el_espejo_y_sigue_plegando`), `SAT_SLICE` 100 (código y medición `comparar_rebanadas_del_sat` pasa), medición web de la 11.2 (anotada en tasks.md y en engram `sdd/interpretar-y-asignar-pliegues/sat-medicion-web`; el arnés vive fuera del repo, así que no es reproducible desde el repo).

## 6. Hallazgos

### CRITICAL
Ninguno.

### WARNING
- W1. Prueba manual (10.6) no ejecutada: parte web diferida por decisión del usuario; la de escritorio la hace el usuario. Es condición del cierre, no un defecto del código. Evidencia: tasks.md:153.
- W2. Partir los trazos en sus puntos de rejilla (corrección del `ConflictingOverlap` en (28, 32) del dragón) solo lo protege un test `#[ignore]` (`calibrar_ajuste_a_rejilla`); no hay fixture sintético (apply-progress, lote 11: «no hay fixture sintético que reproduzca...»). Hoy pasa (esta verificación), pero la CI normal no lo ejecutaría ante una regresión. Mitigación sugerida: construir un fixture sintético de tres rectas concurrentes.
- W3. Con `SAT_SLICE` 100, la peor rebanada en Hu Tao, GenericMan16 y Bookman sigue en 31-97 ms (igual en nativo y web), por encima de un fotograma de 16 ms; lo domina la re-propagación, no el SAT. En el dragón baja de 48 a 7 ms. Afecta solo a la fluidez de la UI en esos patrones; el cálculo es incremental y cancelable. Evidencia: apply-progress/engram `sat-medicion-web`.

### SUGGESTION
- S1. El mutante S4 del ajuste a rejilla (guarda de «no más impares») sigue sin cazarse (apply-progress, líneas 747 y 775). Es defensa explícita de la spec («sin crear impares») sin construir un ajuste que cambie la paridad; riesgo bajo, declarado.
- S2. `REFERENCE_GLUE_TOLERANCE` (`editor-core/src/proposals.rs:37`, 5e-4) duplica `TOLERANCIA_VERTICES` privada de `formats/src/pdf_import.rs:1279`, porque `editor-core` no depende de `formats` (documentado en el comentario). No hay un test que ate ambos valores; si uno cambia, divergen en silencio. Sugerencia: test de igualdad en un crate que dependa de ambos, o exportar la constante desde un crate común.
- S3. Texto de `TooExpensive` en el cliente (`client/src/mv_assign_ui.rs:655`, tests 1945-1956): con roles y etapa conocida NO habla de «pares de capas» (test lo verifica); solo aparece «N pares de capas» si `stage` es `None` (ruta sin roles, como hoy). Cuando el motor devuelve un `TooHard` de la figura (`client/src/final_figure.rs:259`) dice «una zona de N caras»; ambos coherentes con sus rutas. Riesgo: textos distintos para topes de distinta naturaleza, intencionado.
- S4b. Los PDF exportados ANTES de la 7.6 no llevan la etiqueta de contenido marcado de la leyenda (`pdf.rs:79`, BMC/EMC), de modo que al reimportarlos la leyenda no se reconoce como propia. Es el comportamiento acordado (solo la leyenda propia se descarta, `solo_la_leyenda_propia_se_descarta`), no hay migración posible; documentar en las notas de versión.
- S5. `new_checking` es `pub(crate)` y se añadió al contrato de `MvAssignJob` de forma aditiva; conviene mencionarlo en el diseño (D5) para que quede escrito que `new` no cambia.

## 7. Recomendación

SE PUEDE abrir el PR a staging (no a main) una vez el usuario termine la prueba manual de escritorio. No hay bloqueos de código: fmt, clippy, wasm check y 3404 tests en verde, más los 11 `#[ignore]` del cambio con fixtures. Antes del merge a producción, el usuario debe decidir sobre W2 (fixture sintético) y anotar en las notas de la versión que la validación web quedó diferida (W1).
