# Apply Progress: Importar patrones de la comunidad (.cp y FOLD)

## Batch 1 — Phase 1 / Front A (papel), tasks 1.1–1.5

**Mode**: Strict TDD (`cargo test -p editor-core`)
**Status**: COMPLETE — 5/5 tasks done, Phase 1 finished. Phases 2–5 NOT started.

### Completed Tasks
- [x] 1.1 RED `sin_borde_estricto_sigue_fallando`
- [x] 1.2 RED `la_caja_envolvente_avisa_de_que_es_inferida`
- [x] 1.3 GREEN `ImportOptions`, `PaperFallback{Strict,BoundingBox}`, `ImportOutcome{document,notes}`, `ImportNote::PaperInferred{from_bbox}`, `document_from_crease_pattern_with`
- [x] 1.4 Verified `presets.rs:181` and `editor_ui.rs:1067` unedited (both still call the original `document_from_crease_pattern`, and `editor-core/src/generators.rs` — an additional internal caller not named in the task but using the same original signature — also confirmed unaffected)
- [x] 1.5 Commit `feat(editor-core): fallback de papel por caja envolvente`

### Files Changed
| File | Action | What Was Done |
|------|--------|----------------|
| `editor-core/src/import.rs` | Modified | Added `PaperFallback`, `ImportOptions`, `ImportNote`, `ImportOutcome`, `document_from_crease_pattern_with` (bbox axis-aligned fallback); turned `document_from_crease_pattern` into a thin wrapper (`PaperFallback::Strict`) with identical signature/behaviour; added `bounding_box_outline` helper; added tests `sin_borde_estricto_sigue_fallando` and `la_caja_envolvente_avisa_de_que_es_inferida` |
| `openspec/changes/import-patrones-comunidad/tasks.md` | Modified | Checked off 1.1–1.5 |

### TDD Cycle Evidence
| Task | Test File | Layer | Safety Net | RED | GREEN | TRIANGULATE | REFACTOR |
|------|-----------|-------|------------|-----|-------|-------------|----------|
| 1.1 | `editor-core/src/import.rs::tests::sin_borde_estricto_sigue_fallando` | Unit | ✅ 8/8 (baseline `cargo test -p editor-core --lib import::`) | ✅ Written (confirmed absent: filter matched 0 tests crate-wide before adding) | ✅ Passed (`1 passed; 0 failed`) — approval/regression test, guards the 1.3 refactor of `document_from_crease_pattern` into a thin wrapper | ➖ Single scenario (regression guard for one behaviour) | ➖ None needed |
| 1.2 | `editor-core/src/import.rs::tests::la_caja_envolvente_avisa_de_que_es_inferida` | Unit | ✅ (same baseline) | ✅ Written — compile failure E0422/E0425/E0433: `PaperFallback`, `ImportOptions`, `document_from_crease_pattern_with`, `ImportNote` not found in scope (legitimate RED for a type-introducing task, exactly as task note "(tipos no existen)" predicts) | ✅ Passed after 1.3 implementation (`1 passed; 0 failed`) | ➖ Single scenario per task; both `PaperInferred` and the bbox extent are asserted in one test — spec has exactly this one scenario for 1.2's guarantee | ➖ None needed |
| 1.3 | (implementation task, no new test of its own — covered by 1.1/1.2) | Unit | ✅ | N/A (GREEN task) | ✅ `cargo test -p editor-core --lib import::` → `10 passed; 0 failed` (8 pre-existing + 2 new) | N/A | ✅ Extracted `bounding_box_outline` as a separate pure-ish helper; doc-comments added matching house style |

### Test Summary
- **Total tests written**: 2 (`sin_borde_estricto_sigue_fallando`, `la_caja_envolvente_avisa_de_que_es_inferida`)
- **Total tests passing**: 10/10 in `import::` module (`cargo test -p editor-core --lib import::`), all 8 pre-existing tests unaffected
- **Layers used**: Unit (2)
- **Approval tests**: 1 (`sin_borde_estricto_sigue_fallando` — approval/regression test written before refactoring `document_from_crease_pattern` into a thin wrapper, per strict-tdd.md's Approval Testing subsection)
- **Pure functions created**: 1 (`bounding_box_outline`)

### Notable deviation from the literal "RED" framing for task 1.1
Task 1.1 is labelled RED but tests EXISTING, unchanged behaviour of the strict path (no new types, no new code path) — by the Three Laws it cannot literally fail once written, since nothing in production changed yet. Treated it as the **approval-testing safety net** (strict-tdd.md §"Approval Testing") for the 1.3 refactor: before writing it, filtered `cargo test -p editor-core sin_borde_estricto_sigue_fallando` and observed **0 tests matched anywhere in the crate** (the RED marker — the guarantee didn't have a name yet); after writing it, it passed immediately (`1 passed`), establishing the baseline that 1.3's refactor is then checked against (re-ran green after 1.3). Task 1.2 is the "real" RED in the Three-Laws sense (compile failure).

### Deviations from Design
None — implementation matches `design.md` Decision 2 exactly: two-argument (cp + `&ImportOptions`) new function (with `grid_divisions` folded into `ImportOptions` since the design's new function replaces the standalone `grid_divisions` parameter), `document_from_crease_pattern` untouched in signature/behaviour, bbox is axis-aligned over crease (segment) endpoints, `ImportNote::PaperInferred { from_bbox: true }` always emitted when the fallback fires.

One structural decision not spelled out verbatim in `design.md`: `ImportOptions` carries `grid_divisions: u32` as a field (design's signature sketch only shows `document_from_crease_pattern_with(cp, &ImportOptions)`, two arguments, no separate `grid_divisions` parameter — so the only place left for it is inside `ImportOptions`). This is a straightforward reading of the design, not a deviation from it.

### Issues Found
None. `bounding_box_outline` computes the bbox from crease (segment) endpoints per the spec's literal wording ("caja envolvente ... de todos los segmentos del patrón"), not from `cp.vertices` directly — avoids skew from any isolated unconnected vertex.

---

## Batch 2 — Phase 2 / Front B (rejilla), tasks 2.1–2.14

### Completed Tasks
- 2.1–2.2 `GridSpec{Inherit,Off,Explicit}` + campo `grid_off: bool` `#[serde(default)]`, `grid_spec()`/`set_grid_spec()`.
- 2.3–2.4 `set_grid_spec(Off)` deja las familias a cero SIN tocar `set_grid_divisions`.
- 2.5–2.6 `check_integrity` rechaza `grid_off && familias no-cero`.
- 2.7 Verificado sin editar: `zero_divisions_turns_a_single_family_off` y `document.rs:1541` (`set_grid_divisions(0)` es `Err`) siguen verdes.
- 2.8–2.9 Nuevo `editor-core/src/grid_inference.rs`: fracciones continuas (tope 512), `GRID_TOLERANCE = 1e-6`, m.c.m. por eje (`lcm_capped`).
- 2.10–2.11 Límite ADR-0006 declarado y OBSERVABLE: 22.5° → `NoGridDetected` → `GridSpec::Off`. Pendiente ±1 para `diag45`.
- 2.12–2.13 m.c.m. por encima del tope → `NoGridDetected`, con `checked_mul`.
- 2.14 Commit.

### Files Changed
- `editor-core/src/document.rs` — `GridSpec`, `grid_off`, `grid_spec()`, `set_grid_spec()`, `check_integrity` extendido, `set_grid_families` corregido.
- `editor-core/src/grid_inference.rs` — NUEVO.
- `editor-core/src/lib.rs` — `mod grid_inference;`.

### Test Summary
`cargo test -p editor-core` (suite completa, red de seguridad): **165 passed, 0 failed**, exit 0, 1309 s.
Reparto: 144 lib + 7 + 6 + 3 + 5 integración. El binario `refinement_test` se lleva 1267 s de los 1309.

### Issue encontrado y CORREGIDO por el orquestador (no lo traía el agente)
`set_grid_families` (público desde 7.1, llamado por `client/src/editor_panels.rs:765,795`) NO tocaba `grid_off`, así que el estado ilegal SÍ era alcanzable por API pública:
`set_grid_spec(Off)` seguido de `set_grid_families(uniform(16))` dejaba `grid_off && familias no-cero`.
Peor que inconsistente: como `grid_spec()` y `grid_families()` leen `grid_off` primero, el documento reportaba `Off` y devolvía ceros —la petición del usuario ignorada EN SILENCIO— y `check_integrity` lo rechazaba al guardar. Un documento construido con llamadas legítimas que ya no se podía reabrir.
Arreglo: pedir familias ENCIENDE la rejilla; apagarla tiene una sola vía (`set_grid_spec(Off)`).
Test nuevo: `pedir_familias_enciende_la_rejilla_apagada`.
LECCIÓN para verify: blindar la API NUEVA no basta cuando una API VIEJA escribe en los mismos campos.

### Desviación de proceso — NOTA PARA `sdd-verify`
Las tareas 2.10 y 2.12 pasaron SIN un ROJO real, y 2.11/2.13 no añadieron código. Causa raíz: **el desglose tenía alcance solapado**. La tarea 2.9 pedía literalmente «fracciones continuas (tope 512), GRID_TOLERANCE=1e-6, m.c.m. por eje», que ya contiene lo que 2.11 y 2.13 pedían por separado, así que esos rojos no podían fallar.
No es indisciplina del agente: declaró la desviación en vez de romper código a propósito para fabricar un rojo falso, que es la decisión correcta. Es un defecto del desglose de tareas.
Los tests resultantes SÍ muerden: 22.5° usa `tan(22.5°) = √2−1` (irracional) y el del m.c.m. usa denominadores coprimos 7·11·13 = 1001 > 512.

### Remaining Tasks (Phase 3 onward — NOT started)
- [ ] 3.1–3.8 Front C — FOLD (`formats/src/fold.rs`)
- [ ] 4.1–4.11 Front D — `.cp` (`formats/src/cp.rs`)
- [ ] 5.1–5.9 Front E — UI (`client/src/file_io.rs`, `ui.rs`, `editor_panels.rs`)

### Status
Fases 1 y 2 completas (19/47 tareas). Siguiente lote: Fase 3 / Front C.

### Nota operativa (medida esta sesión)
NO delegar la ejecución de la suite a un sub-agente: un sub-agente no recibe las notificaciones de sus propios procesos en segundo plano y se queda esperando indefinidamente; además sus procesos huérfanos retienen el binario de test y provocan `LNK1104` al reenlazar. El ciclo TDD va con `cargo test -p editor-core --lib`; la suite completa la corre el orquestador.

---

## Batch 3 — Phase 3 / Front C (FOLD), tasks 3.1–3.8

**Mode**: Strict TDD (`cargo test -p formats`)
**Status**: COMPLETE — 8/8 tasks done, Phase 3 finished. Phases 4–5 NOT started.

### Completed Tasks
- [x] 3.1 RED `fold_sin_edges_assignment_abre` — sin `edges_assignment`, aristas `Flat`.
- [x] 3.2 GREEN quitar `.ok_or(MissingField("edges_assignment"))?`; ausente/parcial → `Flat` (reusa `assignments.get(i).unwrap_or("U")`, ya existente).
- [x] 3.3 RED `frame_inherit_ciclico_no_cuelga`.
- [x] 3.4 GREEN `Frame`, `FrameFields`, `select_frame`, `resolve_frame` — resolución de `file_frames`/`frame_inherit`/`frame_parent` campo a campo con conjunto de visitados; selección `creasePattern` → frame 0 (`file_frames[0]`) → raíz.
- [x] 3.5 RED `vertices_coords_ausente_hereda_del_padre` (cubierta por 3.4 — ver desviación abajo).
- [x] 3.6 RED `frame_unit_se_reporta_no_se_finge` — `"mm"` → `ImportNote::DeclaredUnit`, sin reescalar. RED de tipo (compila mal, ver evidencia).
- [x] 3.7 GREEN `FoldOutcome { cp, notes }`, `ImportNote::DeclaredUnit(String)` (nueva variante en `editor_core::import::ImportNote`), `from_fold` ahora `Result<FoldOutcome, FoldError>`; leer `frame_unit` resuelto, emitir la nota, nunca reescalar. Más triangulación: `fold_sin_frame_unit_no_emite_nota`.
- [x] 3.8 Commit `fix(formats): asignación opcional, frames y frame_unit en FOLD` (`ea0f3f1`).

### Files Changed
| File | Action | What Was Done |
|------|--------|----------------|
| `formats/src/fold.rs` | Modified | `edges_assignment` opcional; `Frame`/`FrameFields`/`select_frame`/`resolve_frame` (resolución de frames con detección de ciclos por visitados); `FoldFile` gana `frame_unit`, `file_frames` (solo lectura, `to_fold` nunca los emite); nuevo tipo público `FoldOutcome { cp, notes }`; `from_fold` cambia de firma; 5 tests nuevos, 3 preexistentes adaptados a `.cp` |
| `editor-core/src/import.rs` | Modified | Nueva variante `ImportNote::DeclaredUnit(String)` — fuera del scope literal de Front C (`editor-core/src/import.rs` no está en la tabla de "File Changes" de `design.md` para la Fase 3), pero es la ubicación que el propio prompt de la tarea señala explícitamente ("`ImportNote` es donde pertenece `DeclaredUnit`, a menos que se justifique lo contrario") y evita duplicar el tipo de aviso entre `editor-core` y `formats` — `formats` ya depende de `editor-core` (`formats/Cargo.toml:10`), así que no es una dependencia nueva ni rompe la capa pura de `formats` |
| `client/src/file_io.rs` | Modified | `parse_incoming` adaptado al nuevo `FoldOutcome`: usa `fold_outcome.cp`; las `notes` (p. ej. `DeclaredUnit`) quedan sin mostrar en UI todavía — eso es Front E (Fase 5), fuera de este lote. NO compilado (instrucción explícita del orquestador) |
| `openspec/changes/import-patrones-comunidad/tasks.md` | Modified | Marcadas 3.1–3.8 |

### TDD Cycle Evidence
| Task | Test File | Layer | Safety Net | RED | GREEN | TRIANGULATE | REFACTOR |
|------|-----------|-------|------------|-----|-------|-------------|----------|
| 3.1 | `formats/src/fold.rs::fold::tests::fold_sin_edges_assignment_abre` | Unit | ✅ 3/3 preexistentes en `fold::` antes de escribir el test (`fold_roundtrip_preserves_geometry_and_assignments`, `tolerant_import_of_lax_fold_files`, `typed_errors_for_broken_fold`) | ✅ Escrito → observado FALLA real: `panicked ... MissingField("edges_assignment")` (razón correcta: el campo se seguía exigiendo) | ✅ `cargo test -p formats fold::` → `4 passed; 0 failed` | ➖ Single (una sola forma de "ausente") | ➖ None needed |
| 3.2 | (implementación, sin test propio — cubierta por 3.1) | Unit | ✅ | N/A (GREEN) | ✅ `4 passed; 0 failed` (los 3 preexistentes + 3.1, sin regresión) | N/A | ➖ None needed |
| 3.3 | `formats/src/fold.rs::fold::tests::frame_inherit_ciclico_no_cuelga` | Unit | ✅ (mismo baseline) | ✅ Escrito → observado FALLA real: `panicked ... MissingField("vertices_coords")` (razón correcta: `file_frames` no se leía — serde lo ignora como campo desconocido sin `deny_unknown_fields`, así que la raíz llegaba vacía) | ✅ `5 passed; 0 failed` tras implementar `Frame`/`FrameFields`/`select_frame`/`resolve_frame` | ➖ Single por task (el ciclo de 2 frames, cada uno aportando el campo que al otro le falta) | ➖ None needed |
| 3.4 | (implementación) | Unit | ✅ | N/A (GREEN) | ✅ `5 passed; 0 failed` | N/A | ➖ Código nuevo extraído ya como funciones puras (`select_frame`, `resolve_frame`, `FrameFields::from`) desde el primer borrador |
| 3.5 | `formats/src/fold.rs::fold::tests::vertices_coords_ausente_hereda_del_padre` | Unit | ✅ (mismo baseline) | ⚠️ NO fue un rojo real — ver desviación abajo | ✅ Pasó a la primera ejecución (`1 passed; 0 failed` con `cargo test -p formats vertices_coords_ausente_hereda_del_padre`) | ➖ Cubierta por el mismo mecanismo genérico de 3.4 (rama `None → raíz` de `resolve_frame`, no antes ejercitada por 3.3 que solo prueba el ciclo por índice) | ➖ None needed |
| 3.6 | `formats/src/fold.rs::fold::tests::frame_unit_se_reporta_no_se_finge` | Unit | ✅ 5/5 en `fold::` antes de escribir el test | ✅ Escrito → observado FALLA real: **error de compilación**, no de ejecución — `E0609 no field 'cp'`, `E0609 no field 'notes'`, `E0433 cannot find type ImportNote` (RED de tipo, legítimo para una tarea que introduce tipos: nombra exactamente los ítems que faltan) | ✅ Tras 3.7: `8 passed; 0 failed` | ✅ 2 casos: con `frame_unit: "mm"` (nota emitida) y sin él (`fold_sin_frame_unit_no_emite_nota`, notes vacío) | ➖ None needed |
| 3.7 | `formats/src/fold.rs::fold::tests::fold_sin_frame_unit_no_emite_nota` (triangulación de 3.6) | Unit | ✅ | N/A (GREEN, cubre 3.6+3.7 a la vez) | ✅ `cargo test -p formats fold::` → `8 passed; 0 failed`; además suite completa `cargo test -p formats` → `38 passed; 0 failed` (0 regresión en `pdf`/`project`/`raster`/`style`/`svg`); `cargo test -p editor-core --lib import::` → `10 passed; 0 failed` (0 regresión por la nueva variante `ImportNote::DeclaredUnit`) | N/A | ✅ `.cp` propagado a los 5 call-sites de test que lo necesitaban; `client/src/file_io.rs` adaptado con comentario explicando el límite (notes aún no se muestran) |

### Test Summary
- **Total tests written**: 5 (`fold_sin_edges_assignment_abre`, `frame_inherit_ciclico_no_cuelga`, `vertices_coords_ausente_hereda_del_padre`, `frame_unit_se_reporta_no_se_finge`, `fold_sin_frame_unit_no_emite_nota`)
- **Total tests passing**: 8/8 en `fold::` (`cargo test -p formats fold::`); 38/38 en la suite completa de `formats` (`cargo test -p formats`); 10/10 en `editor-core --lib import::` (red de seguridad de `ImportNote`)
- **Layers used**: Unit (5)
- **Approval tests**: 0 (no hubo refactor de comportamiento existente, solo extensión — los 3 tests preexistentes de `fold.rs` se adaptaron mecánicamente a `.cp`, sin cambiar sus aserciones)
- **Pure functions created**: 3 (`select_frame`, `resolve_frame`, `FrameFields::from`)

### Desviación de proceso — NOTA PARA `sdd-verify` (mismo patrón que Batch 2)
La tarea 3.5 pasó SIN un ROJO real: el mecanismo genérico de `resolve_frame` implementado en 3.4 (rama `current = None → empuja la raíz`) ya cubre "un frame elegido sin `vertices_coords` hereda de su padre cuando el padre es la raíz", aunque 3.3 solo había ejercitado la rama de índice-a-índice (el ciclo). No es indisciplina: se declaró la desviación en vez de fabricar un rojo falso. Es, otra vez, un defecto de desglose fino (3.4 ya implementa la maquinaria completa de la que 3.5 es un caso particular), NO del alcance de 3.4 en sí — a diferencia de Batch 2 (task 2.9), aquí la tarea 3.4 SÍ pedía exactamente "resolver campo a campo con visitados", así que no hubo sobre-implementación, solo que un solo mecanismo cubre dos escenarios de la spec.

### Decisión de diseño tomada en este lote (no estaba en `design.md` con este nivel de detalle)
**Semántica de `frame_parent`**: el diseño dice "se elige ... el frame 0, si no la raíz" tratando "frame 0" y "raíz" como dos conceptos DISTINTOS. Se interpretó (y se implementó, y los tests lo confirman) que `frame_parent` es un ÍNDICE 0-based DENTRO de `file_frames` (no la numeración global de FOLD donde frame 0 = raíz) — así, `frame_parent` AUSENTE es el único camino hacia la raíz como padre. Esto es coherente con el propio test que el prompt de la tarea describe (`frame[0].frame_parent: 1` y `frame[1].frame_parent: 0` como ciclo ENTRE ARRAY ENTRIES, sin la raíz de por medio) y con el fallback "si no hay frames, la raíz" (que solo aplica cuando `file_frames` está vacío/ausente). Documentado como límite en el doc-comment de `Frame::frame_parent`.

### Deviations from Design
Ninguna deviación de comportamiento. Una ampliación de alcance NO listada literalmente en la tabla "File Changes" de `design.md` para la Fase 3 (`editor-core/src/import.rs`), justificada explícitamente arriba (mismo `ImportNote` que Front A ya define, evita duplicar el concepto de aviso).

### Issues Found
Ninguno. `Frame` necesitó derivar también `Serialize` (no solo `Deserialize`) porque `FoldFile` (que sí deriva `Serialize`) ahora contiene `file_frames: Option<Vec<Frame>>` — el bound de serde exige que TODO campo sea `Serialize` aunque en la práctica `to_fold` siempre lo deja en `None`. Sin impacto: no cambia ningún byte de los FOLD ya exportados (el campo se omite con `skip_serializing_if = "Option::is_none"`).

### Remaining Tasks (Phase 4 onward — NOT started)
- [ ] 4.1–4.11 Front D — `.cp` (`formats/src/cp.rs`)
- [ ] 5.1–5.9 Front E — UI (`client/src/file_io.rs`, `ui.rs`, `editor_panels.rs`)

### Status
Fases 1, 2 y 3 completas (27/47 tareas). Siguiente lote: Fase 4 / Front D.
