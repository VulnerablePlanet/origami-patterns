# Informe de verificación: mejorar-usabilidad

**Modo**: Strict TDD · **Rama**: `feat/mejorar-usabilidad` (HEAD 39c3c8d, PR #15 a staging, CI 11/11 verde) · **Almacén**: openspec

## Completitud

Tareas A.1–E.5 y V.1–V.2 marcadas `[x]`. Pendientes: V.3 (prueba manual del usuario) y V.4 (PR con CI en verde: el PR #15 existe y el CI está verde; falta solo marcar la casilla). Ninguna tarea de código incompleta.

## Ejecución

Build: no se reconstruyó (instrucción; 4 `origami-patterns.exe` en ejecución). La compilación de los tests (`--profile ci`) cubre el tipado; apply-progress registra fmt, clippy `-D warnings` y `trunk build --release` OK.

| Comando | Resultado |
|---|---|
| `cargo test -p client --profile ci --lib` | 1797 ok, **1 fallo**, 11 ignorados |
| `cargo test -p formats --profile ci` | todo ok (299 lib + integración), 0 fallos |
| `cargo test -p figure-protocol --profile ci` | todo ok, 0 fallos |

El fallo de client es `update_check::instances::tests::el_adaptador_real_no_ve_otras_instancias_desde_el_ejecutable_de_prueba` (`instances.rs:250`: `Ok(4)` vs `Ok(0)`). Es AMBIENTAL: el test cuenta procesos `origami-patterns.exe` del sistema y había 4 abiertos. En apply-progress ese mismo test pasó «sin origami-patterns.exe en ejecución». No toca código del cambio. No se pudo repetir sin cerrar los procesos del usuario.

Cobertura: no disponible (sin herramienta configurada).

## Cumplimiento TDD (Strict)

Evidencia RED→GREEN en apply-progress por lote A–E (tablas con RED, GREEN, triangulación). Casos sin RED observado por separado, subsanados por MUTACIÓN registrada: C.5 `drive_once_unassigned_fails_now`, C.7 (3 tests), C.8 cliente. Mutantes cazados, `git diff` limpio. D.1–D.4 y E.1–E.4 con RED explícito. Conformidad TDD: OK, con la salvedad de esos RED indirectos (WARNING menor, ya documentado).

Distribución de capas: puros (formats pdf, `focus_radius`, `group_items`, `autosave_thumb`, HELP), sistema Bevy `run_system_once` (undo, editor_build, drive_once, go_assign), egui headless (ancho del indicador, panel, casilla), integración (`app_screen`, `client/tests/schedules.rs`). Adecuado a las etiquetas [P]/[S].

## Matriz de cumplimiento (test pasado = COMPLIANT)

| Requisito | Escenario | Implementación → test | Resultado |
|---|---|---|---|
| editor-layout: lienzo | configuración de ventana | `project_session.rs:1460` → `window_plugin_fits_canvas` (`project_session.rs:2936`) | COMPLIANT |
| | lienzo sigue al navegador [B] | QA headless V.2 (#1 PASS 1024×640 y 1600×900) | COMPLIANT (QA) |
| panel acotado | mensaje largo no ensancha | `editor_panels.rs` → `panel_width_is_bounded_with_long_content` (:1372), `progress_row_wraps_inside_the_available_width` (`mv_assign_ui.rs:1498`) | COMPLIANT |
| | contenido más alto [B] | `panel_scrolls_content_taller_than_the_window` (:1399) + QA #7/#8 | COMPLIANT |
| ayuda en tabla | sin duplicados | `help_has_no_duplicated_descriptions` (`ui_panel.rs:640`) | COMPLIANT |
| | descripción larga | `help_grid_wraps_long_descriptions_inside_the_width` (:677) | COMPLIANT |
| | PDF citado | `help_mentions_pdf_import` (:653) | COMPLIANT |
| indicador de guardado | ancho idéntico | `save_indicator_width_is_equal_in_all_states` (`project_session.rs:2743`) + QA #18 | COMPLIANT |
| título sin foco | recién creado | `new_project_not_renaming` (`projects_ui.rs:2372`) | COMPLIANT |
| | renombrar con clic | `click_title_starts_rename` (`project_session.rs:2776`) | COMPLIANT |
| deshacer reencuadra | tras «Empezar de cero» | `undo_after_reset_refits_view` (`editor_ui.rs:3442`) | COMPLIANT |
| | mismo papel | `undo_same_paper_keeps_view` (:3455) | COMPLIANT |
| fold-feedback: pre-chequeo | sin asignación | `editor_build_unassigned_needs_assignment` (`editor_ui.rs:3029`), `editor_fold_physics_unassigned_needs_assignment` (:3041), `scroll_to_mv_section` (:3054) | COMPLIANT |
| | con asignación | los tests previos de `reuse_tests` (control, verdes) | COMPLIANT |
| «Ir al editor» limpio | aterrizaje | `go_assign_clears_rejection_and_focus` (`final_figure_ui.rs:841`), `drive_once_unassigned_fails_now` (`final_figure.rs:1701`) | COMPLIANT |
| panel describe el modelo | preset sobre documento fallido | `show_foreign_clears_shows_document` (`build_task.rs:530`), `the_panel_names_the_foreign_model…` (`final_figure_ui.rs:863`) | COMPLIANT |
| | modelo del documento | `record_restores`, asserts en `built_invalidation_tests` | COMPLIANT |
| lista agrupada y resalte | agrupación | `group_items_counts_repeats_in_first_seen_order` (`final_figure_ui.rs:1085`) | COMPLIANT |
| | resalte | `mark_emphasis_keeps_only_the_focused_one_at_full_strength` (:1100) | COMPLIANT |
| ocultar marcas | ocultar | `marks_hidden_paints_nothing` (:1113), `hiding_marks_hides_the_failing_vertices_only` (`editor_ui.rs:3522`), `clicking_the_checkbox_flips_the_marks` (`editor_panels.rs:1468`) | COMPLIANT |
| cruz de foco | tamaño constante | `focus_radius_is_proportional_to_the_visible_extent` (`editor_ui.rs:3479`), `focus_cross_is_bigger_than_the_markers_and_cyan` (:3489) | COMPLIANT (la cruz cian en el navegador NO se verificó, ver manual-pendiente) |
| user-feedback: copy legible | composición tras punto | `failure_message_has_no_lowercase_after_a_period` (`mv_assign_ui.rs:2631`), `residuo_117_vertices_explicado` (`figure-protocol/tests/assign_test.rs:909`) | COMPLIANT |
| | invariante global | mismo test (7 veredictos × 16 contextos) | COMPLIANT |
| | jerga sustituida | `item_line_has_no_raw_coordinates` (`mv_assign_ui.rs:2679`), `visible_physics_notices_have_no_jargon_nor_missing_accents` (`editor_ui.rs:3292`) | COMPLIANT |
| importación caduca | sin «tecla E» | `loaded_message_does_not_mention_the_e_key` (`file_io.rs:2616`) | COMPLIANT |
| | caducidad | `loaded_status_expires_after_8s` (:2574), `errors_are_kept_and_a_new_loaded_message_restarts_the_clock` | COMPLIANT |
| edición ≠ construcción | corte inválido | `an_edit_note_has_no_build_prefix_and_is_not_a_rejection` (`ui.rs:882`), `needs_assignment_is_an_amber_note…` (:893) | COMPLIANT |
| | rechazo de construcción | tests previos de `feedback_note(Rejected)` en `ui.rs` | COMPLIANT |
| aviso único (web) | best-effort | `best_effort_with_notice_hides_footer_text` (`web_durability.rs:149`) | COMPLIANT |
| | descartado | tests existentes (ack true/None/memoria/persistente conservan `Some`) | COMPLIANT |
| pdf-export | punto medio / acentos / ASCII | `formats/src/pdf.rs:614,622,630` | COMPLIANT |
| pattern-import | SVG de potrace | `un_svg_vectorizado_converge_a_svg_traced_image` (`formats/src/detect.rs:1892`), `un_svg_vectorizado_abre_el_dialogo` (`file_io.rs:2879`) | COMPLIANT |
| | otro error | sin test nuevo específico; los tests previos de import por la barra siguen verdes | PARTIAL |
| project-store: miniatura | borrador editado y cerrado sin volver | `autosave_thumb_regenerates_…` y `autosave_regenerates_the_thumbnail_first_…` (`project_session.rs:1793,1804`), `la_miniatura_se_regenera_al_crear_al_salir_y_en_el_autoguardado_con_tope` (`app_screen.rs:844`) | PARTIAL (ver W1) |
| | miniatura ya válida | `autosave_thumb(Some(0.0)) == Skip` | PARTIAL (ver W1) |

Resumen: 31/34 COMPLIANT (3 con evidencia además de QA headless), 3 PARTIAL, 0 FAILING, 0 UNTESTED.

## Escenarios [B] sin alcanzar en headless (manual-pendiente, no son fallos)

QA headless (apply-progress «Lote V» y engram obs 3106). Filas C1, C4, C5 NO se alcanzaron: pendientes de la prueba manual V.3. Además: cruz de foco cian (D.2) «no verificado» en navegador, y la prueba en escritorio (V.3).

## Coherencia con el diseño

| Decisión | Seguida | Notas |
|---|---|---|
| #16 miniatura: (b) en autoguardado con tope | Sí | pero diverge del spec (W1) |
| B.1 `ScrollArea` + `width_range` | Desviado con razón | medido falso en egui 0.33.3; hijo recortado (documentado) |
| `EditorOverlay` | Parcial | solo `focus`/`grid_view` en C.3, ampliado en D |
| Resto (pre-chequeo, `EditNote`, `show_foreign`, `SvgTracedImage`, `HELP` en `Grid`) | Sí | |

## Problemas

**CRITICAL**: ninguno.

**WARNING**
- W1. Spec `project-store` «miniatura regenerada al reanudar» (dice «Al reanudar … regenerar y guardar, sin cambiar `revision` ni `modified_at`») no coincide con lo implementado (design #16 (b)): se regenera en el primer autoguardado de la sesión y luego cada ≥60 s, y ese guardado SÍ sube `revision`/`modified_at`. El caso «borrador con miniatura en blanco que se reanuda y no se edita» no se regenera. No existe test de «Reanudar» literal.
- W2. D2 conocido: «Ver» de un grupo enfoca/resalta todos los miembros del grupo, no un único sitio (el diseño dice «al primero»). Abierto, aceptado.
- W3. Test ambiental `el_adaptador_real_no_ve_otras_instancias…` falla con exes abiertos; no es un defecto del cambio, pero hace frágil el CI/local si hay una instancia abierta.
- W4. Escritorio: el exe de escritorio no incluye el lote E (apply-progress fija el exe en 20:34, anterior). Hay que reconstruirlo antes de la prueba manual V.3.
- W5. Escenario «otro error no cambia» (pattern-import) sin test dedicado.

**SUGGESTION**
- S1. El lote E (E.1–E.4) se añadió después de los specs. Añadir notas a los specs: user-feedback-messages (avisos de importación: sustituyen a los de la importación anterior; «Documento cargado» con mayúscula; avisos del papel rígido sin «GDL» y con tildes) y pattern-import (un solo «Abrir» a la vista). Al archivar, sincronizarlos.
- S2. Alinear el spec de miniatura (W1) con el diseño (b), o anotar la desviación.
- S3. Marcar V.4 `[x]` (PR #15 abierto, CI 11/11) y registrar V.3 al terminar la prueba manual.
- S4. Jerga restante fuera de alcance («0 GDL»/«1-GDL» en otros avisos de `editor_ui.rs`/`ui_panel.rs`), anotada en C.

## Veredicto

**PASS WITH WARNINGS.** 0 CRITICAL, 5 WARNING, 4 SUGGESTION. 1 fallo de test ambiental (exes abiertos), resto verde.

## Seguimiento

W1, S1, S2 y S3 se atendieron en el commit `docs(openspec): alinea las specs de mejorar-usabilidad con lo implementado` (solo documentación, sin cambios de código):
- W1/S2: el spec `project-store` describe ahora la miniatura del autoguardado con tope (design #16 (b)).
- S1: notas del lote E en `user-feedback-messages` y `pattern-import`.
- S3: V.4 marcada `[x]`; V.3 sigue pendiente de la prueba manual del usuario.
