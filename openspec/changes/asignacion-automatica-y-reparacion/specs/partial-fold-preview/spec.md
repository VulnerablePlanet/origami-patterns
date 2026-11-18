# partial-fold-preview Specification

## Purpose

Mostrar en 3D un patrón con tramos imposibles dejándolos planos, avisando cuáles, sin cambiar el documento ni el formato persistido.

## Requirements

### Requirement: `Flat` solo transitorio

Los tramos imposibles MUST marcarse `Flat` únicamente en el CP derivado dentro de `compute_build`. El documento, `.origami` y los exportadores MUST NOT cambiar.

#### Scenario: documento intacto
- GIVEN el dragón con vértices imposibles
- WHEN se construye el 3D parcial
- THEN el documento y su serialización MUST ser idénticos a antes

### Requirement: aviso de tramos planos

La construcción MUST emitir un aviso (`warning: true`) que liste qué tramos quedaron planos, localizables por un punto (p. ej. punto medio).

#### Scenario: aviso con tramos
- GIVEN un CP con tramos imposibles
- WHEN termina `compute_build`
- THEN el aviso MUST enumerar los tramos dejados planos

### Requirement: sin defectos, sin cambios

Si no hay tramos imposibles, el CP MUST ser el actual y MUST NOT haber aviso; Bookman, GenericMan16 y `fold/*.fold` MUST dar resultados idénticos.

#### Scenario: regresión
- GIVEN Bookman
- WHEN se construye el 3D
- THEN MUST NOT aparecer `Flat` ni aviso

### Requirement: conectividad de caras

El 3D parcial MUST NOT desconectar caras unidas solo por una `Flat` en el camino rígido (`bar_hinge`); un test pequeño MUST medirlo antes de habilitar la función.

#### Scenario: dos caras unidas por una `Flat`
- GIVEN un CP mínimo con dos caras unidas solo por una `Flat`
- WHEN se construye por el camino rígido
- THEN las caras MUST seguir conectadas o el sistema MUST avisar de la limitación

## Límites explícitos

`Flat` persistente (campo en `SegmentAssignment`/`.origami`) queda fuera de alcance.
