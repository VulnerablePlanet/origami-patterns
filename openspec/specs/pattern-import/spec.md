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
