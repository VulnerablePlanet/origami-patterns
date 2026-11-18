# fold-repair-report Specification

## Purpose

Cuando no hay asignación localmente plegable, informar del MÍNIMO de vértices imposibles, localizables en el lienzo, declarando si es óptimo o solo el mejor encontrado.

## Requirements

### Requirement: minimizar vértices imposibles

El informe MUST minimizar el número de VÉRTICES imposibles (no el de tramos) y MUST indicar su calidad: `Optimal` (cota probada) o `BestFound` (tope de conflictos/tiempo alcanzado).

#### Scenario: dragón, mínimo 34 de 286
- GIVEN el dragón de Lang
- WHEN se calcula el informe sin fusión
- THEN MUST listar 34 vértices imposibles con calidad `Optimal`, o `BestFound` con cifra declarada si hay tope

#### Scenario: tope alcanzado se distingue
- GIVEN un tope de conflictos que se agota
- WHEN se calcula el informe
- THEN la calidad MUST ser `BestFound` y MUST NOT presentarse como mínimo probado

### Requirement: informe localizable

Cada vértice imposible MUST llevar `(VertexId, posición de papel, motivo)`. El cliente MUST convertirlo a `RejectionInfo` con `warning: true`; el clic en un ítem MUST centrar el lienzo en esa posición.

#### Scenario: clic localiza
- GIVEN un informe con vértices imposibles
- WHEN el usuario pulsa un ítem del diálogo
- THEN el lienzo MUST enfocar la posición de ese vértice

### Requirement: casos sin defecto

Si el patrón es plegable localmente, el informe MUST estar vacío y MUST NOT emitir aviso. El informe MUST NOT modificar el documento.

#### Scenario: patrón correcto
- GIVEN Hu Tao tras reasignar
- WHEN se calcula el informe
- THEN la lista MUST ser vacía y MUST NOT haber aviso

## Límites explícitos

Vértices de borde fuera de alcance (defecto de Hu Tao en el borde no se informa). Sin confirmación global de capas.
