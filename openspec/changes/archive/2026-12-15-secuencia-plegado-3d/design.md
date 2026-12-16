# Diseño: secuencia de plegado 3D para patrones complejos

Código leído en `feat/secuencia-plegado-3d` @ 829b2b4. En esta fase no se compiló ni se ejecutó la app. Cada cifra lleva su origen; «sin medir» significa eso.

## Enfoque técnico

- **Fase 1.** El cliente decide si se afina con una función pura sobre el estado de la figura. El motor estima el coste a partir del tiempo que ya gastó el recorrido. «Simular en 3D» pasa entero a un segundo Web Worker (en escritorio, al pool con cancelación cooperativa). El borde se diagnostica aparte, sin tocar ningún validador.
- **Fase 2.** Un banco `#[ignore]` sobre una carpeta externa, con criterios en un JSON commiteado antes de medir.
- **Fase 3.** Solo candidatos y puerta de decisión.

## Dos hallazgos que corrigen la propuesta

### H1. El congelamiento web: el LUGAR está confirmado; el REPARTO de los 200 s, no

| Evidencia | Dónde |
|---|---|
| El build se lanza con `AsyncComputeTaskPool::get().spawn(async move { compute_build(..) })`. El bloque no tiene ningún `await`: es una sola ejecución ininterrumpible | `client/src/build_task.rs:308` |
| En wasm, `spawn` es `Task::wrap_future` → `wasm_bindgen_futures::spawn_local`, o sea el hilo de la página. La feature `bevy_platform/web` está activa en el cliente (`cargo tree`) | `bevy_tasks-0.18.1/src/single_threaded_task_pool.rs` (`spawn`), `task.rs` (`wrap_future`) |
| La figura y su pista NO son la causa: van en el worker y solo arrancan ya en la vista 3D | `final_figure_web.rs`, `final_figure.rs` (`drive_once`) |
| Dentro del bloque está `bar_hinge_solve`: SVD del Gram p×p y hasta 50 iteraciones de Newton. Medido antes: 105 s en nativo con 886 pliegues. Hu Tao tiene p = 1432 pliegues y 962 vértices interiores | `validate.rs` etapa 4, `bar_hinge.rs:363-398` |
| Después del build, cada fotograma da al menos UN paso, y un paso es una muestra entera (8 integraciones). Eso da tirones, no un bloqueo único | `physics.rs` `build_next_sample`, `physics_pacing.rs` `keep_stepping` |

**Veredicto:** hipótesis CONFIRMADA en cuanto a que el build bloquea el hilo principal. Que sume ~200 s él solo es una inferencia. La tarea 1.0 lo mide antes de tocar nada.

Dos bloqueos más, hallados al leer:
- **F5** (`app.rs` `physics_mode_toggle`) llama a `folded_from_pattern` con `RigidHint::Unknown`: repite `bar_hinge_solve` en el hilo principal, TAMBIÉN en escritorio.
- Con la pista lista, volver al 2D pone `drives = false` y la física reanuda el recorrido, que nadie ve.

### H2. El v3 de Hu Tao SÍ pliega; el defecto del borde es otro

Reproduje `border_assignment_foldable` en Python sobre `hutao.fold` (solo lectura):

- **v3** = (0, 415,31): sectores 45/45/45/45, M·M·M. El predicado dice que **pliega**, y es correcto: con sectores iguales todo pliega, como ya anota `assignment/table.rs:645`. Hu Tao tiene **0 de 45** abanicos de borde rotos.
- El conflicto TacoTortilla `[0,1,2]` de #2781 cae exactamente en otra cosa: la **tira** del borde izquierdo entre (0, 332,25) y (0, 359,94). Mide 27,7 entre tramos de 332,2 y 55,4, y sus dos pliegues son V y V. Es Big-Little-Big en 1D sobre el borde: los dos tramos largos caen del mismo lado del corto y se cruzan. Hay 4 tiras así en Hu Tao (2 por lado).
- Control con los que hoy pliegan: GenericMan16, Bookman y la grulla dan **0** tiras y **0** abanicos rotos.

**Consecuencia:** conectar solo `border_assignment_foldable` no señalaría nada en Hu Tao, y marcar v3 sería acusar a un vértice sano. El criterio «el v3 aparece entre los culpables» (propuesta y spec `mv-auto-assignment`) es inalcanzable con un predicado correcto y debe pasar a «las tiras de borde de Hu Tao aparecen entre los culpables».

## Decisiones de arquitectura

### D1. Cuándo se afina

Función pura en el módulo nuevo `client/src/refinement_policy.rs`:

| Estado de la figura (del patrón de ahora) | Puerta |
|---|---|
| `Idle` o `Computing`; `Ready` con pista `Pending`/`Computing` | `Wait` |
| Pista recorrible (`Complete` o `Partial`) | `Never`: suelta lo que hubiera |
| `Failed`, pista `Approximate`, o cancelado por el usuario | `Allowed` |
| Modelo ajeno al documento (`!shows_document`) | `Allowed` |

- Se mira `playable_track()`, no `drives`: `drives` es falso durante la transición 2D↔3D y en el 2D.
- Con `Allowed`, el orden es: `can_refine(cp)` (ya es bueno o no hay ancla → no arranca y SIN aviso) → estimación → arrancar o avisar.
- En el 2D el trabajo aplazable (recorrido y afinado) se PAUSA y se reanuda al volver. Si la huella del documento cambió, el afinado se libera.

*Descartado:* arrancar ya y soltarlo al llegar la pista. Es lo que hoy quema CPU, y en la web compite con la UI.

**Efecto que hay que saber:** en la app, un waterbomb con pista completa ya no se afina; la barra recorre el plegado certificado. La ganancia 12,95 % → 0,00 % se conserva en el motor (`editor-core/tests/refinement_test.rs`) y en la app cuando no hay pista.

### D2. Cómo se estima y qué pasa al superar el tope

| Opción | Pega | Decisión |
|---|---|---|
| Contar operaciones | No sabe la velocidad de la máquina ni de wasm | No |
| Sondear unas pasadas | Gasta afinado antes de decidir (la spec lo prohíbe) | No |
| **Escalar el coste ya medido del recorrido** | Necesita calibrar una razón | **Sí** |

- El cliente suma el tiempo de TRABAJO (no de pared: no cuenta la pestaña en segundo plano) de los pasos que construyeron el recorrido.
- El motor hace la cuenta: `300 pasadas × (fotogramas − 2) × coste por integración × REFINE_STEP_RATIO`. No lee ningún reloj.
- `REFINE_STEP_RATIO` arranca en 2 (derivado de las tablas de los docs de `physics.rs`: 1,6 en el 4×4 y 2,8 en el 2×2) y se calibra en la tarea 1.4. Aceptable si el error es ≤ 2×.
- **Tope: 120 s de trabajo.** Documentado en nativo: 4×4, 30 s; 5×5, 14 s; 6×6, 21 s. Hu Tao en web: 223 s por 18 pasadas, es decir ~3 700 s.
- **Red de seguridad:** al cerrar cada pasada, si el trabajo REAL supera el tope, `stop_refinement()` adopta la mejor candidata limpia si la hay y libera el resto.
- La estimación es una cota superior (el afinado suele parar por estancamiento). El sesgo es a propósito: antes no afinar que prometer un final que no llega.

Aviso, en el panel «Plegado» (no se ve si gobierna la pista):
> «Se muestra el plegado sin afinar: con este patrón, afinarlo tardaría demasiado.»

### D3. Sacar el build del hilo principal

| Opción | A favor | En contra | Decisión |
|---|---|---|---|
| **A. Build entero en un Web Worker** | La UI nunca se bloquea; cancelar es `terminate()`; mismo código en las dos plataformas | Serializar la sesión; segunda instancia wasm | **Sí** |
| B. Trocear el solver | Sin worker | Una SVD densa de 1432² no se trocea; reescribir el solver cambia resultados | No |
| C. Saltarse el rígido en patrones grandes | Barato | Cambia el veto rígido, que se decidió no tocar | No |

Detalles:

1. `compute_build` se muda a `figure-protocol/src/build.rs` como `run_build(cp, request, keep_going) -> Option<BuildOutcome>`. Viaja la `PhysicsSession` ya montada. Así el hilo principal no repite `bar_hinge_solve` (con solo el informe lo haría cuando la pista no es aplicable).
2. El cliente convierte `BuildOutcome` en el `BuildComputation` de siempre; `FoldModel::from_trajectory` sigue en el cliente.
3. **Un worker por ranura**: `Slot::Figure` y `Slot::Build`. Con uno solo, cancelar el build mataría la figura. El de build se termina al entregar, para devolver su memoria.
4. Escritorio: `AtomicBool`, `catch_unwind` y canal, como `final_figure::backend`. `bar_hinge_solve_with(cp, cfg, keep_going)` consulta la bandera antes de cada SVD, en cada iteración y en cada fotograma de Möller. La UI se libera al instante; la CPU, como tarde, al acabar la SVD en curso.
5. El recorrido sigue en el hilo principal, pero un paso pasa a ser UNA integración (1/8 de muestra). El trabajo aplazable se acota por tiempo (12 ms) con un máximo de 64 pasos, para que los patrones pequeños no tarden ocho veces más.
6. F5 reutiliza el `RigidHint` guardado en `PhysicsView`.

```
 clic → editor_build → EditorBuildTaskRes.start(job, cp)
          │ nativo: pool + AtomicBool      │ web: worker Slot::Build
          └───────────── run_build(cp, request, keep_going) ────────────┐
 «Cancelar» → flag = true / terminate() ; job olvidado ; feedback Idle  │
 editor_build_finish ← poll ← canal ← WorkerMsg::Built{job, outcome} ◄──┘
          │ job distinto o documento cambiado → se descarta
          ▼
 PhysicsView → recorrido a trozos → puerta D1 → estimación D2 → afinado | aviso
```

### D4. Diagnóstico del borde, aparte

Módulo nuevo `engine/src/border_fold.rs`, con dos comprobaciones:

- **Abanico** (`Fan`): `border_assignment_star` + `border_assignment_foldable`, con `LOCAL_ANGLE_TOLERANCE` y grado ≤ 16 (la recursión es exponencial). Un vértice que no se puede modelar (pellizco, corte) no se acusa.
- **Tira** (`Strip`): dos vértices de borde seguidos en el mismo lado recto, cada uno con UN pliegue perpendicular, con la misma M/V, y el tramo entre ellos estrictamente menor que sus dos vecinos. Es condición necesaria: no puede dar falsos positivos en geometría exacta.

**No se conecta en `flat_fold.rs:424` ni en `diagnose_flat`.** `mv_assign.rs:246-252` convierte todo `LocalFlatFold` en `PinnedVertices` (rechaza), y `molecule`, `box_pleating`, `layer_order` y `validate` usan `local_flat_foldability_check`. Se consulta solo en:
- `figure-protocol/run.rs` `report_verdict`, cuando YA no hay figura (`NotFlat`, `Unsatisfiable`, `Pinch`). Los culpables de borde van tras los locales y antes de las caras.
- `client/editor_validation.rs`: solo marcadores de los que fallan.

Así ningún patrón que hoy pliega puede pasar a rechazado: el veredicto se decide antes. Respeta el ADR-0009 (avisa, no veta).

Causas nuevas, al final del enum: `BorderFan` y `BorderStrip`, con texto propio. Reutilizar `local_class` daría «deben diferir en 2», que en el borde es falso.

### D5. Solver rígido rápido en patrones grandes (añadida tras la medida 2.0)

**Medido:** en Hu Tao, GM16, Bookman, el dragón y el 6×6 el coste es la QR densa con pivotes de cada paso de Newton, no la SVD de reserva. J tiene rango completo y 0,2 % de no nulos (Hu Tao).

**Decisión:** con `p >= 300` pliegues, la proyección de la semilla y el rango usan Cholesky dispersa con refinamiento, SOLO si certifica rango de columna completo. Si no lo certifica, el paso de hoy. Por debajo de 300, el código de hoy sin tocar: el 2×2_IDSC cambia de GDL con 1e-15 de ruido. La rama, el núcleo de 1 GDL y la continuación no cambian.

**Tope:** si la ruta rápida no certifica y `p > 1500`, el solver no entra en el álgebra densa (horas y gigas en los 12×12) y devuelve un error propio, «demasiado grande para comprobarlo». No es «0 GDL»: el informe no puede afirmar que el papel es rígido. Ningún patrón medido que hoy termina queda por encima (Hu Tao tiene 1432).

**Evidencia:** 556 casos, 453 de 1 GDL: 554 iguales, 2 distintos (Miura de libro 4×4, en la continuación, misma conductora y GDL) y ningún cambio de GDL. El control con 1e-15 de ruido da 11 distintos. Hu Tao 271 s → 0,4 s; GM16 23 s → 2,2 s; 15×15 → 3,4 s.

**Descartado:** QR dispersa de faer 0.24.4 (PANIC en el 12×12_PC, y en wasm tumba la app); COD (cambia GDL); SVD densa de faer (no gana); quitar el núcleo de J (cambia GDL).

## Contratos

```rust
// engine::physics
impl PhysicsSession {
    /// ¿Hay algo que ganar y un ancla válida? (las negativas de `begin_refinement`)
    pub fn can_refine(&self, cp: &CreasePattern) -> bool;
    /// Cota superior del afinado, a partir del trabajo que costó el recorrido.
    pub fn refinement_estimate(&self, build_work: Duration) -> Option<Duration>;
    pub fn stop_refinement(&mut self);    // adopta la mejor candidata limpia y suelta
    pub fn release_refinement(&mut self); // suelta sin adoptar
}
// client::refinement_policy
pub enum Gate { Wait, Never, Allowed }
pub enum Decision { Wait, Release, Start, SkipSilently, SkipCost }
// figure-protocol
pub struct BuildWireRequest { magic, protocol, job, cp, request }
pub enum BuildOutcome { Ready{cp, trajectory}, Physics{session, cp, report, reason}, Invalid{cp, report}, Failed(String) }
// WorkerMsg::Built { job, outcome } al final; PROTOCOL 7 → 8
```

- `Serialize`/`Deserialize` en `PhysicsSession` y sus piezas, `CollisionMesh`/BVH, `FoldTrajectory`, `ValidationReport` y sus violaciones. El afinado en curso, `#[serde(skip)]`.
- `PROTOCOL` forma parte del nombre del archivo en la caché de pistas (`track_disk_cache.rs:89`): subirlo obliga a recalcular UNA vez las pistas guardadas. Por eso se sube una sola vez en la fase.
- Todo compila en wasm32: ni hilos ni `std::time::Instant` en motor o protocolo (`Duration` sí). El cliente ya usa `bevy::platform::time::Instant`.

## Fase 1: cambios por archivo

| Archivo | Acción | Cambio |
|---|---|---|
| `engine/src/border_fold.rs`, `lib.rs` | Crear / modificar | Abanico y tira (D4) |
| `engine/src/physics.rs` | Modificar | API de D2; paso = una integración; serde |
| `engine/src/bar_hinge.rs`, `validate.rs` | Modificar | Variantes `_with(keep_going)`; serde. Las firmas actuales delegan |
| `engine/src/{ccd,fold_state,flat_fold,kawasaki,maekawa}.rs` | Modificar | Solo derives de serde |
| `figure-protocol/src/build.rs` | Crear | `run_build` |
| `figure-protocol/src/{lib,serve,run}.rs` | Modificar | Mensajes, protocolo 8, petición con marca propia, culpables de borde |
| `client/src/worker_slot.rs` | Crear | Cargador del worker por ranura, extraído de `final_figure_web.rs` |
| `client/src/final_figure_web.rs` | Modificar | Usa `Slot::Figure` |
| `client/src/build_task.rs` | Modificar | Canal + `job` + `cancel()`; corregir su doc sobre la web |
| `client/src/refinement_policy.rs` | Crear | D1 y tope |
| `client/src/physics_pacing.rs` | Modificar | Tope por tiempo para lo aplazable |
| `client/src/app.rs` | Modificar | `PhysicsView` (trabajo, huella, decisión, hint); `sync_physics_mesh` pasa de 5 a 7 parámetros; F5 |
| `client/src/{ui,ui_panel,editor_ui}.rs` | Modificar | `UiAction::CancelBuild`, botón junto a «Calculando el plegado…», feedback |
| `client/src/final_figure_ui.rs`, `final_figure.rs` | Modificar | Aviso de coste (`fold_panel` pasa de 14 a 15 parámetros; el límite es 16); textos de borde |
| `client/src/editor_validation.rs` | Modificar | Marcadores de borde que fallan |

## Pruebas (rojo → verde)

| Qué | Prueba que falla primero |
|---|---|
| Puerta D1 | Tabla completa de `gate(..)`. Mutación: cambiar `Wait` por `Allowed` la rompe |
| Decisión D2 | `decide(..)`: sin ancla → `SkipSilently`; 121 s → `SkipCost`; 119 s → `Start` |
| Sistema | `sync_physics_mesh` con pista `Computing` no afina; al llegar `Complete`, `!is_refining()` |
| Estimación | Pura: escala lineal con `build_work`; `None` sin recorrido. `#[ignore]`: error ≤ 2× en waterbomb 2×2 a 6×6 |
| Parada y liberación | Con candidata → `Adopted`; sin ella → el recorrido queda como estaba; siempre `!is_refining()` |
| Ganancia | `refinement_test.rs` sin cambios: extremo del waterbomb a 0,00 % |
| Trocear la muestra | Mismo proceso: recorrido por `step()` == `precompute_trajectory`; y un paso NO completa una muestra |
| Ritmo | `keep_stepping`: 64 con trabajo barato, corta a los 12 ms, 8 al animar |
| `run_build` | Miura → `Ready`; `non_rigid` → `Physics`; `keep_going` falso → `None` |
| Cable | Ida y vuelta de `BuildOutcome`; la sesión decodificada da los mismos pasos |
| Servidor | `serve_request` con petición de build → un solo `Built`; una petición de figura sigue igual |
| Cancelar | `cancel()` libera el hueco; un `Built` con `job` viejo no cambia modelo ni documento; el botón solo existe calculando |
| F5 | Con sesión de física viva, el hint es `SolveFailed` |
| Borde | `Fan`: 60/30/30/60 MMM falla, 45×4 MMM pliega. `Strip`: 5/1/3 VV falla, VM pliega, 3/3/5 VV no se acusa |
| Culpables | Patrón propio con una tira rota → `BorderStrip` antes que las caras, con su posición |
| No regresión | Generadores y grulla: 0 avisos de borde y mismo veredicto. `#[ignore]`: GM16 y Bookman 0, Hu Tao 4 tiras y v3 ausente |

El worker no lo cubre ningún test nativo. Se cierra con una prueba manual web: Hu Tao, «Simular en 3D», mover la vista, «Cancelar» y repetir, anotando las tareas largas (`PerformanceObserver`, `longtask`).

## Fase 2: banco

- **Archivo:** `figure-protocol/tests/sequence_bench_test.rs`, aparte de `stage_coverage_test.rs` (su corpus es fijo y tiene 1 348 líneas).
- **Corpus:** todos los `.fold` de `ORIGAMI_FOLD_DIR`, variable que ya existe. `ORIGAMI_IMG_DIR` hoy solo sirve al PDF del dragón (`dragon_pdf_test.rs:11`). El banco NO hereda la ruta personal por defecto: sin variable, escribe «OMITIDO» y sale. Nunca se commitea un patrón; el informe lleva el hash de cada archivo.
- **Requisito del usuario:** exportar a esa carpeta el dragón ya asignado y los checkerboards en `.fold`. El `dragon_drop_cp.fold` actual es el crudo.
- **Por patrón:** `run_build` (¿vetado por el rígido?) y `run_job_and_track_staged` en modo `Auto`.

| Métrica | Cálculo |
|---|---|
| % aproximado | Σ `arc[frame_last] − arc[frame_first]` de `metrics.approximate` (lo mismo que pinta la barra) |
| Estirado p99 | Máximo de `approximate[].strain_p99`; aparte, `strain_motion_p99_max` de los tramos físicos |
| % con traspaso | `pen_frames / frames`, y por separado dentro y fuera de los tramos aproximados |
| Tiempo | Segundos de build, figura y pista, más `work_units` (comparable entre máquinas) |
| Barra y veto | `arc` acaba en 1; `pen_end = 0`; «vetado por el rígido» |
| Operaciones | Por tramo aproximado: `op`, pliegues, `kind` (lo necesita la puerta de la fase 3) |

- **Salida:** tabla Markdown por consola y JSONL en `SECUENCIA_OUT`. `SECUENCIA_SOLO` filtra.
- **Criterios:** `figure-protocol/tests/fixtures/sequence_criteria.json`, con una función pura `evaluate(fila, criterios)` y un test NO ignorado que lo parsea. `serde_json` entra como dev-dependency solo para este archivo, nunca para el cable.

**Valores aprobados por el usuario el 2026-12-14**, como objetivos y no como límite: ningún patrón se rechaza por incumplirlos, y cada incumplimiento exige causa medida y soluciones evaluadas. Aproximado ≤ 25 % de la barra; estirado p99 ≤ 0,10; tiempo total ≤ 120 s la primera vez para ~500 pliegues; traspaso no mayor que la línea base; barra al 100 %; tolerancia entre repeticiones del 5 % relativo (tiempo, informativo). Ya se conocen cifras sueltas (Bookman 6/6, estirado 0,28-0,41): el JSON lo dice.

## Fase 3: candidatos y puerta (sin diseñar)

| Candidato | Ataca | Se elige si |
|---|---|---|
| Colapso con calendario por profundidad de capa | Etapas `Collapse` (box pleating: GM16) | ≥ 50 % de la barra aproximada del corpus es `Collapse` |
| Maniobras ORIZU que faltan (squash, pétalo, oreja de conejo) | Hitos que no se encuentran o invertidos que fallan | ≥ 50 % es de otras operaciones |

- **Puerta:** banco completo (sin filas omitidas del corpus mínimo), criterios con commit anterior y causa clasificada de cada tramo. Ningún grupo llega al 50 % → se empieza por el que más estira.
- **Prueba corta antes de construir:** en dos patrones, bajar el estirado p99 a la mitad sin subir el traspaso. Si no, se descarta con su medida.
- Si un patrón sale «vetado por el rígido», se reabre esa decisión antes de seguir.
- Los hitos conservan `op`, `creases` y `faces`: bastan para exportar diagramas más adelante.

## Orden de commits (uno por tarea, un PR por fase)

**PR 1**
1. `test`: medición nativa `#[ignore]` de Hu Tao (validación, SVD, Newton, montaje de sesión, muestra) y medida web de tareas largas. **Parada:** si el build no domina el bloqueo, se revisa D3.
2. `feat(engine)`: `can_refine`, estimación, parada y liberación.
3. `feat(client)`: puerta, tope y aviso. Con esto ya se puede entregar la parte (a).
4. `test(engine)`: calibración de `REFINE_STEP_RATIO`.
5. `perf(engine,client)`: un paso = una integración, y ritmo nuevo.
6. `feat(engine)`: `keep_going`.
7. `feat(engine)`: `border_fold`.
8. `feat(protocol)`: `run_build`, culpables de borde y protocolo 8, en un solo salto.
9. `feat(client)`: build por canal y «Cancelar» en escritorio; F5.
10. `feat(client)`: ranuras de worker y build en la web.
11. `feat(client)`: textos y marcadores de borde.

**PR 2:** criterios → banco → informe de línea base. **PR 3:** tras la puerta.

## Riesgos

| Riesgo | Mitigación |
|---|---|
| Los 200 s no son (solo) el build | Tarea 1 con parada |
| Estimación mala en otra máquina | Tope sobre trabajo real; entre el waterbomb y Hu Tao hay más de 50× |
| Serializar la sesión pierde un campo | Test de ida y vuelta que compara pasos, no solo campos |
| Memoria de dos instancias wasm | El worker de build se termina al entregar |
| Una integración de Hu Tao en web puede pasar de 12 ms (sin medir) | El banco web fija el umbral; si no cabe, el recorrido va al worker de build |
| Recalcular las pistas guardadas | Una sola subida de protocolo; se anota en las notas de versión |
| Avisos de borde en dibujos con ruido (dragón crudo: 4 abanicos) | Misma tolerancia que el interior; solo aviso |

**Reversión:** cada commit se revierte solo, salvo el 10, que depende del 8 y el 9. Sin migración de datos.

## Preguntas abiertas

- [x] **Corregir propuesta y spec** (H2): cambiar «el v3 de Hu Tao» por «las tiras de borde de Hu Tao». Bloquea la tarea 7, no las anteriores.
- [x] ¿Confirma el usuario los valores del JSON de criterios? Sí (2026-12-14), como objetivos.
- [ ] 12×12 y 5×5: J tiene núcleo de verdad y la ruta rápida no certifica. El tope de D5 es provisional: hay que investigar la causa y evaluar soluciones, no dejarlo como límite.
- [ ] ¿Puede exportar el dragón asignado y los checkerboards en `.fold`? Sin ellos no se cumple el corpus mínimo.
