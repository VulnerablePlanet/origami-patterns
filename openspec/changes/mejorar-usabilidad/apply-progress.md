# Apply-progress: mejorar-usabilidad

Modo: Strict TDD. Lotes A, B, C y D completos. Lote V pendiente.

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

## Evidencia del ciclo TDD (lote C)

| Tarea | Test(s) | RED | GREEN | Triangulacion / refactor |
|---|---|---|---|---|
| C.1 #14 | `an_edit_note_has_no_build_prefix_and_is_not_a_rejection` | no compilaba (`EditNote`) | variante `EditNote`; cortes y trazo sobre el borde la usan; `refresh_elastic_warning` no la pisa | texto con acentos, sin prefijo |
| C.2 #12a | `needs_assignment_is_an_amber_note_that_names_the_way_out` | no compilaba (`NeedsAssignment`) | variante + texto ambar «Faltan los montes y valles: pulsa Calcular montes y valles» | no tine el boton |
| C.3 refactor | los 23 tests de `editor_ui` | n/a | `EditorOverlay { focus, grid_view }` (SystemParam), `draw_editor` 15 -> 14 params | sin cambio de comportamiento |
| C.4 #12b | `editor_build_unassigned_needs_assignment`, `editor_fold_physics_unassigned_needs_assignment`, `scroll_to_mv_section` | no compilaba (`scroll_to_section`) | `require_assignment` en `editor_build` y `editor_fold_physics`; `MvAssignRes.scroll_to_section` consumido por `mv_assign_panel` | control: los 11 tests previos de `reuse_tests` siguen verdes |
| C.5 #12c | `drive_once_unassigned_fails_now`, `go_assign_clears_rejection_and_focus` | `go_assign` no existia (no compilaba); el de `drive_once` se anadio con C.6 y se verifico por MUTACION (`if false &&` => falla «no hay calculo en vuelo») | `fail_now(failure_needs_assignment())` en `drive_once`; `PanelAction::GoAssign` + `go_assign` | ver desviaciones |
| C.6 #6 | `show_foreign_clears_shows_document`, `record_restores`, `drives_paper(..,false)`, `drive_once_does_not_start_when_a_foreign_model_is_shown`, `the_panel_names_the_foreign_model_and_the_way_to_your_pattern`, +3 asserts en `built_invalidation_tests` | no compilaba | `ForeignModel`, `Built3dRes::{show_foreign,shows_document,foreign}`; preset/candidato/VAE llaman a `show_foreign`; `drives_paper` 4o parametro; panel | `invalidate()` no cambia lo que se ve |
| C.7 #10 | `residuo_117_vertices_explicado` (figure-protocol, ampliado), `failure_message_has_no_lowercase_after_a_period`, `item_line_has_no_raw_coordinates` | figure-protocol: fallo visto («es ruido del dibujo…»); client: ver desviaciones | texto del protocolo con «Propuestas», `lead` «corrige el dibujo o acepta una propuesta», sin `lower_first` tras el punto, `item_line` sin `(x, y)` + `item_tooltip`; sin «(Kawasaki)» | 7 veredictos x 16 contextos |
| C.8 #15 | `un_svg_vectorizado_converge_a_svg_traced_image` (formats), `un_svg_vectorizado_abre_el_dialogo` (client) | formats: no compilaba (`SvgTracedImage`) | `UnsupportedKind::SvgTracedImage` + `unsupported_from_svg` + doc `import-formats.md` | `all_cubre_el_enum` (33) y la doc sincronizada |

Commits lote C: 2a2700f C.1 · ecd868e C.2 · 2d05474 C.3 · 75de013 C.4 · 9986bd1 C.5 · cf945d1 C.6 · a9aad76 C.7 · 937fb12 C.8 · cierre (ver git log).

Desviaciones lote C:
- C.3: el bundle `EditorOverlay` solo agrupa `focus` y `grid_view` (lo que `draw_editor` ya tiene); `mv` y `marcas` se anadiran en el lote D cuando existan.
- C.5: el test `drive_once_unassigned_fails_now` se escribio DESPUES de la implementacion (un reemplazo silencioso no lo inserto); su RED se comprobo por mutacion. `PanelAction::GoAssign` tambien limpia la nota vieja de la barra (`EditorFeedbackRes`).
- C.5: los marcadores de Maekawa rojos al llegar sin asignar NO se tocan aqui: son del lote D (D.3, «Maekawa oculto si sin asignar»). Los marcadores de fallo (`marks`) ya salen vacios porque `fail_now` lleva `items = []`.
- C.1: los tres rechazos de edicion (corte no borde a borde, corte invalido, trazo sobre el borde) pasan a `EditNote`; `No se pudo editar`/`No se pudo disenar` siguen como `Rejected`.
- C.4: el pre-chequeo va despues de «nada que plegar» (design); un patron importado solo con `Unfolded` sigue diciendo «No hay nada que plegar».
- C.7: en el cliente la RED no se observo por separado (se escribio junto a la implementacion); las aserciones fallan con el texto anterior por construccion.
- C.8: `SvgTracedImage` va al FINAL de `UnsupportedKind::ALL` (el test `all_cubre_el_enum` exige el orden de `indice`).
- Quedan fuera de C (jerga en otros avisos): «0 GDL»/«1-GDL» de `editor_ui.rs` y `ui_panel.rs`.

### Evidencia por MUTACION de los tests del lote C cuya RED no se observo (hecha en el lote D)

Mutaciones temporales, NO commiteadas; `git diff` limpio tras cada una.

| Test | Mutacion | Comando | Fallo observado |
|---|---|---|---|
| `failure_message_has_no_lowercase_after_a_period` | en `failure_message::located`, `f.summary` -> `lower_first(&f.summary)` (el comportamiento viejo) | `cargo test -p client --profile ci --lib failure_message_has_no_lowercase` | FALLA: «minúscula tras un punto en «No se pueden calcular montes y valles: ninguna asignación lo pliega plano … acepta una propuesta. el patrón tiene un error…»» |
| `item_line_has_no_raw_coordinates` | `item_line` vuelve a anadir ` (x, y)` con `focus_point()` | `cargo test -p client --profile ci --lib item_line_has_no_raw_coordinates` | FALLA: `left: "Este vértice tiene un número impar de pliegues. (1.00, 1.25)"`, `right: "Este vértice tiene un número impar de pliegues."` |
| `un_svg_vectorizado_abre_el_dialogo` | se quita de `unsupported_from_svg` (formats) el brazo `SvgError::TracedImage` => vuelve a la ruta de la barra de estado | `cargo test -p client --profile ci --lib un_svg_vectorizado_abre_el_dialogo` | FALLA en `file_io.rs:2882`: «el diálogo se abre» |

Los tres tests quedan verificados como capaces de fallar (mutantes cazados). Tras revertir con `git checkout`, `git status` y `git diff --stat` vacios.

## Evidencia del ciclo TDD (lote D)

| Tarea | Test(s) | RED | GREEN | Triangulacion / refactor |
|---|---|---|---|---|
| D.1 #11 | `group_items_counts_repeats_in_first_seen_order`, `mark_emphasis_keeps_only_the_focused_one_at_full_strength` | no compilaba (`group_items`, `mark_emphasis`) | `ItemGroup` + `group_items` (por texto, orden de primera aparicion, «529 × texto», «Ver» al primero); `mark_emphasis` (1.0 el enfocado, 0.3 el resto); `paint_marks(.., focus)` atenua con `dim_toward_paper`; `notice_ui` lista grupos y el «… y N más» cuenta fallos | 529 repetidos + 1 distinto; sin foco todo a 1.0 |
| D.2 #13 | `focus_radius_is_proportional_to_the_visible_extent`, `focus_cross_is_bigger_than_the_markers_and_cyan` | no compilaba (`focus_radius`) | `focus_radius(half_extent)` = 0.08 · half_extent; `FOCUS_COLOR` cian; cruz + doble anillo (`gizmos.circle`) un poco por encima de las marcas; `EditorOverlay.view` | proporcion 8x entre 0.25 y 2.0; mayor que `MARKER_VIOLATION_RADIUS` con el encuadre de arranque |
| D.3 #20 | `marks_hidden_paints_nothing`, `maekawa_markers_are_hidden_while_the_pattern_looks_unassigned`, `hiding_marks_hides_the_failing_vertices_only`, `clicking_the_checkbox_flips_the_marks` (egui, un fotograma por evento), + asserts en `entrar_en_b_no_arrastra_nada_de_a_salvo_el_portapapeles` | no compilaba (`MarksVisibleRes`, `visible_marks`, `vertex_marker_style`, `marks_toggle`) | `MarksVisibleRes` (defecto VISIBLE, recurso de sesion), `visible_marks`, `vertex_marker_style`, casilla «Ver marcas» tras la rejilla, `EditorOverlay.{mv,marks}`, `EditorToolPanels.marks`, `draw_mv_assign_marks_2d` respeta la casilla | Kawasaki se ve siempre; ambar solo con asignacion; con marcas apagadas se ocultan los vertices que fallan y el verde se queda |
| D.4 #16 | `autosave_thumb_regenerates_first_and_then_at_most_once_a_minute`, `autosave_regenerates_the_thumbnail_first_then_skips_then_after_a_minute`; actualizados `con_cambios_escribe_a_ese_proyecto_con_la_huella_esperada`, `tras_continuar_se_guarda_con_la_huella_del_open`, `la_miniatura_se_regenera_al_crear_al_salir_y_en_el_autoguardado_con_tope` (antes «…pero_no_en_el_autoguardado») | compilacion (`autosave_thumb`); con solo la funcion pura, la secuencia FALLO en runtime: `left: Skip, right: Regenerate` («el primer autoguardado regenera») | `THUMB_MIN_AGE_SECS = 60`, `autosave_thumb(Option<f32>)`, campo `thumb_age` avanzado en `tick` | secuencia R, S, R (>= 60 s); e2e con MemVfs: `[2,2,3,3]` escrituras de `thumb.png`; `revision` intacta: ya cubierto por `saving_identical_bytes_keeps_revision_and_dates_but_applies_the_thumbnail` (project-store, verde) |

Commits lote D: e42cda3 D.1 · 43609db D.2 · 03563b9 D.3 · e1950ee D.4 · cierre (ver git log).

Desviaciones lote D:
- D.1: el texto de la entrada agrupada es «N × texto» (el diseño solo decia «529 …»). Los demas marcadores se atenuan (0.3) hacia el color del papel, no desaparecen.
- D.1: `paint_marks` gana un parametro `focus` y `draw_figure_failure_2d`/`draw_mv_assign_marks_2d` leen `EditorFocusRes`.
- D.2: el radio es `0.08 · half_extent` de la vista (en pantalla, constante con el zoom). Los marcadores siguen en unidades de papel (como antes).
- D.3: «Ver marcas» oculta los marcadores de fallo del lienzo: sitios de aviso (`draw_figure_failure_2d`, `draw_mv_assign_marks_2d`) y vertices rojos/ambar del overlay; el verde discreto («todo bien») se queda. La casilla vive en el panel de la rejilla (`editor_panels::marks_toggle`) y se reinicia con la sesion (`for_each_session_resource`).
- D.3: «sin asignar» sale de `MvAssignRes::looks_unassigned(validation_hash)` (solo lectura; la calcula `drive_mv_assign` cada cambio), sin `ResMut` en el overlay.
- D.3: Kawasaki NO se oculta con el patron sin asignar (es geometria); solo el ambar de Maekawa/plano-plegabilidad.
- D.4: el escenario del spec «miniatura en blanco no cambia `revision`» ya lo cubre el test del store; no se duplico. «Sobrescribir» y el export siguen en `Skip` (son guardados a mitad de sesion, test existente intacto).
- D.4: en el e2e de `app_screen` el `Time` no se reinicia entre los dos `update` de cada ronda, asi que cada ronda aporta 42 s (de ahi `[2,2,3,3]`).

Cierre lote D: `cargo fmt --all -- --check` OK; `cargo clippy -p client -p formats --profile ci --all-targets -- -D warnings` OK (un `unused_mut` del test de D.4 corregido); `cargo test -p client --profile ci --tests`: lib 1793 ok/11 ignorados, `panic_log` 1 ok, `schedules` 8 ok (sin origami-patterns.exe en ejecucion). `formats` sin cambios netos (la mutacion se revirtio).

## Lote V (verificacion)

V.1: `trunk build --release --locked` OK (wasm `client-24439ac0ee7b1fa5_bg.wasm`, 20:59). Escritorio: `origami-patterns.exe` (F:\cargo-target\origami\ci, 2026-12-10 20:34) ya al dia con el HEAD (cargo: Finished sin recompilar); no estaba en ejecucion.

V.2 (agent-browser headless, `client/dist` servido en :8081; capturas `v2-*.png` en el scratchpad):

| Check | 1024x640 | 1600x900 |
|---|---|---|
| #1 canvas llena el viewport (rect 0,0,W,H) | PASS | PASS |
| #17 un solo aviso de almacenamiento | PASS | PASS |
| #2 M/V no escriben en el titulo; clic en titulo renombra | PASS | PASS (teclas) |
| #18 barra superior no se desplaza al pasar Guardado -> Sin guardar | PASS | PASS |
| #7/#8 panel izquierdo ~228 px, con scroll cuando no cabe | PASS | PASS (cabe entero) |
| #4 ayuda: tabla con acentos, menciona PDF | PASS | PASS |
| D.3 «Ver marcas» visible en el panel de rejilla | PASS | PASS |
| D.2 cruz cian de foco | no verificado | no verificado |

Observacion: al renombrar, el campo de titulo se ensancha y desplaza el resto de la barra (es el modo edicion, no el estado de guardado).

## Lote E (hallazgos de la QA headless, 2026-12-10)

| Tarea | Test(s) | RED | GREEN | Triangulacion / refactor |
|---|---|---|---|---|
| E.1 | `una_importacion_nueva_reemplaza_los_avisos_de_la_anterior`, `abrir_un_proyecto_limpia_los_avisos_de_importacion` | fallaban: el aviso «suelto.cp» de A seguia tras importar B / tras `open_project` | `Notice.from_import`, `clear_import_notices` (en `import_finished_if_done` y `open_project`) | `un_arrastre_junto_al_arranque…` (tests_import_hilo) comprobaba el aviso de a.fold, que el lote siguiente ahora retira: pasa a leer `report_after_open` |
| E.2 | `el_abrir_de_los_avisos_es_solo_el_del_ultimo_proyecto_importado` | fallaba: 2 avisos con «Abrir» (uno y dos) a la vez | mismo GREEN que E.1 | |
| E.3 | `loaded_message_starts_with_a_capital` | `left: "documento cargado"` | `LOADED_PREFIX = "Documento cargado"` | tests de caducidad (B.3) intactos |
| E.4 | `visible_physics_notices_have_no_jargon_nor_missing_accents` | «GDL» en «Papel RIGIDO (0 GDL)…» | textos de `physics_warning`/`physics_rejection` reescritos con tildes y sin «GDL»; ayuda: «grado de libertad» | tests existentes («1 vértice », «2 vértices») actualizados |

E.2 conclusion: no habia un id obsoleto; el boton «Abrir» siempre llevaba al id de SU aviso. Los avisos «Se importó X» (ttl 20 s, `Info`) de dos importaciones seguidas convivian en la lista, cada uno con su «Abrir»: pulsar el del dragon abria el dragon. El hallazgo se cierra retirando los avisos de la importacion anterior (E.1).

Commits lote E: dac3185 E.1/E.2 · ab95850 E.3 · a7d3151 E.4 · test(client) del arranque junto a arrastre · cierre.
Cierre: fmt OK, clippy -D warnings OK, `cargo test -p client --profile ci --tests`: lib 1798 ok/11 ignorados, panic_log 1, schedules 8 (sin origami-patterns.exe en ejecucion).
