# Informe de verificación: secuencia-plegado-3d, PR 1 (Fase 1)

**Change**: secuencia-plegado-3d · **Alcance**: PR 1 (specs `fold-refinement`, `fold-3d-responsiveness`, `mv-auto-assignment`). `fold-sequence-bench` y `fold-sequence-stages` pertenecen a los PR 2 y 3: **no aplican todavía**.
**Mode**: Strict TDD · **Rama**: `feat/secuencia-plegado-3d` (846716d, staging ya fusionado) · **Artifact store**: hybrid (este archivo + engram)
**Veredicto**: **PASS WITH WARNINGS**

---

## Completitud

| Métrica | Valor |
|---|---|
| Tareas del PR 1 (1.1–4.4) | todas marcadas salvo **4.3** (prueba manual del usuario, no se marca a propósito) y **4.4** (este informe es el verify; faltan notas de versión y PR) |
| Tareas de PR 2 y 3 (5.x en adelante) | fuera de alcance |

## Construcción y pruebas ejecutadas (todas reales, `--profile ci`, `CARGO_TARGET_DIR=F:\cargo-target\origami`)

| Comprobación | Resultado |
|---|---|
| `cargo fmt --all -- --check` | limpio |
| `cargo clippy --workspace --profile ci --all-targets -- -D warnings` | limpio (workspace entero) |
| `engine` (unit + integración) | 710 pasan, 0 fallan, 19 ignoradas |
| `editor-core` | 208 pasan, 0 fallan, 1 ignorada |
| `figure-protocol` | 111 pasan, 0 fallan, 35 ignoradas |
| `formats` | 355 pasan, 0 fallan, 37 ignoradas |
| `client --lib` | 1 839 pasan, 0 fallan, 11 ignoradas |
| `client --test schedules --test panic_log` | 1 + 8 pasan, 0 fallan |
| `border_real_test` (`#[ignore]`, corpus local en `ORIGAMI_FOLD_DIR`) | 2 pasan: GM16, Bookman y grulla 0 avisos de borde; Hu Tao 4 tiras (vértices 1-2, 4-5, 1001-1002, 1004-1005), 0 abanicos, v3 ausente |
| **`trunk build --release --locked`** (4.1) | OK en 5 min 11 s; `dist/` con `figure-worker.js`, `figure-worker_bg.wasm`, `figure-worker_loader.js` |
| Total | **2 232 pruebas pasan, 0 fallan** (+ 2 ignoradas ejecutadas a mano) |

Las ignoradas que NO se ejecutaron aquí (bancos de coste, calibración de `REFINE_STEP_RATIO`, dragón) se ejecutaron en los lotes 1–3 según `apply-progress.md`; no se repitieron.

### Tamaños del dist (web, release) contra el dist anterior (`origami-patterns-asignacion`, 11-dic)

| Archivo | Antes | Ahora | Cambio |
|---|---:|---:|---:|
| `client-*_bg.wasm` | 42 481 257 | 42 658 468 | +177 211 (+0,4 %) |
| `client-*.js` | 130 115 | 130 115 | 0 |
| `figure-worker_bg.wasm` | 1 182 152 | 1 710 727 | **+528 575 (+44,7 %)** (el worker gana el build, `sparse-linalg` y serde) |
| `figure-worker.js` / `_loader.js` / `index.html` | 10 741 / 76 / 2 955 | iguales | 0 |

El servidor de prueba (`python -m http.server 8081`, carpeta `client/dist`) **queda corriendo**: PID **23108** (proceso python que escucha; su lanzador es el 28784). Los de los puertos 8082 y 8083 (copia sin worker y dist anterior) se pararon y se verificó que ya no escuchan. El 8080 que no es mío no se tocó.

---

## Evidencia de navegador (agent-browser 0.45.0, headless, 1600x900; capturas en `scratchpad\lote4\`)

Instrumentación (`--init-script`): `longtask`, latido de 100 ms, envoltorio de `Worker` (creación, `terminate()`, mensajes).

| # | Comprobación | Resultado | Evidencia |
|---|---|---|---|
| 1 | Hu Tao: la pestaña responde | **CUMPLE.** Antes: UNA tarea de 194,2 s (99,6 % bloqueado). Ahora: el build corre en un worker (creado a +0,6 s tras el clic, entrega y `terminate()` a +1,2 s); **tarea larga máxima 96 ms**, 574 tareas (mediana 55 ms, de la física), **0 huecos de latido > 250 ms** durante ~3 min de observación; se orbitó la cámara, se plegó el panel y se pulsó Espacio (11 % a los 6 s). No arranca afinado. Aviso «Se muestra el plegado sin afinar: con este patrón, afinarlo tardaría demasiado.» visible en el panel «Plegado» (`04`, `32`). Marcadores de borde: 8 en el lienzo 2D (2 por cada una de las 4 tiras, a ambos lados, + 1 del vértice con M/V mal) y el texto «4 × En este borde hay una franja demasiado estrecha con los dos pliegues iguales… Cambia uno de los dos pliegues o ensancha la franja.» con «Ver» (`03`, `07`, `71`) | `03`–`07`, `32`, `71` |
| 2 | GM16 y Bookman llegan al 3D, barra al 100 % | **CUMPLE.** GM16: build en worker 2,3 s, 3D a los ~3 s tras el clic con la figura incluida en `Built` (201 kB), barra 4 etapas, 100 % al arrastrarla; tarea larga máx. 114 ms. Bookman: build 0,7 s, 3D a ~1,4 s; el worker de figura termina a los ~38 s (6 etapas aproximadas), barra a 100 % | `12`–`14`, `17`, `18` |
| 3 | Patrón lento: UI viva, «Cancelar» solo calculando, cancelar por clic y por Esc, volver a calcular | **CUMPLE.** Miura de libro 16×16 (`miura16.fold`, generado en el scratchpad): botón «Cancelar calculo (Esc)» en la barra de herramientas y «Calculando el plegado…» en la barra de estado SOLO durante el cálculo (ausente en `21`, `23`, `25`). Clic: worker de build terminado en <1,5 s (a los ~17 s de cálculo). Esc: terminado a los 6,8 s. Los dos `terminate()` fueron al worker de build; el de la figura (id 2) siguió vivo. Tercer cálculo completo: entrega a los 110 s (otra pasada: 271 s, ver riesgos) y se pinta la malla; latido sin huecos y tareas largas máx. 82 ms durante todo el cálculo; el documento sigue «Guardado» | `22`–`26` |
| 4 | El worker de build arranca y se termina al entregar | **CUMPLE.** Primer mensaje `u8:2:0.8` = `Ready` con protocolo 8; segundo = `Built` (127 kB Bookman, 201 kB GM16, 1,15 MB Miura); `terminate()` justo tras entregar en todos los casos | registro de `__ab.workers` |
| 5 | Fallback sin `figure-worker.js` | **CUMPLE.** Copia del dist sin `figure-worker*` en el 8082: el `importScripts` falla, se registra el error y el 3D se abre igualmente por el pool (Bookman: física al 92 % a los 5 s). El panel muestra el texto crudo del error («worker no disponible: el worker falló o no se pudo cargar: Uncaught NetworkError…»), ver SUGERENCIA | `40` |
| 6 | F5 no congela | **PARCIAL.** Hu Tao (vista de física, caso de la tarea 3.6): F5 sin worker nuevo, tarea larga máx. 148 ms. **Pero** en una vista RÍGIDA de un patrón lento (Miura 16×16) F5 produjo UNA tarea de **95,7 s** en el hilo principal (ver defecto W1). | `33`, `37` |
| 7 | Sin errores de consola ni pánicos | **CUMPLE.** `agent-browser errors` vacío y ningún `console.error`, `uncaught` ni `unhandledrejection` propio en todas las pasadas; salvo el fallo esperado del punto 5 | |
| 8 | Grulla y waterbomb como antes | **CUMPLE.** Grulla: 0 marcadores de borde, 3D con física («Plegado aproximado… estirado un 45 %») y figura en etapas (8 de 9 al cierre de la medida), sin tareas largas > 80 ms. Waterbomb 3×3 de generador: 0 marcadores, la pista gobierna (`Complete`), no se muestra aviso de coste ni afinado, «plegado completo» | `50`–`57` |

Observaciones del navegador que NO son regresión (medidas también con el dist anterior):

- Dos tareas largas de **3–4 s** en el hilo principal al aplicar la figura/pista en Bookman (4,15 s + 3,95 s ahora; 3,35 s + 3,35 s con el dist anterior) y en el waterbomb 3×3 (3,25 s ×2). Es la instalación del resultado de la figura, no el build; el umbral del banco aplica a Hu Tao y ahí no aparece.
- Ir 2D → 3D → 2D marca el proyecto «Sin guardar» y pone la diagonal de la rejilla a 0 (GM16 y Hu Tao). Idéntico en el dist anterior (que además llena el lienzo de marcadores naranja).

---

## Matriz de cumplimiento (PR 1)

| Requisito | Escenario | Prueba (ejecutada) | Resultado |
|---|---|---|---|
| fold-refinement: arranca solo si aporta | la pista gobierna | `app::sync_physics_mesh_pista_computing_no_afina` + tabla de `refinement_policy::gate` + navegador (waterbomb 3×3) | COMPLIANT |
| | sin figura y ancla válida | `refinement_policy::decide` (119 s → `Start`); no observado en navegador | COMPLIANT (solo prueba) |
| | ancla no válida | `physics::can_refine_false_sin_ancla`, `decide` (`SkipSilently`) | COMPLIANT |
| fold-refinement: tope de coste | por encima del tope | `decide` (121 s → `SkipCost`), `hu_tao_no_arranca_y_un_recorrido_barato_si`; navegador Hu Tao | COMPLIANT |
| | estimación contra mediciones | `refinement_estimate_*`, `hu_tao_no_arranca…`; calibración `#[ignore]` de los lotes anteriores | PARTIAL (error ≤2× por encima y ≤5× por debajo, no ≤2× como pedía el design; la spec deja el valor al banco) |
| fold-refinement: aviso en español llano | aviso visible | `final_figure_ui::el_aviso_de_coste_solo_sale_si…`, `editor_ui::visible_physics_notices_have_no_jargon…`; navegador Hu Tao | COMPLIANT |
| | sin aviso si gobierna la pista | misma prueba; navegador waterbomb | COMPLIANT |
| fold-refinement: liberar si se pausa | se descarta el modelo | `physics::release_refinement_libera`, `app::la_huella_cambiada_libera_el_afinado` | COMPLIANT |
| | pausa reanudable | `app::el_2d_pausa_el_recorrido` | COMPLIANT |
| fold-refinement: ganancia del waterbomb | waterbomb a 0,00 % | `editor-core/tests/refinement_test.rs` (6 pasan, 16 s) | COMPLIANT |
| fold-3d-responsiveness: la UI responde | Hu Tao en la web | navegador (check 1); no hay prueba automática en navegador | COMPLIANT (manual) |
| | escritorio | `build_task` (pool nativo) por pruebas; no verificado en vivo (no se abre la app de escritorio) | PARTIAL |
| fold-3d-responsiveness: cancelación | cancelar en la web | navegador (check 3), clic y Esc | COMPLIANT |
| | cancelar en escritorio | `build_task::cancel_libera_hueco`, `editor_ui::cancel_button_stops_the_build_and_touches_nothing_else` | COMPLIANT |
| | cancelar sin cálculo | `ui::the_cancel_button_exists_only_while_computing`, `editor_ui::escape_cancels_only_while_computing`; navegador | COMPLIANT |
| fold-3d-responsiveness: resultado cancelado | resultado tardío | `build_task::built_con_job_viejo_no_cambia_modelo` | COMPLIANT |
| fold-3d-responsiveness: sin regresión | mismo resultado | `figure-protocol::build::run_build_*`, ida y vuelta de `BuildOutcome`, `serve_test`; navegador grulla/waterbomb | COMPLIANT |
| mv-auto-assignment: informe honesto | dragón sin aceptar nada; Hu Tao; tope no es «sin solución» | `assign_test`, `protocol_corpus_test`, `mv_assign_test::con_el_tope_agotado…` (preexistentes, pasan) | COMPLIANT |
| | abanico de borde culpable | `culpables_test::un_abanico_roto_del_borde_sale_como_culpable…`, `border_fold::fan_*` | COMPLIANT |
| | tira de borde culpable | `culpables_test::una_tira_rota_del_borde_sale_antes…`, `border_fold::strip_5_1_3_vv_falla`; navegador | COMPLIANT |
| | las tiras de Hu Tao | `border_real_test::hutao_tiene_cuatro_tiras…` + navegador (8 marcadores, 4 textos) | COMPLIANT |
| | borde plegable no se señala | `strip_vm_pliega`, `strip_3_3_5_vv_no_se_acusa`, `fan_45x4_mmm_pliega`, 0 avisos en GM16/Bookman/grulla | COMPLIANT |
| | (cláusula) un defecto de borde no rechaza un patrón con figura | estructural: `run.rs` solo consulta el borde en veredictos sin figura; sin prueba de un patrón con tira rota Y figura | PARTIAL |

**Cumplimiento**: 22 de 25 escenarios COMPLIANT, 3 PARTIAL, 0 FAILING, 0 UNTESTED. Las specs `fold-sequence-bench` y `fold-sequence-stages`: N/A (PR 2 y 3).

## Cumplimiento TDD (Strict)

| Comprobación | Resultado |
|---|---|
| Evidencia ROJO observada | Sí en 1.4, 1.6, 1.8, 1.11, 1.12, 2.0a, 2.0b, 2.2, 3.1–3.6 y 3.8 (textos); `apply-progress.md` la documenta con el fallo concreto |
| Sin ROJO observado | **1.9, 2.1, 3.7 y los marcadores de 3.8**: probadas por mutación (cada mutación rompe pruebas concretas). No se re-ejecutaron las mutaciones; se acepta la evidencia escrita |
| Las pruebas pasan ahora | Sí (tabla de arriba) |
| Pruebas de comportamiento, no de implementación | Sí en lo revisado (tablas de `gate`/`decide`, cuentas diferenciales de consultas a `keep_going`, ida y vuelta de serde) |
| Capa de la prueba | unitarias y de integración nativas; el camino del worker web solo se ve en navegador (esta verificación) |

---

## Coherencia con el design

| Decisión | ¿Seguida? | Notas |
|---|---|---|
| D1 puerta de afinado | Sí | tabla probada con mutación |
| D2 estimación y tope 120 s | Sí, con la constante en **2,5** (design: 2) | calibración: el error ≤2× en los dos sentidos no es alcanzable con ninguna constante |
| D3 build entero en worker, cancelar = `terminate()` | Sí | verificado en navegador |
| D4 borde aparte | Sí | solo en veredictos sin figura; no veta |
| D5 solver rápido (añadida tras 2.0) | Sí | Hu Tao pasa de 194 s a 0,6 s en el worker |
| «Cancelar» junto a «Calculando el plegado…» en la barra de estado | **Desviación** | está solo en la barra de herramientas (con Esc); la barra de estado lo nombra sin botón |

## Juicio de las desviaciones conocidas

1. **«Cancelar» solo en la barra de herramientas**: la spec exige «ofrecerse» mientras dure el cálculo y solo mientras dura; ambas cosas se cumplen y se vieron en pantalla. SUGERENCIA (descubribilidad: el usuario mira la barra de estado; Esc ayuda).
2. **Tareas sin ROJO observado (1.9, 2.1, 3.7, marcadores de 3.8)**: desviación de proceso, no de producto. La mutación demuestra que las pruebas detectan el defecto; una de ellas se endureció al ver que su primera forma no rompía. WARNING de proceso, aceptado.
3. **`rigid_foldability` = `Failed` cuando es demasiado grande para comprobar**: lo acota el error propio `TooLargeToCheck` (prueba `demasiado_grande_sin_certificar_devuelve_error_propio`: ni «0 GDL» ni «rígido») y el texto del cliente dice «demasiado grande». No cambia ningún veredicto de los patrones medidos y cae a física, que es seguro. No lo vi en el navegador (ningún patrón del corpus supera 1 500 pliegues). WARNING: un patrón plegable rígido pero enorme se tratará como «no certificado», sin aviso específico en la barra.
4. **Calibración ≤2× por encima, ≤5× por debajo**: la spec no fija el error («lo fija el banco antes de medir») y Hu Tao queda sobre el tope y el waterbomb bajo él, así que cumple. El riesgo es que se subestime el coste hasta 5×: un patrón cuyo afinado real ronde 600 s podría arrancar. Lo mitiga la red de seguridad `stop_refinement` al superar el tope real. WARNING bajo.
5. **Defectos de borde en un dibujo en bruto con ruido**: las 4 tiras de Hu Tao son geometría real (tramo de 27,7 mm entre vecinos de 332 y 55 mm, pliegues perpendiculares y con la misma M/V) y son útiles: el texto dice qué hacer. El riesgo de falsa alarma por ruido es bajo por construcción: `border_strips` compara con margen relativo (`STRICT_REL`) y exige perpendicularidad dentro de `LOCAL_ANGLE_TOLERANCE`; el ruido hace que NO se acuse, no que se acuse de más. Con la grulla y GM16/Bookman: 0 avisos. No hay un corpus ruidoso para probarlo. Además solo avisan, no vetan.

---

## Defectos y riesgos

**CRITICAL**: ninguno.

**WARNING**
- **[RESUELTO en el Lote 5] W1. F5 en una vista rígida de un patrón lento congela la pestaña.** Reproducción: importar `miura16.fold` (Miura de libro 16×16, generado con `gen_miura.py` del scratchpad), «Simular en 3D», esperar a que el build entregue (110–271 s) y pulsar F5 con la vista rígida (0 % «(rígido)») ya mostrada: una sola tarea larga de **95,7 s** en el hilo principal (hueco de latido de 95 842 ms; en una pasada anterior el cliente del navegador sustituyó la pestaña a los ~90 s). Causa probable (no depurada): la tarea 3.6 solo reutiliza la pista `SolveFailed` en vistas de FÍSICA; una vista rígida sigue entrando por `folded_from_pattern` con `RigidHint::Unknown` y repite `bar_hinge_solve` en el hilo principal. Es el mismo bloqueo que el cambio quiere eliminar por otra puerta. Tras F5 la vista pasó a «Plegado aproximado… estirado un 10 %» (física). Preexistente, pero no cubierto por ningún escenario de las specs.
- **W2. El build del Miura 16×16 es muy variable**: 110 s en una pasada, 271 s en otra (misma máquina; probablemente carga ajena). La UI se mantuvo viva en ambas.
- **[CAUSA MEDIDA en el Lote 5, sin arreglo: enlace de shaders WebGL, ver apply-progress] W3. Tareas largas de 3–4 s al aplicar la figura/pista** (Bookman, waterbomb 3×3) en el hilo principal; preexistentes (el dist anterior: 3,35 s), con ~0,7 s más en Bookman (puede ser ruido). Para Hu Tao no se alcanzaron en la ventana observada.
- (W4 de proceso, desviación 2 de arriba; W5 desviación 3 y 4.)

**SUGGESTION**
- [RESUELTO Lote 5] S1. Cuando el worker no arranca, el panel «Plegado aproximado» muestra el error técnico completo («Failed to execute 'importScripts' on 'WorkerGlobalScope'…»); mejor una frase llana y el detalle en el hover.
- [RESUELTO Lote 5] S2. «Cancelar» también junto a «Calculando el plegado…» (como decía el design).
- [RESUELTO Lote 5: era «Editar patron», no la tecla E] S3. Ir 2D → 3D → 2D deja «Sin guardar» y la diagonal a 0 (preexistente).
- S4. `figure-worker_bg.wasm` crece 45 %: vigilar si el despliegue web lo nota.

## No verificado (para la prueba manual del usuario, 4.3)

Escritorio (UI viva y Cancelar en vivo); el afinado arrancando de verdad en un patrón sin pista (solo probado por pruebas); Hu Tao con la figura completa (el cálculo de la figura no terminó en la ventana); firmas de Windows/macOS; navegadores distintos de Chromium; patrones de más de 1 500 pliegues.

## Veredicto

**PASS WITH WARNINGS.** Todo lo que el PR 1 promete se cumple y está medido: Hu Tao pasa de una tarea de 194 s a un build de 0,6 s en un worker con tareas largas ≤ 96 ms, el build se cancela por clic y por Esc sin tocar el worker de la figura, el fallback funciona y el borde señala las 4 tiras sin falsas alarmas en el corpus. Pendiente decidir W1 (F5 en vistas rígidas lentas) antes o después del PR.


## Actualizacion tras el Lote 5

W1: F5 sobre la vista rigida del Miura 16x16 ya no produce ninguna tarea larga (antes 95,7 s). S1, S2 y S3 resueltos (S3 afectaba tambien al archivo guardado por el autoguardado). W3: causa medida (enlace de shaders WebGL en 2 fotogramas, no codigo propio), pendiente de medir en GPU real; sin arreglo. Detalle y cifras en `apply-progress.md`, Lote 5.

## Nota sobre el escritorio (Lote 6)

Prueba del usuario en el `.exe` de escritorio: la ventana responde y se orbita mientras calcula (sin bloqueo; medido sin ventana, peor fotograma < 100 ms). Esc «no hacía nada» porque Esc y «Cancelar» solo cancelaban la construcción, y en escritorio la de Hu Tao dura 0,66 s: lo largo (recorrido de la física, plegado completo, afinado) llega después, en 3D, y ahí no había cancelación por Esc ni botón en la barra. La prueba web que pasó usaba Miura 16×16 (construcción larga): mismo hueco en las dos plataformas. Arreglado en el Lote 6 (Esc y la barra cancelan lo que el 3D calcula; cifras en `apply-progress.md`). Sigue PARTIAL «cancelar en escritorio» en cuanto a la CPU: la interfaz se libera al instante, pero el hilo de cálculo puede seguir hasta 4,4 s (construcción de Miura 16×16, una SVD densa) o 7,3 s (plegado completo de GenericMan16, una malla de etapa) tras cancelar.
