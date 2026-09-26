# grid-inference Specification

## Purpose

Deducir `GridFamilies` de un patrón importado a partir de sus coordenadas,
o declarar que no hay rejilla detectable — nunca inventar una.

## Requirements

### Requirement: inferencia por fracciones continuas

MUST normalizarse las coordenadas a `[0,1]` sobre la extensión del papel y
aproximarse cada una por fracciones continuas con denominador acotado
(tope 512). Las divisiones por eje MUST ser el m.c.m. de los denominadores
de ese eje, por eje (vertical, horizontal, diagonal a 45°). MUST
detectarse pendiente ±1 para `diag45`.

#### Scenario: rejilla regular de 16 se infiere 16
- GIVEN vértices que caen en una rejilla de 16 divisiones por eje
- WHEN se infiere la rejilla
- THEN `vertical` y `horizontal` MUST ser 16

#### Scenario: familia diagonal por pendiente ±1
- GIVEN pliegues a 45° y -45°
- WHEN se infiere la rejilla
- THEN `diag45` MUST reflejar esas líneas

### Requirement: tolerancia propia, distinta de `import::RELATIVE_TOLERANCE`

`GRID_TOLERANCE` MUST ser `1e-6` relativa, constante independiente de
`import::RELATIVE_TOLERANCE` (`1e-9`): preguntas distintas — "es el mismo
papel" contra "es la misma fracción racional".

#### Scenario: redondeo decimal de fichero ajeno no rompe la detección
- GIVEN coordenadas como `0.333333` (redondeo de 1/3 a 6 decimales)
- WHEN se infiere con `GRID_TOLERANCE = 1e-6`
- THEN la coordenada se reconoce como 1/3

### Requirement: sin rejilla es un resultado observable, nunca fingido

Si el m.c.m. supera 512 (`checked_mul`), o una coordenada no ajusta a
ninguna fracción de denominador acotado, esa familia MUST quedar en 0 y
MUST emitirse `GridNote::NoGridDetected { axis, reason }`. Si ninguna
familia sobrevive, el resultado MUST ser `GridSpec::Off`.

#### Scenario: m.c.m. por encima del tope no inventa rejilla
- GIVEN denominadores cuyo m.c.m. supera 512
- WHEN se infiere la rejilla
- THEN esa familia queda en 0 y se emite `NoGridDetected` con la razón de
  desbordamiento

#### Scenario: patrones a 22.5° no tienen rejilla (límite declarado, ADR-0006)
- GIVEN pliegues a múltiplos de 22.5° (sin fracción racional simple del
  papel)
- WHEN se infiere la rejilla
- THEN el resultado MUST ser `GridSpec::Off` y `NoGridDetected` MUST
  explicarlo como límite geométrico, no fallo

### Requirement: `GridSpec` como API pública honesta

MUST exponerse `GridSpec { Inherit, Off, Explicit(GridFamilies) }` como
tipo público, codificado con `grid_families` (clave serde `grid`) más un
campo nuevo `grid_off: bool` con `#[serde(default)]`. `grid_off == true`
con `grid_families` no-cero MUST ser inalcanzable vía API pública, y
`check_integrity` MUST rechazarla en ficheros a mano.

#### Scenario: combinación ilegal detectada en fichero editado a mano
- GIVEN un `.origami` a mano con `grid_off: true` y `grid: {vertical: 4,
  horizontal: 4, diag45: 0}`
- WHEN se carga con `load_project` (llama `check_integrity`)
- THEN la carga MUST fallar con error de integridad

#### Scenario: API pública no puede construir el estado ilegal
- GIVEN código que usa `set_grid_spec(GridSpec::Off)`
- WHEN se consulta `grid_families()` después
- THEN MUST devolver todo-ceros, nunca `grid_off` con familias explícitas
  a la vez

### Requirement: compatibilidad retroactiva no negociable

Todo `.origami` que abre hoy MUST seguir abriendo idéntico. `grid_off`
ausente MUST interpretarse como `false` (heredar), preservando el
significado de `grid: {vertical:0,horizontal:0,diag45:0}` en todo proyecto
guardado desde 7.1.

#### Scenario: proyecto guardado desde 7.1 sin grid_off sigue heredando
- GIVEN un `.origami` con `"grid":{"vertical":0,"horizontal":0,
  "diag45":0}` y sin la clave `grid_off`
- WHEN se carga con `load_project`
- THEN interpreta la rejilla como `GridSpec::Inherit`, idéntico a hoy

#### Scenario: check_integrity no rechaza ficheros que cargan hoy
- GIVEN cualquier `.origami` que `load_project` acepta hoy
- WHEN se carga tras añadir la nueva regla de integridad
- THEN sigue aceptándose sin error nuevo

### Requirement: `set_grid_divisions(0)` sigue siendo un error

MUST seguir devolviendo `Err`: cero no es base válida para heredar.
Apagar la rejilla es decisión de `GridSpec`, no valor de cuenta.

#### Scenario: cero divisiones sigue rechazado (test `guides_lifecycle` intacto)
- GIVEN `set_grid_divisions(0)` sobre cualquier familia
- WHEN se ejecuta
- THEN MUST devolver `Err` y el test `guides_lifecycle` de `editor-core/src/document.rs` sigue en verde sin
  modificarse
