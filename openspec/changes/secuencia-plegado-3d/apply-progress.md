# Apply-progress: secuencia-plegado-3d

Modo de artefactos: hybrid (este archivo + engram `sdd/secuencia-plegado-3d/apply-progress`). Strict TDD activo; el lote 1 solo añade una medición `#[ignore]` y no cambia comportamiento, así que no hay ROJO (no se finge).

## Lote 1 (parcial): tareas 1.1, 1.2, 1.3 — medición con PARADA

| Tarea | Estado |
|---|---|
| 1.1 medición nativa | hecha |
| 1.2 medida web de tareas largas | hecha |
| 1.3 PARADA | veredicto escrito abajo; apply se detiene aquí |

### Evidencia TDD

| Tarea | ROJO | VERDE | REFACTOR |
|---|---|---|---|
| 1.1 | n/a (medición `#[ignore]`, sin comportamiento) | compila y corre | `cargo fmt` |
| 1.2 | n/a (medida externa) | n/a | n/a |
| 1.3 | n/a (decisión) | n/a | n/a |

### Desviación de ubicación (1.1)

El banco vive en `figure-protocol/tests/build_cost_bench_test.rs` y no en `engine/tests/`: necesita `formats` (importar FOLD) y `formats` no es dependencia de desarrollo de `engine`. Uso:

```
ORIGAMI_BENCH_FILE=<ruta.fold> [ORIGAMI_BENCH_SKIP_SOLVE=1] \
  cargo test -p figure-protocol --profile ci --test build_cost_bench_test -- --ignored --nocapture
```

La ruta sale del entorno; ningún patrón ajeno entra en el repo. El banco normaliza los objetivos de pliegue al convenio de `planar` (±0,99·π) para que la pista `SolveFailed` se aplique como en `compute_build`; sin eso la sesión repetía `bar_hinge_solve` (Hu Tao: sesión 352 s en vez de 0,12 s).

### Tabla nativa (`--profile ci`, ms; una sola pasada, sin repeticiones)

`resolución` = `bar_hinge_solve` solo (SVD del Gram + Newton; no hay gancho para separarlos). `validación` = `validate_and_solve` completo. `sesión` = `folded_from_pattern_with` con pista. `muestra` = un `step()`. `recorrido` = las 120 muestras. Möller solo corre si `dof=1`; en todos los patrones salvo el 2x2 IDSC el rígido falla (dof≠1), así que Möller NO se midió.

| Patrón | creases | vért. | interiores | resolución | validación | sesión | muestra | recorrido |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 2x2 IDSC (dof=1) | 24 | 16 | 4 | 6,4 | 6,1 | 6,0 | 0,4 | 42,8 |
| 2x2 PC isaac | 70 | 37 | 17 | 3,3 | 2,8 | 7,6 | 1,3 | 137 |
| 3x3 FC miwu | 132 | 64 | 36 | 137 | 139 | 2,8 | 2,4 | 303 |
| 4x4 SC brown | 162 | 82 | 50 | 60 | 57 | 3,9 | 3,6 | 449 |
| 5x5 FC tahir | 434 | 201 | 138 | 7 077 | 10 075 | 18,5 | 17,1 | 2 162 |
| 6x6 SC brown | 578 | 276 | 208 | 2 688 | 5 078 | 27,8 | 25,4 | 3 249 |
| Bookman | 482 | 357 | 329 | 2 674 | 4 986 | 40,5 | 37,4 | 4 231 |
| GenericMan16 | 650 | 551 | 537 | 18 036 | 21 084 | 73 | 67,7 | 7 816 |
| **Hu Tao** | **1 481** | **1 011** | **962** | **235 831** | **242 975** | **121** | **111,5** | **12 736** |
| 12x12 C durei | 4 018 | 1 984 | 1 696 | > 300 000 (no acabó) | — | — | — | — |
| 12x12 PC isaac | 4 813 | 2 373 | 1 913 | > 300 000 (no acabó) | — | — | — | — |
| 15x15 C durei | 8 686 | 4 312 | 3 864 | > 300 000 (no acabó) | — | — | — | — |

Notas: (a) el 2x2 PC y el 2x2 fC salieron de la primera pasada, sin normalizar objetivos (patrones diminutos, sin efecto). 3x3 SC (17/17/25 ms; sesión 25 ms de la primera pasada; muestra 2,3; recorrido 248). El 2x2 fC no tiene interiores. (b) La resolución de Hu Tao (235,8 s) se midió en una pasada previa; la pasada completa usó `ORIGAMI_BENCH_SKIP_SOLVE`. (c) validación − resolución ≈ 2-3 s en 5x5/6x6/Bookman/GM16 y ≈ 7 s en Hu Tao (Kawasaki + Maekawa + local; con ruido de ±1 s). (d) Los tres tableros grandes superan el límite de 300 s en la resolución y no se midieron más allá.

Reparto nativo de Hu Tao: validación 243,0 s (de ellos 235,8 s la resolución) + sesión 0,12 s + recorrido 12,7 s = 255,9 s. La validación es el 95 % del coste del build nativo.

Escalado con el tamaño: la resolución crece mucho más rápido que lineal en pliegues p. Entre 482 y 650 creases (Bookman → GM16) pasa de 2,7 s a 18 s; a 1 481 (Hu Tao) son 236 s; con ~4 000 no acaba en 5 min. El recorrido y la muestra, en cambio, son casi lineales en caras (0,4 → 112 ms por muestra; 43 ms → 12,7 s). Un build cabe en ~2 s hasta ≈ 450-580 pliegues; deja de ser usable (> 20 s sin hilo propio) desde ≈ 650 pliegues, y por encima de ≈ 1 000 pliegues cuesta minutos.

### Medida web (1.2)

Navegador: agent-browser 0.45.0 headless, 1600x900; el servidor 8081 que se dijo servido ya no existía, así que se sirvió `C:\Projects\origami-patterns-asignacion\client\dist` (release, 00:23 del 11-dic, con `figure-worker`, mismo build que el de staging tras PR #15) con `python -m http.server` propio (parado al acabar). Hu Tao se importó por «Importar…» del gestor de proyectos (el `.fold`, no la imagen). Un `PerformanceObserver` de `longtask` y un latido de 100 ms se instalaron con `--init-script` antes de navegar. Una primera pasada se perdió porque el cliente del navegador sustituye la pestaña tras ~90 s sin respuesta; la segunda no emitió ningún comando durante el bloqueo.

Línea de tiempo (ms desde la carga; clic en «Simular en 3D» en t = 24 623):

| Intervalo | Qué | Tareas largas | Bloqueado |
|---|---|---:|---:|
| 24 809 → 218 968 | **el build** (`compute_build`) | **1 sola** | **194,2 s** |
| 219 161 | se crea el worker de la figura (vista 3D ya a la vista) | | |
| 218 969 → 233 134 | recorrido por física (120 muestras) | 120 de 107-146 ms | 14,1 s (igual que el nativo: 12,7 s) |
| 233 134 → 379 294 (fin de lo observado) | refinado NEB en el bucle de fotogramas («Afinando el plegado… pasada 12 de 300», «como mucho 58 min más») | 1 407 de ~100 ms | 145,3 s y sigue |

- Una única tarea de 194 s congela la página entera: sin pintar, sin entrada, y el latido muestra un hueco de 194,3 s. Es lo que el usuario ve como «~200 s».
- 194 s en wasm frente a 243 s de la validación nativa `ci` (razón ≈ 0,8): wasm no es más lento que el nativo en este caso.
- Después del build la página no vuelve a respirar: 1 527 tareas de 100-146 ms con 0,6 ms de hueco medio entre ellas, latido mediano de 205 ms (≈ 5 Hz). No es un congelamiento, pero la UI queda a un fotograma cada 0,2 s mientras dure el refinado (hasta una hora según el propio aviso).
- Antes del clic solo hay arranque: tareas de 340, 500 y 3 572 ms (carga wasm) y dos de ~100 ms.
- Total en la ventana observada (24,6 → 379,4 s = 354,8 s): bloqueado 353,5 s (99,6 %): build 194,2 s (54,9 %), recorrido 14,1 s (4,0 %), refinado 145,3 s (41,1 %).

### 1.3 Veredicto (PARADA)

**El build DOMINA el bloqueo**: en la ventana observada es el 54,9 % del tiempo bloqueado, el 93 % hasta que aparece el 3D (194,2 de 208,3 s), y es el ÚNICO tramo con la página completamente muerta. D3 (sacar el build del hilo principal) queda confirmado y no hace falta revisarlo. Dentro del build manda `bar_hinge_solve` (236 de 243 s nativos, 97 %); el montaje de la sesión es despreciable (0,12 s) cuando la pista `SolveFailed` se aplica.

Pero lo que hay que decir al diseño:

1. La cuota del build bajaría por debajo de la mitad si se observara más: el refinado en el bucle de fotogramas bloquea el 100 % del tiempo a ~100 ms por tarea y puede durar hasta 58 min. Sacar solo el build deja la UI a 5 Hz. Las tareas 1.4-1.9 (política de refinado: no afinar si el coste estimado pasa del tope de 120 s) y 1.11-1.12 (ritmo por pasos, 12 ms) no son opcionales: son la mitad del problema.
2. Un paso (una muestra) cuesta 111 ms en Hu Tao, ya por encima del presupuesto de 12 ms. El plan de 1.11 (paso = una integración, 1/8 de muestra ≈ 14 ms) acerca el paso al presupuesto, pero el refinado NEB tiene su propio paso de ~100 ms que hay que acotar o mover al worker de build.
3. En Hu Tao el rígido no se resuelve (dof=0) y las 236 s se gastan para llegar a un fallo: el coste va con p y no con el resultado. Vale la pena que el diseño valore un atajo previo (p. ej. descartar por `rigid_blocking_vertices`) o, al menos, que el aviso de la cancelación (3.5) salga a los pocos segundos.
4. El gancho de cancelación (2.1) debe consultar `keep_going` dentro del Newton y de la SVD: una sola SVD de 1432² es una porción grande de los 236 s.

Apply se detuvo aquí; el lote siguiente (1.4-1.13) está abajo.

### Archivos

| Archivo | Acción |
|---|---|
| `figure-protocol/tests/build_cost_bench_test.rs` | creado (`#[ignore]`) |
| `openspec/changes/secuencia-plegado-3d/apply-progress.md` | creado |
| `openspec/changes/secuencia-plegado-3d/tasks.md` | 1.1, 1.2, 1.3 marcadas |


## Lote 1 (resto): tareas 1.4 a 1.13 — afinar solo si aporta, tope con aviso, calibración y ritmo

Estado: LOTE 1 COMPLETO (1.1-1.13). Rama `feat/secuencia-plegado-3d`. No se ha empezado la 2.0.

### Commits

| # | Commit | Tareas |
|---|---|---|
| 2 | `d37fb98` feat(engine): can_refine, estimación, parada y liberación del afinado | 1.4, 1.5 |
| 3 | `1e94a9f` feat(client): el afinado solo arranca si aporta y cabe en el tope de coste | 1.6-1.9 |
| 4 | `db6e105` test(engine): calibra REFINE_STEP_RATIO con el waterbomb de 2x2 a 6x6 | 1.10 |
| 5 | `a236ce9` perf(engine,client): un paso del recorrido es una integración y el ritmo se acota por tiempo | 1.11, 1.12 |
| 6 | (cierre) fix del test de `physics_test.rs`, tareas marcadas y este informe | 1.13 |

### Evidencia TDD

| Tarea | ROJO observado | VERDE | REFACTOR |
|---|---|---|---|
| 1.4/1.5 | los 6 tests no compilaban (`can_refine`, `refinement_estimate`, `stop_refinement`, `release_refinement`, `REFINE_STEP_RATIO` inexistentes); no se simuló ROJO por aserción | 15/15 en `physics::tests` | `begin_refinement` y `can_refine` comparten `refinement_plan` (una sola comprobación); `refinement_test.rs` 6/6 (0,00 % del waterbomb conservado); test nuevo en `editor-core/tests/refinement_test.rs` para el caso positivo de `can_refine` |
| 1.6/1.7 | stubs que devolvían `Wait`: 3 de 4 tests fallaron por la aserción correcta (`pista completa: Wait != Never`, `sin ancla: Wait != SkipSilently`, `Hu Tao: Wait != SkipCost`) | 4/4 | Mutación: cambiar el `else Gate::Wait` final por `Allowed` hace fallar `la_puerta_sigue_la_tabla_de_d1` («reposo»); restaurado |
| 1.8 | ROJO por compilación (`refinement_tried` ya no existía tras añadir `refine_decision`); luego un test falló por mi propio orden (el trabajo de Hu Tao se fijaba tras decidir) y se corrigió el TEST | 5/5 en `app::refinement_gate_tests` | `sync_physics_mesh` a 7 parámetros (`EditorModeRes`, `Built3dRes`) |
| 1.9 | NO se observó ROJO por separado (test e implementación en la misma edición) | 1/1 + 14 de `final_figure_ui` | `fold_panel` a 15 parámetros |
| 1.10 | `#[ignore]`; primera tanda con la constante 2 falló (2×2: 0,19) y dio la tabla de abajo | tercera tanda con 2,5: pasa | doc de la constante con la tabla |
| 1.11 | `un_paso_no_completa_una_muestra` falló por la aserción correcta («tras 1 paso(s) la muestra sigue a medias», 2 != 1); `recorrido_por_step_igual_precompute_trajectory` falló en el recuento de pasos (6 != 48) pero las imágenes ya eran iguales: es red de seguridad, no ROJO | 17/17 `physics::` | `build_next_sample` → `build_next_step` |
| 1.12 | NO se observó ROJO por aserción (el test usa `MAX_DEFERRABLE_STEPS`, inexistente: ROJO por compilación) | 11/11 `physics_pacing` | docs del módulo actualizados |

### Calibración de `REFINE_STEP_RATIO` (waterbomb, `ci`, una pasada por patrón)

Constante final: **2,5** (diseño: 2). El error ≤ 2× en los dos sentidos NO es alcanzable con ninguna constante: el afinado para tras 79 pasadas o llega a 299 y la estimación cuenta 300. Con la constante 2 (tanda 1): estimado/real 0,19; 1,15; 0,32; 0,36; 1,23. Tanda final (2,5):

| patrón | recorrido (s) | estimado (s) | real (s) | pasadas | estimado/real |
|---|---:|---:|---:|---:|---:|
| 2×2 | 0,048 | 4,4 | 18,2 | 299 | 0,24 |
| 3×3 | 0,168 | 15,5 | 11,1 | 79 | 1,39 |
| 4×4 | 0,301 | 27,8 | 73,4 | 299 | 0,38 |
| 5×5 | 0,547 | 50,5 | 30,3 | 79 | 1,66 |
| 6×6 | 0,785 | 72,3 | 43,4 | 79 | 1,67 |

Ninguno sobrestima más de 2×; el peor subestima 4,2× (la red de seguridad del cliente cubre ese lado). El tiempo de pared va con ruido de hasta 2× entre tandas (recorrido del 5×5: 0,29 s y 0,55 s). Con esta constante y los trabajos medidos: Hu Tao (12,7 s) estima ~1 560 s, GenericMan16 (7,8 s) ~960 s, Bookman (4,2 s) ~520 s: los tres SkipCost; el waterbomb 4×4 Start. Test del policy `hu_tao_no_arranca_y_un_recorrido_barato_si` con esas magnitudes.

### Coste de UN paso (bench `build_cost_bench_test`, `ORIGAMI_BENCH_ONLY_STEPS=1`)

| Patrón | creases | antes (un paso = una muestra) | ahora (un paso = una integración) | n pasos |
|---|---:|---:|---:|---:|
| Hu Tao | 1 481 | 111,5 ms | media 11,8; mediana 13,0; p95 14,3; máx 20,1 | 960 (120 × 8) |
| GenericMan16 | 650 | 67,7 ms | media 6,2; mediana 5,3; p95 8,4; máx 12,8 | 960 |
| Bookman | 482 | 37,4 ms | media 2,9; mediana 2,9; p95 3,2; máx 4,5 | 960 |

960 = 120 muestras × 8 integraciones: el paso es una integración. El recorrido entero de Hu Tao baja de 12,7 a 11,3 s (mismo trabajo). **Hu Tao sigue en el umbral:** un paso de ~12-14 ms con un presupuesto de 12 ms (se da al menos uno por fotograma). No se rediseñó; decide si el recorrido va al worker.

### Cierre (1.13)

- `cargo fmt --all -- --check`: limpio. `cargo clippy -p engine -p client -p editor-core -p figure-protocol --profile ci --all-targets -- -D warnings`: limpio.
- Tests (`--profile ci`, `--no-fail-fast`): engine + editor-core + figure-protocol 990 pasan, 0 fallan, 44 ignorados; client `--lib` 1 810 pasan, 11 ignorados; `--test schedules --test panic_log` 9 pasan. `cargo check --target wasm32-unknown-unknown` para `client` y `figure-worker`: bien.
- `refinement_test.rs`: 6/6, waterbomb 2×2 y 3×3 a 0,00 % de extremo.

### Desviaciones

1. **Test existente cambiado** (`engine/tests/physics_test.rs::the_trajectory_finishes_itself_through_the_viewers_own_loop`): reproducía el bucle del visor con 8 pasos por frame y esperaba ≤ 20 frames; con un paso = una integración son 120 frames. Pasa a 64 pasos por frame (el nuevo tope del trabajo aplazable), mismos ~15 frames. Cambia porque la especificación cambia el ritmo.
2. **Test existente cambiado** (`client/src/physics_pacing.rs::at_least_one_step_and_never_more_than_eight`): exigía 8 como tope también con trabajo aplazable; ahora 8 al animar y 64 aplazable (renombrado `..._the_cap`).
3. **Error ≤ 2× no cumplido** en 1.10 (ver calibración): se exige ≤ 2× por exceso y ≤ 5× por defecto, y los waterbomb bajo el tope.
4. `gate(figure, shows_document)` recibe `&FinalFigureRes` y `decide(gate, can_refine, estimate)` recibe cierres perezosos (con la puerta cerrada no se paga `can_refine`, que reconstruye el estado plegado). `PhysicsView` sustituye `refinement_tried` por `refine_decision` y añade `build_work`, `refine_work`, `refine_pass_seen`, `fingerprint`.
5. Red de seguridad: se mira al CAMBIAR de pasada (`status.pass`), como pide el diseño; el tiempo de trabajo del afinado se mide por fotograma.
6. `can_refine` devuelve `false` con el recorrido a medias, y `refinement_estimate` da `None` (el diseño no lo decía).
7. El banco de Hu Tao admite `ORIGAMI_BENCH_ONLY_STEPS=1` (salta resolución y validación; pista `SolveFailed`).
8. La tarea 1.5 decía `REFINE_STEP_RATIO`=2; queda en 2,5.

### Archivos (este lote)

| Archivo | Acción |
|---|---|
| `engine/src/physics.rs` | `can_refine`, `refinement_plan`, `refinement_estimate`, `stop_refinement`, `release_refinement`, `REFINE_STEP_RATIO`; `build_next_step` (paso = integración); tests |
| `engine/tests/physics_test.rs` | un test ajustado a 64 pasos por frame |
| `editor-core/tests/refinement_test.rs` | test de `can_refine` con waterbomb |
| `editor-core/tests/refinement_calibration_test.rs` | creado (`#[ignore]`) |
| `client/src/refinement_policy.rs`, `lib.rs` | creado |
| `client/src/app.rs` | `PhysicsView`, `sync_physics_mesh` (7 parámetros), tests |
| `client/src/final_figure_ui.rs` | aviso de coste |
| `client/src/physics_pacing.rs` | 64 pasos aplazables |
| `figure-protocol/tests/build_cost_bench_test.rs` | mide cada paso |
