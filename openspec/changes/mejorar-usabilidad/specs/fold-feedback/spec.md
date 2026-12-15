# fold-feedback Specification

## Purpose

Información del panel «Plegado» y de «Simular en 3D»: fuente de verdad, pre-chequeo sin asignación, «Ir al editor» y marcadores.

## Requirements

### Requirement: pre-chequeo sin asignación

«Simular en 3D» (solo existe en el editor 2D) sobre un documento sin montes y valles (`doc_looks_unassigned`) MUST mostrar al instante, dentro del editor, el aviso ámbar «Faltan los montes y valles: pulsa Calcular montes y valles» (`BuildFeedback::NeedsAssignment`), MUST NOT lanzar validación ni física, MUST NOT modificar el modelo 3D mostrado y MUST desplazar el panel izquierdo a la sección «Montes y valles». No hay botón «Simular de todos modos». En la vista 3D, el panel «Plegado» ofrece «Ir al editor». [S]

#### Scenario: sin asignación
- GIVEN un documento sin M/V en el editor
- WHEN se pulsa «Simular en 3D»
- THEN aparece el aviso ámbar, el panel se desplaza a «Montes y valles» y no se crea tarea de construcción

#### Scenario: con asignación
- GIVEN un documento con M/V
- WHEN se pulsa «Simular en 3D»
- THEN se lanza la construcción como hasta ahora

### Requirement: «Ir al editor» limpio

Al llegar por «Ir al editor» desde «Faltan los montes y valles», el editor MUST NOT mostrar «Detalle del aviso» obsoleto ni marcas de fallo ni vértices rojos de validación mientras no haya asignación. [S]

#### Scenario: aterrizaje
- GIVEN un rechazo previo y un documento sin M/V
- WHEN se pulsa «Ir al editor»
- THEN `rejection` y el foco quedan vacíos y no se pintan marcas rojas

### Requirement: el panel «Plegado» describe el modelo mostrado

El aviso y la leyenda del panel MUST referirse al modelo 3D visible (documento, forma predefinida o candidato); con una forma predefinida o candidato MUST NOT mostrarse el estado del documento del editor. [S]

#### Scenario: preset sobre documento fallido
- GIVEN un documento con estado `Failed`
- WHEN se carga una forma predefinida
- THEN el panel no muestra el fallo del documento

#### Scenario: modelo del documento
- GIVEN un modelo construido desde el documento
- WHEN el panel se pinta
- THEN muestra el estado de ese documento

### Requirement: lista 3D agrupada y resalte del enfocado

Los fallos con el mismo texto MUST agruparse en una sola entrada con su recuento y un solo «Ver». Al enfocar, el lienzo MUST resaltar solo el enfocado y atenuar los demás. [P]

#### Scenario: agrupación
- GIVEN 529 fallos con el mismo texto
- WHEN se compone la lista
- THEN hay una entrada «529 …» y no seis idénticas

#### Scenario: resalte
- GIVEN varios marcadores y uno enfocado
- WHEN se pinta
- THEN solo el enfocado va a plena opacidad

### Requirement: ocultar marcas

Una casilla «Ver marcas» (no persistida, activa por defecto) MUST ocultar todos los marcadores de fallo del lienzo. [S]

#### Scenario: ocultar
- GIVEN marcadores visibles
- WHEN el usuario desmarca «Ver marcas»
- THEN no se pinta ninguno

### Requirement: cruz de foco distinguible

La cruz de foco MUST usar un color distinto del rojo y de las marcas, y un tamaño constante en píxeles de pantalla, independiente del zoom. [P]

#### Scenario: tamaño constante
- GIVEN dos niveles de zoom
- WHEN se calcula el radio de la cruz
- THEN el radio en píxeles es el mismo
