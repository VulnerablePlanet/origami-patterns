# Exploración: mejorar la usabilidad antes de la v0.2.0

Cambio: `mejorar-usabilidad` · rama `feat/mejorar-usabilidad` (base staging c591930) · store: openspec.
Fase: sdd-explore (solo lectura). Origen: QA headless de la build web (2026-12-09), 20 hallazgos.
Versiones verificadas en `Cargo.lock`: egui 0.33.3, bevy_egui 0.39.1 (Bevy 0.18.1). Las APIs de Bevy/egui se contrastaron con Context7.

## 1. Resumen de verificación

| # | Hallazgo | ¿Confirmado en código? | Causa raíz (resumen) | Tamaño | Riesgo | ¿Escritorio? |
|---|---|---|---|---|---|---|
| 1 | Canvas web fijo 1280×720 | Sí (mecanismo por docs) | `window_plugin()` no activa `fit_canvas_to_parent` | S | Bajo | No (solo web) |
| 2 | Título enfocado al crear | Sí, es DISEÑO | `rename_on_open` → `begin_rename()` → `request_focus` | S | Bajo | Sí |
| 3 | Ctrl+Z tras «Empezar de cero» | Sí | `editor_undo_redo` solo restaura el documento, no la vista | S | Bajo | Sí |
| 4 | Ayuda mal maquetada | Sí | un único `ui.monospace(join("\n"))` con columnas hechas con espacios | M | Bajo | Sí |
| 5 | PDF «ï¿½» | Sí | `String::from_utf8_lossy(&text_literal(s))` destruye el byte 0xB7 | S | Bajo | Sí |
| 6 | Panel «Plegado» con errores del proyecto anterior | Sí (mecanismo) | el aviso se liga al hash del documento del editor, no al modelo 3D mostrado | M | Medio | Sí |
| 7 | Panel izquierdo crece | Parcial (efecto sí, widget exacto NO) | `SidePanel` redimensionable sin `size_range` ni `ScrollArea` | S | Bajo | Sí |
| 8 | Panel izquierdo sin scroll | Sí | el contenido del `SidePanel` no está en un `ScrollArea` | S | Bajo | Sí |
| 9 | Mensaje de import perpetuo | Sí | `FileStatusRes` sin caducidad; texto «tecla E» no depende de la vista | S | Bajo | Sí |
| 10 | Jerga / minúscula tras punto / contradicción | Parcial | `lower_first` tras «. »; `item_line` pinta coordenadas; tooltip «es ruido del dibujo» NO hallado | M | Bajo | Sí |
| 11 | Lista 3D repetida / «Ver» ilumina todo / «etapa ›» | Parcial | `approx_items` un ítem por pliegue con el mismo texto; `paint_marks` pinta todos; «etapa ›» probablemente por diseño | M | Bajo | Sí |
| 12 | «Ir al editor» aterriza en confusión; 3D sin asignación calcula ~30 s | Sí | `rejection` obsoleto + marcas de `draw_figure_failure_2d` sin filtro de «sin asignar»; `editor_build` sin pre-chequeo | M | Medio | Sí |
| 13 | Cruz rosa indistinguible | Sí | `FOCUS_COLOR` rosa, radio fijo en unidades de papel | S | Bajo | Sí |
| 14 | «Construir 3D rechazado: Corte inválido» | Sí | `BuildFeedback::Rejected` compartido por errores de edición y de construcción | S-M | Bajo | Sí |
| 15 | Rechazo de SVG potrace solo en barra | Sí | llega como `ImportFailure::Error(String)`, solo `ImportFailure::Alert` abre diálogo | S | Bajo | Sí |
| 16 | Miniatura en blanco tras reanudar | Parcial (política sí, repro NO) | el autoguardado usa `ThumbPolicy::Skip`; la miniatura solo se regenera al crear y al salir | S | Bajo | Sí |
| 17 | Dos avisos de almacenamiento | Sí | `durability_footer` pinta aviso único + pie con la misma idea | S | Bajo | No (solo web) |
| 18 | Barra superior se desplaza | Sí | el indicador de guardado tiene ancho variable y no es el último elemento | S | Bajo | Sí |
| 19 | Deshacer borra la lista de propuestas | Sí | `live_proposals` filtra por `binding_hash(doc)` | M | Medio | Sí |
| 20 | Marcadores no descartables | Sí (ausencia) | no hay estado «ocultar marcas» | S-M | Bajo | Sí |

## 2. Detalle por hallazgo

### 1. Canvas web fijo a 1280×720 (BUG)
- Código: `client/src/project_session.rs:1394` (`window_plugin`) solo fija `title` y `close_when_requested`; `client/index.html` define `canvas{width:100vw;height:100vh}`.
- Causa: Bevy/winit en wasm escribe estilo en línea con la resolución lógica de la ventana (por defecto 1280×720). El estilo en línea gana a la hoja CSS.
- Verificado (Context7, docs.rs `Window`): `fit_canvas_to_parent` «fit the canvas element's size to its parent element's size»; con advertencia de que el padre no debe dimensionarse por sus hijos (bucle de crecimiento). Sin efecto fuera de web. `canvas` es el selector CSS para reutilizar un `<canvas>` existente (no necesario).
- El padre aquí es `<body>` con `width/height:100%` y `overflow:hidden` en `html,body`: cumple la condición de la advertencia.
- Opciones:
  1. `fit_canvas_to_parent: true` en `Window` (sin `cfg`, no tiene efecto en nativo). Pros: oficial, una línea. Contras: el CSS `100vw/100vh` queda redundante; con barras de desplazamiento del navegador el 100% del padre es el correcto.
  2. CSS `!important` en `canvas`. Pros: sin tocar Rust. Contras: hack; Bevy sigue creyendo 1280×720 hasta que el `ResizeObserver` lo corrija; frágil.
  3. Declarar el `<canvas>` en `index.html` + `canvas: Some("#bevy")`. Pros: control total. Contras: toca `index.html`, que tiene un guardia (`packaging_guards::index_html_no_declara_nombre_de_binario_para_trunk`), más superficie.
- Recomendada: opción 1. Test: el test existente de `window_plugin` (línea 2738) se amplía para afirmar `fit_canvas_to_parent`. La comprobación visual es manual/Playwright (no automatizable en `cargo test`).
- Tamaño S, riesgo bajo. Solo web. **Mayor impacto/esfuerzo de todo el cambio.**

### 2. El título queda enfocado al crear un proyecto
- Código: `projects_ui.rs:2033` (`if rename_on_open && writable { begin_rename() }`) → `project_session.rs:858` marca `rename_focus_pending` → `paint_project_name` (línea 1140) llama `response.request_focus()`.
- Es una decisión deliberada («+ Nuevo proyecto»: el nombre queda en edición; Escape conserva «Sin título N»). El resultado es que M/V/E/Enter se escriben en el nombre (`input_gate::gate_keys` bloquea los atajos mientras egui quiere teclado, así que no se ejecutan como atajos).
- Opciones:
  1. No enfocar al crear (el nombre sigue editable con doble clic). Pros: trivial, atajos disponibles. Contras: se pierde el flujo «escribe el nombre ya».
  2. Mantener el foco pero con Enter/clic en el lienzo que confirmen y suelten el foco, y mostrarlo como campo claramente resaltado + texto seleccionado. Pros: conserva el flujo. Contras: el usuario que no quiere nombrar pierde la primera pulsación; es lo que ya pasa.
  3. Enfocar solo si el usuario no ha tocado nada en N segundos. Contras: complejidad sin valor.
- Recomendada: opción 1 (el nombre por defecto «Sin título N» es válido; renombrar es doble clic o ya existe en la lista de proyectos). Hay que revisar los tests de `rename_on_open` (se invierten).
- Tamaño S, riesgo bajo. Afecta escritorio.

### 3. Ctrl+Z tras «Empezar de cero» no restaura el encuadre
- Código: `editor_panels.rs:759` `forget_the_old_drawing` pone `view = None` (la vista se reconstruye con `EditorView::reset(paper_extent)` en `editor_ui.rs:650`, con el papel de 2.0). `editor_ui.rs:2064` `editor_undo_redo` hace `document.0 = snapshot` y no toca `EditorViewRes`.
- Causa: la vista nunca forma parte del historial; tras deshacer, el documento vuelve a medir 373 y la vista sigue con half_extent de 2.0.
- Opciones:
  1. En `editor_undo_redo`, si cambia `paper_extent()` entre el documento actual y el restaurado, poner `view = None` (reencuadra). Pros: local, sin tocar el historial, cubre deshacer y rehacer, y recortes de papel. Contras: reencuadra aunque el usuario hubiera hecho zoom (solo si cambió el papel, aceptable).
  2. Guardar la vista en el snapshot del historial. Contras: el historial es de `EditorDocument`; invasivo y mezcla estado de vista con estado de documento.
- Recomendada: opción 1. Test unitario con `run_system_once` sobre un `World` mínimo.
- Tamaño S, riesgo bajo. Afecta escritorio.

### 4. Overlay de ayuda mal maquetado
- Código: `ui_panel.rs:293` `HELP_LINES` (cadenas con las columnas hechas con espacios) y `ui.rs:824` `ui.monospace(help_lines()[1..].join("\n"))` dentro de un `ScrollArea` en una `Window` de 520 px redimensionable. Las líneas largas (p. ej. la de Shift+T, ~90 caracteres) se parten por el ajuste de línea de egui y la continuación cae en la columna de teclas.
- Además: ASCII puro sin acentos («disenar», «muneco», «montana»); la línea Shift+T está duplicada («y rellena con la molecula universal» dos veces); la lista de Importar no cita PDF (el import PDF existe, `formats/src/pdf_import.rs`).
- El ASCII es una restricción heredada (`ui_panel.rs` test `labels_announce_shortcut_and_are_ascii`, y `help_lines_with` filtra `l.starts_with("G  ")`): el comentario justifica ASCII por la fuente `default_font` de Bevy, pero la UI usa egui, que trae su propia fuente (`client/Cargo.toml:118`) y el resto de la UI ya lleva acentos («Sin título»). Hay que verificar que ñ/acentos/«·» pintan bien en egui por defecto (Ubuntu-Light cubre Latin-1; hacerlo en una prueba visual).
- Opciones:
  1. Estructurar `HELP_LINES` como filas `(tecla, descripción)` y pintar con `egui::Grid` (columna 1 fija, columna 2 con `Label::wrap`). Secciones como filas de encabezado. Pros: arregla el desbordamiento de raíz, permite acentos. Contras: reescribir ~120 líneas y los tests (`help_lines_with`, ASCII, contenido).
  2. Reformatear las cadenas a ≤ ~60 caracteres y ensanchar la ventana. Pros: cambio mínimo. Contras: frágil (otro idioma/fuente/ancho lo rompe), sigue el ASCII.
  3. Corregir solo el texto duplicado y PDF. Contras: no cura el defecto principal.
- Recomendada: opción 1 (el dato es el problema: una tabla modelada como texto). Mantener la función pura `help_lines_with(ai)` sobre la nueva estructura para conservar los tests.
- Tamaño M, riesgo bajo. Afecta escritorio.

### 5. PDF exportado con «ï¿½»
- Código: `formats/src/pdf.rs:166-167`: `let lit = String::from_utf8_lossy(&text_literal(s)).into_owned();`. `text_literal` (línea 96) codifica a Latin-1/WinAnsi, así que «·» (U+00B7) sale como el byte `0xB7`, que NO es UTF-8 válido; `from_utf8_lossy` lo sustituye por U+FFFD (EF BF BD), que un lector WinAnsi muestra como «ï¿½». Cualquier carácter 0x80-0xFF (ñ, á…) sufriría lo mismo si se usara.
- Los textos del pie están escritos en ASCII a propósito («montana», «pagina», línea 313/289), por eso hoy solo se corrompe el «·».
- Opciones:
  1. `Content.buf` pasa a `Vec<u8>` (o se acumula el literal como bytes) y `assemble` recibe `&[u8]`. Pros: correcto para todo Latin-1, permite «montaña/página». Contras: toca `Content` (los métodos usan `format!`/`push_str`).
  2. Mantener `String` y sustituir «·» por `-` o `|`. Pros: una línea. Contras: deja la trampa para el próximo carácter no ASCII.
- Recomendada: opción 1 + acentuar el pie. Test (TDD, falla hoy): el PDF contiene el byte `0xB7` y NO contiene `EF BF BD`.
- Nota: los tests existentes usan `from_utf8_lossy(&bytes)` para buscar «1 montana / 1 valle» (líneas 395-587); se tienen que reescribir para buscar bytes. Con «ñ»/«á» el literal en el flujo pasa a bytes 0xF1/0xE1.
- Tamaño S (con acentos S-M), riesgo bajo. Afecta escritorio y web (mismo writer).

### 6. Panel «Plegado» (3D) con errores de otro proyecto
- Código: `final_figure_ui.rs:117-185` `fold_panel` llama `notice(&figure.state, &figure.track, figure.current_hash)`. `final_figure.rs:565` solo filtra por `hash == doc_hash`, y `drive_once` (línea 1105) calcula `current_hash` desde `EditorDocumentRes`. Pero las formas predefinidas (`app.rs:1050-1090`, teclas 1/2) y los candidatos de la IA (`cycle_candidates`) cargan un modelo 3D SIN tocar `EditorDocumentRes` (`built.invalidate()`), así que el estado `Failed` del documento (Hu Tao) sigue siendo «el actual» y el panel lo cuenta mientras se ve un preset.
- No es estado rancio sin limpiar; es una fuente de verdad equivocada: el panel habla del documento del editor y la vista 3D puede mostrar otra cosa. `Built3dRes` (`build_task.rs:204`) ya sabe si el 3D en memoria «describe un documento» (`None` tras un preset).
- Opciones:
  1. Ocultar aviso y leyenda del panel cuando el 3D no procede del documento (`Built3dRes` vacío tras `invalidate()`); exponer `Built3dRes::describes_document()`. Pros: pequeño, usa el estado existente. Contras: hay que verificar que el 3D que viene del documento (Tab sin pasar por Enter, proyecto abierto, import) también deja `Built3dRes` en `Some` o se detecta de otra forma; si no, el panel desaparecería en casos legítimos.
  2. Un enum `ModelSource {Document(hash), Preset, Candidate}` en un recurso que fijan `load_preset`, `cycle_candidates` y la construcción. Pros: explícito, probable. Contras: más cableado (3-4 sitios).
  3. Limpiar `FinalFigureRes` al cargar preset. Contras: se recalcularía sobre el siguiente cambio de modo (coste de 30 s).
- Recomendada: opción 2 si la verificación de la opción 1 falla; si no, opción 1. NO CONFIRMADO: los caminos exactos por los que un documento llega al 3D sin `record`.
- Tamaño M, riesgo medio. Afecta escritorio.

### 7. El panel izquierdo crece con la longitud del mensaje y no encoge
- Código: `editor_panels.rs:96` `egui::SidePanel::left("editor_panel").default_width(230.0)`: redimensionable (por defecto) y sin `size_range`. Verificado (Context7, docs egui «Auto-sizing panels and windows»): paneles y ventanas redimensionables se ajustan al contenido, y la guía recomienda envolver en `ScrollArea`, no redimensionar o usar `size_range`.
- El efecto (230→470→630→780 px) es real y coherente con el contenido sin ajuste de línea, pero no pude determinar QUÉ widget lo provoca sin ejecutar la UI. Candidatos: `ui.horizontal(|ui| { spinner; ui.label(progress_text) })` (`mv_assign_ui.rs:1224`) y `ui.label(format!(...))` en filas `horizontal` (un `label` dentro de `horizontal` no se parte), y los mensajes de `mv.message`. NO CONFIRMADO.
- Opciones:
  1. `.size_range(220.0..=360.0)` (en egui 0.33 `SidePanel` aún existe; `Panel::size_range` aparece en los docs más nuevos, verificar el nombre exacto en 0.33.3: `width_range`) + contenido en `ScrollArea::vertical().auto_shrink([false,false])`. Pros: acota el ancho independientemente del widget culpable; resuelve 7 y 8 con un solo cambio. Contras: un texto sin ajuste se recorta en lugar de partirse: hay que revisar los `horizontal` con texto largo para usar `horizontal_wrapped`/`Label::wrap()`.
  2. `.resizable(false).exact_width(260.0)`. Pros: predecible. Contras: el usuario pierde redimensionar.
- Recomendada: opción 1 y una pasada sobre los `ui.horizontal` con texto variable.
- Tamaño S, riesgo bajo. Afecta escritorio.

### 8. Panel izquierdo sin scroll
- Código: mismo bloque (`editor_panels.rs:96`). Solo la lista interior de sitios tiene `ScrollArea` (`mv_assign_ui.rs:1255`, `max_height(160.0)`). Las propuestas (`proposals_section`, línea 1387) se pintan fuera de ese scroll y quedan bajo la barra de estado a 720 px.
- Opción única razonable: envolver todo el contenido del `SidePanel` en `ScrollArea::vertical()` (ver 7). Alternativa: colapsables (`CollapsingHeader`) por sección para reducir altura; es complementaria, no sustituta.
- Tamaño S, riesgo bajo (el panel ya mezcla muchos `ui.separator`; el `ScrollArea` anidado de 160 px sigue funcionando). Afecta escritorio.

### 9. Mensaje de import perpetuo en la barra de estado
- Código: `file_io.rs:775-789` `loaded_message` («documento cargado (tecla E para editarlo) — …») y `FileStatusRes` (línea 171), que solo se limpia en `app_screen`/nuevas acciones de archivo; el comentario del propio código dice que «queda a la vista hasta la próxima acción de archivo» (decisión 5.1 del diseño). `ui.rs:709` lo pinta con `truncate()` y tooltip.
- Problemas: la indicación «tecla E para editarlo» es falsa en el editor; el texto técnico («6 trazo(s) sueltos…») se trunca.
- Opciones:
  1. Separar el texto: «documento cargado» (efímero, caduca a los ~8 s o al cambiar de vista) y las notas de import (persistentes, en un chip clicable que abre detalles). Pros: la información importante sobrevive. Contras: nuevo estado.
  2. Quitar «(tecla E para editarlo)» cuando `editor_mode` y limpiar el mensaje al entrar al editor. Pros: mínimo. Contras: pierde la nota inferida del papel.
  3. Caducidad por tiempo con `Time`. Pros: simple. Contras: la nota «revisa si el papel inferido es el correcto» desaparecería sola.
- Recomendada: opción 2 ahora (S); opción 1 si el lote de pulido de mensajes (10) lo justifica.
- Tamaño S, riesgo bajo. Afecta escritorio.

### 10. Jerga y mensajes contradictorios
- `final_figure.rs:398` («Kawasaki: ningún cambio de monte o valle lo arregla, mueve, añade o quita un pliegue» — falta un «sino», se lee como contradictorio); `editor_ui.rs:1218-1251` («0 GDL», «1-GDL») y `editor_ui.rs:1269/2318` (Kawasaki, residuo `{:.2e}`); `mv_assign_ui.rs:~660` («zona de {size} pares de capas»); `item_line` (`mv_assign_ui.rs:153`) pinta `(x, y)` en crudo.
- Minúscula tras punto: `mv_assign_ui.rs:~609-640` `located()` compone `"{NO_SE_PUEDE} {lead}{lower_first(&f.summary)}"` y varios `lead` terminan en «. » (p. ej. «…hay que corregir el dibujo primero. »), de modo que `lower_first` produce «primero. el patrón tiene un error». Es un bug de composición, confirmado.
- Contradicción tooltip/texto: el texto «es ruido del dibujo y lo cierra el ajuste a la rejilla» NO aparece en ninguna cadena del código (busqué «ruido», «ajuste a la rejilla»). Puede venir de `engine`/`item.detail` generados en otro punto. NO CONFIRMADO; lo cierto es que `item_of` (`final_figure.rs:397`) pone el detalle técnico en `detail` (tooltip).
- Opciones:
  1. Pasada de copy: glosario (Kawasaki → «los ángulos no cierran», GDL → «grados de libertad»/«no se puede mover»), coordenadas solo en el tooltip, y `lower_first` solo cuando el `lead` no termina en punto. Pros: barato, alto valor percibido. Contras: son muchos sitios; hay tests que fijan cadenas (`contains("30 pares de capas")`, `Kawasaki {`).
  2. Un módulo `copy` central con todos los mensajes. Pros: coherencia, testeable. Contras: refactor grande; no cabe en este cambio.
- Recomendada: opción 1, acotada a los mensajes que la QA citó, con un test que afirme «ninguna frase empieza en minúscula tras punto».
- Tamaño M (muchos sitios, cada uno S), riesgo bajo. Afecta escritorio.

### 11. Lista 3D repetida, «Ver» ilumina todo, «etapa ›»
- Repetición: `track_stages.rs:143` `approx_items` crea un `FailureItem` por pliegue aproximado con el MISMO texto. `final_figure_ui.rs:539` limita la lista a `MAX_LISTED = 6` (por tanto el panel muestra 6 líneas iguales + «… y N más»); los 529 son los marcadores del lienzo.
- «Ver» ilumina todos: `draw_figure_failure_2d`/`paint_marks` (`final_figure_ui.rs:571-600`) pinta TODOS los `items` y no distingue el enfocado (`focus_on_enter` solo centra la cámara).
- «etapa ›» (`ui.rs:221`, `track_stages.rs:164` `next_milestone`): salta al siguiente hito (`u`). Que el primer clic llegue al 82 % con la etiqueta «Etapa 1 de 3» es coherente con `stage_at` (etiqueta = etapa cuyo final está por delante, y el 82 % es el final de la etapa 1); es confuso pero probablemente NO es un bug. NO CONFIRMADO como defecto.
- Opciones:
  1. Agrupar `FailureItem` por texto en el panel («529 pliegues de etapas aproximadas», un botón «Ver»), y en el lienzo pintar atenuados los demás y resaltar el elegido. Pros: arregla las dos quejas. Contras: el modelo de datos de `FailureItem` no tiene agrupación; añadir un agrupador puro (testeable).
  2. Subir `MAX_LISTED` a 1 si todos los textos coinciden. Contras: parche.
- Recomendada: opción 1 para la agrupación + resalte del enfocado; dejar «etapa ›» fuera (pertenece al cambio futuro «secuencia de plegado 3D», que está fuera de alcance).
- Tamaño M, riesgo bajo. Afecta escritorio.

### 12. «Ir al editor» desde «Faltan los montes y valles»
- Código: `final_figure_ui.rs:506-525` `pattern_error_ui` con `unassigned` emite `ViewInPattern(None)` → `ToggleEditor`. Al llegar al editor aparecen (a) `editor_panels.rs:384` la ventana «Detalle del aviso» (ámbar, de `RejectionInfo` de una construcción previa, ya obsoleta) y (b) las marcas rojas de `draw_figure_failure_2d` (`final_figure_ui.rs:571`) y los vértices rojos Kawasaki/Maekawa del overlay de validación (`editor_ui.rs:~160`), todos válidos solo si hay asignación. `MvAssignRes::doc_looks_unassigned` (línea 464) ya detecta el caso y se usa SOLO en el panel 3D.
- Segundo punto: `editor_build` (`editor_ui.rs:2090+`) y `build_task::compute_build` no comprueban «sin asignar» antes de lanzar validación y física; la carga de ~30 s ocurre antes del aviso.
- Opciones:
  1. (a) Al entrar al editor por «Ir al editor», limpiar `rejection`/`focus`; (b) pasar `doc_looks_unassigned` a `draw_figure_failure_2d` y al overlay de validación para no pintar M/V cuando no hay asignación; (c) pre-chequeo en `editor_build` que rechace con el mismo aviso «Faltan los montes y valles» (sin lanzar el cálculo). Pros: coherencia total, evita 30 s. Contras: (c) cambia el comportamiento de «Simular en 3D» sobre patrones sin M/V; hay que decidir si la física puede legítimamente plegar un CP sin asignar (el diseño previo `interpretar-y-asignar-pliegues` implica que no).
  2. Solo (a)+(b). Pros: menos riesgo. Contras: sigue el cálculo de 30 s.
- Recomendada: opción 1 con (c) como tarea separada y revisable.
- Tamaño M, riesgo medio por (c). Afecta escritorio.
- Conocido/preexistente «marcadores M/V 2D cuando no hay asignación»: queda cubierto por (b).

### 13. Cruz rosa de enfoque indistinguible
- Código: `editor_ui.rs:146` `FOCUS_COLOR = srgb(1.0, 0.35, 0.85)`, `FOCUS_RADIUS 0.07`, dibujo en `2692-2708` (dos líneas + esfera, sin animación). Entre marcadores rojos de 0.012×lado queda camuflada.
- Opciones: (1) cian/blanco con anillo doble y pulso, más grande (radio en píxeles de pantalla, no en unidades de papel); (2) además atenuar el resto de marcas mientras hay foco (ver 11).
- Recomendada: 1 + 2 combinado con 11.
- Tamaño S, riesgo bajo. Afecta escritorio.

### 14. «Construir 3D rechazado: Corte inválido…»
- Código: `editor_ui.rs:1023/1031/1054/1123/1334` asignan `BuildFeedback::Rejected(...)` a errores de EDICIÓN (corte inválido, no se pudo editar/diseñar). `ui.rs:803` antepone «Construir 3D rechazado: » a todo `Rejected` y `editor.rs:168` hace rojo el botón «Simular en 3D».
- Opciones:
  1. Nueva variante `BuildFeedback::EditNote(String)` (o un recurso `EditorNoticeRes`) con texto sin prefijo y sin teñir el botón. Pros: limpio. Contras: tocar el `match` de `BuildFeedback` en ~5 sitios y sus tests.
  2. Distinguir por prefijo de cadena. Contras: acoplar por texto; feo.
- Recomendada: opción 1.
- Tamaño S-M, riesgo bajo. Afecta escritorio.

### 15. Rechazo del SVG de potrace solo en la barra de estado
- Código: `formats/src/svg_import.rs:130` devuelve un `String`; `file_io.rs:770` `route_failure`: `ImportFailure::Error(String)` va solo a `FileStatusRes`; solo `ImportFailure::Alert(Box<ImportAlert>)` abre el diálogo (`import_alert.rs`).
- Opciones: (1) crear un `ImportAlert` específico para «el SVG es una imagen vectorizada» con la salida accionable (importa el PNG original o el .cp/FOLD); (2) elevar `Error` a un diálogo genérico para cualquier rechazo de importación. La 1 es más precisa; la 2 más amplia (y riesgosa: ruido para errores triviales).
- Recomendada: 1 (y valorar 2 después).
- Tamaño S, riesgo bajo. Afecta escritorio.

### 16. Miniatura en blanco tras un borrador reanudado
- Código: `project_session.rs:571` el autoguardado usa `ThumbPolicy::Skip`; solo «volver» (`ThumbPolicy::regenerate()`) y crear regeneran (tests `app_screen.rs:840`). Un proyecto creado en blanco, editado y cerrado sin pasar por «‹ Proyectos» (cierre de pestaña/ventana) conserva la miniatura en blanco.
- No pude reproducir el camino exacto «Reanudar · Sin título 5». NO CONFIRMADO el camino; la política que lo explica sí.
- Opciones: (1) regenerar al cerrar con éxito en el flujo de salida de emergencia; (2) regenerar la miniatura en el autoguardado cuando la anterior es la de «en blanco» o cada N autoguardados; (3) al abrir «Reanudar», si la miniatura es la de blanco y el documento no lo es, regenerarla.
- Recomendada: 3 (barata, acotada) o 2. Requiere test con el almacén en memoria como los existentes.
- Tamaño S, riesgo bajo. Afecta escritorio.

### 17. Dos avisos de almacenamiento en la pantalla de proyectos
- Código: `web_storage.rs:78-130` `durability_footer` pinta `NOTICE_TEXT` (aviso único con «Entendido») y `FOOTER_WARNING`/`FOOTER_*` (pie permanente) a la vez; `web_durability.rs:57-79` decide `DurabilityView {footer, notice}` y con `BestEffort` devuelve los dos. Además `storage_banner` (línea ~20-70) pinta otro cartel de modo memoria.
- Opciones: (1) con `notice == true`, el pie omite su texto (queda solo «Exportar todo»); (2) fusionar ambos textos. La 1 vive en la función PURA `durability_view` (tests en `web_durability.rs`).
- Recomendada: 1.
- Tamaño S, riesgo bajo. Solo web.

### 18. La barra superior se desplaza con «Guardado/Sin guardar/Guardando…»
- Código: `project_session.rs:1034` `ui.colored_label(color, indicator.label())` va DESPUÉS del nombre y antes de los botones/menús que siguen en `top_bar` (`ui.rs:579`); su ancho cambia con el texto (`Guardado` ≠ `Guardando…`).
- Opciones: (1) reservar ancho fijo (`ui.add_sized([ancho_max, alto], Label)` con el ancho del texto más largo medido con `ui.fonts`); (2) mover el indicador al final de la barra (alineado a la derecha). Ambas válidas; la 1 es menos invasiva.
- Recomendada: 1.
- Tamaño S, riesgo bajo. Afecta escritorio.

### 19. Deshacer más allá de una propuesta aceptada pierde la lista restante
- Código: `mv_assign_ui.rs:446` `live_proposals` filtra `p.set.hash() == binding_hash(doc)`; al aceptar una propuesta el documento cambia (hash nuevo) y las propuestas restantes ya no valen; al deshacer, vuelve el hash anterior pero `mv.proposals` ya fue descartado (o sustituido).
- Opciones: (1) conservar el último `Proposals` por hash (caché de 2-3 entradas) y reactivarlo si el hash vuelve; (2) recalcular automáticamente. La 2 cuesta segundos; la 1 es memoria barata y determinista.
- Recomendada: 1, si el usuario lo valora; es una mejora, no un bug.
- Tamaño M, riesgo medio (invalidación). Afecta escritorio. Candidato a aplazar.

### 20. Marcadores no descartables
- No existe estado de «ocultar marcas»: `draw_figure_failure_2d` y las marcas de `mv_assign_ui` (rojo/ámbar) se pintan mientras el aviso sea el vigente.
- Opciones: (1) casilla/atajo «Ver marcas» en el panel de Vista (un `bool` en un recurso de vista, sin persistir); (2) botón × en el aviso. Complementarios; con 12(b) y 11 cubre casi todo.
- Recomendada: 1 (casilla simple) tras 11/12.
- Tamaño S-M, riesgo bajo. Afecta escritorio.

## 3. Conocidos / preexistentes
- Marcadores M/V 2D sin asignación: incluido (12-b).
- 3D sin papel cuando el plegado rígido falla: NO incluido (es del camino 3D / secuencia de plegado; investigación aparte).
- Etapas 3D aproximadas y «etapa ›»: FUERA (cambio futuro «secuencia de plegado 3D»).

## 4. Recomendación de alcance y lotes

Lotes por impacto/esfuerzo; cada tarea de apply debe ser S o M, con test primero (strict TDD). Verificación con `cargo test -p <crate>` por tarea.

- Lote A — bloqueantes de la build web y bugs pequeños con test claro (los que rompen el uso hoy): 1 (canvas), 5 (PDF, crate `formats`), 3 (undo/vista), 2 (foco del título), 18 (indicador estable), 17 (avisos duplicados).
- Lote B — layout del panel y ayuda: 7+8 (un solo cambio de `SidePanel`), 4 (ayuda en tabla), 9 (barra de estado).
- Lote C — claridad de mensajes y coherencia de estado: 10 (copy y `lower_first`), 14 (feedback de edición), 15 (alerta SVG), 6 (fuente de verdad del panel Plegado), 12 (a, b; c por separado).
- Lote D — pulido de marcadores: 13, 11 (agrupación + resalte del enfocado), 20 (ocultar marcas), 16 (miniatura).

Aplazar (justificación):
- 19 (restaurar propuestas): mejora, no bug, riesgo de invalidación.
- 12-c (pre-chequeo «sin asignar» en `editor_build`): cambia semántica de «Simular en 3D»; decidir con el usuario si la física debe poder plegar sin asignación.
- 11 «etapa ›» y todo lo de etapas aproximadas: cambio futuro «secuencia de plegado 3D».
- 3D sin papel tras fallo rígido: preexistente, otro cambio.

No confirmados en código: 7 (qué widget concreto ensancha el panel), 10 (la frase «es ruido del dibujo…» no existe en el repo), 11 («etapa ›» probablemente por diseño), 16 (camino de repro), 6 (casos en los que el 3D del documento no marca `Built3dRes`).

## 5. Riesgos
- Cambiar `HELP_LINES` a tabla toca tests del catálogo de ayuda y el invariante ASCII (hay que sustituirlo por «sin cadenas vacías / sin duplicados»).
- Acentuar textos del PDF exige reescribir los tests basados en `from_utf8_lossy`.
- Las variaciones de `BuildFeedback` (14) alcanzan `ui.rs`, `editor.rs`, `editor_ui.rs`: cuidado con el límite de 16 parámetros de sistema de Bevy.
- Los tests de client son lentos en debug; usar `--profile ci` y `CARGO_TARGET_DIR='F:\cargo-target\origami'` y tests por nombre.
- La verificación visual de la web (1, 7, 8, 18) no es automatizable en `cargo test`; planificar una comprobación manual/Playwright al final.
- Riesgo de regresión de layout egui con `ScrollArea` anidados (7+8).

## 6. ¿Listo para propuesta?
Sí. Recomendar al usuario los lotes A-D con los aplazamientos indicados, y preguntar (decisión de producto) si «Simular en 3D» debe bloquearse en patrones sin M/V (12-c) y si el foco del título al crear (2) se elimina o se mantiene con mejor salida.
