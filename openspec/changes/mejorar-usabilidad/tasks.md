# Tareas: mejorar la usabilidad antes de la v0.2.0

Strict TDD: RED (test nombrado, falla) → GREEN → REFACTOR. Un commit convencional por hallazgo. Tests: `CARGO_TARGET_DIR='F:\cargo-target\origami' cargo test -p <crate> --profile ci --lib <filtro>` (nunca debug; nunca reenlazar el .exe).

## Lote A (client, formats)

- [x] A.1 #1 RED `window_plugin_fits_canvas` en `client/src/main.rs`/plugin; GREEN `fit_canvas_to_parent: true`.
- [x] A.2 #5 RED `formats/src/pdf.rs`: bytes contienen `0xB7`/`0xF1`/`0xE1`, sin `EF BF BD`; GREEN `Content.buf: Vec<u8>`, `assemble(&[u8])`, pie acentuado; migrar tests a bytes.
- [x] A.3 #3 RED `undo_after_reset_refits_view` y `undo_same_paper_keeps_view` (`run_system_once`); GREEN `view_after_history` en `editor_ui.rs`.
- [x] A.4 #2 RED `new_project_not_renaming` y `click_title_starts_rename`; GREEN quitar `begin_rename`/`rename_on_open` (`projects_ui.rs`, `project_session.rs`).
- [x] A.5 #18 RED ancho del indicador igual en «Guardado/Sin guardar/Guardando…» (egui headless); GREEN ancho fijo con `layout_no_wrap`.
- [x] A.6 #17 RED `durability_view(BestEffort, ack=false)` ⇒ `footer.text == None`; GREEN `Footer.text: Option<&str>` (`web_storage.rs`, `web_durability.rs`).
- [x] A.7 Cierre: fmt, clippy `-p client -p formats`, tests, push, `graphify update .`.

## Lote B (client)

- [x] B.1 #7+#8 RED panel con `progress_text` de 200 caracteres ⇒ `rect.width() <= 360` y test de `ScrollArea` anidado; GREEN `width_range(220..=360)`, `ScrollArea::vertical().auto_shrink([false,false])`, `horizontal_wrapped` (`editor_panels.rs`, `mv_assign_ui.rs:1223,1370`).
- [x] B.2 #4 RED `HELP`: sin duplicados, con «PDF», sin `disenar|muneco|patron `, G filtrada sin IA; GREEN `HELP: &[HelpRow]` + `egui::Grid` (`ui_panel.rs`, `ui.rs`).
- [x] B.3 #9 RED `loaded_status_expires_after_8s` (error se conserva) y sin «tecla E»; GREEN `LOADED_PREFIX` + `expire_loaded_status` (`file_io.rs`).
- [x] B.4 Cierre del lote (como A.7).

## Lote C (client, formats, figure-protocol)

- [x] C.1 #14 RED `feedback_note(EditNote)` sin prefijo y `!is_rejected`; GREEN variante `EditNote` (`editor.rs`, `ui_panel.rs`, `editor_ui.rs`).
- [x] C.2 #12a RED `NeedsAssignment` en `feedback_note` (ámbar, botón sin teñir); GREEN variante y texto.
- [x] C.3 `refactor`: bundle `EditorOverlay` (`SystemParam`: foco, vista, mv, marcas) para `draw_editor`; los tests existentes siguen verdes.
- [x] C.4 #12b (commit propio) RED `editor_build_unassigned_needs_assignment` (`!is_computing()`, sin tarea) y `scroll_to_mv_section`; GREEN pre-chequeo `doc_looks_unassigned` en `editor_build` y `editor_fold_physics`.
- [x] C.5 #12c RED `drive_once_unassigned_fails_now` (`Failed`, sin cálculo) y `go_assign_clears_rejection_and_focus`; GREEN `fail_now(NEEDS_ASSIGNMENT)`, `PanelAction::GoAssign` (`build_task.rs`, `app.rs`, `final_figure_ui.rs`); «Ir al editor» solo en el panel 3D.
- [x] C.6 #6 RED `show_foreign_clears_shows_document`, `record_restores`, `drives_paper(..,false)==false`; GREEN `show_foreign` en preset/candidato/VAE y leyenda (`app.rs:1005,1083,1217`, `track_systems.rs`, `final_figure*.rs`).
- [x] C.7 #10 RED ninguna salida de `failure_message` casa `". [a-záéíóú]"`; `item_line` sin `(x, y)`; GREEN textos en `figure-protocol/src/assign.rs:441`, `final_figure.rs`, `mv_assign_ui.rs` (PROTOCOL sigue en 7).
- [x] C.8 #15 RED `formats`: `unsupported_from_svg(TracedImage)` ⇒ `SvgTracedImage`; RED client: abre `ImportAlert`; GREEN `detect.rs`; otro error no cambia.
- [x] C.9 Cierre del lote (como A.7, añadir `-p figure-protocol`).

## Lote D (client)

- [x] D.1 #11 RED `group_items` (orden, cuenta «529 …», primer foco) y `mark_emphasis` (solo el enfocado a plena opacidad); GREEN en `final_figure_ui.rs`.
- [x] D.2 #13 RED `focus_radius(half_extent)` proporcional y color cian; GREEN cruz con doble anillo (`editor_ui.rs`).
- [x] D.3 #20 RED `marks_hidden_paints_nothing`, defecto VISIBLE; GREEN `MarksVisibleRes` + casilla «Ver marcas»; Maekawa oculto si sin asignar.
- [x] D.4 #16 RED secuencia `tick`: Regenerate, Skip, Regenerate (≥60 s) y miniatura en blanco no cambia `revision`; GREEN `autosave_thumb(age)` (`project_session.rs`).
- [x] D.5 Cierre del lote (como A.7).

## Lote E — hallazgos de la QA headless

- [x] E.1 Aviso de importación obsoleto: RED una importación nueva (y abrir otro proyecto) retira los avisos de la anterior; GREEN `Notice.from_import` + `clear_import_notices` (`projects_ui.rs`).
- [x] E.2 «Abrir» llevaba al proyecto anterior: RED solo queda un «Abrir» a la vista, el del último importado (causa: los avisos de dos importaciones convivían); mismo GREEN que E.1.
- [x] E.3 «Documento cargado» con mayúscula (`LOADED_PREFIX`, `file_io.rs`); la caducidad sigue.
- [x] E.4 Aviso del papel rígido sin jerga ni mayúsculas sin tilde (`editor_ui.rs`, ayuda en `ui_panel.rs`); guardia `visible_physics_notices_have_no_jargon_nor_missing_accents`.
- [x] E.5 Cierre del lote (fmt, clippy, tests, push, graphify, trunk build).

## Lote V: verificación

- [x] V.1 `trunk build --release --locked` en `client/` (mismo `CARGO_TARGET_DIR`).
- [x] V.2 agent-browser headless a 1024×640 y 1600×900: #1, #7, #8, #17, #18, con capturas.
- [ ] V.3 Prueba manual del usuario (escritorio y web). Nota: prueba manual del usuario pendiente: C1, C4, C5 y cruz cian.
- [x] V.4 PR a staging con CI en verde. Nota: PR #15 abierto, CI 11/11 en verde.
