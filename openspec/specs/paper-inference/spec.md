# paper-inference Specification

## Purpose

Deducir el contorno del papel cuando un patrón importado no declara un único
lazo `Border` cerrado, de forma predecible y siempre reportada — nunca
silenciosa.

## Requirements

### Requirement: estricto por defecto

`document_from_crease_pattern` MUST mantener su firma pública actual y MUST
seguir devolviendo `ImportError::UnsupportedPaperShape` cuando no exista un
único lazo cerrado `Border` en el crease pattern. Los llamadores existentes
(presets, candidatos del generador VAE) MUST NOT cambiar de comportamiento.

#### Scenario: preset sin Border sigue fallando igual que hoy
- GIVEN un crease pattern generado por un preset sin lazo Border cerrado
- WHEN se llama `document_from_crease_pattern`
- THEN se devuelve `ImportError::UnsupportedPaperShape`
- AND el llamador (preset) lo trata como un bug del generador, no como
  fichero ajeno

#### Scenario: candidato VAE sin Border sigue fallando igual que hoy
- GIVEN un crease pattern candidato del generador VAE sin lazo Border
- WHEN se llama `document_from_crease_pattern`
- THEN el resultado y el comportamiento del llamador MUST ser idénticos a
  hoy

### Requirement: fallback opcional por caja envolvente

El sistema MUST ofrecer `document_from_crease_pattern_with(cp,
&ImportOptions)` con `paper_fallback: PaperFallback::BoundingBox`, que
infiere el papel como la caja envolvente alineada a ejes de todos los
segmentos del patrón cuando no hay un lazo `Border` cerrado, salvo que el
contorno sean varias hojas separadas (requisito siguiente).

#### Scenario: `.cp` sin contorno abre con papel inferido
- GIVEN un patrón `.cp` sin líneas de tipo `1` (Border) que cierren un lazo
- WHEN se importa con `ImportOptions { paper_fallback: BoundingBox }`
- THEN el documento abre con el papel igual a la caja envolvente
  axis-aligned de los segmentos

### Requirement: varias hojas separadas abren la mayor

Con `paper_fallback: BoundingBox`, si TODAS las aristas `Border` forman dos o
más lazos cerrados cuyas cajas envolventes no se pisan, el papel MUST ser el
lazo de mayor área, con su forma. Los trazos que caen dentro de las otras hojas
MUST NOT entrar en el documento, y el sistema MUST emitir
`ImportNote::SheetsLeftOut { sheets, creases }` con cuántas hojas y cuántos
trazos quedan fuera. MUST NOT emitir `PaperInferred`: el papel está declarado.
La ventana MUST decirlo.

#### Scenario: el archivo trae el patrón y, al lado, la copia de una esquina
- GIVEN un `.cp` con un cuadrado de 400 y otro separado de 143, cada uno con su
  contorno cerrado
- WHEN se importa
- THEN el papel es el cuadrado de 400, sin trazos del otro
- AND `notes` contiene `SheetsLeftOut { sheets: 1, .. }` y no `PaperInferred`

#### Scenario: un agujero no es otra hoja
- GIVEN un lazo `Border` dentro de otro
- WHEN se importa
- THEN se aplica la caja envolvente con su aviso, como sin contorno

#### Scenario: en estricto no se elige
- GIVEN dos lazos `Border`, separados o no
- WHEN se llama `document_from_crease_pattern`
- THEN se devuelve `ImportError::UnsupportedPaperShape`

### Requirement: la caja inferida se reporta, nunca es silenciosa

Cuando el papel se infiere por caja envolvente, el sistema MUST emitir
`ImportNote::PaperInferred { from_bbox: true }` en `ImportOutcome.notes`.

#### Scenario: aviso de papel inferido
- GIVEN un patrón importado con fallback de caja envolvente activo
- WHEN el papel no venía marcado por un `Border`
- THEN `ImportOutcome.notes` MUST contener `ImportNote::PaperInferred {
  from_bbox: true }`

#### Scenario: patrón que no llega al borde del papel real
- GIVEN un patrón cuyas aristas no tocan los cuatro lados del papel
  original
- WHEN se infiere la caja envolvente
- THEN la caja resultante MUST ser menor que el papel real
- AND el sistema MUST seguir emitiendo `ImportNote::PaperInferred {
  from_bbox: true }` (la UI decide cómo mostrarlo)
