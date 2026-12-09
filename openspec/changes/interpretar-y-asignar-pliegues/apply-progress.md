# Apply progress: asignacion-automatica-y-reparacion

Modo: Strict TDD. Store: openspec.

## Lote 0 — Spike BatSat/wasm — COMPLETO (0.1–0.7)

### Veredicto: BatSat 0.6.0 SIRVE (plan B no activado)

| Criterio (0.6) | Resultado |
|---|---|
| Compila en `engine` | si (`cargo test -p engine`, `clippy -D warnings` workspace) |
| `cargo check --target wasm32-unknown-unknown -p client` | verde (con `batsat = "0.6"` en `engine/Cargo.toml`; tambien verde al final con `sat.rs` en uso) |
| Asunciones | `solve_limited(&[Lit])`: `Unsat` bajo asuncion NO envenena el solver (despues `Sat` sin asunciones). Probado |
| Presupuesto / interrupcion por conflictos | **Sin setter publico** (`conflict_budget` es privado en `core.rs:166`). Se implementa con el gancho `Callbacks::stop` (el bucle lo consulta tras cada decision, `within_budget`, `core.rs:980`) y un contador de clausulas aprendidas (`on_new_clause`, una por conflicto con nivel > 0) en `Arc<AtomicU64>`. Con tope 5 devuelve `Undef` con <= 7 conflictos; con tope 20 000 corta en exactamente 20 000. `Undef` != `Unsat`. Incremental (despues se prueba `Unsat` sin tope) |
| Polaridad inicial | `new_var(upol, dvar)`; `lbool::new(true)` = «probar verdadero primero». Probado con 6 variables libres alternando (no trivial) |
| Licencia | MIT (`Cargo.toml` del crate) |

Atencion de diseno: `Lit::new(var, true)` en BatSat es el literal POSITIVO (codificacion invertida respecto a MiniSat). Queda encapsulado en `sat.rs` (`Lit` propio; el resto del motor no ve tipos de BatSat → plan B aislado como pide el diseno).

### Evidencia TDD

| Tarea | RED | GREEN | Triangular | Refactor |
|---|---|---|---|---|
| 0.1 dependencia | n/a (config); check wasm es la prueba | `cargo check --target wasm32-unknown-unknown -p client` verde | omitida: puramente estructural | — |
| 0.2 `sat_asunciones_presupuesto_y_polaridad` | 15 errores E0425/E0433 (`SatSolver`, `Lit`, `SatResult` inexistentes) | `1 passed` | 3 comportamientos en un test (asuncion Unsat + reutilizacion, presupuesto con palomar 8, polaridad alternada) | clippy `needless_range_loop` en el palomar: extraido a `tests::palomar` compartido con el spike |
| 0.3 / 0.5 mediciones | `#[ignore]` (necesitan fixtures de terceros) | ejecutados con `ORIGAMI_FIXTURES`, cifras abajo | n/a (mediciones) | — |

### Mediciones (Windows 11, release, un solo hilo; `ORIGAMI_FIXTURES=<scratchpad>`)

**0.3 Nativo `--release`, dragon (`spike_medicion_dragon`)**
- 284 vertices interiores: 250 con tabla (3 332 tuplas permitidas en total), **34 rotos por geometria** (Kawasaki a 0,1° o grado impar; coincide EXACTO con el 34 del prototipo), 0 sin comprobar.
- Codificar (planarizado ya hecho; tablas por el oraculo del motor + selectores): 30 ms.
- Resolver el resto: **0 conflictos**, 0,22–0,28 ms, con TODAS las polaridades probadas (dibujada, invertida, 5 semillas al azar). Es decir: sin los 34 rotos el patron se resuelve por propagacion unitaria pura.
- Consecuencia: S1 sobre el dragon completo es `Infeasible` por CLAUSULA VACIA en 0 conflictos (un vertice con tabla vacia); coherente con el diseno (`lower` = rotos por geometria).
- **µs/conflicto del dragon: NO MEDIBLE** (0 conflictos). No se inventa cifra.

**Hu Tao nativo (`spike_medicion_hu_tao`)**: 962 interiores, 962 con tabla (4 810 tuplas), 0 rotos; codificar 41 ms; resolver 1–2 conflictos en 0,37–0,94 ms (190–470 µs/conflicto, pero es coste de la propagacion inicial repartido entre 1-2 conflictos, no un coste por conflicto).

**Carga sintetica densa en conflictos, nativo release (`spike_conflictos_palomar`)**, 3 ejecuciones: PHP(9,8) 3,46–3,49 µs/conflicto; PHP(10,9) 4,02–4,08 µs/conflicto (20 000 conflictos en 69–82 ms).

**0.4 wasm (arnes FUERA del repo: `scratchpad/wasm_harness`, cdylib `wasm32-unknown-unknown` ejecutado en Node 24 / V8, reloj `performance.now` de JS; sin navegador ni wasm-bindgen)**
- PHP(9,8): 3,61–4,51 µs/conflicto; PHP(10,9): 4,46–4,75 µs/conflicto. Relacion wasm/nativo: **~1,0–1,2x** (en esta maquina y V8).
- Dragon completo en wasm (cargar JSON + planarizar 3–11 ms) + tablas y codificar 25–33 ms (total acumulado) + resolver ~0 ms: **~25–30 ms de punta a punta, 0 conflictos**.
- Medicion hecha con `cargo +1.97.1 build --release` del arnes en el scratchpad (unica compilacion «build» del lote: es el instrumento de medida, no una verificacion; el repo solo se verifico con test/check/clippy).

**Que NO se pudo medir y como cerrarlo**
1. µs/conflicto sobre instancias REALES: los fixtures no generan conflictos con S1. Se cierra en el Lote 3 (S2 con totalizer y descenso por asunciones SI es denso en conflictos): `medir_dragon_s2_minimo` debe imprimir µs/conflicto real en nativo y repetir el arnes wasm con esa instancia.
2. Navegador real (Chrome/Firefox, `trunk serve`): solo V8 en Node. Un telefono/portatil lento puede ser 2–3x peor. Cerrarlo con una build web del cliente y `performance.now` alrededor de `step` en el Lote 2 (tarea 2.10).
3. La rebanada web de D5 NO queda fijada. Cifra orientativa con la unica medida firme (carga sintetica pequena, <= 4,75 µs/conflicto en wasm): 2 000 conflictos ≈ 9,5 ms (cabe en 16 ms), PERO las instancias reales tienen mas clausulas por propagacion (Hu Tao: ~0,4 ms por 1–2 conflictos), asi que la proporcion real puede ser peor. Recomendacion: mantener 2 000 como PUNTO DE PARTIDA y que `step` web se pueda ajustar por tiempo medido de fotograma; recalibrar con (1).

**Hallazgo que afecta al diseno (D5/Lote 2):** construir las tablas + codificar cuesta ~25–30 ms en wasm en el dragon (y ~40 ms nativo en Hu Tao) — MAS que un fotograma de 16 ms — y ocurre ANTES del primer conflicto. `AssignmentSearch::new` debe poder trocearse (p. ej. N vertices por `step`), o la web tendra un tiron unico de 1–3 fotogramas. Recomendado: fase de «construir» incremental dentro de `step`.

**0.5 Residuo de Kawasaki en (1e-9 rad, 0,1°] (cierra Open Question 2)** (`spike_residuo_kawasaki`, vertices interiores, `kawasaki_check(cp, 1e-9)`):

| Fixture | Interiores | <= 1e-9 | **(1e-9, 0,1°]** | > 0,1° | grado impar |
|---|---|---|---|---|---|
| dragon | 284 | 133 | **117** | 24 | 10 |
| Hu Tao | 962 | 962 | **0** | 0 | 0 |

Lectura: en el dragon, 117 de 250 vertices «arreglables» (47 %) tienen un residuo que el validador en vivo a 1e-9 marcaria como Kawasaki pero que el asignador certifica a 0,1° (los 24 + 10 = 34 restantes son los rotos por geometria). En Hu Tao no hay diferencia alguna. Decision pendiente para el Lote 1/2 (no tomada aqui): el aviso ADR-0009 seguira apareciendo en 117 vertices del dragon tras «Asignar M/V»; hay que decidir si el informe lo explica («certificado a 0,1°») o si el validador en vivo acepta la tolerancia del asignador. Cualquier cifra del dragon en un documento NO reimportado sale de la planarizacion de `engine::planar` sobre el `.origami` ya guardado (el mismo camino que `to_crease_pattern`).

### Archivos
| Archivo | Accion |
|---|---|
| `engine/Cargo.toml` | `batsat = "0.6"` |
| `Cargo.lock` | batsat 0.6.0 + bit-vec 0.5.1 (transitiva; coexiste con la 0.8.0 ya presente) |
| `engine/src/lib.rs` | `pub mod assignment;` |
| `engine/src/assignment/mod.rs` | nuevo (`pub mod sat`, `#[cfg(test)] mod spike`) |
| `engine/src/assignment/sat.rs` | nuevo: `SatSolver`, `Lit`, `SatResult`, presupuesto por `stop` |
| `engine/src/assignment/spike.rs` | nuevo, solo tests `#[ignore]`: mediciones 0.3/0.5 y palomar |

### Verificacion de cierre
`cargo fmt --all -- --check` OK · `cargo clippy --workspace -- -D warnings` OK (workspace completo, client incluido; `cargo clippy -p engine --all-targets` tambien) · `cargo check --target wasm32-unknown-unknown -p client` OK · `cargo test -p engine --lib assignment`: 1 test activo OK, 4 `#[ignore]`.

### Pendiente / siguiente
Lote 1 (S1 solo lectura). Tener en cuenta: tabla incremental en `step` (hallazgo arriba), tolerancia 0,1° vs validador a 1e-9, `sat.rs` ya expone `SatSolver::{new, new_var, add_clause, solve(asunciones, Option<conflictos>), value, conflicts}`.

## Prerrequisitos P1-P3 — CERRADOS (2026-11-22)

### P1.5 — prueba manual web (usuario)
Sobre `staging` b5da74d, carpeta `origami-patterns-integracion`. Checklist:
- [x] Versión web con `trunk serve`: el Web Worker de la figura calcula en el navegador.
- [x] Importar un patrón plegable y plegar: la barra llega al 100 % sin congelar la ventana.
- [x] Dragón de Lang: un único aviso de montaña/valle que nombra «Calcular montes y valles».
- [x] Abrir un proyecto desde el gestor: la rejilla no desaparece.
- [x] Escritorio: mismo recorrido.
Veredicto del usuario: «probé la web y todo funciona». PARADA P superada; arranca el Lote 1.

## Lote 1 — Motor: rol, dominio y tablas locales — 10 de 10 tareas (1.4 cerrada con criterio ajustado el 2026-12-07)

Modo: Strict TDD. Rama `wip/lote-1` (worktree aparte, base f7b5c34). Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 --lib <filtro>`.

### Evidencia TDD

| Tarea | RED (razón correcta) | GREEN | Mutación (tras verde) |
|---|---|---|---|
| 1.1 `crease_role_serde_ida_y_vuelta` | E0425/E0433: `CreaseRole` no existe | `role.rs`, 1 passed | `#[default]` en `Free` → FALLA |
| 1.2 `dominio_por_rol` | E0425/E0422: `crease_domain`, `CreaseDomain`, `FoldDomain`, `MvDomain` no existen | `domain.rs`, una aserción por fila de D3 | quitar la guarda `Reference if !promoted` → FALLA |
| 1.3 `modo_estructural_solo_con_rol_estructural` | E0425: `structural_mode` no existe | `domain.rs` | quitar `Reference` del modo → FALLA |
| 1.4 `borde_predicado_contra_oraculo` (+ `..._en_abanicos`, `el_oraculo_de_capas_cambia_con_el_giro_y_la_tira_no`) | E0425: `border_assignment_foldable`, `border_assignment_star` no existen | `flat_fold.rs`; tiras 756/756 y abanicos (proptest 1024; probado con 4096 y 8192) sin discrepancias con la tira | crimp sin M/V opuestas, crimp sin mínimo, extremo izquierdo sin comparar, sin extremo derecho, estrella de borde arrancando en el otro borde → las 5 FALLAN |
| 1.5 `tabla_interior_igual_assignment_foldable`, `tolerancia_unica_local` (+ `tabla_de_borde_igual_predicado`) | E0425/E0433: `build_tables`, `LocalTables`, `LOCAL_ANGLE_TOLERANCE`, `assignment_star`… no existen | `table.rs` | reducción interior sin sumar, tolerancia 1e-9, «todo sin plegar» prohibido, reducción de borde corrida un sector → las 4 FALLAN |
| 1.6 `grado_ternario_sobre_10_es_unchecked` | E0425/E0599: `MAX_TERNARY_DEGREE`, `Unchecked`, `unchecked()` no existen | `table.rs` | `>=` en vez de `>`; contar también los fijados → FALLAN |
| 1.7 `tabla_vacia_reporta_impar_y_kawasaki` | E0599: `OddDegree`, `Kawasaki`, `Assignment`, `not_flat` no existen | `table.rs` | `kawasaki_ok` siempre falso; impar no detectado → FALLAN |
| 1.8 `cache_por_huella_misma_salida` | E0425/E0422: `build_tables_with`, `TableParams` no existen | `table.rs`; primera versión ROJA por el test (Miura 3×3: 0 aciertos, ver abajo) | huella sin sectores y sin valores → FALLAN; huella sin `kind` sobrevive: mutante EQUIVALENTE (interior tiene `d` sectores y borde `d+1`, la longitud ya los separa) |
| 1.9 `tablas_troceadas_mismo_resultado` | E0433: `TableJob`, `TableStatus` no existen | `table.rs` | ignorar el presupuesto; `into_tables` a medias → FALLAN |

Errores de TEST corregidos por el camino (no del código): (a) 1.5 aplicaba los bits de la tupla por índice de crease y no por posición polar de la estrella; (b) 1.5 borde exigía una tupla prohibida por caso, y con sectores iguales en 1D todo pliega (correcto): la no-vacuidad pasó a ser global; (c) 1.8 pedía aciertos de caché en el Miura 3×3, cuyos 5 vértices enumerados tienen bits de sectores distintos: los aciertos se exigen en una rejilla 4×4 (≥ 18) y se añadió un patrón con dos estrellas de mismos dominios y distintos sectores para que la huella tenga que separarlos.

### 1.4 — Hallazgo: el resolvedor de capas no es invariante por giro en abanicos de borde

El predicado de borde (`border_assignment_foldable`: 1D abierto, crimps + dobleces de extremo, Arkin et al. CGTA 2004 §3, con backtracking como `crimp_foldable`) coincide con `FlatLayerJob` en TODAS las tiras (756 casos exhaustivos: 1–3 pliegues, paneles 1/2/3, toda M/V) y en los abanicos al azar. Pero el criterio literal «cero discrepancias con `FlatLayerJob` en abanicos d ≤ 6» NO se puede cumplir, porque el oráculo en abanicos da veredictos que dependen de la orientación:

| Abanico (×5°, vértice de borde, papel = polígono inscrito) | M/V | Tira equivalente (exacta) | Predicado | `FlatLayerJob` sobre el abanico |
|---|---|---|---|---|
| `[14,7,3,3,9]` | V·M·V·V | Unsatisfiable | no pliega | `Solved` sin girar; `Unsatisfiable` girado 0,1 / 0,37 / 1 / 2,5 rad |
| `[10,5,5,5,2,2,7]` | V·V·V·M·V·V | Unsatisfiable | no pliega | `Solved` solo girado 0,37 y 0,47 rad; `Unsatisfiable` en los otros seis giros |

Además: con papel CUADRADO el oráculo da `Err(Constraints(MissingVariable{TortillaTortilla}))`, y con el polígono inscrito `MissingVariable` en 15 de 3000 abanicos al azar (0,5 %). Inestables por giro con los giros {0,37; 2,5; 4,4}: 0 de 3000 en esa muestra (aparecen ~1 cada varios miles de casos de proptest). A mano tampoco pliegan: tras el crimp del par igual quedan dos solapas largas con la misma M/V a ambos lados de una corta, y cada una tendría que atravesar el pliegue de la otra; y en un abanico sobre papel convexo la plegabilidad del patrón es la del vértice (el papel es estrellado desde él).

Qué hace el test (sin ajustar el predicado al oráculo): el predicado debe coincidir SIEMPRE con la tira equivalente (oráculo exacto, coordenadas enteras) y con el abanico 2D cuando este da el MISMO veredicto en los tres giros. `el_oraculo_de_capas_cambia_con_el_giro_y_la_tira_no` fija los dos casos y el defecto (si un día el oráculo se arregla, ese test avisa). La estrella de borde se comprueba en los tres giros, uno en (π, 2π) para cubrir las dos ramas del arco del papel.

**Decisión del usuario (2026-12-07): aceptar el criterio** «tira exacta siempre + abanico 2D donde es estable por giro» y cerrar 1.4; la investigación del defecto de `flat_layers` queda como tarea 2.0 con parada antes de 2.5. Las opciones que se consideraron: aceptar este criterio («tira exacta siempre + abanico 2D donde es estable por giro»), o investigar el defecto de `flat_layers` (veredicto `Solved` falso: riesgo de SOLIDEZ del oráculo global que el diseño usa en D5; probablemente coincidencias casi exactas de bordes plegados que el overlay no ve con su `eps`). No se ha tocado `flat_layers`.

### Decisiones tomadas (consistentes con design, no estaban escritas)

- `Free` (sin convención) no figura en la tabla D3: dominio = pliega siempre, M/V libre (lo que hace hoy el asignador).
- «Referencia promovida» llega como parámetro: `crease_domain(role, promoted: bool)`; `promoted` solo afecta a `Reference`.
- Tabla local sobre el producto de dominios por pliegue; `Contour` es localmente {M, V}: la paridad con UNA `P` global queda para la codificación SAT (2.3).
- Un pliegue sin dominio (`None`: borde o referencia sin promover) en una estrella = «sin plegar» fijo (no pliega ni cambia de estado).
- «Grado efectivo con estado ternario» = pliegues de la estrella con MÁS DE UN valor local (los `MvReal` fijados no multiplican la enumeración). > 10 ⇒ `Unchecked{degree}`.
- Tabla vacía: `OddDegree` si toda elección de pliegues deja grado impar; `Kawasaki{residual}` (el menor) si toda elección par incumple Kawasaki; `Assignment` si la geometría admite alguna y las M/V fijadas no pliegan (único motivo posible en el borde). El tercer motivo no estaba en la tarea, pero sin él una tabla vacía por `MvReal` no tendría explicación honesta.
- `Unmodellable(FlatFoldViolationKind)`: estrella no modelable (degenerada, borde en interior, pellizco con ≠ 2 bordes, pliegues a ambos lados de los bordes).
- Caché: huella EXACTA (bits de los sectores en orden polar + valores locales + tipo): nunca puede cambiar la salida. No es invariante por rotación (posible mejora si se mide que hace falta).
- `TableJob`: una unidad = un vértice del patrón (también los que no tienen tabla); `build_tables` = job con `step(u64::MAX)`.
- `LOCAL_ANGLE_TOLERANCE = 1e-6` (D4/specs/tareas coinciden). Consecuencia conocida: parte de los 117 vértices del dragón con residuo en (1e-9, 0,1°] saldrán `Empty(Kawasaki)` hasta aceptar el ajuste a rejilla (Lote 4/11).

### Desviación del texto del usuario

`assignment_star` se añadió con el texto pedido, salvo el tipo de retorno: `clippy -D warnings` lo rechaza por `type_complexity` (no solo por código muerto). Se definió `pub(crate) type StarParts = (Vec<CreaseId>, Vec<bool>, Vec<f64>);` y la firma es `-> Result<StarParts, FlatFoldViolationKind>` (igual en `border_assignment_star`). La copia sin commitear del usuario en `engine/src/flat_fold.rs` tendrá un conflicto pequeño en esa línea: quedarse con la de esta rama.

### Otros cambios en `flat_fold.rs`

- Guarda de geometría de `build_star` extraída a `check_incident_geometry` + `first_incident` (compartida con la estrella de borde). Sin cambio de comportamiento: `flat_fold_test` 25/25, `mv_assign_test` 14/14.
- `kawasaki_residual` pasa a `pub(crate)` (motivo `Kawasaki` de 1.7).

### Archivos
| Archivo | Acción |
|---|---|
| `engine/src/assignment/role.rs` | nuevo: `CreaseRole` |
| `engine/src/assignment/domain.rs` | nuevo: `CreaseDomain`, `FoldDomain`, `MvDomain`, `crease_domain`, `structural_mode` |
| `engine/src/assignment/table.rs` | nuevo: `LOCAL_ANGLE_TOLERANCE`, `MAX_TERNARY_DEGREE`, `LocalTuple`, `LocalVerdict`, `EmptyReason`, `VertexTable`, `LocalTables`, `TableParams`, `TableStats`, `TableJob`, `build_tables(_with)` |
| `engine/src/assignment/mod.rs` | módulos nuevos y doc |
| `engine/src/flat_fold.rs` | `assignment_star`, `StarParts`, `border_assignment_foldable`, `border_assignment_star`, guarda compartida, tests de borde |

### Verificación de cierre
`cargo fmt --all -- --check` OK · `cargo clippy --workspace -- -D warnings` OK · `cargo clippy -p engine --all-targets -- -D warnings` OK · `cargo check --target wasm32-unknown-unknown -p client` OK · `cargo test -p engine --profile ci -j 2 --lib`: 93 passed, 5 ignored (los 4 spikes + 1 previo) · `--test mv_assign_test --test flat_fold_test`: 14 + 25 OK. Tests nuevos del lote: 13 (1 en `role`, 2 en `domain`, 7 en `table`, 3 en `flat_fold`; dos de ellos extra a las tareas: `tabla_de_borde_igual_predicado` y `el_oraculo_de_capas_cambia_con_el_giro_y_la_tira_no`).

### Siguiente
Lote 2 empieza por 2.1 (medir el dragón con `work_cap` 400, PARADA M). Antes, decidir 1.4 (criterio del oráculo / defecto de `flat_layers`): el bucle global de 2.x confía en `FlatLayerJob` como oráculo, y aquí se ha visto que puede decir `Solved` donde no hay plegado.

## Lote 2 — 2.0: el oráculo de capas no era invariante por giro — CERRADA (arreglada)

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion` (base a07dc7c). Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 <filtro>`.

### Causa medida

NO estaba en las restricciones ni en el solver: el GRAFO DE SOLAPAMIENTO (`flat_layers::overlay`) salía equivocado, y el `eps` adaptativo de Flat-Folder lo aceptaba. Flat-Folder prueba `eps = d/2^i` (i = 3, 4, …) y toma el primer `i` de la primera racha de 3 barridos con los MISMOS CONTEOS de puntos y segmentos. Los conteos no bastan: medido barrido a barrido (`i`, V, E, distancia máxima de un extremo de segmento a la recta de una línea que lleva):

| Caso | Qué pasaba | Medida |
|---|---|---|
| A. `[14,7,3,3,9]`×5° V·M·V·V, inscrito, sin girar | `i=3` funde dos cuerdas que forman 5° (comparten el punto de 35°) con los MISMOS conteos (12 V, 21 E) que `i=4..19`; se elegía `i=3` | fusión 2,3e-2 en `i=3` frente a 2,9e-16 en `i≥4`; con giro 1 `i=3` da 11/19 y se elige `i=4`. Falta la taco-tortilla `[0,1,4]` (el pliegue de 70° de las caras 0-1 con la cara 4 en medio) ⇒ `Solved` falso. El caso `[10,5,5,5,2,2,7]`: igual, `i=3` elegido solo con giros 0,37 y 0,47 (fusión 1,65e-2) |
| B. `[7,9,11,9]` todo V, inscrito, girado 2,5 | `i=6,7,8` dan el MISMO grafo equivocado (9 V, 15 E): el pliegue casi horizontal (pendiente 0,03) pierde su último tramo y el cruce con la cuerda 4; el bueno (10/18) sale con `i≥11` | la línea 6 queda cubierta hasta 0,93 de 1 ⇒ celdas con caras mal asignadas ⇒ `Err(Constraints(MissingVariable{TortillaTortilla, [0,1,2,2]}))` |
| C. `[10,7,4,4,6,2,3]` todo V, CUADRADO, girado 2,5 (lo halló el proptest con 8192 casos) | `i=3,4,5` dan el MISMO grafo (17 V, 28 E) en que el segmento de dos pliegues COLINEALES de distinta longitud (casi horizontales) pasa por encima del extremo del corto y de un cruce sin partirse; el bueno (17/30) es estable de `i=6` a `i=23` | dos puntos a 3e-16 y 5e-16 de la recta del segmento, en su interior ⇒ `MissingVariable` |

Lo común: el barrido de Flat-Folder decide con un `eps` TOLERANTE (orden por `y` con `eps`, «en la recta» con `eps`), y con un `eps` grueso produce grafos equivocados que pueden ser estables por conteo, o incluso idénticos, en tres `eps` seguidos. Depende del giro porque el giro cambia qué rasgos quedan casi horizontales y qué `eps` da conteos repetidos.

### Hipótesis refutadas (con su medida)

- «Coincidencias casi exactas de bordes plegados que el overlay no ve con su `eps`» (la inicial): REFUTADA. Las coincidencias exactas (dos pliegues plegados sobre la misma recta, ±1e-16) se funden bien en todos los `eps` (fusión 2,9e-16). El fallo es el CONTRARIO: el `eps` grueso funde o desordena lo que NO coincide (cuerdas a 5°, 2,3e-2 de separación).
- «El solver o las restricciones construyen mal los taco-tortilla»: refutada; con el grafo bueno (`i=4`) salen exactamente las 6 taco-tortilla del giro 1 y `Unsatisfiable`.
- «Los veredictos falsos y los `MissingVariable` son el mismo mecanismo»: refutada por medida. Sobre 3000 abanicos × 4 giros × 2 papeles (24 000 llamadas) antes del arreglo: 4 veredictos distintos de la tira (todos con fusión en el `eps` elegido) y 29 `MissingVariable` de restricciones, 16 de ellos SIN fusión (eran los casos B y C).
- «Basta con exigir que cada extremo de segmento quede a ≤ 2·eps de sus líneas»: probado y RETIRADO: no cambió nada en la muestra (las fusiones que quedan son ≤ 0,6·eps en el `eps` elegido) y ningún test lo exige.

### Arreglo (desviación nº 8 de Flat-Folder, documentada en `flat_layers/mod.rs` y `overlay.rs`)

En `PointsSegmentsBuilder::step`:
1. La racha exige el MISMO grafo (`GraphPrint`: nº de puntos + multiconjunto de las listas de líneas de cada segmento), no solo los conteos. Arregla A.
2. Un barrido cuenta como «no cierra» si su grafo no CUBRE cada línea de punta a punta (`covers_lines`, intervalos proyectados con tolerancia 2·eps; un segmento puede pasar del extremo: colineales encadenadas) o NO ES PLANO (`point_inside_segment`: ningún punto a menos de `eps/1024` de la recta de un segmento en su interior; búsqueda por el eje más estrecho, sin O(P·E)). Arregla B y C.
3. El `eps` final es el primero de la mejor racha (un barrido ya validado; el barrido es determinista). Si no hay ningún barrido válido queda el respaldo original (`eps_i = 2`), como en Flat-Folder.

Los 5 fixtures dorados de Flat-Folder (`chords8/14/30`, `fan`, `overlap`) conservan `eps_i`, puntos, segmentos y celdas bit a bit. El corpus de 741 ejemplos de Flat-Folder NO está en el repo: no se ha podido comparar (ver riesgos).

### Resultado medido (misma muestra de 24 000 llamadas, deterministas)

| | antes | después |
|---|---|---|
| veredicto distinto de la tira (inscrito / cuadrado) | 0 / 4 | 0 / 0 |
| `Constraints(MissingVariable)` | 13 / 16 | 0 / 0 |
| otros errores (`Solver(MissingVariable)`, `State(BadInput)`) | 4 / 6 | 1 / 0 |

Además el proptest de abanicos con 8192 casos (× 3 giros × 2 papeles = 49 152 llamadas): VERDE.

Residuos (NO arreglados, medidos):
- 1 de 24 000: `[7,4,5,7,3,5,5]` M/V `V·M·M·M·M·V`, inscrito, girado 4,4 ⇒ `Err(Solver(MissingVariable{0,1}))`. Hay un rasgo REAL de ~1e-5 (con `eps ≤ 8e-6` aparecen 2 puntos más: 27/52 frente a 25/48) y el `eps` elegido (`d/1024`) lo funde. Es un ERROR (el oráculo no decide), no un veredicto falso.
- 185 de 24 000 grafos elegidos tienen un segmento de UNA línea con un extremo desplazado 1e-5…1,5e-2 (≤ 0,6·eps): el barrido funde dos puntos distintos más cercanos que `eps`. Es la semántica misma del `eps` de Flat-Folder; 0 efectos en el veredicto medido.

### Evidencia TDD

| Test | RED (razón correcta) | GREEN |
|---|---|---|
| `flat_layers_overlay_test::el_eps_adaptativo_no_funde_rectas_distintas_aunque_los_conteos_coincidan` (líneas literales del caso A: no depende de `cos`/`sin` de la plataforma) | «el segmento 8 se aparta 2,275e-2 de la línea 2» | ok |
| `…::el_eps_adaptativo_no_acepta_un_grafo_que_pierde_un_tramo_de_linea` (caso B) | «la línea 6 queda cubierta hasta 0,930 de 1» | ok |
| `…::el_eps_adaptativo_no_acepta_un_segmento_que_pasa_por_encima_de_un_punto` (caso C) | «el punto 6 cae dentro del segmento 11 (a 3,15e-16 de su recta)» | ok |
| `flat_fold::tests::el_oraculo_de_capas_es_invariante_por_giro_en_abanicos` (sustituye a `el_oraculo_de_capas_cambia_con_el_giro_y_la_tira_no`: los casos A, A' y B en 9 giros deben dar el veredicto de la tira) | `[14,7,3,3,9]` girado 0: `Some(true)` y se esperaba `Some(false)` | ok |
| `flat_fold::tests::borde_predicado_contra_oraculo_en_abanicos` (proptest; ya NO exime los giros inestables; añade papel CUADRADO; `Constraints(_)` = fallo) | contra el overlay ORIGINAL: cuadrado girado 4,4, `[7,9,9,11]` M·M·M, otro veredicto | ok con 1024 (CI) y con 8192 casos |

`engine/proptest-regressions/flat_fold.txt` (nuevo, generado por proptest) guarda los dos casos mínimos hallados; se commitea para que se reprueben siempre.

Además, dos tests unitarios en `overlay.rs` (`cobertura_exige_toda_la_linea_sin_huecos`, `la_huella_distingue_el_numero_de_puntos`): añadidos tras la mutación, porque los barridos reales no producen esos fallos.

Mutaciones (tras verde; cada una restaurada después):

| Mutante | Resultado |
|---|---|
| M1 huella = solo conteos (el criterio de Flat-Folder) | CAZADO (`…no_funde_rectas_distintas…`) |
| M2 sin `covers_lines` | CAZADO (`…pierde_un_tramo_de_linea`) |
| M3 sin la comprobación del extremo final | CAZADO (ídem) |
| M4 sin `point_inside_segment` | CAZADO (`…pasa_por_encima_de_un_punto`) |
| M5 sin comprobar huecos intermedios | sobrevivió a los de integración → CAZADO por `cobertura_exige_toda_la_linea_sin_huecos` |
| M6 tolerancia de cobertura 0 | CAZADO (casos A y B) |
| M7 huella sin el nº de puntos | sobrevivió → CAZADO por `la_huella_distingue_el_numero_de_puntos` |
| M8 buscar candidatos por el eje ANCHO | sobrevive: EQUIVALENTE (el intervalo del eje ancho también contiene todos los puntos del segmento; solo cambia el coste) |

### Tests corridos (todos `--profile ci`)

- `cargo test -p engine --profile ci --lib`: 95 passed, 5 ignored (los mismos de antes; +2 unitarios del overlay).
- Integración `engine` (15 archivos: `flat_layers_{cells,constraints,math,overlay,search,solver,sweep_status}`, `flat_figure_{thickness,triangulate,verify,zfield}`, `flat_fold_test`, `flat_diagnosis_test`, `flat_portability_test`, `mv_assign_test`): 195 passed, 0 failed.
- `cargo test -p figure-protocol --profile ci` (huellas doradas de la figura, que pasan por el resolvedor de capas): 83 passed, 31 ignored, 0 failed.
- Proptest de abanicos con 8192 casos (una vez, cambio temporal revertido): ok.
- Muestra al azar de 24 000 llamadas (arnés temporal fuera del repo): tabla de arriba.
- `cargo fmt --all -- --check` y `cargo clippy -p engine --all-targets --profile ci -- -D warnings`: ok.

Commit: `6066511 fix(engine): el eps adaptativo del overlay solo acepta grafos fieles a las líneas`.

### Archivos
| Archivo | Acción |
|---|---|
| `engine/src/flat_layers/overlay.rs` | `GraphPrint`, `covers_lines`, `point_inside_segment`, `T_JUNCTION_FRACTION`; la racha de `PointsSegmentsBuilder` compara grafos y descarta los no fieles; doc de la desviación |
| `engine/src/flat_layers/mod.rs` | desviación nº 8 en la doc del módulo |
| `engine/src/flat_fold.rs` | test de invariancia (sustituye al que fijaba el defecto), `abanico_cuadrado`, proptest sin exención y con papel cuadrado |
| `engine/tests/flat_layers_overlay_test.rs` | `assert_fiel` (sin fusión, cobertura, planaridad) y 3 tests con líneas literales |
| `engine/proptest-regressions/flat_fold.txt` | nuevo (semillas de proptest) |

### Riesgos
- El `eps_i` puede ser MÁS FINO que el de Flat-Folder donde el grueso daba un grafo no fiel; el corpus de 741 ejemplos con que se validó el port no está en el repo y no se ha recomparado. Lo que SÍ se ha comprobado: 5 fixtures dorados bit a bit y todos los tests de `flat_layers_*`, `flat_figure_*`, `flat_fold`, `mv_assign`.
- Coste: `point_inside_segment` ordena los puntos dos veces por barrido y busca por el eje estrecho; en rejillas (box pleating) el candidato por segmento es una fila. No se ha medido en el patrón de 1428 caras.
- Si NINGÚN barrido es fiel, el respaldo (`eps_i = 2`) es el original y no se valida: no se ha encontrado un caso así.

### Siguiente
2.1 (medir el dragón con `work_cap` 400, PARADA M). El oráculo global de D5 queda sin los veredictos falsos medidos; queda el residuo de rasgos por debajo del `eps` (error, no veredicto).

## Lote 2 — 2.1: medir el dragón con `work_cap` 400 — MEDIDA, BLOQUEADA POR EL FIXTURE (PARADA M pendiente de decisión)

Modo: Strict TDD (la 2.1 es una medición `#[ignore]`: sin RED/GREEN; el test compila, es determinista y deja los números impresos). Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion`. Máquina: Intel Core i5-14400, 31,8 GB, Windows 11. Perfil de TODAS las cifras: `--profile ci` (release + debug-assertions + overflow-checks), `-j 2`; nunca debug.

Comando: `ORIGAMI_DRAGON_PROJECT=<project.origami del dragón> CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 --test dragon_capas_test <filtro> -- --ignored --nocapture --test-threads=1`. Archivo nuevo `engine/tests/dragon_capas_test.rs` (no existía: el diseño lo citaba como fuente de los 0,8 s, pero ese test no está en el repo ni en el historial de git).

### 2.1 tal como está escrita: NO SE PUEDE medir el trabajo de búsqueda

`MvAssignJob::new` sobre el dragón con TODOS los pliegues libres (los contornos de borde `B` no cuentan) y `work_cap` por defecto (400):

| Dragón | Veredicto | Unidades | Tiempo (7 reps, mediana / min / max) |
|---|---|---|---|
| FOLD importado `fold-255c3e0/dragon_drop_cp.fold` (324 vértices, 717 pliegues, 394 caras) | `NotFlat`: 298 hallazgos = 149 `LocalFlatFold` + 149 `VertexHolonomy` (vértice 15: 0,031 de desplazamiento) | 0 | 1,01 / 0,97 / 1,29 ms |
| `project.origami` «dragon» del usuario (mismo patrón planarizado) | idéntico (298 hallazgos) | 0 | 1,09 / 1,04 / 1,22 ms |
| ídem con `rel_tolerance` 1e-3 (≈ 0,1°) | `NotFlat`: 185 = 2 `DegenerateCrease` + 149 `LocalFlatFold` + 34 `VertexHolonomy` | 0 | 1,08 ms |
| ídem con `rel_tolerance` 1e-4 | `NotFlat`: 237 = 149 + 88 | 0 | 1,26 ms |
| ídem ajustado a la rejilla de 22 (44 con medios) y trazos colapsados descartados (318 vértices, 711 pliegues) | `NotFlat`: 152 = 76 `LocalFlatFold` + 76 `VertexHolonomy` | 0 | ~1 ms |

Lectura: el dragón que hay en disco NO PLIEGA PLANO ni con tolerancia holgada ni ajustado a la rejilla (los 34 vértices de holonomía a 1e-3 coinciden con los «34 rotos» del spike del lote 0 y del prototipo). El veredicto no es `TooExpensive` ni `Solved`: la búsqueda NI SIQUIERA EMPIEZA (0 unidades). Los 0,8 s de la propuesta (`h4_contornos.out`, SOLVED, 1 estado) y los 218 s «todo libre» salieron de un dragón REPARADO fuera del repo: ajuste a rejilla + línea gris tratada como pliegue + 3 tramos que faltan + 42 bisagras «sin plegar» (`Flat`) + 265 tramos de contorno fijados por su rol. Esos cuatro ingredientes son justo lo que construyen los lotes 3-5 (roles, propuestas de rejilla y de completación, `Flat`), y los `h4_*.out` y el fixture reparado no existen en disco (buscados en el repo, scratchpads, OneDrive, F:). Reconstruirlo a mano aquí sería inventar geometría (los 3 tramos que faltan no están localizados) y no mediría lo que el diseño promete.

Para cerrar la 2.1 hace falta UNO de estos fixtures (decide el usuario): (a) el dragón reparado como `.origami`/`.fold` (con los roles, o al menos con qué trazos son contorno); (b) adelantar los roles y las propuestas (lotes 3-5) y medir con su salida; (c) medir un sustituto que SÍ pliega (Hu Tao con contornos fijados; Bookman, GenericMan16) y declarar que el dragón queda como medición de punta a punta del lote 11. Dato de referencia ya medido por `mv_assign` (doc del módulo): Hu Tao todo libre agota 400 unidades en 28 s; el corpus que sí resuelve necesita ≤ ~300 unidades.

Los tests `#[ignore]` del archivo: `medir_dragon_global_con_tope_por_defecto` (la 2.1), `medir_dragon_global_sin_tope` (referencia, `ORIGAMI_WORK_CAP`), `medir_dragon_con_tolerancia_holgada` (sonda, `ORIGAMI_REL_TOL`), `medir_oraculo_completo_del_dragon`, `medir_coste_del_overlay`. Variables: `ORIGAMI_FOLD_DIR`, `ORIGAMI_DRAGON_PROJECT` (solo lectura), `ORIGAMI_SNAP`, `ORIGAMI_REPS`. El loader FOLD es mínimo y propio (el motor no puede depender de `formats`).

### Coste del arreglo de la 2.0 (overlay), CON (`6066511`) y SIN (`a07dc7c`)

Misma batería en los dos códigos (worktree temporal en `a07dc7c`, target `F:\cargo-target\origami-medicion`, ya eliminado), `--profile ci`, 9 repeticiones por medición, 2 rondas alternando SIN/CON. Medianas en ms de cada ronda (SIN: r1 / r2 → CON: r1 / r2); entre paréntesis la variación de la media de las dos medianas.

| Patrón (caras, líneas) | puntos+segmentos SIN → CON | overlay completo SIN → CON | `eps_i` SIN / CON | grafo (puntos/segmentos) |
|---|---|---|---|---|
| Miura 3×3 sintético (9, 24) | 0,07 / 0,07 → 0,07 / 0,08 | 0,08 → 0,08 / 0,09 | 3 / 3 | 8 / 12, igual |
| Miura 12×12 sintético (144, 312) | 0,79 / 0,71 → 0,72 / 0,86 (+5 %) | 1,02 / 1,01 → 1,00 / 1,12 (+4 %) | 3 / 3 | 35 / 66, igual |
| Bookman (126, 482) | 0,92 / 0,91 → 0,93 / 1,04 (+8 %) | 1,30 / 1,30 → 1,29 / 1,46 (+6 %) | 4 / 4 | 25 / 51, igual |
| GenericMan16 (100, 650) | 1,40 / 1,21 → 1,39 / 1,52 (+11 %) | 1,83 / 1,61 → 1,78 / 1,98 (+9 %) | 3 / 3 | 38 / 79, igual |
| Hu Tao (471, 1481) | 2,48 / 2,67 → 2,70 / 2,62 (+3 %) | 3,40 / 3,71 → 3,59 / 3,60 (+1 %) | 3 / 3 | 54 / 113, igual |
| Dragón SIN plegar (394, 717) | 12,06 / 13,04 → 12,56 / 12,29 (-1 %) | 14,33 / 12,57 → 15,62 / 15,47 (+16 %, RUIDO: la etapa de celdas no cambió) | 10 / 10 | 324 / 717, igual |
| Miura 34×42 = 1428 caras sintético (2932 líneas) | 6,09 / 6,00 → 6,92 / 7,06 (+16 %) | 8,62 / 8,64 → 9,26 / 9,54 (+9 %) | 3 / 3 | 125 / 246, igual |

Mínimos y máximos de cada ronda en la salida del test (rango típico ±5-10 %; el dragón hasta ±15 % en el overlay completo).

Lecturas:
- El `eps_i` y el grafo (puntos y segmentos) son IDÉNTICOS con y sin el arreglo en los siete patrones: el arreglo no cambia el resultado donde el criterio original ya acertaba, solo cuesta las dos pasadas de validación por barrido.
- Coste: ≤ ~16 % en la etapa de puntos+segmentos (peor caso: la rejilla de 1428 caras, +1 ms de ~6) y ≤ ~9 % en el overlay completo salvo ruido; ningún patrón pasa del 20 % de forma sostenida. Sobre un job entero (la propagación de capas del patrón mayor medido cuesta 4,7 ms por propagación, ver `job.rs`), es despreciable. No hace falta mitigar. Si hiciera falta: validar `covers_lines`/`point_inside_segment` solo en el barrido que decide la racha (una vez, no en cada barrido de la racha) y no antes.
- LIMITACIONES: (1) el patrón de 1428 caras del corpus de Flat-Folder NO está en el repo ni en disco (`FF_EXAMPLES_DIR` sin definir); se sustituye por una Miura sintética de 34×42 = 1428 caras (rejilla, el peor caso de coincidencias) y por Hu Tao (471 caras, el mayor real que pliega). (2) el dragón no tiene desarrollo plano: su overlay se midió SIN plegar (todas las posiciones del papel), NO es representativo del coste plegado. (3) el dragón completo con `FlatLayerJob` no se pudo comparar por la misma razón (`NotFlat`).

Commit: `6c7cad2` (test de medición + docs). Sin cambios de topes ni de diseño.

### Siguiente
Decisión del usuario sobre cómo cerrar la 2.1 (fixtures a/b/c arriba). La 2.2 no depende de esto para empezar, pero la PARADA M queda abierta.

### Lote 2 — 2.1 (sustitutos), 2026-12-07: PARADA M SIGUE ABIERTA

Decisión del usuario: opción (c) ampliada. Test `medir_sustitutos_con_tope_por_defecto` (`#[ignore]`, mismo archivo). Bookman, GenericMan16 y Hu Tao (FOLD de `fold-255c3e0`) NO traen roles: se fija su M/V REAL en una fracción (1 de cada 2 y 1 de cada 10 de los pliegues M/V, en orden) y el resto queda libre; más «todo libre». `work_cap` por defecto 400, `--profile ci`, i5-14400; 7 repeticiones (1 si la primera pasa de 3 s). Resultados deterministas (mismo veredicto y unidades en las repeticiones).

| Patrón (caras, M/V) | Fijados | Veredicto | Unidades | Tiempo mediana / min / max |
|---|---|---|---|---|
| Bookman (126, 454) | 227 (50 %) | Solved, 2 soluciones (todas) | 6016 | 62,4 / 59,9 / 63,7 ms |
| Bookman | 45 (10 %) | **TooExpensive** (componente 1, 5003 variables, 400 explorados) | 1426 | 1204 / 1189 / 1279 ms |
| Bookman | 0 | Solved, 4+ soluciones | 202 | 136 / 125 / 147 ms |
| GenericMan16 (100, 636) | 318 (50 %) | Solved, 1 solución | 1899 | 12,8 / 12,6 / 13,2 ms |
| GenericMan16 | 63 (10 %) | Solved, 12 soluciones | 1465 | 16,0 / 15,4 / 17,3 ms |
| GenericMan16 | 0 | Solved, 3+ | 75 | 23,3 / 21,9 / 24,4 ms |
| Hu Tao (471, 1432) | 716 (50 %) | `Unsatisfiable` (TacoTortilla, caras 48/19/0) | 1633 | 86,2 / 82,5 / 88,6 ms |
| Hu Tao | 143 (10 %) | `Unsatisfiable` (TacoTortilla, caras 69/46/14) | 494 | 58,2 / 55,8 / 66,7 ms |
| Hu Tao | 0 | **TooExpensive** (componente 1, 52 524 variables, 400 explorados) | 409 | **13 420 ms** (1 rep) |

Lecturas:
- Salta la PARADA M: dos `TooExpensive` (Bookman 10 % fijado, 1,2 s; Hu Tao todo libre, 13,4 s, que coincide con los 28 s del doc de `mv_assign` en otra máquina/perfil). No se cambia ningún tope.
- Bookman: fijar MÁS no es monótono en coste (50 % fijado = 6016 unidades pero 62 ms; 10 % = TooExpensive): el tope de 400 propagaciones por componente es sensible a qué se fija, no solo a cuánto.
- Hu Tao con M/V real parcialmente fijado da `Unsatisfiable` por TacoTortilla: su M/V importado NO es una solución con orden de capas válido (coherente con la memoria «Por qué hutao y dragon no dan figura plana»); la fijación por fracción NO es un sustituto válido para Hu Tao. Solo «todo libre» lo es, y excede el tope.
- Limitación: sin roles, «fijar una fracción de M/V real» no imita «solo contornos fijados» (265 tramos por paridad en el dragón); es un sustituto de coste, no de estructura.

Verificación: `cargo fmt --check -p engine` y `cargo clippy -p engine --all-targets --profile ci -- -D warnings` limpios (clippy pidió `is_multiple_of` en el test; corregido).

## Lote 2 — 2.2 a 2.4: SAT con núcleo, codificación y `InterpretJob` (2026-12-06)

Modo: Strict TDD. Rama `feat/asignacion-automatica-y-reparacion`, worktree `C:\Projects\origami-patterns-asignacion`. Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 --lib <filtro>`. Commits: 2.2 `6bc5505`, 2.3 `5d883bc`, 2.4 `b18d1d8`.

### Evidencia TDD

| Tarea | RED (razón correcta) | GREEN | Mutación (tras verde) |
|---|---|---|---|
| 2.2 `sat_unsat_core_localiza_asunciones` | E0599: `SatSolver::unsat_core` no existe (4 usos) | `sat.rs`: guarda las asunciones de la última llamada y filtra las que están en el conflicto de BatSat (`unsat_core_contains_var`) | quitar el filtro (devuelve todas) → FALLA; quitar la guarda `ultima_unsat` → SOBREVIVE, EQUIVALENTE (BatSat vacía el conflicto en cada `solve`; la guarda es defensiva) |
| 2.3 `encode_selector_por_tupla_y_paridad_unica` | E0425: `encode`, `Encoding`, `Lit` no existen | `encode.rs`; verde a la primera, con «el test no es vacío» asertado (hay tuplas permitidas y prohibidas, y al menos una `P` válida) | paridad ignorada (`m = P` siempre); sin cláusula de M/V del selector; tabla vacía sin forzar `¬act`; `P` con polaridad inicial falsa; una `P` por contorno (en vez de UNA) → las 5 FALLAN |
| 2.4 `interpret_job_independiente_del_troceo` (+ `rebanadas_de_sat_no_cambian_el_veredicto_y_el_tope_corta`) | E0422/E0425/E0433: `InterpretJob`, `InterpretParams`, `InterpretOutcome`, `InterpretStatus`, `CreaseValue`, `SatRun` no existen | `job.rs`; un caso por veredicto local (Solved local, NotFlat, LocallyUnsat) con `step(1)` vs `step(u64::MAX)` y rebanada de SAT de 1 conflicto | tope que corta siempre; `step` ignora `max_units`; núcleo = todas las activaciones; sin puerta de `NotFlat`; modelo con monte siempre falso; rebanada ignorada → las 6 FALLAN |

Un error de TEST propio, corregido antes de dar nada por bueno: la primera versión de `rebanadas_de_sat_...` usaba el palomar PHP(9,8) «sin tope», que NO termina (el spike del lote 0 lo medía con tope 20 000); se pasó a PHP(8,7) para el veredicto y PHP(10,9) con tope 100 para el corte.

### Decisiones tomadas (consistentes con el diseño, no estaban escritas)

- `SatSolver::unsat_core()` devuelve `Vec<Lit>` con las asunciones TAL CUAL se pasaron (no las negadas del conflicto de MiniSat) y en el orden de la última llamada; vacío si la última llamada no fue `Unsat`.
- `Encoding { solver, creases (Option<CreaseLits{fold, mountain}> por pliegue), activations (un literal por vértice con tabla o con tabla vacía), parity (la P única) }`. Los pliegues `Always` fijan `f` con cláusula unitaria; `Drawn` fija `m` a la M/V dibujada; `Parity(p)` NO crea variable (`m = P` o `¬P`). Tabla vacía: `a` queda forzada a falso, así asumirla es `Unsat` con ella sola en el núcleo. `Unchecked` y `Unmodellable` no llevan activación. Polaridades iniciales: `P` verdadera (verde = monte), `f` plegado, `m` libre = M/V dibujada.
- `InterpretJob::new` devuelve `Result` (longitud de `roles` distinta de `cp.creases`), no `Self` como en el esbozo de «Interfaces» del diseño; nadie lo usa aún fuera de `engine::assignment`. Un trazo cuyo `assignment` no es M/V (borde, auxiliar, corte) no es variable, tenga el rol que tenga. `InterpretParams { sat_slice, sat_conflict_cap, promote_references, tables }`: `promote_references` es GLOBAL (todas las `Reference` o ninguna); la granularidad por trazo llega con las propuestas (lote 4/8).
- Unidades de `step`: un vértice (tablas), una (codificar, que incluye la puerta de `NotFlat`), una rebanada de `SAT_SLICE` conflictos (SAT). `SAT_SLICE = 1000` y `SAT_CONFLICT_CAP = 100 000` son PROVISIONALES hasta la calibración (11.2); mismas en escritorio y web.
- Veredictos de ESTE lote: `NotFlat{vertices, unchecked}`, `LocallyUnsat{vertices}`, `TooExpensive{stage, explored}` (con `Stage::{Local, Global, Rounds}` ya declarado) y `LocalSolution{creases, unchecked}`. `LocalSolution` es el modelo del SAT local (un `CreaseValue::{NotVariable, Unfolded, Folded{mountain}}` por pliegue) y es la ENTRADA de la 2.5 (SAT → `MvAssignJob`), que lo convertirá en `Assigned`; las variantes globales y el cierre del enum son la 2.9. `unchecked` cuenta `Unchecked` y también `Unmodellable` (estrella no modelable: sin restricción local, decide el global).
- `SatRun` (crate-privado) aísla la rebanada y el tope del SAT para probarlos sin una pila de tablas: `step()` = UNA llamada a `solve` con presupuesto `slice`; `Some(Undef)` solo cuando se gastó el tope (nunca `Unsat`). La 2.8 reutiliza esto.
- Pequeños cambios a código de lotes previos: `TableJob::done()` (progreso) y los helpers de los tests de `table.rs` pasan a `pub(crate)` para reutilizarlos en `encode.rs` y `job.rs`.

### Mutantes no probados (declarado)

Quitar el filtro `is_fold()` de `InterpretJob::new` no rompe ningún test: los tests solo usan `Border` como rol de los bordes. No se añadió test (un trazo `Flat`/`Cut` con rol de pliegue no aparece hasta el import, lote 5); queda anotado.

### Tests corridos (todos `--profile ci`)
- `cargo test -p engine --profile ci -j 2 --lib`: 99 passed, 5 ignored (los spikes y mediciones).
- `--test mv_assign_test --test flat_fold_test`: 14 + 25 passed (sin regresión de `mv_assign`/`flat_fold`).
- `cargo check -p engine --target wasm32-unknown-unknown --profile ci`: verde (target instalado).
- `cargo fmt -p engine` y `cargo clippy -p engine --all-targets --profile ci -- -D warnings`: limpios antes de cada commit.

### Siguiente
2.5: del `LocalSolution` al `MvAssignJob` (CP' con `¬f` → `Flat`, contornos y `MvReal` fijados) y primer veredicto global `Assigned` en `engine/tests/interpret_assign_test.rs`.

## Lote 2 — 2.5: del SAT local a las capas globales (`Assigned`) (2026-12-07)

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion`. Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 --test interpret_assign_test`.

### Lectura del diseño frente a la pista del ejecutor anterior
La pista («CP' con `¬f`→`Flat`, contornos y `MvReal` fijados») coincide con D5, con DOS matices que no decía:
- Los pliegues plegados con M/V LIBRE (`Ridge`, `Completion`, `Free`, `Hinge`/`Reference` promovidos y plegados) quedan LIBRES en `MvAssignJob`; solo `Contour` (con la M/V que dicta la `P` del SAT) y `MvReal` (la dibujada) se fijan. El M/V local de los libres es una elección del SAT que el global NO hereda.
- Un trazo `NotVariable` que sí era M/V en el patrón (una `Reference` sin promover con marcador) pasa a `Flat` en CP' (no se pliega ni entra en las capas); sin eso el marcador contaría como pliegue fijado.

### Evidencia TDD

| Test (`engine/tests/interpret_assign_test.rs`) | RED (razón correcta) | GREEN |
|---|---|---|
| `interpret_estructural_sintetico_solved` (papel 2×2, dos crestas, diagonal `Hinge` esquina→centro: con ella plegada el centro es de grado 5) | E0599 «no variant named `Assigned` found for enum `InterpretOutcome`» (el job terminaba en `LocalSolution`, sin fase global) | `Assigned`: la diagonal es lo único en `unfolded`, sale `Flat`, las 4 crestas cumplen Maekawa (|M−V|=2), bordes intactos |
| `el_troceo_no_cambia_el_veredicto_global` | (mismo E0599) | `step(1)` == `step(MAX)` |
| `los_mvreal_quedan_fijados_en_el_global` | (mismo) | 3 `MvReal` monte + 1 cresta ⇒ los 3 intactos y la cresta valle |
| `los_contornos_quedan_fijados_en_el_global` | (mismo) | 3 `Contour{0}` + cresta ⇒ los 3 monte (la `P` inicial del SAT) y la cresta valle; sin fijarlos, el asignador voltea a «más valles» |
| `sin_pliegues_libres_no_se_buscan_capas` | (mismo) | todo `MvReal` ⇒ `Assigned{layers_checked:false}` |
| `la_referencia_sin_promover_queda_sin_plegar_aunque_traiga_marcador` | (mismo) | añadido tras ver la mutación M4 sobrevivir sin él |

Nota honesta: el RED es de compilación (la API no existía), como en 2.2-2.4; los tests dieron verde a la primera tras el GREEN. La fuerza de los tests la dan las mutaciones.

Mutaciones (tras verde, cada una restaurada; salida en el log del ejecutor):

| Mutante | Resultado |
|---|---|
| M1 `Unfolded` sin pasar a `Flat` | CAZADO (`interpret_estructural_sintetico_solved`) |
| M2 `MvReal` libre en vez de fijo | CAZADO (`los_mvreal_quedan_fijados…`, `sin_pliegues_libres…`) |
| M3 contornos libres (además de la M/V del SAT) | CAZADO (`los_contornos_quedan_fijados…`) |
| M4 `NotVariable` con marcador sin pasar a `Flat` | sobrevivió al primer juego → test 6 añadido → CAZADO |
| M5 `unfolded` sin rellenar | CAZADO |
| M6 `layers_checked` siempre `true` | CAZADO (`sin_pliegues_libres…`) |
| M7 los libres nunca libres | CAZADO (2 tests) |
| M8 polaridad de contorno invertida | CAZADO (`los_contornos…`) |

### Decisiones tomadas (no estaban escritas)
- `InterpretOutcome::LocalSolution` DESAPARECE: lo sustituye `Assigned{assigned: mv_assign::Assigned, unfolded: Vec<usize> (índices de la entrada que el SAT dejó «sin plegar»), unchecked, rounds, layers_checked}`. El test de 2.4 `interpret_job_independiente_del_troceo` se adapta: comprueba que la asignación de las CAPAS cumple las tablas locales (no el modelo del SAT). Añadidos `InterpretOutcome::Unsatisfiable{conflict: Unsatisfiability, rounds}` y `InterpretOutcome::Global(GlobalFailure::{NotFlat{issues}, PinnedVertices{vertices}, Failed(String)})`; `TooExpensive{stage: Global}` cuando las capas se rinden. El cierre del enum es la 2.9.
- Sin NINGÚN pliegue libre (todo `Contour`/`MvReal`/sin plegar), `MvAssignJob` diría `NothingFree` sin mirar capas: `InterpretJob` devuelve `Assigned` con `layers_checked: false` y la asignación de CP', en vez de fingir una comprobación. Riesgo declarado: ese veredicto no verifica el orden global de capas (la UI deberá tratarlo como «cumple las tablas locales»). Si se prefiere verificar siempre, es una tarea nueva (pasar CP' fijado por `FlatLayerJob`).
- `InterpretParams` gana `assign: AssignParams` (topes y tolerancia de las capas; por defecto `work_cap` 400) y pierde `Eq` (`AssignParams` lleva `f64`). `InterpretPhase::Global` con `total = 0` (sin total conocido). Una unidad de la fase global = una de `MvAssignJob::step(1)`, así el troceo no cambia el resultado.
- `Unsatisfiable` aquí es el conflicto de la PRIMERA vuelta: hasta la 2.7 (nogoods) no se itera, así que todavía no es el «cláusula vacía» del diseño. `rounds` vale siempre 1.
- No se tocó el contrato de `MvAssignJob` (D5).

### No probado (declarado)
Las ramas `Unsatisfiable`, `TooExpensive{Global}` y `GlobalFailure::*` están implementadas y mapeadas pero NINGÚN test las provoca todavía (necesitan un patrón localmente válido y globalmente imposible, y un tope agotado: 2.7 y 2.8 los traen). Quitar la ramas del mapeo no rompe nada hoy.

### Incidencias del entorno
Dos bucles de mutación lanzados a la vez (uno quedó vivo tras matar su `cargo`) pisaron `job.rs` unos minutos; se paró todo y se repitió M3-M8 en una sola pasada limpia, y `job.rs` se verificó idéntico al original (`diff`) antes de la verificación final.

### Archivos
| Archivo | Acción |
|---|---|
| `engine/src/assignment/job.rs` | fase GLOBAL (`GlobalRun`, `start_global`, `global_outcome`), `Assigned`/`Unsatisfiable`/`Global`/`GlobalFailure`, `InterpretParams.assign`; test de 2.4 adaptado |
| `engine/tests/interpret_assign_test.rs` | nuevo, 6 tests |

## Lote 2 — 2.5b: sin libres también se comprueban las capas (2026-12-07)

Decisión del usuario («comprobar siempre»). Antes, sin ningún pliegue libre `InterpretJob` devolvía `Assigned{layers_checked:false}` sin mirar capas; una M/V fijada puede no tener orden (Hu Tao al 50 % fijado da `Unsatisfiable` por TacoTortilla).

### Evidencia TDD
- RED (razón correcta): `sin_libres_tambien_se_comprueban_las_capas` (tira de paneles 2,1,2 con valle+valle, todo `MvReal`; vértices de borde, sin tablas locales) falló con `Assigned { ..., layers_checked: false }` en vez de `Unsatisfiable`; `sin_libres_con_el_tope_agotado_es_demasiado_caro_en_global` falló igual con `Assigned`. `sin_libres_que_pliega...` (valle+monte) ya pasaba (es el control: sigue `Assigned`).
- GREEN: `MvAssignJob::new_checking` (`pub(crate)`) + `build(.., check_when_nothing_free)` en `mv_assign.rs`; `start_global` lo usa cuando no hay libres; se borra el atajo. Tests: imposible ⇒ `Unsatisfiable{rounds:1}` con caras < 3 y mismo veredicto con `step(1)` y `step(∞)`; posible ⇒ `Assigned{free:0, pinned:2}` con la asignación intacta; rejilla 4x4 con su M/V hallada, `work_cap=Some(0)` ⇒ `TooExpensive{Global}` y con el tope por defecto ⇒ `Assigned`.
- Mutantes (uno a uno, restaurado y verificado con `diff`): M1 `new_checking`→`new` (4 tests caen), M2 invertir `free.any` (7 caen), M3 `new_checking` con todo libre (3 caen), M4 `rounds+1` en `Unsatisfiable` (cae el de imposible). Todos CAZADOS.

### Decisiones
- `layers_checked` ELIMINADO del enum: siempre `true`; grep en el workspace: solo `engine::assignment` y su test. No hay caso legítimo sin comprobar.
- Contrato público de `MvAssignJob` (D5) intacto: `new` sigue diciendo `NothingFree`; solo se añade un constructor `pub(crate)` que comparte `build`.
- El test de 2.5 `sin_pliegues_libres_no_se_buscan_capas` se reescribe como `sin_pliegues_libres_el_asignado_conserva_lo_fijado` (ya no afirma `layers_checked=false`).
- Incidencia: un primer `cargo test` sin `CARGO_TARGET_DIR` compiló en `target/` del worktree (el entorno no persiste entre llamadas); matado y borrado.

### Riesgos
- Sin libres, el coste ya no es nulo: patrones grandes totalmente fijados pagan la búsqueda de capas (acotada por `assign.work_cap`; si se agota ⇒ `TooExpensive{Global}`).
- No se halló un caso pequeño totalmente fijado que necesite búsqueda más allá de la semilla salvo la rejilla 4x4 con tope 0; el tope solo se ejercita con ese caso.

### Archivos
| Archivo | Acción |
|---|---|
| `engine/src/mv_assign.rs` | `new_checking` + `build` (nuevo `pub(crate)`, `new` igual) |
| `engine/src/assignment/job.rs` | sin atajo; `layers_checked` fuera |
| `engine/tests/interpret_assign_test.rs` | 3 tests nuevos, 1 reescrito |

## Lote 2 — 2.6: el nogood NO es sólido tal como sale hoy — PARADA N (2026-12-07)

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion` (HEAD `e8e7690`). **Nada commiteado**: el código de la 2.6 queda en el árbol de trabajo a la espera de la decisión del usuario (la orden era PARAR ante un nogood no sólido, sin debilitarlo en silencio). La 2.7 no se empezó.

### Lo hecho (sin commitear)
- `engine/src/assignment/job.rs`: refactor sin cambio de comportamiento: `start_global` → `global_input(cp, domains, model) -> GlobalInput{cp, free, unfolded}` + `GlobalInput::job(params)` (`new` / `new_checking`), `pub(crate)`, para que la fuerza bruta use EXACTAMENTE el CP' del job. Los 9 tests de `interpret_assign_test` siguen en verde.
- `engine/src/assignment/nogood.rs` (nuevo, `pub(crate)`): `nogood_creases(convex, n_input, conflict)` = `E` del diseño (pliegues de la entrada que bordean una cara del conflicto + los que cruza el camino dual más corto que las une: árbol greedy por BFS multi-origen, determinista) y `nogood_clause(e, domains, model, parity) -> Vec<NogoodLit>` (solo los `Optional` de `E`, y la `P` si `E` toca un contorno; vacía = ninguna alternativa local).
- Test `nogood_es_solido_fuerza_bruta`: enumera TODAS las elecciones (plegado/sin plegar de cada bisagra × `P`) y las juzga con el oráculo global (las capas sobre CP'). Tiras de 4-5 paneles con los cinco papeles {V real, M real, bisagra, contorno 0, contorno 1} en todas las combinaciones; rejillas 3×3 (paneles iguales de control y 2-1-2) con bisagras en una o dos rectas, todas las M/V de las fijas, con y sin contornos. **4456 instancias, 77 168 elecciones, 2060 conflictos, 1656 pares (nogood, resuelta), 584 nogoods que podan; 1,75 s. PASA**, pero NO cubre el contraejemplo de abajo.
- Test `nogood_contraejemplo_minimo_traza_incompleta`: **RED** (falla hoy, a propósito: documenta la parada).

### Evidencia TDD
- RED (razón correcta): con `nogood_creases` en esbozo (`E` vacío) la fuerza bruta cae en «tira [2,1,2,1] #3: el nogood [] … excluye (P true), que el global RESUELVE».
- GREEN: `E` del diseño → la fuerza bruta pasa.
- Mutación M1 (quitar el camino dual): SOBREVIVE en la batería fija (sus conflictos tienen las caras contiguas). Al buscar un caso que lo cace (tiras al azar de 5-7 paneles) apareció el contraejemplo… que TAMBIÉN tumba el código sin mutar. Ahí se paró. Resto de mutantes no corridos (no tiene sentido mutar algo que no es sólido).

### Contraejemplo mínimo (enumeración exhaustiva de tiras de 3-6 paneles, largos 1-3, 1-3 bisagras)
3, 4 y 5 paneles: 0 contraejemplos (15 552 instancias con 5 paneles). 6 paneles: 20 de 145 800. El más pequeño: **tira de paneles 1,1,1,1,1,2; bisagra en x=1; valles reales en x=2,3,4,5**.
- Bisagra sin plegar: paneles 2,1,1,1,2 con V,V,V,V. No pliega (comprobado a mano con la reducción 1D de crimps y pliegues de extremo: ningún extremo cabe y no hay pares M/V opuestos). Las capas: `Unsatisfiable`, correcto.
- Bisagra plegada: paneles 1,1,1,1,1,2, cinco pliegues de extremo seguidos. Pliega. Las capas: `Assigned`, correcto.
- `conflict_faces` del primer caso NO contiene las caras 0 ni 1, así que `E` no contiene la bisagra y **el nogood sale VACÍO**: el bucle de la 2.7 devolvería un `Unsatisfiable` FALSO. Es exactamente el escenario de la spec «nogood necesario».
- Otro caso (7 paneles, del muestreo): paneles 3,1,1,3,3,2,2; H,H,M,V,V,H; conflicto `TacoTaco [3,2,5,4]` con `conflict_faces [2..6]`; la subtira 2..6 sola (1,3,3,4 con M,V,V) SÍ pliega. Luego la cadena NO es una prueba completa: le faltan caras.

### Causa (medida, no arreglada)
El argumento [S] de D5 es correcto si `conflict_faces` es una explicación COMPLETA del conflicto. No lo es: `flat_layers::solver::Initial::process` propaga por NIVELES con `pending` (lo forzado en el nivel no pasa a `ba` hasta el final del nivel) y, cuando dos restricciones fuerzan valores opuestos a la misma variable dentro del nivel, `error_faces(ty, faces, &self.ba, &self.bp)` arranca de esa variable, ve `ba[j] == 0` y hace `continue`: **no sigue `bp[j]`**, la otra rama de la cadena se pierde (Flat-Folder escribe en `BA` al momento y no tiene este hueco).
Experimento (aplicado y REVERTIDO, `solver.rs` sin cambios): seguir también `bp[j]` cuando es `Parent::From` aunque `ba[j] == 0` (2 líneas). Con él, el contraejemplo incluye la cara 1 y la bisagra entra en `E`; **0 contraejemplos** en las 145 800 tiras exhaustivas de 6 paneles (583 200 elecciones, 93 404 conflictos), en 39 695 tiras al azar de 5-7 paneles (163 949 elecciones, 29 317 conflictos, 11 de componente) y en la batería del test. No llegó a comprobarse si rompe algún test de `flat_layers` (esa corrida se interrumpió).

### Opciones para el usuario
- (a) **Arreglar la traza de `error_faces`** (2 líneas en `flat_layers/solver.rs`, desviación documentada como la nº 8 de la 2.0) y mantener `E` del diseño. Es el único que conserva nogoods podadores; la fuerza bruta (con el contraejemplo dentro) es su red. Riesgo: cambia `conflict_faces` (más caras) para todo el que lo lea (informes, marcas 2D); hay que correr `flat_layers` entero.
- (b) **Respaldo del diseño**: `E` = pliegues de la COMPONENTE (o todos los opcionales). Sólido sin tocar el solver, pero apenas poda: en la práctica, enumerar las elecciones a ciegas hasta `MAX_ROUNDS`.
- (c) (a) + red de seguridad en el bucle: antes de declarar `Unsatisfiable` por cláusula vacía, una última vuelta con el nogood de componente. Más coste, más prudente.
- Recomendación: (a), con el test del contraejemplo y la batería exhaustiva de 6 paneles reducida a lo que quepa en segundos.

### Riesgos
- Los conflictos de COMPONENTE (búsqueda) no salen en las rejillas ni en las tiras fijas (0); 11 en el muestreo con el arreglo, todos sólidos. Su solidez no tiene argumento propio (las restricciones con variables ya asignadas pueden traer caras de fuera); queda como riesgo.
- `CreaseValue` se usa en `nogood.rs`: sigue siendo `pub` en `job.rs`.

### Archivos (sin commitear)
| Archivo | Acción |
|---|---|
| `engine/src/assignment/job.rs` | `global_input` / `GlobalInput` (refactor) |
| `engine/src/assignment/mod.rs` | `pub(crate) mod nogood` |
| `engine/src/assignment/nogood.rs` | nuevo: `nogood_creases`, `nogood_clause`, fuerza bruta y contraejemplo (RED) |

### 2.6 tras la decisión (a) del usuario (2026-12-07): NUEVA PARADA por un dorado de Flat-Folder
- Arreglo hecho SIN commitear (`flat_layers/solver.rs`: `error_faces` sigue `bp[j]` si es `Parent::From` aunque `ba[j]==0`; desviación nº 9 en `flat_layers/mod.rs`). RED directo en `engine/tests/flat_layers_solver_test.rs::las_caras_en_conflicto_siguen_a_las_variables_pendientes_del_nivel`: falló con `conflict_faces: [2, 3, 4, 5]`; GREEN: `[1, 2, 3, 4, 5]`.
- Corrección a la condición del coordinador («incluyen las caras 0 y 1»): la cara 0 NO solapa con ninguna (no tiene ninguna variable de par), así que no puede aparecer en ninguna explicación. Entra por el BORDE sin plegar F0|F1 de la cara 1: las taco-tortilla `[3,2,1]` y `[5,4,1]` existen solo por ese borde (en la subtira 1..5, donde ese borde es papel, no existen y la subtira pliega). Es justo la regla «bordea una cara del conflicto» de `E`. El test afirma `[1,2,3,4,5]` y que la cara 0 no tiene variables.
- Batería 2.6: añadida `tiras_de_seis` (6 paneles de largo 1-2, 1-2 bisagras, resto V/M real, exhaustiva: 10 240 instancias, 30 720 elecciones, 5168 conflictos, 2712 pares, 4 s) con el contraejemplo dentro; el test del contraejemplo pasa a verde. Total del test: 14 696 instancias, 107 888 elecciones, 7228 conflictos, 4368 pares. Tests temporales de depuración eliminados.
- Suites con el arreglo (`--profile ci`): engine `--lib` 101 ok; todos los `flat_layers_*`, `flat_figure_*`, `flat_fold_test`, `flat_diagnosis_test`, `flat_portability_test`, `mv_assign_test`, `interpret_assign_test` en verde; `figure-protocol` entero en verde (dorados incluidos); `formats`: TODO verde salvo **`flat_layers_oracle_test::la_preparacion_de_los_generados_coincide_con_flat_folder`**: Miura β=1,2 da `UNSAT taco-tortilla 0,1,4 | 0,1,4,5` en vez del `0,1,4` del JS de Flat-Folder. Con el `solver.rs` de HEAD pasa: el cambio lo causa el arreglo. NO tocado (condición del coordinador).
- Hallazgo aparte, PREEXISTENTE (falla igual con el `solver.rs` de HEAD): el proptest `flat_fold::tests::borde_predicado_contra_oraculo_en_abanicos` encontró al azar `pesos=[5,4,3,1,1,5], m=0` ⇒ `restricciones imposibles: MissingVariable { ty: TacoTaco, faces: [2,3,3,4] }` (sale de `build_constraints`, antes de propagar: el residuo de la 2.0). Semilla `cc 6b364d4fc7ed5668fd427442fb9f9b5010e8a5cbbd5cd7668000d168446ade63`; el archivo de regresiones que proptest escribió solo se restauró (no se guarda).
- Consumidores de `conflict_faces`: `figure-protocol/src/assign.rs` (culpables `UnsatisfiableFace` de `AssignVerdict::Unsatisfiable`) y `run.rs` (culpables de `FigureVerdict::Unsatisfiable`), `canon.rs` (renumeración), y en el cliente `mv_assign_ui.rs`/`final_figure.rs` solo los PINTAN y listan. Ningún veredicto ni decisión cambia; solo puede haber MÁS caras marcadas en los conflictos que se resuelven dentro de un nivel. `editor-core` no los lee.
- Casos hallados para la 2.7 (oráculo): en tiras NINGUNA tiene «todo plegado» en conflicto con otra elección resuelta (en 1D plegar una bisagra con M/V libre no estorba); en rejillas 5×5 con paneles 2-1-2 sí (p. ej. bisagras en la recta 0, M/V #74: todo plegado ⇒ conflicto, todo sin plegar ⇒ resuelto). Todas en conflicto con nogood no vacío: tira 2,1,2,1,1,1 con papeles [V,V,H,V,V].

### 2.6 CERRADA (2026-12-07, decisión del usuario: opción (a) y, para el dorado, opción (i))
- `9047a18` `fix(engine)`: `error_faces` sigue también `bp[j]` si es `Parent::From` aunque `ba[j]==0`; desviación nº 9 documentada en `flat_layers/mod.rs`. RED directo `flat_layers_solver_test::las_caras_en_conflicto_siguen_a_las_variables_pendientes_del_nivel` (`[2,3,4,5]` → `[1,2,3,4,5]`, y la cara 0 sin variables).
- Dorado de Flat-Folder `la_preparacion_de_los_generados_coincide_con_flat_folder` (Miura β=1,2): `0,1,4` → `0,1,4,5`, con comentario que cita la desviación nº 9. **Medida de que la cara 5 NO sobra**: `formats/tests/flat_layers_oracle_test.rs::la_explicacion_de_flat_folder_en_miura_beta_12_no_basta_y_la_cara_5_si` enumera todas las asignaciones de las variables con ambas caras en el conjunto (semilla fijada) contra TODAS las restricciones entre esas caras (taco-taco, taco-tortilla, tortilla-tortilla y las transitividades reales, reducidas y sin reducir): con {0,1,4} HAY asignación (la explicación de Flat-Folder es incompleta); con {0,1,4,5}, NO.
- `9ca4a51` `feat(engine)`: `assignment/nogood.rs` + refactor `global_input`. Mutantes (uno a uno, restaurado y comprobado con `diff`): M2 sin los bordes de las caras → CAZADO (contraejemplo y fuerza bruta); M3 sin literal de `P` → CAZADO (tira [2,1,2,1] #3); M4 solo las caras de la restricción, sin la cadena → CAZADO; M5 estado actual invertido → CAZADO (el nogood excluiría su origen). M1 sin camino dual → SOBREVIVE: equivalente en todo lo medido (las familias del test y 58 996 tiras al azar de 5-8 paneles, 272 051 elecciones, 59 236 conflictos, 33 de componente: los conflictos de una tira son contiguos o los cubre la regla de bordes). Se conserva porque el argumento de D5 lo exige si las caras no son contiguas. M6 (no filtrar las diagonales del convexificado) equivalente por construcción: no tienen dominio y `nogood_clause` las descarta; además no las hay en estas instancias.

## Lote 2 — 2.7: bucle de rondas SAT → capas con nogoods (2026-12-07) — CERRADA (`7b77dfb`)

Modo: Strict TDD. Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 --test interpret_assign_test`.

### Qué hace
`Unsatisfiable` de las capas ⇒ `nogood_creases` sobre el convexificado de esa vuelta ⇒ `nogood_clause` ⇒ cláusula al MISMO `SatSolver` (lo aprendido y el tope `sat_conflict_cap` son de todo el cálculo, no por vuelta) ⇒ otra vez fase SAT. Cláusula vacía ⇒ `Unsatisfiable{conflict, rounds}`; el SAT sin modelo tras alguna vuelta ⇒ `Unsatisfiable` con el ÚLTIMO conflicto (nunca `LocallyUnsat`: las tablas solas tenían modelo); `rounds >= max_rounds` ⇒ `TooExpensive{Rounds, explored: rounds}`. `rounds` cuenta las vueltas a las capas (1 = la primera).

### Evidencia TDD
- RED (razón correcta): `bisagras_unsat_global_itera` cayó con `Unsatisfiable { … TacoTaco [0,1,6,7] … rounds: 1 }` (no iteraba); `crimp_en_borde_sin_salida_es_unsatisfiable_tras_iterar` cayó con `rounds` 1 ≠ 2. `vertice_sin_comprobar_que_no_pliega_es_fallo_global` pasó a la primera: cubre una rama que ya existía (la de la 2.5 sin test); su fuerza la da el mutante N8.
- GREEN: los 12 de `interpret_assign_test`; lib 101; `mv_assign_test` 14.
- Mutantes (uno a uno, restaurados y comprobados con `diff`): N1 no añadir el nogood (CAZADO, 2 tests); N2 `Unsat` tras vueltas como `LocallyUnsat` (CAZADO); N4 `rounds` sin contar la vuelta (CAZADO, 2); N5 polaridad del literal invertida (CAZADO, 2); N6 tope de vueltas a 1 (CAZADO, 2); N7 sin guardar el último conflicto (CAZADO); N8 la rama `NotFlat` del global a `TooExpensive` (CAZADO: el vértice de grado 12 va por `GlobalFailure::NotFlat`; el test se endureció a esa variante). N3 (quitar el atajo de cláusula vacía) es EQUIVALENTE: añadir la cláusula vacía deja el solver sin modelo y la siguiente rebanada da el mismo `Unsatisfiable` con las mismas vueltas.

### Decisiones tomadas
- Nombres de test: en las tiras NUNCA pasa que «todo plegado» choque y otra elección resuelva (medido con el oráculo sobre las familias de la 2.6: en 1D plegar una bisagra con M/V libre no estorba), así que el «crimp del borde» no puede ser «nogood y luego Solved»; ese papel lo hace la rejilla 5×5 (`bisagras_unsat_global_itera`) y el crimp del borde cubre el `Unsatisfiable` real tras iterar.
- `MAX_ROUNDS = 64` provisional (calibración 11.2), como `SAT_SLICE` y `SAT_CONFLICT_CAP`. `InterpretParams` gana `max_rounds` (sin usos fuera del engine).
- Sin convexificado (no ocurre: hubo capas) el nogood es el de respaldo (todos los pliegues).
- `TooExpensive{Rounds}` está implementado pero su test es la 2.8.

### Lote 2 — 2.0b (nueva, abierta)
Proptest `borde_predicado_contra_oraculo_en_abanicos`: 5 de 30 ejecuciones con semilla nueva caen con `MissingVariable` en `build_constraints` (≈17 % de las ejecuciones del CI). Casos, semillas y alcance en tasks.md 2.0b. Ya existía antes de este lote; no se tocó el test.

### Tests corridos al cierre (todos `--profile ci`)
Ver la sección final del lote en el informe de la 2.7; wasm, fmt y clippy limpios antes de cada commit.

## Lote 2 — 2.0b: el `eps` adaptativo aceptaba dos grafos no fieles más — CERRADA (arreglada)

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion` (base `63fc499`). Decisión del usuario 2026-12-07: «buscar la causa ahora». Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 <filtro>`.

### Causa medida (en el overlay; las restricciones y el solver están bien)

Reproducidos los cuatro casos mínimos: los cuatro fallan SOLO con el papel inscrito y en UN giro (los otros 5 de 6 dan `Unsatisfiable`, el veredicto de la tira). Barrido a barrido (`i`, puntos, segmentos, huella del grafo y dos métricas nuevas):

| Caso (todo valle, inscrito) | Giro | Qué pasa | Medida |
|---|---|---|---|
| `[5,4,3,1,1,5]` → sectores `[12,7,5,2,2,8]` | 2,5 | `i=4,5,6` dan el MISMO grafo (16 P, 29 S): un punto ESPURIO a 0,0114 del vértice (≈1 `eps` de `i=4`) y el segmento corto punto–vértice lleva las líneas 8, 10, 11 y 12: pliegues a 10° entre sí, entre ellos los dos que bordean la cara 3 (10 = cara 2|3, 11 = cara 3|4) ⇒ `fill_edge_edge` empareja aristas de una MISMA cara ⇒ `TacoTaco [2,3,3,4]` con la variable (3,3) ⇒ `MissingVariable` | los extremos lejanos de esas líneas a 0,342 de la recta de las otras (31-126 `eps`); en el grafo bueno (17 P, 31 S, `i ≥ 9`), 8,6e-16. `i=7,8` dan OTRO grafo malo (16/29, 0,110 = 81-162 `eps`) |
| `[3,1,1,3,4,4]` → `[10,2,2,6,8,8]` | 2,5 | igual con `i=3,4,5` (11 P, 19 S): segmento corto con las líneas 8, 9, 10, 12 ⇒ `TacoTaco [0,1,1,2]` | 0,342 (15-63 `eps`); bueno (12/21, `i ≥ 7`) 3,9e-16 |
| `[2,1,1,3,2,2,4]` → `[10,2,2,6,4,4,8]` | 2,5 | igual con `i=3,4,5` (11 P, 20 S) ⇒ `TacoTaco [0,1,1,2]` | 0,342; bueno (12/22, `i ≥ 7`) 1,0e-15 |
| `[1,5,1,2,1,3]` → `[6,12,3,5,3,7]` | 0,37 | OTRO mecanismo: `i=3..9` no cierran; `i=10,11,12` dan el MISMO grafo (22 P, 41 S) en el que el tramo de la cuerda 6 (P2–P6) y el del pliegue 9 (P5–vértice) se CRUZAN sin punto; el bueno (23 P, 43 S) es estable de `i=13` a 27 ⇒ celdas mal ⇒ `TacoTortilla [1,2,3]` con un par que no es variable | el cruce está a 3,5e-4 de P5 y 1,3e-3 de P6: MÁS que `eps` en `i=11,12` (1,3e-4 y 6,4e-5). Ningún punto cae dentro de un segmento: la comprobación de planaridad de la 2.0 no lo ve. Colinealidad 0 en todos los barridos |

Lo común con la 2.0: el barrido decide con un `eps` tolerante y produce grafos equivocados ESTABLES en tres `eps` seguidos. El criterio de Flat-Folder (solo conteos) elige el mismo `eps` en los cuatro (los conteos de los barridos malos se repiten), así que el JS tiene el mismo defecto (con su `BI.get` → `undefined` → `TypeError`); no se ha ejecutado el JS (no está en el repo).

### Hipótesis refutadas (con su medida)

- «Residuo de `eps` de la 2.0: rasgos por debajo del `eps`» (la de la tarea): REFUTADA tal cual. No hay rasgo real por debajo del `eps` elegido: el grafo bueno es estable de `i=7..9` a `i=27` y no tiene puntos más cercanos que `eps`. Es un grafo FALSO (un punto que no existe; un cruce que el barrido no ve a más de `eps`), no la fusión legítima de un rasgo pequeño.
- «Una `TacoTaco` con caras repetidas viene de `build_constraints`»: refutada. `fill_edge_edge` hace lo que dice Flat-Folder con lo que recibe; recibe un segmento con dos aristas de la misma cara, que en un grafo fiel no puede existir (una cara es convexa).
- «Basta la huella de la racha (desviación nº 8)»: refutada: la racha ve el MISMO grafo tres veces; `covers_lines` y `point_inside_segment` pasan en los cuatro grafos malos (medido: `cov true`, `pis false`).
- «Un único mecanismo»: refutada: tres casos son colinealidad (métrica 15-162 `eps`, cruce no); el cuarto es un cruce sin punto (colinealidad 0).

### Arreglo (desviación nº 10, documentada en `flat_layers/mod.rs` y `overlay.rs`; amplía la nº 8)

En `PointsSegmentsBuilder::step`, un barrido cuenta como «no cierra» también si:
1. `lines_collinear_on_segments` (tol `2·eps`): en algún segmento viajan líneas NO colineales. Para cada par, los extremos de la más CORTA contra la recta de la más LARGA (no amplifica el ruido de dirección de una línea corta).
2. `segments_cross` (tol `eps/1024`, como `point_inside_segment`): dos segmentos sin extremo común se cruzan por su interior (cada uno con sus extremos a lados opuestos de la recta del otro, a más de `tol`). Barrido por `x` (segmentos ordenados por `x` mínima; solo se comparan los que se solapan en `x`).

### Resultado medido

| | antes (`63fc499`) | después |
|---|---|---|
| Muestra determinista: 60 000 abanicos al azar (2-7 pesos 1-5, M/V al azar) × 3 giros × 2 papeles = 360 000 llamadas: `Constraints(MissingVariable)` | 5 | 0 |
| ídem `Solver(MissingVariable)` (el oráculo no decide) | 3 | 0 |
| ídem veredicto DISTINTO de la tira (falso) | 1 (`[7,6,7,5,3,5,3]` V·M·V·M·M·M, inscrito, 4,4) | 0 |
| Proptest `borde_predicado_contra_oraculo_en_abanicos`, semilla nueva | 5 de 30 ejecuciones de 1024 casos | 0 en DOS ejecuciones de 30 720 casos (≈ 60 ejecuciones del CI, 737 280 llamadas) |
| Residuo declarado de la 2.0 (`[7,4,5,7,3,5,5]` V·M·M·M·M·V, inscrito, 4,4: `Solver(MissingVariable{0,1})`) | no decide | `Unsatisfiable` = la tira |

Coste (`dragon_capas_test::medir_coste_del_overlay`, 7 repeticiones, mediana del overlay completo, antes → después): Miura 3×3 0,08 → 0,08 ms; Miura 12×12 1,02 → 1,03; Bookman 1,29 → 1,43; GenericMan16 1,81 → 1,90; Hu Tao 3,80 → 3,76; dragón sin plegar 14,47 → 15,21; Miura 34×42 (1428 caras) 9,20 → 9,80. Mismos `eps_i`, puntos y segmentos en los siete. ≤ +11 % en el peor (Bookman), +5 % en el dragón.

### Evidencia TDD

| Test | RED (razón correcta) | GREEN |
|---|---|---|
| `flat_layers_overlay_test::el_eps_adaptativo_no_acepta_un_segmento_con_lineas_que_no_son_colineales` (casos 1-3, líneas LITERALES: el giro usa `cos`/`sin`) | «inscrito 12-7-5-2-2-8 girado 2,5: el segmento 2 se aparta 1,98e-3 de la línea 8» | ok (17/31, 12/21, 12/22) |
| `…::el_eps_adaptativo_no_acepta_dos_segmentos_que_se_cruzan_sin_punto` (caso 4, literales; `assert_fiel` gana la comprobación de cruces) | «los segmentos 5 y 13 se cruzan por su interior» | ok (23/43) |
| `flat_fold::tests::el_oraculo_de_capas_decide_en_los_abanicos_de_la_2_0b` (los cuatro de punta a punta: el oráculo decide y da el veredicto de la tira) | `restricciones imposibles: MissingVariable { ty: TacoTaco, faces: [2, 3, 3, 4] }` | ok |

Mutaciones (tras verde; una a una, restaurada y comprobada con `git diff --stat`):

| Mutante | Resultado |
|---|---|
| M1 sin `lines_collinear_on_segments` | CAZADO (colineales + de punta a punta) |
| M2 sin `segments_cross` | CAZADO (cruce + de punta a punta) |
| M4 tolerancia de colinealidad `200·eps` | CAZADO (colineales) |
| M5 cruces sin ordenar por `x` (el corte de la ventana falla) | CAZADO (cruce + de punta a punta) |
| M6 colinealidad con un solo extremo de la línea corta | CAZADO (colineales + de punta a punta) |

No probado (declarado): el mutante «medir contra la línea CORTA en vez de la larga» (en estos casos las líneas implicadas miden lo mismo: equivalente aquí); la exclusión de segmentos con extremo común (con extremo común el lado es 0 y no cuenta: equivalente por construcción).

`engine/proptest-regressions/flat_fold.txt`: SIN cambios (las ejecuciones verdes no escriben; la semilla del primer caso no se guarda: la cubre el test determinista).

### Tests corridos (todos `--profile ci`)

- `cargo test -p engine --lib`: 102 passed, 5 ignored (+1: el de punta a punta).
- Integración `engine`: `flat_diagnosis` 22, `flat_figure_{thickness 4, triangulate 13, verify 11, zfield 15}`, `flat_fold_test` 25, `flat_layers_{cells 8, constraints 16, math 5, overlay 14, search 29, solver 14, sweep_status 3}`, `flat_portability` 5, `interpret_assign` 12, `mv_assign` 14: 216 passed, 0 failed.
- Dorados: `cargo test -p figure-protocol` 83 passed, 31 ignored, 0 failed (huellas de la figura, pasan por el resolvedor de capas); `cargo test -p formats --test flat_layers_oracle_test` (dorados de Flat-Folder) 13 passed, 7 ignored, 0 failed. NINGÚN dorado cambia; los 5 fixtures del overlay (`chords8/14/30`, `fan`, `overlap`) siguen bit a bit.

### Archivos

| Archivo | Acción |
|---|---|
| `engine/src/flat_layers/overlay.rs` | `lines_collinear_on_segments`, `segments_cross`; dos condiciones más en el filtro del barrido; doc |
| `engine/src/flat_layers/mod.rs` | desviación nº 10 |
| `engine/tests/flat_layers_overlay_test.rs` | `assert_fiel` comprueba cruces; 2 tests con líneas literales (4 casos) |
| `engine/src/flat_fold.rs` | test de punta a punta de los cuatro casos; doc del proptest |

### Riesgos

- Más barridos pueden «no cerrar» y el `eps` elegido puede ser más FINO que el de Flat-Folder donde el grueso era un grafo falso. Si NINGÚN barrido cierra queda el respaldo original (`eps_i = 2`, sin validar), como antes. En los siete patrones medidos no cambia ningún `eps_i`.
- La colinealidad mide contra la recta de la línea más larga con `2·eps`: dos pliegues casi colineales (importados, desviación δ) que el barrido junta solo en parte se rechazan a ese `eps`; el resultado es un `eps` más fino. No se ha visto en el corpus local.
- `segments_cross` es O(S·k) con k = segmentos que se solapan en `x`; en un grafo con muchos segmentos largos casi horizontales tiende a O(S²). Medido: ≤ +11 % en el overlay del corpus local.
- El corpus de 741 ejemplos de Flat-Folder sigue sin estar en el repo.

Commit: `0fefeaa fix(engine): el eps adaptativo rechaza segmentos con lineas no colineales y cruces sin punto`. Verificación de cierre: `cargo check -p engine --target wasm32-unknown-unknown --profile ci` ok; `cargo fmt -p engine -- --check` ok; `cargo clippy -p engine --all-targets --profile ci -- -D warnings` ok (un `type_complexity` en el test, resuelto con `type Caso`).

### Siguiente
2.8 (`tope_agotado_es_too_expensive`). El oráculo de capas ya no tiene residuos medidos en abanicos (0 de 360 000 + 737 280 llamadas); los nogoods de la 2.6/2.7 se apoyan en él.

## Lote 2 — 2.8: los topes son `TooExpensive`, nunca `Unsatisfiable` (2026-12-07) — CERRADA (`5f2b217`)

Modo: Strict TDD. Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 --test interpret_assign_test tope`.

### Evidencia TDD
- RED: honesto, NO hubo rojo. Las tres ramas (`TooExpensive{Local}` por `SAT_CONFLICT_CAP`, `{Global}` por `work_cap`, `{Rounds}` por `max_rounds`) ya existían desde 2.4/2.5/2.7; los tests pasaron en verde a la primera. Su fuerza la dan los mutantes. Un primer intento de dos tests falló por MI hipótesis, no por el código: (a) el caso `Global` con `work_cap: Some(0)` sobre la rejilla 5×5 de la 2.7 no se rinde (la segunda vuelta no tiene libres y las capas deciden con la semilla, sin gastar trabajo); se cambió a la rejilla 4×4 con todo `Ridge` libre, que sí necesita búsqueda; (b) la rejilla de bisagras del caso `Local` daba `Global(PinnedVertices)` con el tope por defecto, no `Assigned`; medida una familia (n=2..5, bisagras horizontales/verticales) y se eligió la 3×3 con las horizontales `Hinge` y las verticales `Ridge`, que con el tope por defecto da `Assigned` y con `sat_slice: 1, sat_conflict_cap: 0` da `TooExpensive{Local}` (el SAT necesita un conflicto: la rebanada mínima es 1).
- Tests (4): `tope_agotado_es_too_expensive_local` (`explored >= 1`; con el tope por defecto, `Assigned`), `..._global` (rejilla 4×4 libre con `work_cap: Some(0)`; por defecto `Assigned`), `..._rondas` (rejilla 5×5 de la 2.7: `max_rounds: 1` ⇒ `{Rounds, explored: 1}`; con 2 ⇒ `Assigned{rounds:2}`) y `el_tope_de_rondas_no_se_confunde_con_unsatisfiable` (el crimp imposible del borde: con `max_rounds: 1` es `TooExpensive{Rounds}`, con el tope por defecto `Unsatisfiable{rounds:2}`). Todos corren con `step(1)` y `step(∞)` y exigen el MISMO veredicto (`correr_con`), y todos terminan (el bucle de la prueba tiene tope de 100 000 pasos).
- Mutantes (uno a uno, restaurados con `git checkout` y comprobados con `git diff`): M1 `Undef` local → `LocallyUnsat` CAZADO; M2 `explored: 0` en local CAZADO; M3 `TooExpensive{Global}` → `Global(Failed)` CAZADO (2 tests); M4 `TooExpensive{Rounds}` → `Unsatisfiable` CAZADO (2 tests); M5 `rounds >= max` → `rounds > max` CAZADO (2 tests); M6 `explored` de rondas +1 CAZADO.

### Decisiones
- `explored` de `Stage::Rounds` es el número de vueltas a las capas hechas (1 con `max_rounds: 1`), no conflictos.
- Un tope bajo de rondas puede convertir un `Unsatisfiable` real en `TooExpensive`: es lo correcto (no se agotaron las alternativas) y queda fijado por `el_tope_de_rondas_no_se_confunde_con_unsatisfiable`.

## Lote 2 — 2.9: un caso por veredicto de `InterpretOutcome`, con su localización (2026-12-07) — CERRADA (`5f2b217`)

### Evidencia TDD
- RED: ninguno (el enum se cerró en 2.5/2.7 y cada rama tiene su mapeo); verde a la primera, fuerza por mutación. El primer intento falló por mis expectativas: con todo `Ridge` y la diagonal, el `NotFlat` señala SOLO el centro (el extremo en la esquina es de borde y admite cualquier tupla; la medida «dos vértices» de la 2.4 era de otra rejilla); y un rayo a 40° que se salía del papel (`OutOfPaper`), corregido.
- Test `veredictos_interpret_outcome` (integración, un solo test con 7 casos, todos con `step(1)` == `step(∞)`): `Assigned` (`unfolded` = la diagonal, `unchecked 0`, `rounds 1`), `NotFlat` por grado impar (el centro, `OddDegree{5}`), `NotFlat` por Kawasaki (cuatro rayos a 0°/40°/180°/270°: solo el centro, `Kawasaki{residual > 1e-3}`), `LocallyUnsat` (papel 2×2 con cuatro contornos de paridad 0: `vertices == [centro]`), `Unsatisfiable` por CLÁUSULA VACÍA (tira 2,1,2 con V,V todo `MvReal`: `rounds 1`, caras < 3), `Unsatisfiable` tras iterar (crimp del borde: `rounds 2`, caras < 6) y `TooExpensive{Rounds, explored 1}`.
- Mutantes: N1 motivo del vértice fijo `Assignment` CAZADO; N2 núcleo = todos los vértices CAZADO; N3 `unfolded` vacío CAZADO; N4 `rounds` sin sumar la vuelta CAZADO; N5 cláusula vacía → `TooExpensive` SOBREVIVIÓ en el primer juego (el `Unsatisfiable` del test llegaba por el SAT sin modelo, no por la cláusula vacía) → añadido el caso de la tira todo `MvReal` → CAZADO.

### Decisiones
- `GlobalFailure` no entra en el «un caso por veredicto» de la tarea (no es uno de los cinco nombrados); queda cubierto por `vertice_sin_comprobar_que_no_pliega_es_fallo_global` (2.7).

## Lote 2 — 2.10: la `Reference` sin promover no participa y queda como propuesta pendiente (2026-12-07) — CERRADA (`4576027`)

### Qué dice la spec y qué se implementa
La spec («referencia sin aceptar»): la gris no participa, ni se pliega ni cambia de estado, y «el informe (si procede) la menciona como propuesta pendiente». El mecanismo de propuestas es del lote 4 (`ProposalJob`) y del 8; aquí SOLO lo mínimo que el motor puede devolver hoy: `InterpretJob::pending_references() -> Vec<usize>` = índices de la entrada con rol `Reference` mientras `promote_references` sea `false` (vacío si es `true`). No cambia el enum `InterpretOutcome` (no hay variante nueva ni campo en cada variante): el informe de la UI/protocolo lo lee del job.

### Evidencia TDD
- RED (razón correcta, de compilación como en 2.2-2.4): `E0599 no method named pending_references found for struct InterpretJob`. El comportamiento de «no participa» ya estaba cubierto por la 2.5 (`la_referencia_sin_promover_queda_sin_plegar_aunque_traiga_marcador`); lo nuevo es la lista.
- GREEN: campo `pending` calculado en `InterpretJob::new` + el accesor.
- Test `referencia_sin_promover_no_participa`: la diagonal `Reference` con marcador valle da un `InterpretOutcome` IDÉNTICO al del mismo patrón con la diagonal ya `Flat` (el marcador no influye ⇒ no participa), `Flat` en la salida y fuera de `unfolded`, `pending_references == [diagonal]` (también con la diagonal ya `Flat`, el caso `.cp` código 4); con `promote_references: true` SÍ participa (el SAT la deja «sin plegar» porque con ella el centro es impar) y la lista queda vacía; con la diagonal `Hinge` (que no es propuesta) la lista es vacía.
- Mutantes: Q1 lista siempre vacía CAZADO; Q2 condición invertida CAZADO; Q3 dominio promovido siempre (`crease_domain(r, true)`) CAZADO (2 tests); Q4 incluir `Hinge` en la lista SOBREVIVIÓ → añadido el caso de la bisagra → CAZADO.

### Decisiones
- La lista vive en el JOB, no en el veredicto: el veredicto `Assigned` también la necesita (es el caso de la spec: la gris sin aceptar y el cálculo termina bien) y meterla en cada variante habría tocado el contrato público del enum que el lote 9 aún tiene que fijar. Si el lote 9 prefiere llevarla en el veredicto, es mover una llamada.
- NO se adelanta el lote 4: nada aquí calcula la propuesta (qué hacer con la referencia), solo dice cuáles quedan pendientes.

## Lote 2 — 2.11: no regresión, `roles: None` y todo `MvReal` (2026-12-07) — CERRADA (`19dd46f`)

### Qué se compara
`AssignReport` y el enrutado por roles viven en `figure-protocol` (lote 9; hoy `AssignRequest` no lleva `roles`). A nivel de motor, lo que decide si «roles: None» y «todo MvReal» dan lo mismo es (a) `structural_mode` y (b) que el motor por roles, aun FORZADO, no cambie lo que hoy hace `mv_assign`. Test `roles_none_y_mvreal_misma_asignacion` (integración) sobre cinco patrones que ya pliegan: Miura 3×3 (fixture), waterbomb 1×1 (dos diagonales y dos medianas, con la M/V que `assign_mountain_valley` le halla), tira 2-1-2 V,M, tira acordeón V,M,V y tira 2-1-2 M,V. Para cada uno: (1) `structural_mode(None)`, `(Some(todo MvReal))` y `(Some(todo Free))` son `false` (camino de hoy); (2) `InterpretJob` con todo `MvReal` da `Assigned` con la asignación DIBUJADA intacta, `free 0`, sin «sin plegar», 1 vuelta, y `assign_mountain_valley` sin libres da `NothingFree` (el camino de hoy no calcula nada); (3) `InterpretJob` con todo `Free` da un `Assigned` IGUAL (`PartialEq` de toda la estructura: asignación, contadores y `solutions`) al de `assign_mountain_valley` con todos los pliegues libres.

### Evidencia TDD
- RED: ninguno, la propiedad ya se cumplía (verde a la primera, y lo digo). Un intento previo falló por una fixture MÍA: un waterbomb con diagonales monte y medianas valle (4+4) viola Maekawa en el centro (`NotFlat`, no un fallo del motor); se tomó la M/V del asignador de hoy como dibujada.
- Mutantes: R1 `MvDomain::Drawn` → libre en el global CAZADO; R2 `Free` cuenta como estructural (`structural_mode`) CAZADO; R3 dominio de `MvReal` con M/V libre CAZADO; R5 los `Free` no se liberan en el global CAZADO. (Un intento de R4 no compiló —match no exhaustivo— y se descartó.)

### Decisiones
- La comparación a nivel de `AssignReport` del protocolo y la ruta `roles None → MvAssignJob` se prueban en 9.3 (`roles_none_ruta_de_hoy`); aquí queda la garantía del motor.
- No se compara el 3D (tolerancia): esta tarea no toca física.

## Lote 2 — 2.12: cierre del lote (2026-12-07)

Verificación COMPLETA (todo `--profile ci`, `CARGO_PROFILE_TEST_DEBUG=0`, `-j 2`):
- `cargo test -p engine`: lib 102 passed / 5 ignored; 49 binarios de integración; en total 666 passed, 0 failed, 11 ignored (3 min 11 s). `interpret_assign_test` 19, `mv_assign_test` 14.
- `cargo test -p figure-protocol`: 83 passed, 0 failed, 31 ignored (sin cambios).
- `cargo test -p formats --test flat_layers_oracle_test`: 13 passed, 0 failed, 7 ignored (dorados de Flat-Folder intactos).
- Proptest `borde_predicado_contra_oraculo_en_abanicos` (1024 casos, semilla nueva en cada ejecución) 6 ejecuciones aparte de las de la suite: 0 fallos en las 6 (1,3-1,4 s cada una).
- `cargo check --target wasm32-unknown-unknown -p client --profile ci`: verde; `cargo fmt --all -- --check`: limpio; `cargo clippy -p engine --all-targets --profile ci -- -D warnings`: limpio.

### Qué queda abierto del lote 2
Nada bloqueante. Quedan PROVISIONALES a calibrar en 11.2: `SAT_SLICE` 1000, `SAT_CONFLICT_CAP` 100 000, `MAX_ROUNDS` 64. La lista de referencias pendientes vive en el job (`pending_references`), a decidir en el lote 9 si viaja en el veredicto. 10.6b (el tope en unidades no acota el tiempo) sigue en pie.

## Lote 3 — Motor: «sin plegar» hacia `Flat` (2026-12-07)

### 3.1 `planarize_unfolded_a_flat` + integridad
- RED 1 (razón correcta, de compilación): `E0599 no variant ... named Unfolded found for enum SegmentAssignment`. GREEN: `SegmentAssignment::Unfolded` (SOLO entrada de `planarize`) → `CreaseAssignment::Flat` en `as_crease`. El test planariza un cuadrado con una horizontal `Unfolded` y un valle vertical: dos tramos `Flat`, dos de valle, ninguna montaña.
- Mutantes (de uno en uno, restaurados y comprobados con `git diff`): P1 `Unfolded→Valley` CAZADO (el conteo de `Flat` da 0); P2 `Unfolded→Cut` CAZADO (`planarize` falla).
- RED 2 `check_integrity_rechaza_unfolded_dentro_de_element_kind` (`editor-core/src/document.rs`; la `check_integrity` de la tarea es la del DOCUMENTO, no la de `cp.rs`): primero se añadieron los brazos obligados de los `match` exhaustivos (ver abajo) y el test falló por la razón correcta (`expect_err` sobre `Ok`). GREEN: rechazo en el bucle de elementos con motivo explicable («lleva «sin plegar» dentro de su tipo»). Mutantes: I1 `Unfolded→Cut` en la condición CAZADO; I2 condición `false && …` CAZADO.
- Brazos añadidos por el `match` exhaustivo (cambio mínimo, ningún comportamiento nuevo porque la integridad impide que exista dentro de `ElementKind`): `editor-core/src/document.rs` (invertir M/V: queda igual; `validation_hash`: etiqueta 3), `client/src/{editor_panels,editor_ui,ui}.rs` (etiqueta «Sin plegar», color gris de referencia), `formats/src/style.rs` (`stroke_for` → `Stroke::Auxiliary`, el trazo gris que pide la spec para SVG/PDF; con aserción en `color_profile_matches_the_oripa_legend`; mutante `Auxiliary→Border` CAZADO).
- «fold/maekawa/`bar_hinge` lo tratan como no-pliegue»: comprobado leyendo (`maekawa.rs` ignora `Flat`, `flat_fold` filtra por `fold`, `bar_hinge` filtra con `is_fold`) y medido en la 3.2.

### 3.2 `flat_en_bar_hinge_diedro_cero` (medición) — `engine/tests/unfolded_bar_hinge_test.rs`
- RESULTADO: el comportamiento YA era correcto, VERDE A LA PRIMERA (no hay RED que perseguir). **No hace falta forzar `BuildRequest::Physics`**: el 3D con bisagras sin plegar sale por el camino RÍGIDO (`bar_hinge_solve`), 1 GDL, sin `DisconnectedFaces`.
- MEDIDA: |θ| máximo de los tramos `Flat` en toda la trayectoria = **0 exacto** (0e0; la cota de la tarea es 1e-6), con el valle llegando a |θ| = 3,1102 (≈ 0,99π); longitudes de barra conservadas (< 1e-9) en cada fotograma y la mitad izquierda plana (volumen < 1e-9). Igual en la horizontal y en la diagonal. Cotas, no huellas: la física no es portable bit a bit.
- Dos tests: la horizontal (la del enunciado) y una DIAGONAL, añadida porque con la horizontal el mutante «`is_fold` cuenta `Flat`» SOBREVIVÍA (un cruce recto de valle + Flat es un mecanismo de 1 GDL con el mismo resultado); con la diagonal el vértice de cruce cambia y el mutante cae.
- Mutantes: B1 `Unfolded→Mountain` CAZADO; B2 `Unfolded→Valley` CAZADO (ambos tests); B3 `CreaseAssignment::is_fold` incluye `Flat` SOBREVIVIÓ con la horizontal → añadida la diagonal → CAZADO.

### Decisiones tomadas
- «`check_integrity`» de la tarea = `EditorDocument::check_integrity` (el documento); la de `cp.rs` valida el CP y no ve `SegmentAssignment`.
- Los brazos de cliente/formats son los mínimos para compilar; no se diseña UI ni exportación de «sin plegar» (lotes 6, 7 y 10).
- El test de la 3.2 mide con `planarize` (no con un JSON a mano) para cubrir la cadena entera `Unfolded → Flat → bar_hinge`.

### 3.3 Cierre del lote 3 — verificación (todo `--profile ci`, `-j 2`, `CARGO_PROFILE_TEST_DEBUG=0`)
- `cargo test -p engine`: 669 passed, 0 failed, 11 ignored (+3 sobre el cierre del lote 2: 1 lib en `planar` y 2 de integración en `unfolded_bar_hinge_test`).
- `cargo test -p figure-protocol`: 83 passed, 0 failed, 31 ignored. `-p editor-core`: 182 passed, 0 failed. `-p formats`: 326 passed, 0 failed, 26 ignored.
- `cargo fmt --all -- --check` limpio; `cargo clippy --workspace --all-targets --profile ci -- -D warnings` limpio (incluye client nativo); `cargo check -p client --target wasm32-unknown-unknown --profile ci` verde.
- Sin procesos cargo/rustc vivos al terminar.

### Riesgos
- `SegmentAssignment` ganó una variante: cualquier `match` exhaustivo nuevo en lotes posteriores la verá; los brazos actuales de client/formats son provisionales (los lotes 6, 7 y 10 deciden la UI y la exportación reales de «sin plegar»).
- El test de la 3.2 mide en un cuadrado con un solo valle; un `Flat` que pasara por un vértice con varios pliegues no está medido (lo cubrirá la figura real del dragón en el lote 5/8).

## Lote 4 — Motor: propuestas (`engine::proposals`) (2026-12-07)

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion`. Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 --lib <filtro>`. Mutantes con un script (copia de respaldo → mutación → test → restaurar), comprobado con `md5sum` antes/después.

### 4.1 `totalizer_recorta_a_ub_mas_1` (`assignment/encode.rs`) — `8af262f`
- RED (razón correcta, compilación): E0425/E0433 `totalizer`, `CountDescent`, `DescentStatus` no existen.
- GREEN: `totalizer(solver, lits, ub)` propio (árbol binario, dirección «al menos», cada nodo recortado a `ub+1` salidas; BatSat no trae cardinalidad) y `CountDescent` (búsqueda lineal SAT-UNSAT por asunciones: cada modelo con `c` ciertos asume `¬out[c−1]`; el totalizador se construye UNA vez con el UB del primer modelo; un paso = una llamada al solver con `slice` conflictos; `Optimal{count}`, `Infeasible`, `TooExpensive{explored}`, nunca `Infeasible` por tope). `SatSolver::model()` y `Lit::eval` para guardar el mejor modelo (la última llamada, la `Unsat` que prueba el mínimo, lo pisa).
- Test: (1) para n ≤ 6 y todo `ub`, `out.len() == min(n, ub+1)` y asumir `¬out[k]` es EXACTAMENTE «a lo sumo k» en las 2^n asignaciones; (2) 400 instancias al azar (LCG determinista; cláusulas de 2-3 literales sobre n ∈ 2..8 de coste + 2 auxiliares) contra la fuerza bruta: mismo mínimo, modelo válido, `outputs ≤ primer UB`; con «no vacío» asertado (> 50 factibles, > 5 infactibles, > 20 con descenso real); (3) asunciones base y tope (palomar 10 con tope 100 ⇒ `TooExpensive`).
- Un fallo de MI test por el camino: el primer generador (3-SAT, m ≤ 2·vars) daba 1 infactible de 400 y no cumplía el «no vacío»; se densificó.
- Mutantes (5/5 CAZADOS): T1 sin recorte a UB+1; T2 sin la cláusula de la última salida (`>` → `>=`); T3 cota «≤ c−2»; T4 `Unsat` con mejor modelo → `Infeasible`; T5 totalizador con `ub = c` (una salida de más).

### 4.2 `candidatas_rayos_por_direcciones_de_rejilla` (`engine/src/proposals.rs`, módulo nuevo) — `db217e8`
- RED (compilación): E0422/E0425 `Lattice`, `Candidate`, `candidate_rays` no existen.
- GREEN: `Lattice { origin, cell, diagonals }` (la rejilla ENTRA como parámetro: el motor no depende de `editor-core`); `candidate_rays(cp, defectuosos, lattice)`: desde cada vértice defectuoso, un rayo por cada dirección de la rejilla (4, u 8 con diagonales) que no ocupe ya un pliegue suyo (de CUALQUIER tipo, también referencias y `Flat`: así una candidata nunca duplica un trazo), hasta lo PRIMERO que toca (vértice, interior de un pliegue = punto en T, o borde); segundo nivel desde los extremos que no están en el borde, sin volver por donde vino; nunca tercer nivel. Los rayos se miden contra lo DIBUJADO, no contra otras candidatas (pueden cruzarse: el planarizado las parte). Deduplicado por extremos (se queda el nivel menor).
- Test: (1) plisado 4×4 sin el tramo (1,2)-(2,2), rejilla ortogonal: UNA candidata, ese tramo; (2) un rayo que choca con el interior de un pliegue sigue un nivel más y para en el siguiente (no hay tercero); (3) con diagonales: los 9 de nivel 1 exactos, tres de nivel 2 desde (2,3), nada desde el borde, todos por direcciones de la rejilla y de una celda.
- Mutantes: C1 sin segundo nivel, C2 segundo nivel también desde el borde, C3 sin direcciones ocupadas, C4 el rayo hasta lo ÚLTIMO, C6 en un punto en T sin ocupar la dirección del pliegue → CAZADOS. C5 (sin excluir la dirección de vuelta en el nivel 2) SOBREVIVE y es EQUIVALENTE: el rayo de vuelta llega al vértice de origen y da el mismo tramo de nivel 1, que el deduplicado quita (se deja la exclusión: ahorra un rayo).

### 4.3 `completacion_minima_propone_ese_pliegue` y 4.4 `promover_referencia_solo_en_propuesta` — `ca8fa17`
- 4.3 RED (compilación): E0425/E0433 `ProposalJob`, `ProposalParams`, `ProposalOutcome`, `ProposalStatus`, `CompletionStatus`, `Proposal` no existen. GREEN: `ProposalJob` (abajo) y `encode_preferring` en `encode.rs` (polaridad inicial «sin plegar» para lo que tiene coste: el primer UB sale pequeño; no cambia qué es satisfacible; `encode` = `encode_preferring(.., &[])`).
- Un fallo de MI test: comparaba coordenadas bit a bit y las del plisado 5×5 salen de `planar` con ULPs (paso relativo 1e-12); se pasó a comparar con tolerancia (`mismas`). Tras el verde se añadió un caso de dos tramos SEGUIDOS (una sola propuesta de 2 tramos) porque ningún caso ejercitaba el agrupado por componentes.
- Test 4.3: cuatro tramos quitados de un plisado 4×4 (rejilla ortogonal y con diagonales) ⇒ exactamente `[Completion{ese tramo}]`, `Minimal{1}`, entrada intacta; dos tramos lejanos (5×5) ⇒ DOS propuestas, `Minimal{2}`; dos seguidos ⇒ UNA de 2 tramos; sin rejilla ⇒ ninguna propuesta y `NotFound` (no se inventan direcciones).
- Mutantes 4.3 (4/4 CAZADOS): M1 sin unir componentes; M3 elegidos = los NO plegados; M8 candidatas `Always` en vez de opcionales; M9 coste también en los pliegues de la entrada.
- 4.4 RED (compilación): E0599 «no variant named `PromoteReference`». GREEN: `promotable` (rol `Reference` con marcador M/V o ya `Flat`); en el patrón AUMENTADO (y solo ahí) entra como `crease_domain(Reference, true)` y con coste 1 por tramo; un `Flat` entra como valle de marcador (la estrella de las tablas solo ve pliegues M/V). Cada grupo conexo de referencias elegidas = un `PromoteReference{creases}` con índices de la ENTRADA.
- Test 4.4: el tramo (1,2)-(2,2) como `Reference` (con marcador y ya `Flat`, el caso `.cp` 4) ⇒ `[PromoteReference{[ese]}]`, `Minimal{1}`, entrada intacta; el MISMO patrón por `InterpretJob` por defecto sigue dando `NotFlat` en (1,2) y (2,2) y `pending_references == [ese]` (la referencia solo entra para PROPONER); una referencia que no hace falta no se propone (`NotNeeded`, lista vacía).
- Mutantes 4.4 (4/4 CAZADOS): R2 referencia sin promover en el aumentado; R3 la `Flat` sin entrar como pliegue; R4 referencias sin coste; R5 referencias tratadas como completaciones.

### 4.5 `ajuste_a_rejilla_una_propuesta` — `063a293`
- RED (compilación): E0425 `VertexMove`, E0599 `Proposal::Snap`. GREEN: `snap_proposal`: TODOS los vértices al punto más cercano de la rejilla; se propone UNA sola vez y solo si (i) ningún vértice se mueve más de `snap_max_move_cells` celdas (si uno queda lejos, la rejilla no es la de este patrón y no se ajusta a medias), (ii) re-planarizado por `planar` tiene los MISMOS vértices y pliegues que el original re-planarizado (nada se funde, nada cae sobre el interior de otro pliegue, ningún pliegue de largo cero) y no más impares, y (iii) BAJA los vértices interiores de grado par con Kawasaki > `LOCAL_ANGLE_TOLERANCE`. La geometría ajustada es VIRTUAL (copia): las tablas, los rayos y las completaciones se calculan sobre ella y llevan `requires_snap: true` (también las promociones). El ajuste va el primero y se conserva aunque el SAT dé `TooExpensive`/`NotFound`.
- Test (6 casos): ruido ≤ umbral en 3 vértices ⇒ UNA propuesta con los 3 movimientos (de la posición ruidosa al punto exacto), Kawasaki `kb > 0` → `ka == 0`, nada más; ruido + tramo quitado ⇒ ajuste + completación exacta con `requires_snap`; ruido 0,3 celdas ⇒ sin ajuste; recta paralela desplazada (no baja Kawasaki) ⇒ sin propuestas; dos rectas a 0,04 celdas (se fundirían) ⇒ sin ajuste aunque otro vértice mejoraría; un vértice que caería sobre el interior de otro pliegue ⇒ sin ajuste.
- Mutantes: S1 sin umbral, S2 `<` → `<=` en Kawasaki, S3 sin comparar pliegues tras re-planarizar, S5 `requires_snap` siempre falso, S6 la geometría de trabajo sin ajustar → CAZADOS. S4 (quitar la guarda «no más impares») SOBREVIVE: con «mismos vértices y pliegues» no se ha construido un ajuste que cambie la paridad; se mantiene como defensa explícita de la spec («sin crear impares»). Declarado.

### 4.6 `patron_limpio_sin_propuestas` y 4.7 `proposal_job_independiente_del_troceo` — VERDES A LA PRIMERA
- Honesto: no hubo RED. El job y su troceo existen desde la 4.3; estos tests fijan propiedades que ya se cumplían. Su fuerza, por mutantes.
- 4.6: Miura 3×3 (fixture) con `MvReal`, `Free` y `Ridge`, sin rejilla y con una que no es la suya; waterbomb sintético con `Free` y `Ridge` sobre su rejilla con diagonales; plisado completo ⇒ `{proposals: [], completion: NotNeeded}`.
- 4.7: 17 casos (plisados 4×4 y 5×5 con tramos quitados sueltos/seguidos/varios, con y sin ruido, y la referencia gris): mismo veredicto con `step(∞)`, `step(1)`, `step(3)` y con rebanada de 1 conflicto; con tope declarado (`sat_conflict_cap: 0`) cada veredicto es el MISMO que sin tope o `TooExpensive{explored ≥ 1}` (nunca otro), con el ajuste conservado y sin completaciones a medias; al menos un caso necesita conflictos (no vacío).

### `ProposalJob` (lo que se entrega)
- Entrada: `(cp, roles, lattice: Option<Lattice>, ProposalParams)`, la misma forma que `InterpretJob` (roles en paralelo a `cp.creases`; `Err(LengthMismatch)` si no). Trabaja sobre COPIAS: la entrada no cambia (asertado con la huella JSON en 4.3-4.5).
- Fases y unidades: `Snap` (1: el ajuste, con dos planarizados) → `Tables` (1 vértice) → `LocalSat` (1 rebanada; solo si ninguna tabla está vacía: su núcleo da los defectuosos; `Sat` ⇒ `NotNeeded`) → `Candidates` (1: rayos + patrón aumentado por `planarize_with_border`, con el borde reconstruido de los pliegues `Border`) → `CandidateTables` (1 vértice) → `Minimize` (1 llamada de `CountDescent`).
- Salida: `ProposalOutcome { proposals: [Snap?, PromoteReference*, Completion*], completion: NotNeeded | Minimal{tramos} | NotFound{vertices} | TooExpensive{explored} | Unavailable(String) }`. Los `vertices` de `NotFound` son índices de la entrada.
- Los defectuosos: vértices con tabla vacía (cualquier motivo); si no hay, el núcleo del SAT local.
- Mínimo: en número de TRAMOS del patrón aumentado (candidatas + referencias, coste 1 cada uno); una candidata cortada por otra cuenta como dos tramos.

### Decisiones tomadas (no estaban escritas)
- `SNAP_MAX_MOVE_CELLS = 0.1` (celdas, la menor de las dos) es la ÚNICA constante nueva: la nombra el diseño (D7) como punto de calibración; PROVISIONAL hasta la 11.1 (PARADA C). Tolerancias reutilizadas: `LOCAL_ANGLE_TOLERANCE` (Kawasaki del ajuste, la de las tablas), `SAT_SLICE`/`SAT_CONFLICT_CAP` (topes del job, los de `InterpretJob`). La tolerancia de longitud (1e-9 × extensión) es solo «toca / no toca» para rayos y mapeos sobre geometría ya planarizada (como `planar`, que usa 1e-12). `TOLERANCIA_VERTICES` (5e-4) es de la curación del import en `formats`: no aplica aquí.
- La rejilla entra como `Lattice { origin, cell, diagonals }` (puntos y direcciones), no como `GridFamilies`: `editor-core` (lote 8, `infer_noisy_lattice`) la traduce. Con `diagonals` las diagonales son las de la CELDA (45° si es cuadrada).
- Si UN vértice queda a más del umbral, no hay ajuste (la rejilla no es la de este patrón): no se ajusta a medias.
- «Sin crear degenerados ni impares» se comprueba re-planarizando por `planar` el original y el ajustado y exigiendo los mismos vértices y pliegues (y no más impares). «Baja Kawasaki» cuenta solo vértices interiores de grado PAR con los pliegues que participan (los impares son otro defecto).
- Las candidatas no pueden ir por una dirección ocupada por NINGÚN trazo del vértice (referencias y `Flat` incluidos): por eso una referencia no tiene «competidora» por su mismo sitio y se propone su promoción.
- Promociones y completaciones van en propuestas SEPARADAS aunque se toquen (la spec las trata como tipos distintos); cada grupo CONEXO es una propuesta (aceptar medio grupo dejaría un impar). `PromoteReference` lleva índices de pliegue de la ENTRADA (si el aumentado partió la referencia, la promoción es del trazo entero).
- Con `TooExpensive` o `NotFound` el ajuste se propone igual (no depende del SAT); nunca se propone un conjunto no probado mínimo.
- Con `count == 0` (no ocurre con defectos reales) el veredicto es `NotNeeded`.
- `encode` gana `encode_preferring` (polaridad «sin plegar» primero para lo que tiene coste); `SatSolver` gana `model()` y `Lit::eval`. Nada fuera de `engine` usa aún `proposals`: ningún contrato público usado fuera cambia.

### Riesgos
- El mapeo de tramos del aumentado a su origen es O(tramos × trazos) y se hace en UNA unidad, como el planarizado; en el dragón (~1000 pliegues) son ~1e6 comprobaciones: cabe en un fotograma según lo medido del planarizado (3-11 ms wasm) pero NO está medido. A medir en la 11.x con el dragón.
- `Unavailable`: patrones cuyo borde no es un ciclo simple de pliegues `Border` (o con cortes, no probados) no tienen completaciones. Los papeles del editor (cuadrado, rectángulo, polígono) sí lo son.
- S4 (guarda de impares del ajuste) sin mutante cazado; la cobertura del dragón real (3 completaciones de 4 celdas, gris de 2 tramos, ajuste 22) queda para la 11.3/11.4 con `ORIGAMI_FIXTURES`.
- Las completaciones resuelven solo lo LOCAL; un `Unsatisfiable` global no genera propuestas (`NotNeeded` si las tablas ya se satisfacen).

### 4.8 Cierre del lote 4 — verificación (todo `--profile ci`, `-j 2`, `CARGO_PROFILE_TEST_DEBUG=0`)
- `cargo test -p engine`: 676 passed, 0 failed, 11 ignored en 53 binarios (+7 sobre el cierre del lote 3: 1 en `encode` y 6 en `proposals`); lib 110 passed / 5 ignored.
- `cargo test -p figure-protocol`: 83 passed, 0 failed, 31 ignored (sin cambios). Ningún otro crate tocado.
- `cargo clippy --workspace --all-targets --profile ci -- -D warnings`: limpio. `cargo fmt --all -- --check`: limpio. `cargo check -p client --target wasm32-unknown-unknown --profile ci`: verde.
- Commits: `8af262f` (4.1), `db217e8` (4.2), `ca8fa17` (4.3+4.4), `063a293` (4.5), `1910037` (4.6+4.7) y el de cierre. Mutantes del lote: 26 probados, 24 cazados, 1 equivalente (C5), 1 superviviente declarado (S4).

### Siguiente
Lote 5 (import con roles, `formats`). Para el lote 8: `editor-core` tiene que traducir su rejilla con ruido (`infer_noisy_lattice`, aún no escrita) a `Lattice`, aplicar `Snap` moviendo vértices, `Completion` como trazos `Completion`/`Unassigned`/`computed` y `PromoteReference` cambiando el rol/estado de esos trazos (y `InterpretParams::promote_references` sigue siendo global: la granularidad por trazo es del 8).

## Lote 5 — Import con roles (`formats`) (2026-12-07)

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion`. Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p formats --profile ci -j 2 --lib <filtro>` (o `--test <archivo>`). Mutantes con un script (copia de respaldo, mutación, test, restauración) comprobado por `md5sum`. Fixtures: `dragon.pdf` copiado (el original NO se tocó) a una carpeta del scratchpad apuntada por `ORIGAMI_FIXTURES`.

### Qué se entrega
- `formats/src/conventions.rs` (nuevo, 5.1): `Hue {Green, Brown, Red, Blue, Gray, Black, Other}` + `Hue::from_rgb`, `Convention::Lang`, `detect(no_es_monte_valle, tonos)` y `roles_from_assignments(cp)` (M/V→`MvReal`, borde y corte→`Border`, `Flat`→`Reference`).
- `pdf_import.rs` (5.2-5.4): el tono viaja como 4.º elemento de `ColoredSeg` por TODO el curado (poda, curado, soldadura, partido); al final, `PdfOutcome.roles` (uno por pliegue, en paralelo a `cp.creases`). Convención de Lang = Maekawa roto (`assignment_not_mountain_valley`) ∧ paleta ⊂ Lang con algún color estructural: verde→`Contour{0}`, marrón→`Contour{1}`, rojo→`Ridge`, azul→`Hinge`, borde→`Border`. Sin convención: `Free` si Maekawa falla, `MvReal` si se cumple. El gris deja de tirarse: entra DESPUÉS del curado como pliegue `Flat` + `Reference`, con su geometría exacta (sin curar: no mueve nada del patrón; los vértices del patrón conservan su índice). La nota `AuxiliaryIgnored` pasó a `AuxiliaryAsReference` (texto nuevo en `importers.rs`).
- `registry.rs`/`importers.rs` (5.5-5.7): `PatternImport.roles: Option<Vec<CreaseRole>>` (todos los importadores devuelven `Some`); FOLD/`.cp`/SVG/PNG por `roles_from_assignments`; PDF por los suyos. La nota no-M/V sigue sin mensaje y ahora ALIMENTA la clasificación.
- Consumidores: `client/src/file_io.rs` (un test construía `PatternImport` a mano: `roles: None`). Nada más usa `PdfOutcome`/`PatternImport` por literal; `figure-protocol` y `editor-core` solo leen `.cp` y `.notes`.

### Evidencia TDD (RED / GREEN / mutación)
- 5.1 `detecta_lang_por_paleta_y_maekawa`: RED de compilación NO puro (escribí test e implementación juntos); el primer verde falló por un HALLAZGO real: con radio 0,18 el AZUL de ORIPA (0,2, 0,45, 0,9) cae en «azul de Lang» (distancia 0,18; su rojo a 0,19). Radio fijado en 0,1 (los colores del `dragon.pdf` caen a 0). Mutantes (4, cazados): sin Maekawa, `Other` no veta, sin «algún estructural», radio 0,2.
- 5.2-5.4: RED de compilación (E0609 `roles`, E0599 `AuxiliaryAsReference`), GREEN a la primera tras implementar. Tests: `clasifica_roles_lang`, `colores_ambiguos_son_libres` (fuera de paleta Y Lang con un color ajeno), `gris_es_referencia_no_se_tira` (geometría exacta, mismos pliegues con y sin gris, repetido/degenerado no se duplica). Mutantes (10, todos cazados): paridad del marrón, rojo↔azul, sin papel de borde, `detect` sin vetar `Other`, `Free`→`MvReal`, gris `take(0)`, `Reference`→`Free`, gris como `Mountain`, sin dedupe, sin descartar degenerados. Dos tests existentes cambiaron de aserción (el gris ahora entra como `Flat`): `el_gris_neutro_es_auxiliar_y_no_pliega` y `una_auxiliar_gris_en_un_vertice_bloqueante_se_senala_y_no_se_pliega` cuentan PLIEGUES, no creases.
- 5.5-5.7: RED de compilación (E0609 `PatternImport.roles`). Tests: `roles_paralelos_a_creases` (PDF, `.cp` forzado), `mv_real_en_fold_cp_svg_png` (FOLD, `.cp`, SVG y PNG reales), `cp_codigo_4_es_referencia` (`.cp` 4 y 0, FOLD `F` y `U`), `nota_no_mv_alimenta_roles_sin_mensaje` (también Lang-colores con Maekawa cumplido ⇒ `MvReal`). Mutantes (8, cazados): roles `None` en PDF / en `patron` / en `.cp` forzado, la nota con mensaje, `MvReal`→`Free`, `Flat`→`MvReal`, `Border`→`Reference`, `detect(true, ..)` (ignorar Maekawa; lo caza el caso Lang+Maekawa).
- 5.8 `import_dragon_roles_y_coordenadas` (`#[ignore]`, `formats/tests/import_dragon_roles_test.rs`): 421 trazos = 75 `Contour{0}` + 68 `Contour{1}` + 168 `Ridge` + 108 `Hinge` + 2 `Reference`, 0 `Border` (los 6 trazos negros son una firma que la poda quita: `PrunedAnnotation{6}`; el papel sale de la caja), 0 `Free`/`MvReal`; nota `AssignmentNotMountainValley{196, 0}`. COMPARACIÓN con el import previo (volcado con el código de `7bbc0ed` ANTES de tocar nada, guardado junto al PDF, fuera del repo): 192 vértices / 419 pliegues antes; ahora 194 vértices (los 2 nuevos son extremos del gris) / 419 pliegues propios + 2 grises; los 192 vértices, y cada pliegue con su asignación, IDÉNTICOS bit a bit (diferencia máxima 0). Mutantes (2, cazados): azul→`Ridge`, gris `take(1)`.

### 5.8b — MEDICIÓN del dragón de punta a punta (`formats/tests/dragon_interpretar_test.rs`, `#[ignore]`, `--profile ci`, mediana de 3)
Qué se mide: import con roles → planarizado con `engine::planar` (caja de los pliegues; los roles se reparten a los tramos por GEOMETRÍA porque el documento aún no guarda rol: lote 6) → `ProposalJob` con la rejilla INFERIDA en el test (22 divisiones, celda 16,971; 96,9 % de los vértices a ≤ 0,1 celdas) → propuestas aplicadas → `InterpretJob`.
- Patrón planarizado: 326 vértices, 723 pliegues, 398 caras (40 `Border`, 135+130 contornos, 184 crestas, 230 bisagras, 4 `Reference`: los 2 trazos grises, partidos por el planarizado).
- Hallazgo previo: los extremos del gris quedan a ~0,04 de un vértice (el import no los cura a propósito) y `planar` rechaza el pliegue colgante; en el test se pegan a ≤ 5e-4 del dibujo (2 de 4 extremos). Lo que el lote 8 tendrá que hacer al promover una referencia.
- `InterpretJob` SIN propuestas, tope 400: `NotFlat` (115 vértices), 327 unidades (326 de tablas + 1 de codificación), 6,7 ms. Por etapa: tablas 326 unidades / 6,6 ms; codificación 1 / 0,1 ms; SAT y capas globales: NO se alcanzan. Motivos: 98 Kawasaki en (1e-4, 0,1]°, 13 Kawasaki > 0,1°, 4 impares.
- `ProposalJob`: mediana 20,6 ms (tablas 326 unidades / 6,5 ms, candidatas 1, resto 13,9 ms). Salida: NINGUNA propuesta. El ajuste NO se propone porque 10 vértices quedan a más de 0,1 celdas de la rejilla (máx 0,50): «no se ajusta a medias». Completación `Unavailable("asignaciones en conflicto (Mountain sobre Valley) en el tramo cercano a (51.68, 340.00) …")`: el patrón aumentado no se pudo rehacer.
- `InterpretJob` con (las no-propuestas) aplicadas, tope por defecto (400): `NotFlat` (115 vértices), 327 unidades, mediana 6,5 ms (6,3-6,6). Con 4000 («insistir»): idéntico (6,3 ms; nunca llega a las capas globales, así que el tope no interviene).
- Veredicto: ni `TooExpensive` ni lento ⇒ la PARADA M2 literal NO se dispara. Pero el dragón NO se resuelve de punta a punta con lo del lote 4: lo bloquea el residuo Kawasaki (los 117 vértices del lote 0), que solo arregla el ajuste, y el ajuste está vetado por 10 vértices fuera de rejilla. Es la decisión de la 11.1 (`SNAP_MAX_MOVE_CELLS`, PARADA C), adelantada: ver «Decisiones abiertas».

### Decisiones tomadas (no estaban escritas)
- El gris entra SIEMPRE como `Reference` (cualquier PDF, no solo Lang): lo exige la spec («MUST NOT descartarse») y 7.4 lo da por hecho al reimportar. El editor lo mostrará como referencia (`Flat` → `add_reference`). La nota `AuxiliaryIgnored` se sustituyó (no se conserva una variante que miente).
- El gris no entra al curado ni a la poda: es lo que garantiza «coordenadas idénticas» (comprobado bit a bit) a costa de que sus extremos no se enganchen (ver hallazgo de 5.8b).
- Radio de color 0,1 (no 0,18): el azul/rojo de ORIPA no deben leerse como Lang. [S]: una sola fuente medida (el dragón); un PDF de Lang con otros tonos cae a `Free`, el comportamiento de hoy.
- El estado `Unassigned` de la 5.2 NO es del lote 5: el `cp` conserva el marcador M/V (como pide D2) y el estado lo pone el lote 8 (8.1) al crear el elemento.
- `Cut` → `Border` en `roles_from_assignments` (frontera libre, sin variable); `CreaseRole` no tiene variante de corte.
- Las tareas 5.5-5.7 viven en `formats/src/importers.rs` (tests unitarios por el registro), no en `formats/tests`: usan `pdf_note_text`, privado. Los PDF sintéticos compartidos están en `pdf_import::fixtures` (`#[cfg(test)]`).
- Los ficheros del árbol de trabajo están en CRLF (autocrlf) y los guardé en LF al editar con Python: git los normaliza; no hay ruido en el diff.

### Decisiones abiertas (para el usuario)
1. El ajuste a rejilla del dragón: o se sube `SNAP_MAX_MOVE_CELLS`, o se ajustan solo los vértices que están a ≤ umbral (ajuste parcial, hoy descartado por diseño «no a medias»), o la rejilla se infiere por familias/zonas (`infer_noisy_lattice`, lote 8). Sin ello, 98+13 vértices del dragón siguen en `NotFlat`.
2. La completación `Unavailable` por «Mountain sobre Valley» en (51.68, 340.00): una candidata cae sobre un trazo existente casi colineal (a 0,003 del borde superior). Es un defecto del lote 4 en geometría ruidosa; se arregla o se acota en la 11.3.
3. Enganchar los extremos del gris al patrón (curado propio de las referencias) en el import o al promover.

### Riesgos
- La rejilla del test se infiere por «máximo de vértices a ≤ 0,1 celdas»; si el lote 8 infiere otra, las cifras de propuestas pueden variar.
- `Free` para cualquier fichero estructural fuera de la paleta de Lang: el asignador de hoy.

### 5.9 Cierre del lote 5 — verificación (todo `--profile ci`, `-j 2`, `CARGO_PROFILE_TEST_DEBUG=0`)
- `cargo test -p formats`: 334 passed, 0 failed, 28 ignored (lib 290/0/9). `cargo test -p engine`: 676/0/11 (sin cambios). `cargo test -p editor-core`: 182/0/0. `cargo test -p figure-protocol`: 83/0/31. `cargo test -p client file_io`: 65/0 (el único cambio en client es un literal de test).
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --profile ci -- -D warnings` y `cargo check -p client --target wasm32-unknown-unknown --profile ci`: limpios.
- Commits: `fabd09e` (5.1), `f372708` (5.2-5.7), `102e53e` (5.8) y el de la 5.8b + cierre. Mutantes del lote: 26 probados, 26 cazados (4 + 10 + 8 + 2 + 2); ningún equivalente ni superviviente. La 5.8b es una medición, sin mutantes.
- Gotchas: (1) `python open(..,'w')` en Windows escribe CRLF: usar `newline=''`; (2) el import del PDF NO cura el gris; (3) `planar` rechaza un pliegue colgante, así que un `Reference` que no toca el patrón rompe el planarizado de quien lo incluya.

### Siguiente
Lote 6 (documento y `.origami` v2). Antes, decidir las «Decisiones abiertas» de la 5.8b (el ajuste del dragón y la completación `Unavailable`), que condicionan 11.1/11.3.

### Decisión del usuario tras la 5.8b (2026-12-07)

- Ajuste a rejilla: la rejilla sale de `infer_noisy_lattice` con subdivisión y familias (8.3). Se descartan subir `SNAP_MAX_MOVE_CELLS` y el ajuste parcial: el criterio «todo o nada» se mantiene. Motivo: un vértice a 0,5 celdas suele estar en otra subdivisión o en un cruce de diagonales, no ser ruido.
- Los dos defectos de la 5.8b se apuntan y no se arreglan ahora: 8.3b (pegar los extremos del gris al promover) y 11.3a (completación con candidata casi colineal). Quedan 45 pendientes.


## Lote 6 — Documento y `.origami` v2 (2026-12-07)

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion`, HEAD de partida b125c67. Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p <crate> --profile ci -j 2 --lib <filtro>`. Mutantes con un script (copia de respaldo, mutación, test, restauración) comprobado con `md5sum` antes y después; todos los archivos quedaron restaurados.

### Compatibilidad de archivos (lo delicado)
- DORADO v1: ANTES de tocar nada se escribió, con el código de HEAD b125c67, `formats/tests/fixtures/proyecto_v1_dorado.origami` (md5 `841d02f3fa76cac40349e218bc70ff40`; documento con cuadrado, M/V/corte, referencia, grupo, capa bloqueada, 2 guías y vista). Después del cambio, `project_version_1_sin_unfolded` escribe el mismo documento con `save_project` y exige IGUALDAD BYTE A BYTE con ese archivo, y abre el archivo con el código nuevo (documento, nombre, vista y versión 1 iguales). El archivo lleva `-text` en `.gitattributes` (como `update_check/testdata`) para que `autocrlf` no lo traduzca en Windows.
- No hay otros `.origami` ni dorados en el repositorio (`git ls-files`: solo JSON de `engine/tests/fixtures`, que no son proyectos). Los proyectos reales del usuario NO se tocaron. Lo que sí cubre el camino real son los tests de `project-store` (219+39+43+… = 304 verdes) y `client` (`project_session` 163, `file_io` 65, `editor` 76), que guardan y reabren proyectos por `save_project`/`load_project`.
- Un documento con roles y «sin asignar» pero SIN «sin plegar» sigue siendo versión 1 (el CP es el de siempre; un lector antiguo ignora el campo `info` desconocido, que ningún `Element` rechaza porque no hay `deny_unknown_fields`).
- Lector antiguo ante v2: el patrón existente es `ProjectError::UnsupportedVersion {found, supported}` (la carga rechaza `version > tope` con error explicable; el almacén lo lista como `Damaged` con el motivo y `open` da el error tipado). HEAD tenía `PROJECT_VERSION = 1` y `if file.version > PROJECT_VERSION`: una v2 ya fallaba en esas builds, sin plegar nada. Se fijó con `load_project_up_to(json, 1)`, que es exactamente la comprobación del lector de antes.

### 6.1 `stroke_info_default_no_serializa` y `json_antiguo_abre_igual` (`editor-core/src/document.rs`)
- RED 1 (de compilación, razón correcta): `E0422 cannot find struct ... StrokeInfo` y `E0609 no field info on type Element`. GREEN: `FoldState {Assigned (default), Unassigned, Unfolded}`, `StrokeInfo {role, fold, computed}` (`Default`, `Copy`, `is_default`), `Element.info` con `#[serde(default, skip_serializing_if = "StrokeInfo::is_default")]`, y `EditorDocument::set_stroke_info(id, info)` (solo creases; `LayerLocked`/`NotFound`). `serde_json` entra como dev-dependency de editor-core (no lo tenía; ya está en el lockfile).
- `json_antiguo_abre_igual` pasó a la primera con el código (es no regresión: el valor por defecto no se escribe, y un elemento escrito a mano con la forma de ANTES abre con `StrokeInfo::default()`); su RED fue el de compilación compartido.
- Mutantes (4, cazados): M1 sin `skip_serializing_if`; M2 `is_default` ignorando `computed`; M3 `Default` de `FoldState` = `Unassigned`; M4 sin `default` en el campo `info` (lo caza `json_antiguo_abre_igual`).

### 6.2 `split_crease_y_copiar_conservan_info`
- RED real: `assertion left == right failed: copiar conserva el info; left: StrokeInfo{MvReal, Assigned, false}; right: StrokeInfo{Hinge, Unfolded, true}`. `split_crease` ya heredaba `e.info` desde la 6.1 (lo escribí al añadir el campo); lo que fallaba era el portapapeles. GREEN: `Clipboard.items: Vec<(ElementKind, StrokeInfo)>` (campo privado, sin consumidores fuera) y `paste` reaplica el info. El test cubre además `duplicate_elements`, mover un extremo, reflejar y que una referencia pegada no coja info.
- Mutantes (4, cazados): S1 `split_crease` con info por defecto; S2 `copy_elements` sin info; S3 `paste` sin reaplicar; S4 la referencia copiada coge un info ajeno.

### 6.3 `to_crease_pattern_unassigned_identico` y `unfolded_sale_como_flat`
- `to_crease_pattern_unassigned_identico` pasó a la primera (no regresión: `Unassigned` ya usaba el marcador; compara el CP SERIALIZADO entero, con roles y `computed` distintos). `unfolded_sale_como_flat`: RED `left: 0 right: 3` («el trazo sin plegar sale como Flat»). GREEN: un trazo con `info.fold == Unfolded` entra a `planarize` con `SegmentAssignment::Unfolded`; el `kind` del documento NO cambia (sigue guardando el último M/V).
- Un error de MI test (conté 2 tramos de la vertical, son 3 porque cruza la horizontal y la diagonal) lo corregí antes del verde definitivo.
- Mutantes (3, cazados): U1 condición `!= Assigned` (lo caza el test de `Unassigned`); U2 `Unfolded`→`Cut` (`planarize` falla); U3 condición `false`.
- Los brazos provisionales del lote 3 (`SegmentAssignment::Unfolded` en `document.rs`, `editor_panels`, `editor_ui`, `ui`, `style.rs`) se QUEDAN: son los brazos de `match` exhaustivos y el diseño mantiene la variante como entrada de `planarize`. Nada visible cambió.

### 6.4 `hash_cambia_con_fold_no_con_rol`
- RED: `left != right failed: «sin plegar» cambia el CP: cambia la huella` (misma huella). GREEN: `e.info.fold.hash(&mut h)` tras la etiqueta M/V. Rol y `computed` no entran; volver al estado de antes devuelve la huella de antes; los tres estados se distinguen.
- Mutantes (4, cazados): H1 sin fold; H2 el rol entra; H3 `computed` entra; H4 solo `Unfolded` entra (no distingue `Unassigned`).

### 6.5 `project_version_1_sin_unfolded` y `project_version_2_con_unfolded` (`formats/src/project.rs`)
- `project_version_1_sin_unfolded` pasó a la primera (no regresión, ya que el dorado se generó con HEAD). `project_version_2_con_unfolded`: RED `panicked ... con «sin plegar» es v2` (escribía 1). GREEN: `PROJECT_VERSION` pasa a 2 y significa el TOPE que lee y escribe esta build; `PROJECT_VERSION_BASE = 1`; `version_for(doc)` = 2 solo si algún trazo es `Unfolded`; `save_project` escribe `version_for`.
- Consumidores tocados: el test existente `project_roundtrip_is_identity` afirmaba `loaded.version == PROJECT_VERSION`; ahora `== version_for(&d)` y `== PROJECT_VERSION_BASE`. `project-store/src/store.rs` anotaba `PROJECT_VERSION` en `meta.json` al crear y guardar: con la constante en 2 habría anotado 2 sobre archivos v1, así que usa `version_for(&doc)`; `damaged_meta` usa `PROJECT_VERSION_BASE` (el valor de siempre). Test añadido `the_meta_format_version_follows_the_written_file` (2 mutantes cazados: P1 anotar siempre 1, P2 `create` con otra versión). Este test lo escribí DESPUÉS del cambio del almacén (que es un arreglo de consumidor exigido por cambiar la constante): no tuvo RED propio, pero sus dos mutantes lo prueban.
- `client`, `figure-protocol` y el resto compilan sin tocar (ningún otro uso de `PROJECT_VERSION`).
- Mutantes (4 en formats, cazados): `version_for` siempre 2 / siempre 1 / `fold != Assigned` / `!info.is_default()`.

### 6.6 `ida_y_vuelta_unfolded_conserva_estado_y_rol` y `version_futura_avisa_no_pliega_en_silencio`
- RED de compilación: `E0425 cannot find function load_project_up_to`. GREEN: `load_project` delega en `load_project_up_to(json, PROJECT_VERSION)`. `ida_y_vuelta...` (cuatro trazos con info distinto, versión 2, mismos bytes al volver a guardar, y el CP del reabierto trae la bisagra como `Flat`) pasó a la primera con el código de 6.1-6.5. Un error de mi test (el dorado tiene un pliegue colgante a propósito y no planariza) lo resolví con un documento limpio para la parte del CP.
- `version_futura...`: el lector de tope 1 ante una v2 da `UnsupportedVersion{found:2, supported:1}` con aviso explicable, la v3 se rechaza con tope 2 y la v1 sigue abriendo.
- Mutantes (5, cazados): R1 `>=`, R2 sin comprobación, R3 `load_project` con tope 1, R4 `role` con `serde(skip)`, R5 `fold` con `serde(skip)`.

### 6.7 `invertir_todo_una_mutacion` (+ `invertir_todo_con_capa_bloqueada_no_toca_nada`)
- RED de compilación: `E0599 no method named invert_all`. GREEN: `EditorDocument::invert_all() -> Result<usize, DocumentError>`: cambia M↔V de todo trazo con rol `Contour{..}` y asignación M/V, en UNA llamada (el historial por instantáneas la deshace con un solo Ctrl+Z); todo o nada: si un contorno está en una capa no editable, `Err(LayerLocked)` y nada cambia (una polaridad a medias rompería la paridad global). Doble inversión = documento de antes; crestas, bisagras y `MvReal` no se tocan.
- Mutantes (5, cazados): I1 todos los roles, I2 sin guarda de bloqueo, I3 el valle no se invierte, I4 cuenta mal, I5 solo invierte dos.

### Decisiones tomadas (no estaban escritas)
- `PROJECT_VERSION` = 2 es el TOPE de lectura/escritura y NO «la versión que se escribe»; esa la decide `version_for`. Alternativa descartada: dejar `PROJECT_VERSION = 1` y una constante nueva para el tope (rompía la lectura semántica del nombre para todos los consumidores).
- `Reference` (el elemento) no lleva `StrokeInfo` útil: `set_stroke_info` solo acepta creases (`NotFound` en referencias). La 8.1 decide cómo entra el rol `Reference` del import.
- `invert_all` es todo o nada ante capas bloqueadas (no parcial) y solo toca M/V (los cortes quedan).
- `validation_hash` hashea el `FoldState` de TODA crease (también `Assigned`): cambia el valor numérico de la huella respecto a antes, pero es una caché en memoria y no se persiste.
- Fin de línea: `rustfmt` convirtió a LF `formats/src/project.rs` y `project-store/src/store/tests.rs` (estaban en CRLF); los devolví a CRLF. Git los normaliza de todos modos (índice LF).

### Riesgos
- Un lector ANTERIOR que abra un archivo v1 con roles escritos (sin «sin plegar») ignora `info` y al guardar lo pierde. Es el coste de no subir la versión por el rol, y lo pide el diseño (CP idéntico).
- `Cargo.lock` cambia en una línea (la dev-dependency `serde_json` de editor-core).
- La UI (ver roles, «Invertir todo», editar «sin plegar») es del lote 10: hoy nada del cliente llama a `set_stroke_info` ni a `invert_all`.

### 6.8 Cierre del lote 6 — verificación (todo `--profile ci`, `-j 2`, `CARGO_PROFILE_TEST_DEBUG=0`)
- `cargo test -p editor-core`: 190 passed, 0 failed (lib 166; antes 182: +8). `-p formats`: 334 passed, 0 failed, 28 ignored (+4). `-p engine`: 676 passed, 0 failed (sin cambios). `-p figure-protocol`: 83 passed, 0 failed, 31 ignored. `-p project-store`: 304 passed, 0 failed (+1). `-p client --lib file_io`: 65/0; `project_session`: 163/0 (1 ignored); `editor`: 76/0.
- `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --profile ci -- -D warnings` limpios; `cargo check -p client --target wasm32-unknown-unknown --profile ci` verde.
- Mutantes del lote: 4 + 4 + 3 + 4 + 6 + 5 + 5 = 31 probados, 31 cazados; ningún equivalente ni superviviente.
- Gotchas: (1) un patrón de mutación mal escapado (`\&\&` literal, o `\n` sin traducir) no mutó o no compiló: un mutante que «pasa» sin diff es un script roto; mirar siempre «restaurado OK» y que el test FALLE por la aserción esperada; (2) `rustfmt` cambia el fin de línea del archivo entero si lo normaliza; (3) `ProjectError` deriva `PartialEq`: se puede comparar el `Err` entero.

### Siguiente
Lote 7 (exportar «sin plegar» a FOLD/`.cp`/SVG/PDF y reimportar como `Reference`). El lote 8 aplica roles al importar (`document_from_crease_pattern_with` → `set_stroke_info`) y `Flat`→`Unfolded` al aplicar la asignación.

## Lote 7 — Exportar «sin plegar» (`formats`) (2026-12-07)

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion`, HEAD de partida 0b120aa. Comando: `cargo test -p formats --profile ci -j 2 --test export_unfolded_test` (los 5 tests nuevos viven en `formats/tests/export_unfolded_test.rs`). Mutantes con `mut.py` (copia por md5, mutación de UNO en uno, test, restauración comprobada).

### Por qué camino llega «sin plegar» al exportador (lo que había que aclarar)
- FOLD y `.cp`: `EditorDocument::to_crease_pattern()` (lote 6.3) ⇒ `CreasePattern` con `Flat` ⇒ `to_fold`/`to_cp`. El exportador NO ve `StrokeInfo`: recibe `Flat` a secas. NO hace falta distinguirlo: `to_crease_pattern` no incluye las `Reference`, así que en un CP que sale de un documento TODO `Flat` es un tramo «sin plegar»; y el diseño pide justo eso (FOLD `F`, `.cp` auxiliar, y al volver `Reference` sin identidad). La identidad solo la conserva `.origami`.
- SVG, PDF y PNG NO pasan por el CP: reciben el `EditorDocument` y deciden el trazo por elemento con `stroke_for(assignment)`. Ahí el marcador M/V del documento SIGUE siendo montaña/valle (el `kind` no cambia, 6.3), y `info.fold` no se miraba: un trazo «sin plegar» salía ROJO/AZUL como un pliegue real. Ese era el hueco real del lote. Solución: `style::stroke_for_element(&Element)`, que da `Auxiliary` si `info.fold == Unfolded`, y lo usan los tres exportadores.

### 7.1 `fold_exporta_unfolded_como_f`
- Pasó a la primera: el comportamiento ya existía (6.3 da `Flat`; `to_fold` escribe `F`). Demuestra que el CP de un documento con una horizontal «sin plegar» (3 tramos) sale con 3 `F`, 3 `M`, 3 `V`; y sin «sin plegar» no sale ni una `F`.
- Mutantes (2, cazados): M1 `Flat => "U"` en `fold.rs`; M2 `to_crease_pattern` ignora el estado (`false && ...`, lo caza también en 7.2 y 7.4).

### 7.2 `cp_exporta_unfolded_como_auxiliar` (+ `cp_exporta_el_corte_como_codigo_1`)
- HALLAZGO: NO existía exportador `.cp` (solo `cp::parse`). RED de compilación: `E0425 cannot find function to_cp in module formats::cp`. GREEN: `cp::to_cp(&CreasePattern) -> String` (una línea `tipo x0 y0 x1 y1` por pliegue, coordenadas con la forma más corta que vuelve al mismo `f64`, sin cabecera) y `type_code`: M 2, V 3, borde 1, `Flat` 4 (el código de la spec; ORIPA llama a 4 UNASSIGNED y a 0 AUX, y el import ya lee ambos como `Flat`). Reimportado con `parse`: misma geometría bit a bit y mismas cuentas.
- `Cut` no tiene código propio en `.cp`: sale como 1 (el CUT de ORIPA: «bordes del papel o cortes») y vuelve como `Border`. Lo fija el segundo test porque el primero no lo cubría (M5 sobrevivió hasta añadirlo).
- NO se enchufa a la UI (no hay «Exportar .cp» en el cliente, ni lo pide la tarea): es API pura de `formats`.
- Mutantes (5, cazados): M3 `Flat => 0`; M4 montaña = 3; M5 corte = 4; M5b borde = 0; (y M2 de arriba).

### 7.3 `svg_y_pdf_exportan_unfolded_en_gris`
- RED real: el SVG del documento traía el trazo `stroke="#3373e6"` (valle azul) donde la referencia gris da `#738c9e` con guion. GREEN: `stroke_for_element` en `style.rs`; `svg.rs`, `pdf.rs` y `raster.rs` lo llaman en vez del `match` local (se quitó el `use ElementKind` que sobraba). El test compara, en perfil Color y Print, el SVG y el PDF de un documento con el trazo «sin plegar» contra el de otro con una REFERENCIA en el mismo sitio (idénticos bit a bit), y el PNG igual.
- PNG no estaba en la spec (solo SVG y PDF) pero salía rojo/azul igual; se arregló por la misma función. El contador de montañas/valles de la leyenda del PDF ya no cuenta el trazo «sin plegar» (es lo correcto: no es pliegue).
- Mutantes (6, cazados): M6 sin brazo `Unfolded`; M7 la referencia sale montaña; M8/M9/M10 SVG, PDF y PNG vuelven cada uno al `match` viejo (los tres se cazan por separado).

### 7.4 `reimportar_unfolded_vuelve_referencia`
- FOLD y `.cp`: pasaron a la primera (el lote 5 ya lee `F`/4 como `Flat` + `Reference`).
- SVG: RED real `SVG: los tramos sin plegar vuelven`. Dos defectos del import YA existentes que rompían el círculo (también para una referencia de HOY, que volvía como VALLE): (1) el gris `#738c9e` que emite `svg.rs` no estaba en la leyenda (`LEGEND`) y se descartaba con aviso; (2) el guion GANABA sobre el color y el auxiliar se exporta a rayas, así que se leía como valle. GREEN en `svg_import.rs`: el gris entra como `Flat` y el guion solo manda cuando el color NO es de lo que no pliega (gris/amarillo ⇒ `Flat` aunque vaya a rayas; negro o rojo a rayas siguen siendo valle: el test `el_guion_distingue_valle_cuando_el_color_no` sigue verde).
- PDF: pasó (el gris entra como `Flat` + `Reference` por el lote 5). El PDF trae además la leyenda de la página, cuyas muestras (un valle y un auxiliar) también se leen, y su heurística de anotaciones poda las montañas del dibujo; ambos hechos son anteriores a este lote y el test los fija con las cuentas exactas (2 M/V, 2 planos).
- Cada formato: los tramos planos son `Reference` y NINGÚN rol fuera de `MvReal`/`Border`/`Reference` (sin identidad «sin plegar»).
- Mutantes (2, cazados): M11 sin el gris en `LEGEND`; M12 el guion gana siempre.

### No regresión del export (documento SIN «sin plegar»)
- Antes de tocar código se volcaron, con HEAD 0b120aa, FOLD, SVG color, SVG impresión, PDF y PNG de un documento con M, V, corte, referencia y un rol Hinge `Assigned` (dos ejecuciones dan los mismos md5: determinista). Después del cambio los cinco archivos son IDÉNTICOS byte a byte (md5 coincidentes). El volcado fue un test temporal (`zz_tmp_noreg.rs`, ya borrado).

### Decisiones tomadas
- Un `Flat` en un CP que sale del documento es siempre «sin plegar» (las referencias no entran al CP): no hace falta un marcador extra hacia FOLD/`.cp`.
- `.cp`: Flat → 4 (spec), no 0; `Cut` → 1.
- `stroke_for_element` en `style.rs` (única fuente de verdad del trazo de un elemento) en vez de repetir la condición en cada exportador; el `stroke_for(assignment)` provisional del lote 3 se queda para el CP/otros usos.
- El gris auxiliar entra a la leyenda del importador SVG: un SVG ajeno con un gris cercano a `#738c9e` (distancia RGB < 0,35) pasa de «color desconocido» a `Flat` (auxiliar): coherente con la leyenda de ORIPA y con el PDF.
- Fin de línea: `svg.rs`, `pdf.rs`, `raster.rs`, `cp.rs` y `svg_import.rs` son CRLF y se dejaron CRLF; `style.rs` es LF.

### Riesgos
- Perfil Print del SVG: todo sale negro y los auxiliares tienen su estilo propio; un SVG de impresión reimportado no distingue «sin plegar» (nunca lo hizo con las referencias): no es nuevo.
- Un SVG ajeno con trazos grises (hasta ahora ignorados con aviso) entra ahora como referencias: más geometría que antes, con rol `Reference` (no pliega).
- `.cp` sigue sin entrada en el menú del cliente; el lote 10 decide si la quiere.

### 7.5 Cierre del lote 7 — verificación (todo `--profile ci`, `-j 2`)
- `cargo test -p formats`: 294 lib + integración (export_unfolded_test 5/5; el resto sin cambios), 0 failed. `-p editor-core`: 166 lib + integración, 0 failed. `-p engine`: 676 passed, 0 failed. `-p figure-protocol`: 83 passed, 0 failed, 31 ignored. `-p client --lib file_io`: 65/0; `--lib projects_ui`: 217/0.
- `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --profile ci -- -D warnings` limpios; `cargo check -p client --target wasm32-unknown-unknown --profile ci` verde.
- Mutantes del lote: 2 + 5 + 6 + 2 = 15 probados, 15 cazados (uno, M5, sobrevivió hasta añadir `cp_exporta_el_corte_como_codigo_1`); ningún equivalente.
- Consumidores tocados fuera de `formats`: ninguno (la API pública solo CRECE: `cp::to_cp`, `style::stroke_for_element`).

### Siguiente
Lote 8 (`editor-core`): aplicar roles al importar, `Flat`→`Unfolded`, rejilla con ruido, propuestas.

## 7.6 — El PDF propio reimportado perdía la montaña y leía la leyenda (decisión del usuario 2026-12-07)

Defecto ANTERIOR al cambio, destapado por la 7.4 (que lo fijaba con `("PDF", pdf, 2, 2)` y el comentario «es lo de siempre»). Se arregla antes del lote 8.

### Causa MEDIDA (test temporal `zz_diag_tmp.rs`, ya borrado, sobre el documento de la 7.4 en el perfil por defecto, Impresión)
- El content stream de `to_pdf` dibuja, tras el patrón, el pie con CUATRO muestras de 9 mm (montaña, valle, borde/corte, referencia) a `y = 59,5 pt`, por DEBAJO del papel (`y` de 191,3 a 701,6 pt), y el texto (que el import ya ignora).
- `parse_pdf` devolvía: valle diagonal, valle de la leyenda, plano (la horizontal «sin plegar») y plano de la leyenda; notas `PrunedAnnotation { count: 2 }`, `BorderIgnored { count: 5 }`, `DashConvention`, `AuxiliaryAsReference { count: 2 }`.
- Cadena: (1) la poda de anotaciones se come SOLO las dos muestras negras de la leyenda (montaña y borde de Impresión: extremos libres); (2) la muestra de VALLE sobrevive (no es borde) y estira la caja de pliegues por debajo del papel; (3) la regla «EL PAPEL TIENE QUE CONTENER AL PATRÓN» ve que el contorno ya no la envuelve y DESCARTA TODO EL NEGRO: los 4 lados del papel y la montaña del dibujo (en Impresión la montaña es negro continuo = clase borde, que la reclasificación `SolidBlackAsMountain` habría convertido en montaña si hubiera sobrevivido); (4) las muestras de valle y referencia entran como pliegues. En el perfil Color: (2, 2, 2) — la montaña roja de la leyenda también entraba.

### Hipótesis refutadas (con su medida)
- «La poda de anotaciones toma la montaña por anotación»: NO. La montaña del dibujo muere en el INTERIOR de los lados de arriba y abajo (`en_cruce`) y sobrevive a la poda; `PrunedAnnotation` = 2 = las dos muestras negras de la leyenda. La que la tira es `BorderIgnored` (5 = 4 lados + la montaña).
- «La leyenda no se reconoce como anotación por su color/longitud»: solo en parte. La poda de anotaciones mira solo la clase BORDE (negro continuo); las muestras de color (valle, referencia y, en Color, montaña) no son borde y no hay regla que las pode. Ni debe haberla por posición: «fuera del contorno» es justo lo que la regla del logotipo de Lang trata ya, y cambiarla tocaría el import de PDF ajenos.

### Arreglo elegido: (a) con marca puesta por el export, sin cambiar lo visible
- `pdf.rs`: la leyenda va dentro de contenido marcado con etiqueta PROPIA, `/OrigamiPatternsLegend BMC … EMC` (`pub(crate) const LEGEND_TAG`). Un visor no la pinta: el PDF se VE igual. Los bytes cambian (+`/OrigamiPatternsLegend BMC\n` y `EMC\n`, 32 bytes, solo con leyenda): el md5 de cualquier PDF exportado con leyenda cambia. No hay ningún test con huella de bytes de PDF en el repo.
- `pdf_import.rs`: pila de contenido marcado (`BMC`/`BDC` empujan, `EMC` saca); una secuencia es «leyenda» si es `BMC` con nuestra etiqueta o está anidada en una. Dentro de la leyenda, `S`/`s` descarta el trazo pendiente (ni pliegue ni auxiliar). El estado gráfico (color, `cm`, `q`/`Q`, guion) se sigue interpretando igual, para que lo que venga después no herede un estado roto.
- Por qué no las otras: (b) «dibujar la leyenda de forma que el import la reconozca» sin marca exigía cambiar lo visible (p. ej. meterla en el papel o quitarle las muestras); (c) tocar la regla de poda o la del contorno cambiaba el import de PDF ajenos (el logotipo de Lang) y tocaba el criterio del dragón. Con la etiqueta propia, un PDF que no la lleva se lee BIT A BIT igual: el `dragon.pdf` no tiene ni un `BMC`/`BDC`/`EMC` (contado en sus 2 streams descomprimidos).

### TDD (STRICT)
- RED (antes del código): `export_unfolded_test::pdf_propio_reimporta_sin_perder_pliegues_ni_leer_la_leyenda` — Color daba (M, V, planos) = (2, 2, 2) frente a (1, 1, 1) del SVG; y `reimportar_unfolded_vuelve_referencia` corregido al caso `("PDF", pdf, 2, 1)` (el mismo que el SVG) fallaba con 2 planos; quitado el «es lo de siempre».
- El test nuevo exige, en los perfiles Color e Impresión: mismas cuentas M/V/planos que el SVG a color; mismos pliegues (geometría relativa a la esquina del dibujo, redondeada a 1e-3) que el PDF SIN leyenda; el contorno sobrevive; ningún trazo por debajo del papel.
- Hallazgo al escribirlo: el SVG de IMPRESIÓN reimportado da (0, 1, 1): `svg_import` lee el negro continuo como contorno y no tiene la reclasificación del PDF. Es otro defecto aparte, NO se toca aquí; la referencia del test es el SVG a color.
- GREEN: `pdf.rs` + `pdf_import.rs` (arriba). Unidad añadida para que la pila sea observable: `pdf_import::tests::solo_la_leyenda_propia_se_descarta` (leyenda en medio: lo de después del `EMC` se lee; lo anidado dentro es leyenda; `/Artifact BMC`, `/OC /MC0 BDC` y `/Span << … >> BDC` se leen como si no estuvieran).
- Mutantes (5, de uno en uno, restaurados con md5 `pdf.rs` 76d8cbe5…, `pdf_import.rs` c634a4ce…): M1 sin herencia (`push(propia)`) cazado; M2 `EMC` no saca cazado; M3 cualquier etiqueta `BMC` vale cazado; M4 la rama de la leyenda no descarta cazado (2 tests de integración); M5 el export no emite el `BMC` cazado (2 tests de integración). Ningún equivalente.

### No regresión
- `cargo test -p formats --profile ci`: 295 lib (294 + 1) + integración (export_unfolded 6/6, pattern_import 2/2, flat_* y project_exact sin cambios), 0 failed.
- Mediciones `#[ignore]` con `ORIGAMI_FIXTURES=…\fixtures-lote5`: `import_dragon_roles_test` → 192 vértices / 419 pliegues + 2 grises, roles 75/68/168/108/2, diferencia máxima de coordenada 0e0 (IDÉNTICO al volcado previo); `dragon_interpretar_test` → 326 v / 723 p / 398 caras, NotFlat 115 vértices, sin cambios. `dragon_pdf_test` es una herramienta de volcado (pide `DRAGON_DUMP`, escribe fuera del repo): no es medición y no se ejecutó.
- El tope del 20 %, la poda, el curado, la soldadura y el recorte del rabillo: sin tocar.

### 7.6 Cierre — verificación (todo `--profile ci`, `-j 2`)
- `cargo test -p formats`: 0 failed (arriba). `-p editor-core`: 190 passed (166 lib + 24 integración), 0 failed. `-p figure-protocol`: 83 passed, 0 failed. `-p client --lib file_io`: 65/0. `cargo check -p client --target wasm32-unknown-unknown --profile ci` verde.
- `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --profile ci -- -D warnings` limpios.

### Riesgos
- Los PDF exportados ANTES de este arreglo no llevan la marca: siguen reimportándose mal (la leyenda dentro, la montaña de Impresión fuera). Reconocerlos sin marca exigiría una heurística por posición o por la forma del pie, que tocaría PDF ajenos: no se hace.
- Defecto aparte, sin tocar: el SVG de Impresión reimportado pierde la montaña (negro continuo = contorno en `svg_import`).

## Lote 8 — Aplicar, propuestas y reintento (`editor-core`) (2026-12-07)

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion`, HEAD de partida 96d87b9. Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p editor-core --profile ci -j 2 <filtro>` (`--lib` o `--test proposals_test`/`assign_apply_test`). Mutantes con `mut.py` (scratchpad `lote8/`): copia en memoria, UNA mutación, test, restauración comprobada por md5; todos los archivos quedaron restaurados.

### Qué se entrega (API nueva de `editor-core`)
- `import`: `ImportOptions.roles: Option<&[CreaseRole]>` (en paralelo a `cp.creases`), `stroke_info_for(rol)`, `ImportError::RolesLengthMismatch`. `ImportOptions` gana el parámetro de vida `'a` (sigue `Copy`).
- `assign_apply`: `Flat` ⇒ `FoldState::Unfolded`; `computed` en lo que cambia; `crease_elements` da dueño también a los tramos `Flat` (los «sin plegar» de un trazo).
- `grid_inference`: `infer_noisy_lattice(extent, vertices, segments) -> Option<NoisyLattice>`, `NoisyLattice::lattice(extent) -> engine::proposals::Lattice`; constantes `MAX_NOISY_DIVISIONS` (64), `MAX_SUBDIVISION` (3), `NOISY_BULK` (0,9), `MIN_NOISY_FIT` (0,5).
- `proposals` (módulo nuevo): `REFERENCE_GLUE_TOLERANCE`, `glued_reference`, `promote_reference` (+ `PromoteError`), `binding_hash`, `ProposalInput` + `proposal_input`, `ProposalSet` (`new`, `proposals`, `completion`, `hash`, `refresh`, `accept`) + `Accepted`/`AcceptError`, `propose`.
- `assign_plan` (módulo nuevo): `Recalc::{Normal, IgnoreFileAssignment}`, `AssignPlan {cp, roles, promote_references, pending_references, automatic_retry, offer_ignore_file}` + `params()`, `assign_plan(doc, modo)`.
- `document`: `EditorDocument::set_reference_info` (pública) y `set_imported_info`/`replace_element` (`pub(crate)`).

### Evidencia TDD (RED / GREEN / mutación)
- 8.1 `import_aplica_roles_y_estado` (`import.rs`): RED de compilación (E0560 `roles`, E0599 `RolesLengthMismatch`). Primer verde falló por MI fixture (`CutTooShort`: el corte entre dos verticales); con el corte desde el borde, verde. Mutantes (5, cazados): M1 bisagra fuera del `match` (lo caza el compilador, `match` exhaustivo: no cuenta), M1b bisagra `Assigned`, M2 rol cruzado (`roles[i-1]`), M3 sin comprobar el largo, M4 `Free` sin asignar.
- 8.2 `apply_assignment_unfolded_un_ctrl_z` (`tests/assign_apply_test.rs`): RED real `(1, 0, 0)` frente a `(4, 1, 0)` (el `Flat` no tocaba nada). Mutantes (6, cazados): A1 sin `computed`, A2 un `Unassigned` con el mismo M/V no cambia, A3 los `Flat` sin dueño, A4 el marcador pisado, A5 los trozos partidos sin `info`, A6 tocar también lo que no cambia (marca al `MvReal`).
- 8.3 `rejilla_con_ruido` (`grid_inference.rs`): RED de compilación (E0425). Mutantes (8, cazados): G1 sin subdivisión, G2 sin mayoría (`NOISY_BULK` 1: sale 16), G5 diagonal exacta, G7 sin mínimo; G3 (norma máxima en vez de euclídea) y G4 (diagonales con celda no cuadrada) SOBREVIVIERON al primer test y se cazaron añadiendo los casos 6b (0,08 + 0,08 celdas = 0,113, fuera) y 5b (papel 2 × 1).
- 8.3b `promover_gris_pega_sus_extremos` (`tests/proposals_test.rs`): RED de compilación (E0432 `proposals`, E0599 `set_reference_info`). Mutantes (6, cazados): B1 sin preferir vértice, B2 tolerancia 0, B3 la entrada sin referencias, B5 promover sin pegar, B6 sin proyección sobre el trazo, B7 tolerancia absoluta.
- Commits: `77436ed` (8.1), `a602418` (8.2), `3d7519f` (8.3), `682ee68` (8.3b), `07adc83` (8.4), `68c2967` (8.5), `c95226f` (8.6 + 8.7) y el de cierre (8.8, con la medición ampliada del dragón y la documentación).
- 8.4 `aceptar_propuesta_y_ctrl_z_identico`: RED de compilación (E0432 `propose`, `AcceptError`); VERDE a la primera tras implementar. Mutantes: P1 completación sin marca, P2 sin `RequiresSnap`, P3 el ajuste no se recuerda, P5 la aceptada no sale, cazados; P4 (partir siempre), P6 (sin ordenar la cadena) y P7 (no mover lo que no tiene cadena) SOBREVIVIERON y se cazaron reforzando el test: la recta ajustada conserva ID y SENTIDO (dibujada al revés) y una línea de construcción que sale del vértice movido lo sigue. El camino «el ajuste dobla un trazo» (casi inalcanzable desde el motor: exige una recta de pendiente empinada) tiene su test unitario `un_ajuste_que_dobla_un_trazo_lo_parte_por_donde_dobla` (S1 sin fundir alineados, cazado; S2 trozos con otra asignación, sobrevivió hasta comparar la asignación, cazado).
- 8.5 `propuestas_atadas_al_hash`: VERDE A LA PRIMERA (lo implementó la 8.4). Mutantes (4, cazados): H1 la huella sin referencias grises, H2 sin re-atar, H3 sin vaciar al descartar, H4 nunca obsoleto.
- 8.6 `calcular_sin_aceptar_no_cambia_nada`: RED de compilación (E0432 `assign_plan`). Mutantes: C1 sin pendientes, C2 toda referencia pendiente (no solo las grises), cazados; C3 (`promote_references` siempre falso) sobrevivió y lo caza la 8.7. La regla de oro la garantiza el TIPO (`assign_plan`, `proposal_input` y `propose` toman `&EditorDocument`): no hay mutante que mute el documento sin cambiar la firma; el test fija bytes del JSON, `PartialEq` y que `push_if_changed` no apila.
- 8.7 `recalcular_ignorando_mvreal` y `sin_mvreal_reintento_de_estado_plano`: RED de compilación (E0609 `automatic_retry`, E0599 `IgnoreFileAssignment`). Un fallo de MI fixture (corte colgante) corregido. Mutantes (4, cazados): R1 un `MvReal` sin plegar cuenta, R2 «ignorar» no libera, R3 reintento siempre, R4 (= C3) promovidas fuera.
- Total del lote: 48 mutantes probados, 47 cazados (los 6 supervivientes iniciales se cazaron reforzando tests) y 1 no válido (M1, lo para el compilador). Ningún equivalente declarado.

### 8.3 — MEDICIÓN con el dragón (`formats/tests/dragon_rejilla_test.rs`, `#[ignore]`, `ORIGAMI_FIXTURES=…\fixtures-lote5`)
Camino: `parse_pdf` → `document_from_crease_pattern_with` CON roles (8.1) → `to_crease_pattern` → `infer_noisy_lattice` → `ProposalJob`; y después el camino completo del editor (`proposal_input` con el gris pegado y `propose`).
- Documento: papel 373,351 × 373,346; 324 vértices y 717 pliegues sin el gris (326 / 723 con los 4 tramos grises pegados: las mismas cifras que el pegado a mano de la 5.8b).
- Rejilla inferida: familias 22 × 22, sin diagonales, subdivisión /2 (celda 8,485). Vértices a ≤ `SNAP_MAX_MOVE_CELLS` (0,1): con /1 316 de 324 (máx 0,707: los cruces de diagonales en centros de celda); con /2 320 de 324 (máx 0,129); con /3 312. Los 4 de fuera: (153,509, 168,929) y (219,842, 168,929) a 0,129, (152,370, 168,902) y (220,981, 168,902) a 0,104 (simétricos respecto a x ≈ 186,68).
- ¿Propone el ajuste? NO, ni con el umbral medido en celdas BASE (0,2 de /2, solo informativo: no se cambió nada). Causa medida: aun SIN umbral, llevar cada vértice a su punto de rejilla FUNDIRÍA vértices distintos en 4 puntos: {(152,370, 168,902), (152,735, 169,703), (153,509, 168,929)}, su simétrico en x ≈ 220, {(186,676, 50,913), (186,683, 51,398)} y {(186,676, 67,884), (186,684, 68,410)}. Son detalles del dibujo a 0,5-1,1 pt (0,06-0,13 celdas de /2), no ruido; el ajuste los rechaza por «mismos vértices y pliegues» antes de mirar el umbral.
- Kawasaki: sin cambio, porque no hay ajuste (`InterpretJob` sin propuestas: 98 con residuo ≤ 0,1°, 13 por encima y 4 impares, lo mismo que la 5.8b).
- Camino completo del editor (`proposal_input` con el gris pegado + `propose`, añadido al mismo test en el cierre): 326 vértices, 723 pliegues (4 tramos grises pegados), rejilla 22 × 22 /2 con 4 fuera (máx 0,1291), propuestas `[]`: el gris pegado no cambia la rejilla ni destapa ajuste; la promoción tampoco se propone porque la fase de propuestas no llega a la completación (siguiente punto).
- Completación: sigue `Unavailable("Mountain sobre Valley" cerca de (50,91, 339,41))` (la 11.3a).
- Con la rejilla de la 8.3 el `Lattice` del motor basta (celda subdividida, por ejes): NO hizo falta cambiar el contrato del motor.

### Decisiones tomadas (no estaban escritas)
- `ImportOptions` lleva los roles como campo (`Option<&'a [CreaseRole]>`): `document_from_crease_pattern_with` los consume, como pide la 8.1. Consumidores con literal (7): `client/src/file_io.rs` (2), `figure-protocol/tests/dragon_pdf_test.rs`, `formats/src/pdf_import.rs`, `formats/src/raster_import.rs` (2) y `formats/tests/pattern_import_test.rs` (2): todos `roles: None`. El cliente NO pasa aún `PatternImport.roles` (hay que llevarlo por `document_from_pattern_localizando`): queda apuntado en la tarea 10.1 para que no se pierda.
- Un corte importado guarda su rol (`Border`) con `Assigned`; el gris, rol `Reference` y `Unassigned` sobre el elemento `Reference` (su `info` no lo lee `to_crease_pattern`).
- `apply_assignment`: un trazo `Unassigned` cuyo M/V coincide con el marcador SÍ cambia (pasa a asignado por el cálculo, `computed`); un trazo cuyo valor y estado no cambian no se toca (así un `MvReal` respetado no se marca). Lo «sin plegar» conserva el M/V como marcador.
- Rejilla con ruido: la tolerancia de «encaja» es `SNAP_MAX_MOVE_CELLS`, medida como el ajuste del motor (euclídea, en celdas de la rejilla SUBDIVIDIDA), para que inferir y ajustar digan lo mismo. Las divisiones base salen de la MAYORÍA (`NOISY_BULK` 0,9 de la mejor), y la subdivisión es común a los dos ejes. Diagonales solo con celda cuadrada (las de `Lattice` son las de la celda).
- La rejilla de las propuestas se infiere de la ENTRADA del motor (con el gris pegado), porque el ajuste del motor mira todos sus vértices.
- Pegar el gris: vértice más cercano a ≤ `REFERENCE_GLUE_TOLERANCE` (5e-4 del lado mayor, el valor de `TOLERANCIA_VERTICES` del import de PDF, que es privado en `formats`: `editor-core` no puede depender de `formats`); si no, el punto si ya está sobre el dibujo; si no, su proyección sobre el trazo más cercano. Solo las referencias con rol `Reference` (no las líneas de construcción del usuario). Si las referencias pegadas no planarizan con el dibujo (p. ej. una sobre un pliegue), las propuestas se calculan sin ellas.
- Promover convierte la referencia EN SU SITIO (mismo ID, capa, grupo, posición) en pliegue con marcador valle, `Reference`/`Unassigned`/`computed`.
- El conjunto de propuestas se ata a `binding_hash` = `validation_hash` + referencias grises (geometría y rol): `validation_hash` no ve las referencias y la promoción sale de ellas. Desviación declarada del texto del diseño («se ata a `validation_hash`»), por ese motivo.
- Aceptar = copia + sustitución entera al final (o todo o nada); además se exige que lo aceptado planarice. Lo que lleva `requires_snap` no se acepta sin haber aceptado antes el ajuste (`RequiresSnap`).
- Ajuste en el documento: cada trazo se mueve por su cadena de vértices de la entrada; si sigue alineado, solo cambian sus extremos (conserva ID y sentido); si no, se parte por donde dobla (la geometría que comprobó el motor). Lo que no tiene cadena (cortes, construcción) mueve los extremos que coinciden con un vértice movido. Mover no marca `computed` (no se añade geometría).
- Reintento: `AssignPlan.automatic_retry` = no hay `MvReal` que PLIEGUE (un corte o un «sin plegar» no cuentan). Como `MvReal` es el rol por defecto, en la práctica el reintento automático queda solo para los patrones libres (`Free`) y estructurales: es lo que dice D3. `Recalc::IgnoreFileAssignment` pasa las `MvReal` a `Free`.
- `promote_references` = hay alguna `Reference` en el patrón (las sin promover no entran a `to_crease_pattern`); las pendientes las da `pending_references` (IDs de elementos).

### Riesgos
- El dragón sigue sin ajuste: con la rejilla decidida (familias + subdivisión) hay 4 grupos de vértices que se fundirían. Ni subir el umbral lo arregla. Es materia de la PARADA C (11.1): sin un ajuste que FUNDA (fuera de alcance: «reparar fundiendo») o un criterio por zonas, los 98+13 Kawasaki quedan.
- `REFERENCE_GLUE_TOLERANCE` duplica el valor de una constante privada de `formats`: si cambia una, no cambia la otra (documentado en ambos sentidos solo en `editor-core`).
- `proposal_input` cae al cálculo sin referencias si alguna no planariza: no se ofrece promover NINGUNA en ese caso (no se busca cuál choca).
- El ajuste en el documento por coincidencia de posición (tolerancia 1e-9 del papel) para lo que no tiene cadena.
- `client` sigue sin usar nada de esto (lote 10): `roles: None` en el import del cliente.

### 8.8 Cierre del lote 8 — verificación (todo `--profile ci`, `-j 2`, `CARGO_PROFILE_TEST_DEBUG=0`)
- `cargo test -p editor-core`: 200 pasados, 0 fallos (190 al cerrar el lote 6 → +10: 8.1, 8.2, 8.3, 8.3b, 8.4 + unitario del ajuste que dobla, 8.5, 8.6, 8.7 ×2).
- `cargo test -p engine`: 676 pasados, 0 fallos, 11 ignorados (sin cambios en el motor).
- `cargo test -p formats`: 345 pasados, 0 fallos, 29 ignorados (+1 ignorado: la medición del dragón de la 8.3).
- `cargo test -p figure-protocol`: 83 pasados, 0 fallos, 31 ignorados.
- `cargo test -p project-store`: 304 pasados, 0 fallos, 2 ignorados.
- `client` (`--lib`): `file_io` 65, `editor` 76, `project_session` 163 (1 ignorado), 0 fallos.
- `cargo check -p client --target wasm32-unknown-unknown --profile ci`: limpio.
- `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --profile ci -- -D warnings`: limpios.
- Medición `#[ignore]` del dragón (`formats --test dragon_rejilla_test -- --ignored`): ver «8.3 — MEDICIÓN».
- tasks.md: 8.1-8.8 marcadas; quedan 24 pendientes, contadas con grep, en los lotes 9-11.

SIGUIENTE: lote 9 (protocolo 7). El cliente (lote 10) consume `assign_plan`, `apply_assignment`, `proposal_input`/`ProposalSet` y debe cablear `PatternImport.roles` en el import (anotado en la 10.1). La PARADA C (11.1) tiene ya la medición del dragón con la rejilla decidida: el ajuste no sale por fusión de vértices, no por el umbral.

## Lote 9 — Protocolo 7 (`figure-protocol`) (2026-12-07) — CERRADO (9.1-9.5)

Modo: Strict TDD. Mutantes con `mut.py` (copia en memoria, UNO a la vez, restauración comprobada por md5; todos los archivos quedaron restaurados). Todo `--profile ci`, `-j 2`.

### Qué se entrega
- `AssignRequest` gana `roles: Option<Vec<CreaseRole>>` y `promote_references: bool` (al final) y la igualdad bit a bit los compara. `AssignRun` enruta con `structural_mode(roles)`: estructural ⇒ `InterpretJob` (que IGNORA `free`); `roles: None` o roles sin ninguno estructural (todo `MvReal`/`Free`) ⇒ `MvAssignJob` con `free`, la ruta de siempre (2.11). Los roles se permutan a la numeración canónica igual que `free` (`roles[c(k)]`) y todo índice vuelve a la de entrada (`Canonical::v` pasa a `pub(crate)`).
- Veredictos: `AssignedMv.structural: Option<StructuralInfo{unfolded, unchecked, rounds}>` (`None` en la ruta de hoy); `AssignVerdict::LocallyUnsat{culprits}`; `TooExpensive` gana `stage: Option<AssignStage{Local,Global,Rounds}>` (`None` = ruta de hoy; `size` 0 en la ruta por roles); `NotFlat` por roles = un culpable por vértice con causa `OddDegree`/`Kawasaki`/`LocalFlatFold` (motivo `Assignment`); `Unsatisfiable` por caras (código compartido con la ruta de hoy) y, en `GlobalFailure::PinnedVertices`, por vértices; `GlobalFailure::{NotFlat,Failed}` ⇒ `Failed{message}`. `PhaseTag` gana `Tables, Encode, Sat, Global` (al final).
- `AssignRequest::retry_from_scratch() -> Option<AssignRequest>`: el reintento «desde cero» (todo libre). `None` si algún pliegue tiene rol `MvReal` (9.4), si hay roles estructurales (nada fijado por `free`) o si ya estaba todo libre.
- Motor: `InterpretJob::units_done()` (una unidad por `unit()`, igual con cualquier troceo) para el `units` del informe.
- `PROTOCOL` 6→7, documentado en `lib.rs` como el salto anterior (3-6). El worker (`serve_request`) ya rechazaba otro protocolo con `Crashed`; no hizo falta tocarlo.

### Evidencia TDD
- 9.1 `roles_siguen_permutacion_canonica`: RED de compilación (E0560 `roles`). GREEN. Mutantes: R1 roles sin permutar, R2 «sin plegar» sin traducir de vuelta; cazados. Después se reforzó con `structural.unfolded` barajado (el mutante «unfolded sin traducir» SOBREVIVÍA; cazado).
- 9.2 `protocol_es_7_y_veredictos_serializan`: RED de compilación (E0432/E0559/E0560/E0599) y luego RED real `left: 6 right: 7`. Mutantes (3, cazados): igualdad sin `roles`, sin `promote_references`, `PROTOCOL` = 6.
- 9.3 `roles_none_ruta_de_hoy`: VERDE A LA PRIMERA tras el enrutado (lo digo); su fuerza: mutante «todo `Some(roles)` es estructural» CAZADO. `estructural_va_a_interpret_job` (RED real: `kinds` vacío, `structural` ausente), `los_vertices_culpables_vuelven_en_la_numeracion_de_entrada`, `unsatisfiable_y_tope_agotado_por_roles` (RED: `Failed` genérico), `la_promocion_de_referencias_viaja_en_la_peticion` (verde a la primera, mutante «promoción ignorada» cazado) y dos unitarios en `assign.rs` (etapas Local/Rounds y fallos globales, inalcanzables desde la petición por no llevar los topes del SAT). Mutantes (11, cazados; 1 no compiló y se rehízo): router siempre/nunca estructural, vértice sin traducir, `unfolded` sin traducir, etapa Global→Local, unidades 0, promoción ignorada, `rounds` 0, fase Sat→Encode, mensaje sin hallazgos, Kawasaki↔grado impar. Motor `las_unidades_gastadas_no_dependen_del_troceo`: RED de compilación (E0599); mutantes (3, cazados): sin incremento, `+= 2`, solo en tablas (dos primeros intentos eran débiles: el test no fijaba «una por llamada»; ahora cuenta las llamadas a `step(1)`).
- 9.4 `sin_reintento_con_mvreal`: RED de compilación (E0599). Mutantes (5, cazados): sin comprobar `MvReal`, estructural reintenta, `MvReal` que no pliega cuenta, todo libre reintenta, el reintento no libera.

### Comparación del `AssignReport` con `roles: None` contra HEAD (8ca2b28)
Arnés temporal (borrado) que imprimía job, unidades y, por veredicto, la asignación completa y todos los contadores para Miura 3×3, waterbomb 3 y acordeón 4, DIBUJADOS y BORRADOS (todo monte), con todo libre y todo fijado (12 informes). Salida de HEAD y del código nuevo: archivos IDÉNTICOS byte a byte (md5 57a958ac…). Además `roles_none_ruta_de_hoy` fija en el repo que `roles: None` == `Some(todo MvReal)` == `Some(todo Free)`, sin fases por roles y con `structural == None`. Lo único que cambia en el tipo es que `AssignedMv`/`TooExpensive` llevan el campo nuevo (`None`).

### Decisiones tomadas
- `pending_references` NO viaja en el veredicto: las referencias grises sin promover ya las da `AssignPlan.pending_references` (documento, IDs de elemento), que es lo que el informe del cliente necesita; el motor las derivaría de los mismos roles. Duplicarlas en el cable obligaría a traducir índices para nada. Sigue en el job por si la UI quiere preguntarlo.
- `promote_references` viaja en la PETICIÓN (el job la necesita; sale de `AssignPlan.promote_references`). Los topes del SAT (`sat_slice`, `sat_conflict_cap`, `max_rounds`) NO viajan: son constantes iguales en escritorio y web (D5); solo `work_cap`.
- `NotFlat` no lleva el contador `unchecked` (los sin comprobar no son culpables); `unchecked` va en `Assigned.structural`. `TooExpensive.size` = 0 con roles (no se conoce).
- `LocallyUnsat` es variante propia (D6) y el cliente la pinta como `NotFlat` hasta el lote 10.
- El reintento «desde cero» es política del protocolo (`retry_from_scratch`) y coincide con `AssignPlan.automatic_retry` del documento; el botón explícito es otro cálculo (`Recalc::IgnoreFileAssignment`: `MvReal`→`Free`).
- Con roles estructurales `free` se ignora y no se valida su longitud (sí la de `roles`).
- `AssignStep::Running.units` por roles es el `done` de la fase (el de siempre no es monótono entre fases); el `units` del informe SÍ es `units_done()`.

### Dorados
Ninguno cambió: `figure-protocol` 93 pasados / 31 ignorados (83 + 10 nuevos); los de huellas de figura, `protocol_corpus`, `wasm_fixtures` y `milestones` intactos. El cable cambia (campos nuevos, `PROTOCOL` 7): una petición de 6 ya no decodifica, y el worker la rechaza por versión (`Ready{protocol}` en el handshake del cliente web; `track_disk_cache` ya incluye `PROTOCOL` en el nombre y la cabecera del archivo, así que invalida solo).

### Consumidores tocados (mínimo, para compilar con 7; la UI es del lote 10)
`client/src/mv_assign_ui.rs` (`TooExpensive{..}`, brazo para `LocallyUnsat`, literal de `AssignedMv` en un test) y `client/src/final_figure_ui.rs` (`phase_label` con las 4 fases nuevas + el test de etiquetas distintas). El worker web (`figure-worker`) solo usa `serve_request`: sin cambios.

### Verificación de cierre (`--profile ci`, `-j 2`)
`cargo test -p figure-protocol` 93 / 0 / 31 ign; `-p engine` 677 / 0 / 11 ign (+1: unidades); `-p editor-core` 200 / 0; `-p formats` 345 / 0 / 29 ign; `client --lib mv_assign` 8 y `final_figure` 49 (2 ign), 0 fallos; `cargo check -p client --target wasm32-unknown-unknown`: limpio; `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --profile ci -- -D warnings`: limpios (clippy cazó `large_enum_variant` en mi `Finished::Today`: arreglado con `Box`). tasks.md: 9.1-9.5 marcadas; quedan 19 pendientes, contadas con grep, en los lotes 10-11.

### Riesgos
- `retry_from_scratch` está probado, pero nadie lo consume aún: el cliente sigue con su `fallback` propio hasta el lote 10 (10.1/10.3 deben sustituirlo).
- `size: 0` y `stage` en `TooExpensive`: el mensaje del cliente («zona de N pares de capas») no sirve con roles; el lote 10 lo diferencia.
- Los topes del SAT no son ajustables por petición (a propósito); si 11.2 los cambia, cambian en motor y en ambos mundos a la vez.

SIGUIENTE: lote 10 (cliente y UI): `assign_plan` → `AssignRequest{roles, promote_references}`, informe con `NotFlat/LocallyUnsat/Unsatisfiable/TooExpensive{stage}`, y el cableado de `PatternImport.roles` en el import (10.1).

## Lote 10 — Cliente y UI (`client`) (2026-12-07) — 10.1-10.5 y 10.6b HECHAS; 10.6 y 10.7 a falta de la prueba MANUAL

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion`, HEAD de partida d0b5475. Comando: `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p client --profile ci -j 2 --lib <filtro>` (compila el cliente en ~1,5-2 min). Mutantes con `mut.py` (scratchpad `lote10/`): UNA mutación, test, restauración comprobada por md5; todos los archivos quedaron restaurados. Pruebas de UI SIN ventana: el panel se pinta con `egui::Context::run` headless (dos fotogramas), se lee el texto pintado y se pulsa con eventos de puntero (el patrón de `folder_settings/tests_panel.rs`); los sistemas, con `World` + `run_system_once`.

### Qué se entrega (todo en `client/src/mv_assign_ui.rs` salvo lo dicho)
- 10.1 `file_io::document_from_pattern_localizando(cp, roles, avisos, localizar)`: el import del cliente pasa `PatternImport.roles` (registro y «Abrir igualmente como .cp») a `ImportOptions.roles` (el hueco del lote 8). «Calcular montes y valles» es la ÚNICA acción (`CALCULATE`; con selección la etiqueta no cambia, un `small` dice que acota). `start` pide el cálculo con `assign_plan(doc, modo)`: `AssignRequest.roles = Some(plan.roles)` y `promote_references`; el router del protocolo decide (estructural ⇒ `InterpretJob`). El aviso dice cuántos pliegues quedan «sin plegar» (`structural.unfolded`) y, con referencias grises SIN promover (`plan.pending_references`), lo menciona como propuesta pendiente (`pending_note`), con o sin asignación.
- 10.2 `MvMessage::Failed { kind: FailureKind, summary, items, deeper, ignore_file }`: `FailureKind::{Drawing, NotFlat, LocallyUnsat, Unsatisfiable, TooExpensive, Failed}` con título propio (`title()`), pintado encima del resumen. `item_line` = motivo + posición «(x, y)». `mv_assign_panel(ui, mv, doc, selected_ids) -> Option<(f64, f64)>`: devuelve el sitio pulsado; `editor_panels` pone el foco y CENTRA el lienzo con `center_view_on(view, extent, p)` (conserva zoom y giro; `figure_focus_on_enter` usa el mismo). `FailureContext { keep, selected, structural, ignore_file, deep }`: `Unsatisfiable` por roles no habla de «pliegues que se conservan»; `TooExpensive` dice su etapa (`Local`/`Global`/`Rounds`) y solo la ruta de hoy habla de «pares de capas» (el riesgo del lote 9).
- 10.3 `IGNORE_FILE` = «Recalcular ignorando la asignación del archivo» y `Request { cap, mode: Recalc }`. El reintento automático «desde cero» es ahora `req.retry_from_scratch()` (sustituye al `fallback` propio del cliente): con `MvReal` que pliegan no hay reintento. `pinned_file` = `plan.offer_ignore_file` ∧ algún `MvReal` que pliega quedó FIJADO (por roles siempre; por la ruta de hoy, los que `free` no libera): solo entonces los veredictos sin solución (`NotFlat`, `LocallyUnsat`, `Unsatisfiable`) ofrecen el botón, que pide `Recalc::IgnoreFileAssignment` (parte de cero: `keep` falso) y aplica UNA entrada.
- 10.4 Tras `NotFlat`/`LocallyUnsat`/`Unsatisfiable` se arranca `ProposalJob` (con `proposal_input`) y corre a REBANADAS en el mismo presupuesto de `FRAME_BUDGET_MS` que el cálculo. Panel «Propuestas (ninguna se aplica sola)»: cada una con `ACCEPT` («Aceptar», desactivado si exige el ajuste y el ajuste sigue pendiente) y un enlace que la enfoca; nota de la completación (`NotFound`/`TooExpensive`/`Unavailable`). Aceptar = `ProposalSet::accept` en `advance` (tiene la historia) + `push_if_changed`: UNA entrada; las demás se re-atan. Solo se ven las atadas a `binding_hash(doc)`: otra edición las descarta. `draw_mv_proposals_2d` (violeta) las dibuja en el lienzo (`proposal_segments`).
- 10.5 `roles_section`: «Roles: 2 contornos · 1 cresta · …» (sin contar `MvReal` ni borde), «Selección: contorno (paridad 0), sin asignar» (o «roles distintos»), casilla `SHOW_ROLES` («Ver roles en el lienzo») que pinta cada trazo con `role_color` (Lang: verde/marrón contornos, rojo cresta, azul bisagra, gris referencia; violeta completación, naranja libre; `MvReal`/borde se ven como siempre) vía `draw_roles_2d`, y `INVERT_ALL` («Invertir todo», solo con contornos) ⇒ `EditorDocument::invert_all` + `push_if_changed`: UNA entrada; capa bloqueada ⇒ aviso sin cambiar nada.
- 10.6b `progress_text()`: «Calculando: {fase} — {N} unidades de trabajo (límite de búsqueda: {tope})» y `CANCEL` («Cancelar», también para la búsqueda de propuestas): corta sin tocar el documento. Un `TooExpensive` ofrece `INSIST` («Insistir», sustituye a «Buscar más a fondo») que repite con `DEEP_WORK_CAP` (4000); no se ofrece si ya se calculó con 4000 (`FailureContext.deep`) ni en las etapas `Local`/`Rounds` (sus topes son constantes del SAT, no `work_cap`).
- `busy()` = cálculo ∨ búsqueda de propuestas ∨ aceptar ∨ invertir (lo que `drive_mv_assign` avanza); `calculating()` = solo el cálculo (lo que pinta el progreso). `app.rs` registra `draw_mv_proposals_2d` y `draw_roles_2d` junto a las marcas.

### Evidencia TDD (RED / GREEN / mutación)
- 10.1 `una_sola_accion_de_asignar` (RED real: con selección salía «Calcular montes y valles de la selección»), `el_calculo_va_guiado_por_roles` (RED real: sin roles en la petición el vértice de 5 pliegues no tenía solución y no había fase por roles), `file_io::el_import_del_cliente_guarda_los_roles` (RED real: `MvReal/Assigned` en vez de `Reference/Unassigned`). Mutantes (4, cazados): roles no enviados, `roles: None` en el import, sin la frase «sin plegar», etiqueta por selección. Añadida al cerrar: `la_referencia_sin_aceptar_no_participa_y_se_menciona` (RED real: el aviso no la mencionaba); mutantes (3 válidos, cazados): sin pendientes, sin nota en el fallo, sin el caso de 1. Un primer mutante «sin nota en el fallo» era EQUIVALENTE por construcción (rama que nunca casaba): descartado y rehecho.
- 10.2 `informe_localiza_impares_y_clic_centra`: RED de compilación (E0433 `FailureKind`, E0425 `center_view_on`/`item_line`, E0061 firma del panel). Primer verde FALLÓ por mi fixture: el «Kawasaki roto» del test antiguo NO planariza (mover el extremo deja un colgante): es un error de DIBUJO (`Drawing`), no de Kawasaki; se cambió a un vértice de grado IMPAR (el centro del papel con bisagra dibujado a mano). Mutantes (4, cazados): centrar sin mover la vista, el clic no devuelve el sitio, «se conservan» también por roles, línea sin posición.
- 10.3 `boton_recalcular_ignorando_solo_con_mvreal`: RED de compilación (E0425 `IGNORE_FILE`, E0433 `Request`). Mutantes (4, cazados): el `fallback` de antes (todo libre), sin botón nunca, botón con cualquier `MvReal` (aunque no esté fijado), el botón pide el cálculo normal.
- 10.4 `aceptar_propuesta_una_entrada_de_historia`: RED de compilación (E0425 `ACCEPT`/`proposal_segments`, E0609 `accept`). Mutantes: sin `push_if_changed`, sin arrancar las propuestas, sin filtrar por huella, cazados; `busy()` sin la búsqueda de propuestas SOBREVIVIÓ (los tests llaman a `advance` sin presupuesto) y se cazó con `las_propuestas_se_buscan_a_rebanadas` (verde a la primera, es el refuerzo: un paso por llamada deja la búsqueda pendiente entre fotogramas y el sistema real la acaba sin tocar el documento).
- 10.5 `ver_roles_e_invertir_todo`: RED de compilación (E0425 `role_color`/`role_overlay`/`INVERT_ALL`/`SHOW_ROLES`, E0609 `show_roles`). Mutantes: invertir sin historia, pintar roles con la casilla apagada, mismo color para las dos paridades, cazados; «Invertir todo» siempre visible SOBREVIVIÓ (el caso sin contornos tampoco tenía roles) y se cazó añadiendo crestas+bisagra sin contornos.
- 10.6b `calcular_muestra_progreso_y_se_puede_cancelar`: RED de compilación (E0425 `CANCEL`/`INSIST`, E0599 `progress_text`, E0560 `deep`). Mutantes (4, cazados): el progreso con el tope fijo, «Insistir» sin el tope grande, `deep` ignorado, «Cancelar» que no cancela.
- Total: 30 mutantes válidos, 30 cazados (2 tras reforzar tests), 1 equivalente por construcción descartado y rehecho.

### 10.6 — lo automatizable (HECHO) y la prueba manual (PENDIENTE)
- El cálculo y la búsqueda de propuestas avanzan en rebanadas de `FRAME_BUDGET_MS` (12 ms) por fotograma, iguales en escritorio y web (sin hilos ni worker); `las_propuestas_se_buscan_a_rebanadas` y `cancelar_corta_y_no_aplica` lo fijan.
- `cargo check -p client --target wasm32-unknown-unknown --profile ci`: ver «Verificación».
- La prueba MANUAL web (dragón sintético y Hu Tao) NO se ha hecho: el usuario no autorizó abrir la app, servidores ni navegadores. Guion en la sección siguiente. Por eso 10.6 queda SIN marcar y la 10.7 queda «cerrada a falta de la prueba manual de la 10.6».

### GUION de la prueba manual (para el usuario; build web y escritorio)
1. Abre el editor (web) y crea un proyecto nuevo con un patrón dibujado a mano que pliegue (p. ej. el Miura del generador). Pulsa «Calcular montes y valles». Debe: salir «La asignación actual ya cumple…» o una asignación; el documento no cambia si ya plegaba.
2. Importa el `dragon.pdf` de Lang. Debe: un solo aviso que apunta a «Calcular montes y valles»; en el panel «Montes y valles», «Roles: 143 contornos · 168 crestas · 108 bisagras · 2 referencias grises» (cifras del lote 5; pueden variar si el import parte trazos).
3. Marca «Ver roles en el lienzo». Debe: verde/marrón los contornos, rojo las crestas, azul las bisagras, gris las referencias. Selecciona un trazo: «Selección: cresta, sin asignar» (o su rol).
4. Pulsa «Calcular montes y valles». Debe: mientras calcula, «Calculando: {fase} — N unidades de trabajo (límite de búsqueda: 400)» con «Cancelar»; la ventana sigue fluida (se puede mover la vista). Al acabar, sin aceptar nada: título «El dibujo no pliega plano» (o el que toque), la lista de sitios con motivo y «(x, y)», y la nota de las 2 referencias grises sin pasar a pliegue. Ctrl+Z NO tiene nada nuevo que deshacer.
5. Pulsa un sitio de la lista. Debe: el lienzo se centra en él (mismo zoom) y aparece la cruz del foco.
6. Debajo, «Buscando propuestas: …» y luego «Propuestas (ninguna se aplica sola)». Debe: cada propuesta con «Aceptar» y su dibujo violeta en el lienzo; en el dragón hoy se espera la nota de la completación `Unavailable` (11.3a) y quizá ninguna propuesta (lote 8: el ajuste fundiría vértices). Si hay alguna, pulsa «Aceptar»: una entrada de deshacer; Ctrl+Z la quita entera.
7. Con un patrón con contornos asignado (el dragón tras el punto 6, si llega a asignarse, o un sintético con contornos), pulsa «Invertir todo». Debe: todos los contornos cambian de color M↔V a la vez; un Ctrl+Z lo deshace.
8. Importa Hu Tao (todo libre) y pulsa «Calcular montes y valles». Debe: el progreso avanza; «Cancelar» lo para al instante sin tocar el patrón. Vuelve a calcular y deja que acabe: si sale «Límite del cálculo agotado», aparece «Insistir»; púlsalo: el progreso dice «límite de búsqueda: 4000» (tarda más, 2-3 veces en web que en escritorio; se puede cancelar). Tras insistir, si vuelve a agotarse, ya NO se ofrece «Insistir».
9. Con un archivo con montes y valles reales (FOLD/`.cp` M/V) cuyo cálculo con ellos fijados falle: debe decir que se respetaron los del archivo y ofrecer «Recalcular ignorando la asignación del archivo»; pulsarlo calcula desde cero y deja UNA entrada de deshacer. Sin M/V del archivo (patrón libre) ese botón NO aparece.
10. Repite 2-6 en ESCRITORIO para comparar: mismos veredictos y mismos textos.

### Verificación (2026-12-07, HEAD 6275f30 más estos documentos)
- `cargo test -p client --profile ci -j 2` COMPLETO: lib 1737 ok / 0 fallos / 11 ignorados; `panic_log` 1/0/1; `schedules` 8/0. Antes del lote, `mv_assign_ui` tenía 8 tests; ahora 17.
- `cargo test -p editor-core --profile ci`: 200/0 (igual que al cerrar el lote 8). `cargo test -p figure-protocol --profile ci`: 93/0/31 ign (igual que el lote 9: el protocolo no se tocó).
- `cargo check -p client --target wasm32-unknown-unknown --profile ci`: limpio.
- `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --profile ci -- -D warnings`: limpios en cada commit (clippy cazó un `type_complexity` en `plisado` ⇒ `pub type Tramo`, otro en `role_summary` ⇒ tabla de nombres, y un `iter().any` ⇒ `contains`).
- Ningún proceso cargo/rustc vivo al terminar; nada compilado en el `target/` del worktree.

### Decisiones tomadas (no estaban escritas)
- La prueba de la 10.3 vive en `mv_assign_ui.rs` (el botón está en ese panel; `editor_ui.rs` solo tiene los recursos), no en `editor_ui.rs` como decía la tarea.
- El progreso NO es una fracción: el tope (`work_cap`) es de propagaciones POR ZONA y las unidades cuentan también barridos y variables; «N / 400» mentiría. Se dicen las dos cifras por separado.
- «Insistir» se ofrece solo una vez (con 4000 ya no) y solo donde `work_cap` manda (ruta de hoy y etapa `Global`); antes se decidía por `explored < 4000`.
- Las propuestas se buscan tras `NotFlat`, `LocallyUnsat` y `Unsatisfiable` en las DOS rutas (D6); un `TooExpensive` no (no es «sin solución»).
- Con roles estructurales la selección no acota (`InterpretJob` ignora `free`): el panel no lo distingue (ver riesgos).
- El texto «Con selección: solo se recalculan sus pliegues.» sustituye a la etiqueta distinta del botón.
- `MvMessage::Failed` gana `kind` e `ignore_file`; `failure_message(verdict, &FailureContext)` sustituye a `(verdict, keep, selected)` (API interna del cliente). No cambia `MvAssignJob` ni el protocolo 7.

### Riesgos
- Con roles estructurales y selección, el panel dice «solo se recalculan sus pliegues» pero se calcula todo (el protocolo ignora `free` por roles).
- `un_vertice_con_kawasaki_roto_falla_y_se_marca` (test anterior al lote) NO prueba Kawasaki: su dibujo no planariza (sale `FailureKind::Drawing`). Se deja (sigue probando que un fallo se marca) y está anotado.
- `refresh_hint` sigue planarizando una vez por cambio de `validation_hash`; un cambio SOLO de rol no la cambia (hoy los roles solo cambian con el import, que trae documento nuevo).
- Lo que se verá en el dragón real depende de la 11.3a (completación `Unavailable`) y de la PARADA C (ajuste que fundiría vértices): el panel lo dirá, pero no habrá propuesta que aceptar todavía.
- La prueba manual web está pendiente: rendimiento real de las rebanadas con Hu Tao en wasm sin medir.

## Lote 11 (hasta la PARADA C) (2026-12-07) — 11.3a, 11.6b, 11.8b y 11.8c HECHAS; 11.1 y 11.2 MEDIDAS y SIN marcar

Modo: Strict TDD. Worktree `C:\Projects\origami-patterns-asignacion`, rama `feat/asignacion-automatica-y-reparacion`, HEAD de partida 7797ebb. Comandos con `CARGO_TARGET_DIR=F:\cargo-target\origami`, `--profile ci`, `CARGO_PROFILE_TEST_DEBUG=0 -j 2`. Mutantes con `mut.py` (scratchpad `lote11/`): UNA mutación, test, restauración comprobada por md5 (todas restauradas). Fixtures del dragón en el scratchpad (`fixtures-lote5`); el `dragon.pdf` original no se tocó. NO se ha cruzado la PARADA C: ninguna constante (`SNAP_MAX_MOVE_CELLS`, `SAT_SLICE`, `SAT_CONFLICT_CAP`, `MAX_ROUNDS`) ha cambiado.

### Mediciones (`formats/tests/calibracion_test.rs`, dos `#[ignore]`)
`ORIGAMI_FIXTURES=<carpeta con dragon.pdf> cargo test -p formats --profile ci --test calibracion_test -- --ignored --nocapture --test-threads 1`. Corpus: dragón (PDF de Lang), grulla (`CRANE_FOLD`), Bookman, GenericMan16 y Hu Tao (`ORIGAMI_FOLD_DIR`), Miura 3×3 y 4×4, waterbomb 3 y 4 (generadores). Vive en `formats` porque necesita el import.

#### 11.1 — `calibrar_ajuste_a_rejilla` (umbrales candidatos 0,05 / 0,1 / 0,15 / 0,2 / 0,3 / 0,5 celdas)
- Lo que YA pliega: CERO ofertas de ajuste con TODOS los umbrales (ahora se ASERTA). Grulla (24×24 diagonal /1): 34 vértices a más de 0,1 celdas (máx. 0,686), y ajustarlos ROMPERÍA Kawasaki (0 → 35): la guardia «Kawasaki tiene que bajar» lo frena. Bookman, GenericMan16, Hu Tao (32 diag /2), waterbomb: movimiento 0. Miura: rejilla inferida espuria (17×3, 22×4), movimiento ≤ 0,051 celdas, cero ofertas (la guardia otra vez).
- El dragón (ajuste de HOY: vértices planarizados, celda de caja): 324 v / 717 p; Kawasaki roto (> 1e-6 rad) 139, impares 10; `InterpretJob` NotFlat {Kawasaki ≤ 0,1°: 98, > 0,1°: 13, impar 4}. Rejilla 22×22 /2, celda 8,4853 × 8,4851 (la caja NO es cuadrada: 373,351 × 373,346). Movimiento máximo 1,0953 pt = 0,1291 celdas (> 0,05: 6 vértices; > 0,1: 4; > 0,15: 0). 4 grupos de vértices caen en el mismo punto de rejilla ⇒ `ProposalJob` NO ofrece el ajuste con NINGÚN umbral (la regla «misma topología» lo rechaza). Criterio de la tarea: falla en «dragón ofrecido».
- La CONTRADICCIÓN (lote 8 «4 grupos se fundirían: detalles reales» frente a noviembre «0 fusiones, máx. 0,894 pt, Kawasaki > 1e-3 24 → 4, pliega») RESUELTA midiendo: los 4 grupos son RUIDO. (22,6): v154 (186,676, 50,913) de grado 6 con Kawasaki a 1,78° + v169 de grado 2 a 0,485 pt por un muñón del contorno; (22,8): v155 de grado 6 (1,80°) + v170 de grado 2 a 0,526 pt por un muñón de bisagra; (18,20): v126 en rejilla + v135, cruce de la cresta con una bisagra inclinada 1,34° (1,095 pt, Kawasaki 174,6°) + v117 de grado 2 (0,880 pt); (26,20), su espejo (v188, v196, v206). Fundirlos ARREGLA Kawasaki en los nudos (los sectores quedan 45/45/90…). Por qué noviembre daba otra cosa: (1) ajustaba los EXTREMOS de los trazos y re-planarizaba (los cruces se recalculan y los muñones colapsan): medido, máx. 0,8798 pt = 0,1037 celdas (noviembre: 0,894), 4 extremos > 0,1; re-planarizado 318 v / 711 p (6 muñones colapsan: una fusión que noviembre no contaba); (2) usaba 1e-3 rad: Kawasaki > 1e-3 24 → 4 reproducido EXACTO; (3) con la celda de caja quedan 66 residuos > 1e-6 (todos ≤ 0,1°); con celda CUADRADA, 139 → 4 y `InterpretJob` NotFlat solo {impar: 4}. El lote 8 midió vértices planarizados (cruces incluidos) con la regla estricta: su «detalles reales» es FALSO.
- La receta de noviembre de punta a punta (extremos + celda cuadrada + gris promovido + 3 tramos en celdas base (10,18)-(12,18), (10,21)-(10,22), (12,21)-(12,22), sin voltear `y`): `Assigned` (M 163, V 169, sin plegar 85, 1 vuelta) en ~0,5 s; contornos paridad 0 (verde) = monte 136, paridad 1 (marrón) = valle 129 (= 265). La OTRA polaridad también pliega: `Assigned` (M 165, V 156, sin plegar 96) en ~0,75 s. Con la `y` volteada: NotFlat impar 2 (el marco correcto es sin voltear). SIN los 3 tramos: `Assigned` (M 128, V 137, sin plegar 148) en 246 ms: los 3 tramos NO hacen falta una vez ajustado. `ProposalJob` sobre el dragón ajustado (cuadrado) con el gris sin promover: 2 × `PromoteReference` y completación `Minimal{tramos: 4}` (solo el gris), 56 ms.
- Hallazgos de paso (para la 11.6/11.7, sin investigar): Miura 3×3 por roles NotFlat {asignación: 2}, Miura 4×4 {asignación: 6}; Hu Tao NotFlat {asignación: 1}, completación NotFound [499].

#### PROPUESTA para la PARADA C (no aplicada)
- Umbral: `SNAP_MAX_MOVE_CELLS` = 0,15, medido sobre los EXTREMOS de trazo (el dragón necesita 0,1037: margen 1,45×; el corpus no recibe ofertas con ningún umbral). El umbral SOLO no basta: hace falta cambiar el diseño del ajuste (a) ajustar EXTREMOS de trazo y re-planarizar, (b) admitir el colapso de muñones / la fusión cuando caen en el mismo punto de rejilla Y los defectos bajan (Kawasaki e impares), (c) celda cuadrada cuando |cx − cy| está dentro del ruido. Coste: tocar `snap_proposal` (motor) y su test 4.5; el criterio «todo o nada» se mantiene.
- Alternativas: (1) dejar el ajuste por vértices con cualquier umbral: el dragón NUNCA recibe la oferta (medido); (2) soldar los muñones en el import (tolerancia ~0,9 pt: arriesgado, borraría detalle real en otros PDFs); (3) umbral 0,12 (margen 1,16×, más estricto; el corpus sigue en cero ofertas).
- Polaridad por defecto: verde = MONTE (`Contour{0}` = monte, la de hoy: la variable P del SAT empieza en cierto). Pliega con menos «sin plegar» (85 frente a 96) y más rápido (~0,5 s frente a ~0,75 s); «Invertir todo» da la otra, que también pliega.

#### 11.2 — `medir_sat_conflictos_reales` (NATIVO; la web, pendiente)
Mismas tablas + codificación que `InterpretJob` y un `CountDescent` (el del cálculo de propuestas) en rebanadas de `SAT_SLICE` conflictos, con tope `SAT_CONFLICT_CAP`. Coste: plegados opcionales (mín. sin plegar) o, sin opcionales, montes de los pliegues de M/V libre. Resultados (µs/conflicto; peor llamada = una rebanada de 1 000 conflictos como mucho):

| Instancia | Veredicto | Conflictos | µs/conflicto | Peor llamada |
|---|---|---|---|---|
| dragón receta con 3 tramos | Optimal 61 | 3 956 | 36,7 | 35,0 ms |
| dragón receta sin tramos | Optimal 61 | 3 344 | 30,7 | 29,9 ms |
| grulla libre (mín. montes) | Optimal 25 | 1 328 | 12,4 | 5,5 ms |
| Bookman libre | Optimal 117 | 970 123 (tope 10×) | 63,2 | 116,7 ms |
| GenericMan16 libre | Optimal 230 | 571 655 (tope 10×) | 122,1 | 292,1 ms |
| Hu Tao libre | TooExpensive | 1 000 113 (tope 10×) | 135,0 | 323,7 ms |
| waterbomb 4 libre | Optimal 22 | 34 708 | 21,4 | 24,2 ms |
| Miura / bisagras (todo opcional) | Optimal 0-6 | 4-2 251 | 6,6-150 | ≤ 38 ms |

(La primera pasada usó un tope de 10 × `SAT_CONFLICT_CAP`; el test se dejó con el tope real.) `InterpretJob` sobre la receta: 1 vuelta SAT → capas (con y sin tramos).
- PROPUESTA: `SAT_SLICE` 1 000 → 100: con 1 000 una sola rebanada cuesta hasta 324 ms NATIVOS (en wasm, previsiblemente 2-3× más) y rompe el fotograma de `FRAME_BUDGET_MS` (12 ms); con 100, ~3-14 ms nativos a 30-135 µs/conflicto. Coste: más llamadas (re-propagar las asunciones en cada una); OJO, la rebanada es constante del job y cambia la secuencia de llamadas al solver: hay que comprobar que los veredictos del corpus no cambian antes de fijarla (por eso NO se ha cambiado). `SAT_CONFLICT_CAP` 100 000: se MANTIENE (el dragón necesita ~4 000, 25× de margen; a 30-135 µs son 3-14 s nativos antes de `TooExpensive`; alternativa 50 000 si la web resulta 3× más lenta). `MAX_ROUNDS` 64: se MANTIENE (ninguna instancia medida pasa de 1 vuelta; sin datos para bajarlo).
- Cómo medir la WEB después (requiere permiso para abrir el navegador): o bien (a) `wasm-bindgen-test` con el mismo `descenso` y los bytes del fixture embebidos (`include_bytes!` tras una variable de entorno de compilación) corriendo en `wasm-pack test --headless --chrome`, o bien (b) en el cliente web, un registro temporal en `drive_mv_assign` de `performance.now()` por rebanada y `explored()` del `SatRun`, importando el dragón y pulsando «Calcular». Comparar µs/conflicto web/nativo y fijar las tres constantes iguales en escritorio y web.

### Qué se entrega
- 11.3a (`engine/src/proposals.rs`): `candidate_rays` toma como OCUPADA la dirección de la rejilla por la que ya sale un trazo dibujado con ruido (`same_direction`, tolerancia `SNAP_MAX_MOVE_CELLS` × celda; antes comparaba vectores unitarios con tolerancia absoluta y emitía una candidata casi colineal encima del trazo); en el caso T se miran los DOS extremos. `augment` ya no se rinde: si el planarizado falla, descarta las candidatas culpables (por posición del error o por índice de segmento) y reintenta; solo si no hay ninguna culpable devuelve el error. Dragón: la completación pasa de `Unavailable("Mountain sobre Valley")` a `NotFound{115 vértices}` (honesto: en la geometría con ruido los Kawasaki solo los arregla el ajuste); `ProposalJob` 20,6 → 59,5 ms de mediana. NO ofrece las 3 completaciones de noviembre: sobre la geometría con ruido no existen; sobre la ajustada no hacen falta (ver 11.1).
- 11.6b (`formats/src/svg.rs`, `formats/src/svg_import.rs`): el SVG con el perfil de impresión lleva la marca `data-origami-patterns="impresion"` (`PRINT_MARK`) en `<svg>`; al importarlo, un trazo negro continuo MÁS FINO que el contorno (el `polygon`) es monte. Sin la marca (SVG ajenos) nada cambia. El SVG a color no cambia.
- 11.8b (`client/src/mv_assign_ui.rs`): con selección, el panel dice `SELECTION_LIMITS` («Con selección: solo se recalculan sus pliegues.») SOLO si el cálculo NO va por roles; si va por roles (`by_roles`: `structural_mode` sobre los roles de los PLIEGUES, los que manda `assign_plan`), dice `SELECTION_IGNORED_BY_ROLES` («Con roles, el cálculo es del patrón entero: la selección no lo acota.»). Sin tocar el protocolo 7 ni el contrato de `MvAssignJob` (D5).
- 11.8c (`client/src/mv_assign_ui.rs`, tests): el test antiguo se renombra `un_dibujo_que_no_planariza_falla_y_se_marca` (su fixture, `extremo_colgante`, no planariza; ahora aserta `FailureKind::Drawing`); el nuevo `un_vertice_con_kawasaki_roto_falla_y_se_marca` usa un vértice de grado 4 en (1, 1) que planariza y solo rompe Kawasaki (suma alterna 43,6°) ⇒ `FailureKind::NotFlat`, un ítem en (1, 1), marcas, documento e historia intactos.

### Evidencia TDD (RED / GREEN / mutación)
- 11.3a `completacion_con_candidata_casi_colineal`: RED real (se emitía la candidata (2, 2,0002)-(3, 2,0002) encima del monte casi horizontal). La parte `Unavailable` NO se reprodujo con un fixture sintético (solo en el dragón): la cubre `aumentado_descarta_la_candidata_que_no_planariza` (escrito tras el GREEN; candidata encima, nula y colgante). Mutantes (5, cazados): ruido = tolerancia absoluta, rendirse siempre, sin comprobación hacia delante, sin culpable por índice, caso T con un solo extremo.
- 11.6b `svg_impresion_reimporta_sin_perder_la_montana`: RED real ((M, V, planos, borde) = (0, 1, 1, 5) frente a (1, 1, 1, 4)). Mutantes (6, cazados): export sin marca, import que ignora la marca, `<=` en vez de `<`, sin mirar el color, ancho del primer `line` en vez del contorno, marca también en el SVG a color (este SOBREVIVIÓ al principio y se cazó asertando que el SVG a color no lleva la marca).
- 11.8b `con_roles_la_seleccion_no_acota_y_lo_dice`: RED real (con roles el panel pintaba el texto falso). Mutantes (3, cazados): `by_roles` siempre falso, contar también las referencias (una gris sin promover volvería «por roles» un patrón que no lo es; el test la incluye), texto viejo siempre.
- 11.8c: el test nuevo pasa a la primera (el comportamiento ya era correcto; lo que faltaba era el test). Mutantes (2, cazados): `NotFlat` presentado como `LocallyUnsat`, `NotFlat` sin culpables.

### Verificación (2026-12-07, HEAD 7797ebb más este lote)
- `cargo test -p engine --profile ci`: 679 pasan, 0 fallan, 11 ignorados (53 binarios).
- `cargo test -p formats --profile ci`: 346 pasan, 0 fallan, 31 ignorados (17 binarios; las dos mediciones nuevas, ignoradas).
- `cargo test -p client --profile ci`: 1 748 pasan, 0 fallan, 12 ignorados.
- `cargo check -p client --target wasm32-unknown-unknown --profile ci`: limpio.
- `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --profile ci -- -D warnings`: limpios.
- Mutantes del lote: 21 válidos, 21 cazados (uno, «marca también en color», tras reforzar el test).

### Decisiones tomadas (no estaban escritas)
- El archivo de medición se llama `formats/tests/calibracion_test.rs` (no `calibrar_ajuste_a_rejilla_test.rs`): lleva las dos mediciones, 11.1 y 11.2.
- 11.8b por la opción barata (texto veraz), no acotando el cálculo por roles: lo segundo exigiría cambiar el protocolo 7 / D5.
- 11.6b con marca propia en el SVG en vez de la reclasificación del PDF: un SVG ajeno no la lleva y su import no cambia.

### Riesgos
- La PARADA C no es solo un número: con el ajuste de hoy, ningún umbral ofrece el dragón. Fijar el umbral sin cambiar el ajuste dejaría la 11.3 imposible.
- `SAT_SLICE` = 1 000 rompe el fotograma en patrones grandes (324 ms nativos en Hu Tao); queda así hasta medir la web.
- `augment` reintenta: en el peor caso, una vuelta de planarizado por candidata culpable (dragón 59,5 ms de mediana en `ProposalJob`).
- Miura por roles NotFlat {asignación} y Hu Tao NotFlat {asignación: 1}: hallazgos para la 11.6/11.7, sin investigar.

## Lote 11 (tras la PARADA C) (2026-12-08) — 11.0b, 11.1, 11.3, 11.4, 11.6, 11.7, 11.8 y 11.9 HECHAS; 11.2 y 11.5 SIN marcar

Modo: Strict TDD. Mismo worktree y rama; HEAD de partida a5bbd45. Decisiones de la PARADA C aplicadas: (1) ajuste por EXTREMOS de trazo + re-planarizar, colapso/fusión si los defectos bajan, celda cuadrada cuando |cx − cy| es ruido, `SNAP_MAX_MOVE_CELLS` = 0,15 sobre extremos, todo o nada y siempre como propuesta; (2) polaridad verde = MONTE (la de hoy, sin cambio de código); (3) `SAT_SLICE` 1 000 → 100 solo si no cambia ningún veredicto; (4) investigar el Miura primero.

### Paso 1 — 11.0b: el Miura por roles (`9c20e16`)
- `editor-core/tests/miura_por_roles_test.rs`: el Miura β 1,2 (3×3 y 4×4) sale `NotFlat` con TODOS los vértices por `EmptyReason::Assignment`, y son EXACTAMENTE los que `diagnose_flat` marca `LocalFlatFold` (3×3: 2; 4×4: 6); el Miura β 0,9 sale `Assigned` sin tocar su M/V. Caracterización (sin RED: el camino por roles no tenía defecto). 3 mutantes cazados (motivo interior `Assignment` → `Kawasaki`; `MvReal` → `MvDomain::Free`; M/V dibujada invertida en la tabla).
- CAUSA RAÍZ: el generador. `editor-core/src/generators.rs::reassign_for_flat_foldability` calcula `columna = (a.x.min(b.x) / row_height).round()`; con desfase s = cot β < 0,5 filas (β > ~1,107) las filas desplazadas no cambian de fase y la M/V rompe Big-Little-Big. 3×3 β 1,2: v6 y v10, en (1,3888, 1) y (2,3888, 1), sectores 111,2/111,2/68,8/68,8 con c7 V, c12 M, c9 V, c5 V. Barrido: β ≤ 1,1 → 0 violaciones; β ≥ 1,2 → 1 (2×2), 2 (3×3), 6 (4×4), 2 (2×4), 3 (4×2), a cualquier escala.
- El arreglo (`(a.x.min(b.x) / row_height - 1e-9).ceil()`) se probó con RED/GREEN y 4 mutantes cazados (incluida la guardia −1e-9, con escalas 0,1 y 0,7), pero SE REVIRTIÓ: el β 1,2 es el fixture «mal asignado» DELIBERADO de ~9 tests fuera del cambio (`figure-protocol/tests/protocol_test.rs:238 un_miura_mal_asignado_es_unsatisfiable...`, que falló con el arreglo; `formats/tests/flat_baseline_test.rs:805,1098`; `flat_figure_job_test.rs:127`; `flat_figure_test.rs:240`; `flat_layers_oracle_test.rs:122-499`). La UI usa β 1,2 por defecto (rango 1,05..=1,48, `client/src/generators_ui.rs:69,132`): el Miura que genera el usuario por defecto NO pliega. DECISIÓN DEL USUARIO, alternativas: (A) aplicar el `ceil` y migrar el fixture «mal asignado» a un constructor explícito en los tests; (B) limitar el rango de β de la UI a ≤ 1,10 o cambiar el valor por defecto; (C) dejarlo como está.
- Hu Tao `NotFlat {asignación: 1}` es REAL: v499 (443, 276,875) = nodo (16, 10), cuatro valles, sectores 90/45/90/135 (error de autor conocido desde 2026-11-17); `diagnose_flat` sobre el archivo importado da 1 hallazgo Big-Little-Big. Ni el Miura ni Hu Tao tienen roles estructurales: en producción van por `MvAssignJob`.

### Paso 2 — `SAT_SLICE` (`0371d15`)
`comparar_rebanadas_del_sat` (`#[ignore]`, 45 s): 1 000 frente a 100 sobre 39 casos (roles, receta, libres, bisagras). La CLASE de veredicto es la misma en todos; el resultado ENTERO cambia en 2: dragón receta con 3 tramos (`Assigned` M 163 / V 169 / 85 sin plegar con 1 000, M 168 / V 174 / 75 con 100) y Hu Tao por bisagras (`Global(PinnedVertices)` en otros vértices, p. ej. [756, 757, 790, 822] con 100). Determinista. Por la condición de la decisión 3, NO se cambia: `SAT_SLICE` sigue en 1 000. La calibración pasa a usar el Miura β 0,9.

### Paso 3 — 11.1: el ajuste por extremos (`7a34937`)
- `engine/src/proposals.rs`: `snap_proposal` reescrito. TRAZOS = rectas máximas de pliegues colineales con la misma asignación y el mismo rol (`STROKE_ANGLE_TOLERANCE` 1e-9). Se llevan al punto de rejilla más cercano los extremos de los trazos y las esquinas del papel (todo o nada a ≤ 0,15 celdas); los cruces se RECALCULAN (intersección de los dos trazos ajustados, o el mismo parámetro sobre el único que pasa); cada trazo se parte en sus vértices interiores que ya son puntos de rejilla (si no, tres rectas concurrentes dan a `planar` solapes de 1e-10: `ConflictingOverlap` medido en el dragón en (28, 32)); un trazo que colapsa a un punto (muñón) desaparece; se rechaza si un trazo cae ENCIMA de otro o si el ajustado tiene más vértices o pliegues que la entrada. Defectos [Kawasaki, Maekawa con M/V fijada, impares]: ninguno sube y el total baja. Celda cuadrada (la media) si el desvío sobre el papel es ≤ 0,1 × el movimiento permitido (`SQUARE_CELL_NOISE`).
- `ProposalJob` trabaja sobre el ajustado (re-planarizado: índices distintos) y devuelve las propuestas en índices de la ENTRADA (`PromoteReference` por el pliegue de origen; `NotFound` por el vértice más cercano).
- `editor-core/src/proposals.rs::apply_snap`: borra el trazo cuyos extremos caen en el mismo punto (muñón) y mueve el papel con sus esquinas ANTES de mover los trazos (`set_element_endpoints` recorta al papel); `moved_paper` conserva cuadrado/rectángulo.
- `editor-core/src/grid_inference.rs`: el caso (6b) de la distancia euclídea pasa de 0,08 a 0,12 celdas por eje (0,113 ya cabe en 0,15); el doc de `outliers` dice que es informativo.
- MEDIDO por el camino REAL (`propose`): el dragón recibe el ajuste (325 movimientos, máximo 1,097 pt contando los cruces recalculados, Kawasaki 139 → 4) y promover los dos grises (completación mínima de 4 tramos); grulla, Bookman, GenericMan16, Hu Tao, Miura 3×3/4×4 y waterbomb 3/4: CERO ofertas (se aserta en `calibrar_ajuste_a_rejilla`). Hu Tao: completación `NotFound [499]`.

### Paso 4 — 11.3 a 11.8
- 11.3 `dragon_de_punta_a_punta` (`#[ignore]`): aceptando TODO (ajuste primero, luego los dos grises) por `ProposalSet::accept`: 421 → 419 elementos (2 muñones), nada nuevo sin marcar «calculado», cada trazo del autor a ≤ 0,15 celdas de donde estaba; `assign_plan` + `InterpretJob` ⇒ `Assigned` (M 128, V 137, 148 sin plegar, 1 vuelta) y `diagnose_flat` sobre la asignación: 0 vértices rotos. ADAPTADO a lo medido: NO hay «3 completaciones» (eran la receta de noviembre hecha a mano): la completación mínima de 4 tramos sale entera de los grises. Destapó un BUG: tras aceptarlo todo el editor volvía a ofrecer promover los grises ya promovidos (`proposal_input` pasaba una `Reference` ya trazo con su rol `Reference`: fuera del patrón y promovible). Arreglo `b3f50dd`: entra con el dominio de una promovida (el de `Hinge`, igualdad asertada).
- 11.4 `dragon_sin_aceptar_informe` (`#[ignore]`): `NotFlat` {Kawasaki ≤ 0,1°: 98, > 0,1°: 13, impar: 4} = 115 vértices localizados. De los 10 impares del dibujo, 8 se señalan (4 por grado impar, 4 por Kawasaki: con una bisagra sin plegar quedan pares pero no cumplen Kawasaki); los 34 defectos NO señalados (2 impares, 32 Kawasaki) se arreglan sin plegar alguna bisagra opcional: se aserta que todos tienen una. El documento no cambia (ni el cálculo ni las propuestas). La spec decía «localiza los 10 impares»: lo honesto es que localiza lo que no pliega con NINGUNA elección.
- 11.5 `dragon_contornos_paridad_265` (`#[ignore]`, SIN marcar): 143 trazos de contorno importados; tras aceptar, 264/264 pliegues de contorno con la MISMA P (la spec contaba 265 antes del ajuste: uno de los dos muñones era de contorno). El documento asignado pliega TAL CUAL; «Invertir todo» invierte los 142 trazos de contorno; recalculado por roles sigue `Assigned`, pero la M/V TAL CUAL tras invertir NO pliega (136 vértices `NotFlat` por asignación: crestas y bisagras conservan su M/V). DECISIÓN DEL USUARIO: (A) «Invertir todo» invierte TODO lo plegado (el espejo, que siempre pliega) y no solo los contornos; (B) tras invertir, recalcular por roles automáticamente; (C) dejarlo (la M/V vuelve a ser coherente al pulsar «Calcular»).
- 11.6 `no_regresion_generados` (CI normal: Miura β 0,9 3×3/4×4, waterbomb 3/4) y `no_regresion_corpus` (`#[ignore]`: grulla, Bookman, GenericMan16): cero propuestas, sin roles estructurales, ningún vértice roto por sí solo, `MvAssignJob` conservando ⇒ `NothingFree`, la M/V tal cual tiene capas (misma asignación) y el documento queda IDÉNTICO bit a bit (el 3D no puede cambiar: más fuerte que la tolerancia de la spec).
- 11.7 `hu_tao_veredicto` (`#[ignore]`): por el camino real (sin roles: asignador de siempre, libres SOLO los 4 pliegues de v499, el criterio de `free_mask`): `Unsatisfiable(Constraint(TacoTortilla, caras [0, 1, 2]))` en 0,0 s; la M/V real intacta.
- 11.8 `residuo_117_vertices_explicado` (`figure-protocol/tests/assign_test.rs`, donde se escribe el texto): un Kawasaki con residuo ≤ `KAWASAKI_NOISE_DEGREES` (0,1°) se explica como ruido del dibujo que cierra el ajuste a la rejilla si se acepta; uno de 40° conserva su texto (`c0deeb4`).

### Evidencia TDD (RED / GREEN / mutación)
| Tarea | RED | Mutantes |
|---|---|---|
| 11.0b | caracterización (verde a la primera: el camino por roles no tenía defecto) | 3/3 cazados |
| 11.1 motor | RED real: (A) muñón `proposals: []`, `NotFound [4, 5, 7]`; el dragón por el editor `ajuste None` | 9 cazados (topología `!=`, celda cuadrada, traducción de `PromoteReference`, solape, cuenta de vértices/pliegues, regla por componente (tras añadir el caso E), regla de la suma, traducción de `NotFound` (tras el caso G), Maekawa (tras el caso F)); 1 equivalente (`.clone()`) |
| 11.1 dragón | RED real (`ConflictingOverlap` en (28, 32)) | partir en puntos de rejilla: cazado por `calibrar_ajuste_a_rejilla`; el «clavado» de cruces sobrevivía (redundante) y se QUITÓ |
| 11.1 editor | RED real (`DoesNotPlanarize`: el extremo recortado al papel viejo) | papel movido: cazado; `moved_paper` 3/3 (clase rectángulo, cuadrado, anclaje); borrar el muñón: EQUIVALENTE (`split_crease` ya salta las piezas degeneradas; se deja explícito) |
| 11.3 (bug) | RED real (`[PromoteReference {creases: [14]}]` tras promover) | 2/2 |
| 11.4 | caracterización | 2/2 (motivo de grado impar, residuo de Kawasaki) |
| 11.6 | caracterización | 2 cazados (regla de la suma `>`, generador Miura con `floor`); 1 equivalente (columna + 1: volteo global) |
| 11.8 | RED real (texto sin explicación) | 2/2 (umbral 0,05 y 90) |

### Verificación (2026-12-08)
- `cargo test --workspace --exclude client --profile ci`: 1 653 pasan, 0 fallan, 81 ignorados (119 binarios).
- `cargo test -p client --profile ci`: 1 748 pasan, 0 fallan, 12 ignorados.
- `cargo check -p client --target wasm32-unknown-unknown --profile ci`: limpio.
- `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --profile ci -- -D warnings`: limpios.
- `formats/tests/calibracion_test.rs -- --ignored` con `ORIGAMI_FIXTURES` y `CRANE_FOLD`: los 8 verdes (57 s).
- Mutantes del lote: 22 cazados (11.1: 14; arreglo de la promovida: 2; 11.4: 2; 11.6: 2; 11.8: 2), más los 3 de la 11.0b y los 4 del arreglo revertido del generador; 3 equivalentes declarados (`.clone()`, borrar el muñón, columna + 1 del Miura) y 1 superviviente resuelto QUITANDO el código redundante (el clavado de cruces).

### Decisiones tomadas (no estaban escritas)
- La promovida entra a las propuestas con el dominio de `Hinge` (`crease_domain(Hinge, _) == crease_domain(Reference, true)`, asertado): el motor no cambia (su contrato «`Reference` + M/V = gris» se conserva, lo usa `promover_referencia_solo_en_propuesta`).
- 11.8 vive en `figure-protocol` (el texto del informe está ahí); el umbral es una constante pública nueva, `KAWASAKI_NOISE_DEGREES`.
- 11.6 compara el documento bit a bit en vez del 3D con tolerancia: si el documento es idéntico, el 3D también.
- Los tests del dragón y del corpus viven en `formats/tests/calibracion_test.rs` (necesitan el import).

### Pendiente
- 10.6: la prueba MANUAL web (no autorizada).
- 11.2: la medición WEB (requiere permiso para abrir el navegador); `SAT_SLICE` se queda en 1 000.
- 11.5: decidir qué significa «sigue plegando» tras «Invertir todo».
- Generador Miura β > 1,107 (11.0b): decidir A/B/C.

### Riesgos
- El ajuste por extremos depende de la tolerancia angular 1e-9 para encadenar trazos: un trazo partido por un codo de ruido > 1e-9 rad se ajusta como dos (sus extremos van a la rejilla igual; medido sin efecto en el corpus).
- Partir los trazos en los puntos de rejilla solo lo caza un test `#[ignore]` (el dragón): no hay fixture sintético que reproduzca el `ConflictingOverlap` de tres rectas concurrentes.
- `SAT_SLICE` = 1 000 sigue rompiendo el fotograma en patrones grandes (324 ms nativos en Hu Tao).
- El Miura por defecto de la UI (β 1,2) no pliega mientras no se decida el generador.

## Decisiones tras el lote 11 (2026-12-08) — 11.0c y 11.5 HECHAS; `SAT_SLICE` = 100 (11.2 sigue sin marcar)

Modo: Strict TDD. Mismo worktree y rama; HEAD de partida `b6b451e`. Decisiones del usuario (2026-12-08): (1) arreglar el generador de Miura (`ceil`) y migrar el ejemplo «mal asignado» a un constructor explícito; (2) «Invertir todo» = el espejo exacto; (3) `SAT_SLICE` 1 000 → 100 si la solución nueva del dragón pliega.

### 1 — 11.0c: el Miura pliega con todo β (`a40a871`)
- `editor-core/src/generators.rs::reassign_for_flat_foldability`: `columna = (x_min / fila − 1e-9).ceil()` (antes `round`). Un pliegue que arranca en una fila desplazada (x = j + s, s = cot β > 0) cae SIEMPRE en la columna siguiente a la de su vecino sin desplazar (x = j); con `round` solo si s ≥ 0,5 (β < ~1,107). La guardia −1e-9 es para el x = j con ruido por ENCIMA (escala 0,72 con 4 columnas: medido, 144 casos rotos sin ella en un barrido de escalas 0,60-1,80).
- RED real: `miura_folds_over_the_whole_dialog_beta_range` (β en `BETA_BASE_RANGE` en 45 pasos × tamaños 2..=4 × ρ {0,35; 0,8; 1,30} × escala {0,6; 0,72; 1,0; 1,8}: falló en 2×2 β 1,117); `el_miura_bien_asignado_pasa_por_roles_sin_tocar_su_mv` con β 1,2 (falló: «miura 3×3 β 1.2: ningún vértice roto»); cliente `el_miura_por_defecto_del_dialogo_pliega` (`GenParams::default()`: 3×2, β 1,2). `no_regresion_generados` (CI normal) incluye ahora β 1,2.
- Constructor del «mal asignado»: `editor-core/tests/support/miura_mal_asignado.rs` (la geometría del generador + la regla vieja por `round`, explícita), compartido entre crates con `#[path]` (solo depende de `engine`). COMPROBADO antes de migrar: para (4, 4, 1,2, 0,8, 1,0), (4, 4, 1,2, 0,6, 0,5) y (3, 3, 1,2, 0,8, 1,0) el CP es IDÉNTICO en JSON byte a byte al del generador viejo (volcado antes del arreglo, comparado después), así que cada test migrado comprueba exactamente lo mismo; ninguna aserción cambió.
- Tests migrados (11 usos en 7 archivos): `figure-protocol/tests/protocol_test.rs::un_miura_mal_asignado_es_unsatisfiable_con_poligonos_de_caras_del_cp_convexificado`; `formats/tests/flat_baseline_test.rs::generated()` (el caso `miura_4x4_beta12`, que usan los tests de la línea base: veredicto `NotFlat`, culpables, violaciones locales…); `formats/tests/flat_figure_job_test.rs::cada_fallo_tiene_su_variante_y_nunca_hay_figura`; `formats/tests/flat_figure_test.rs::el_miura_mal_asignado_no_da_figura`; `formats/tests/flat_layers_oracle_test.rs::{el_miura_con_beta_12_tiene_la_misma_estructura_con_otro_eps, los_demas_patrones_generados_coinciden_con_flat_folder, la_preparacion_de_los_generados_coincide_con_flat_folder, la_explicacion_de_flat_folder_en_miura_beta_12_no_basta_y_la_cara_5_si, la_busqueda_y_el_primer_estado_de_los_generados_coinciden_con_flat_folder}`; `formats/tests/flat_portability_report_test.rs::generated()` (`miura_4x4_beta12`); `editor-core/tests/miura_por_roles_test.rs::el_miura_mal_asignado_sale_not_flat_por_asignacion_donde_lo_dice_el_validador`.
- Huellas y fixtures: NINGUNO cambió. Los presets (`client/src/presets.rs`, Domo β 1,2) y los candidatos (`client/src/candidates.rs`) usan `data::grammar::expand`, no el generador del editor (la gramática no se tocó); todo el cliente (PNG de proyectos, pistas, capas, apariencia) y `wasm_fixtures_test` usan β 0,9, donde `round` y `ceil` coinciden; los `.json`/`.origami` del repo no contienen Miuras generados. La calibración sigue con β 0,9 (sus cifras medidas no se mueven).
- Mutantes: `round` (cazado: barrido, roles y cliente), sin guardia (sobrevivía con escalas 0,6/1,0/1,8: se añadió 0,72 y queda cazado), el constructor con la regla nueva (cazado: `protocol_test` y `miura_por_roles_test`), el generador con `round` frente al test del diálogo (cazado). EQUIVALENTE: `floor` con guardia (resta 1 a TODAS las columnas: volteo global, el espejo, que también pliega).

### 2 — 11.5: «Invertir todo» es el espejo (`3a9b5ff`)
- `EditorDocument::invert_all` invierte todo trazo `Crease` con M/V cuyo `fold` no es `Unfolded` (contornos, crestas, bisagras plegadas, `MvReal`, marcadores `Unassigned`: su M/V entra al CP igual que la de un asignado, y dejarlos rompería el espejo). Lo «sin plegar», los cortes y las referencias no cambian. Todo o nada con capas bloqueadas (ahora cualquier pliegue, no solo un contorno, lo bloquea), un solo deshacer, sin recalcular. Nuevo `invertible_folds()` (fuente única de qué se invierte; lo usa el cliente).
- RED real: `invertir_todo_es_el_espejo_y_sigue_plegando` (Miura β 1,2 con la mitad de sus trazos como contornos: invertir solo contornos daba `CrimpStuck` en 4 vértices); `invertir_todo_una_mutacion` (6 pliegues, no 3; la bisagra «sin plegar», el corte y la referencia intactos); `invertir_todo_con_capa_bloqueada_no_toca_nada` (una `MvReal` bloqueada también impide).
- Dragón (`dragon_contornos_paridad_265`, `#[ignore]`): tras aceptar ajuste y grises y asignar, «Invertir todo» invierte 401 trazos; mismos ids, roles, estados y extremos, solo M↔V en lo plegado; `diagnose_flat` 0 vértices rotos; pliega TAL CUAL (`Assigned` con la M/V fijada); 264/264 contornos con la polaridad CONTRARIA (`{true: 264}` → `{false: 264}`).
- Cliente (`mv_assign_ui.rs`): DECISIÓN: el botón se muestra si `invertible_folds() > 0`, con roles o sin ellos (un patrón de M/V reales también se puede dar la vuelta); antes, solo con contornos y dentro de la sección de roles. Mensajes: «Invertidos N pliegues: el espejo exacto…», «No hay montes ni valles que invertir.», «Hay pliegues en una capa bloqueada…». `ver_roles_e_invertir_todo` actualizado: la cresta también se invierte («3 pliegues»), el Miura de M/V reales y el papel de crestas+bisagra MUESTRAN el botón, y un papel con solo una bisagra «sin plegar» y un corte NO.
- Spec `crease-roles` («invertir todo») actualizada: el espejo de todos los montes y valles plegados.
- Mutantes (7 cazados): solo contornos (unitarios y dragón), sin la guardia de «sin plegar», sin el bloqueo de capa, sin invertir los valles, botón siempre visible, botón solo con roles.

### 3 — `SAT_SLICE` = 100 (`2a93b63`)
- `engine/src/assignment/job.rs`: `SAT_SLICE` 1 000 → 100 (lo usan `InterpretJob` y `ProposalJob`; igual en escritorio y web).
- VERIFICADO antes de aceptarlo: `comparar_rebanadas_del_sat` (ahora 1 000 frente a `SAT_SLICE`) comprueba TODA solución `Assigned` con las dos rebanadas: 0 vértices rotos con `diagnose_flat` y orden de capas (la M/V fijada entera como `MvReal` vuelve a dar `Assigned`). El dragón con la receta de 3 tramos con 100 (M 168 / V 174 / 75 sin plegar) PLIEGA. Distintos: exactamente `["dragon receta, 3 tramos true: InterpretJob", "hutao bisagras: InterpretJob"]` (se aserta); la clase de veredicto, igual en los 39.
- Ningún test del workspace fijaba cifras dependientes de la rebanada: la batería completa pasa sin cambios (los 8 `#[ignore]` de calibración, incluidos `dragon_de_punta_a_punta` y `hu_tao_veredicto`, también).

### Evidencia TDD
| Tarea | RED | Mutantes |
|---|---|---|
| 11.0c | RED real (barrido, roles β 1,2, diálogo por defecto) | 4 cazados (1 tras añadir la escala 0,72); 1 equivalente (`floor`: volteo global) |
| 11.5 | RED real (`CrimpStuck` en el espejo; 3 ≠ 6; `Ok(0)` con capa bloqueada) | 7 cazados |
| `SAT_SLICE` | caracterización (verificación de que lo resuelto pliega) | — |

### Verificación (2026-12-08)
- `cargo test --workspace --exclude client --profile ci`: 1 655 pasan, 0 fallan, 81 ignorados.
- `cargo test -p client --profile ci`: 1 749 pasan, 0 fallan, 12 ignorados.
- `cargo check -p client --target wasm32-unknown-unknown --profile ci`, `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --profile ci -- -D warnings`: limpios.
- `formats/tests/calibracion_test.rs -- --ignored` con `ORIGAMI_FIXTURES`: los 8 verdes (32 s).

### Pendiente
- 10.6: la prueba MANUAL web.
- 11.2: la medición WEB de `SAT_SLICE` = 100 (el orquestador, con permiso del usuario).

### Riesgos
- El generador de Miura ya no emite la misma M/V que antes para β > ~1,107: un `.origami` guardado con un Miura generado antes conserva la suya (el documento guarda trazos, no parámetros); solo los generados de nuevo cambian.
- «Invertir todo» invierte también los marcadores `Unassigned` (su M/V entra al CP igual); si algún día esos marcadores dejaran de entrar al CP, habría que revisar el criterio de `invertible`.
- Con `SAT_SLICE` = 100 la solución concreta de patrones grandes puede diferir de la de antes (otra solución válida); determinista y la misma en escritorio y web.

## Medición WEB del SAT (2026-12-08) — 11.2 HECHA

### Método
- Arnés TEMPORAL fuera del repo: `C:\Users\sergi\AppData\Local\Temp\claude\s\778550685012\scratchpad\medir-sat-web\` (cdylib con `engine` por ruta, `wasm-bindgen =0.2.126`, `js-sys` 0.3.103, el `Cargo.lock` del worktree, `[profile.ci]` igual al del workspace). Un binario nativo (`dump`, copia del test de calibración) construye los MISMOS 18 casos (dragón con la receta, con y sin 3 tramos; grulla, Bookman, GenericMan16, Hu Tao libre y como bisagras; Miura 3x3/4x4; waterbomb 3/4) y los vuelca a `casos.json` (serde, `float_roundtrip`); el wasm los embebe con `include_bytes!` y repite el `descenso` de `medir_sat_conflictos_reales` con `performance.now()`.
- Compilado con `CARGO_TARGET_DIR=F:\cargo-target\origami-medir-web`, `--target wasm32-unknown-unknown --profile ci`; ligaduras con el `wasm-bindgen.exe` 0.2.126 de Trunk, `--target nodejs`; ejecutado con Node v24 (V8). Mediana de 3 pasadas por caso. El mismo código en nativo (`nativo.exe`, `Instant`) reproduce el test oficial (mismos conflictos y llamadas; µs/conflicto dentro del 3 %), así que la comparación es limpia.
- Sin cambiar el repo: constantes `SAT_SLICE` 100, `SAT_CONFLICT_CAP` 100 000, `MAX_ROUNDS` 64.

### Resultados (µs por conflicto; peor rebanada en ms)
| caso | conflictos (100) | nativo µs | WEB µs | peor 100 nat / WEB | peor 1000 nat / WEB |
|---|---|---|---|---|---|
| dragón receta, 3 tramos | 4 080 | 39,2 | 46,4 | 6,1 / 7,0 | 40,5 / 48,1 |
| dragón receta, sin tramos | 3 930 | 33,0 | 39,6 | 4,7 / 5,9 | 33,6 / 40,3 |
| grulla libre | 1 371 | 13,5 | 15,7 | 1,6 / 1,8 | 5,6 / 6,8 |
| grulla bisagras | 501 | 23,3 | 32,2 | 1,9 / 2,9 | 5,9 / 8,1 |
| Bookman libre (tope) | 100 051 | 58,5 | 69,8 | 28,5 / 30,7 | 83,2 / 100,0 |
| Bookman bisagras | 2 294 | 50,2 | 64,0 | 8,9 / 8,7 | 36,5 / 46,2 |
| GenericMan16 libre (tope) | 100 098 | 118,1 | 143,3 | 50,8 / 56,8 | 200,5 / 236,3 |
| GenericMan16 bisagras | 214 | 18,4 | 21,9 | 2,1 / 2,5 | 3,9 / 4,8 |
| Hu Tao libre (tope) | 100 017 | 97,9 | 119,7 | 68,7 / 40,0 | 143,3 / 169,6 |
| Hu Tao bisagras | 11 422 | 250,7 | 323,5 | 89,5 / 97,1 | 45,1 / 42,2 (1 166 conflictos) |
| waterbomb 3 libre | 1 828 | 15,3 | 18,1 | 2,3 / 2,7 | 12,9 / 14,9 |
| waterbomb 3 bisagras | 1 173 | 39,3 | 52,7 | 5,6 / 8,5 | 14,1 / 16,8 |
| waterbomb 4 libre | 28 856 | 21,9 | 25,8 | 4,2 / 4,6 | 27,2 / 32,8 |
| waterbomb 4 bisagras | 18 | 112,6 | 143,9 | 0,9 / 1,0 | 0,9 / 1,0 |
| Miura 3x3 / 4x4 (libre y bisagras) | 3-29 | 9-18 | 8-24 | <0,1 | <0,1 |

Tiempo total con el tope de 100 000 conflictos (`TooExpensive`): Bookman 5,9 s nativo / 7,0 s web; Hu Tao 9,8 / 12,0 s; GenericMan16 11,8 / 14,3 s.

### Conclusión
- Razón web/nativo: 1,15-1,3× (mediana ~1,2×). Wasm no es «2-3× más lento», como preveía la propuesta: la propagación de BatSat es cálculo entero y de memoria, y V8 la compila bien.
- `SAT_SLICE` 100: la peor rebanada del dragón en web es 7,0 ms (cabe en 16 ms; con 1 000, 48 ms). En Hu Tao, GenericMan16 y Bookman la peor rebanada de 100 sigue siendo de 31 a 97 ms (con 1 000, de 100 a 236 ms) porque es el coste de re-propagar las asunciones, no del número de conflictos; ya ocurría en nativo y se aceptó.
- `SAT_CONFLICT_CAP` 100 000 y `MAX_ROUNDS` 64: sin cambios; el peor caso web (`TooExpensive`) tarda 7-14 s, en rebanadas. La alternativa de 50 000 sigue anotada y no hace falta.
- Las tres constantes valen tal cual y son iguales en escritorio y web: 11.2 marcada.

### Riesgos
- Node/V8 no es Chrome: el worker del navegador tiene su propio planificador; la razón podría variar unos puntos, no un orden de magnitud.
- Medido con `--profile ci` (con `debug-assertions`); el build web real de Trunk puede ir algo más rápido.
- 3 repeticiones por caso: la dispersión no se ha medido; diferencias de menos de ~10 % no son significativas.

## Arreglos tras la prueba manual web

Fecha 2026-12-08. El usuario importó el PDF del dragón de Lang en la web (el código es el mismo que el escritorio) y siguió el flujo bueno: «Calcular montes y valles» → NotFlat + propuestas → aceptarlas → recalcular → «Asignados 265 pliegues: 128 montes, 137 valles» → 3D. Se confundió por cuatro cosas, arregladas en la tarea 10.8 (commits `0b37374` y `22f3e0f`, rama `feat/asignacion-automatica-y-reparacion`). La 10.6 sigue abierta.

### TDD Cycle Evidence

| Arreglo | RED | GREEN | REFACTOR |
|---|---|---|---|
| 10.8c huecos de espacios | `text_guards::ningun_texto_…` falla listando 15 literales (+ falsos positivos de relleno final, afinados antes del RED real) | corregidos los 15 literales | `is_multiple_of` (clippy) |
| 10.8a calcular tras la última | `al_aceptar_la_ultima_…` y `aceptar_propuesta_una_entrada_de_historia` (4 entradas) fallan | `accept_proposal` pide `request(false)` si no quedan propuestas | mensaje en `accepted_text(a, remaining)` |
| 10.8d gris promovida | `una_gris_promovida_deja_de_contarse_…` falla («1 referencia gris») | `role_summary` separa `Reference` de referencia y de pliegue promovido | — |
| 10.8b 3D sin M/V | RED de compilación/borde: el test se escribió junto a `pattern_error_ui`; su RED se probó por mutación M3 | `pattern_error_ui` + `doc_looks_unassigned` | `concat!` para los textos |

### Mutantes (los 7 cazados; el fuente se restauró tras cada uno)

| Mutante | Tests que caen |
|---|---|
| M1 no recalcula al aceptar la última | `al_aceptar_la_ultima_…`, `aceptar_propuesta_una_entrada_de_historia` |
| M1b recalcula con propuestas pendientes | `al_aceptar_la_ultima_…` |
| M2 la gris promovida cuenta como referencia gris | `una_gris_promovida_…` |
| M3 el panel 3D lista errores sin montes y valles | `sin_montes_y_valles_el_panel_lo_dice_…` |
| M4 la detección siempre falsa | `el_aviso_de_sin_montes_y_valles_sale_de_la_deteccion_…` |
| M5 hueco de espacios en `pending_note` | `los_textos_del_panel_no_llevan_huecos…`, `text_guards::…` |
| M6 el mensaje no distingue cuántas quedan | `al_aceptar_la_ultima_…` |

### Decisiones y hallazgos
- Deshacer tras el cálculo automático: el cálculo es OTRA entrada de la historia (no se fusiona con la aceptación). Ctrl+Z quita solo la asignación y deja el documento tal como estaba tras aceptar la última propuesta (estado limpio: sin propuestas vivas, atadas a la huella vieja); otro Ctrl+Z deshace la propuesta. Fusionar ambas habría ocultado qué se aceptó y qué se calculó.
- Una propuesta que no se acepta (patrón cambiado, capa bloqueada) no dispara el cálculo.
- 3D sin montes y valles: se muestra solo el mensaje guía (no los errores impares/Kawasaki), porque con otra asignación pueden cambiar; la detección es la del panel 2D (`looks_unassigned`), calculada también desde la vista 3D.
- Causa de la cuenta «2 referencias grises» obsoleta: `promote_reference` deja el pliegue con `CreaseRole::Reference` (para que el motor lo trate como referencia promovida) y `role_summary` contaba por rol, no por tipo de elemento. No era una caché ni el informe de import.
- `cargo fmt` reúne las continuaciones `\` de literales nuevos y reintroduce los huecos (probablemente el origen del defecto en el código antiguo): en código nuevo se usa `concat!`.
- Los 15 literales eran del cliente entero, no solo del panel; la ayuda (`ui_panel.rs`), los `println!` de medición y `packaging_guards` alinean columnas a propósito y están fuera de la guardia.

