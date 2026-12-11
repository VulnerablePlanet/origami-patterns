# user-feedback-messages Specification

## Purpose

Texto y estado que ve el usuario: copy sin jerga, barra de estado, avisos de edición frente a construcción y aviso de almacenamiento.

## Requirements

### Requirement: copy legible

Los mensajes de usuario MUST NOT contener jerga interna («Kawasaki», «GDL», residuos numéricos) ni coordenadas crudas en la línea principal (van al tooltip), y MUST NOT empezar en minúscula tras un punto. [P]

#### Scenario: composición tras punto
- GIVEN un encabezado que termina en «. »
- WHEN se compone con el resumen «El patrón tiene un error»
- THEN el resumen conserva su mayúscula inicial

#### Scenario: invariante global
- GIVEN todos los mensajes generados por el catálogo
- WHEN se buscan frases tras «. »
- THEN ninguna empieza en minúscula

#### Scenario: jerga sustituida
- GIVEN el aviso de ángulos que no cierran
- WHEN se muestra al usuario
- THEN dice «los ángulos no cierran» y el término técnico solo está en el tooltip

### Requirement: el mensaje de importación caduca

El mensaje «documento cargado» MUST NOT sugerir «tecla E» en el editor y MUST desaparecer al entrar en el editor o tras unos segundos; las notas de importación MUST seguir accesibles. [S]

#### Scenario: en el editor
- GIVEN un documento recién importado
- WHEN la vista es el editor
- THEN el mensaje no contiene «tecla E»

#### Scenario: caducidad
- GIVEN el mensaje visible
- WHEN transcurre su tiempo de vida
- THEN se limpia sin borrar las notas de importación

### Requirement: avisos de edición separados de los de construcción

Un error de edición (corte inválido, no se pudo editar) MUST usar una variante `EditNote` sin el prefijo «Construir 3D rechazado:» y MUST NOT teñir de rojo el botón «Simular en 3D». Solo `Rejected` MUST llevar prefijo y color. [S]

#### Scenario: corte inválido
- GIVEN un corte inválido
- WHEN se registra el aviso
- THEN el texto no empieza por «Construir 3D rechazado» y el botón conserva su color

#### Scenario: rechazo de construcción
- GIVEN una construcción rechazada
- WHEN se muestra
- THEN lleva prefijo y botón rojo

### Requirement: un solo aviso de almacenamiento (web)

Con aviso único activo, el pie MUST omitir su texto de advertencia y conservar solo «Exportar todo». [P]

#### Scenario: modo best-effort
- GIVEN `durability_view` en BestEffort con aviso no descartado
- WHEN se calcula la vista
- THEN el aviso aparece y el pie no repite la advertencia

#### Scenario: aviso descartado
- GIVEN el aviso descartado
- WHEN se calcula la vista
- THEN el pie muestra su advertencia

## ADDED Requirements (lote E, hallazgos de la QA headless)

### Requirement: los avisos de una importación nueva sustituyen a los de la anterior

Al terminar una importación, el cliente MUST retirar los avisos de importación de la anterior (`Notice.from_import`, `clear_import_notices`). Abrir un proyecto MUST limpiar los avisos de importación. [S]

#### Scenario: dos importaciones seguidas
- GIVEN el aviso de la importación A en la lista
- WHEN termina la importación B
- THEN solo queda el aviso de B
- Cubierto por: `una_importacion_nueva_reemplaza_los_avisos_de_la_anterior`

#### Scenario: abrir un proyecto
- GIVEN avisos de importación visibles
- WHEN se abre un proyecto
- THEN los avisos de importación desaparecen
- Cubierto por: `abrir_un_proyecto_limpia_los_avisos_de_importacion`

### Requirement: «Documento cargado» empieza con mayúscula

El mensaje de estado tras cargar un documento MUST empezar por «Documento cargado» (`LOADED_PREFIX`). [P]

#### Scenario: mensaje de carga
- GIVEN un documento recién cargado
- WHEN se compone el mensaje
- THEN empieza con mayúscula
- Cubierto por: `loaded_message_starts_with_a_capital`

### Requirement: los avisos visibles de la física no usan jerga ni omiten tildes

Los avisos visibles de `physics_warning` y `physics_rejection` MUST NOT contener «GDL» y MUST llevar sus tildes; la ayuda MUST decir «grado de libertad». [P]

#### Scenario: papel rígido
- GIVEN un patrón con papel rígido
- WHEN se muestra el aviso de la simulación
- THEN el texto no contiene «GDL» y lleva tildes
- Cubierto por: `visible_physics_notices_have_no_jargon_nor_missing_accents`
