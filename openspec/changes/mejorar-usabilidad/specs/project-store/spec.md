# Delta for project-store

## ADDED Requirements

### Requirement: miniatura regenerada por el autoguardado con tope

El autoguardado MUST regenerar la miniatura en el PRIMER guardado de la sesión y, después, como máximo una vez cada 60 s (`autosave_thumb`, `THUMB_MIN_AGE_SECS = 60`). Por tanto, una sesión que termina sin el paso normal de salida (cerrar la ventana, recargar la pestaña) MUST dejar una miniatura que refleje el dibujo. Ese guardado SÍ actualiza `revision` y `modified_at` como cualquier otro autoguardado con cambios. «Sobrescribir» y la exportación MUST seguir sin regenerarla (`ThumbPolicy::Skip`). [C]

#### Scenario: borrador editado y cerrado sin volver
- GIVEN un proyecto con miniatura en blanco y documento con pliegues
- WHEN se produce el primer autoguardado de la sesión y la sesión termina sin el paso de salida
- THEN la miniatura almacenada deja de ser la de blanco
- Cubierto por: `autosave_regenerates_the_thumbnail_first_then_skips_then_after_a_minute` (`project_session.rs`), `la_miniatura_se_regenera_al_crear_al_salir_y_en_el_autoguardado_con_tope` (`app_screen.rs`)

#### Scenario: tope de frecuencia
- GIVEN un autoguardado que ya regeneró la miniatura hace menos de 60 s
- WHEN llega otro autoguardado
- THEN no se regenera; pasado el minuto, sí
- Cubierto por: `autosave_thumb_regenerates_first_and_then_at_most_once_a_minute` (`project_session.rs`)

#### Scenario: sobrescribir y exportar no regeneran
- GIVEN una sesión en curso
- WHEN se usa «Sobrescribir» o se exporta
- THEN la miniatura no se regenera
- Cubierto por: test existente de `save_request` con `ThumbPolicy::Skip` (intacto)

#### Scenario: bytes idénticos no suben revisión
- GIVEN un guardado cuyos bytes son idénticos a los almacenados
- WHEN se aplica la miniatura
- THEN `revision` y `modified_at` no cambian
- Cubierto por: `saving_identical_bytes_keeps_revision_and_dates_but_applies_the_thumbnail` (project-store)

#### Nota de alcance
Un borrador con miniatura en blanco que se reanuda y no se edita NO se regenera (no hay autoguardado con cambios). Se acepta: no hay dibujo nuevo que reflejar.
