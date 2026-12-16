# mv-auto-assignment Specification

## Purpose

UNA acción, «Calcular montes y valles», que usa los roles para decidir qué se pliega y con qué M/V, con el oráculo global de capas; o declara, de forma localizable y honesta, que no hay solución. Absorbe el informe del antiguo `fold-repair-report`.

## Requirements

### Requirement: una sola acción

«Calcular montes y valles» MUST ser la ÚNICA acción de asignar; roles, SAT local y bucle global con nogoods MUST ir por dentro. MUST NOT existir una segunda acción de asignación.

#### Scenario: una entrada de menú
- GIVEN el editor con un patrón cargado
- WHEN se listan las acciones de asignación
- THEN existe exactamente una: «Calcular montes y valles»

### Requirement: asignación guiada por roles

El dominio por rol MUST ser: `Contorno` {M,V} atado por paridad; `Cresta` {M,V}; `Bisagra` {M,V,sin plegar}; `MvReal` fija. `Referencia` MUST NOT entrar en el cálculo hasta que el usuario ACEPTE su propuesta de pasarla a pliegue; ya promovida, su dominio es {M,V,sin plegar}. Un trazo `Unassigned` conserva el M/V leído del color solo como marcador (el patrón generado es idéntico al de hoy). El resultado MUST pasar el oráculo global (`mv_assign`), también en vértices de BORDE. Si el global contradice, sus caras en conflicto MUST volver como restricción y el bucle iterar, con tope declarado.

#### Scenario: dragón resuelto
- GIVEN el dragón con la gris promovida y las 3 completaciones y el ajuste a rejilla ACEPTADOS
- WHEN se calcula
- THEN el resultado es `Solved` (≈0,8 s, 1 estado) con 0 vértices rotos
- AND ningún vértice se movió sin haber sido aceptado

#### Scenario: nogood necesario
- GIVEN un conjunto de bisagras cuya asignación local es `Unsatisfiable` global
- WHEN se calcula
- THEN el bucle añade el nogood y prueba otra asignación en vez de devolver la fallida

#### Scenario: referencia sin aceptar
- GIVEN el dragón con la línea gris `Referencia` y su promoción SIN aceptar
- WHEN se calcula
- THEN la gris no participa: ni se pliega ni cambia de estado, y el informe (si procede) la menciona como propuesta pendiente

#### Scenario: todo libre sin roles
- GIVEN un patrón sin roles (convención no detectada)
- WHEN se calcula
- THEN se comporta como el asignador actual, con tope declarado (`TooExpensive`) si no decide

### Requirement: sin regresión ni cambios a escondidas

Si el patrón ya pliega, MUST NOT modificar ningún tramo ni su 3D. MUST NOT cambiar una M/V `MvReal` ni geometría sin acción explícita; el resultado se aplica como UNA mutación con Ctrl+Z y marca «calculada, no del autor».

#### Scenario: patrones que pliegan
- GIVEN grulla, Bookman, GenericMan16, Miura o waterbomb
- WHEN se calcula
- THEN misma asignación y mismo 3D que antes (el 3D se compara con TOLERANCIA, no bit a bit: la física no es portable entre plataformas), cero propuestas

#### Scenario: Ctrl+Z
- GIVEN una asignación aplicada
- WHEN el usuario deshace una vez
- THEN el documento queda idéntico al previo

### Requirement: reintento explícito con asignación del archivo

Si el patrón tiene trazos con rol `MvReal` (montes y valles reales del archivo), el reintento automático «desde cero» de «Calcular montes y valles» MUST NOT ocurrir; MUST ofrecerse un botón explícito «Recalcular ignorando la asignación del archivo». Esto CAMBIA el comportamiento de `estado-plano`, que reintentaba solo; sin `MvReal` el comportamiento de `estado-plano` no cambia.

#### Scenario: no hay solución con la asignación real
- GIVEN un patrón con trazos `MvReal` cuyo cálculo con ellos fijados no encuentra estado
- WHEN termina el cálculo
- THEN NO se reintenta solo ignorando las M/V reales y el resultado lo dice
- AND existe el botón «Recalcular ignorando la asignación del archivo»

#### Scenario: recalcular ignorando
- GIVEN el botón visible y el usuario lo pulsa
- WHEN se recalcula
- THEN se parte de cero sin fijar las `MvReal` y el resultado se aplica como UNA mutación con Ctrl+Z

#### Scenario: sin MvReal
- GIVEN un patrón sin trazos `MvReal`
- WHEN el primer cálculo no decide
- THEN el reintento «desde cero» sigue siendo el de `estado-plano`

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

### Requirement: aviso único

Al importar colores que no son M/V SOLO MUST mostrarse el aviso genérico (`avisos_de_asignacion`), con texto que apunta a la acción única. La nota PDF `AssignmentNotMountainValley` MUST NOT mostrarse como mensaje.

#### Scenario: importar el dragón
- GIVEN el PDF del dragón
- WHEN se importa
- THEN aparece un solo aviso, que menciona «Calcular montes y valles»
- AND la nota `AssignmentNotMountainValley` no se muestra

### Requirement: ejecución acotada y web

El solver SAT (BatSat) MUST vivir en `engine`, compilar en `wasm32-unknown-unknown` y respetar un tope en conflictos; la UI MUST mostrar «calculando».

#### Scenario: wasm
- GIVEN `engine` con la dependencia SAT
- WHEN se ejecuta `cargo check --target wasm32-unknown-unknown -p client`
- THEN compila sin errores
