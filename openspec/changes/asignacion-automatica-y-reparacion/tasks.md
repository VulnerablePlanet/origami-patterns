# Tasks: Asignación M/V automática y reparación mínima

Convenciones: TDD estricto (RED → GREEN → REFACTOR). Nunca `cargo build`. Cierre de CADA lote: `cargo fmt --check`, `cargo clippy -D warnings` (workspace) y commit convencional + push. Los lotes que tocan `engine`/`editor-core`/`formats`/`client` añaden `cargo check --target wasm32-unknown-unknown -p client`. Nombre único del resultado de presupuesto agotado: `BudgetExhausted` (specs y diseño ya alineados).

## Lote 0 — Spike BatSat/wasm (PUERTA de todo)
- [x] 0.1 `engine/Cargo.toml`: añadir `batsat`; `cargo check --target wasm32-unknown-unknown -p client` debe quedar verde.
- [x] 0.2 Crear `engine/src/assignment/sat.rs` mínimo + test `sat_asunciones_presupuesto_y_polaridad` (`cargo test -p engine sat_asunciones`): asserta `Unsat` con asunción, `Undef` al agotar conflictos, polaridad inicial respetada.
- [x] 0.3 Test `#[ignore]` `spike_medicion_dragon` (`ORIGAMI_FIXTURES`): imprime µs/conflicto del dragón en nativo `--release`; anotar cifra.
- [x] 0.4 Medir µs/conflicto en wasm (arnés mínimo en el cliente web) y fijar la rebanada web para ≤ 16 ms; anotar cifras en el cierre del lote.
- [x] 0.5 Test `#[ignore]` `spike_residuo_kawasaki`: cuenta vértices de dragón y Hu Tao con residuo en (1e-9 rad, 0,1°]; registra la cifra (cierra Open Question 2).
- [x] 0.6 CRITERIO DE SALIDA: 0.1 verde + asunciones/presupuesto/polaridad confirmados. Si falla algo, activar plan B (backtracking propio con arc-consistency, SOLO `assignment/sat.rs`) y anotarlo en este archivo.
- [x] 0.7 Cierre de lote: fmt, clippy, wasm check, commit `chore(engine): spike BatSat en wasm`.

> **Resultado del Lote 0 (2026-11-18): BatSat SIRVE, plan B NO activado.** Cifras en `apply-progress.md`. Desviaciones: (a) el presupuesto de conflictos NO es un setter de BatSat (campo privado) sino el gancho `Callbacks::stop` + contador de clausulas aprendidas, todo dentro de `sat.rs`; (b) 0.4 se midio en Node/V8 (no en navegador) con un arnes FUERA del repo; (c) los fixtures reales dan 0-2 conflictos, asi que µs/conflicto se midio con una carga sintetica (palomar) y la rebanada web NO se fija todavia: ver apply-progress (hallazgo: construir las tablas cuesta ~25 ms en wasm y hay que trocearlo).

## Lote 1 — S1 solo lectura (crate `engine`)
- [ ] 1.1 RED `assignment_foldable_igual_al_conteo` en `engine/src/flat_fold.rs` (`cargo test -p engine assignment_foldable_igual`): Miura/waterbomb coinciden con `count_flat_foldable_assignments`.
- [ ] 1.2 GREEN `pub(crate) fn assignment_foldable(sectors, mountain_mask, tol)` sin cambiar el conteo.
- [ ] 1.3 RED `tabla_binaria_cruzada_con_validador` en `assignment/table.rs`: cada tupla permitida ⇒ `vertex_flat_foldable` Ok, prohibida ⇒ Err (Miura, waterbomb, proptest d≤8); d=2 colineal ⇒ {MM,VV}.
- [ ] 1.4 GREEN tablas binarias 2^d, `MAX_COUNT_DEGREE=16`, vértice `Unchecked` por encima, un solo parámetro `tolerance`.
- [ ] 1.5 RED `cache_por_huella_misma_salida` (on/off idéntico; imprime tasa de acierto); GREEN huella por rotación mínima a 1e-12 rad.
- [ ] 1.6 RED `tabla_vacia_es_roto_por_geometria`: Kawasaki/grado impar ⇒ sin indicador, cuenta en `lower`.
- [ ] 1.7 RED `encode_selector_por_tupla_permitida` en `assignment/encode.rs` (S1 sat/unsat en estrella pequeña); GREEN selector + cláusulas de soporte, `f` unidad, `¬f ⇒ ¬m`.
- [ ] 1.8 RED `search_step_unsat_no_es_undef` (`Infeasible` probado vs `BudgetExhausted`, termina sin colgar); GREEN `search.rs`: `AssignmentSearch::new/step`, `AssignOptions`, `Query::FoldAll`, polaridad = color dibujado.
- [ ] 1.9 RED `patron_correcto_no_cambia_asignacion` (`flips == 0`, Miura válido); GREEN.
- [ ] 1.10 RED `asignada_pasa_local_flat_foldability_check` (cruzado con la misma tolerancia).
- [ ] 1.11 Cierre: fmt, clippy, wasm check, commit `feat(engine): asignador M/V local (solo lectura)`.

## Lote 2 — S1 aplicar con UN deshacer (`engine`, `editor-core`, `client`)
- [ ] 2.1 RED `planarize_traced_procedencia` en `engine/src/planar.rs` (`cargo test -p engine planarize_traced`): tramo solapado ⇒ varios índices; sobrevive a `apply_cuts`.
- [ ] 2.2 GREEN `planarize_traced` / `planarize_with_border_traced` (recoger en `split_and_dedupe`, reasociar por clave cuantizada).
- [ ] 2.3 RED `to_crease_pattern_traced_mapea_elementos` en `editor-core/src/document.rs`; GREEN.
- [ ] 2.4 RED `apply_assignment_cambia_en_sitio`; GREEN (misma asignación en todos los tramos).
- [ ] 2.5 RED `elemento_con_mv_se_parte_en_dos` (primer trozo conserva `id`/capa/grupo; `P2` al último); GREEN.
- [ ] 2.6 RED `length_sobre_elemento_partido_se_elimina_y_se_cuenta` (`ApplyOutcome`); GREEN.
- [ ] 2.7 RED `plan_obsoleto_se_descarta` (`validation_hash` cambia); GREEN.
- [ ] 2.8 RED `infeasible_no_toca_el_documento` en `editor-core/src/assignment.rs`.
- [ ] 2.9 RED `ctrl_z_restaura_exactamente` en `client` (`cargo test -p client ctrl_z_asignacion`): UN `push_if_changed`, un undo.
- [ ] 2.10 GREEN `client/src/assignment_task.rs` (nativo: `AsyncComputeTaskPool`, rebanada 20 000/total 2 000 000; web: UNA `step` por fotograma, 2 000/200 000), «calculando», vista solo lectura y acción «Asignar M/V» en `editor_ui.rs`; `ASSIGN_DRAWN_TOLERANCE = 0,1°`.
- [ ] 2.11 Cierre: fmt, clippy, wasm check, commit `feat(editor): aplicar asignación M/V con deshacer`.

## Lote 3 — S2 informe de vértices imposibles
- [ ] 3.1 RED `totalizer_recorta_a_ub_mas_1` en `engine/src/assignment/encode.rs`; GREEN totalizer propio.
- [ ] 3.2 RED `descenso_con_asunciones_optimal_vs_bestfound` (`Optimal(k)` / `BestFound{upper,lower}`; con tope pequeño nunca `Optimal`); GREEN `Query::MinBrokenVertices`, `ok_v`, `lower` = rotos por geometría.
- [ ] 3.3 RED `descenso_cambios_respecto_al_dibujo_con_tope_64` (mejor encontrado, no mínimo prometido); GREEN.
- [ ] 3.4 RED `broken_vertex_lleva_id_posicion_y_motivo` (`Geometry|Assignment|Unchecked`); GREEN.
- [ ] 3.5 RED `informe_vacio_en_patron_correcto` (sin aviso, documento intacto); GREEN.
- [ ] 3.6 RED `rotos_a_rejection_info_warning` en `client` (`warning: true`, un ítem por vértice); GREEN en `editor_ui.rs`/`file_io.rs`.
- [ ] 3.7 RED `clic_en_item_centra_el_lienzo` (`cargo test -p client clic_en_item`); GREEN.
- [ ] 3.8 Cierre: fmt, clippy, wasm check, commit `feat(editor): informe de vértices imposibles`.

## Lote 4 — Prueba de `Flat` en `bar_hinge` + S4 (3D parcial)
- [ ] 4.1 RED/medición `flat_en_bar_hinge_mantiene_diedro_cero` en `engine/tests/` (`cargo test -p engine --test <archivo> flat_en_bar_hinge`): cuadrado con valle x=½ y `Flat` y=½; |θ| ≤ 1e-6 en toda la trayectoria y caras conectadas.
- [ ] 4.2 DECISIÓN: si 4.1 falla, S4 fuerza `BuildRequest::Physics` (`Flat` = `HingeKind::Bending`); anotarlo aquí.
- [ ] 4.3 RED `ternaria_cono_reducido_y_tope_10` en `assignment/table.rs`; GREEN subconjuntos pares, `MAX_TERNARY_DEGREE=10`, fallback binaria ∪ {todo plano}.
- [ ] 4.4 RED `partial_siempre_tiene_solucion` (todo plano válido; `Partial{flat, optimal}`); GREEN `Query::MaxFolded` sembrada con S2.
- [ ] 4.5 RED `compute_build_marca_flat_solo_si_casa_huella` en `client/src/build_task.rs`; GREEN `compute_build(cp, request, partial)`.
- [ ] 4.6 RED `documento_y_serializacion_intactos_con_parcial`; RED `sin_defectos_sin_flat_ni_aviso` (regresión).
- [ ] 4.7 RED `aviso_enumera_tramos_planos` (`warning: true`, punto medio); GREEN.
- [ ] 4.8 GREEN `FoldModel.partial_flat` gris en `client/src/fold_model.rs` (los `Flat` de triangulación siguen invisibles).
- [ ] 4.9 Cierre: fmt, clippy, wasm check, commit `feat(client): 3D parcial con tramos planos transitorios`.

## Lote 5 — Extracción de la fusión (`formats` → `engine`)
- [ ] 5.1 Test de caracterización `curar_vertices_cercanos_caracterizacion` en `formats/src/pdf_import.rs` (salida y notas con los PDF de prueba existentes) ANTES de tocar; debe pasar en verde.
- [ ] 5.2 Crear `engine/src/vertex_merge.rs`: `merge_nearby_vertices<T: Copy>(segs, tau, paso, filtro)`; test `vertex_merge_filtro_todos_equivale_al_actual` (`cargo test -p engine vertex_merge`).
- [ ] 5.3 `pdf_import.rs` llama a `vertex_merge` con filtro «todos» y `TOLERANCIA_VERTICES`; 5.1 sigue verde SIN editarlo (`cargo test -p formats`).
- [ ] 5.4 Cierre: fmt, clippy, wasm check, commit `refactor(engine): extraer fusión de vértices cercanos`.

## Lote 6 — S3 fusión condicionada
- [ ] 6.1 RED `candidatos_solo_cerca_de_vertice_roto` en `engine/src/vertex_merge.rs`; GREEN filtro.
- [ ] 6.2 RED `no_funde_por_encima_del_tope_relativo` (τ ≤ 3,5e-3 × extensión); GREEN.
- [ ] 6.3 RED `tope_de_vertices_movidos_10_por_ciento`; GREEN.
- [ ] 6.4 RED `merge_near_defects_solo_si_ub_nuevo_menor_que_lower` en `editor-core/src/assignment.rs` (`cargo test -p editor-core merge_near_defects`): si no baja, CP idéntico y documento sin cambios.
- [ ] 6.5 RED `patron_correcto_no_funde`; RED `deshacer_restaura_fusion_exactamente` (UNA mutación, `push_if_changed`).
- [ ] 6.6 GREEN acción «Fundir» + nota localizable con posiciones movidas en `client/src/editor_ui.rs`.
- [ ] 6.7 Cierre: fmt, clippy, wasm check, commit `feat(editor): fusión acotada condicionada a bajar defectos`.

## Lote 7 — Mediciones con fixtures reales (`#[ignore]`, `ORIGAMI_FIXTURES`)
- [ ] 7.1 `medir_dragon_s1_infeasible` + `medir_dragon_s2_minimo` (`cargo test -p engine -- --ignored medir_dragon`): `Infeasible` y cifra de rotos (esperado 34; Optimal o BestFound declarado).
- [ ] 7.2 `medir_dragon_s3_fusion` hasta ≤ 1,2 u: re-medir 34→24, contar vértices movidos y EXPLICAR cualquier diferencia con el prototipo (BLB clásico sin crimp, líneas auxiliares, 0,08 por primer vecino); no forzar la cifra.
- [ ] 7.3 `medir_hu_tao`: `Assigned` 1432/1432, vértice de 4 valles reasignado, informe vacío, deshacer restaura.
- [ ] 7.4 `medir_regresion_bookman_generic_man16_fold`: Bookman, GenericMan16 y `fold/*.fold` con `flips == 0`, sin `Flat` ni aviso, resultados idénticos.
- [ ] 7.5 Registrar tasa de acierto de la caché y las cifras reales en el cierre; confirmar criterios de éxito de la propuesta.
- [ ] 7.6 Cierre: fmt, clippy, wasm check, commit `test(engine): mediciones con fixtures reales`.

## Trazabilidad escenario → tarea
| Escenario | Tareas |
|---|---|
| mv: Hu Tao se asigna completo | 7.3, 1.10 |
| mv: dragón Infeasible | 7.1, 1.8 |
| mv: tope alcanzado no es sin solución | 1.8, 0.2 |
| mv: Bookman queda intacto | 1.9, 7.4 |
| mv: Ctrl+Z restaura exactamente | 2.9, 2.4–2.5 |
| mv: Infeasible no toca el documento | 2.8 |
| mv: spike wasm | 0.1, 0.7 |
| repair: dragón mínimo 34 | 7.1, 3.2 |
| repair: tope se distingue | 3.2 |
| repair: clic localiza | 3.6, 3.7 |
| repair: patrón correcto | 3.5, 7.3 |
| partial: documento intacto | 4.6 |
| partial: aviso con tramos | 4.7 |
| partial: regresión | 4.6, 7.4 |
| partial: dos caras unidas por Flat | 4.1, 4.2 |
| merge: dragón 34→24 | 7.2 |
| merge: no baja, no se aplica | 6.4 |
| merge: excede el tope | 6.2, 6.3 |
| merge: importador sin cambios | 5.1, 5.3 |
| merge: patrón correcto | 6.5, 7.3 |
