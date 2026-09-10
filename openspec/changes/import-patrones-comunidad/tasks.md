# Tasks: Importar patrones de la comunidad (.cp y FOLD)

## Phase 1: Front A — papel (`editor-core/src/import.rs`)
- [x] 1.1 RED `sin_borde_estricto_sigue_fallando` — CP sin Border → `UnsupportedPaperShape` (regresión).
- [x] 1.2 RED `la_caja_envolvente_avisa_de_que_es_inferida` — `document_from_crease_pattern_with(cp, ImportOptions{BoundingBox})` (tipos no existen).
- [x] 1.3 GREEN `ImportOptions`, `PaperFallback{Strict,BoundingBox}`, `ImportOutcome{document,notes}`, `ImportNote::PaperInferred{from_bbox}`, `document_from_crease_pattern_with` (bbox axis-aligned); firma original intacta.
- [x] 1.4 Sin editar: `presets.rs:181`, `editor_ui.rs:1067` siguen en la función original.
- [x] 1.5 Commit `feat(editor-core): fallback de papel por caja envolvente`.

## Phase 2: Front B — rejilla (`editor-core/src/document.rs`, nuevo `grid_inference.rs`)
- [x] 2.1 RED `un_proyecto_sin_grid_off_hereda_como_siempre` — `grid:{0,0,0}` sin `grid_off` → `Inherit`.
- [x] 2.2 GREEN `grid_off: bool` `#[serde(default)]`, `enum GridSpec{Inherit,Off,Explicit}`, `grid_spec()`/`set_grid_spec()`.
- [x] 2.3 RED `apagar_la_rejilla_no_es_cero_divisiones` — `set_grid_spec(Off)` → ceros, sin `set_grid_divisions`.
- [x] 2.4 GREEN implementar `set_grid_spec(Off)`.
- [x] 2.5 RED `grid_off_con_familias_explicitas_es_integridad_rota` — `check_integrity` rechaza la combinación ilegal.
- [x] 2.6 GREEN extender `check_integrity` (document.rs:642).
- [x] 2.7 Sin editar: `zero_divisions_turns_a_single_family_off` y `document.rs:1541` siguen verdes.
- [x] 2.8 RED `rejilla_de_16_se_infiere_16` (`grid_inference.rs` no existe).
- [x] 2.9 GREEN crear `grid_inference.rs`: fracciones continuas (tope 512), `GRID_TOLERANCE=1e-6`, m.c.m. por eje; `mod grid_inference;`.
- [x] 2.10 RED `a_22_5_grados_se_declara_sin_rejilla` — familia en 0 + `NoGridDetected`. (Ver desviación: la implementación de 2.9 ya cubría el caso — el test pasó sin RED real.)
- [x] 2.11 GREEN pendiente ±1 para `diag45`; sin fracción válida → `NoGridDetected`; sin familias → `GridSpec::Off`. (Ya implementado en 2.9; sin código nuevo.)
- [x] 2.12 RED `mcm_por_encima_del_tope_no_inventa_rejilla` — m.c.m. > 512. (Misma desviación: ya cubierto por 2.9.)
- [x] 2.13 GREEN `checked_mul` con corte al pasar 512. (Ya implementado en 2.9 (`lcm_capped`); sin código nuevo.)
- [x] 2.14 Commit `feat(editor-core): inferencia de rejilla por fracciones continuas`.

## Phase 3: Front C — FOLD (`formats/src/fold.rs`, depende de A)
- [x] 3.1 RED `fold_sin_edges_assignment_abre` — sin `edges_assignment`, aristas `Flat`.
- [x] 3.2 GREEN quitar `.ok_or(MissingField)` (fold.rs:100); ausente/parcial → `Flat`.
- [x] 3.3 RED `frame_inherit_ciclico_no_cuelga`.
- [x] 3.4 GREEN resolver `file_frames`/`frame_inherit`/`frame_parent` campo a campo con visitados; selección `creasePattern` → frame 0 → raíz.
- [x] 3.5 RED `vertices_coords_ausente_hereda_del_padre` (cubierta por 3.4).
- [x] 3.6 RED `frame_unit_se_reporta_no_se_finge` — `"mm"` → `ImportNote::DeclaredUnit`, sin reescalar.
- [x] 3.7 GREEN leer `frame_unit`, emitir `DeclaredUnit`, nunca convertir a escala.
- [x] 3.8 Commit `fix(formats): asignación opcional, frames y frame_unit en FOLD`.

## Phase 4: Front D — `.cp` (`formats/src/cp.rs`, depende de A y B)
- [x] 4.1 RED `cut_de_oripa_es_border_no_cut` (`cp.rs` no existe).
- [x] 4.2 GREEN crear `cp.rs`, parser 5 tokens/línea, mapa `0→Flat,1→Border,2→Mountain,3→Valley,4→Flat,9→no soportado,resto→Flat`; `pub mod cp;`.
- [x] 4.3 RED `codigo_desconocido_cae_a_flat` (cubierta por 4.2).
- [x] 4.4 RED `linea_con_tokens_de_mas_no_aborta_el_fichero`.
- [x] 4.5 GREEN línea con ≠5 tokens o no numérico: error propio, sin abortar el fichero.
- [x] 4.6 RED `codigo_9_cut_model_no_soportado`.
- [x] 4.7 GREEN código 9 → "no soportado" explícito, nunca `Cut`.
- [x] 4.8 Integration RED: `.cp` real → documento plegable (`editor-core/tests`).
- [x] 4.9 GREEN cablear `cp::parse` → `document_from_crease_pattern_with(BoundingBox)`.
- [x] 4.10 Integration: round-trip FOLD sin regresión (tras Front C; ajustar si rompió).
- [ ] 4.11 Commit `feat(formats): parser .cp de ORIPA`.

## Phase 5: Front E — UI (`client/src/file_io.rs`, `ui.rs`, `editor_panels.rs`, depende de C y D)
- [ ] 5.1 Decisión UX diferida: aviso de papel inferido, ¿línea de estado o modal? Registrar en el commit; no bloquea el resto.
- [ ] 5.2 GREEN `FileAction::ImportPattern` sustituye `ImportFold` (file_io.rs:336), menú «Importar patrón…» (ui.rs:314), filtro `["fold","cp"]`.
- [ ] 5.3 GREEN `sniff_format()`: `{`→FOLD, si no primer token entero pequeño→`.cp`.
- [ ] 5.4 RED `pegar_fold_en_wasm_sin_fichero_se_reconoce_por_contenido`.
- [ ] 5.5 GREEN `as_project: bool` → `IncomingKind{Project,Pattern}` (file_io.rs:61,408); `parse_incoming` (341,418) usa `sniff_format`.
- [ ] 5.6 GREEN sustituir `document.0.grid_divisions()` (341/418) por la rejilla INFERIDA (Front B) al importar un patrón.
- [ ] 5.7 GREEN control «sin rejilla» en `editor_panels.rs:761-780` reflejando `GridSpec::Off`.
- [ ] 5.8 Sin editar: `editor_ui.rs:2397`, `snapping.rs:196,285` ya manejan `None`.
- [ ] 5.9 Commit `feat(client): entrada única de importación con olfateo de contenido`.
