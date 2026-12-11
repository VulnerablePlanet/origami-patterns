# fold-proposals Specification

## Purpose

Todo cambio de geometría que el motor sugiere es una PROPUESTA: visible, aceptable una a una, deshacible.

## Requirements

### Requirement: regla de oro

Ningún camino (import, asignar, propuestas) MUST mover, fundir, romper ni borrar geometría del autor, ni cambiar una M/V `MvReal`, sin acción explícita del usuario. La curación de ruido del import (soldar, recortar rabillos, fundir a `TOLERANCIA_VERTICES`) se mantiene.

#### Scenario: nada aceptado, nada movido
- GIVEN el dragón importado con propuestas pendientes
- WHEN el usuario ejecuta «Calcular montes y valles» sin aceptar ninguna
- THEN 0 vértices ni segmentos cambian respecto al import
- AND la pila de deshacer no crece

### Requirement: tipos de propuesta

El motor SHOULD proponer: (a) ajuste de extremos a la rejilla detectada, solo si el movimiento es ≪ celda y reduce Kawasaki; (b) completaciones mínimas que prolongan rectas por direcciones de la rejilla para cerrar vértices impares; (c) promover `Referencia` a pliegue. El ajuste (a) MUST ser UNA sola propuesta con todos los movimientos; las completaciones (b) se minimizan por número de tramos. Hasta que (c) se acepte, la `Referencia` MUST NOT entrar en el cálculo de asignación. El umbral de (a) MUST calibrarse con más CP antes de fijarse.

#### Scenario: dragón
- GIVEN el dragón importado
- WHEN se calculan las propuestas
- THEN se ofrece promover la línea gris (2 tramos), 3 completaciones (4 celdas) y el ajuste a rejilla 22 (máx. 0,894 pt)

#### Scenario: patrón que ya pliega
- GIVEN crane, Bookman, GenericMan16, Miura o waterbomb
- WHEN se calculan las propuestas
- THEN la lista es vacía

### Requirement: aceptar una a una con deshacer

Cada propuesta MUST ser aceptable por separado, y cada aceptación MUST ser UNA mutación deshacible con Ctrl+Z. Las geometrías añadidas MUST marcarse «calculada, no del autor».

#### Scenario: aceptar y deshacer
- GIVEN una completación propuesta
- WHEN el usuario la acepta y pulsa Ctrl+Z una vez
- THEN el documento queda idéntico al previo a aceptar

#### Scenario: rechazar
- GIVEN una propuesta visible
- WHEN el usuario la ignora o rechaza
- THEN el documento no cambia y el informe de no-solución (si procede) lo refleja
