# Tareas: menos etapas aproximadas

TDD estricto, igual que en `secuencia-plegado-3d`: ROJO (prueba nombrada) → VERDE → REFACTOR. Prueba: `CARGO_TARGET_DIR='F:\cargo-target\origami' cargo test -p <crate> --profile ci <filtro>`. Nunca `cargo build`.

> **APLAZADA a la versión siguiente a la v0.2.0** (decisión del usuario, 2026-12-15: «podemos aparcar la fase 3 para la siguiente version despues de esta»). Las pruebas cortas de la puerta (partes B a G de `linea-base.md`) no dieron un candidato que mejore el movimiento sin empeorar otra cosa: subir topes solo rescata 4 invertidas pequeñas; M quita el estirado y los saltos pero arruga y sube el traspaso; ni la resistencia entre capas ni el orden quitan la arruga. Punto de partida al retomarla: posturas intermedias reales del papel (no interpoladas), ver la sección G. El código de las pruebas vive en `spike/tope-por-etapa`, sin fusionar.

(Venía como «PR 3 (Fase 3)» de `secuencia-plegado-3d`; la numeración 6.1 se conserva.)

- [ ] 6.1 Puerta de decisión: banco completo, criterios previos y causa clasificada de cada tramo; elegir candidato (≥ 50 %) o el que más estira; prueba corta en dos patrones. Nada se construye antes.
