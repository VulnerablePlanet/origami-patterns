# pattern-import Specification

## Purpose

Importar FOLD y `.cp` de ORIPA a un `EditorDocument`: despacho por
contenido, tolerancia a variantes de formato, errores explicables en vez de
silenciosos.

## Requirements

### Requirement: FOLD sin `edges_assignment`

`edges_assignment` MUST tratarse como OPCIONAL (FOLD 1.2). Ausente → cada
arista `"U"` → `CreaseAssignment::Flat`.

#### Scenario: FOLD válido sin edges_assignment
- GIVEN un FOLD con `edges_vertices` pero sin `edges_assignment`
- WHEN se importa
- THEN abre sin error y todas las aristas quedan `Flat`

#### Scenario: FOLD con edges_assignment parcial
- GIVEN `edges_assignment` más corto que `edges_vertices`
- WHEN se importa
- THEN las aristas sin entrada correspondiente caen a `Flat`

### Requirement: resolución de frames FOLD

MUST resolverse `file_frames`/`frame_inherit`/`frame_parent`, heredando
campo a campo desde el padre (raíz = objeto de nivel superior), con
detección de ciclos. MUST elegirse el primer frame con `"creasePattern"`
en `frame_classes`; si ninguno, el frame 0; si no hay frames, la raíz.

#### Scenario: patrón vive en un frame no-raíz
- GIVEN `file_frames[1].frame_classes` con `"creasePattern"`,
  `frame_inherit: true`, `frame_parent: 0`
- WHEN se importa
- THEN el documento combina los campos del frame 1 con los heredados del 0

#### Scenario: vertices_coords ausente, heredado del padre
- GIVEN un frame sin `vertices_coords`, `frame_inherit: true`, padre con
  coordenadas
- WHEN se importa
- THEN usa las coordenadas del padre sin reportar error

#### Scenario: ciclo de herencia no cuelga
- GIVEN `frame[0].frame_parent: 1` y `frame[1].frame_parent: 0`, ambos
  heredando
- WHEN se importa
- THEN la resolución MUST terminar, con error o nota — nunca colgarse

### Requirement: `frame_unit` se reporta, no se finge

MUST leerse si está presente, MUST NOT reinterpretarse como escala del
documento, y MUST emitirse como `ImportNote::DeclaredUnit(String)`.

#### Scenario: FOLD declarado en milímetros
- GIVEN `frame_unit: "mm"`
- WHEN se importa
- THEN la geometría se normaliza igual que sin unidad y `notes` incluye
  `DeclaredUnit("mm")`

#### Scenario: FOLD sin frame_unit
- GIVEN un FOLD sin `frame_unit`
- WHEN se importa
- THEN no se emite `DeclaredUnit`

### Requirement: parser `.cp` de ORIPA

Texto plano: un segmento por línea, 5 tokens (`type x0 y0 x1 y1`), sin
cabecera ni unidades. Línea con ≠5 tokens o token no numérico MUST abortar
esa línea con error explicable, MUST NOT abortar el fichero completo
(tolerante como `LoaderCP.java`).

#### Scenario: `.cp` bien formado
- GIVEN la línea `2 0.0 0.0 1.0 1.0`
- WHEN se importa
- THEN produce un segmento `Mountain`

#### Scenario: línea con tokens de más
- GIVEN una línea con 6 tokens
- WHEN se parsea
- THEN esa línea reporta error y el resto del fichero sigue importándose

### Requirement: mapeo de códigos `.cp`

MUST ser `0→Flat, 1→Border, 2→Mountain, 3→Valley, 4→Flat, 9→no soportado`.
Código desconocido MUST caer a `Flat` (como AUX en ORIPA), nunca abortar.

#### Scenario: CUT de ORIPA es el contorno del papel, no un corte
- GIVEN una línea `.cp` tipo `1` (CUT en `OriLine.java`)
- WHEN se importa
- THEN el segmento es `Border` y MUST NOT ser `Cut` bajo ninguna
  circunstancia

#### Scenario: código desconocido no aborta
- GIVEN una línea tipo `7`
- WHEN se importa
- THEN el segmento es `Flat` y el resto sigue importándose

#### Scenario: código 9 (CUT_MODEL) no soportado
- GIVEN una línea tipo `9`
- WHEN se importa
- THEN MUST reportarse no soportado, MUST NOT interpretarse como corte del
  papel

### Requirement: despacho por contenido, no por extensión

MUST decidirse el formato por olfateo, con autoridad sobre la extensión:
primer carácter no blanco `{` → FOLD; si no, primer token entero pequeño →
`.cp`. Aplica también al pegado en wasm (sin nombre de fichero).

#### Scenario: fichero .fold con contenido .cp (renombrado)
- GIVEN un `.fold` cuyo contenido es texto `.cp`
- WHEN se importa
- THEN se procesa como `.cp` por contenido

#### Scenario: pegar contenido FOLD en wasm sin fichero
- GIVEN texto pegado que empieza por `{`
- WHEN se procesa el pegado
- THEN se despacha como FOLD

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
