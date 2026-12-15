# crease-roles Specification

## Purpose

Cada trazo importado conserva un ROL (qué es en el dibujo del autor), separado de su M/V. La interpretación no inventa M/V ni toca la geometría.

## Requirements

### Requirement: rol por trazo

Tras importar, cada trazo MUST llevar exactamente un rol: `Borde`, `Cresta`, `Bisagra`, `Contorno` (con su paridad), `Referencia` (gris) o `MvReal`. Una `Referencia` MUST NOT entrar en el cálculo de asignación hasta que el usuario acepte su propuesta de pasarla a pliegue (ver `fold-proposals`). El rol MUST ser visible en el editor. La geometría importada MUST NOT cambiar por clasificar.

#### Scenario: dragón de Lang por colores
- GIVEN el PDF del dragón con la convención de Lang detectada
- WHEN se importa
- THEN verde y marrón → `Contorno`, rojo → `Cresta`, azul → `Bisagra`, gris → `Referencia`, negro → `Borde`
- AND las coordenadas coinciden con las del import previo al cambio

#### Scenario: archivo con M/V real
- GIVEN un FOLD con `edges_assignment` M/V (grulla, Bookman, Miura, waterbomb)
- WHEN se importa
- THEN cada M/V queda con rol `MvReal` y no se genera ninguna propuesta

### Requirement: detección de convención

El import MUST decidir si los colores son M/V o estructurales. Si no hay convención clara, todos los trazos no-borde MUST quedar sin rol de color (libres), equivalente al comportamiento actual de «Calcular montes y valles». El diseño MUST permitir añadir convenciones.

#### Scenario: colores ambiguos
- GIVEN un PDF cuyos colores no encajan en ninguna convención conocida
- WHEN se importa
- THEN ningún trazo recibe `Contorno`, `Cresta` ni `Bisagra` y el resultado equivale a «libre»

### Requirement: paridad de contornos y polaridad

La paridad de los contornos MUST ser una sola elección global (verde monte / marrón valle, o al revés). Se SHALL tomar una polaridad y ofrecer «invertir todo». «Invertir todo» MUST ser el ESPEJO exacto del patrón: invierte TODOS los montes y valles que se pliegan (contornos, crestas, bisagras plegadas, M/V reales), sin recalcular y como un solo deshacer; lo «sin plegar», los cortes y el borde no cambian (decisión del usuario 2026-12-08: invertir solo los contornos dejaba el dragón con 136 vértices que no plegaban).

#### Scenario: invertir todo
- GIVEN un dragón asignado con una polaridad
- WHEN el usuario pulsa «invertir todo»
- THEN todos los montes y valles plegados (y con ellos todos los contornos) cambian de M/V a la vez, los contornos quedan con la polaridad contraria y el resultado sigue siendo plegable TAL CUAL, sin recalcular (0 vértices rotos)

#### Scenario: regla de paridad medida
- GIVEN los 265 tramos de contorno del dragón
- WHEN se asigna por paridad
- THEN 265/265 cumplen la regla (0 excepciones)
