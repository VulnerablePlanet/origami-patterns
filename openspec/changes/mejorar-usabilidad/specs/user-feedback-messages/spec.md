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
