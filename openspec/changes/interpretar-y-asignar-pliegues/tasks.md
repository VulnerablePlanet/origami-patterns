# Tasks: Interpretar el patrón y asignar montes y valles

Reescrito el 2026-11-18 sobre proposal (decisiones 1-13), design y las cinco specs.

## Convenciones

- **STRICT TDD**: cada tarea de código es RED (test que falla por la razón correcta) → GREEN (lo mínimo) → REFACTOR (limpiar con el test en verde). Nunca `cargo build`.
- **Comando de test** (se completa con el crate y el filtro de cada tarea):
  `CARGO_PROFILE_TEST_DEBUG=0 cargo test -p <crate> --profile ci -j 2 <filtro>`
  Las tareas indican `[crate · filtro]`. Si el test es de integración: `--test <archivo> <filtro>`.
- **Corpus de terceros** (dragón, Hu Tao, grulla, Bookman, GenericMan16): SIEMPRE `#[ignore]` + variable `ORIGAMI_FIXTURES`; se ejecutan con `-- --ignored`. Nunca en CI.
- **Cierre de CADA lote**: `cargo fmt --all -- --check`, `cargo clippy --workspace -- -D warnings`, `cargo check --target wasm32-unknown-unknown -p client`, tests del lote en verde, y commit convencional en español, SIN atribución de IA ni `Co-Authored-By`. El push con `-o ci.skip` lo hace el orquestador.
- Tests de física/3D: se comparan con TOLERANCIA medida, nunca bit a bit (la física no es portable entre plataformas).
- Fuera de alcance: edición manual de «sin plegar» y del rol; reparar rompiendo, fundiendo o moviendo.

## PRERREQUISITOS — BLOQUEANTES (ningún lote de código empieza hasta cerrar P1-P3)

### P1 — `feat/estado-plano-con-capas` integrada en `staging`
- [x] P1.1 (!39, 12e7923) Integrar la rama en `staging` resolviendo los conflictos de `client/src/file_io.rs` y `client/src/app.rs`. Hecho: compila; `cargo test -p client` verde.
- [x] P1.2 (!40, b5da74d; probado por mutación) RED/GREEN `[formats · nota_no_mv_sin_mensaje]` en `formats/src/importers.rs`: añadir el brazo de `PdfNote::AssignmentNotMountainValley` (el `match` es exhaustivo; hoy no compila al unir). Decisión 4: la nota NO produce mensaje. Hecho: el test asserta cero mensajes para esa nota.
- [x] P1.3 (!40, b5da74d; probado por mutación) RED/GREEN `[client · aviso_unico_de_asignacion]` en `client/src/file_io.rs`: queda SOLO `avisos_de_asignacion`, con texto que apunta a «Calcular montes y valles». Hecho: importar colores no M/V emite 1 aviso.
- [x] P1.4 (CI de !39 verde, 8/8 jobs; local: 1518 + 1142 tests) CI completo verde: fmt, clippy `-D warnings` workspace, `cargo test --workspace --exclude client --profile ci`, `cargo test -p client`, wasm check.
- [x] P1.5 (usuario, 2026-11-22, staging b5da74d: «todo funciona») Prueba MANUAL web del worker de la figura (build web, importar, calcular, plegar) con checklist anotada en `apply-progress.md`.
- [x] P1.6 (!39 fusionado en staging: 26dc51c) MR a `staging` aprobado por el usuario y mergeado. Hecho: `staging` contiene `engine::mv_assign`, `flat_layers`, `assign_apply`, protocolo 6.

### P2 — rebase del cambio
- [x] P2.1 (rebase sobre staging 26dc51c: 3b98408) Rebasar `feat/asignacion-automatica-y-reparacion` sobre `staging` ya con estado-plano, conservando el lote 0 y SIN perder los cambios sin commitear del usuario (`docs/adr/`, `engine/src/flat_fold.rs`: guardarlos con `git stash`, nunca descartarlos). Hecho: `[engine · sat_asunciones]` verde y wasm check verde.

### P3 — `assignment_foldable`
- [x] P3.1 (3b98408 tras el rebase; `assignment_star` queda para L1, sin commitear) RED `[engine · assignment_foldable_igual_al_conteo]` en `engine/src/flat_fold.rs`: Miura/waterbomb coinciden con `count_flat_foldable_assignments`. GREEN: commitear la función del usuario (si la entrega) o reimplementarla `pub(crate) fn assignment_foldable(sectors, mountain_mask, tol)` sin cambiar el conteo. REFACTOR. Hecho: test verde; commit `feat(engine): assignment_foldable por vértice`.

> PARADA P: el usuario confirma P1-P3 cerrados antes de seguir. — SUPERADA el 2026-11-22.

## Lote 0 — Spike BatSat/wasm — HECHO (ver `apply-progress.md`)
- [x] 0.1 `engine/Cargo.toml`: `batsat = "0.6"`; wasm check verde.
- [x] 0.2 `engine/src/assignment/sat.rs` + test `sat_asunciones_presupuesto_y_polaridad`.
- [x] 0.3 `#[ignore] spike_medicion_dragon` (nativo release).
- [x] 0.4 Medición wasm (Node/V8, arnés fuera del repo).
- [x] 0.5 `#[ignore] spike_residuo_kawasaki`: dragón 117 vértices en (1e-9, 0,1°].
- [x] 0.6 Criterio de salida: BatSat sirve, plan B no activado.
- [x] 0.7 Cierre: commit `chore(engine): spike BatSat en wasm`.

## Lote 1 — Motor: rol, dominio y tablas locales (`engine`)
- [x] 1.1 (`assignment/role.rs`; mutación: `Default`=`Free` lo caza) RED `[engine · crease_role_serde_ida_y_vuelta]`: todas las variantes de `CreaseRole` (incluida `Contour{parity}`) viajan por serde y `Default` = `MvReal`. GREEN `engine/src/assignment/role.rs`. Hecho: test verde.
- [x] 1.2 (`assignment/domain.rs`, `crease_domain(rol, promoted)`; `Free` = pliega con M/V libre, ver apply-progress; mutación cazada) RED `[engine · dominio_por_rol]`: tabla D3 (Contour `m = P xor parity` con UNA `P`; Ridge/Completion m libre; Hinge y Reference promovida libres con «sin plegar»; MvReal fija; Border sin variable; Reference NO promovida fuera). GREEN `assignment/domain.rs`. Hecho: una aserción por fila de la tabla.
- [x] 1.3 (`structural_mode`; `mv_assign` intacto: `mv_assign_test` 14/14; mutación cazada) RED `[engine · modo_estructural_solo_con_rol_estructural]`: `roles: None` y solo `MvReal`/`Free` ⇒ camino de hoy. GREEN `domain.rs`.
- [x] 1.4 (criterio AJUSTADO por decisión del usuario del 2026-12-07: el predicado coincide SIEMPRE con la tira exacta y con el abanico 2D solo donde `FlatLayerJob` da el mismo veredicto en los tres giros; ver apply-progress «1.4». El defecto del oráculo pasa a la 2.0) RED `[engine · borde_predicado_contra_oraculo]`: `border_assignment_foldable` (crimps + end folds, 1D abierto) coincide con `FlatLayerJob` en tiras (`strip` de `engine/tests/mv_assign_test.rs`) y, con proptest, en abanicos d ≤ 6. GREEN en `engine/src/flat_fold.rs`. Hecho: cero discrepancias.
- [x] 1.5 (`assignment/table.rs`, + `tabla_de_borde_igual_predicado`; 4 mutaciones cazadas) RED `[engine · tabla_interior_igual_assignment_foldable]` y `[engine · tolerancia_unica_local]`: cada tupla permitida ⇒ `assignment_foldable` Ok, prohibida ⇒ no; una sola `LOCAL_ANGLE_TOLERANCE` (1e-6). GREEN `assignment/table.rs`.
- [x] 1.6 (grado efectivo = pliegues con más de un valor local; 2 mutaciones cazadas) RED `[engine · grado_ternario_sobre_10_es_unchecked]`: grado efectivo > `MAX_TERNARY_DEGREE`(10) ⇒ vértice `Unchecked` sin restricción y contado. GREEN.
- [x] 1.7 (`EmptyReason::{OddDegree, Kawasaki{residual}, Assignment}`, `LocalTables::not_flat`; 2 mutaciones cazadas) RED `[engine · tabla_vacia_reporta_impar_y_kawasaki]`: tabla vacía ⇒ `NotFlat`-vértice con motivo (impar/Kawasaki) y residuo. GREEN.
- [x] 1.8 (huella = tipo + BITS de los sectores + valores locales; ≥18 aciertos en rejilla 4×4; mutaciones de la huella cazadas) RED `[engine · cache_por_huella_misma_salida]`: caché por huella de sectores, salida idéntica con caché on/off. GREEN. REFACTOR.
- [x] 1.9 (`TableJob::step`, un vértice por unidad; 2 mutaciones cazadas) RED `[engine · tablas_troceadas_mismo_resultado]`: construir 1 vértice por unidad (el lote 0 midió 25-30 ms wasm de golpe) da las mismas tablas que de una vez. GREEN.
- [x] 1.10 (fmt, clippy workspace y `-p engine --all-targets`, wasm check verdes; `--lib` ci 93 ok / 5 ignored) Cierre del lote 1 (commit `feat(engine): rol, dominio y tablas locales con borde`).

## Lote 2 — Motor: SAT, bucle global con nogoods y veredictos (`engine`)
- [x] 2.0 (ARREGLADA en el overlay, desviación nº 8 de Flat-Folder: la racha del `eps` adaptativo exige el MISMO grafo, que cubra cada línea y que sea plano; causa medida, residuos y riesgos en apply-progress «Lote 2 — 2.0»; `el_oraculo_de_capas_cambia_con_el_giro_y_la_tira_no` pasa a `el_oraculo_de_capas_es_invariante_por_giro_en_abanicos`) INVESTIGACIÓN (decisión del usuario del 2026-12-07, viene de 1.4): `flat_layers`/`FlatLayerJob` NO es invariante por giro. En abanicos de borde da `Solved` FALSO (`[14,7,3,3,9]`×5° V·M·V·V sin girar; `[10,5,5,5,2,2,7]`×5° V·V·V·M·V·V girado 0,37 y 0,47 rad) y `Err(Constraints(MissingVariable{TortillaTortilla}))` con papel cuadrado y en ~0,5 % de abanicos al azar. Es un riesgo de SOLIDEZ del oráculo global de D5. Hipótesis por medir: coincidencias casi exactas de bordes plegados que el overlay no ve con su `eps`. Entregable: causa MEDIDA y arreglo con RED (los casos de `el_oraculo_de_capas_cambia_con_el_giro_y_la_tira_no` deben pasar a dar el veredicto de la tira), o, si no es arreglable dentro del cambio, el alcance acotado y la mitigación documentada.
  > PARADA O: se cierra ANTES de 2.5 (primer veredicto global con roles estructurales); si el arreglo es profundo, el usuario decide. — SUPERADA: arreglo acotado al overlay.
- [x] 2.0b (0fefeaa) RIESGO DE TEST INTERMITENTE EN EL CI (hallado en la 2.6, 2026-12-07; existe ANTES del arreglo `9047a18`, falla igual con el `solver.rs` previo): el proptest `flat_fold::tests::borde_predicado_contra_oraculo_en_abanicos` (1024 casos, semilla nueva en cada ejecución, como en `cargo test --workspace --profile ci`) cae con `restricciones imposibles: MissingVariable` al CONSTRUIR las restricciones (`build_constraints`, antes de propagar). Primer caso: `pesos=[5,4,3,1,1,5], m=0` ⇒ `TacoTaco [2,3,3,4]` (semilla `cc 6b364d4fc7ed5668fd427442fb9f9b5010e8a5cbbd5cd7668000d168446ade63`). FRECUENCIA MEDIDA: 5 de 30 ejecuciones (~17 % de las ejecuciones del CI; ~1 caso de cada 6000), con tres patrones mínimos distintos: `[5,4,3,1,1,5]` → `TacoTaco [2,3,3,4]`, `[3,1,1,3,4,4]` y `[2,1,1,3,2,2,4]` → `TacoTaco [0,1,1,2]`, `[1,5,1,2,1,3]` → `TacoTortilla [1,2,3]`. Todos con `m=0` (todo valle) y sectores contiguos de 1 unidad (5°): rasgos por debajo del `eps` adaptativo del overlay, el residuo declarado de la 2.0 (allí «1 de 24 000 llamadas», aquí visible porque el test lo trata como fallo). Causa no evidente ni arreglo corto: queda ABIERTA. Entregable: causa medida en el overlay y arreglo con RED (los cuatro casos como tests fijos), o acotar el test a que esos casos den `None` (no decide) si se decide que son legítimos.
  > CERRADA (2026-12-07, decisión del usuario «buscar la causa ahora»). Causa MEDIDA en el overlay, no en las restricciones: dos defectos más del `eps` adaptativo que la racha de grafos idénticos no veía (desviación nº 10, amplía la nº 8). (1) Casos 1-3: tres `eps` seguidos dan el MISMO grafo con un punto espurio a ~1 `eps` del vértice del abanico y un segmento corto que lleva 4 pliegues a 10° entre sí (dos de ellos, las aristas de una misma cara ⇒ `TacoTaco` con cara repetida); los extremos lejanos de esas líneas se apartan 0,34 de la recta de las otras (15-125 `eps`) frente a 1e-15 en el grafo bueno. (2) Caso 4: tres `eps` seguidos (`d/1024`..`d/4096`) dan el mismo grafo con dos segmentos que se CRUZAN sin punto (el cruce a 3,5e-4 y 1,3e-3 de los puntos: más que `eps`). Arreglo: un barrido no cierra si un segmento lleva líneas no colineales (`lines_collinear_on_segments`, tol `2·eps`) o si dos segmentos se cruzan por su interior (`segments_cross`, tol `eps/1024`). Frecuencia: proptest con 30 720 casos (≈ 30 ejecuciones del CI) DOS veces, 0 fallos (antes 5 de 30); muestra determinista de 360 000 llamadas: 9 → 0 (5 `MissingVariable` de restricciones, 3 del solver y 1 VEREDICTO FALSO). El residuo de la 2.0 (`[7,4,5,7,3,5,5]` girado 4,4) ahora decide. Ningún dorado cambia. Ver apply-progress «Lote 2 — 2.0b».
- [x] 2.1 MEDICIÓN `#[ignore] medir_dragon_global_con_tope_por_defecto` en `engine/tests/dragon_capas_test.rs` (`-- --ignored`): `MvAssignJob` sobre el dragón con solo los contornos fijados y `work_cap` por defecto (400). La cifra de 0,8 s fue con `work_cap: None`. Anotar veredicto (`Solved`/`TooExpensive`), tiempo y estados en `apply-progress.md`.
  > PARADA M: si sale `TooExpensive`, el usuario decide (subir tope, calibrar o rediseñar) antes de 2.2.
  > Estado: medida, pendiente de decisión del usuario (PARADA M). NO sale `TooExpensive`: el dragón que hay en disco (el FOLD importado y el `project.origami` «dragon») sale `NotFlat` en 1 ms con 0 unidades (149 vértices con Kawasaki/holonomía; con tolerancia 1e-3 aún 34 de holonomía, y ajustado a la rejilla de 22 aún 76 hallazgos). Los 0,8 s de la propuesta eran de un dragón REPARADO a mano (rejilla, gris, 3 tramos que faltan, 42 bisagras «sin plegar», contornos fijados por rol) que no existe aún como fixture: depende de los roles y las propuestas (lotes 3-5). Ver apply-progress «Lote 2 — 2.1».
  > Decisión del usuario 2026-12-07: opción (c) ampliada (sustitutos ahora + dragón obligatorio al final del lote 5). Medida con sustitutos: SALE `TooExpensive` en Bookman con el 10 % fijado (1,2 s) y en Hu Tao todo libre (13,4 s); sigue siendo PARADA M, 2.1 sin marcar ni tarea 5.N añadida hasta que el usuario decida. Cifras en apply-progress «Lote 2 — 2.1 (sustitutos)».
  > CERRADA (decisión del usuario 2026-12-07): se MANTIENE `work_cap` 400 por defecto (determinista); `TooExpensive` es un resultado esperado y honesto en patrones sin roles (la UI ofrece insistir con 4000). Los sustitutos miden el asignador de hoy, no el diseño guiado por roles: el dragón con roles se mide en la 5.8b (PARADA M2). Hallazgo nuevo: el tope en unidades NO acota el tiempo (Hu Tao libre 13,4 s en escritorio con 400) ⇒ tarea 10.6b.
- [x] 2.2 (6bc5505; `SatSolver::unsat_core()` devuelve las asunciones tal cual se pasaron; mutación «sin filtro» cazada, «sin guarda de Unsat» EQUIVALENTE: BatSat limpia el conflicto en cada solve) RED `[engine · sat_unsat_core_localiza_asunciones]`: `unsat_core()` devuelve solo las asunciones responsables. GREEN en `assignment/sat.rs`.
- [x] 2.3 (5d883bc; `assignment/encode.rs`: `encode`, `Encoding`, `CreaseLits`, `Activation`; 5 mutaciones cazadas) RED `[engine · encode_selector_por_tupla_y_paridad_unica]`: una tupla prohibida no satisface; los contornos comparten UNA `P`; literal de activación por vértice. GREEN `assignment/encode.rs`.
- [x] 2.4 (b18d1d8; `assignment/job.rs`: `InterpretJob`, `SatRun`, `InterpretOutcome::{NotFlat, LocallyUnsat, LocalSolution, TooExpensive}`; + `rebanadas_de_sat_no_cambian_el_veredicto_y_el_tope_corta`; 6 mutaciones cazadas) RED `[engine · interpret_job_independiente_del_troceo]`: `InterpretJob::new/step` da el mismo veredicto con `step(1)` y `step(∞)` (SAT_SLICE constante del job). GREEN `assignment/job.rs`.
- [x] 2.5 RED `[engine · interpret_estructural_sintetico_solved]` en `engine/tests/interpret_assign_test.rs`: estructural pequeño `Solved`, la bisagra que debe quedar sin plegar sale `Flat`. GREEN: SAT → `MvAssignJob` con `¬f`→`Flat`.
  > Hecho: `InterpretJob` pasa a la fase GLOBAL (CP' con `¬f`→`Flat`, contornos y `MvReal` fijados, resto libre → `MvAssignJob` sin cambios de contrato); `LocalSolution` se sustituye por `InterpretOutcome::Assigned{assigned, unfolded, unchecked, rounds, layers_checked}` (+ `Unsatisfiable`, `Global(GlobalFailure)`); 6 tests de integración, 8 mutaciones cazadas. Ver apply-progress «Lote 2 — 2.5».
- [x] 2.5b RED `[engine · sin_libres_tambien_se_comprueban_las_capas]` (decisión del usuario 2026-12-07, viene de la 2.5): si CP' no deja ningún pliegue libre, el orden de capas se comprueba igual sobre CP' fijado: si existe orden ⇒ `Assigned` (comprobado); si no ⇒ `Unsatisfiable` con su localización; si el tope se agota ⇒ `TooExpensive{Global}`. Troceado: el mismo veredicto con `step(1)` y `step(∞)`. GREEN en `assignment/job.rs`.
  > Hecho: `MvAssignJob::new_checking` (`pub(crate)`, sin cambiar el contrato público D5) salta el atajo `NothingFree`; `InterpretJob` lo usa sin libres. `layers_checked` ELIMINADO del enum (siempre `true`; sin usos fuera de `engine::assignment`). 3 tests nuevos + 1 adaptado, 4 mutaciones cazadas. Ver apply-progress «Lote 2 — 2.5b».
- [x] 2.6 (9ca4a51, con el arreglo 9047a18) RED `[engine · nogood_es_solido_fuerza_bruta]` en `assignment/nogood.rs`: en tiras y rejillas 3×3 con bisagras, ningún nogood excluye un conjunto que el global resuelve. GREEN: `E` = pliegues que bordean la cara en conflicto o el camino dual más corto; fallback `E` = componente. Hecho: si el test falla, se usa el fallback y se anota.
  > PARADA N (2026-12-07) RESUELTA por decisión del usuario, opción (a): el nogood del diseño no era sólido porque `error_faces` no seguía las variables PENDIENTES del nivel (contraejemplo mínimo: tira 1,1,1,1,1,2 con bisagra en x=1 y cuatro valles ⇒ nogood vacío, `Unsatisfiable` falso). Se arregló la traza (desviación nº 9 de Flat-Folder, `9047a18`; el dorado de Miura β=1,2 pasa a 0,1,4,5 con la medida de que 0,1,4 solas son satisfacibles) y se mantiene la `E` del diseño, SIN fallback. Fuerza bruta: 14 696 instancias, 107 888 elecciones, 7228 conflictos, con el contraejemplo dentro. Mutantes: 4 cazados; M1 (sin camino dual) equivalente en todo lo medido (59 000 tiras al azar de 5-8 paneles más las familias exhaustivas). Ver apply-progress «Lote 2 — 2.6».
- [x] 2.7 (7b77dfb) RED `[engine · crimp_en_borde_nogood_luego_solved]` y `[engine · bisagras_unsat_global_itera]`: el `TacoTortilla` del borde en pequeño y el conjunto de bisagras `Unsatisfiable` global se resuelven iterando. GREEN: bucle `Unsatisfiable{conflict_faces}` → cláusula → otra vuelta.
  > Hecho: bucle de rondas en `InterpretJob` (nogood al MISMO solver; `MAX_ROUNDS = 64` provisional en `InterpretParams::max_rounds`; `Unsat` del SAT tras una vuelta ⇒ `Unsatisfiable` con el último conflicto). Tests con nombre ajustado a lo medido: `bisagras_unsat_global_itera` (rejilla 5×5 paneles 2-1-2, tres bisagras: `Assigned` en la vuelta 2), `crimp_en_borde_sin_salida_es_unsatisfiable_tras_iterar` (tira 2,1,2,1,1,1: en tiras nunca hay «todo plegado choca y otra elección resuelve», así que el crimp del borde sirve para el `Unsatisfiable` real tras iterar) y `vertice_sin_comprobar_que_no_pliega_es_fallo_global` (`GlobalFailure::NotFlat`); los tres con el mismo veredicto con `step(1)` y `step(∞)`. 7 mutantes cazados. Ver apply-progress «Lote 2 — 2.7».
- [x] 2.8 (5f2b217; 4 tests `tope_agotado_es_too_expensive_{local,global,rondas}` y `el_tope_de_rondas_no_se_confunde_con_unsatisfiable`; pasaron en verde a la primera, la rama ya existía; 6 mutantes cazados) RED `[engine · tope_agotado_es_too_expensive]`: `SAT_CONFLICT_CAP`, `MAX_ROUNDS` y `work_cap` ⇒ `TooExpensive{stage,explored}`, NUNCA `Unsatisfiable`; la llamada termina. GREEN.
- [x] 2.9 (5f2b217; `veredictos_interpret_outcome`, un caso por veredicto con su localización incluida la cláusula vacía; verde a la primera, 6 mutantes cazados, 1 superviviente → caso añadido → cazado) RED `[engine · veredictos_interpret_outcome]`: un caso por veredicto (`Assigned`, `NotFlat`, `LocallyUnsat`, `Unsatisfiable`, `TooExpensive`) con su localización. GREEN `InterpretOutcome`.
- [x] 2.10 (4576027; RED de compilación: `InterpretJob::pending_references()` no existía; el mecanismo de propuestas del lote 4 NO se adelanta; 4 mutantes cazados, 1 superviviente → caso añadido → cazado) RED `[engine · referencia_sin_promover_no_participa]`: la `Reference` no se pliega ni cambia de estado y se menciona como propuesta pendiente. GREEN.
- [x] 2.11 (19dd46f; test de integración con Miura 3×3, waterbomb y 3 tiras; verde a la primera; 4 mutantes cazados) RED NO REGRESIÓN `[engine · roles_none_y_mvreal_misma_asignacion]`: Miura 3×3, waterbomb y tiras ⇒ `AssignReport` idéntico con `roles: None` y con todo `MvReal`. GREEN.
- [x] 2.12 Cierre del lote 2 (commit `feat(engine): asignación por roles con SAT local y nogoods globales`).

## Lote 3 — Motor: «sin plegar» en el planarizado y la física (`engine`)
- [x] 3.1 (planar.rs + `check_integrity` del DOCUMENTO en editor-core; brazos mínimos en client/formats; 4 mutantes cazados) RED `[engine · planarize_unfolded_a_flat]` en `engine/src/planar.rs`: `SegmentAssignment::Unfolded` ⇒ `CreaseAssignment::Flat`; `check_integrity` lo rechaza dentro de `ElementKind`. GREEN. Hecho: fold/maekawa/`bar_hinge` lo tratan como no-pliegue.
- [x] 3.2 (VERDE a la primera: |θ| máx Flat = 0 exacto, valle 3,11; NO hace falta forzar `BuildRequest::Physics`; + test con diagonal porque el mutante `is_fold`∋`Flat` sobrevivía con la horizontal; 3 mutantes cazados) RED/medición `[engine · flat_en_bar_hinge_diedro_cero]` en `engine/tests/`: cuadrado con valle x=½ y `Flat` y=½, |θ| ≤ 1e-6 en toda la trayectoria y caras conectadas. GREEN. Si falla: el 3D con bisagras sin plegar fuerza `BuildRequest::Physics`; anotarlo aquí.
- [x] 3.3 Cierre del lote 3 (commit `feat(engine): tramo sin plegar hacia Flat`).

## Lote 4 — Motor: propuestas (`engine::proposals`)
- [x] 4.1 (`8af262f`; `totalizer` propio recortado a min(n, UB+1) + `CountDescent` por asunciones; fuerza bruta en 400 instancias al azar; 5 mutantes cazados) RED `[engine · totalizer_recorta_a_ub_mas_1]` en `assignment/encode.rs` + descenso por asunciones; GREEN totalizer propio.
- [x] 4.2 (`db217e8`; `Lattice` como parámetro, rayos hasta lo PRIMERO que tocan, sin direcciones ocupadas por ningún trazo; 5 mutantes cazados, 1 equivalente) RED `[engine · candidatas_rayos_por_direcciones_de_rejilla]` en `engine/src/proposals.rs`: rayos desde vértices defectuosos hasta el siguiente vértice o borde, 2 niveles. GREEN.
- [x] 4.3 (`ca8fa17`; `ProposalJob`, una propuesta por grupo CONEXO de tramos; 4 mutantes cazados) RED `[engine · completacion_minima_propone_ese_pliegue]`: quitar un pliegue de un plisado ⇒ propone ESE. GREEN (mínimo en nº de tramos).
- [x] 4.4 (`ca8fa17`; la `Reference` entra promovida y con coste SOLO en el patrón aumentado; `InterpretJob` la sigue dejando fuera; 4 mutantes cazados) RED `[engine · promover_referencia_solo_en_propuesta]`: la referencia entra como candidata solo para calcular la propuesta. GREEN.
- [x] 4.5 (`063a293`; `SNAP_MAX_MOVE_CELLS` = 0,1 PROVISIONAL hasta la 11.1; misma topología re-planarizando; 5 mutantes cazados, 1 superviviente declarado) RED `[engine · ajuste_a_rejilla_una_propuesta]`: ruido ≤ umbral ⇒ UNA propuesta con todos los movimientos, baja Kawasaki, sin crear impares ni degenerados; las completaciones sobre geometría ajustada VIRTUAL llevan `requires: snap`. GREEN (la rejilla entra como parámetro; la infiere `editor-core`).
- [x] 4.6 (`1910037`; VERDE A LA PRIMERA: el job ya existía; 2 mutantes cazados) RED `[engine · patron_limpio_sin_propuestas]`: Miura/waterbomb sintéticos ⇒ lista vacía. GREEN.
- [x] 4.7 (`1910037`; VERDE A LA PRIMERA; 17 casos, tope 0 ⇒ mismo veredicto o `TooExpensive`, nunca otro; 3 mutantes cazados) RED `[engine · proposal_job_independiente_del_troceo]` y tope declarado. GREEN `ProposalJob`.
- [x] 4.8 (verificación en apply-progress «Lote 4 — 4.8») Cierre del lote 4 (commit `feat(engine): propuestas de ajuste, completación y promoción`).

## Lote 5 — Import con roles (`formats`)
- [x] 5.1 (`fabd09e`; `formats/src/conventions.rs`: `Convention::Lang`, `Hue::from_rgb`, `detect`; radio de color 0,1 MEDIDO: el azul de ORIPA queda a 0,18 del de Lang; 4 mutantes cazados) RED `[formats · detecta_lang_por_paleta_y_maekawa]`: criterio `assignment_not_mountain_valley` ∧ paleta ⊂ Lang ⇒ estructural. GREEN `formats/src/conventions.rs` (`enum Convention`, extensible).
- [x] 5.2 (`f372708`; el rol sale del color por la clase `Hue` que viaja con cada trazo por todo el curado; 2 mutantes de rol cazados + borde) RED `[formats · clasifica_roles_lang]`: verde→`Contour{0}`, marrón→`Contour{1}`, rojo→`Ridge`, azul→`Hinge`, gris→`Reference`, negro→`Border`, estado `Unassigned`. GREEN `pdf_import.rs`.
- [x] 5.3 (`f372708`; sin convención: `Free` (Maekawa roto) o `MvReal`; 2 mutantes cazados) RED `[formats · colores_ambiguos_son_libres]`: sin convención ⇒ ningún trazo con Contour/Ridge/Hinge. GREEN.
- [x] 5.4 (`f372708`; el gris entra DESPUÉS del curado como `Flat`+`Reference` con su geometría exacta, sin mover nada del patrón; la nota `AuxiliaryIgnored` pasa a `AuxiliaryAsReference`; 5 mutantes cazados) RED `[formats · gris_es_referencia_no_se_tira]`: el gris deja de descartarse; geometría intacta. GREEN.
- [x] 5.5 (`f372708`; `PatternImport.roles` y `PdfOutcome.roles`; el único consumidor fuera de `formats` era un test del cliente: `roles: None`; 3 mutantes cazados) RED `[formats · roles_paralelos_a_creases]`: `PdfOutcome.roles` y `PatternImport.roles: Option<Vec<CreaseRole>>` 1:1 con `cp.creases`. GREEN `importers.rs`/`registry.rs`.
- [x] 5.6 (`f372708`; `conventions::roles_from_assignments`: M/V→`MvReal`, borde y corte→`Border`, `Flat` (`.cp` 0/4, FOLD `F`/`U`)→`Reference`; 3 mutantes cazados) RED `[formats · mv_real_en_fold_cp_svg_png]` y `[formats · cp_codigo_4_es_referencia]`: M/V ⇒ `MvReal` sin cambiar la asignación; `.cp` código 4 y FOLD `F` ⇒ `Reference`. GREEN.
- [x] 5.7 (`f372708`; la nota existe, decide la convención y no genera mensaje; también con colores de Lang y Maekawa cumplido ⇒ `MvReal`; 2 mutantes cazados) RED `[formats · nota_no_mv_alimenta_roles_sin_mensaje]`: la nota alimenta la clasificación y no se muestra. GREEN.
- [x] 5.8 (`102e53e`; `formats/tests/import_dragon_roles_test.rs`; 75+68 contornos, 168 crestas, 108 bisagras, 2 referencias, 0 borde; coordenadas BIT A BIT iguales al import previo en los 192 vértices; 2 mutantes cazados) `#[ignore] [formats · import_dragon_roles_y_coordenadas]` (`ORIGAMI_FIXTURES`): roles del dragón y coordenadas iguales al import previo.
- [x] 5.8b (MEDIDO, ver apply-progress «Lote 5 — 5.8b»: `NotFlat` en 6,5 ms y 327 unidades, ni cerca del tope; NO se dispara la PARADA M2 pero el dragón NO resuelve: 98 vértices con residuo Kawasaki en (1e-4, 0,1]°, 13 por encima, 4 impares; el ajuste no se propone (10 vértices fuera de la rejilla) y la completación sale `Unavailable`) MEDICIÓN dragón de punta a punta (decisión del usuario 2026-12-07, viene de la 2.1): el dragón importado con roles (5.1-5.8) y las propuestas del lote 4 aplicadas en el test (rejilla, referencia gris promovida, completaciones) se resuelve con `MvAssignJob`/`InterpretJob` y el `work_cap` por defecto (400); registrar veredicto, unidades y tiempo (mediana de ≥5) en `engine/tests/dragon_capas_test.rs` o en `formats` si hace falta el import.
  > Resultado 2026-12-07: `NotFlat` en 6,5 ms (ni `TooExpensive` ni lento): la PARADA M2 literal no se dispara. Lo que sí queda a decidir está en apply-progress «Lote 5 — 5.8b».
  > PARADA M2: si sale `TooExpensive` o tarda más de unos segundos en escritorio, el usuario decide (subir tope, calibrar o rediseñar) ANTES de empezar el lote 6.
- [x] 5.9 (ver apply-progress «Lote 5 — 5.9») Cierre del lote 5 (commit `feat(formats): el import guarda el rol de cada trazo`).

## Lote 6 — Documento y `.origami` v2 (`editor-core`, `formats`)
- [ ] 6.1 RED `[editor-core · stroke_info_default_no_serializa]` y `[editor-core · json_antiguo_abre_igual]`: `StrokeInfo{role,fold,computed}` con `serde(default, skip_serializing_if)`; Default = MvReal/Assigned/false; `PartialEq` intacto. GREEN `document.rs`.
- [ ] 6.2 RED `[editor-core · split_crease_y_copiar_conservan_info]`. GREEN.
- [ ] 6.3 RED `[editor-core · to_crease_pattern_unassigned_identico]` y `[editor-core · unfolded_sale_como_flat]`: `Unassigned` usa el marcador M/V (CP idéntico al de hoy); `Unfolded` ⇒ `Flat`. GREEN.
- [ ] 6.4 RED `[editor-core · hash_cambia_con_fold_no_con_rol]`: `validation_hash` incluye el estado de pliegue; rol y `computed` no. GREEN.
- [ ] 6.5 RED `[formats · project_version_1_sin_unfolded]` y `[formats · project_version_2_con_unfolded]` en `formats/src/project.rs`: sin trazo «sin plegar» se escribe v1 byte a byte como hoy; con alguno, v2. GREEN.
- [ ] 6.6 RED `[formats · ida_y_vuelta_unfolded_conserva_estado_y_rol]` y `[formats · version_futura_avisa_no_pliega_en_silencio]`: un lector antiguo ante v2 avisa. GREEN.
- [ ] 6.7 RED `[editor-core · invertir_todo_una_mutacion]`: `invert_all` cambia TODOS los contornos a la vez, un Ctrl+Z. GREEN.
- [ ] 6.8 Cierre del lote 6 (commit `feat(editor-core): estado sin plegar persistente y .origami v2`).

## Lote 7 — Exportar «sin plegar» (`formats`)
- [ ] 7.1 RED `[formats · fold_exporta_unfolded_como_f]`. GREEN en `formats/src/fold.rs`.
- [ ] 7.2 RED `[formats · cp_exporta_unfolded_como_auxiliar]` (código 4). GREEN.
- [ ] 7.3 RED `[formats · svg_y_pdf_exportan_unfolded_en_gris]` (`Stroke::Auxiliary`). GREEN `svg.rs`/`pdf.rs`.
- [ ] 7.4 RED `[formats · reimportar_unfolded_vuelve_referencia]`: FOLD/`.cp`/SVG/PDF reimportados ⇒ `Reference`, sin identidad. GREEN.
- [ ] 7.5 Cierre del lote 7 (commit `feat(formats): exportar tramos sin plegar`).

## Lote 8 — Aplicar, propuestas y reintento (`editor-core`)
- [ ] 8.1 RED `[editor-core · import_aplica_roles_y_estado]`: `document_from_crease_pattern_with` consume `roles` ⇒ `info` (estructural ⇒ `Unassigned`). GREEN `import.rs`.
- [ ] 8.2 RED `[editor-core · apply_assignment_unfolded_un_ctrl_z]`: `Flat`→`Unfolded`, `computed: true`, UNA mutación, `MvReal` intacta, Ctrl+Z idéntico. GREEN `assign_apply.rs`.
- [ ] 8.3 RED `[editor-core · rejilla_con_ruido]`: `infer_noisy_lattice` (subdivisión /1,/2,/3 la mínima que encaja) detecta una rejilla con ruido de 0,05 celdas. GREEN `grid_inference.rs`. DECISIÓN DEL USUARIO (2026-12-07, de la 5.8b): el ajuste del lote 4 usará ESTA rejilla, con subdivisión y familias (no se sube `SNAP_MAX_MOVE_CELLS` ni se ajusta a medias): en el dragón 10 de 326 vértices quedan a >0,1 celdas (máx 0,5) de la rejilla de 22 inferida a mano en el test.
- [ ] 8.3b RED `[editor-core · promover_gris_pega_sus_extremos]` (de la 5.8b, decisión del usuario 2026-12-07): al promover una `Reference`, sus extremos sueltos (~0,04 del dibujo en el dragón) se pegan al dibujo, o `planarize` rechaza el pliegue colgante. GREEN.
- [ ] 8.4 RED `[editor-core · aceptar_propuesta_y_ctrl_z_identico]`: promover/completar/ajustar, cada una UNA mutación, geometría añadida marcada «calculada». GREEN `proposals.rs`.
- [ ] 8.5 RED `[editor-core · propuestas_atadas_al_hash]`: al aceptar una se re-atan las demás; cualquier otra edición las descarta. GREEN.
- [ ] 8.6 RED `[editor-core · calcular_sin_aceptar_no_cambia_nada]` (regla de oro): 0 cambios y la pila de deshacer no crece. GREEN.
- [ ] 8.7 RED `[editor-core · recalcular_ignorando_mvreal]` y `[editor-core · sin_mvreal_reintento_de_estado_plano]`: sin reintento automático con `MvReal`; con el flag explícito se parte de cero. GREEN.
- [ ] 8.8 Cierre del lote 8 (commit `feat(editor-core): aplicar asignación y propuestas con deshacer`).

## Lote 9 — Protocolo 7 (`figure-protocol`)
- [ ] 9.1 RED `[figure-protocol · roles_siguen_permutacion_canonica]`: `roles` permutados como `free`. GREEN `src/assign.rs`.
- [ ] 9.2 RED `[figure-protocol · protocol_es_7_y_veredictos_serializan]`: `PROTOCOL` 6→7, `AssignVerdict` ampliado ida y vuelta. GREEN `src/lib.rs`.
- [ ] 9.3 RED `[figure-protocol · roles_none_ruta_de_hoy]` y `[figure-protocol · estructural_va_a_interpret_job]`: `roles: None` ⇒ `MvAssignJob`; estructural ⇒ `InterpretJob`. GREEN `AssignRun`.
- [ ] 9.4 RED `[figure-protocol · sin_reintento_con_mvreal]`. GREEN.
- [ ] 9.5 Cierre del lote 9 (commit `feat(figure-protocol): protocolo 7 con roles y veredictos`).

## Lote 10 — Cliente y UI (`client`)
- [ ] 10.1 RED `[client · una_sola_accion_de_asignar]` en `client/src/mv_assign_ui.rs`: exactamente «Calcular montes y valles». GREEN: enrutado por roles.
- [ ] 10.2 RED `[client · informe_localiza_impares_y_clic_centra]`: `NotFlat`/`Unsatisfiable`/`TooExpensive` distinguibles, con posición y motivo; el clic centra el lienzo; no modifica el documento. GREEN (reutiliza `Culprit`).
- [ ] 10.3 RED `[client · boton_recalcular_ignorando_solo_con_mvreal]` en `editor_ui.rs`. GREEN.
- [ ] 10.4 RED `[client · aceptar_propuesta_una_entrada_de_historia]`: panel de propuestas visibles y aceptables una a una. GREEN `editor_panels.rs`.
- [ ] 10.5 RED `[client · ver_roles_e_invertir_todo]`: rol visible en el editor y acción «Invertir todo». GREEN.
- [ ] 10.6 Estado «calculando» en rebanadas de `FRAME_BUDGET_MS`; wasm check verde y prueba MANUAL web (dragón sintético y Hu Tao).
- [ ] 10.6b RED `[client · calcular_muestra_progreso_y_se_puede_cancelar]` (decisión del usuario 2026-12-07, viene de la 2.1): el tope en unidades no acota el tiempo (Hu Tao libre: 13,4 s en escritorio con 400 unidades; en web 2-3 veces más), así que «Calcular montes y valles» muestra progreso (unidades usadas / tope) y un botón «Cancelar» que detiene el job sin tocar el documento; al acabar en `TooExpensive` ofrece «Insistir» (4000). GREEN en `mv_assign_ui.rs`. Prueba MANUAL con Hu Tao en web.
- [ ] 10.7 Cierre del lote 10 (commit `feat(client): asignación por roles, propuestas e informe`).

## Lote 11 — Calibración, corpus y no regresión
- [ ] 11.1 `#[ignore] [engine · calibrar_ajuste_a_rejilla]` sobre `ORIGAMI_FIXTURES`: imprime movimiento máximo, subdivisión y Kawasaki antes/después por CP; fija `SNAP_MAX_MOVE_CELLS` (cero propuestas en lo que ya pliega, dragón ofrecido). La rejilla sale de `infer_noisy_lattice` con subdivisión/familias (decisión del usuario 2026-12-07, ver 8.3); el criterio «todo o nada» se mantiene.
  > PARADA C: el usuario revisa el umbral y la polaridad por defecto antes de fijarlos.
- [ ] 11.2 `#[ignore] medir_sat_conflictos_reales`: µs/conflicto real (nativo y web); fija `SAT_SLICE`, `SAT_CONFLICT_CAP`, `MAX_ROUNDS`, iguales en escritorio y web.
- [ ] 11.3a RED `[engine · completacion_con_candidata_casi_colineal]` (de la 5.8b, decisión del usuario 2026-12-07): en el dragón la completación sale `Unavailable("Mountain sobre Valley")` por una candidata casi colineal con un trazo a 0,003 del borde (cerca de (51.68, 340.00)); descartarla o fundirla en vez de rendirse. GREEN.
- [ ] 11.3 `#[ignore] [engine · dragon_de_punta_a_punta]`: aceptar gris + 3 completaciones + ajuste ⇒ `Solved`, 0 vértices rotos, geometría intacta salvo lo aceptado.
- [ ] 11.4 `#[ignore] [engine · dragon_sin_aceptar_informe]`: informe con los 10 impares y los Kawasaki, 0 cambios, historial intacto.
- [ ] 11.5 `#[ignore] [engine · dragon_contornos_paridad_265]`: 265/265 sin excepciones; «invertir todo» sigue plegando.
- [ ] 11.6 `#[ignore] [engine · no_regresion_corpus]`: grulla, Bookman, GenericMan16 ⇒ misma asignación, cero propuestas, 3D dentro de tolerancia; Miura y waterbomb en CI normal.
- [ ] 11.7 `#[ignore] [engine · hu_tao_veredicto]`: `Solved`, `Unsatisfiable` con caras o `TooExpensive`, sin cambiar su M/V real.
- [ ] 11.8 RED `[engine · residuo_117_vertices_explicado]`: el informe explica los vértices con residuo en (1e-9, 0,1°] si no se acepta el ajuste.
- [ ] 11.9 Verificación final: `cargo test --workspace --exclude client --profile ci`, `cargo test -p client`, fmt, clippy, wasm. Commit `test(engine): calibración y corpus del cambio interpretar-y-asignar-pliegues`.
  > PARADA FINAL: revisión con el usuario antes de `sdd-verify` y del MR.

## Trazabilidad escenario → tarea
| Escenario | Tareas |
|---|---|
| roles: dragón / M/V real / ambiguos | 5.2, 5.3, 5.6, 5.8 |
| roles: invertir todo / 265 paridad | 6.7, 10.5, 11.5 |
| proposals: nada aceptado / dragón / limpio | 8.6, 4.3-4.6, 11.4 |
| proposals: aceptar y Ctrl+Z / rechazar | 8.4, 8.5, 10.4 |
| unfolded: solución, ida y vuelta, v1/v2, antiguo | 3.1, 6.3, 6.5, 6.6 |
| unfolded: exportar y reimportar | 7.1-7.4 |
| mv: una acción / referencia sin aceptar | 10.1, 2.10 |
| mv: dragón resuelto / nogood | 11.3, 2.6, 2.7 |
| mv: sin regresión / Ctrl+Z | 2.11, 11.6, 8.2 |
| mv: reintento con MvReal | 8.7, 9.4, 10.3 |
| mv: informe, Hu Tao, tope | 2.8, 2.9, 10.2, 11.7 |
| mv: aviso único / wasm | P1.2, P1.3, 5.7, 10.6, 10.6b |
| import: roles, gris, `.cp` 4 | 5.2, 5.4, 5.6 |

## Resumen
12 lotes (0-11) más prerrequisitos P1-P3: 8 tareas P (P1.1-P1.6, P2.1, P3.1), 7 del lote 0 (hechas) y 84 pendientes en los lotes 1-11. Estado al 2026-12-07: lote 1 cerrado (10 de 10) y añadida la 2.0 (investigación del oráculo de capas), quedan 74 pendientes contadas en los lotes 2-11. Al cerrar la 2.1 (2026-12-07) se añadieron la 5.8b y la 10.6b: quedan 75. 2.0 cerrada (arreglada): quedan 73. Lote 2 cerrado (2.8-2.12, 2026-12-07): quedan 64 pendientes, contadas con grep, en los lotes 3-11. Lote 3 cerrado (3.1-3.3, 2026-12-07): quedan 61 pendientes, contadas con grep, en los lotes 4-11. Lote 4 cerrado (4.1-4.8, 2026-12-07): quedan 53 pendientes, contadas con grep, en los lotes 5-11. Lote 5 cerrado (5.1-5.9, 2026-12-07): quedan 43 pendientes, contadas con grep, en los lotes 6-11 (la medición 5.8b NO dispara la PARADA M2 pero deja una decisión abierta para la 11.1/11.3: ver apply-progress). Decisión del usuario (2026-12-07): rejilla por familias (8.3) y se añaden la 8.3b y la 11.3a: quedan 45. Orden: prerrequisitos (bloqueantes) → motor (1-4) → formats/import (5) → documento y `.origami` v2 (6) → exportar (7) → editor-core aplicar (8) → protocolo 7 (9) → cliente (10) → calibración (11). PARADAS: P (tras P1-P3), M (tras medir el dragón con `work_cap` 400), C (umbral de rejilla y polaridad) y FINAL (antes de verify/MR).
