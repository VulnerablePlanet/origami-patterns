# Propuesta: menos etapas aproximadas en patrones complejos

**Cambio**: menos-etapas-aproximadas
**Origen**: fase 3 del cambio `secuencia-plegado-3d` (archivado el 2026-12-15 con las fases 1 y 2, publicadas en la v0.2.0).
**Estado**: APLAZADO a la versión siguiente a la v0.2.0. Decisión del usuario, 2026-12-15: «podemos aparcar la fase 3 para la siguiente version despues de esta».

## Intención

En los patrones complejos (dragón, Hu Tao, GenericMan16, Bookman, los checkerboards) parte de la barra de plegado 3D cae al respaldo aproximado: cuando una etapa no llega por física se interpola, y la interpolación estira el papel. Reducir esa parte aproximada sin empeorar el resto del movimiento.

El enfoque original (del `proposal.md` y el `design.md` de `secuencia-plegado-3d`) dejaba que lo eligieran los datos del banco:

- colapso con calendario por profundidad de capa (box pleating), y/o
- maniobras ORIZU que faltan (squash, pétalo, oreja de conejo) en `flat_milestones`.

## Punto de partida

Las pruebas cortas de la puerta (partes B a G de `linea-base.md`, ver `antecedentes.md`) no dieron un candidato que mejore el movimiento sin empeorar otra cosa. Por eso el punto de partida ya no es ninguno de los candidatos del diseño original, sino **posturas intermedias reales del papel (no interpoladas)**: hitos de posición que no se fabriquen interpolando, que es justo lo que estira (sección G de `linea-base.md`, «Lo que sigue sin saberse»).

## Alcance

- Dentro: puerta de decisión con el banco completo, criterios previos y causa clasificada de cada tramo; candidato elegido con prueba corta en dos patrones antes de construir.
- Fuera: contacto real IPC (refutado 3 veces), exportar diagramas, «Aceptar todo» de propuestas, desacoplar el veto rígido (se reabre solo si un patrón sale «vetado por el rígido»).

## Capacidades

- `fold-sequence-stages` (nueva, sin implementar): `specs/fold-sequence-stages/spec.md`. No se sincroniza a `openspec/specs/` hasta que se implemente.

## Crates afectados

`engine` (`flat_milestones.rs`, `fold_track/{staged,approx}.rs`) y, si hay UI, `client`. El banco ya existe (`figure-protocol/tests/sequence_bench_test.rs`, `sequence_criteria.json`, entregado en el PR #19).

## Código previo

Las pruebas de la puerta viven en la rama `spike/tope-por-etapa`, sin fusionar. Nada de eso es producción.

## Riesgos y reversión

- Box pleating sin descomposición (GM16: 0 candidatos): el tramo aproximado sigue de respaldo.
- La mejora es aditiva: revertirla no deja la barra sin llegar al 100 %.
- Los umbrales del banco (`sequence_criteria.json`, aprobados el 2026-12-14) son objetivos, no barreras: superarlos obliga a investigar la causa y evaluar soluciones, nunca a rechazar el patrón.
