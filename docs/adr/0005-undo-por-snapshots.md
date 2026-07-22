# ADR-0005 — Undo/redo del editor por SNAPSHOTS, no por Command pattern

- **Estado:** aceptada (Fase 6.1, 2026-07-22; reafirmada en el cierre 6.9).
- **Contexto:** el editor profesional (Fase 6) necesita deshacer/rehacer sobre
  el documento (`EditorDocument`: capas, elementos, grupos, guías, referencias,
  restricciones). La investigación (`research/…`) propone el patrón **Command**
  clásico (cada edición es un objeto con `do`/`undo` inversos, apilados). El
  repo ya tenía, desde la Fase 4, un `History<T>` genérico por **snapshots**
  (clona el estado completo y guarda una pila acotada), usado por el plegado 3D.

## Decisión

El undo/redo del editor **reutiliza `client/src/history.rs::History<EditorDocument>`**
(snapshots + `push_if_changed`, granularidad por GESTO), NO el patrón Command.

- Cada gesto efectivo (dibujar, borrar, mover, reasignar, transformar, resolver
  restricciones, generar) empuja un clon del documento con `push_if_changed`;
  un `DerefMut` sin cambio real (gesto degenerado) no crea entrada.
- Deshacer/rehacer restauran el snapshot; la selección se re-poda contra el
  documento restaurado (`retain_existing`).

## Justificación

- **El documento es PEQUEÑO** (cientos de elementos): clonar es barato —
  microsegundos— frente al coste de la interacción o del planarizado.
- **Ya existe y está probado.** `History<T>` es genérico y cubierto por tests
  desde la Fase 4; reusarlo es KISS y DRY. El patrón Command exigiría un objeto
  inverso por cada operación (mover, borrar, agrupar, cambiar asignación,
  pegar, resolver constraints, generar…) y mantener sus inversos correctos —
  superficie de bug proporcional al número de operaciones, justo lo que un
  editor con muchas operaciones NO quiere.
- **Correctitud por construcción.** Un snapshot es el estado exacto; no hay
  inversos que puedan divergir del `do`. La fuente de verdad es el documento,
  y el CP siempre se re-deriva de él (`planarize`) — no hay estado paralelo que
  un `undo` mal escrito pudiera dejar inconsistente.
- **Composición trivial.** Un gesto que toca varias entidades (transformar una
  selección, resolver un sistema de restricciones) es UN snapshot; con Command
  habría que agrupar comandos en transacciones.

## Consecuencias

- `EditorDocument` es `Clone + PartialEq` (requisito del snapshot y del
  `push_if_changed`). Todos sus campos derivan `serde` para el proyecto (6.5).
- El coste de memoria es `capacidad × tamaño del documento`; acotado por
  `DEFAULT_CAPACITY` y despreciable a esta escala.
- La invalidación de la validación en vivo NO usa el historial: se cachea por
  `EditorDocument::validation_hash` (6.9) — un `u64` de la geometría del
  plegado, independiente del undo.
- Si algún día el documento creciera a decenas de miles de elementos y el clon
  por gesto pesara, se revisaría (p. ej. snapshots por diffing estructural),
  pero NO el patrón Command: seguiría sin pagar su complejidad.
