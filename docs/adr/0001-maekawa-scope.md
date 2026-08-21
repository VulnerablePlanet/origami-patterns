# ADR-0001: Alcance del teorema de Maekawa en la validación

## Estado
Aceptado (2026-07-07).

## Contexto
Maekawa (|M − V| = 2 en cada vértice interior) es condición necesaria para el
plegado PLANO. El MVP genera CPs rígidamente plegables cuyo estado objetivo
(domo/puente) NO es plano; para esos patrones Maekawa no es condición
necesaria de validez física.

## Decisión
`ValidationConfig.strict_flat_foldability: bool` (default: `false`).
- `false`: una violación de Maekawa se reporta como `Warning` en el
  `ValidationReport` y no invalida el CP.
- `true`: fallo duro, para pipelines que exijan plegado plano (p. ej. el
  dataset de Fase 1 si la gramática garantiza flat-foldability).

> SUPERADO por el [ADR-0009](0009-kawasaki-avisa-no-veta.md) en la parte de
> Kawasaki: es condición de APLANADO igual que Maekawa, y vetaba patrones que
> pliegan (medido). Hoy avisa. La rigid-foldability y las colisiones siguen
> siendo fallo duro.

Kawasaki y la rigid-foldability (barra-bisagra + Möller) se mantienen SIEMPRE
como fallo duro, por especificación del proyecto: ningún CP se muestra al
usuario sin pasarlas.

## Consecuencias
- El VAE puede entrenarse sobre datasets mixtos sin descartar CPs rígidos no
  planos válidos.
- Los tests de Fase 0 deben cubrir ambos modos del flag.
- El informe persiste la violación aunque sea Warning (valor como dataset).
