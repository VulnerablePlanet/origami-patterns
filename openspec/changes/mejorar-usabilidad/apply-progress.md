# Apply-progress: mejorar-usabilidad

Modo: Strict TDD. Lotes A y B completos. Lotes C, D y V pendientes.

## Evidencia del ciclo TDD (lote A)

| Tarea | Test(s) | RED | GREEN | Triangulacion / refactor |
|---|---|---|---|---|
| A.1 #1 | `window_plugin_fits_canvas` | fallaba (`fit_canvas_to_parent` false) | `fit_canvas_to_parent: true` | estructural: una sola salida posible |
| A.2 #5 | `legend_middle_dot_is_the_latin1_byte`, `legend_accents_are_latin1_bytes`, `ascii_legend_text_is_unchanged` | 2 fallaban (sin 0xB7, con EF BF BD; sin 0xF1/0xE1) | `Content.buf: Vec<u8>`, `assemble(&[u8])`, pie acentuado | tests existentes migrados a bytes (`has_bytes`); `content_stream_length_is_exact` sobre bytes |
| A.3 #3 | `undo_after_reset_refits_view`, `undo_same_paper_keeps_view`, `view_after_history_only_drops_it_when_the_extent_changes` | no compilaba (`view_after_history` inexistente) | `view_after_history` + `EditorViewRes` en `editor_undo_redo` | dos caminos (papel distinto/igual) + 4 casos en el puro |
| A.4 #2 | `new_project_not_renaming` (adopt_opened), `click_title_starts_rename`, `click_title_read_only_does_not_rename`, `new_project_title_is_not_in_edit_mode` | `new_project_not_renaming` y `click_title_starts_rename` fallaban (con `double_clicked` real) | quitar `rename_on_open`/`just_created`/`begin_rename` al abrir; `clicked()` | solo lectura no renombra; test e2e de `app_screen` reescrito |
| A.5 #18 | `save_indicator_width_is_equal_in_all_states` | fallaba con el ancho del propio texto | `indicator_slot_width` (max de los 5 textos, `layout_no_wrap`) + `add_sized` | comprueba tambien >= texto mas largo |
| A.6 #17 | `best_effort_with_notice_hides_footer_text` | no compilaba (`text: &str`) | `Footer.text: Option<&str>`; `None` si `notice` | tests existentes (ack true / None / memoria / persistente) conservan `Some` |

## Commits

c4834e1 A.1 · ca316d9 A.2 · c6396af A.3 · fda8d83 A.4 · 92f04a2 A.5 · efa300d A.6 · cierre (fmt, clippy allow, tests adaptados)

## Desviaciones

- A.3: `editor_undo_redo` pasa de 7 a 8 parametros: `#[allow(clippy::too_many_arguments)]` (convencion del repo, como `editor_camera`).
- A.4: ademas de quitar `rename_on_open`, se quito `just_created` (campo huerfano) y se actualizo `client/tests/schedules.rs` y el test e2e de `app_screen`.
- A.2: ademas de «·», se acentuaron «montaña» y «página» (design: pie acentuado).

## Evidencia del ciclo TDD (lote B)

| Tarea | Test(s) | RED | GREEN | Triangulacion / refactor |
|---|---|---|---|---|
| B.1 #7+#8 | `panel_width_is_bounded_with_long_content`, `panel_scrolls_content_taller_than_the_window` (editor_panels), `progress_row_wraps_inside_the_available_width` (mv_assign_ui) | no compilaba (`editor_side_panel`, `progress_row`); tras la 1a implementacion (`ScrollArea::vertical` directo) el ancho medido fue 1408 > 360 | `editor_side_panel` (width_range 220..=360, ScrollArea en hijo recortado, `allocate_rect`) + `progress_row` con `horizontal_wrapped` | mutacion: `horizontal` en `progress_row` => 1479 px, falla |
| B.2 #4 | `help_has_no_duplicated_descriptions`, `help_mentions_pdf_import`, `help_text_is_accented_not_ascii_stand_ins`, `help_grid_wraps_long_descriptions_inside_the_width`, `sin_ia_la_ayuda_no_menciona_la_tecla_g` (migrado) | no compilaba (`HelpRow`, `HELP`, `help_grid`) | `HELP: &[HelpRow]` + `help_grid` (`egui::Grid`) en `ui.rs` | test ASCII-only retirado de `labels_announce_shortcut_and_are_ascii` (solo etiquetas); needle `montana` -> `montaña` |
| B.3 #9 | `loaded_status_expires_after_8s`, `errors_are_kept_and_a_new_loaded_message_restarts_the_clock`, `loaded_message_does_not_mention_the_e_key` | no compilaba (`expire_loaded_status`, `LOADED_PREFIX`) | `LOADED_PREFIX`, `LOADED_STATUS_SECS`, sistema con `Local` | error no caduca; mensaje nuevo reinicia la cuenta |

Commits lote B: 977890a B.1 · e18a34a B.2 · B.3 (ver git log) · cierre.

Desviaciones lote B:
- B.1: el diseño afirmaba que `ScrollArea::vertical().auto_shrink([false,false])` + `width_range` sostiene el limite. MEDIDO FALSO en egui 0.33.3: en la direccion no desplazable `auto_shrink false` hace `max(content)` (scroll_area.rs:1121) y el `rect` del panel crece. Solucion: dibujar el ScrollArea en un `ui.new_child` recortado al rect disponible y reservar solo ese rect.
- B.2: `HELP_LINES`/`help_lines*` sustituidos por `HELP`/`help_rows*`; la ayuda pasa de monoespaciada a proporcional (claves en monospace). Secciones reagrupadas.
- B.3: «sesión recuperada (tecla E…)» tambien pierde la pista de la tecla E (no caduca).
