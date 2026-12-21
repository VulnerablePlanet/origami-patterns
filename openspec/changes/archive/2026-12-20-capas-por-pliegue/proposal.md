# Propuesta: el sombreado por capas avanza pliegue a pliegue

**Cambio**: capas-por-pliegue
**Origen**: petición del usuario (2026-12-17) sobre el plegado 3D: «el sombreado por capas se está pintando antes de que los pliegues se cumplan según el color, lo que hace que se vea un poco extraño; ¿es posible activar los colores solo cuando el papel esté plegado y las capas se cumplan, y que el color de cada capa se vaya poniendo según cada pliegue, consecutivamente?».
**Estado**: PLANIFICADO (explore → proposal → specs → design → tasks). Sin código de producción todavía.

## El problema (verificado en el código)

Los dos modos que pintan el papel de la pista con datos de capas tiñen con la cuenta FINAL de la figura mientras la barra todavía está plegando:

- **«Densidad de capas»** (= «Sombrear por capas», el modo de arranque). `client/src/layer_shading.rs::shown_layers(final, bar) = 1 + (final − 1)·bar`: cada región se oscurece LINEALMENTE con la barra hacia su cuenta final. Una zona que acabará con 4 capas se tiñe desde el primer fotograma, aunque el pliegue que le pone esas capas llegue en la etapa 7. El propio módulo lo documenta como «APROXIMADO (ilustrativo, NO es un cálculo geométrico)».
- **«Número de capas por color»** (`ViewMode::LayerColor`). Peor: `client/src/appearance_render.rs::sync_paper_appearance` le pasa `cache.layers.counts` (la cuenta final) sin la barra, así que con el papel PLANO (barra en 0) ya enseña los colores de la figura terminada. Ni siquiera entra la barra en su huella de repintado.

## Intención

Que el color de cada región diga cuántas capas tiene el papel **en el último estado plano que ya se completó**, y que cambie solo cuando un pliegue se completa:

- durante una etapa, cada región conserva el color de las capas que tenía al completarse el pliegue anterior (el hito anterior en el sentido del plegado);
- al completarse el pliegue de la etapa entra la cuenta del hito siguiente, con una transición corta al FINAL del tramo para que no salte;
- papel plano = 1 capa; figura final = la cuenta exacta de hoy;
- una pista de una sola etapa (sin hitos intermedios: Miura y waterbomb 3 por defecto) no se tiñe hasta que se cierra el pliegue.

## Enfoque

Política por ESCALONES, función pura de la barra, con la cuenta de cada hito calculada en el CLIENTE a partir de la geometría del fotograma del hito (opción (a) del `design.md`). Los fotogramas de los hitos son estados planos certificados; contar las caras distintas que cubren el centroide de cada triángulo da la cuenta exacta. MEDIDO antes de proponerlo (ver «Evidencia» en `design.md`): 0 triángulos distintos del oráculo exacto del motor en 70 hitos de 5 patrones (Miura 4x4, waterbomb 3, 4 y 5 forzados a etapas, grulla por etapas), con tramos aproximados y etapas fusionadas incluidas.

Descartado, con su porqué en `design.md`: que el motor/worker entregue la cuenta por hito (cambia el protocolo, `GENERATOR_VERSION` y la caché de pistas para un dato que el cliente ya puede medir exacto).

## Alcance

- Dentro:
  - política por escalones en «Densidad de capas» y en «Número de capas por color»;
  - cuenta geométrica exacta por hito, calculada bajo demanda en segundo plano (`layers_job`), un hito por tarea (también en la web);
  - pistas completas (de una etapa y por etapas, con tramos aproximados, rescates y puentes de costura) y la barra movida hacia atrás;
  - pistas PARCIALES por etapas (las que empiezan en un hito): hoy no admiten ningún modo de capas; con este cambio, sí. La parcial de una sola etapa (su primer fotograma no es plano) sigue sin capas;
  - el texto de la explicación de los modos y la documentación de `layer_shading.rs`.
- Fuera:
  - cambiar la malla de la pista para que siga las fronteras de celda de cada hito (ver riesgo de los triángulos partidos);
  - el modo «Capas por transparencia» y la figura final (ya exactos, no cambian);
  - el protocolo del worker (`PROTOCOL`) y la caché de disco (`GENERATOR_VERSION`): no cambian.

## Capacidades

- `fold-layer-shading` (nueva): `specs/fold-layer-shading/spec.md`. No existe hoy en `openspec/specs/`; se sincroniza al archivar.

## Crates afectados

Solo `client`: `layer_shading.rs`, `appearance.rs`, `appearance_render.rs`, `track_layers.rs`, `layers_job.rs`, `track_systems.rs`, `final_figure.rs` y un módulo puro nuevo (`layer_steps.rs`). `engine`, `figure-protocol` y `figure-worker` NO cambian: la regla de capas se respeta (el cliente no reimplementa el plegado; solo CUENTA caras sobre posiciones que el motor ya entrega). Todo es Rust puro sin dependencias nuevas: compila igual en wasm32.

## Riesgos y reversión

- **Triángulos partidos por una frontera de celda de un hito** (MEDIDO en la grulla: 40–82 de 1 692, el 2,4–4,8 %, en los hitos intermedios; 0 en Miura y waterbomb). La malla de la pista sigue las celdas de la FIGURA final, no las de cada hito; esos triángulos toman la cuenta de su centroide y el borde de la zona se ve en dientes de sierra durante esa etapa. Es un límite de la malla, igual para cualquier opción que pinte por triángulo. Se acepta y se revisa a mano [M]; la mejora (refinar la malla con las celdas de los hitos) es otro cambio, en el motor.
- **Coste en la web**: la tarea de capas corre en el hilo principal en wasm. Un hito por tarea acota cada bloqueo al coste de UN hito; la medida de la grulla y de GenericMan16 decide si hace falta trocear más (tarea 2.6, con PARADA).
- **Una sola etapa tarda en teñirse**: en Miura y waterbomb 3 (una sola etapa) el papel no se tiñe hasta el último tramo de la barra. Es lo que pidió el usuario («solo cuando el papel esté plegado»), pero cambia lo que hoy se ve; se dice en la explicación del modo.
- **Reversión**: el cambio es del cliente y aditivo sobre `TrackLayers`. Revertir los commits devuelve la rampa lineal de hoy; no hay datos persistidos ni protocolo que migrar.
