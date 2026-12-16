# Tareas: menos etapas aproximadas

TDD estricto, igual que en `secuencia-plegado-3d`: ROJO (prueba nombrada) → VERDE → REFACTOR. Prueba: `CARGO_TARGET_DIR='F:\cargo-target\origami-rescate' cargo test -p <crate> --profile ci <filtro>`. Nunca `cargo build`.

> **APLAZADA a la versión siguiente a la v0.2.0** (decisión del usuario, 2026-12-15: «podemos aparcar la fase 3 para la siguiente version despues de esta»). Las pruebas cortas de la puerta (partes B a G de `linea-base.md`) no dieron un candidato que mejore el movimiento sin empeorar otra cosa: subir topes solo rescata 4 invertidas pequeñas; M quita el estirado y los saltos pero arruga y sube el traspaso; ni la resistencia entre capas ni el orden quitan la arruga. Punto de partida al retomarla: posturas intermedias reales del papel (no interpoladas), ver la sección G. El código de las pruebas vive en `spike/tope-por-etapa`, sin fusionar.

(Venía como «PR 3 (Fase 3)» de `secuencia-plegado-3d`; la numeración 6.1 se conserva.)

> **RETOMADA para la v0.2.1** (decisión del usuario, 2026-12-16): construir el rescate con caras rígidas (Mf). Diseño: [design.md](design.md). `kf` en la marcha normal, descartado (parte I).

- [x] 6.1 Puerta de decisión: banco completo, criterios previos y causa clasificada de cada tramo; candidato elegido y prueba corta. Partes H e I de [investigacion-posturas.md](investigacion-posturas.md): Mf.
- [x] 6.2 Diseño de Mf (`design.md`) y escenarios del spec.
- [x] 6.3 ROJO→VERDE: veredicto del rescate (`rescue_verdict`: certificada / candidata / respaldo) y `rescue_params` (`kf` ×100 solo en el rescate).
- [x] 6.4 ROJO→VERDE: el rescate en `staged.rs` (entra en el tope por etapa y en la etapa fallida sin fusión; tope propio; sin rescate con el tope de la pista agotado; compite con la interpolación en `approximate()`). Interruptores de test `with_test_rescue_stage`, `with_test_rescue_compete` y `with_test_without_rescue`.
- [x] 6.5 Pruebas de integración: determinismo (1 y 4 hilos), el rescate que no certifica compite con la interpolación (respaldo exacto si gana ella) y la marcha normal igual con y sin rescate (Miura de 3 etapas y waterbomb 3 con fusión; la grulla, en los controles del banco).
- [x] 6.6 `GENERATOR_VERSION` del caché de pistas a 14.
- [ ] 6.7 Banco: los 7 patrones con colapso aproximado más los controles, base frente a Mf, con el traspaso con la barra del método y con la de la base. `verify-report.md`.
