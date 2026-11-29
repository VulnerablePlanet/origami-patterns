# ADR-0012: Figura final calculada, no simulada

## Estado
ACEPTADO (2026-10-05), cerrado al terminar F2 (z por punto y figura). Cambio
SDD `estado-plano-con-capas`. Relacionado con el [ADR-0001](0001-maekawa-scope.md)
y el [ADR-0009](0009-kawasaki-avisa-no-veta.md), que NO se modifican.

## Contexto
Hoy la «figura final» de un patrón sale de la simulación física (XPBD, fases 8.x):
se pliega el papel con restricciones y se mira dónde queda. Eso sirve para ver
cómo se mueve, pero no para afirmar nada de la figura plegada:

- el resultado depende del camino de la simulación (caos: un 5 % de plegado pasa a
  95 % y a 6 % al refinar el paso, medido en la fase 8.19);
- no hay garantía de que dos capas no se atraviesen ni de que exista una figura;
- para un patrón que SÍ se pliega plano, el orden de capas es un problema
  combinatorio con respuesta exacta, y la simulación lo trata como un fenómeno
  dinámico.

El usuario quiere, para los patrones que se pliegan planos, una figura que se
pueda calcular, comprobar y reproducir, y un diagnóstico localizado cuando no la
hay.

## Decisión
La figura final de un patrón plano-plegable se CALCULA en tres etapas, todas en el
motor (Rust puro, sin Bevy), y la simulación física queda como otra vía distinta:

1. **F0 — diagnóstico plano** (`engine::flat_diagnosis`). Desarrolla el papel con
   un árbol de expansión y mide la holonomía de cada vértice interior (¿cierran
   las reflexiones de sus pliegues?). Informe COMPLETO y localizado: nunca corta
   en el primer fallo. Una holonomía no trivial, un pliegue degenerado o un
   papel no conexo es un resultado, no un pánico.
2. **F1 — orden de capas** (`engine::flat_layers`). Port a Rust del solver de
   Flat-Folder (Jason S. Ku, MIT): grafo de solapamiento, variables por par de
   caras, restricciones taco-taco/taco-tortilla/tortilla-tortilla/transitividad,
   propagación y búsqueda. El resultado es tipado:
   `Solved | Unsatisfiable | TooHard`, y nunca un orden inventado o parcial.
3. **F2 — z por punto del overlay** (`engine::flat_figure`). Con el orden de capas por celda se
   asigna una z entera por punto (k·grosor) mediante un camino más largo sobre el
   grafo abajo-arriba (Tarjan iterativo para los pellizcos); (x, y) quedan EXACTOS.
   Cada celda se triangula una vez (conforme) y donde dos capas consecutivas quedarían
   coplanares se añade un punto de Steiner. Una verificación INDEPENDIENTE
   (`certify_figure`: orden estricto de capas por triángulo y `self_intersects` del
   contacto de la física) decide si hay figura; `FinalFigureJob` (reanudable, con
   presupuesto por unidades) solo entrega `Figure` tras certificarla, y si no hay,
   devuelve `NotFlat | Unsatisfiable | TooHard | Pinch | Failed`. Sin programación lineal (la
   alternativa de z por vértice con LP puede ser inviable con estados válidos y
   añade una dependencia), y sin z por cara (rompe el papel en los pliegues y es
   imposible con órdenes cíclicos).

Reglas que rigen las tres:

- **Portabilidad.** Los módulos nuevos no usan `sin cos tan atan atan2 acos asin
  exp ln powf powi hypot mul_add` ni iteran `HashMap`; un test-guardia escanea las
  fuentes (con rojo por mutación del propio escáner). La única trascendente de
  Flat-Folder, `atan2` en el ángulo, se sustituye por un pseudo-ángulo monótono
  que solo sirve para ORDENAR. La física, en cambio, NO es portable entre
  plataformas (libm + caos); esta vía sí lo es y lo debe seguir siendo.
- **Determinismo y presupuesto.** El tope de la búsqueda cuenta UNIDADES de trabajo
  (propagaciones), nunca tiempo, y el trabajo es una máquina de estados
  reanudable (`FlatLayerJob::step`): el resultado no depende del troceo. Así la
  web no se congela y la cancelación es soltar el job.
- **Origen y licencia.** Cada archivo portado lleva la nota MIT completa y el
  commit de origen (`d500048`); `THIRD_PARTY_NOTICES.md` en la raíz. Los ejemplos
  de Flat-Folder y los patrones de terceros NUNCA entran en el repositorio: los
  tests de corpus son `#[ignore]` con variable de entorno.
- **Aditivo.** `layer_order`, `LayerCertificate`, `box_pleating`, `design` y la
  física no se tocan; `exact_layer_order` es ciego a M/V y solo se usa en tests
  como puente (≤ 10 caras).

### Relación con el ADR-0009 y el ADR-0001
El ADR-0009 dice que Kawasaki AVISA y no veta, porque no decide si el papel se
dobla (sirve para APLANAR, no para plegar). Eso sigue exactamente igual para la
simulación y para el editor. La figura calculada es otra pregunta: «¿existe un
estado plano y qué orden de capas tiene?». Ahí las condiciones planas SÍ son
exigibles, pero como VEREDICTO TIPADO de esta acción (`NotFlat` con sus
culpables), no como veto del dibujo: el patrón se sigue pudiendo dibujar, abrir y
simular. El ADR-0001 sigue valiendo (Maekawa es condición de plegado plano, no
de plegado rígido).

### Sin ajuste automático de la entrada
Se descartó un «snap» genérico a rejilla antes del diagnóstico. El ruido de los
patrones importados venía del PASO DE IMPORT (coordenadas de píxel), y se arregló
en el ORIGEN (el import PNG emite las coordenadas exactas de la rejilla detectada,
con celdas cuadradas; commit `e608205`). Los errores que quedan en los patrones
medidos son del dibujo, no del import, y se REPORTAN, no se «ajustan»: ajustar
los taparía y movería el patrón sin que el usuario lo supiera.

## Evidencia (F0 y F1, medida)
- Corpus de Flat-Folder (741 ejemplos locales): overlay idéntico al JS en 741/741;
  variables y restricciones en 612/612; preparación y estados por componente en
  612/612 (con la huella del primer estado); 12/12 instancias insatisfacibles con
  el mismo tipo y las mismas caras en conflicto; 6/6 casos cíclicos resueltos.
- El CSV publicado: en 521 filas del mismo archivo el port da las cifras de
  `states`, `component_assignments` y las cinco columnas del solver, sin
  discrepancias.
- Corpus del usuario: Bookman y GenericMan16 `Solved` (126 caras / 6019 variables
  / 66 ms; 100 caras / 1890 variables / 14 ms), hutao `Unsatisfiable` y dragon
  `NotFlat`, que son errores reales de su dibujo.

## Evidencia (F2, medida)
Perfil `ci` nativo; detalle y procedencia en engram (`sdd/estado-plano-con-capas/figura-afilado`,
`.../thresholds` §9–12).

- **Grosor.** `l` = barra media del modelo de la física (`paper_thickness`), de modo que
  figura y contacto coinciden EXACTAMENTE (grosor = `contact_thickness_for(l)` = 1e-3·l). La
  `l` inicial (lado mayor del papel) era una escala equivocada en patrones subdivididos:
  con la barra media la figura de Bookman es ~9 veces menos afilada con la misma combinatoria.
- **Corrección.** Barrido de Flat-Folder (213 figuras de ≤ 350 caras: 171 acíclicas + 42
  cíclicas; 24 son `NotFlat`): 0 autointersecciones, 0 estratos violados, 0 contactos
  interiores. Bookman y GenericMan16 certificados; hutao `Unsatisfiable`, dragon `NotFlat`.
  Escenarios de box pleating (acordeón, crossover, split, clause) y los seis casos cíclicos de
  F1 dan figura certificada. Error de vértice ≤ ply·grosor.
- **Afilado** (pendiente máxima de las aristas de la malla): Bookman 0.34, GenericMan16 0.19,
  waterbomb 5 0.24; barrido: mediana 0.30, p90 2.15, máx 24.98.
- **Estirado** (`figure_bar_strain`: deformación máxima de barra frente al reposo de la
  física): generados ≤ 0.0016 %, Bookman 0.110 %, GenericMan16 0.184 %; barrido: mediana
  0.05 %, p90 1.3 %, máx 43.6 % (un diseño de 288 caras); 13 de 213 figuras (6 %) superan el 2 %
  de aviso de la física. Se REPORTA, no se exige y no se baja `eps`: es el precio de separar
  k capas en barras cortas.
- **Rendimiento.** F0 + F1 + F2 + verificación con `FinalFigureJob`: waterbomb 5 0.083 s,
  Bookman 0.11 s, GenericMan16 0.04 s (objetivo < 1 s; margen > 8x). F2 sola: ≤ 14 ms en
  cualquier diseño de ≤ 350 caras. El resto del coste es F1.
- **Portabilidad.** El informe de F0–F2 (5 991 líneas, f64 como bits) es IDÉNTICO bit a bit
  entre Windows y Linux (Docker `rust:1.97.1`, `cmp`). Por eso las huellas de la figura son
  EXACTAS, sin tolerancia (`formats/tests/flat_figure_golden_test.rs`: generados en CI, Bookman
  y GenericMan16 en un test local).

## Consecuencias
- Para un patrón plano-plegable hay una figura calculada, comprobable y
  reproducible; para el resto hay un diagnóstico que nombra el vértice, la
  restricción o el tope que lo impide. Nunca una figura que «casi» cierra.
- `TooHard` es un resultado honrado y esperable (el problema es NP-duro): la
  búsqueda se corta por unidades y se dice con cuántas.
- La simulación física no cambia y deja de ser la única respuesta a «¿cómo queda?»;
  no se le pide ser el árbitro de la figura.
- Coste: ~5 000 líneas de motor portado y mantenido por nosotros, con dependencia
  de una especificación (Flat-Folder) que ya no se actualiza; mitigada por los
  oráculos contra su JS, que fijan el comportamiento.

## Alternativas descartadas
- **Seguir con la figura simulada.** No da garantías ni reproducibilidad.
- **z por vértice con LP.** 10^5–10^6 restricciones, puede ser inviable con estados
  válidos, pivotes en flotante sin certificado y una dependencia nueva.
- **z por cara.** Rompe el papel en las creases e imposible con órdenes cíclicos.
- **Snap genérico a rejilla.** Sin umbral defendible (no había un hueco de una
  década entre ruido y defectos) y enmascara errores reales.
- **Un solver propio en lugar del port.** Reproduce el problema NP-duro sin el
  oráculo; el port permite contrastar bit a bit.

## Lo que NO resuelve este ADR
- **F3 (cliente).** Mostrar la figura en el editor: F1 sigue teniendo fases atómicas que en
  patrones grandes superan un frame (`problem` 240–390 ms, `components` 1.4–2.2 s, una
  propagación hasta 630 ms en un patrón de 1428 caras); el presupuesto por frame (inicial
  12 ms) y si hace falta trocear más o usar un worker se decide en F3.1.
- **F4 (recorrido animado).** Llevar el papel del plano a la figura sin atravesarse (ancla en
  `vertex_z`, contacto con toi local) son spikes con parada y revisión del usuario; esta
  figura es su ancla pero NO lo promete.
- **La cola del estirado.** Los diseños con estirado > 2 % (6 % del barrido) se dibujarían
  con barras visiblemente estiradas respecto al papel; se informa al usuario, no se corrige
  aquí.
- **WebAssembly.** `cargo check` en wasm32 pasa y la proporción wasm/nativo de F1 se midió
  (1.0–1.41), pero las huellas de la figura no se han contrastado ejecutando wasm.
