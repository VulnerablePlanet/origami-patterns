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

### Remaining Tasks (Phase 2 onward — NOT started, out of scope for this batch)
- [ ] 2.1–2.14 Front B — rejilla (`editor-core/src/document.rs`, `grid_inference.rs`)
- [ ] 3.1–3.8 Front C — FOLD (`formats/src/fold.rs`)
- [ ] 4.1–4.11 Front D — `.cp` (`formats/src/cp.rs`)
- [ ] 5.1–5.9 Front E — UI (`client/src/file_io.rs`, `ui.rs`, `editor_panels.rs`)

### Status
5/5 Phase 1 tasks complete. Ready for the next batch (Phase 2 / Front B) or for `sdd-verify` to be run scoped to Phase 1 if the orchestrator wants incremental verification.
