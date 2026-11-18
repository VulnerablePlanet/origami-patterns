# adaptive-vertex-merge Specification

## Purpose

Fundir vértices cercanos más allá de la tolerancia conservadora del importador, solo si con ello BAJA la cuenta de vértices imposibles, con tope y aviso.

## Requirements

### Requirement: condicionada a bajar la cuenta

Tras el diagnóstico, la fusión MUST aplicarse solo si el número de vértices imposibles tras fundir es estrictamente menor; en caso contrario MUST descartarse sin cambios.

#### Scenario: dragón 34 a 24
- GIVEN el dragón con mínimo 34 vértices imposibles
- WHEN se funde hasta ≤ 1,2 u (≈ 0,3 % del papel)
- THEN la cuenta MUST bajar a 24 y la fusión MUST aplicarse con aviso

#### Scenario: no baja, no se aplica
- GIVEN un patrón cuya fusión no reduce la cuenta
- WHEN se evalúa
- THEN el CP MUST quedar idéntico y MUST NOT aplicarse ninguna fusión

### Requirement: tope y aviso

El desplazamiento MUST estar limitado a ≈ 0,3 % del papel, con tope en el número de vértices tocados. MUST emitirse una nota localizable con la lista de fusiones realizadas.

#### Scenario: excede el tope
- GIVEN dos vértices a más del tope relativo
- WHEN se evalúa la fusión
- THEN MUST NOT fundirse

### Requirement: reutilizar el criterio del importador

La lógica (representante = vértice de mayor grado, sin cadenas) MUST extraerse de `formats` a `engine`; el importador PDF MUST conservar exactamente su comportamiento y `TOLERANCIA_VERTICES`.

#### Scenario: importador sin cambios
- GIVEN los PDF existentes de prueba
- WHEN se importan tras la extracción
- THEN la salida y las notas MUST ser idénticas

### Requirement: sin defecto, sin fusión

Si el patrón ya es plegable, MUST NOT fundirse nada. Deshacer, si la fusión se aplicó al documento, MUST restaurarlo exactamente.

#### Scenario: patrón correcto
- GIVEN Hu Tao reasignado
- WHEN se evalúa la fusión
- THEN MUST NOT haber cambios

## Límites explícitos

Importador PDF más agresivo fuera de alcance: su tolerancia fija no cambia.
