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
