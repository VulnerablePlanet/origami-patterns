# fold-layer-shading Specification

## Purpose

Cómo se pinta el número de capas del papel mientras la barra de plegado 3D recorre la pista: los modos «Densidad de capas» («Sombrear por capas») y «Número de capas por color». El color de cada región dice cuántas capas tiene el papel en el último estado plano que ya se completó, y cambia pliegue a pliegue, no antes.

Capacidad NUEVA (no existe en `openspec/specs/`). Etiquetas de verificación: [P] prueba pura (sin ECS), [S] prueba de sistema (mundo Bevy sin ventana), [I] integración con un patrón real y el motor, [M] revisión manual en la app (escritorio y web).

Vocabulario:

- **Hito**: estado plano certificado por el que pasa la pista (`track.metrics.milestones`); su posición en la barra es `u = track.arc[frame]`.
- **Escalón**: la cuenta de capas de cada triángulo de la pista en un hito.
- **Tramo**: el recorrido de la barra entre dos hitos consecutivos.
- **Ventana de transición**: la parte final de cada tramo, de ancho `STEP_FADE` (una fracción del tramo), donde se pasa del escalón del hito anterior al del siguiente.

## ADDED Requirements

### Requirement: el color avanza por escalones, un pliegue cada vez

Con la barra dentro de un tramo y fuera de su ventana de transición, cada triángulo MUST pintarse con la cuenta de capas del hito ANTERIOR del tramo (el menos plegado). Con la barra exactamente en un hito, cada triángulo MUST pintarse con la cuenta de ese hito. Ninguna región MUST NOT enseñar capas que todavía no tiene: la cuenta de un hito MUST NOT verse antes de que empiece la ventana de transición del tramo que acaba en él. [P]

#### Scenario: a mitad de un tramo se ve el hito anterior
- GIVEN una pista con hitos en `u = 0`, `0,4` y `1` y una región con 1, 2 y 4 capas en ellos
- WHEN la barra está en `0,6` (dentro del segundo tramo, antes de su ventana)
- THEN la región se pinta con 2 capas, no con 4 ni con un valor intermedio

#### Scenario: en el hito se ve su cuenta exacta
- GIVEN la misma pista
- WHEN la barra está exactamente en `0,4`
- THEN la región se pinta con 2 capas

#### Scenario: la cuenta final no se adelanta
- GIVEN una región que solo tiene 4 capas en el último hito
- WHEN la barra recorre cualquier punto anterior a la ventana del último tramo
- THEN la región nunca se pinta con más de 2 capas

### Requirement: transición corta al completarse el pliegue

Dentro de la ventana de transición, el valor mostrado MUST pasar de la cuenta del hito anterior a la del siguiente de forma continua y monótona con la barra, y MUST llegar a la del siguiente exactamente en su hito. La ventana MUST estar al FINAL del tramo (el pliegue se está completando), nunca al principio del siguiente. Un tramo de longitud cero MUST NOT dividir por cero: se ve directamente la cuenta del hito al que llega. [P]

#### Scenario: la transición no salta
- GIVEN un tramo de `0,4` a `1` con una región que pasa de 2 a 4 capas y `STEP_FADE = 0,15`
- WHEN la barra recorre de `0,91` a `1` en pasos de `0,001`
- THEN el valor mostrado sube de 2 a 4 sin bajar nunca y sin un salto mayor que el de la propia pendiente de la ventana

#### Scenario: tramo degenerado
- GIVEN dos hitos con la misma `u`
- WHEN la barra está en esa `u`
- THEN se pinta la cuenta del hito más plegado y no aparece un NaN

### Requirement: los extremos son exactos

En una pista completa, con la barra en 0 (papel plano) todas las regiones MUST pintarse con 1 capa. Con la barra en 1, cada triángulo MUST pintarse con la MISMA cuenta que hoy (`track_layers::track_layers`, del overlay de la figura certificada). [P] [I]

#### Scenario: papel plano
- GIVEN cualquier pista completa con los escalones calculados
- WHEN la barra está en 0
- THEN todos los triángulos se pintan con 1 capa

#### Scenario: figura final igual que hoy
- GIVEN la pista de un patrón real (Miura 4x4, waterbomb 3)
- WHEN la barra está en 1
- THEN la cuenta de cada triángulo es la de `TrackLayers::counts` de hoy

### Requirement: la cuenta de cada hito es exacta

La cuenta de capas de un triángulo en un hito MUST ser el número de caras distintas del papel que cubren su centroide en el estado plano del hito. MUST calcularse en el cliente desde las posiciones del fotograma del hito, sin cambiar el protocolo del worker ni la caché de pistas. MUST coincidir con la que da el estado plano certificado del motor (`flat_milestones::FlatState::maps`) en todos los hitos, incluidos los extremos de los tramos aproximados, los de las etapas fusionadas y los rescatados con caras rígidas. [I]

#### Scenario: oráculo del estado plano
- GIVEN la waterbomb 4 forzada a etapas (19 hitos, con un tramo aproximado)
- WHEN se cuenta cada hito desde su fotograma
- THEN cada triángulo coincide con el oráculo de `FlatState::maps` (MEDIDO al planificar: 0 distintos)

#### Scenario: la cuenta del último hito es la de la figura
- GIVEN una pista completa por etapas
- WHEN se cuenta su último fotograma
- THEN coincide triángulo a triángulo con `TrackLayers::counts`

### Requirement: un fotograma que no es plano no se usa como escalón

Si el fotograma de un hito no es plano (la dispersión de alturas sobre su plano medio supera la altura que explica la pila, `(capas máximas + 1)·grosor`, más `MILESTONE_FLAT_MAX`·D), ese hito MUST NOT aportar escalón: su tramo se une al siguiente y la región conserva el color del hito anterior hasta la ventana del siguiente hito válido. Así un dato dudoso retrasa el color, nunca lo adelanta. [P]

#### Scenario: un hito torcido se salta
- GIVEN una pista con tres hitos cuyo hito del medio apunta a un fotograma a mitad de pliegue
- WHEN se construyen los escalones
- THEN hay dos escalones (el primero y el último) y el del medio no se pinta

### Requirement: función pura de la barra

El color de cada triángulo MUST depender solo de los escalones y de la posición de la barra, no del camino por el que se llegó: mover la barra hacia atrás MUST dar los mismos colores que llegar a esa posición hacia delante. Una barra no finita MUST tratarse como 0 y una fuera de `[0, 1]` MUST acotarse. [P]

#### Scenario: barra hacia atrás
- GIVEN unos escalones cualesquiera
- WHEN la barra va de 1 a 0,3 y, por otro lado, de 0 a 0,3
- THEN los colores en 0,3 son idénticos bit a bit

### Requirement: pista de una sola etapa

Una pista completa sin hitos (`metrics.milestones` vacío) MUST tratarse como un único tramo del papel plano (1 capa) a la figura (cuenta final): el papel MUST NOT teñirse hasta la ventana de transición del final de la barra. [P]

#### Scenario: Miura de una etapa
- GIVEN la Miura 4x4 por la política por defecto (una sola etapa)
- WHEN la barra está en 0,8
- THEN todo el papel se pinta con 1 capa

### Requirement: los dos modos de capas siguen la política

«Densidad de capas» MUST pintar el valor mostrado (fraccionario dentro de la ventana) con su tabla de color. «Número de capas por color» MUST pintar el color de la cuenta del escalón vigente y, dentro de la ventana, la mezcla lineal (sRGB lineal) de los colores de las dos cuentas; MUST NOT volver a pintar la cuenta final con la barra lejos del final. El máximo que publica la leyenda MUST ser el mayor de todos los escalones. Mover la barra MUST repintar el papel en los dos modos. [P] [S]

#### Scenario: capas por color con el papel plano
- GIVEN «Número de capas por color» con los escalones listos y la barra en 0
- WHEN se pinta el papel
- THEN todo el papel tiene el color de 1 capa (hoy enseña los colores de la figura terminada)

#### Scenario: el papel se recolorea al cruzar un hito
- GIVEN «Densidad de capas» con la barra antes de la ventana de un hito
- WHEN la barra pasa al hito
- THEN el sistema de pintado recolorea el papel con la cuenta del hito

### Requirement: el cálculo no frena la barra

Los escalones MUST calcularse bajo demanda en segundo plano, en el mismo trabajo que hoy calcula las capas (`layers_job`), y MUST calcularse UN hito por tarea, para que en la web (donde la piscina corre en el hilo principal) ningún fotograma cargue con más de un hito. La barra MUST NOT esperar por ellos: mientras falten, el soporte de capas MUST ser «Calculando capas…» y el papel se ve en modo básico, como hoy. Los escalones de otra pista (otra huella) MUST descartarse. [S]

#### Scenario: listos solo con todos los hitos
- GIVEN una pista de 3 hitos y un modo de capas activo
- WHEN han terminado las tareas de 2 hitos
- THEN el soporte sigue en «Calculando capas…» y el papel no se tiñe

#### Scenario: otra pista
- GIVEN tareas en vuelo para la huella 7
- WHEN el patrón cambia a la huella 8
- THEN las tareas de la 7 se sueltan y sus escalones no se guardan

### Requirement: pistas parciales por etapas

Una pista PARCIAL cuyo primer fotograma es un hito (`metrics.milestones[0].frame == 0`) MUST admitir los dos modos de capas con la misma política, empezando por la cuenta geométrica de ese primer hito (no por 1 capa). Una parcial sin hitos (el resultado parcial de una sola etapa, cuyo primer fotograma no es plano) MUST seguir sin modos de capas, como hoy. [S]

#### Scenario: parcial por etapas
- GIVEN una pista parcial que empieza en el hito 3 de 6
- WHEN se elige «Densidad de capas» y la barra está en 0
- THEN el papel se pinta con la cuenta del hito 3, no con 1 capa ni con la final

#### Scenario: parcial de una sola etapa
- GIVEN una pista parcial sin hitos
- WHEN se elige un modo de capas
- THEN el soporte dice que hace falta el plegado completo y el papel se ve natural

### Requirement: la explicación del modo dice lo que se ve

La explicación de «Densidad de capas» MUST decir que el tono es exacto en cada estado plano de la secuencia y que cada zona cambia al completarse el pliegue que le añade capas. MUST NOT seguir diciendo que mientras se pliega es una aproximación. [P]

#### Scenario: texto del selector
- GIVEN el selector de modos
- WHEN se lee la explicación de «Densidad de capas»
- THEN no contiene «aproximación» y menciona el pliegue que se completa

### Requirement: revisión visual en escritorio y web

El resultado MUST revisarse a mano en escritorio y en la web con un patrón de una etapa (Miura), uno por etapas (waterbomb forzada o grulla) y uno con tramos aproximados, moviendo la barra hacia delante y hacia atrás. [M]

#### Scenario: grulla en la web
- GIVEN la grulla en el cliente web con «Sombrear por capas»
- WHEN se arrastra la barra de 0 a 1 y de vuelta
- THEN cada zona se oscurece al cerrarse su pliegue, los colores vuelven atrás igual, y los dientes de sierra de los triángulos partidos (riesgo conocido) no tapan la lectura
