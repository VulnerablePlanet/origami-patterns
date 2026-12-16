# Informe de archivo: secuencia-plegado-3d

**Cambio**: secuencia-plegado-3d
**Archivado**: 2026-12-15
**Estado**: COMPLETO CON AVISOS en las fases 1 y 2 (verify-report: PASS WITH WARNINGS, sin CRITICAL). La fase 3 NO se hizo: pasó al cambio `menos-etapas-aproximadas`.
**Almacén de artefactos**: hybrid (openspec + engram: topic_key `sdd/secuencia-plegado-3d/archive-report`)
**Código**: integrado en `staging` y publicado en la v0.2.0 (2026-12-16 UTC): PR #18 (fase 1) y PR #19 (fase 2, banco).

## Resumen

- Fase 1 (PR #18): el afinado NEB arranca solo si aporta y con tope de coste, con aviso y liberación; el trabajo 3D pesado (build de Hu Tao) sale del hilo de la UI y se puede cancelar en escritorio y web (protocolo 8, ranuras de worker, Esc y «Cancelar»); ruta rápida del solver rígido para patrones grandes; defectos de borde (abanicos y tiras) en el diagnóstico.
- Fase 2 (PR #19): banco de medición `#[ignore]` reproducible, con criterios fijados antes de medir (`sequence_criteria.json`) y línea base (`linea-base.md`, partes A a G).

## Especificaciones sincronizadas con `openspec/specs/`

| Dominio | Acción | Detalle |
|---------|--------|---------|
| fold-3d-responsiveness | Creada (capacidad nueva, sin base) | 4 requisitos: la UI responde durante el cálculo, cancelación, resultado de un cálculo cancelado, sin regresión del resultado |
| fold-refinement | Creada (capacidad nueva, sin base) | 5 requisitos: arranca solo si aporta, tope de coste estimado, aviso en español llano, liberar el trabajo si se pausa, se conserva la ganancia del waterbomb |
| fold-sequence-bench | Creada (capacidad nueva, sin base) | 6 requisitos: corpus, métricas, criterios previos, un límite superado abre una investigación, banco ignorado y reproducible, detección del veto rígido |
| mv-auto-assignment | Modificada | MODIFIED 1: «informe honesto y localizable» sustituido por la versión con defectos de borde (abanico y tira) y 4 escenarios nuevos; sin ADDED ni REMOVED. Conserva la línea `(Previously: ...)` como el resto de specs |
| fold-sequence-stages | NO sincronizada | No se implementó: se movió con `git mv` a `openspec/changes/menos-etapas-aproximadas/specs/` |

## Estado de las tareas

`tasks.md`: todas las tareas de los PR 1 y 2 en `[x]`. La sección de la fase 3 (tarea 6.1) se movió a `menos-etapas-aproximadas` y aquí queda una línea de remisión. 4.3 (prueba manual del usuario en escritorio) se cerró el 2026-12-15.

## Informe de verificación (verify-report)

Veredicto: PASS WITH WARNINGS. Todo lo que promete el PR 1 se cumple y está medido (build de Hu Tao de 194 s a 0,6 s en un worker, tareas largas ≤ 96 ms, cancelación por clic y por Esc). Los avisos W1, S1, S2, S3 y W3 se trataron en el Lote 5 (detalle en `apply-progress.md`); el Lote 6 corrigió Esc y la barra en escritorio.

Avisos que siguen vigentes:

- Cancelar en escritorio libera la interfaz al instante, pero el hilo de cálculo puede seguir hasta 4,4 s (construcción de Miura 16×16) o 7,3 s (plegado completo de GenericMan16) tras cancelar.
- W3: el enlace de shaders WebGL en 2 fotogramas, pendiente de medir en GPU real; sin arreglo.
- Sin probar: el afinado arrancando de verdad en un patrón sin pista (solo pruebas), Hu Tao con la figura completa, firmas de Windows/macOS, navegadores distintos de Chromium, patrones de más de 1 500 pliegues.

## Fase 3 separada

Aplazada por decisión del usuario (2026-12-15). Pasa al cambio `openspec/changes/menos-etapas-aproximadas/` con su spec `fold-sequence-stages`, la tarea 6.1 y un `antecedentes.md` que apunta a `linea-base.md` (partes A a G). Punto de partida: posturas intermedias reales del papel. El código de las pruebas vive en la rama `spike/tope-por-etapa`, sin fusionar.

## Verificación del archivo

- Specs sincronizadas en `openspec/specs/` (tres dominios nuevos, mv-auto-assignment modificada).
- Carpeta movida con `git mv` a `openspec/changes/archive/2026-12-15-secuencia-plegado-3d/`, con todos los artefactos (exploration, design, specs delta, tasks, apply-progress, verify-report, linea-base) y sin `fold-sequence-stages`.
- Referencia a la ruta vieja actualizada en el comentario de `engine/src/bar_hinge_cost_bench.rs` (solo un comentario).
