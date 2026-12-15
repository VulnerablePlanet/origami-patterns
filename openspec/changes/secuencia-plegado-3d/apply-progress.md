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

## Lote 2 (solo la tarea 2.0): reparto del coste del solver rígido y prueba de álgebra dispersa

Estado: 2.0 HECHA; PARADA para que decida el orquestador. El solver de producción NO ha cambiado: todo está en `engine/src/bar_hinge_cost_bench.rs` (`#[cfg(test)]`, pruebas `#[ignore]`). Tiempos en ms, `--profile ci`, una pasada; con otros trabajos en marcha el ruido llega a 3×.

### Qué se gasta (solver de hoy)

| patrón | J | no nulos | iter. Newton / paro | restricciones | J (diferencias) | QR densa | SVD de reserva | Gram | SVD del Gram | GDL |
|---|---|---:|---|---:|---:|---:|---:|---:|---:|---:|
| Hu Tao | 2886×1432 | 0,20 % | 50 / límite | ~190 (a) | ~590 (a) | ~240 000 | 0 | 770 | 17 000-30 000 | 0 |
| GM16 | 1611×636 | — | 44 / tol | 50 | 173 | 21 651 | 0 | 86 | 1 301 | 0 |
| dragón | 852×677 | — | 43 / tol | 32 | 105 | 9 468 | 0 | 54 | 1 575 | 0 |
| Bookman | 987×454 | — | 37 / tol | 21 | 73 | 4 985 | 0 | 31 | 402 | 0 |
| 6×6 | 624×510 | — | 50 / límite | 24 | 81 | 4 786 | 0 | 21 | 517 | 0 |
| 5×5 | 414×322 | 1,27 % | 50 / límite | 12 | 37 | 1 175 | 7 690 | 6 | 121 | 6 |
| Miura de libro 16×16 | 675×480 | — | 38 / tol | 17 | 59 | 3 614 | 2 165 | 22 | 501 | 1 |
| Miura de libro 12×12 | 363×264 | — | 32 / tol | 3 | 13 | 275 | 121 | 2 | 42 | 1 |
| 4×4 | 150×130 | 3,32 % | 50 / límite | 2 | 7 | 55 | 0 | 0 | 5 | 0 |
| grulla | 132×102 | 3,97 % | 16 / tol | 1 | 2 | 11 | 19 | 0 | 2 | 1 |

(a) Escalado desde 4 iteraciones medidas (15 y 47 ms); la QR total es el Newton medido (240,8 s).

- **Hipótesis (la SVD de reserva domina) REFUTADA** en Hu Tao, GM16, Bookman, 6×6 y el dragón: J tiene rango completo por columnas (σ_min ~1e-2) y TODOS los pasos van por la QR. Lo caro es la QR densa con pivotes (2,4-7 s por iteración en Hu Tao) sobre una J con un 0,2 % de no nulos. La SVD de reserva solo manda en el 5×5 y aparece en la cola de los Miura.
- En los patrones con «vuelve a la cruda» el Newton entero se TIRA: la semilla se aplana (Bookman en la iteración 24 de 37, GM16 31/44, dragón 30/43, Hu Tao 42/50) o pasa de π/2 (6×6), y el rango se mira en la semilla cruda.
- Hueco espectral en `RANK_TOL`=1e-6: amplio. GDL 0: σ menor 7,5e-3 a 2,2e-2. Núcleos: ≤ 2e-8. Única excepción del corpus: el 3×3_FC tiene un σ de 7,1e-6.
- `multi_dof` cuesta 0,1 ms en el 5×5 (lo rechaza su puerta).
- Validaciones locales (Kawasaki, Maekawa, plano-plegabilidad): 4 ms en Hu Tao, 182 ms en el 15×15. No pesan.

### Prototipos

`Cholesky` = quitar columnas nulas, partir en componentes, J dispersa, Cholesky dispersa de JᵀJ con refinamiento, solo si la Cholesky de `JᵀJ − RANK_TOL²·I` certifica rango completo; si no, el paso de HOY. GDL 0 con ese mismo certificado. `QR` = igual con QR dispersa. `Núcleo` = sin certificado, mínima norma dispersa quitando el núcleo. Newton + rango, en ms:

| patrón | hoy | Cholesky | QR dispersa | Núcleo | SVD densa de faer |
|---|---:|---:|---:|---:|---:|
| Hu Tao | 271 103 | **392** | 460 | 242 | 272 231 |
| GM16 | 22 854 | **2 175** | 367 | 152 | 25 355 |
| dragón | 11 439 | **1 107** | 230 | 256 | 22 234 |
| Bookman | 5 625 | **547** | 205 | 163 | 8 241 |
| 6×6 | 5 296 | **139** | 132 | 93 | 11 808 |
| 5×5 | 7 798 | 7 558 (cae en la de hoy) | 9 569 | 277 (GDL 10, no 6) | 3 788 |
| 12×12_C (5088×3730) | no acaba | cae en la de hoy: no acaba | no acaba | 5 793, GDL 6 | — |
| 12×12_PC (5739×4353) | no acaba | cae en la de hoy: no acaba | PANIC | 7 143, GDL 4 | — |
| 15×15_C (11592×8238) | no acaba | **3 379, GDL 2** | — | 3 261, GDL 2 | — |

- Memoria que hoy pediría la J densa + el Gram: 33 + 16 MB Hu Tao, 152 + 111 MB 12×12_C, 764 + 543 MB 15×15. Con la dispersa, el pico de memoria del proceso es 9, 16 y 20 MB.
- Extrapolación de HOY (coste ∝ m·n², desde Hu Tao para la QR y desde el 5×5 para la SVD): 12×12 ~1 min de QR y ~4 min de SVD por iteración, o sea unas 4 h; 15×15 más de 40 h. Es una estimación, no una medida.
- **La QR dispersa de faer 0.24.4 hace PANIC** en el 12×12_PC (`sparse/linalg/qr.rs:789`, bloque con valores singulares exactamente nulos). En wasm un panic mata la app: descartada. La Cholesky devuelve `Err`.
- `cargo check --target wasm32-unknown-unknown -p engine --profile ci`: pasa tal como está y con `sparse-linalg` en `[dependencies]` (probado y revertido); no entra `rayon` y `Cargo.lock` no cambia. Es compilación, no ejecución en el navegador.

### Equivalencia con el solver de hoy

Cada caso se compara con una copia de `bar_hinge_solve` que se comprueba idéntica bit a bit al solver (patrones de menos de 500 creases). IGUAL = mismo error, mismos GDL y fotogramas a menos de 1e-6. El CONTROL es el solver de hoy con la semilla y el arranque de la continuación movidos 1e-15.

556 casos de hasta 250 creases (453 con trayectoria de 1 GDL; generadores a su ángulo, ±π y ±0,99π, Miura de libro, fixtures, dataset 200×2, FOLD pequeños):

| método | iguales | distintos | cambia el veredicto (GDL) |
|---|---:|---:|---|
| CONTROL (el de hoy + 1e-15) | 545 | 11 | 2×2_IDSC 1 → 2 |
| **Cholesky** | **554** | **2** | ninguno |
| QR dispersa | 551 | 5 | ninguno |
| SVD de faer | 546 | 10 | ninguno |
| COD | 542 | 14 | 2×2_IDSC 1 → 2, Miura de libro 8×8 7 → 1 |
| Núcleo | 542 | 14 | los mismos que COD |

- Las 2 diferencias de Cholesky son el Miura de libro 4×4 (a su ángulo y a 0,99π), misma conductora y mismos GDL; nacen en la CONTINUACIÓN, donde J es singular y el paso de hoy ya es ruido (la QR y el control difieren 2,0e-3 en el mismo caso; Cholesky 1,1e-2).
- 1 GDL por encima del corte de tamaño: Miura de libro 14×14 (364 pliegues) y 16×16 (480), 6 casos comparados solo hasta el rango: Cholesky da la semilla, los GDL y el núcleo IDÉNTICOS (diferencia 0). 12×12: igual con π; con 0,99π difiere 9,0e-3 en la continuación (control 1,5e-2).
- Miura de libro 20×20 (3 casos): mismos 19 GDL que hoy; la semilla final difiere 2,1e-4 (control 2,9e-6).
- Grandes con GDL 0 (Hu Tao, GM16, dragón, Bookman, 6×6) y 5×5: mismo veredicto.
- Un mismo paso con la misma J y con certificado (hasta 700 pliegues): Cholesky difiere de la QR de hoy ≤ 1e-7 (≤ 7e-11 salvo el 3×3_FC y una estrella); la QR dispersa ≤ 1e-7.
- Variante Núcleo DESCARTADA: en el Miura de libro 14×14 y 16×16 cambia 1 GDL por 13 y 15, y en el 5×5 6 por 10.

### Hallazgos aparte (solver de hoy, no tocados)

- El 2×2_IDSC está en el filo: 1e-15 en la semilla lo pasa de 1 a 2 GDL.
- Un Miura es un mecanismo de 1 GDL, pero hoy el de libro da 7 GDL en el 8×8 y 19 en el 20×20: la semilla acaba con amplitud válida en un punto con núcleo grande.
- En patrones con 1 GDL lo que manda no es esto, sino `second_order_branch` y la continuación (12×12: 12 s y 24 s; grulla ~0,8 s en total). La propuesta no los acelera.

### Propuesta (para decidir, NO aplicada)

Con 300 pliegues o más, usar en la proyección de la semilla y en el rango la ruta Cholesky; con menos, el código de hoy sin tocar (bit a bit). Sin certificado, el paso y la SVD de hoy. `second_order_branch`, el núcleo de 1 GDL y la continuación siguen con el álgebra de hoy.

- Toca `engine/src/bar_hinge.rs` (bucle de la semilla y cálculo del rango) y `engine/Cargo.toml` (`sparse-linalg` de faer en producción; ninguna crate nueva).
- Ganancia: Hu Tao ~4,5 min → ~0,4 s; GM16 ~23 s → ~2,2 s; dragón ~11 s → ~1,1 s; 15×15 → ~3,4 s.
- NO arregla los 12×12 ni el 5×5 (J con núcleo de verdad): siguen cayendo en el paso denso. Ahí hace falta cortar por tamaño o memoria, o aceptar otro recuento de GDL (Núcleo: ~6-7 s).
- Riesgo: si la semilla NO vuelve a la cruda y hay GDL ≥ 2, la semilla final no es bit a bit la de hoy y el número de GDL podría cambiar en un patrón no probado. El corte de 300 sale de este corpus.
- Parar antes el Newton al aplanarse la semilla no hace falta con esta ruta y sí podría cambiar resultados: no se propone.
- 2.1 (cancelación) sigue haciendo falta: 12×12, 5×5 y la rama/continuación.

### Comprobación pendiente de la 1.9 (mutación)

`refinement_cost_notice` mutada para devolver siempre `None`: `el_aviso_de_coste_solo_sale_si_se_descarto_por_caro_y_no_manda_la_pista` FALLA por la aserción correcta (`left: None`, `right: Some("Se muestra el plegado sin afinar…")`). Revertida; `client/` sin cambios. La mutación contraria (avisar siempre) no se probó.

### Archivos (2.0)

| Archivo | Acción |
|---|---|
| `engine/src/bar_hinge_cost_bench.rs` | creado (banco y prototipos, `#[ignore]`) |
| `engine/src/bar_hinge.rs` | declara el módulo con `#[cfg(test)]`; nada más |
| `engine/Cargo.toml` | `faer` con `sparse-linalg` solo en `[dev-dependencies]` |
| `figure-protocol/tests/build_cost_bench_test.rs` | `vuelca_el_corpus_del_rigido` y `miura_de_libro` |

## Lote 2 (tareas 2.0a, 2.0b, 2.0c, 2.1, 2.2, 2.3, 2.4): HECHO

Rama `feat/secuencia-plegado-3d`. Cada tarea, un commit, subido.

### Evidencia TDD (ROJO observado → VERDE)

| Tarea | Prueba | ROJO observado | VERDE |
|---|---|---|---|
| 2.0a | `cholesky_da_el_mismo_paso_que_la_qr_en_rango_completo` | no compila: `FastRoute` no existe | dif relativa < 1e-7 |
| 2.0a | `cholesky_no_certifica_rango_deficiente` | no compila: falta `FastRoute::dof` | en el plano `step` y `dof` dan `None`; rígido: `Some(0)` |
| 2.0a | `por_debajo_de_300_no_se_usa_la_ruta_rapida` | no compila: faltan `SolverRoute`, `bar_hinge_solve_route` | 0 usos con 4×4, bit a bit con `Dense`; con `fast_min_folds: 0` entra (ROJO por campo inexistente) |
| 2.0a | `mismo_veredicto_y_gdl_en_un_patron_propio_de_mas_de_300_pliegues` | pasó al primer intento; MUTADA (`dof` devuelve `Some(0)` si no certifica) → FALLA `left: 1, right: 0`; revertida | Miura de libro 14×14 (364 pliegues): 1 GDL y mismo núcleo; rígido 14×14: `NotSingleDof{0}` igual |
| 2.0a | `el_paso_alto_y_el_ancho_dan_la_pseudoinversa`, `una_columna_repetida_no_certifica_ni_alta_ni_ancha` | pasaron al primer intento; MUTADAS (signo del paso ancho; sin certificado) → FALLAN; revertidas | |
| 2.0b | `demasiado_grande_sin_certificar_devuelve_error_propio`, `el_informe_de_un_patron_demasiado_grande_no_afirma_ni_cero_gdl_ni_bloqueos` | no compila: faltan `max_dense_folds`, `TooLargeToCheck`, `rigid_too_large` | error con `folds`/`limit`, 0 matrices densas formadas; MUTADA (guarda desactivada) → ambas FALLAN; revertida |
| 2.0b | `a_pattern_too_large_to_check_says_so_and_never_claims_rigid` (cliente) | FALLÓ: «El papel no se pliega de forma rígida…» | texto «demasiado grande para comprobar…» |
| 2.0b | `un_patron_demasiado_grande_se_abre_por_fisica_sin_afirmar_rigidez` (cliente, 30×30 = 1 740 pliegues) | pasó al primer intento (el camino ya existía: `only_rigid` + pista `SolveFailed`); 0,08 s | `Physics{NotRigid}`, `rigid_too_large`, `rigid_dof None`, sin bloqueos |
| 2.1 | `engine/tests/keep_going_test.rs` (8 pruebas) | escritas antes que el código pero NO ejecutadas en ROJO (desvío de proceso); probadas por MUTACIÓN: sin consulta en Möller → FALLA; sin consulta en la continuación de ida → FALLA; sin consulta en el camino hacia atrás → FALLA; sin consulta en varios GDL → FALLA; `Go::ok` sin memoria → 4 FALLAN | 8/8 |
| 2.2 | 5 pruebas de `border_fold` + `no_esta_conectado_a_los_validadores` | no compila: `border_defects` no existe | 6/6; MUTADAS (ignorar M/V, `<=` en vez de `<`, invertir el predicado del abanico) → FALLAN las pruebas esperadas |
| 2.3 | `figure-protocol/tests/border_real_test.rs` (`#[ignore]`) | n/a (medición sobre el corpus local) | Hu Tao: tiras [1,2] [4,5] [1001,1002] [1004,1005], 0 abanicos, vértice 3 ausente; GM16, Bookman, grulla: 0 |

### 2.0a/b: diseño final de la ruta rápida

- `engine/src/bar_hinge/sparse_route.rs`: `FastRoute` (topología una vez, bloques conexos, columnas nulas fuera, Cholesky dispersa de `JᵀJ − RANK_TOL²·I` con refinamiento; ancha si hay menos ecuaciones que incógnitas). Sin `unwrap`: lo que `faer` rechaza es `None`. Nada de QR dispersa de faer (PANIC en 0.24.4, medido).
- `project_seed_and_rank` (extraída de `bar_hinge_solve`): paso de Newton por la ruta rápida si certifica TODOS los bloques, si no el paso de HOY sobre toda `J` (no por bloques como el prototipo). Rango: certificado ⇒ GDL sin matriz densa (con 1 GDL se necesita el núcleo y sale del Gram denso de siempre).
- Config nueva: `fast_min_folds` (300) y `max_dense_folds` (1 500). Con `max_dense_folds` superado y sin certificado: `RigidFoldError::TooLargeToCheck{folds,limit}` ANTES de formar ninguna matriz densa.
- `SolverRoute::{Auto,Dense}` + `bar_hinge_solve_route` (pública, `#[doc(hidden)]`): la ruta de siempre sigue alcanzable.
- `ValidationReport::rigid_too_large` (informe: `rigid_foldability Failed`, `rigid_dof None`, sin bloqueos). Cliente: aviso corto y diálogo con texto propio; el 3D abre por física (pista `SolveFailed`, la sesión no repite el rígido).
- `Cargo.lock` sin cambios; `faer` con `sparse-linalg` en `[dependencies]`.

### 2.0c: equivalencia y tiempos (`--profile ci`, una pasada)

Equivalencia contra la copia del solver anterior (`resuelve(Metodo::Ref)`, comprobada bit a bit):
- 556 casos con el umbral de producción (300): 556 iguales, 0 distintos (la ruta rápida no entra en ninguno: todos < 300 pliegues; 477 de ellos además comparados bit a bit contra `SolverRoute::Dense`).
- 556 casos FORZANDO la ruta rápida (`fast_min_folds = 0`, `ORIGAMI_BENCH_FORZAR=1`): la ruta rápida CERTIFICÓ en 554 casos (4 905 veces); 556 iguales, 0 distintos, 0 cambios de GDL. Las 2 diferencias del prototipo (Miura de libro 4×4) YA NO aparecen: la causa era el relevo por bloques del prototipo; producción cae al paso de hoy sobre toda `J`. Además, con Miura de libro la semilla proyectada se descarta («vuelve a la cruda»), de ahí el 0,0e0 exacto en la trayectoria.
- Patrones ≥ 300 pliegues, comparados hasta el rango (GDL y núcleo): 18 de 18 iguales (Hu Tao 0, GM16 0, dragón 0, Bookman 0, 6×6 0, 5×5 6, Miura de libro 12×12, 14×14, 16×16 → 1 y 20×20 → 19; núcleo idéntico, 0,0e0).

Tiempos (la columna de hoy es solo el solver, la de producción es `validate_and_solve` entera; Hu Tao del solver de hoy: 123 s en la pasada limpia y 292 s en la de comparación, que corría con otras cargas):

| patrón (pliegues) | solver de hoy (solo solver) | producción (validación entera) |
|---|---:|---:|
| Hu Tao (1 432) | 123 574 ms | 325 ms |
| GM16 (636) | 10 058 ms | 944 ms |
| dragón (677) | 5 374 ms | 611 ms |
| Bookman (454) | 2 687 ms | 339 ms |
| 6×6 (510) | 2 594 ms | 118 ms |
| 5×5 (322, 6 GDL) | 4 975 ms | 5 051 ms (no certifica: igual) |
| 12×12 C (3 730) | no acaba | 51 ms → `TooLargeToCheck` |
| 12×12 PC (4 353) | no acaba | 71 ms → `TooLargeToCheck` |
| 15×15 C (8 238, 2 GDL) | no acaba | 4 022 ms |
| Miura de libro 12×12 (264, 1 GDL) | = producción (no entra la ruta rápida) | 21 155 ms |
| Miura de libro 16×16 (480, 1 GDL) | = producción | 116 737 ms |

Los Miura de libro (1 GDL) no ganan nada: lo que cuesta es la rama, la continuación y Möller, que no se tocan (anotado desde la 2.0).

### 2.1: retraso del botón «Cancelar» (mayor intervalo entre dos consultas)

| patrón | consultas | mayor intervalo |
|---|---:|---:|
| Hu Tao | 52 | 15 ms |
| GM16 | 47 | 629 ms (consulta 42) |
| Miura de libro 16×16 | 162 635 | 1 426 ms (consulta 136 539) |

### 2.2/2.3: borde

`engine/src/border_fold.rs`: `border_defects` → `BorderDefects{fans, strips}`. No está en `flat_fold.rs` ni `diagnose_flat` (una prueba lee las fuentes y lo comprueba). Hu Tao, las cuatro tiras con longitudes [332,25 / 27,69 / 55,37], [55,38 / 27,69 / 166,13] y sus espejos; vértice 3 no acusado.

### Desviaciones y riesgos (Lote 2)

1. 2.1: las pruebas se escribieron antes del código pero no se ejecutaron en ROJO; se probaron por mutación (arriba). Una de ellas (`se_consulta_en_cada_paso_...`) se endureció tras ver que la mutación no la rompía (cuenta diferencial entre 10 y 100 pasos).
2. Test existente cambiado: `client/src/editor_ui.rs::warning_tests::report` (constructor de `ValidationReport`) lleva el campo nuevo `rigid_too_large: false`. Nada más existente cambia.
3. `BarHingeConfig` gana dos campos públicos (`max_dense_folds`, `fast_min_folds`); no hay construcciones literales fuera de `Default`.
4. `bar_hinge_solve_route`, `SolverRoute`, `Go` son `pub` pero `#[doc(hidden)]` (los bancos de otros crates y `validate` los necesitan).
5. F5 (`folded_from_pattern` con `RigidHint::Unknown`) repite `bar_hinge_solve` en un patrón demasiado grande: ahora es una repetición de la ruta rápida que no certifica (milisegundos, `TooLargeToCheck`), nunca álgebra densa. La tarea 3.6 la elimina con la pista guardada.
6. Cualquier camino que llame `bar_hinge_solve` con un patrón > 1 500 pliegues sin certificar recibe `TooLargeToCheck`: `FoldModel::from_cp`, `rigid_trajectory`, validación. Ninguno forma matrices densas. `projection`/arrastre solo corren con un `FoldModel` ya construido.
7. Los 12×12 y el 5×5 siguen sin ganar tiempo (J con núcleo de verdad): los 12×12 ahora dicen «demasiado grande»; el 5×5 tarda lo mismo (5 s).
8. La cancelación del solver actúa entre piezas; la pieza más larga medida es de 1,4 s (Miura de libro 16×16), 0,6 s (GM16).

### 2.4 Cierre del Lote 2

`cargo fmt --all -- --check` limpio; `cargo clippy -p engine -p client -p editor-core -p figure-protocol --profile ci --all-targets -- -D warnings` limpio; `cargo check --target wasm32-unknown-unknown -p client -p figure-worker` bien. Tests (`--profile ci`, `--no-fail-fast`): engine + editor-core + figure-protocol 1 012 pasan, 0 fallan, 55 ignorados (990 + 22 nuevos; ignorados 44 + 11 nuevos); client `--lib` 1 812 pasan (1 810 + 2 nuevos), 11 ignorados; `--test schedules --test panic_log` pasan.

## Lote 3 (3.1 a 3.9): protocolo 8, build fuera del hilo principal, Cancelar, F5, borde

### Evidencia TDD (ROJO observado, VERDE, mutacion)

| Tarea | ROJO observado | VERDE | Mutacion que lo rompe |
|---|---|---|---|
| 3.1 `run_build` | no compila: faltan `run_build`/`BuildKind` | 4 pruebas `run_build_*` | quitar `keep_going().then_some`: la de cancelacion tardia falla (14745 vs 14746 consultas) |
| 3.2 serde de sesion/informe | no compila: `BuildOutcome: Serialize` | ida y vuelta da los mismos pasos / mismo informe | `building` y `rigid_too_large` con `serde(skip)`: fallan |
| 3.3 protocolo 8 | no compila: `BuildWireRequest`, `WorkerMsg::Built` | `serve_test` (4 nuevas) | cabecera de protocolo `|| false`: falla la prueba del cache de pistas anterior |
| 3.4 borde en culpables | no compila `BorderStrip`; luego 2 de comportamiento fallan (veredicto solo con caras) | `culpables_test` (5 nuevas) | `splice` al inicio y al final: fallan las de orden |
| 3.5 Cancelar | no compila: `start_work`/`cancel`/`CancelBuild` | `build_task` + `editor_ui` | sin poner la bandera, sin comprobar `job`, sin `catch_unwind`: fallan |
| 3.6 F5 | `f5_con_sesion_viva_usa_solve_failed` FALLA ("no se volvio a preguntar al solver") | verde | volver a `Unknown`: falla |
| 3.7 worker web | n/a nativo: las ranuras y el camino remoto se prueban con un worker de mentira (pruebas escritas con el codigo, probadas por mutacion) | 3 de `worker_slot` + 5 `remoto_*` | no terminar el worker al entregar (3 fallan), caer siempre al pool (1), no caer nunca (1) |
| 3.8 textos y marcadores | 3 pruebas de texto FALLAN con "Defecto en el borde del papel."; marcadores: pruebas escritas junto al codigo, probadas por mutacion (`border` vacio: 2 fallan) | verde | idem |

### Desviaciones y riesgos (Lote 3)

1. El boton «Cancelar calculo (Esc)» esta SOLO en la barra de herramientas, no junto a «Calculando el plegado...» en la barra de estado como decia el diseno.
2. Tests existentes cambiados: `assign_test::protocol_es_7_...` pasa a `protocol_es_8_...` (fijaba 7); `protocol_test::un_vertice_perturbado_da_culpables_...` admite `BorderFan` (mover un vertice interior de la pajarita 5 rompe el abanico de su vecino de borde; sigue dentro de N[v]).
3. `BuildOutcome::Physics` lleva `rigid_hint`; `PhysicsView` guarda `rigid_hint`. F5 reutiliza `SolveFailed`; una vista que no sale de un «Construir 3D» (`Unknown`) sigue preguntando al solver como antes.
4. Web: `final_figure_web.rs` queda reducido a la ranura `Slot::Figure` de `worker_slot.rs`. El comportamiento nativo y web del worker (cargador, `terminate()`, caida al pool si el worker no arranca) NO esta probado en navegador, solo compila en wasm32.
5. Derives serde anadidos en `engine` (fisica, ccd, fold_state, bar_hinge, kawasaki, maekawa, flat_fold, validate) para serializar la sesion; `refining`/`last_refinement` con `serde(skip)`.
6. `LiveValidation::Planar` gana el campo `border`.

### 3.9 Cierre del Lote 3

`cargo fmt --all -- --check` limpio; clippy `-D warnings --all-targets` limpio en engine, editor-core, figure-protocol, figure-worker y client; clippy y check `wasm32-unknown-unknown` limpios para client y figure-worker. Tests `--profile ci`: engine, editor-core, figure-protocol y figure-worker sin fallos; client `--lib` 1 839 pasan (11 ignorados), `schedules` 1, `panic_log` 8.

## Lote 4 (4.1, 4.2): verificación del PR 1 (MERGE: lo anterior no se toca)

- 4.1 `trunk build --release --locked` en `client/`: OK (5 min 11 s). `dist/` con `figure-worker.js`, `figure-worker_bg.wasm` y el cargador. `client_bg.wasm` +0,4 % (42 481 257 → 42 658 468); `figure-worker_bg.wasm` +44,7 % (1 182 152 → 1 710 727). Servidor `python -m http.server 8081` en `client/dist` dejado corriendo para la prueba manual (PID 23108).
- 4.2 agent-browser headless, 1600x900, con `longtask`, latido y envoltorio de `Worker`. Hu Tao: build en worker 0,6 s (antes UNA tarea de 194 s), tarea larga máx. 96 ms, sin huecos > 250 ms, no afina y muestra «Se muestra el plegado sin afinar…», 8 marcadores y 4 textos de tira. GM16 y Bookman llegan al 3D (3 s y 1,4 s) y la barra al 100 %. Miura 16×16: «Cancelar» solo calculando, clic y Esc terminan el worker de build (no el de la figura), recalcular funciona. Fallback sin `figure-worker.js`: el 3D abre. Protocolo 8 en `Ready`; `terminate()` al entregar. Sin errores de consola. Grulla y waterbomb 3×3 sin regresión.
- Defecto hallado: F5 en una vista RÍGIDA de un patrón lento (Miura 16×16) congela el hilo principal 95,7 s (la tarea 3.6 solo cubre vistas de física). Detalle y demás advertencias en `verify-report.md`.
- Pruebas: engine 710, editor-core 208, figure-protocol 111, formats 355, client `--lib` 1 839, schedules + panic_log 9; 0 fallos. fmt y clippy `-D warnings --all-targets` (workspace) limpios.
- No se marca 4.3 (prueba manual del usuario). 4.4: el verify está hecho (PASS WITH WARNINGS); faltan notas de versión y el PR.

## Lote 5 (L5.A a L5.F): arreglos de la verificacion del PR 1 (MERGE: lo anterior no se toca)

Commits: `e516486` (A), `3b033e2` (B), `c3cc534` (C), el de F (Editar patron). D no cambia codigo.

### Evidencia TDD

| Tarea | ROJO observado | VERDE | Notas |
|---|---|---|---|
| L5.A F5 sin sesion | `physics`: `la_trayectoria_ya_resuelta_se_adopta_sin_preguntar_al_solver` fallo (101 != 51 fotogramas: se resolvia de nuevo); `app`: `f5_sin_sesion_usa_la_trayectoria_del_modelo_rigido` fallo ("se uso la trayectoria del modelo") | verde | trayectoria ADULTERADA (x2) como prueba de que no se resuelve |
| L5.A F5 con sesion rigida viva | `f5_con_sesion_rigida_viva_reutiliza_su_trayectoria` fallo | verde | `PhysicsView.rigid_adopted` (sesion que nace con recorrido completo) |
| L5.A anotar SolveFailed | `una_sesion_de_fisica_anota_que_el_solver_rigido_ya_dijo_que_no` fallo (Unknown != SolveFailed), observado quitando la rama a mano | verde | el codigo se escribio junto al test; el ROJO se obtuvo desactivando la condicion |
| L5.A equivalencia | `f5_sin_sesion_monta_la_misma_sesion_que_preguntando_al_solver` y `..._no_se_usa_si_los_objetivos_no_coinciden` pasan ANTES y DESPUES (son red de seguridad, no ROJO): fotogramas iguales bit a bit en 0, 0,37 y 1 | verde | Miura del generador |
| L5.B Cancelar en la barra de estado | `the_status_bar_offers_cancel_only_while_computing_and_it_clicks` fallo (visible false, regla true) | verde | render egui headless con clic |
| L5.C worker no arranca | NO se observo ROJO: el test se escribio con un stub y se corrio ya con la implementacion | verde | desviacion de proceso, declarada |
| L5.F Editar patron | `edit_pattern_on_the_documents_own_3d_leaves_the_document_untouched` fallo (el documento cambia: rejilla 12/3/2 -> 0/0/0, ids y coordenadas) | verde | control `..._foreign_3d_still_adopts_it` |

### L5.A (W1) F5 congelaba 95,7 s

Causa: `physics_mode_toggle` sin sesion viva usaba `RigidHint::Unknown`, y `rigid_trajectory` repetia `bar_hinge_solve` en el hilo principal aunque el modelo rigido en pantalla ya tenia esa trayectoria. Hecho: `PhysicsSession::folded_from_pattern_with_solved(cp, .., &bar_hinge::FoldTrajectory)` y `_with_frames(.., &physics::FoldTrajectory)`; se reutilizan SOLO con `rigid_targets_match(cp)` y pasan por `better_side_up` y `rigid_trajectory_folds_it` (`adopt_solved_frames`/`adopt_positions`); si no coinciden, se pregunta al solver. `PhysicsView::with_rigid_hint` anota `SolveFailed` cuando la sesion se construye por fisica (el solver ya dijo que no), y `F5` posterior no pregunta.

Medida: navegador headless, Miura de libro 16x16, vista rigida (0 % «(rigido)») y F5: ANTES una tarea de 95,7 s (verify-report); DESPUES ninguna tarea larga (>50 ms) en los 12 s siguientes ni despues; la vista pasa a fisica igual que antes (el solver la habia rechazado por `rigid_trajectory_folds_it`: mismo resultado, sin resolver).

Llamadas restantes en el hilo principal que pueden repetir `bar_hinge_solve` (coste nativo `ci`):
- `FoldModel::from_cp` en el arranque (candidato Miura 3x3, 12 pliegues): 1,2 ms; presets Domo (12): 1,2 ms, Puente (22): 5,9 ms; `load_preset` (con `validate_crease_pattern`) 1,7 y 6,4 ms; candidatos de la IA y cambio de candidato: la misma clase (gramatica pequena).
- `presets.rs` (`bar_hinge_solve` en tests y carga de presets): igual que arriba.
- F5 con sesion de fisica y pista `Unknown` que NO salio de un Construir 3D: pregunta UNA vez (luego se anota). Es el unico caso con riesgo en un patron grande; no se medio ninguno real (los patrones grandes salen del Construir 3D, que ya lleva la pista).
- Doble resolucion DENTRO DEL WORKER: `run_build` con `BuildKind::Physics` valida (resuelve) y `physics()` vuelve a resolver en `rigid_trajectory` cuando el patron SI pliega rigido (hint `Unknown`). No bloquea la pagina (esta en el worker) pero duplica el tiempo de «Plegar fisica» en un patron grande rigido. Candidato: pasar `Validated.rigid` a `folded_from_pattern_with_solved`. No se hizo: fuera del alcance y sin prueba de ROJO barata.

Segunda parte pedida (mandar al canal de build lo caro sin respuesta conocida): NO se hizo. Tras la primera parte los casos que quedan son (a) minusculos y medidos (<7 ms) o (b) el F5 sin pista sobre una sesion ajena al Construir 3D. Mandarlos al canal de build exige re-aplicar el resultado sobre una sesion/modelo ajeno al documento (`editor_build_finish` valida contra el documento) y es un cambio mayor sin caso real que lo pida.

### L5.B (S2)

`ui::status_bar` devuelve `true` si se pulso «Cancelar»; solo se pinta cuando `toolbar_entry(CancelBuild, ..)` lo permite (misma regla que la barra de herramientas) y `workspace_ui` escribe la misma `UiAction::CancelBuild`. Verificado en navegador (captura `l5-10.png`: «Calculando el plegado...» + «Cancelar» en la barra de estado).

### L5.C (S1)

Comprobado: SOLO la ranura `Build` tiene camino alternativo (`pending.fallback`: el pool en la pagina). La ranura `Figure` NO (`final_figure_web` no tiene fallback: `Crashed` -> `FigureState::Failed`/`Approximate`). Por eso la frase NO dice «el calculo continua en esta ventana» (seria falso para la figura): dice que el calculo del plegado completo no pudo arrancar en este navegador, que se queda la aproximacion, que no es un error del dibujo y que recargar puede arreglarlo. El error del navegador va aparte (`split_detail`, hover). La ranura Build cae a la pagina sin ningun aviso (no se anadio).

### L5.D

La etiqueta se queda «Cancelar calculo (Esc)»: las etiquetas de `ui_panel::BUTTONS` son ASCII a proposito («Plegar fisica», «Editar patron», «Simular en 3D») y `labels_announce_shortcut_and_are_ascii` lo exige; el texto de ayuda, en cambio, lleva acentos (`help_text_is_accented_not_ascii_stand_ins`).

### L5.E (W3) tareas largas de 3-4 s al aplicar la figura/pista: CAUSA MEDIDA, sin arreglo

Medida nativa (`ci`, waterbomb 3x3 por el camino de la app, temporal y no commiteada): aplicar figura y pista en el hilo principal son microsegundos: `poll` total 0,7 ms (peor 0,3 ms), `TrackPose::of` 1 us, `TrackCache::build` 0,23 ms, decodificar y ensamblar la pista (300 kB) 0,4 ms, `to_crease_pattern` 0,13 ms.
Medida en navegador (Bookman, agent-browser `profiler start --categories devtools.timeline,v8.execute,disabled-by-default-v8.cpu_profiler`): las dos tareas largas (4 396 y 4 368 ms en esa pasada) son DOS fotogramas del bucle `requestAnimationFrame` de Bevy justo tras la rafaga de mensajes del worker de la figura; el 98 % de cada uno (6 338 de 6 471 muestras) es `WebGLRenderingContext.getProgramParameter`: el ENLACE de shaders de un pipeline nuevo (la primera vez que la pista gobierna el papel), sincrono en el hilo principal. No es codigo nuestro ni es proporcional al patron (waterbomb 3x3 y Bookman dan lo mismo).
Candidatos: (1) precalentar los pipelines al arrancar (entidad invisible con el mismo material/malla en la pantalla de carga): coste medio, riesgo bajo, pero solo se puede probar en navegador; (2) reducir las variantes de pipeline que usa la pista (compartir material con el papel rigido): coste alto y toca el render; (3) pedir `KHR_parallel_shader_compile` a wgpu: depende de la version de Bevy. Salvedad: se midio en Chromium headless (rasterizador por software, el enlace de shaders es mucho mas lento que en una GPU real); en GPU real puede ser decenas de ms. No se arregla sin medir en una GPU real.

### L5.F (S3) 2D -> 3D -> 2D dejaba «Sin guardar» y la diagonal a 0

Causa: NO es ir a 3D ni volver con la tecla E (probado en navegador: «Guardado» y rejilla intacta). Es la accion «Editar patron (Ctrl+E)»: `edit_current_pattern` reimportaba SIEMPRE el CP como documento nuevo (`document_from_crease_pattern`) aunque el 3D fuera el del propio documento. Medido: rejilla V 29, H 4, 45 0 -> V 29, H 29; en el test, rejilla 12/3/2 -> 0/0/0, elementos renumerados y vertices con ruido de 1e-13. Si, PUEDE cambiar el archivo guardado: queda «Sin guardar» y el autoguardado escribe esa copia.
Arreglo: `shows_the_documents_own_pattern(document, cp)` (el CP del documento planarizado, comparado serializado, es el que se ve) -> vuelve al editor SIN adoptar nada. Con un 3D ajeno (preset, candidato) sigue importando. Verificado en navegador con el dist nuevo (Miura 16x16: «Guardado» tras Ctrl+E).

### Cierre

fmt limpio; clippy `-D warnings --all-targets` limpio (engine, client, editor-core, figure-protocol, figure-worker); `cargo check` wasm32 limpio (client, figure-worker). Pruebas `--profile ci`: engine + editor-core + figure-protocol + figure-worker 1 031 pasan, 0 fallan, 55 ignoradas; client `--lib` 1 847 pasan, 11 ignoradas; `--test schedules --test panic_log` 9 pasan. `trunk build --release --locked`: OK (7 min 25 s, con CPU compartida); `client/dist` reconstruido y servido en 8081 (PID 23108, sin tocar).

## Lote 6 (L6): Esc no cancelaba en escritorio (MERGE: lo anterior no se toca)

Commits: `bd59bc8` (Esc y «Cancelar» detienen lo que el 3D calcula), `db65ed4` (cancelar no relanza el plegado completo), el del banco/arnés y este informe.

### Qué se midió (escritorio, `ci`, sin ventana)

Arnés nuevo `client/src/native_responsiveness.rs` (`#[ignore]`): la `App` real (`ClientPlugin`) con `MinimalPlugins` y el `TaskPoolPlugin` de verdad, el patrón importado por el mismo canal que el selector, «Simular en 3D» por mensaje, Esc por `KeyboardInput` (pasa por la puerta de egui) y arrastre de órbita por `MouseButtonInput`/`MouseMotion`. Un `app.update()` = un fotograma.

| patrón | construcción (2D) | después, en 3D | peor fotograma |
|---|---|---|---|
| Hu Tao | 0,66 s | figura falla en 0,1 s; «Plegando por fisica…» hasta ~17-25 s | 98 ms |
| GenericMan16 | 2,3 s | pista «etapa k de N» hasta 33,8 s; recorrido hasta ~25 s | 90 ms |
| Miura 16×16 (fixture) | > 150 s (508 s sin cancelar, banco) | — | 72 ms |

- El hilo principal NO se bloquea (peor fotograma < 100 ms sin pintar). Coincide con lo que el usuario vio: la ventana responde y se orbita.
- **Causa del síntoma 2 (medida):** Esc y «Cancelar» solo cancelaban la CONSTRUCCIÓN. En escritorio la construcción de Hu Tao dura 0,66 s y todo lo largo llega DESPUÉS, ya en 3D. Esc a los 5 s con Hu Tao (recorrido de física) y a los 8 s con GM16 (pista): el estado no cambió y el cálculo siguió hasta el final (25 s y 33,8 s). La prueba web que «pasó» usó Miura 16×16, cuya construcción SÍ es larga: no era una diferencia de plataforma sino de escenario (la web tiene el mismo hueco).
- Esc sí llega al camino de cancelar en escritorio (sin foco de egui; Miura 16×16 con Esc a los 2 s: «Calculando» → reposo en 3 ms). Los botones de barra y de estado escriben la misma `UiAction::CancelBuild` (probado en egui sin ventana en el Lote 5).
- Registro de escritorio: el `.exe` de `ci` lleva `debug-assertions = true` y `main.rs` solo abre el archivo de registro con `not(debug_assertions)`: por eso la ejecución de hoy no dejó archivo (los de 11-dic son de un build `release`). El registro del `ci` sale por la consola.

### Arreglo

- `build_task::CancelTarget` + `cancel_target(WorkInFlight)` (pura): construcción > (en 3D) recorrido a medias > afinado > plegado completo; en el 2D lo del 3D está en pausa y Esc es de las herramientas.
- `editor_cancel_build`: recorrido a medias = deshacer el «Simular en 3D» (sin sesión, figura cancelada, `Built3dRes` invalidado, aviso en reposo, de vuelta al editor por el camino de la tecla E; documento y modelo rígido intactos); afinado = `stop_refinement` (se queda lo afinado); plegado completo = `cancel_by_user` (lo mismo que el «Cancelar» del panel).
- Barra de herramientas: «Cancelar calculo (Esc)» se ofrece mientras haya algo que cancelar (misma regla).
- `drive_final_figure`: si la fase YA es de edición no empieza cálculos (en el fotograma de la cancelación el modo derivado aún decía 3D y relanzaba la figura de GM16, que seguía en el 2D).

### Antes / después (arnés, app completa)

| caso | antes | después |
|---|---|---|
| Hu Tao, Esc a los 5 s (recorrido) | nada; sigue calculando | reposo y editor 2D en 16 ms (2 fotogramas) |
| GM16, Esc a los 8 s (recorrido + pista) | nada; pista hasta 33,8 s | reposo y 2D en 37 ms; sin relanzar la figura |

### Retraso de la CPU tras cancelar (la interfaz se libera al instante; el hilo de cálculo, en la siguiente consulta)

| cálculo | mayor intervalo entre consultas | dónde |
|---|---|---|
| construcción Hu Tao | 15 ms (Lote 2) | — |
| construcción Miura 16×16 (fixture) | 4,4 s sin carga, 9,5 s con la máquina cargada; cancelando: 2,8 / 341 / 778 / 737 ms | 202 huecos en el Newton de la continuación hacia delante (`bar_hinge.rs`, bucle `for k in 1..=n`): cada iteración es UN `least_squares_step` denso (QR que falla + SVD de nalgebra) sobre ~800 pliegues; y 734 ms en el Newton de `project_seed_and_rank` (misma llamada) |
| plegado completo GM16 | 7,3 s (una vez), el resto 0,2-0,35 s | UN paso atómico `begin` de la etapa 0: `build_stage_mesh` de un hito de ~1,5 M triángulos (coste 7 547 unidades) |
| plegado completo Bookman | 1,0 s | rondas de etapas (5 pasos `march` de ~0,2 s) |
| recorrido y afinado (hilo principal) | un paso (≤ 20 ms) | — |

No se añadieron consultas al motor: los dos huecos largos son UNA llamada indivisible (una SVD densa de nalgebra; la construcción de una malla de etapa). Una consulta más no los parte. Partirlos exige (a) la continuación por la ruta dispersa (como la 2.0b hizo con la semilla), (b) trocear `build_stage_mesh`, o (c) en escritorio, el build en un PROCESO hijo que se mata al cancelar (lo que hace `terminate()` en la web). Queda propuesto, no hecho.

### Evidencia TDD

| Tarea | ROJO observado | VERDE |
|---|---|---|
| L6.A Esc/Cancelar en 3D | 4 de 6 pruebas nuevas FALLAN por aserción con el sistema viejo (`escape_while_the_physics_folds…`, `the_cancel_button_while…`, `escape_while_refining…`, `escape_while_the_full_fold…`); las 2 de «no hace nada» pasan (red de seguridad); `what_cancel_stops` no compilaba | 347/347 en `editor_ui`, `ui`, `build_task` |
| L6.B no relanzar la figura | `cancelling_the_simulation_does_not_restart_the_full_fold` FALLA (el cálculo se relanza) | verde; `final_figure` + `editor_ui` 108/108 |

### Desviaciones y riesgos (Lote 6)

1. Decisión de producto tomada sin el usuario: Esc durante el RECORRIDO a medias deshace el «Simular en 3D» y vuelve al editor (sin recorrido no hay 3D que recorrer). Alternativa descartada: quedarse con un recorrido parcial (la barra no llegaría al plegado). Con GM16 eso también corta la pista. **Confirmado por el usuario el 2026-12-15**: «si, que vuelva al editor 2D».
2. Test existente sin cambios; `editor_cancel_build` gana parámetros opcionales (`CancelViewParams`) para que los tests del editor solo-2D sigan valiendo.
3. El arnés no pinta: el coste de render (GPU) no está en las cifras de fotograma.
4. `FilePickRes::deliver_for_tests` (solo `cfg(test)`).

### Comprobaciones finales (Lote 6)

fmt limpio; clippy `-D warnings --all-targets` limpio (engine, client, editor-core, figure-protocol, figure-worker); `cargo check` wasm32 limpio (client, figure-worker). Pruebas `--profile ci`: 2 885 pasan, 1 falla. La que falla es `update_check::instances::…el_adaptador_real_no_ve_otras_instancias_desde_el_ejecutable_de_prueba`, y falla por el ENTORNO: comprueba que no haya ningún `origami-patterns.exe` abierto, y había uno abierto (el `.exe` de las 16:17, de antes de este lote, abierto a las 19:17; no lo lanzó este agente y no se tocó). Por esa misma razón `cargo build --profile ci -p client` no pudo reemplazar `ci/origami-patterns.exe` («Access is denied»): el ejecutable nuevo está en `ci/deps/origami_patterns.exe` y copiado como `ci/origami-patterns-lote6.exe`. `trunk build --release --locked`: OK (4 min 45 s); `client/dist` reconstruido y servido en 8081 (PID 23108, sin tocar).

## PR 2, lote 6: tareas 5.1 a 5.5 (criterios, evaluate, dragon asignado, banco)

Estado: 5.1-5.5 HECHAS; la linea base (5.6) NO se ha corrido. Rama `feat/banco-plegado-3d` (sobre `feat/secuencia-plegado-3d`, 26f5fd7). Strict TDD.

### Commits

| # | Commit | Tarea |
|---|---|---|
| 1 | `466e4dd` test(protocol): criterios de aceptacion ... fijados antes de medir | 5.1 (SOLO el JSON, antes de cualquier codigo de medida) |
| 2 | test(protocol): evaluate(fila, criterios) puro y test del JSON | 5.2 |
| 3 | test(protocol): exporta el dragon asignado y los checkerboards | 5.3 |
| 4 | test(protocol): banco de la secuencia de plegado | 5.4, 5.5 |

### Evidencia TDD

| Tarea | ROJO observado | VERDE | REFACTOR |
|---|---|---|---|
| 5.1 | n/a (datos, sin comportamiento) | el JSON parsea (test de 5.2) | n/a |
| 5.2 | no compilaba: `Row`, `evaluate`, `time_goal_s`, `Finding`, `Goal`, `CAUSA_SIN_IDENTIFICAR` inexistentes (44 errores) | 6/6 | `Finding::judge` unico constructor |
| 5.3 | n/a (exportadores `#[ignore]`; sin comportamiento de produccion) | dragon asignado y 11 ida y vuelta al bit | n/a |
| 5.4/5.5 | no compilaba: `fnv1a_hex`, `approx_share_pct`, `select_fold_files`, `worst_edges`, `limit_reason` inexistentes (15 errores) | 11/11 no ignorados | un `-0.0` en la tabla (suma vacia) se vio en el smoke y se corrigio con `fold`; el test ya aceptaba 0.0 == -0.0, asi que no lo cazaba |

Triangulacion omitida en `time_goal_s`: es una constante (la regla es que NO escala), probada en 4 tamanos.

### Decisiones

1. **Objetivo de tiempo PLANO**: 120 s para cualquier tamano. Un patron grande no recibe mas segundos (aflojaria el objetivo y premiaria el coste super-lineal del rigido, justo lo que se investiga) y uno pequeno no recibe menos (seria inventar un objetivo no aprobado). Se informa, sin juzgar, el total y por fase.
2. Un objetivo incumplido genera un `Finding` con causa `causa sin identificar` y soluciones vacias («sin evaluar»); nunca una causa supuesta. El traspaso sin linea base queda `Pending`, no incumplido (la linea base sale de `SECUENCIA_BASE`, un JSONL anterior).
3. Sin pista, solo se juzga la barra (fallo). El tope de tiempo es POR FASE (`SECUENCIA_LIMITE_S`, 900 por defecto): build superado = nota con motivo y la fila sigue midiendo la pista; figura+pista superada = fila `OMITIDO: limite ...`.
4. Veto rigido = `run_build(.., BuildKind::Rigid)` devuelve `Invalid` (como la app). `SECUENCIA_SIN_BUILD=1` lo omite y lo dice.
5. Donde se concentra el estirado (por tramo aproximado): en el fotograma interior (muestra de 48) con la arista mas alargada, las 3 peores aristas (nodos y cara), cuantas aristas pasan de 0,10 y cuantas caras distintas. El alargamiento es respecto del PAPEL, no el «estirado propio» del motor (que descuenta el escalon de grosor): sirve para localizar, no para comparar con `strain_p99`.
6. `serde_json` entra solo como dev-dependency.

### Corpus (fuera del repo, `...\scratchpad\corpus-3d`)

16 `.fold`: 11 checkerboards (ida y vuelta COMPROBADA al bit: mismas coordenadas, extremos y asignacion), hutao, genericman16, bookman, crane y `dragon_asignado.fold`. Dragon: snap (421 vertices movidos) + 2 grises promovidos + calcular M/V (128 M, 137 V, 148 F, 717 pliegues; sin tramos de completar: `Completion` no se propone tras el ajuste).

### Humo

Grulla (114 pliegues): completa, barra 100 %, 0 etapas aproximadas de 9, traspaso 55,3 % fuera de aproximado, build 1,1 s (no rigido: fisica), total 19,9 s, 267 058 unidades; 0 objetivos incumplidos (traspaso pendiente de base). Dragon asignado (sin build): 3/3 etapas aproximadas (82,1 / 8,8 / 9,1 % de la barra), estirado p99 0,40, 23,5 s; el estirado del colapso se reparte en 1 195 aristas / 256 caras de 8 241.

## PR 2, lote 7: tarea 5.6 y causa de las etapas aproximadas (material para la 6.1)

Estado: 5.6 HECHA. 5.7 y 6.1 pendientes (la 6.1 la decide el usuario). Informe completo: `linea-base.md`.

- Solo documentos en `feat/banco-plegado-3d`: no cambia ningun comportamiento, asi que no hay ciclo ROJO/VERDE que anotar.
- Experimentos en `spike/tope-por-etapa` (subida, NO se fusiona). Sin variables de entorno reproduce la linea base en todas las metricas que no son tiempo.
- Repeticion: metricas identicas en las dos pasadas; el tiempo varia hasta un 6,3 % en los patrones de mas de 5 s (informativo).
- Causas medidas: corte temprano equivocado (3x3_FC, 4x4), falta de trabajo (invertidas 5x5/6x6, dragon), la marcha acaba en otro equilibrio (5x5, GM16, Bookman); el colapso del 6x6 queda sin identificar.
- Candidata propuesta: el muelle del acercamiento como rescate de la etapa que no llega, en vez de la interpolacion. Estirado < 0,10 en 7 de 7; a cambio sube el traspaso en 5 de 7 y el dragon tarda 189 s.
- Calendario por profundidad de capa: pliega GM16 sin aproximar nada; falla en 4x4, 5x5, 6x6 y Bookman.
- Omitidos por tiempo: 12x12_C, 12x12_PC y 15x15_C. En el 12x12_C lo que no acaba es la busqueda de hitos.

## PR 2, lote 8: traspaso por barra y prueba de M con resistencia entre capas (MERGE: lo anterior no se toca)

Estado: 5.6 rehecha con la medida por barra (parte A de `linea-base.md`). 5.7 y 6.1 pendientes (la 6.1 la decide el usuario). Cambio de criterio aprobado por el usuario el 2026-12-14.

### Commits (`feat/banco-plegado-3d`)

- `6210a24` test(protocol): el traspaso de los criterios se mide por barra, no por fotogramas (solo `sequence_criteria.json`, version 2, `traspaso_unidad: pct_barra`; ningun umbral cambia).
- `f3b489a` test(protocol): el banco mide el traspaso por barra y el hundimiento de los cruces.
- Documento: linea base por barra, correcciones de B a E y parte F.

### Evidencia TDD

| Tarea | ROJO observado | VERDE | REFACTOR |
|---|---|---|---|
| traspaso por barra | no compilaba: `pen_bar`, `baseline_from_text`, `traspaso_unidad` inexistentes | mismo movimiento con distinto numero de fotogramas = misma cuota; tramos conocidos; la base vieja (`pen_pct`) no se lee | tolerancia `F32_TOL = 1e-4` (el arco viene en f32: 44,9999988 frente a 45) |
| hundimiento | no compilaba: `cross_depth`, `crossing_pairs` inexistentes (13 errores en total) | 16/16 no ignorados | `sort_by_key` (clippy) |

### Datos

- Linea base por barra (13 patrones, una pasada): metricas no temporales identicas a las anteriores salvo el traspaso; la maquina iba cargada (tiempos unas 2 veces mas largos con las mismas unidades).
- Con la medida por barra M sube el traspaso en 6 de 7 (no 5 de 7 como decia la medida por fotogramas).

### Spike (`spike/tope-por-etapa`, NO se fusiona)

- `62f8bc4` merge de `feat/banco-plegado-3d` (el banco del spike mide por barra y conserva el volcado).
- `1c1dfef` resistencia ligera entre capas en el muelle del rescate (`SPIKE_CONTACTO_K`, `SPIKE_CONTACTO_D0`) y salto entre fotogramas en el banco.
- `2a8f999` el modo `apilados` mira el hito de llegada (la primera version miraba el de partida y daba lo mismo que M; datos tirados).
- Resultado (parte F): baja el hundimiento (p90 a la mitad o menos con k 0,1), no quita la arruga, sube el traspaso por barra respecto a M en 6 de 7 y las etapas que llegan cambian sin patron (lotería). k >= 1 vuelve a estirar. Recomendacion: no añadirla a M.

## PR 2, lote 9: prueba corta de dar orden al rescate (MERGE: lo anterior no se toca)

Estado: prueba hecha y documentada (parte G de `linea-base.md`). 5.7 y 6.1 pendientes (la 6.1 la decide el usuario). Pedido del usuario: «si, haz la prueba corta de dar orden al rescate».

- Solo documentos en `feat/banco-plegado-3d`: no cambia ningun comportamiento, asi que no hay ciclo ROJO/VERDE que anotar.
- Spike (`spike/tope-por-etapa`, `9811218`, NO se fusiona): `SPIKE_ORDEN`, `SPIKE_ORDEN_MODO=sub|ancla`, `SPIKE_ORDEN_PASOS`, `SPIKE_ORDEN_ANCHO`, `SPIKE_ORDEN_ITERS`, `SPIKE_ORDEN_RETRASO`. Sin `SPIKE_ORDEN` reproduce M con las mismas unidades (4x4: 84 229).
- Variantes: s4 (4 subobjetivos de angulo por profundidad), g10 (rampa de 10 con ventanas solapadas), a6 (muelle de posicion retrasado por nodo segun el orden).
- Resultado: el curvado de las caras (p90 intra-cara) no baja de forma clara (4x4 11,3-13,5 frente a M 11,8 y base 1,9; Bookman 20,0-25,9 frente a 26,8 y 4,6; GM16 10,0-11,1 frente a 10,2 y 4,1); el traspaso sube respecto a M en 4x4 y Bookman con s4 y g10. Lo que mueve el papel en M es el muelle de posicion (Bookman: escalones 6-11), no los objetivos de angulo (los subobjetivos dejan el papel a 0,264-0,279·D). g10 certifica GM16 entero (como b, con menos unidades y mas traspaso).
- Parada temprana: s4 y g10 fallan en 4x4 y Bookman; no se corrieron 5x5, 6x6, dragon ni 3x3_FC. Controles identicos.
- Recomendacion: no construir el rescate ordenado; la eleccion M / interpolacion sigue siendo del usuario.
