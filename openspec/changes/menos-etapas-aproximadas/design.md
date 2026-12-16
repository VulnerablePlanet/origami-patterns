# Diseño: rescate con caras rígidas (Mf)

**Cambio**: menos-etapas-aproximadas
**Decisión del usuario (2026-12-16)**: construir para la app el rescate M con caras 100 veces más rígidas (Mf), dentro de la v0.2.1. Los criterios no cambian: el traspaso se compara como hoy (con la barra del método). La comparación con la barra de la línea base NO está aprobada; se informa en una columna aparte. `kf` en la marcha normal queda descartado (parte I).

Evidencia: [investigacion-posturas.md](investigacion-posturas.md), partes H e I. Código de las pruebas: rama `spike/posturas-intermedias` (no se fusiona; aquí se porta limpio, sin variables de entorno).

## Qué es Mf

Cuando una etapa no llega a su hito por la marcha normal, se intenta **una vez** un camino físico distinto antes de interpolar:

- el papel arranca en el hito más plegado (`s = 0`, todas las bisagras con el objetivo del hito menos plegado);
- un **muelle de posición** tira de cada nodo hacia el hito menos plegado, alineado por Kabsch. Es el mismo muelle del acercamiento final (`approach_k`), pero sin esperar a que la marcha acabe;
- el muelle se endurece por escalones hasta `1e2` y después se suelta y se afina, como en el acercamiento de hoy;
- las **bisagras de cara valen 100 veces** las de pliegue (`kf = 100·kc`) solo en este intento. Es lo que quita la arruga de M: el curvado baja de 8,5–35,3° a 3,4–7,5° con las mismas unidades (H4, I5).

## Dónde entra

En `fold_track/staged.rs`, en los dos sitios donde hoy una etapa pasa a TRAMO APROXIMADO:

1. **Tope por etapa** (`advance_stages`, `j.units > stage_units_cap`): hoy hace `abandon`. Con Mf, primero `start_rescue(causa)`; si no procede, `abandon` como hoy.
2. **Etapa fallida sin fusión** (`advance_stages`, bucle de fallidas): hoy hace `make_approx`. Con Mf, primero `start_rescue(causa)`; si no procede, `make_approx` como hoy.

La fusión con las etapas menos plegadas (`StageJob::rescue`, mallas de ≤ 400 nodos) va antes que Mf y no cambia. Una etapa en rescate no se fusiona.

El rescate NO se intenta:

- si la etapa ya está en rescate o ya es aproximada;
- si no tiene malla, o si su fallo es `BadMesh`;
- si el interruptor de test la anuló (`forced`), salvo con el interruptor propio del rescate;
- si ya se agotó el tope de toda la pista (`over_cap`): ahí las etapas que faltan van directas a la interpolación, como hoy.

**Una etapa que llega por la marcha normal no pasa nunca por aquí.** Por eso la grulla y el 3x3_SC salen idénticos, con las mismas unidades (I2, controles).

## Parámetros

Constantes, sin variables de entorno:

| Constante | Valor | De dónde sale |
|---|---|---|
| `RESCUE_KF_SCALE` | 100 | H4: barrido ×10/×100/×1000. El curvado baja de forma monótona; el traspaso de Bookman es igual en los tres (94–96 %). |
| `RESCUE_STRAIN_MAX` | 0,1 | El tope de estirado de M en la prueba (`SPIKE_MUELLE`). El peor rescate aceptado medido es el del dragón: 0,093. |
| Escalones del muelle | malla < `RESCUE_COARSE_NODES`: desde el escalón 0, de uno en uno (`d0s1`). Malla ≥ `RESCUE_COARSE_NODES`: desde el 6, de dos en dos (`d6s2`). | Así se midió Mf: `d0s1` en los seis patrones de H4 (≤ 1 453 nodos) y `d6s2` en el dragón (2 778 nodos, I5). La parte E midió que `d6s2` estira 2–3 veces más en los colapsos pequeños. |
| `RESCUE_COARSE_NODES` | 2 000 | Entre los dos tamaños medidos (1 453 y 2 778). Es un umbral de UN solo patrón por encima; queda como riesgo. |
| `RESCUE_UNITS_CAP` | 400 000 | Tope propio de un rescate (ver Presupuesto). |

Las iteraciones por escalón son las del acercamiento (`APPROACH_ITERS`, 40). `kf` se multiplica en los `Params` con que se construye el `Model` del intento de rescate. `Params::staged()` no cambia, y la marcha normal, el afinado y el acercamiento de las demás etapas tampoco.

## Veredicto y marca

Al terminar el rescate (`finish_frames`), con el estirado propio p99 del movimiento (`strain`), la distancia real al hito (`end_rms`) y el mayor salto (`disp_max`):

| Resultado | Condición | Qué sale |
|---|---|---|
| **Certificada** | `strain ≤ APPROACH_STRAIN_MAX` (5e-3), `end_rms ≤ FLAT_RMS_MAX`, `disp_max ≤ CONTINUITY_MAX` | Etapa física, SIN marca. Es el mismo criterio que ya certifica un acercamiento. |
| **Candidata** | `strain ≤ RESCUE_STRAIN_MAX`, `end_rms ≤ FLAT_RMS_MAX`, `disp_max ≤ CONTINUITY_MAX` | Sigue siendo APROXIMADA. Compite con la interpolación de hoy y se queda la que menos estire. |
| **Respaldo** | lo demás (no llega, salta o estira más de 0,1) | La interpolación de hoy, sin cambios. |

Lo que no se certifica sigue marcado como aproximado (`ApproxSegment`), con la causa del fallo físico ORIGINAL: tope, bloqueo o salto de la marcha, no la del rescate. `by_face` es `false` en un tramo que sale por el rescate. El protocolo y el formato de la pista no cambian.

La comparación con la interpolación se hace en `approximate()`, en el **único** sitio que llama a `approx::generate`. Si el rescate no estira menos que la interpolación (`strain_rescate > strain_interpolación`), se queda la interpolación. Así Mf no deja una etapa peor de lo que estaba en estirado.

**La barra llega siempre al 100 %.** Todo camino termina en una etapa certificada o en un tramo aproximado entre dos hitos certificados, igual que hoy.

## Presupuesto

Medido con Mf (H4, I5), unidades de toda la pista frente a la base:

- Bookman: de 170 000 a 574 000;
- 5x5: de 274 000 a 428 000;
- 6x6: de 114 000 a 404 000;
- dragón: de 81 600 a 860 000.

Un rescate cuesta entre 2 000 (3x3_FC) y 158 000 unidades (6x6, etapa 1), y hasta 303 000 en el dragón.

- **El tope de toda la pista se respeta** (`DEFAULT_STAGED_CAP`, 1,5 M). El rescate gasta de ese mismo presupuesto. El de la prueba corta (`SPIKE_TOTAL_X=3`) NO se porta: era para M sin cotas en el dragón (2,35 M); Mf con `d6s2` cabe (860 000).
- **Tope por etapa** (`stage_units_cap`): sigue siendo el de la marcha normal. Es el que dispara el rescate y no lo limita a él.
- **Tope propio del rescate, nuevo**: `RESCUE_UNITS_CAP` = 400 000 unidades por rescate, contadas desde que empieza. Es un 30 % sobre el rescate más caro medido (303 000, dragón). Agotado, la etapa vuelve a la interpolación (`abandon` con la causa original). Sin él, un rescate patológico podría comerse todo el tope de la pista y dejar sin presupuesto a las demás etapas.
- **Reloj**: los rescates corren en paralelo, uno por etapa, como las etapas. Medido con la máquina libre (`verify-report.md`): Bookman 44 s y dragón 88 s de pista, frente a 20 s y 21 s de la base; todos los patrones quedan bajo 120 s. Es el coste aceptado del cambio; se informa, no se esconde.

## Cancelación

El rescate avanza en los mismos pasos atómicos que el afinado: un paso de Gauss-Newton por `step`, dentro de las rondas de `ROUND_UNITS`. Cancelar entre rondas funciona igual que hoy, y no añade ningún paso largo nuevo.

El único paso largo que toca es la interpolación (`approx::generate`), y se llama desde el mismo sitio de siempre (`approximate()`). Cuando el trabajo de cancelación dentro de pasos largos le pase `keep_going`, el rescate lo hereda sin cambios.

Un rescate cancelado a medias no deja estado: el job entero se descarta, como hoy.

## Aviso de traspaso

El aviso de los tramos aproximados («el papel puede atravesarse») no cambia: sigue en todo tramo aproximado, también si salió por el rescate.

Las etapas que el rescate CERTIFICA salen sin marca de aproximado, y su traspaso se mide y se marca como el de cualquier etapa física (`Marks`). Con los datos de H4 e I5, el traspaso por barra del método sube respecto a la base en 5 de 7 patrones: 4x4 +0,3, dragón +1,1, 6x6 +9,7, Bookman +15,1 y 5x5 +16,9. Baja en GM16 (−16,9) y en 3x3_FC (−3,5). Va en el informe de verificación con las dos columnas: la del criterio (barra del método) y la de la barra de la base (informativa).

## Pruebas (TDD)

- **Veredicto** (`rescue_verdict`, función pura): certificada / candidata / respaldo según estirado, distancia y salto, en sus bordes.
- **Caras rígidas solo en el rescate** (`rescue_params`): multiplica `kf` y deja `kc` y lo demás; `Params::staged()` no cambia.
- **Determinismo**: con el interruptor `with_test_rescue_stage`, el mismo patrón con 1 y con 4 hilos da la misma pista bit a bit y las mismas unidades.
- **Respaldo**: con `with_test_rescue_compete` el rescate no certifica nunca y compite con la interpolación. Si gana la interpolación, el tramo es EXACTAMENTE el de `with_test_fail_stage`; si gana el rescate, estira menos y sigue marcado. En los patrones pequeños el rescate certifica siempre (Miura, waterbomb 3), por eso hace falta el interruptor para ver las dos ramas.
- **La marcha normal no cambia**: Miura de 3 etapas y waterbomb 3 (con fusión) con y sin rescate (`with_test_without_rescue`) dan la misma pista y las mismas unidades. La grulla, en los controles del banco (tarda minutos).
- **Banco**: los 7 patrones con colapso aproximado más los controles (grulla, 3x3_SC), base frente a Mf.

## Riesgos

- El umbral de malla grande (2 000 nodos) sale de un solo patrón por encima.
- El traspaso no tiene solución medida: Mf lo sube respecto a la base en algunos patrones. El aviso se queda.
- La física no es portable entre plataformas: las cifras del banco son de una máquina Windows.
- Más reloj en los patrones grandes (ver Presupuesto). La barra de cálculo avanza por escalones del muelle durante el rescate.

## Reversión

El cambio es aditivo: quitar las dos llamadas a `start_rescue` devuelve el comportamiento de la v0.2.0.

`GENERATOR_VERSION` del caché de pistas en disco sube a 14, porque las pistas con tramos aproximados cambian. Las pistas ya guardadas con la versión 13 se recalculan.
