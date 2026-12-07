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
