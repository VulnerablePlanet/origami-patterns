# Delta for mv-auto-assignment

## MODIFIED Requirements

### Requirement: informe honesto y localizable

Sin solución, el resultado MUST ser `Unsatisfiable` con caras/vértices, o `TooExpensive`, distinguibles entre sí; cada ítem MUST llevar posición y motivo y, al pulsarlo, el lienzo MUST centrarse en él. Los defectos de BORDE MUST entrar en el diagnóstico y MUST figurar entre los culpables y en el overlay, igual que los interiores. Son dos: el **abanico** roto (un vértice de borde cuyos pliegues no pueden aplanarse) y la **tira** rota (dos pliegues perpendiculares seguidos en el mismo lado del papel, con la misma M/V y con un tramo entre ellos más corto que sus dos vecinos). Un defecto de borde MUST NOT rechazar un patrón que ya tiene figura final. MUST NOT «arreglar» fundiendo, moviendo ni rompiendo vértices, y MUST NOT modificar el documento.
(Previously: el diagnóstico ignoraba siempre los vértices de borde, así que no se señalaban)

#### Scenario: dragón sin aceptar nada
- GIVEN el dragón importado sin aceptar propuestas
- WHEN se calcula
- THEN el informe localiza los 10 vértices impares y los Kawasaki
- AND el documento y la pila de deshacer no cambian

#### Scenario: Hu Tao
- GIVEN Hu Tao
- WHEN se calcula
- THEN el resultado es `Solved`, `Unsatisfiable` con caras o `TooExpensive`, sin cambiar su M/V real salvo petición

#### Scenario: tope no es «sin solución»
- GIVEN un tope agotado antes de decidir
- WHEN se calcula
- THEN el resultado es `TooExpensive`, no `Unsatisfiable`, y la llamada termina

#### Scenario: abanico de borde culpable [P]
- GIVEN un patrón con un vértice de borde cuyo abanico no pliega
- WHEN se calcula el diagnóstico
- THEN ese vértice figura entre los culpables y en el overlay, con posición y motivo

#### Scenario: tira de borde culpable [P]
- GIVEN un patrón con una tira de borde rota
- WHEN se calcula el diagnóstico
- THEN la tira figura entre los culpables y en el overlay, con posición y motivo

#### Scenario: las tiras de Hu Tao [M]
- GIVEN Hu Tao tal como se importa
- WHEN se calcula el diagnóstico
- THEN se señalan sus 4 tiras de borde rotas
- AND el vértice de borde v3 no se señala, porque su abanico sí pliega

#### Scenario: borde plegable no se señala [P]
- GIVEN un vértice de borde cuyo abanico sí pliega
- WHEN se calcula el diagnóstico
- THEN no aparece entre los culpables
