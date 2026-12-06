# Delta for pattern-import

## ADDED Requirements

### Requirement: avisos de importación legibles

Los avisos de importación mostrados al usuario MUST verse completos con ajuste de línea, sin cortarse en el borde del panel ni desbordarlo. El texto de usuario MUST NOT contener jerga interna (`denominador`, `tolerancia`, `ADR-`) ni espacios dobles. El razonamiento técnico de la inferencia (`reason`) MUST conservarse para el registro, no mostrarse al usuario. [P]

#### Scenario: aviso largo con ajuste de línea
- GIVEN un aviso de 300 caracteres y un ancho disponible de 400 px
- WHEN se pinta la lista de avisos
- THEN el ancho usado (`used_rect`) no supera 400 px y el texto completo es visible en varias líneas

#### Scenario: texto sin jerga ni espacios dobles
- GIVEN la nota de «sin rejilla» generada al importar
- WHEN se inspecciona el texto mostrado
- THEN no contiene `denominador`, `tolerancia`, `ADR-` ni dos espacios seguidos

#### Scenario: el detalle técnico va al registro
- GIVEN una inferencia de rejilla que falla con un `reason` técnico
- WHEN se importa el patrón
- THEN el `reason` se escribe en el registro y no aparece en la lista de avisos

### Requirement: nota de «sin rejilla» explicada al usuario

Cuando la inferencia no encuentra una rejilla regular, la nota MUST decir exactamente: «Este patrón no encaja en una rejilla regular: sus pliegues no caen en divisiones iguales del papel (es lo normal con ángulos como 22,5° o con diseños de árbol). Hemos puesto una rejilla de ayuda de N×N a la escala del patrón; no es la suya, y puedes cambiarla en el panel Rejilla. El imán a extremos, cruces y puntos medios funciona igual sin rejilla.» donde N MUST ser el número de divisiones de la rejilla REAL aplicada al documento, no un valor fijo. La spec `grid-inference` y el texto técnico de `editor-core` no cambian. [P]

#### Scenario: N coincide con la rejilla aplicada
- GIVEN un patrón sin rejilla regular al que se le puso una rejilla de 16×16
- WHEN se compone la nota
- THEN contiene «rejilla de ayuda de 16×16» y 16 es la división de la rejilla del documento importado

#### Scenario: otra escala, otro N
- GIVEN otro patrón sin rejilla regular al que se le puso una rejilla de 8×8
- WHEN se compone la nota
- THEN contiene «8×8» y no «16×16»

#### Scenario: solo fallan las diagonales
- GIVEN un patrón cuyos ejes encajan en una rejilla pero cuyas diagonales no (no se pone rejilla de ayuda a escala)
- WHEN se compone la nota
- THEN dice exactamente «Las diagonales de este patrón no encajan en una rejilla regular (es lo normal con ángulos como 22,5°); la rejilla se queda sin diagonales y puedes cambiarla en el panel Rejilla. El imán a extremos, cruces y puntos medios funciona igual sin rejilla.» (texto aprobado por el usuario el 2026-12-05) [P]

#### Scenario: patrón con rejilla inferida
- GIVEN un patrón cuya rejilla se infiere con éxito
- WHEN se importa
- THEN NO se emite la nota de «sin rejilla»
