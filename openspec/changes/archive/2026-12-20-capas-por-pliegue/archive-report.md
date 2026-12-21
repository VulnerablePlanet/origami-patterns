# Informe de archivo: capas-por-pliegue

**Cambio**: capas-por-pliegue
**Archivado**: 2026-12-20
**Estado**: COMPLETO. El informe de verificación da APTO: todas las tareas están en `[x]`, incluidas las revisiones manuales en escritorio (5.1) y en la web (5.2).
**Almacén de artefactos**: openspec (más la exploración en engram: topic_key `sdd/capas-por-pliegue/explore`).
**Código**: integrado en `staging` con el PR #33 (implementación, 2026-12-17) y el PR #35 (notas del panel, 2026-12-20). Irá en la v0.2.2.

## Resumen

Los modos «Densidad de capas» («Sombrear por capas») y «Número de capas por color» pintan el papel pliegue a pliegue:
- Durante un tramo se ve la cuenta de capas del hito anterior.
- En la última fracción del tramo (`STEP_FADE` = 0,15) entra la del hito siguiente, exacta al completarse el pliegue.
- El color depende solo de la posición de la barra.
- La cuenta de cada hito se calcula en el cliente, en segundo plano, a partir del fotograma plano del hito: no cambian el motor, el protocolo del worker ni la caché de pistas.
- Las pistas parciales por etapas también admiten los modos de capas.

## Especificaciones sincronizadas con `openspec/specs/`

| Dominio | Acción | Detalle |
|---------|--------|---------|
| fold-layer-shading | Creada (capacidad nueva, sin base) | 12 requisitos: escalones, transición al completarse el pliegue, extremos exactos, cuenta exacta por hito, fotogramas no planos, función pura de la barra, una sola etapa, los dos modos, el cálculo no frena la barra, parciales por etapas, explicación del modo y revisión visual |

## Avisos vigentes

- Triángulos partidos: en la grulla, entre el 2,4 % y el 4,8 % de los triángulos cruzan la frontera de un hito intermedio y el borde puede verse dentado durante esa etapa. Quitarlo exige refinar la malla en el motor.
- En wasm no hay cifra de coste por hito; en la revisión de la web no se notó ningún tirón.
- `STEP_FADE` se quedó en 0,15 por decisión del usuario.
