# Estudio: importar patrones desde una imagen o un PDF con imagen

Fecha: 2026-12-30. Rama revisada: `feat/plegado-3d-rapido` (`67bf246`). **Nada de esto está
implementado ni decidido.** El plan de integración está en
[`plan-importar-imagen.md`](plan-importar-imagen.md) y sustituye el orden de fases del §12.

## 1. Resumen y recomendación

1. **«Leer la mayoría» es realista si significa abrir un borrador con las dudas marcadas.** Que la
   mayoría salga perfecta sin tocar nada solo es realista en patrones en rejilla, a color y con
   resolución suficiente.
2. **No hace falta un resolutor nuevo para empezar.** `engine::assignment` ya enumera, por vértice,
   las combinaciones «sin plegar / monte / valle» que pliegan plano, y las resuelve con un SAT en
   Rust puro que compila a WASM. La prueba manual montó algo equivalente, y aproximado, en SciPy.
3. **Orden propuesto:** banco de pruebas, entradas y calco sobre la imagen, resolutor en rejilla,
   revisión en el editor, herramientas para la IA y, al final, líneas generales.
4. **La IA orquesta y revisa; no lee la geometría.**
5. **No usar de momento un modelo entrenado**: no hay pesos con licencia utilizable ni datos
   propios.

## 2. Qué hay hoy

| Pieza | Qué hace | Límite comprobado en el código |
|---|---|---|
| `formats/src/raster_import.rs` | PNG en rejilla: rectas, diagonales de celda y pendientes de hasta 3 celdas | Cada tramo se decide **por separado** (60 % de 20 muestras; 90 % en oblicuas), sin usar ningún teorema para decidir |
| ídem | La rejilla se deduce de la tinta roja y azul | Un patrón en blanco y negro acaba en `NoLattice` |
| ídem | Rechaza si explica menos del 90 % de la tinta o menos del 98 % de lo leído cae sobre ella | No queda borrador que corregir: el archivo no abre |
| `formats/src/pdf_import.rs` (`embedded_image`) | Si el PDF no trae líneas, lee su imagen mayor | Solo `FlateDecode`, 8 bits, gris o RGB, sin predictor. Sin JPEG (`DCTDecode`), paleta, CMYK ni 1 bit |
| `formats/src/importers.rs` (`PdfImporter`) | Respaldo a la ruta de imagen | Solo se intenta si no hay **ninguna** línea vectorial. Si la imagen falla, se muestra el error del PDF y se pierde el motivo real |
| `engine/src/assignment/` | Tablas locales ternarias (grado ≤ 10, interior y borde, *crimp* exacto), SAT con BatSat, núcleo insatisfacible, trabajos por pasos sin hilos y minimización de un **número** de literales (`CountDescent`) | No pondera costes |
| `engine/src/mv_assign.rs` | Monte/valle con orden de capas válido | Exige Kawasaki y grado par; puede terminar en `TooExpensive` |
| `client/src/tree_picture.rs` | Imagen de referencia (PNG, JPEG, WebP) | Solo en la pestaña **Árbol** y solo en escritorio |
| `client/src/editor_validation.rs`, `RejectionInfo` | Marcadores por vértice y lista de problemas que enfoca el lienzo | No hay noción de «duda» ni de confianza |
| `agent-tools` / `mcp-server` | Herramientas de edición, árbol, 3D, validar y arreglar | **Ninguna importa imágenes** |

## 3. Qué enseñó la prueba manual

Imagen de 834 × 833 px dentro de un PDF (`FlateDecode`, así que la app sí la extrae), rejilla de 96
(unos 8,6 px por unidad; candidatas cada media unidad, unos 4,3 px) y unos 14.000 nudos.

- **Funciona:** líneas candidatas con coste por píxel y un programa entero por ventanas
  (`scipy.optimize.milp`, 14 procesos) que decide presencia y color exigiendo grado par, Kawasaki,
  Maekawa y un apilado **local**. Según sus notas, a 2026-12-30 quedaban unos 122 nudos sin cuadrar.
- **No demostrado:** la detección automática de oblicuas. Buena parte se tomó de un `.cp`
  relacionado (desplazado y recortado) y otra se trazó a mano. Un usuario normal no tendrá eso.
- **Resolución:** 4,3 px entre candidatas está por debajo de los 8 px que el importador actual
  declara fiables. Con restricciones se llega más lejos que mirando cada tramo aislado.
- **Coste:** cada ronda tardaba varios minutos. No sirve como experiencia interactiva tal cual.
- **Apilado local ≠ plegable.** El orden de capas global no se comprobó en el resolutor.

### Cuánto aportan las restricciones

Un nudo con candidatas en las 8 direcciones de 45° admite 3⁸ = 6.561 estados. Solo **449** pliegan
plano; de los 256 conjuntos de líneas presentes, solo **36**. Medido el 2026-12-30 con un guion
suelto (enumeración con Kawasaki, Maekawa y *crimp*), contrastado con los casos conocidos: 112
asignaciones para 8 pliegues iguales y 8 para la cruz de grado 4.

## 4. Referencias externas

- [Ori Studio](https://github.com/zacharyfmarion/ori-studio) (Rust + web) tiene «Detect CP from
  Image» en beta: detector neuronal (descarga de 45 MB) y resolución exacta posterior. Su
  [nota del 2026-09-07](https://github.com/zacharyfmarion/ori-studio/blob/main/research/2026-09-07-cp-detect-curated-funnel-bottleneck.md),
  con las mejoras anotadas después, da **322 de 482** convergencias estrictas en renders limpios y
  **18 de 40** en imágenes reales (sus medidas, su corpus). Concluye que el cuello de botella son
  los defectos de topología del detector, no el resolutor. Publicaron otro reconocedor el
  2026-09-16 sin cifras comparables con estas.
- Su licencia general es GPL-2.0-or-later; su
  [`LICENSING.md`](https://github.com/zacharyfmarion/ori-studio/blob/main/LICENSING.md) declara los
  *crates* de detección MIT/Apache y dice que **los pesos no tienen licencia**. No se pueden usar.
  Antes de reutilizar cualquier *crate* habría que revisar sus dependencias.
- [OrigamiCP](https://zenodo.org/records/21848889) (investigación, MIT): U-Net entrenada solo con
  datos sintéticos. Declara F1 de pliegues 0,653 y 0,314 de validez geométrica. Trata otro
  problema (fotos sombreadas del papel desplegado) y no está probada con papel real.

**Lectura:** con bastante más inversión que la propuesta aquí, alguien sigue necesitando corrección
humana en cerca de un tercio de los renders limpios. La revisión en el editor no es un extra: es
parte del producto.

## 5. Alcance realista por tipo de patrón

«Automático» = el borrador sale fiel y solo se revisan las dudas. «Asistido» = sale un borrador y
hay que completarlo. Salvo la primera fila, son **expectativas sin medir**; la fase 0 las mide.

| Tipo | Hoy | Objetivo | Qué lo limita |
|---|---|---|---|
| Rejilla (*box pleating*), digital, a color, ≥ 8 px por celda | Importa | Automático | Fallos sueltos que las restricciones pueden corregir |
| Ídem, denso (4–8 px) | Falla o sale incompleto | Asistido, cercano a automático | Trazos que se funden |
| Rejilla en blanco y negro (continua / discontinua) | No | Geometría automática; M/V asistido | El guion no se distingue a baja resolución. Un M/V calculado puede no ser el del autor |
| Rejilla con detalles inclinados | Parcial | Asistido | A baja resolución los detalles no se leen |
| 22,5°, digital y limpio | No | Automático en pequeños; asistido en grandes | Detección general y coordenadas exactas |
| Método del árbol, ángulos libres | No | Asistido | Hay que reajustar la geometría |
| Colores por **tipo** de línea (no M/V) | Avisa | Geometría sí; M/V calculado | La imagen no contiene el dato |
| Escaneo de un libro | No | Asistido | Inclinación, grano, leyendas y flechas |
| Foto de una página o pantalla | No | Asistido, más adelante | Perspectiva y sombras |
| Foto del papel plegado y desplegado | No | **Fuera de alcance** | Sin trazos; monte/valle ambiguo |
| Pliegues curvos | No | **Fuera de alcance** | El motor solo pliega rectas |

## 6. Diseño propuesto

```text
archivo ─► 1 leer ─► 2 encuadrar ─► 3 tinta ─► 4 candidatas ─► 5 resolver ─► 6 comprobar ─► borrador + dudas
           PNG/JPEG   recorte y       color o     con coste       presencia      planarizar,
           PDF        4 esquinas      guion       por píxel       y M/V          capas
```

- Las etapas 1 a 4 van en `formats` (procesado de imagen, puro); la 5 y la 6 en `engine`, junto a
  las tablas y el SAT. Todo compila a `wasm32` y avanza por pasos, como los trabajos actuales.
- `client` y `agent-tools` son adaptadores sobre la misma salida: un **borrador** con sus
  candidatas, la evidencia de cada una y la lista de dudas.
- **El camino rápido actual no se toca.** Si la lectura de hoy explica ≥ 99 % de la tinta y no hay
  vértices que incumplan, se acepta sin resolver nada. Así no hay regresiones.
- `raster_import.rs` ya tiene unas 1.900 líneas. Lo nuevo va en un módulo propio con una etapa por
  archivo, no dentro de ese.

## 7. Qué ampliar del importador

Por relación entre valor y esfuerzo:

1. **JPEG** (`zune-jpeg` ya está en el árbol) y, en PDF, `DCTDecode` y predictores. Conservar el
   motivo de la imagen cuando falle. JPEG exige umbrales por cercanía de color, no por canal.
2. **Divisiones de rejilla a mano.** Preguntar «¿cuántas celdas?» y ofrecer lo detectado. Es barato
   y elimina el error más dañino: con la rejilla mal, todo sale mal.
3. **Recorte y cuatro esquinas** con homografía (`nalgebra`), para márgenes, leyendas, giro y
   perspectiva. Automático como propuesta, siempre ajustable: Ori Studio identifica su recorte
   automático como causa de fallos en imágenes reales.
4. **Modo de dibujo**: leyenda M/V, guion, o «los colores no significan M/V» (lo elige el usuario y
   se propone solo).
5. **Coste continuo** en lugar del corte del 60 %: un percentil bajo de la tinta a lo largo del
   tramo, como en la prueba manual.
6. **Borrador en vez de rechazo**, con aviso claro y la tinta sin explicar pintada.

## 8. Detección de líneas generales

| Opción | A favor | En contra |
|---|---|---|
| **A. Búsqueda direccional** (acumulador tipo Hough solo en múltiplos de 22,5°) — recomendada | Rust puro, pequeña, usa lo que sabemos del origami | No cubre ángulos libres |
| B. Detector de segmentos LSD | General | El código de referencia es AGPL. [`lsdetect`](https://github.com/p5k369/lsdetect) dice ser una reimplementación MIT/Apache, pero es muy joven (0 estrellas, 18 *commits*) y no declara soporte WASM |
| C. Esqueleto y vectorización propios | Sirve para ángulos libres | Muchos artefactos en los cruces; es lo que hay que depurar más |
| D. Red neuronal | Lo mejor en imágenes sucias | Datos, entrenamiento, pesos de decenas de MB y un motor de inferencia ([tract](https://raw.githubusercontent.com/sonos/tract/main/README.md) o [rten](https://docs.rs/crate/rten) funcionan en WASM) |

**El problema de fondo es la exactitud, no la detección.** Las tablas locales usan una tolerancia de
1e-6 rad; los píxeles dan errores miles de veces mayores. Por eso:

- **Rejilla:** las candidatas son exactas por construcción.
- **22,5°:** ajustar cada nudo a coordenadas de la forma *a + b·√2* (la familia propia de estos
  patrones) y generar las candidatas ya exactas.
- **Ángulos libres:** tablas con una tolerancia como parámetro y, después, ajuste de posiciones por
  mínimos cuadrados hasta cumplir Kawasaki. Es la parte más incierta.

## 9. El resolutor

### Modelo

- Por tramo candidato: «existe» y «es monte».
- Por nudo: la tabla de combinaciones permitidas (ya existe) y un literal de activación (ya existe).
- Coste: el de los píxeles para presencia y color, más una penalización fuerte por **desactivar**
  un nudo. Eso es el «nudo que no cuadra» de la prueba manual y es la primera duda que ver.
- Por ventanas: lo de fuera se fija con asunciones. Lo que el usuario confirme queda fijado igual.
- Las capas se comprueban **al final** y, si salen caras, se informa; no bloquean.

Límite a vigilar: las tablas llegan a grado 10. Con candidatas en 16 direcciones hay que podar
antes, porque 3¹⁶ no se puede enumerar.

### Opciones

| Opción | Escritorio | Web | A favor | En contra |
|---|---|---|---|---|
| **A. Ampliar el SAT propio** (BatSat) — recomendada | Sí | Sí | Cero dependencias nuevas; restricciones exactas; ya va por pasos | Hay que añadir costes ponderados (repetir literales, totalizador ponderado o núcleos); sin medir a esta escala |
| B. [`good_lp`](https://github.com/rust-or/good_lp) + `microlp` | Sí | Sí | Rust puro, costes naturales, con límite de tiempo | *Branch and bound* simple y más lento; una resolución no se trocea, en web pide un *worker* |
| C. `good_lp` + HiGHS | Sí | No sin trabajo aparte | El más cercano a lo probado (SciPy usa HiGHS) | C++ y CMake en el CI; en web habría que compilarlo con Emscripten ([issue](https://github.com/rust-or/highs/issues/7)) |
| D. Búsqueda local propia o paso de mensajes | Sí | Sí | Siempre tiene una solución parcial; paralelizable | Sin garantías; más código propio |
| E. CP ([Pumpkin](https://github.com/ConSol-Lab/Pumpkin)) | Sí | Sin verificar | Rust puro, MIT/Apache | Dependencia joven; no aporta sobre A sin medirlo |

Si se prueba B o C, usar **un selector por combinación permitida** en lugar de las restricciones
con *big-M* de la prueba manual: describe exactamente el conjunto de cada nudo y da una relajación
mucho más ajustada.

**Cómo decidir:** exportar un grafo de candidatas con sus costes y lanzar A y B (y C como
referencia) sobre el mismo. No afirmo cuál es más rápido: no está medido.

En web, el resolutor iría en un *Web Worker*, como ya hace `figure-worker`.

## 10. Mostrar y corregir las zonas dudosas

**Calco.** La imagen ya rectificada debajo del lienzo 2D, con opacidad y botón de ocultar. Se
reutiliza la carga de `tree_picture.rs`. Útil desde la primera fase, incluso sin resolutor.

**Lista de revisión**, ordenada por gravedad, con «siguiente / anterior» que enfoca y amplía:

| Duda | Cómo se ve | Acciones |
|---|---|---|
| Nudo que no cuadra | Círculo en el nudo (ya hay marcadores) | Editar y volver a resolver la zona |
| Línea dudosa (poner o no) | Trazo atenuado y punteado | Aceptar / quitar |
| M/V dudoso | Trazo resaltado | Cambiar / confirmar |
| Tinta sin explicar | Mancha verde sobre la imagen | Dibujar encima / descartar |

- **«Volver a resolver esta zona»** es la pieza clave: lo confirmado queda fijado y el resolutor
  recalcula alrededor. Un arreglo puede resolver varias dudas a la vez.
- Cada acción es **un** Ctrl+Z (ADR-0005).
- **Persistencia:** un campo opcional (`serde(default)`) en el proyecto con las dudas pendientes y
  la referencia a la imagen. Alternativa: solo en memoria, más simple pero se pierde al cerrar; en
  un patrón grande la revisión dura varias sesiones.

### Aviso antes de importar

Pedido por el usuario: cuando un patrón no es de los automáticos, la app lo dice, propone el método
y estima cuánto tardará. `client/src/import_alert.rs` ya muestra una alerta con un botón de acción.

> **Este patrón necesita reconstrucción asistida.** Rejilla, a color, unas 25.000 líneas
> candidatas. Método propuesto: resolver por zonas en el editor. Duración estimada: entre X e Y.
> [Reconstruir] [Pasar al asistente] [Solo usar como calco] [Cancelar]

- Se muestra tras las etapas 1 a 4, que son las baratas y dan familia y número de candidatas.
- **La estimación sale de la tabla de la fase 0** (candidatas → tiempo) y de la velocidad del
  equipo. Sin esa tabla no se muestra ningún número.
- El resolutor resuelve un problema NP-duro: se da un intervalo y, tras las primeras ventanas, se
  recalcula con el avance real (zonas hechas / totales). Cancelar conserva el borrador parcial.
- Para la vía del agente se estiman *tokens* y coste; el tiempo depende del modelo.

## 11. Papel de la IA: dos vías

### Vía A — el agente redibuja el patrón

**Ya existe en el chat:** sus instrucciones dicen «cuando la imagen es un patrón de pliegues,
redibújalo con las herramientas y di lo que no pudiste leer». No está medido lo bien que lo hace.

| Limitación actual | Efecto | Arreglo |
|---|---|---|
| Ninguna herramienta recorta ni amplía la imagen adjunta | Con detalle fino el modelo no puede mirar de cerca, que es lo que recomienda la [guía de coordenadas](https://platform.claude.com/docs/en/build-with-claude/vision-coordinates) | `view_source` con zona. La más urgente |
| `view_picture` dibuja solo el patrón | No puede comparar lo dibujado con el original | La misma herramienta, con el patrón superpuesto |
| Escribe línea a línea (`add_line`; copiar y reflejar ayudan si hay repetición) | El coste crece con el patrón | Formato compacto de muchas líneas en coordenadas de rejilla |
| 40 respuestas por petición; `get_document` pagina de 500 como mucho | Un patrón grande se corta y hay que pedir «sigue» | No subir topes: usar la vía B |
| Las coordenadas las estima el modelo | En 22,5° no cumple Kawasaki | Ajustar a la rejilla o a las candidatas detectadas |
| El chat no admite PDF | Hay que exportar la imagen antes | Extraer la imagen al adjuntar |
| Solo escritorio (ADR-0017 y 0018) | En web no hay esta vía | — |

No son límites de arquitectura: faltan herramientas.

**Tamaño.** A unos 40 *tokens* por línea, 200 líneas son unos 8.000 *tokens*: razonable, y
probablemente la vía más corta. El patrón grande de la prueba manual, con 10.000 a 28.000 líneas,
pide entre 0,4 y 1,1 millones de *tokens* de salida solo para escribirlo, sin leer ni corregir
(estimación, no medida). Además, la reconstrucción en curso de ese patrón la hace un agente con
Python propio y sigue sin terminar. El chat no ejecuta código.

### Prueba del 2026-12-30: un patrón real en la app

Compilación de `feat/plegado-3d-rapido` (67bf246). Página de 768×1024 con título, foto y un patrón
a color sobre rejilla 48×48 (el patrón mide 619×545 px: está estirado a lo ancho).

| Qué | Resultado |
|---|---|
| Importador, página entera | Rechazada: solo el 67 % sigue una rejilla legible |
| Importador, recortado al patrón | Rechazado: 69 % |
| Importador, recortado y estirado a cuadrado (1240 px) | Rechazado: 53 % |
| Chat con DeepSeek-V4.1-Flash, página entera | No lo reconstruyó: bandas y diagonales genéricas, sin el cuerpo central. Paró a los 40 pasos; el contador marcaba 3,9 millones de *tokens* con la segunda petición en marcha. `assign_folds` falló varias veces |

No se puntuó línea a línea: no hay respuesta de referencia.

- La causa del rechazo del importador no está aislada. A la vista hay líneas que no van a 0, 45 ni
  90 grados (los propios esquemas de la página usan bisectrices y un tercio).
- La estimación de «200 líneas, unos 8.000 *tokens*» contaba solo lo escrito. Cada paso reenvía la
  conversación, así que el consumo real es mucho mayor. **La vía A no vale para un patrón así con
  las herramientas de hoy**; falta probarla con uno pequeño y con otro modelo.

### Prototipo de lectura sin IA (2026-12-30)

Script desechable en Python sin librerías, sobre el mismo patrón recortado. Datos dados a mano:
las 48 divisiones y la altura de la página donde empieza el patrón. Candidatas: medias celdas a
0, 45, 90 y 135 grados.

| Medida | Resultado (cobertura mínima 0,85) |
|---|---|
| Tiempo | entre 1 y 9 s |
| Aristas leídas | 6660 (3474 monte, 3186 valle) |
| Tinta interior sin explicar | 4,5 % |
| Nudos que cumplen Kawasaki y Maekawa | 502 de 2158 (23 %) |
| Nudos que fallan solo por ángulo / solo por color / ambos | 244 / 518 / 894 |

- **Detectar por oscuridad y decidir el color por el matiz promediado** fue decisivo: las líneas
  miden menos de 1 px y la compresión les quita el color. Detectando por color salían 929 aristas,
  casi todas «monte».
- Un paso distinto en x e y absorbe la imagen estirada.

#### Segunda pasada: líneas inclinadas y limpieza

Se añadió una transformada de Hough para las líneas inclinadas (8 s en total la detección, 3 % de
tinta sin explicar) y una búsqueda local que quita, pone o recolorea aristas hasta cumplir Kawasaki
y Maekawa.

| Limpieza | Nudos que cumplen | Tinta sin explicar |
|---|---|---|
| Sin limpiar | 34 % | 3,2 % |
| 10 s | 77 % | 6,7 % |
| 60 s | 80 % | 8,5 % |
| 300 s | 81 % | 9,2 % |

- **Zona de rejilla (rectas y 45°): 93 %** (1123 de 1207). **Líneas inclinadas: 49 %** (236 de 480).
- Ningún nudo falla solo por el color: lo que queda es geometría.
- Parte de la mejora se logra **borrando tinta**. Hace falta un tope, como en la reparación de PDF.
- Ajustar la posición de los puntos inclinados por descenso **no sirvió**: apenas subió los nudos y
  dejó un 19 % de tinta sin explicar.
- Sin probar: construir las inclinadas como reflexiones exactas desde sus puntos de abanico,
  aprovechar la simetría y sustituir la búsqueda local por el SAT de `engine::assignment`.
- No se comprobó el orden de capas. **Sigue sin ser un patrón plegable.**

#### Tercera pasada: inclinadas exactas (2026-12-30)

Las inclinadas pasan a ser rectas de pendiente entera pequeña (1/3, 1/2, 3/4...) que pasan por
puntos de media rejilla. Se añadieron, en este orden:

| Cambio | Nudos que cierran | Nudos que fallan (mejor) |
|---|---|---|
| Segunda pasada (punto de partida) | 81 % | ~300 |
| Inclinadas exactas | 85 % | 245 |
| Simetría izquierda-derecha (99,9 % de la tinta) | 84 % | 278 |
| Proponer la línea que falta en cada nudo (Kawasaki) y buscarla en la imagen | 88 % | 236 |
| Tramos inclinados cortos (menos de dos celdas) | 87 % | 208 |

- Las paralelas y los bordes de las esquinas salen ya exactos.
- Las rondas de proponer y limpiar se agotan: después de la primera casi no cambian.
- Tiempo total: unos 4 minutos en Python puro. Tinta sin explicar: ~5 %.
- **Sigue sin poderse plegar.** Los fallos se concentran en los abanicos de las esquinas de abajo y
  en detalles de una celda (triángulos en punta del centro, que salen mal dibujados).
- Sin comprobar: cuánto pesa la resolución (12 px por celda) y el orden de capas. El lector no se ha
  medido contra un patrón con solución conocida.

#### Segundo patrón: Weta de MK, sin datos puestos a mano (2026-12-30)

Imagen de 640x814 px con foto y título; papel de 583 px, rejilla de 60 (celdas de 9,7 px). El
lector encontró solo el papel y la rejilla (en el grillo también acierta: 48).

| Patrón | Celda | Nudos que cierran | Fallan | Tinta sin explicar |
|---|---|---|---|---|
| Weta | 9,7 px | 95 % | 92 | 1,7 % |
| Grillo (entrada automática) | 12,9 px | 86 % | 233 | 4,7 % |

- En una primera lectura del Weta (93 %) faltaban diagonales de una celda: media diagonal se
  comprobaba con 6 muestras y un solo fallo la descartaba (83 % < 85 %). Umbral bajado a 80 %.
  En el grillo ese cambio no ayudó (208 -> 233 fallos, comparando dos ejecuciones distintas).
- Lo que más pesa es la forma del patrón, no solo la resolución: el Weta es casi todo rectas y 45°;
  el grillo tiene muchas inclinadas.
- Lo que falta en el Weta son sobre todo diagonales de una celda. El color de esas diagonales finas
  se deduce de la regla de Maekawa; no está comprobado contra el original.
- El resultado se exporta a `.cp`. Sin probar todavía su importación en la app. No se puede plegar
  mientras queden nudos sin cerrar, y el orden de capas sigue sin comprobarse.

#### Cuarta pasada: trozos sobrantes y detalles de media celda (2026-12-30)

Diagnóstico en el Weta: 56 de 92 nudos fallidos tenían otro punto a menos de media celda. En
parte eran inclinadas inventadas a 37° y 53°, que encadenaban trozos de diagonales de 45°; en
parte, detalles reales de media celda (unos 5 px) con lados sin detectar.

| Cambio | Weta, nudos que fallan | Grillo, nudos que fallan |
|---|---|---|
| Punto de partida | 92 | 233 |
| Una inclinada corta cede ante las diagonales de 45° | 43 | 185 |
| Ronda extra que ofrece tramos de media celda (solo se guarda si mejora) | 25 | 176 |

- Weta: **98,6 %** de nudos, 1,0 % de tinta sin explicar. Grillo: 88,3 %, 5,0 %.
- La ronda de media celda empeora el grillo (176 -> 286), por eso se conserva la mejor ronda.
- Unos 5 minutos por patrón (medido leyendo los dos a la vez).
- Los 25 fallos del Weta son unos 12 sitios y su espejo: corregibles a mano.
- Un nudo que cierra no garantiza que la línea sea la del dibujo: se compararon zonas sueltas, no
  el patrón entero.

#### Prueba en la app y la regla que faltaba (2026-12-30)

- El `.cp` del Weta importa en la app, derecho y con sus colores.
- La primera versión tenía 3 pliegues colgantes (la app avisa «AÚN NO PLIEGA»). Ahora se quitan al
  exportar, y el aviso desaparece.
- **La medida del lector estaba incompleta.** Con 25 nudos según Kawasaki y Maekawa, la app
  encontró 110 sitios: además, 83 vértices con un sector pequeño mal repartido y 2 franjas de borde.
  Las cifras anteriores de este apartado no cuentan esa regla.
- Con la regla del sector pequeño en la limpieza (se pliega el sector mínimo entre monte y valle):

| Patrón | Fallan (tres reglas) | Nudos que cierran | Tinta sin explicar | Color claro que coincide |
|---|---|---|---|---|
| Weta | 25 (22 ángulos, 3 impares, 0 sector) | 98,6 % | 1,1 % | 96 % |
| Grillo | 192 (160, 30, 2) | 87,6 % | 3,8 % | 94 % |

- Versión corregida comprobada en la app: **27 sitios** (3 impares, 22 ángulos, 2 franjas de borde,
  0 de sector pequeño), frente a 110. Las franjas de borde todavía no las mira el lector.

#### Quinta pasada: los sitios que quedaban (2026-12-30)

Mirando cada sitio contra el original salieron causas concretas, no ruido:

1. **La simetría borraba tinta.** Se promediaba cada tramo con su reflejo: una línea presente solo a
   un lado quedaba en 0,5 y se descartaba. Ahora se promedia solo si ambos lados dicen lo mismo.
2. **Líneas enteras que la limpieza no sabe encender.** El Weta tiene una línea asimétrica de 30
   celdas; encenderla tramo a tramo empeora en cada paso intermedio. Hay que probarla entera.
3. **Sitios con gemelo ya resuelto:** se copian reflejados, solo si mejora.
4. **Pliegues pegados al borde:** el marco tapa parte de la tinta; umbral más bajo ahí.

`reparar.py` hace esto sobre lo que deja la limpieza. `comprobar_cp.py` valida el `.cp` exportado, ya
sin datos internos, con las reglas de vértice y las dos de borde de la app.

| Patrón | Nudos que fallan | Fallos de borde | Pliegues sin tinta | Color claro que coincide |
|---|---|---|---|---|
| Weta | **0** (antes 25) | 0 | 0,1 % | 94 % |
| Grillo | 168 (antes 192) | 0 | 0,1 % | 93 % |

Límites de este resultado:

- El lector no comprueba las capas: cumplir las reglas en cada vértice no garantiza que el patrón se pliegue.
- **Comprobado en la app (2026-12-30):** ningún error de vértice ni de borde. Sí marca un
  conflicto de capas en 3 sitios (centro inferior, hacia la celda 28, 56 desde arriba), así que
  todavía no se pliega.
- Intento de arreglarlo cambiando cadenas de montes y valles y preguntando al motor
  (`capas.py`, 1.736 pruebas, 20 minutos): se mueve el conflicto de sitio, no desaparece. El motor
  solo informa del primero, así que la búsqueda no sabe si avanza.
- El motor ya trae lo que hace falta: `engine/src/mv_assign.rs` calcula montes y valles con orden
  de capas, fijando unos pliegues y dejando libres otros (botón «Calcular montes y valles»). Lo
  natural es fijar los de color claro y dejar libres los grises.
- Probado con `engine/examples/asignar_mv.rs` + `research/lector-imagen/asignar.py`:
  - Fijando los colores claros no hay solución (contradicción en 0,2 s).
  - Con todo libre no termina: es una sola componente de 146.373 variables, casi el triple de la
    mayor que el motor documenta que no resuelve (52.524).
  - Fijando colores poco a poco se llega a 727 de 2.109; a partir de ahí cualquiera contradice.
    Eso apunta a un callejón sin salida no detectado, no a 1.382 colores mal leídos.
  - **Conclusión:** no se sabe si la geometría leída admite un orden de capas. Para saber si el
    fallo es de lectura hace falta medir el lector contra un patrón cuyo `.cp` se conozca.
- El Weta se releyó de principio a fin (`todo.py`, unos 10 minutos) y dio 0. La búsqueda va
  limitada por tiempo, así que otra corrida o una máquina más lenta pueden dejar algún nudo.
- Cerca de 1 de cada 17 pliegues con color claro tiene el color contrario al de la imagen: es un
  patrón que cumple las reglas, no necesariamente el del autor.
- En el Weta quedan 12 tramos con tinta sin leer.
- El grillo sigue lejos: sus líneas inclinadas son el problema.

#### Medida contra patrones conocidos (2026-12-30)

Cuatro proyectos que el motor pliega, dibujados como las imágenes de la comunidad (~10 px por celda,
líneas finas y apagadas, JPEG) y leídos sin tocar el lector:

| Rejilla | Pliegues hallados | Sobran | Color bien | ¿Pliega? |
|---|---|---|---|---|
| 32 | 100 % | 0,4 % | 92 % → 99 % | no → **sí** |
| 40 | 100 % | 0,0 % | 99 % | sí |
| 44 | 100 % | 0,1 % | 99 % | sí |
| 52 | 100 % | 0,0 % | 98 % | no → sí, con el motor |

- **La geometría no es el problema** en imágenes nítidas.
- Los colores fallaban porque la limpieza pisaba el color del píxel, que en 27 de los 28 errores
  revisados era el correcto. `colorear.py` le da prioridad.
- En el de 52, fijar los 868 colores de la imagen y dejar el resto al motor da un plegado en segundos.
- Sin ningún color (líneas negras), el motor encuentra montes y valles en los de 32, 40 y 44 (unos 700
  pliegues) en menos de 3 s, aunque hay varias soluciones y no tiene por qué ser la del autor; el de 52 (950) no termina en 20 s.
- **La imagen real del Weta es peor que estos dibujos:** en los nudos cuyos pliegues tienen todos un
  color apreciable, un 21 % no cumple (0 % en los dibujos), y es mucho mayor (3.300 pliegues). Ahí el método no basta.

### Patrones con todas las líneas negras

- El importador actual no las lee: sin color no distingue monte de valle y el patrón entra, como
  mucho, con el contorno.
- El motor **sí puede calcular montes y valles** desde la geometría (`assign_folds`, botón «Calcular
  montes y valles»).
- Da **una** asignación que pliega plano, no necesariamente la del autor.
- Exige la geometría completa y correcta: una línea que falte o sobre lo deja sin solución.
- En patrones grandes puede agotar el tope de trabajo sin decidir (no medido).
- Las líneas de rejilla o de referencia dibujadas en negro hay que separarlas antes de los pliegues.

### Vía B — el programa lee y el agente resuelve las dudas (recomendada en grandes)

La IA no transcribe píxeles. Sí puede:

- elegir parámetros (familia, divisiones, modo de dibujo) y lanzar la importación;
- mirar recortes de la imagen junto a lo reconstruido y ordenar las dudas;
- proponer arreglos, que pasan por `validate` como cualquier edición y quedan marcados como suyos.

Herramientas: `import_image`, `list_doubts` (paginada), `view_source` (compartida con la vía A),
`resolve_zone` y `accept_import`.

En las dos vías la imagen **la carga el usuario en la app**, como la imagen de referencia del árbol,
así que el servidor MCP no lee archivos del disco. Los recortes se envían al proveedor del modelo;
hay que decirlo.

## 12. Fases y cómo probar cada una

Con TDD estricto. El tamaño es relativo (P, M, G). Las cifras objetivo se fijan **después** de la
fase 0, con la línea base delante, y son objetivos: no alcanzarlas pide investigar, no rechazar
patrones.

| Fase | Contenido | Cómo se prueba | Tamaño |
|---|---|---|---|
| **0. Banco de pruebas** | Exportar patrones propios y generados con `formats::raster::to_png` a varios tamaños y perfiles; degradarlos (JPEG, giro, ruido); medir precisión, exhaustividad, M/V, vértices que incumplen y % de patrones exactos. **Probar la vía A tal como está hoy** con tres tamaños: líneas correctas, tiempo y coste | El propio banco: un render perfecto debe dar la referencia; se publica la tabla del importador actual y la del chat. Imágenes de terceros fuera del repo, con `ORIGAMI_IMG_DIR` e `#[ignore]` como hoy | P |
| **1. Entradas, calco y ojos del agente** | §7 puntos 1–4, imagen bajo el lienzo 2D y `view_source` | Ida y vuelta por cada formato; homografía sobre deformaciones conocidas; los tres tests reales actuales sin cambios; compilación WASM; recortes comprobados en `agent-tools`; repetir la prueba de la vía A | M |
| **2. Resolutor en rejilla** | Candidatas con coste, nudos blandos, ventanas, borrador con dudas | Borrar líneas y cambiar colores en patrones sintéticos y ver que se recuperan; mismo resultado con cualquier troceo; topes de tiempo; comparación A/B/C | G |
| **3. Revisión en el editor** | §10, con el aviso y su estimación | Lógica de la lista y de la estimación puras; ida y vuelta del proyecto, incluidos proyectos antiguos; tests de interfaz como los actuales; prueba a mano con un patrón real | M |
| **4. Herramientas de agente** | §11, vía B | Tests puros en `agent-tools`; chat con modelo simulado; después, un agente real | P |
| **5. Líneas generales** | 22,5° primero, ángulos libres después | Ampliar el banco con ambas familias; comparar A y B del §8 antes de elegir | G |
| 6. Modelo aprendido | No recomendado ahora | Solo si el banco demuestra que la detección clásica no basta | G |

**Criterio para seguir tras la fase 2:** sobre el banco de rejilla, el resolutor mejora claramente
el % de patrones exactos frente al importador actual y responde en un tiempo aceptable para la app.
Si no, quedarse en las fases 1 y 3 (calco y avisos) ya entrega valor.

## 13. Riesgos y lo que no está verificado

- **Sin medir:** el rendimiento del SAT ampliado o de `microlp` a miles de nudos; la detección a
  22,5°; el orden de capas global en patrones de este tamaño (es NP-duro).
- **Una solución que cumple los teoremas puede no ser la del autor.** Por eso lo recalculado se
  marca distinto de lo leído.
- **Datos de terceros:** muchos patrones son de sus autores. La función es para uso propio; no se
  añaden sus imágenes al repositorio.
- Las cifras externas son de sus repositorios, leídas el 2026-12-30; no las he reproducido.

## 14. Decisiones pendientes

Meta tomada como aceptada (2026-12-30): borrador revisable, con aviso, método y duración estimada.

1. ¿Se prueba primero la vía A tal como está, antes de construir nada (recomendado)?
2. ¿La web necesita el resolutor desde la fase 2? Si no, se amplían las opciones (HiGHS), a cambio
   de dos comportamientos distintos.
3. ¿Se guardan las dudas y la imagen en el proyecto?
