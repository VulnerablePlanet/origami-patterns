# Delta for pattern-import

Ningún requisito existente cambia de comportamiento; el cambio solo AÑADE.

## ADDED Requirements

### Requirement: el import guarda el rol de cada trazo

El import MUST conservar la geometría del archivo y MUST guardar el rol de cada trazo según `crease-roles`. MUST NOT inventar M/V cuando el archivo no la trae (color no M/V → rol, no `Mountain`/`Valley`).

#### Scenario: PDF estructural
- GIVEN el PDF del dragón
- WHEN se importa
- THEN ningún tramo verde, marrón, rojo o azul queda como `Mountain` o `Valley`, y cada uno tiene su rol

#### Scenario: FOLD con M/V
- GIVEN un FOLD con `edges_assignment` M/V
- WHEN se importa
- THEN la asignación no cambia y el rol es `MvReal`

### Requirement: la referencia gris es un rol, no un auxiliar ignorado

Un trazo gris MUST quedar como `Referencia` (candidato a pliegue, promovible por propuesta), MUST NOT descartarse como auxiliar.

#### Scenario: gris del dragón
- GIVEN los 2 tramos grises del dragón
- WHEN se importa
- THEN existen en el documento con rol `Referencia` y la geometría intacta

### Requirement: el código auxiliar de `.cp` es una referencia

El código 4 (auxiliar) de `.cp` MUST importarse con rol `Referencia`, igual que el gris del PDF, y MUST NOT descartarse.

#### Scenario: `.cp` con auxiliares
- GIVEN un `.cp` con tramos de código 4
- WHEN se importa
- THEN existen en el documento con rol `Referencia` y la geometría intacta

### Requirement: aviso único de «colores no M/V»

Ver `mv-auto-assignment` («aviso único»): un solo aviso genérico; la nota PDF `AssignmentNotMountainValley` alimenta la clasificación de roles y no se muestra.

#### Scenario: un aviso
- GIVEN un PDF con colores no M/V
- WHEN se importa
- THEN se emite un único aviso y ninguno duplicado
