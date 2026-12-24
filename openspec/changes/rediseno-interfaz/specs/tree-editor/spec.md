# Delta: tree-editor

## MODIFIED Requirements

### Requirement: Dibujo con medidas
Con «Dibujar», una línea DEBE empezar donde se pulsa (un nodo, un hueso o un sitio vacío), arrastrando o con dos clics. La siguiente NO DEBE continuar desde el final de la anterior. Se muestra la longitud antes de terminar; con el ajuste activo, la longitud es entera y el ángulo múltiplo de 15 grados.

#### Scenario: Dos líneas separadas
- GIVEN una línea terminada
- WHEN se pulsa en otro sitio vacío
- THEN la nueva empieza ahí

#### Scenario: Empezar en un hueso
- GIVEN un hueso
- WHEN se arrastra desde un punto suyo
- THEN aparece una articulación en ese punto y la línea sale de ella

#### Scenario: Línea a medias
- GIVEN un primer clic dado
- WHEN se pulsa Escape o se cambia de herramienta
- THEN no se dibuja nada

### Requirement: Trozos sueltos
Se PUEDEN dibujar trozos sin unir. DEBEN verse marcados y «Generar patrón 2D» DEBE pedir que se unan.
