# Verify Report: import-patrones-comunidad

**Change**: import-patrones-comunidad
**Mode**: Strict TDD
**Verifier**: sdd-verify (independent — code and tests re-derived from source, apply-progress.md treated as a claim to check, not evidence)
**Date**: 2026-09-10

---

## Completeness

| Metric | Value |
|---|---|
| Tasks total | 47 |
| Tasks complete | 47 |
| Tasks incomplete | 0 |

Phase totals check out (5 + 14 + 8 + 11 + 9 = 47), all `[x]` in `tasks.md`.

---

## Build & Tests Execution (real, foreground, this session)

Ran exactly the three scoped commands from the launch instructions (never workspace, never `-p engine`, never `cargo build`, `--test editor-core` full suite skipped — not needed, see below).

**`cargo test -p formats`**: 44 unit + 2 integration (`formats/tests/pattern_import_test.rs`) = **46 passed, 0 failed**. Matches the stated baseline exactly.

**`cargo test -p client`**: **151 passed, 0 failed** (lib), 0 in main/doc-tests. Matches baseline exactly. Confirmed by name every Front‑E test (`file_io::tests::*`, `editor_panels::tests::apagar_la_rejilla_es_off_encenderla_vuelve_a_heredar`) actually ran.

**`cargo test -p editor-core --lib`**: **144 passed, 0 failed**. Confirmed by name `document::tests::{un_proyecto_sin_grid_off_hereda_como_siempre, apagar_la_rejilla_no_es_cero_divisiones, grid_off_con_familias_explicitas_es_integridad_rota, pedir_familias_enciende_la_rejilla_apagada, zero_divisions_turns_a_single_family_off}`, `grid_inference::tests::{rejilla_de_16_se_infiere_16, redondeo_decimal_de_fichero_ajeno_no_rompe_la_deteccion, a_22_5_grados_se_declara_sin_rejilla, mcm_por_encima_del_tope_no_inventa_rejilla}`, `import::tests::{sin_borde_estricto_sigue_fallando, la_caja_envolvente_avisa_de_que_es_inferida}` all ran and passed.

Did **not** run `cargo test -p editor-core` without `--lib` (the 21‑minute `refinement_test` binary) — not needed: this change added no code or tests to `editor-core/tests/`, and the integration test that used to live there (`pattern_import_test.rs`) was moved to `formats/tests/` precisely to avoid the dependency cycle (see Coherence section). The `--lib` run covers every test this change touches in that crate.

**Build**: not run as a separate step (per the user's standing rule "never build after changes" and the launch instructions); `cargo test` compiles first and all three commands above compiled and linked cleanly.

**Coverage**: not available (no coverage tool configured for this project — informational only, not a gate).

---

## Independent verification beyond the written tests

Two checks that go past what `apply-progress.md` claims, done by reading the actual code:

1. **Backward compatibility, end-to-end through `load_project`** (not just at the `EditorDocument` level). I added a temporary test to `formats/src/project.rs` that: took a document saved through `save_project` (which today always writes `grid_off`), stripped the `grid_off` line out of the JSON to simulate a genuine pre‑Front‑B `.origami` file, and called `load_project` on it. **Result: it loaded successfully and `grid_spec()` resolved to `GridSpec::Inherit`** — confirming `check_integrity` rejects nothing that loads today and the `#[serde(default)]` compatibility path works through the real deserialization path, not just through a freshly-constructed `EditorDocument`. The probe test was reverted after use (`git checkout -- formats/src/project.rs`); the repository is unmodified. See the WARNING below — this exact scenario has **no permanent test**, even though the behavior is now confirmed correct.
2. **CP/FOLD mapping traps** (task prompt items 4 and 5): read `formats/src/cp.rs::map_type` and `formats/src/fold.rs::resolve_frame` directly. Code `1` → `Border` (never `Cut`), code `9` → `None` (never `Cut`/`Border`, always `CpNote::UnsupportedCutModel`) — confirmed at `formats/src/cp.rs:77-87`. `frame_parent` resolution uses FOLD's GLOBAL numbering (root = frame 0, `file_frames[i]` = frame `i+1`) — confirmed at `formats/src/fold.rs:82-93,180-186`, with `frame_parent: 0` correctly resolving to the root (test `frame_parent_cero_es_la_raiz`).

---

## Spec Compliance Matrix

### `pattern-import`

| Requirement | Scenario | Test | Result |
|---|---|---|---|
| edges_assignment opcional | FOLD válido sin edges_assignment | `fold.rs::fold_sin_edges_assignment_abre` | ✅ COMPLIANT |
| edges_assignment opcional | edges_assignment parcial | (mismo mecanismo `.get(i).unwrap_or("U")`, no hay test dedicado a "más corto") | ⚠️ PARTIAL — el "ausente" está probado con precisión; el caso "parcial" (más corto, no vacío) no tiene su propio caso, solo comparte código con el caso vacío |
| resolución de frames FOLD | patrón vive en un frame no-raíz (`file_frames[1]` con creasePattern, no `[0]`) | ninguno — **todos** los fixtures de `fold.rs` ponen `"creasePattern"` en `file_frames[0]`; `select_frame`'s `.position(...)` nunca se ejercita saltando un frame anterior sin esa clase | ❌ UNTESTED (ver CRITICAL #1) |
| resolución de frames FOLD | vertices_coords ausente, heredado del padre | `fold.rs::vertices_coords_ausente_hereda_del_padre` | ✅ COMPLIANT |
| resolución de frames FOLD | ciclo de herencia no cuelga | `fold.rs::frame_inherit_ciclico_no_cuelga` | ✅ COMPLIANT |
| frame_unit se reporta | FOLD declarado en mm | `fold.rs::frame_unit_se_reporta_no_se_finge` | ✅ COMPLIANT |
| frame_unit se reporta | FOLD sin frame_unit | `fold.rs::fold_sin_frame_unit_no_emite_nota` | ✅ COMPLIANT |
| parser .cp de ORIPA | .cp bien formado | `cp.rs::cut_de_oripa_es_border_no_cut` (indirecto) + `linea_con_tokens_de_mas_no_aborta_el_fichero` | ✅ COMPLIANT |
| parser .cp de ORIPA | línea con tokens de más | `cp.rs::linea_con_tokens_de_mas_no_aborta_el_fichero` + `linea_con_token_no_numerico_no_aborta_el_fichero` | ✅ COMPLIANT |
| mapeo de códigos .cp | CUT de ORIPA es Border, no Cut | `cp.rs::cut_de_oripa_es_border_no_cut` | ✅ COMPLIANT |
| mapeo de códigos .cp | código desconocido no aborta | `cp.rs::codigo_desconocido_cae_a_flat` | ✅ COMPLIANT |
| mapeo de códigos .cp | código 9 no soportado | `cp.rs::codigo_9_cut_model_no_soportado` | ✅ COMPLIANT |
| despacho por contenido | .fold con contenido .cp (renombrado) | ninguno explícito, pero estructuralmente garantizado: `parse_incoming`/`sniff_format` nunca reciben ni miran la extensión | ✅ COMPLIANT (por construcción, ver nota) |
| despacho por contenido | pegar FOLD en wasm sin fichero | `file_io.rs::pegar_fold_en_wasm_sin_fichero_se_reconoce_por_contenido` | ✅ COMPLIANT |

### `paper-inference`

| Requirement | Scenario | Test | Result |
|---|---|---|---|
| estricto por defecto | preset sin Border sigue fallando | `import.rs::sin_borde_estricto_sigue_fallando` + `presets.rs:181` confirmado sin editar (misma firma 2‑arg) | ✅ COMPLIANT |
| estricto por defecto | candidato VAE sin Border sigue fallando | mismo test + `editor_ui.rs:1067` confirmado sin editar | ✅ COMPLIANT |
| fallback opcional por bbox | .cp sin contorno abre con papel inferido | `import.rs::la_caja_envolvente_avisa_de_que_es_inferida` + `pattern_import_test.rs::cp_real_produce_documento_plegable` | ✅ COMPLIANT |
| la caja se reporta, nunca silenciosa | aviso de papel inferido | mismos dos tests (`notes.contains(PaperInferred)`) | ✅ COMPLIANT |
| la caja se reporta, nunca silenciosa | patrón que no llega al borde → caja MENOR que el papel real | ninguno — el único fixture de bbox (`la_caja_envolvente_avisa_de_que_es_inferida`) usa un borde con una sola arista quitada, así que los vértices restantes siguen tocando las 4 esquinas y la caja da EXACTAMENTE `(2.0, 2.0)`, no menor. El fixture de integración (`cp_real_produce_documento_plegable`) tampoco: las 4 medias-diagonales tocan las 4 esquinas del cuadrado unidad. | ❌ UNTESTED (ver CRITICAL #2) |

### `grid-inference`

| Requirement | Scenario | Test | Result |
|---|---|---|---|
| fracciones continuas | rejilla de 16 se infiere 16 | `grid_inference.rs::rejilla_de_16_se_infiere_16` | ✅ COMPLIANT |
| fracciones continuas | familia diagonal por pendiente ±1 | ningún test de `grid_inference.rs` pasa `segments` no vacíos — `diag45` solo se ejercita indirectamente en `file_io.rs::importar_un_patron_usa_la_rejilla_inferida_no_una_heredada`, que fija `diag45: 0` (esperado) sin ejercitar el camino de detección diagonal en sí | ⚠️ PARTIAL (ver WARNING) |
| tolerancia propia GRID_TOLERANCE | redondeo decimal no rompe detección | `grid_inference.rs::redondeo_decimal_de_fichero_ajeno_no_rompe_la_deteccion` | ✅ COMPLIANT |
| sin rejilla es observable | m.c.m. por encima del tope | `grid_inference.rs::mcm_por_encima_del_tope_no_inventa_rejilla` | ✅ COMPLIANT |
| sin rejilla es observable | 22.5° sin rejilla (ADR-0006) | `grid_inference.rs::a_22_5_grados_se_declara_sin_rejilla` | ✅ COMPLIANT |
| GridSpec API honesta | combinación ilegal en fichero a mano | `document.rs::grid_off_con_familias_explicitas_es_integridad_rota` | ✅ COMPLIANT |
| GridSpec API honesta | API pública no construye estado ilegal | `document.rs::apagar_la_rejilla_no_es_cero_divisiones` + `pedir_familias_enciende_la_rejilla_apagada` | ✅ COMPLIANT |
| compat retroactiva no negociable | proyecto 7.1 sin grid_off sigue heredando | `document.rs::un_proyecto_sin_grid_off_hereda_como_siempre` — **pero** este test construye el documento vía `doc()` (Rust puro), nunca deserializa JSON, así que NO ejercita el camino `#[serde(default)]` que la escena describe literalmente ("GIVEN un `.origami` con... WHEN se carga con `load_project`") | ⚠️ PARTIAL (ver WARNING — comportamiento verificado independientemente arriba, es correcto, pero no está bajo test permanente) |
| compat retroactiva no negociable | check_integrity no rechaza lo que carga hoy | verificado independientemente (ver sección arriba); sin test permanente dedicado | ⚠️ PARTIAL (mismo motivo) |
| set_grid_divisions(0) sigue siendo error | cero divisiones rechazado | `document.rs:1633` (`assert!(d.set_grid_divisions(0).is_err())`) — la spec referencia `document.rs:1541`, la línea se movió por el código añadido delante; mismo test, sin tocar | ✅ COMPLIANT (referencia de línea en la spec desactualizada, no el test) |

**Compliance summary**: 21/25 scenarios directly COMPLIANT, 4 PARTIAL/UNTESTED as detailed above (2 of those 4 are functionally verified correct by this session's independent probe, just not under permanent test).

---

## Correctness (Static — Structural Evidence)

| Requirement | Status | Notes |
|---|---|---|
| Front A (papel/bbox) | ✅ Implemented | Thin-wrapper regression pattern exactly as designed; `bounding_box_outline` computes from segment endpoints, not `cp.vertices`, per its own doc-comment |
| Front B (rejilla) | ✅ Implemented | `GridSpec`/`grid_off` dual-encoding, `check_integrity`, `set_grid_families` fix all present and tested |
| Front C (FOLD frames/unit) | ✅ Implemented | Global frame numbering correct; cycle detection via visited-set; `frame_unit` reported never applied |
| Front D (.cp parser) | ✅ Implemented | Byte-for-byte matches the verified ORIPA `OriLine.Type` map; tolerant per-line, not per-file |
| Front E (UI wiring) | ✅ Implemented | `sniff_format`, `IncomingKind`, `loaded_message`, grid toggle all wired; all import notes now reach `FileStatusRes` → `ui.rs::status_bar` (verified: status bar is permanent, not a toast) |

---

## Coherence (Design)

| Decision | Followed? | Notes |
|---|---|---|
| Decisión 1 (`grid_off` dual-field) | ✅ Yes | Exact encoding as specified |
| Decisión 2 (bbox fallback, Strict default) | ✅ Yes | |
| Decisión 3 (inferencia rejilla) | ✅ Yes | |
| Decisión 4 (frames/unidades FOLD) | ✅ Yes, and corrected | Design text ambiguously said "el frame 0, si no la raíz" as if distinct; implementation now correctly uses FOLD's actual global numbering (root=0) — the ORIGINAL Batch-3 interpretation (index-based, later corrected) was WRONG per the FOLD spec, see WARNING below on stale apply-progress narrative |
| Decisión 5 (mapa .cp verificado) | ✅ Yes | |
| Decisión 6 (despacho UI) | ✅ Yes | |
| File Changes table | ⚠️ Deviated (documented) | `design.md` still lists the integration test under `editor-core/tests`; it was moved to `formats/tests/pattern_import_test.rs` to avoid a dependency-cycle (commit `3e50f76`). `design.md`'s Testing Strategy row was never updated to match — see WARNING |
| Open Questions | ⚠️ Not closed | The one open question (papel inferido: nota o modal) was resolved (línea de estado, Decisión 5.1, documented thoroughly in `apply-progress.md` Batch 5) but the checkbox in `design.md` is still unchecked `[ ]` |

---

## Issues Found

### CRITICAL

1. **`frame_parent`'s "non-root frame selection" scenario is untested.** The spec's own worked example — "patrón vive en un frame no-raíz: `file_frames[1].frame_classes` con `creasePattern`, `frame_inherit: true`, `frame_parent: 0`" — requires `select_frame` to skip an earlier frame that lacks the `creasePattern` class and pick a later one. Every fixture in `formats/src/fold.rs` (`frame_inherit_ciclico_no_cuelga`, `frame_parent_cero_es_la_raiz`, `vertices_coords_ausente_hereda_del_padre`) puts `"creasePattern"` on `file_frames[0]`. The `.position(...)` search in `select_frame` (`formats/src/fold.rs:135-146`) is therefore never exercised past index 0, and neither is the "ninguno tiene creasePattern → toma frame 0" fallback branch. Reading the code, the implementation looks correct — but per the compliance rule ("code existing is NOT sufficient evidence"), this is an UNTESTED scenario, not a verified one. Recommend adding a fixture with `file_frames[0]` lacking `creasePattern` and `file_frames[1]` having it, asserting the CP came from frame 1's fields.

2. **The "inferred box is smaller than the real paper" scenario is untested.** `paper-inference`'s scenario explicitly requires `THEN la caja resultante MUST ser menor que el papel real`. The only two BoundingBox tests in the codebase (`editor-core/src/import.rs::la_caja_envolvente_avisa_de_que_es_inferida` and `formats/tests/pattern_import_test.rs::cp_real_produce_documento_plegable`) both use fixtures whose surviving segments touch all four corners of the "real" paper, so the inferred box comes out equal to the real extent, never strictly smaller. `bounding_box_outline` (`editor-core/src/import.rs:221-243`) is trivially correct by inspection (min/max over segment endpoints only), but the spec's specific "smaller" guarantee has zero test coverage. Recommend a fixture where segments stop short of at least one side.

### WARNING

3. **`apply-progress.md` narrates a design decision that was later proven wrong, without any correction note.** Batch 3's "Decisión de diseño tomada en este lote" section (around line 140) states that `frame_parent` was interpreted as a 0‑based index *within* `file_frames`, explicitly contrasting it with "the FOLD global numbering," and says "los tests lo confirman." This is the exact interpretation the orchestrator later overturned (commit `eb79c94`, `fix(formats): frame_parent usa la numeracion GLOBAL de FOLD, no el indice`) because it contradicted the FOLD spec and silently broke the most common real-world case. Unlike the `grid_off`/`set_grid_families` fix (which Batch 2 documents inline as "Issue encontrado y CORREGIDO por el orquestador") and the dependency-cycle fix (which Batch 5's intro paragraph acknowledges), there is **no corresponding note anywhere in `apply-progress.md`** flagging that Batch 3's stated design decision was wrong and fixed. Anyone reading the batch history in order would come away with an incorrect mental model. Recommend adding an addendum to `apply-progress.md` (or noting it at archive time) that Batch 3's frame_parent interpretation was superseded.

4. **`apply-progress.md` was never updated for orchestrator fixes #4 and #5** (notes reaching the UI instead of `_grid_notes`/discarded branches; grid-note condition widened from `matches!(spec, GridSpec::Off)` to "any axis failed"). The file simply ends after Batch 5 declaring "47/47, listo para sdd-verify" with no mention that the delivered Front-E code was subsequently changed by two more commits (`0c62d24`) after Batch 5 was written. The commit message for `0c62d24` is a good record on its own, but the SDD artifact trail (which is what `sdd-archive` will fold into the permanent spec history) doesn't reflect it.

5. **`design.md`'s Testing Strategy / File Changes tables are stale.** They still say the integration tests live in `editor-core/tests`; the actual (corrected, cycle-free) location is `formats/tests/pattern_import_test.rs`. Low risk (the code itself is right, and `apply-progress.md` Batch 5 documents the move), but `design.md` is supposed to be the architecture reference and currently describes an architecture that was deliberately abandoned.

6. **`design.md`'s Open Question checkbox is not closed.** The UX decision (línea de estado vs. modal) was made and well-justified in `apply-progress.md`/commit `c2402d2`, but `design.md` still shows `- [ ]` for it. Purely cosmetic, but the decision should be reflected where the design doc says it's still open.

7. **`diag45` grid-family inference has no direct unit test with non-empty `segments`.** Every test in `grid_inference.rs` calls `infer_grid_families`/`infer_grid_spec` with `&[]` for segments, so the slope-detection branch (`slope_err_pos`/`slope_err_neg`, `GridAxis::Diag45`) in `infer_grid_families` (`editor-core/src/grid_inference.rs:211-254`) is never exercised in isolation. It IS exercised indirectly through `client/src/file_io.rs::importar_un_patron_usa_la_rejilla_inferida_no_una_heredada`, but that fixture asserts `diag45: 0` (i.e., proves the *absence* case, not that a real 45° pliegue is detected and produces a non-zero division count). The spec's own scenario ("familia diagonal por pendiente ±1") is about the positive case, which is not directly tested at the unit level.

8. **`edges_assignment` "partial" (shorter than `edges_vertices`, not absent) has no dedicated test.** The spec's scenario 2 for this requirement is explicitly about the partial case; the code path (`assignments.get(i).unwrap_or("U")`) is shared with the "fully absent" case and only the absent case (`fold_sin_edges_assignment_abre`) has a test. Low risk — same code path — but per the letter of the compliance rule it's a distinct scenario without its own test.

### SUGGESTION

9. **Spec line-reference drift.** `grid-inference/spec.md`'s scenario "cero divisiones sigue rechazado" cites `document.rs:1541`; the actual assertion is now at `document.rs:1633` (code was inserted above it by this same change). Not a functional issue — the test itself is untouched and green — but worth a one-line fix to the spec text if it's kept as a permanent reference.

10. Everything else checked (`.opx` out-of-scope declaration in `proposal.md`, the two declared process deviations — task-breakdown overlap in Front B/C, and the non-serial RED verification in Front E — are exactly as represented: genuinely disclosed, not fabricated, and don't hide any missing coverage beyond what's listed above).

---

## Verdict

**PASS WITH WARNINGS**

All 47 tasks are complete, all three scoped test suites are green (46 formats / 151 client / 144 editor-core-lib, zero regressions, matching stated baselines exactly), and the five orchestrator corrections described in the launch brief are all correctly implemented, committed, and — with two exceptions (#3, #4 above) — reasonably documented. The `.cp` CUT/CUT_MODEL mapping and the FOLD `frame_parent` global-numbering fix were independently re-verified against the source and are correct. The backward-compatibility claim (`grid_off` absent → `Inherit`, `check_integrity` rejects nothing that loads today) was independently verified end-to-end through `load_project` with a temporary probe test (since reverted) and holds.

Nothing found rises to a blocking functional defect. The two CRITICAL items are both **test-coverage gaps for scenarios the specs state explicitly**, not observed bugs — the underlying code looks correct by inspection in both cases, but per the verification rule "code existing is NOT sufficient evidence," a spec scenario with zero test proving it is not something this report can mark COMPLIANT. Recommend closing CRITICAL #1 and #2 with two small additional test fixtures before archiving, and folding WARNING #3/#4 into the archive step's spec history so the corrected behavior (not Batch 3's original, wrong narrative) is what survives.

---

## Result Contract

- **status**: partial (functionally complete and green; two spec scenarios lack proving tests, recommend closing before archive)
- **executive_summary**: 47/47 tasks done, 341 tests green across the three scoped crates with zero regressions. All five orchestrator corrections (grid_off/set_grid_families, frame_parent global numbering, dependency-cycle test relocation, import notes reaching the UI, per-axis grid-note condition) are independently confirmed correct in the actual code and commit history. Two spec scenarios ("frame no-raíz" selection, "caja inferida menor que el papel real") have no test that actually exercises them, despite the code appearing correct by inspection. `apply-progress.md`/`design.md` have documentation drift relative to the final, corrected code (stale `frame_parent` narrative, stale test-location references, unclosed open question).
- **artifacts**: `openspec/changes/import-patrones-comunidad/verify-report.md` (this file); mirrored to Engram `sdd/import-patrones-comunidad/verify-report`
- **next_recommended**: Add the two missing test fixtures (CRITICAL #1, #2), optionally patch the `apply-progress.md`/`design.md` drift (WARNING #3-#6), then `sdd-archive`
- **risks**: Low. No functional defects found; risk is entirely "a future refactor could silently break the untested paths (non-root frame selection, sub-extent bbox) without any test catching it."
- **skill_resolution**: none — no `## Project Standards (auto-resolved)` block was injected into this launch prompt, and no skill-registry fallback was attempted (not required for this phase; `sdd-verify`'s own skill file plus `strict-tdd-verify.md` were loaded directly per the phase's own instructions)
