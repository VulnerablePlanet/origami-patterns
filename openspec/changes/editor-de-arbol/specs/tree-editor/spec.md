# Delta: tree-editor

## ADDED Requirements

### Requirement: Pestaña inicial del árbol
El editor DEBE ofrecer las pestañas «Árbol», «Patrón 2D» y «Vista 3D», con exactamente una activa, y abrir en «Árbol» un proyecto sin pliegues.

#### Scenario: Proyecto nuevo
- GIVEN un proyecto recién creado
- WHEN se abre
- THEN se ve la pestaña «Árbol» con figuras de partida, «Dibujar desde cero» y el paso directo al patrón

#### Scenario: Vuelta desde el 3D
- GIVEN la vista 3D
- WHEN se pulsa «Árbol» o «Patrón 2D»
- THEN se muestra esa pestaña

### Requirement: Dibujo con medidas
Arrastrar desde un nodo DEBE crear un hueso mostrando su longitud antes de soltar; con el ajuste activo, la longitud es entera y el ángulo múltiplo de 15 grados.

#### Scenario: Arrastre casi horizontal
- GIVEN un nodo en el origen y el ajuste activo
- WHEN se arrastra hasta (3.1, 0.1)
- THEN la punta queda en (3, 0)

### Requirement: Operaciones de rama
Duplicar, reflejar, repetir y pegar DEBEN conservar la forma y las longitudes de la rama. Si no caben, el árbol no cambia y se explica por qué.

#### Scenario: Sin hueco
- GIVEN un nodo rodeado de ramas
- WHEN se duplica una
- THEN el árbol queda igual y se avisa de que no hay sitio

### Requirement: Borrado sin trozos sueltos
Borrar DEBE dejar siempre un solo árbol conectado.

#### Scenario: Articulación de paso
- GIVEN una rodilla entre el cuerpo y un pie
- WHEN se borra
- THEN el cuerpo y el pie quedan unidos

### Requirement: Simetría en vivo
Con la simetría activa, dibujar, mover, dividir, medir y borrar DEBEN repetirse al otro lado del cuerpo.

### Requirement: El árbol es parte del proyecto
El árbol DEBE guardarse y deshacerse con el documento, y conservarse al generar, insertar o traer un patrón. Un proyecto en solo lectura no lo modifica.

#### Scenario: Generar y deshacer
- GIVEN un árbol convertido en patrón
- WHEN se deshace
- THEN vuelven los pliegues anteriores y el árbol sigue igual
