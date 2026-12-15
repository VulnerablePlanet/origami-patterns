# Diseño: mejorar la usabilidad antes de la v0.2.0

## Enfoque

Arreglos locales en `client`, `formats` y `figure-protocol` (solo textos); `engine` no se toca. Toda decisión se aísla en una **función pura** testeable sin GPU (o en un sistema probado con `run_system_once`, o en un `egui::Context` sin ventana, que ya se usa en `editor_panels.rs`). Todo sigue siendo WASM-compatible: no entra ninguna dependencia nativa.

## Preguntas abiertas resueltas (leyendo el código)

| # | Hallazgo |
|---|---|
| 7 | El panel se ensancha por `ui.horizontal(spinner + label)` con `progress_text()` («Calculando: … — N unidades de trabajo (límite …)», `mv_assign_ui.rs:1223`) y «Buscando propuestas: …» (`:1370`). Dentro de `horizontal` una etiqueta no se parte, y `SidePanel` guarda el `rect` del fotograma anterior (`panel.rs:254` de egui 0.33.3). |
| 10 | El tooltip contradictorio sale de **`figure-protocol/src/assign.rs:441`** («es ruido del dibujo… lo cierra el ajuste a la rejilla»), mientras que el `lead` de `failure_message` dice «hay que corregir el dibujo primero». |
| 16 | Cualquier sesión que acaba sin `leave_step` (en web, cerrar o recargar la pestaña, que solo hace `hide_save`/autoguardado con `Skip`; en nativo, un cierre abrupto) deja la miniatura de la creación. La tarjeta «Reanudar» la muestra en blanco. |
| 6 | Hay 4 caminos que cambian el 3D: el preset (`app.rs:1083`), el candidato (`:1005`), el VAE (`:1217`) y `editor_build_finish` (Ready/Physics). La **pista** de la figura final (`drives_paper`) siempre es del documento, así que con un preset y un documento válido la pista TAPA el preset (defecto latente). |

## Decisiones

| Tema | Opciones | Elegida y por qué |
|---|---|---|
| #6 origen del 3D | (a) comprobar hashes de `Built3dRes`; (b) un recurso `ModelSourceRes` nuevo; (c) añadir `shown` a `Built3dRes` | **(c)**. La (a) falla al abrir un proyecto directamente en 3D (`Built3dRes` = None, aunque el 3D es legítimo). La (c) no añade parámetros: los tres caminos ajenos llaman a `show_foreign(Foreign)` en lugar de `invalidate()`, `record()` restablece `Document` y `Built3dRes` ya se reinicia por sesión. |
| #14 aviso de edición | (a) variante `BuildFeedback::EditNote`; (b) un recurso aparte | **(a)**. Los `match` exhaustivos obligan a cubrirla en todos los sitios, y no añade ningún parámetro de sistema. |
| Decisión 1 (sin asignar) | criterio propio, o `doc_looks_unassigned` | **`MvAssignRes::doc_looks_unassigned`** en `editor_build`, `editor_fold_physics` y `drive_once`: es el mismo criterio que el panel y su caché ya está caliente. Se añade la variante `BuildFeedback::NeedsAssignment`. |
| #9 caducidad | (a) cambiar el tipo de `FileStatusRes` (13 sitios); (b) un prefijo constante | **(b)**: `LOADED_PREFIX` en `file_io.rs` y un sistema que caduca a los 8 s solo esos mensajes. Lo transitorio es el «cargado», no los errores. Se quita «(tecla E…)». |
| #10 contradicción | (a) `CulpritCause::KawasakiNoise` (sube `PROTOCOL` 7→8); (b) solo texto | **(b)**. El texto es compatible con el formato del cable: el `lead` pasa a «…tal como está dibujado: corrige el dibujo o acepta una propuesta», y el texto del protocolo nombra «Propuestas». |
| #16 miniatura | (a) regenerar al abrir; (b) en el autoguardado, con tope | **(b)** `autosave_thumb(age)`: regenera en el primer autoguardado de la sesión y después cada ≥60 s. La (a) no arregla la tarjeta que se ve ANTES de reanudar. |
| #7/#8 panel | `exact_width` o `width_range` + `ScrollArea` | **`.width_range(220.0..=360.0)`** + `ScrollArea::vertical().auto_shrink([false,false])` + `horizontal_wrapped` en las dos filas culpables. El límite se sostiene aunque aparezca otro widget culpable. |
| #15 SVG | alerta específica o genérica | **Específica**: `UnsupportedKind::SvgTracedImage` en `detect::unsupported_from_svg`, sin tocar la ruta del cliente. |

### Decisión 1: «Simular en 3D» sin asignación

```
Editor: Enter/F6 → editor_build ──planariza──► ¿nada que plegar? ─► Rejected (igual que hoy)
                                  └─► mv.doc_looks_unassigned(doc)?
                                        sí → feedback = NeedsAssignment (ámbar, sin teñir el botón),
                                             build_task NO arranca, sigue en el editor
3D (Tab): drive_once ─► reuse_cached? ─► doc_looks_unassigned? ─► fail_now(hash, NEEDS_ASSIGNMENT, items=[])
                                                          panel: «Faltan los montes y valles» + «Ir al editor»
«Ir al editor» → PanelAction::GoAssign: limpia EditorRejectionRes, EditorFocusRes y focus_on_enter → ToggleEditor
```

El botón solo existe en el editor. Allí la acción equivalente a «Ir al editor» es la sección «Montes y valles», que pasa a verse con `scroll_to_me` cuando llega `NeedsAssignment`. Los marcadores ámbar de Maekawa se ocultan si el patrón está sin asignar; Kawasaki sigue, porque es geometría.

### #6: el panel describe lo que se ve

```
preset/candidato/VAE ─► built.show_foreign(Preset|Candidate) ─► drives_paper(..., shows_document=false)
                                                              ├► drive_once: no empieza ningún cálculo
                                                              └► fold_panel: «Estás viendo <forma>. Tu patrón: Simular en 3D»
editor_build_finish Ready/Physics ─► built.record(..) ─► Document
```

## Mapa de archivos

| Archivo | Cambio (lote) |
|---|---|
| `client/src/project_session.rs` | `fit_canvas_to_parent: true` (A#1); ancho fijo del indicador con `fonts_mut`/`layout_no_wrap` (A#18); renombrar con un clic (A#2); `autosave_thumb` (D#16) |
| `client/src/projects_ui.rs` | quitar `begin_rename` al abrir y el campo `rename_on_open` (A#2) |
| `formats/src/pdf.rs` | `Content.buf: Vec<u8>`, `assemble(&[u8])`, pie acentuado (A#5) |
| `client/src/editor_ui.rs` | `view_after_history` en deshacer (A#3); `EditNote` (C#14); `NeedsAssignment` (C#12); bundle `EditorOverlay` (foco + vista + mv + marcas) para `draw_editor` (C/D); cruz del foco cian, doble anillo, radio ∝ `half_extent` (D#13) |
| `client/src/web_storage.rs`, `web_durability.rs` | `Footer.text: Option<&str>`, sin texto cuando hay `notice` (A#17) |
| `client/src/editor_panels.rs`, `mv_assign_ui.rs` | `width_range` + `ScrollArea`, filas que se parten (B#7/8); `item_line` sin coordenadas, `lead` sin minúscula tras el punto (C#10) |
| `client/src/ui_panel.rs`, `ui.rs` | `HELP: &[HelpRow]` + `egui::Grid` (B#4); `feedback_note` para `EditNote`/`NeedsAssignment` |
| `client/src/file_io.rs` | `LOADED_PREFIX` + `expire_loaded_status` (B#9) |
| `figure-protocol/src/assign.rs`, `client/src/final_figure.rs` | textos (C#10) |
| `client/src/editor.rs` | variantes nuevas de `BuildFeedback` |
| `formats/src/detect.rs` | `SvgTracedImage` (C#15) |
| `client/src/build_task.rs`, `app.rs`, `track_systems.rs`, `final_figure*.rs` | `show_foreign`/`shows_document` (C#6); comprobación previa en `drive_once`; `GoAssign` (C#12) |
| `client/src/final_figure_ui.rs` | `group_items` (D#11); `paint_marks(.., focus)` resalta el enfocado y atenúa el resto (D#11); `MarksVisibleRes` (D#20) |

## Pruebas (strict TDD, de RED a GREEN)

| # | Test |
|---|---|
| 1 | Ampliar el test de `window_plugin`: `fit_canvas_to_parent`. Captura con agent-browser |
| 2 | Al abrir un proyecto nuevo, `!renaming()`; tras `clicked` empieza a renombrar |
| 3 | `run_system_once`: deshacer tras «Empezar de cero» deja `view = None`; un deshacer que no cambia el papel conserva la vista |
| 5 | Los bytes del PDF contienen `0xB7` y NO contienen `EF BF BD`; los tests existentes pasan a buscar en bytes |
| 17/18 | `durability_view(BestEffort, ack=false)` ⇒ `footer.text == None`; el ancho del indicador ≥ el de cada etiqueta (egui headless) |
| 7/8 | egui headless: panel con `progress_text` de 200 caracteres ⇒ `rect.width() ≤ 360` |
| 4 | Filas sin duplicados, con «PDF», sin `disenar|muneco|patron ` y la G filtrada sin IA |
| 9 | Si `Time` avanza 8 s, se limpia «Documento cargado»; un error se conserva |
| 10 | Ninguna salida de `failure_message` tiene `". [a-záéíóú]"`; `item_line` ya no añade `(x, y)` (van al tooltip) |
| 12 | `editor_build` sin asignar ⇒ `!is_computing()` y `NeedsAssignment`; `drive_once` ⇒ `Failed` sin cálculo |
| 6 | `show_foreign` ⇒ `!shows_document()`; `record` lo restablece; `drives_paper(..,false) == false` |
| 11/13/20 | `group_items` (orden, cuenta, primer foco); `mark_emphasis`; `focus_radius(half_extent)` es proporcional |
| 14/15/16 | `feedback_note(EditNote)` sin prefijo y `!is_rejected`; `unsupported_from_svg(TracedImage)`; secuencia `tick`: Regenerate, Skip, Regenerate (≥60 s) |

Verificación web con agent-browser: #1, #7, #8, #17 y #18.

## Orden (un commit por hallazgo)

Lote A: 1, 5, 3, 2, 18, 17. Lote B: 7+8, 4, 9. Lote C: 14 → 12 (pre-chequeo en su propio commit, que depende de `NeedsAssignment`) → 6 → 10 → 15. Lote D: 11, 13, 20 (comparten `EditorOverlay`), 16. El bundle `EditorOverlay` va en un commit `refactor` antes de 12b.

## Riesgos

- Falso positivo de `doc_looks_unassigned` (≥8 vértices de grado 4 y <25 % cumplen Maekawa): bloquea un CP que la física plegaría. Lo que se acepta es el criterio del panel; la salida es «Calcular montes y valles».
- `draw_editor` ya tiene 15 parámetros: es obligatorio un `SystemParam`.
- La regeneración de la miniatura en web corre en el hilo principal (≤1 vez por minuto).
- Las etiquetas de `figure-protocol` cambian sin subir el protocolo; un worker en caché enseña el texto viejo (inocuo).
- `ScrollArea` anidados (el de 160 px dentro del del panel): se probará en egui headless.

## Abiertas (no bloquean)

- Confirmar con el usuario que en el editor el aviso instantáneo se queda en el editor (sin «Ir al editor», que solo tiene sentido en 3D).

Sin migraciones.
