# Plan: reconstruir patrones desde una imagen en el importador

Fecha: 2026-12-30. **Hechas en parte las fases 1 (banco), 2 (lector) y 3 (la app)**. El porqué y las medidas están en
[`estudio-importar-imagen.md`](estudio-importar-imagen.md).

**Ampliado el 2026-12-31** a patrones sin rejilla, papel de cualquier forma, curvas, JPEG y WebP: ver
[«Lector sin rejilla»](#lector-sin-rejilla-2026-12-31). Lo de abajo cuenta el plan como se hizo.

## Qué se entrega

Cuando una imagen (o un PDF que solo trae imagen) no se puede leer con el importador actual, la app
ofrece reconstruirla: avisa del método y del tiempo estimado, calcula sin bloquear la ventana, se
puede cancelar y abre un **borrador** que dice si se pliega y marca las dudas.

**Alcance inicial:** rejilla (*box pleating*), digital, a color o en negro. **Fuera:** 22,5°, método
del árbol, fotos y escaneos (solo siguen fuera las fotos y los escaneos). No se promete resolver patrones como el Weta o el grillo: hoy no se pliegan.

## Decisión de diseño

Se porta lo que está medido: **rejilla detectada + lectura por tramo + búsqueda local con las reglas
de vértice**, y los montes y valles los decide `engine::mv_assign` fijando los colores de la imagen.

El estudio (§9) recomendaba ampliar el SAT propio. No se ha probado; la búsqueda local sí. El SAT
queda como alternativa si el banco muestra que la búsqueda local no basta.

| Se reutiliza | Para |
|---|---|
| `formats::raster_import` (`Image`, rejilla, paleta) | Encuadre y tinta |
| `formats::raster::to_png` | Generar los casos del banco |
| `engine::mv_assign::MvAssignJob` (`step`) | Montes y valles, por pasos |
| El patrón de `mv_assign_ui.rs` (avanzar por pasos, progreso, cancelar) | El trabajo en la app, también en web |
| `import_alert.rs` (ya tiene un botón de acción) | La oferta «Reconstruir» |

El camino rápido actual **no se toca**: lo que hoy se importa bien sigue igual.

Código nuevo: un módulo `formats/src/reconstruct/`, puro y compatible con WASM, con un archivo por
etapa (`grid`, `evidence`, `solve`, `repair`) y un trabajo `ReconstructJob::step(max_units)`.

## Fases

Cada una con TDD estricto y entregable por sí sola. Tamaño relativo (P, M, G).

| Fase | Qué se hace | Hecha cuando | Tamaño |
|---|---|---|---|
| **1. Banco de pruebas** | Portar `prueba/dibujar.py` y `comparar.py` a un test: patrones propios dibujados a varios tamaños, grosores y JPEG. Imágenes de terceros fuera del repo (`ORIGAMI_IMG_DIR`, `#[ignore]`) | Publica pliegues hallados, sobrantes, colores, nudos mal y si pliega, del importador actual y del prototipo | P |
| **2. Lector limpio** | Rejilla, tramos rectos y diagonales, colores, y montes y valles por el motor | Iguala al prototipo en los 4 casos: 100 % de pliegues y los 4 se pliegan | M |
| **3. En la app** | Oferta en la alerta, trabajo por pasos, progreso, cancelar, abrir el borrador y decir si pliega | Un patrón limpio que hoy se rechaza se abre desde la app, en escritorio y web; cancelar no deja nada a medias | M |
| **4. Imágenes reales** | Inclinadas, búsqueda local, reparación por sitios y simetría como propuesta (no supuesta) | El Weta queda sin fallos de vértice ni de borde, como en el prototipo | G |
| **5. Dudas y revisión** | Marcas en el lienzo, «siguiente duda», imagen de fondo como calco y «volver a resolver esta zona» | Cada acción es un Ctrl+Z; probado a mano con un patrón real | M |
| **6. Entradas y agente** | JPEG y `DCTDecode`/predictor en PDF; recorte y divisiones a mano; herramientas de agente para las dudas | Ida y vuelta por formato; repetir la prueba del chat | M |

De la fase 6 ya están JPEG y WebP. En PDF sigue leyéndose solo `FlateDecode` sin predictor.

### Fase 1: estado (2026-12-30)

El banco está en `formats/tests/banco_imagenes_test.rs`. **Falta la columna del prototipo**: sus
guiones estaban en una carpeta fuera de git. Los patrones propios se generan doblando una hoja
virtual (se pliegan por construcción); no son los cuatro de la prueba anterior, así que las cifras
no se comparan con las de aquella.

```text
cargo test -p formats --profile ci --test banco_imagenes_test -- --ignored --nocapture tabla_de_patrones
```

Importador actual:

| Patrón | Dibujo | Importador | Hallados | Sobran | Color bien | Nudos mal | ¿Pliega? | Tiempo |
|---|---|---|---|---|---|---|---|---|
| rejilla 32, 263 tramos | nítido, 24,3 px | lee sin avisar | 100.0 % | 0.0 % | 100.0 % | 0 | sí | 0.1 s |
| rejilla 32, 263 tramos | nítido, 9,7 px | rechazado: no se reconocio el patron: sus lineas no siguen la rejilla  | | | | | | 0.0 s |
| rejilla 32, 263 tramos | fino apagado, 24,3 px | lee sin avisar | 86.7 % | 0.0 % | 98.6 % | 106 | no | 0.1 s |
| rejilla 32, 263 tramos | fino apagado, 12,9 px | lee sin avisar | 71.3 % | 0.0 % | 97.6 % | 144 | no | 0.0 s |
| rejilla 32, 263 tramos | fino apagado, 9,7 px, JPEG 80 | lee y avisa | 60.0 % | 1.0 % | 97.1 % | sin medir | no | 0.0 s |
| rejilla 32, 263 tramos | fino apagado, 6,4 px, JPEG 80 | rechazado: no se reconocio el patron: sus lineas no siguen la rejilla  | | | | | | 0.0 s |
| rejilla 40, 90 tramos | nítido, 24,3 px | lee sin avisar | 100.0 % | 0.0 % | 100.0 % | 0 | sí | 0.1 s |
| rejilla 40, 90 tramos | nítido, 9,7 px | lee sin avisar | 99.7 % | 12.0 % | 99.7 % | 134 | no | 0.1 s |
| rejilla 40, 90 tramos | fino apagado, 24,3 px | lee sin avisar | 67.8 % | 0.0 % | 99.7 % | 68 | no | 0.1 s |
| rejilla 40, 90 tramos | fino apagado, 12,9 px | lee sin avisar | 77.4 % | 0.0 % | 99.6 % | 46 | no | 0.1 s |
| rejilla 40, 90 tramos | fino apagado, 9,7 px, JPEG 80 | lee y avisa | 43.7 % | 3.3 % | 98.3 % | sin medir | no | 0.1 s |
| rejilla 40, 90 tramos | fino apagado, 6,4 px, JPEG 80 | rechazado: no se reconocio el patron: sus lineas no siguen la rejilla  | | | | | | 0.0 s |
| rejilla 44, 67 tramos | nítido, 24,3 px | lee sin avisar | 100.0 % | 0.0 % | 100.0 % | 0 | sí | 0.1 s |
| rejilla 44, 67 tramos | nítido, 9,7 px | lee sin avisar | 99.9 % | 7.8 % | 100.0 % | 78 | no | 0.1 s |
| rejilla 44, 67 tramos | fino apagado, 24,3 px | lee sin avisar | 58.2 % | 0.0 % | 98.6 % | 63 | no | 0.1 s |
| rejilla 44, 67 tramos | fino apagado, 12,9 px | lee sin avisar | 67.4 % | 0.0 % | 99.9 % | 48 | no | 0.1 s |
| rejilla 44, 67 tramos | fino apagado, 9,7 px, JPEG 80 | rechazado: no se reconocio el patron: solo el 85 % del dibujo sigue una rejilla que el importador sepa leer | | | | | | 0.1 s |
| rejilla 44, 67 tramos | fino apagado, 6,4 px, JPEG 80 | rechazado: no se reconocio el patron: sus lineas no siguen la rejilla  | | | | | | 0.1 s |
| rejilla 52, 89 tramos | nítido, 24,3 px | lee sin avisar | 100.0 % | 0.0 % | 100.0 % | 0 | sí | 0.2 s |
| rejilla 52, 89 tramos | nítido, 9,7 px | lee sin avisar | 99.5 % | 11.3 % | 99.1 % | 182 | no | 0.1 s |
| rejilla 52, 89 tramos | fino apagado, 24,3 px | lee sin avisar | 67.2 % | 0.0 % | 99.9 % | 99 | no | 0.2 s |
| rejilla 52, 89 tramos | fino apagado, 12,9 px | rechazado: no se reconocio el patron: solo el 0 % del dibujo sigue una rejilla que el importador sepa leer | | | | | | 0.0 s |
| rejilla 52, 89 tramos | fino apagado, 9,7 px, JPEG 80 | lee y avisa | 46.1 % | 0.5 % | 89.7 % | sin medir | no | 0.1 s |
| rejilla 52, 89 tramos | fino apagado, 6,4 px, JPEG 80 | rechazado: no se reconocio el patron: solo el 89 % del dibujo sigue una rejilla que el importador sepa leer | | | | | | 0.1 s |

Lo que enseña:

- **Solo acierta del todo con trazo de 2 px a 24 px por celda.** A 9,7 px lee casi todo, pero sobra
  hasta un 12 % y no pliega.
- **Con trazo fino de 1 px abre patrones incompletos sin avisar** (58–87 % a 24 px): el aviso de
  «reconocido en parte» no salta. Probable causa, sin aislar: la tinta pálida no cuenta como tinta.
- Con JPEG no pasa del 60 %, y a 6,4 px rechaza siempre.

Límites: el dibujo es sintético (dos grosores, dos paletas, una calidad de JPEG) y el trazo de 1 px
puede ser más duro que el de una imagen real. Las imágenes de terceros van en `ORIGAMI_IMG_DIR` como
`nombre@celdas.png` + `nombre@celdas.cp`; esa medida no se ha ejecutado.

### Fase 2: estado (2026-12-30)

El lector está en `formats/src/reconstruct/` (rejilla, tramos, montes y valles; trabajo por pasos)
y compila a WASM con la app. Sin el prototipo, la meta fue: todas las líneas, ninguna de más y que
pliegue. Medido sobre 20 patrones que no se usaron para ajustarlo
(`-- --ignored --nocapture patrones_no_vistos`):

| Dibujo | Todas las líneas | Pliega | Más lento |
|---|---|---|---|
| Nítido, 24,3 px | 20/20 | 20/20 | 0,5 s |
| Nítido, 9,7 px | 20/20 | 20/20 | 0,5 s |
| Fino apagado, 24,3 px | 20/20 | 20/20 | 0,5 s |
| Fino apagado, 12,9 px | 20/20 | 20/20 | 0,4 s |
| Fino apagado, 9,7 px, JPEG 80 | 20/20 | 17/20 | 4,8 s |
| Fino apagado, 6,4 px, JPEG 80 | 19/20 | 10/20 | 1,2 s |

- Lo que queda con JPEG son colores: la compresión los borra y el motor no siempre los recupera.
- Esos 20 patrones dejaron ver dos fallos al deducir la rejilla, ya corregidos; desde entonces
  no son del todo independientes.
- **Son dibujos sintéticos**: sin márgenes, título, foto, giro ni líneas inclinadas. Con una imagen
  real como el Weta o el grillo **no está probado**, y hoy no recorta el papel.
- Montes y valles calculados pliegan, pero pueden no ser los del autor (`Reconstruction::computed`
  dice cuántos).

### Fase 3: estado (2026-12-30)

La alerta ofrece **Reconstruir** cuando una imagen (PNG o PDF con imagen) no entra y se reconoce
una rejilla. También cuando un PNG **entra pero no pliega**: con trazo fino el importador actual lo
abre a medias sin avisar. El cálculo corre en una ventana modal, con progreso y **Cancelar**.

- Desde **Archivo → Importar** el borrador sustituye al documento, como ese import. Desde la lista o
  arrastrando crea un proyecto nuevo, «… (reconstruido)».
- Probado en la app de escritorio (Linux, pantalla virtual) con un patrón sintético de trazo fino:
  oferta, cálculo y borrador que pliega. **Sin probar a mano** en la web (solo compila), en Windows
  ni con una imagen real.
- El aviso no dice «unos M pliegues» y solo estima tiempo hasta 60 cuadros («menos de un minuto»).
- Un PDF con imagen que entra a medias no recibe la oferta.

### Primera prueba con imágenes reales (2026-12-30)

15 patrones de langorigami.com (no se guardan en el repositorio; son de su autor), sin `.cp` de
referencia: se comparó a ojo y con «pliega».

- El importador anterior rechaza los 15.
- El lector nuevo rechaza 6 por no ver rejilla y da un borrador en 9. **Ninguno pliega.**
- En los de rejilla que se miraron (4) se reconoce la estructura, pero faltan muchos trazos, entre
  ellos todos los inclinados, y los colores de Lang (verde, naranja, discontinuas) no dan bien
  montes y valles.
- Saca rejilla y borrador de patrones que no son de rejilla, así que la oferta puede aparecer donde
  no sirve.

### Lector sin rejilla (2026-12-31)

Si las líneas no caen en una rejilla, se siguen una a una: se encuentra el papel, se trazan los
pliegues rectos y curvos, se unen en vértices y se ajustan las posiciones para que cumplan Kawasaki.
Se hacen las dos lecturas y se queda la que deja menos dibujo sin explicar.

- **Papel:** cuadrado, rectangular, redondo o cualquier contorno, también con entrantes.
- **Pliegues:** cualquier ángulo, discontinuos y curvos (círculos, óvalos, arcos).
- **Colores:** si en la mayoría de los vértices no cumplen Maekawa, no se toman por monte y valle y
  los calcula el motor. Con pliegues curvos se respetan los del dibujo.
- **Archivos:** PNG, JPEG, WebP y PDF con imagen.

Medido sobre 288 dibujos propios: 4 hojas × 3 familias de ángulos (22,5°, 15° y cualquiera) × 6
estilos × 4 patrones (`-- --ignored --nocapture patrones_libres`):

| Papel | Todas las líneas | Pliega |
|---|---|---|
| Cuadrado | 72/72 | 66/72 |
| Redondo | 44/72 | 53/72 |
| Hexágono | 72/72 | 66/72 |
| Apaisado | 71/72 | 67/72 |
| **Total** | **259/288** | **252/288** |

Los curvos no se cuentan ahí, porque no pliegan planos: 8 dibujos (óvalos, círculos concéntricos,
arcos, una ola) × 6 estilos se leen enteros y con sus colores.

**Un anillo con radios parece un círculo y no lo es:** es un polígono con un vértice en cada radio, y
pliega plano. Se probaron 36 dibujos (3 anillos con 8, 16 o 32 radios, en papel cuadrado y redondo,
× 6 estilos). Con 8 y 16 radios pliegan los 24. Con 32 se leen todos los pliegues en línea continua,
pero en 6 de los 12 (dibujo pequeño, apagado en JPEG o a rayas) algún vértice no queda en su sitio y
hay que revisarlo.

**Los 15 patrones reales de antes:** ahora se leen todos, entre 0,2 y 6,6 s cada uno, y a ojo la
lectura es buena. **Ninguno pliega plano tal como se lee**: en unos faltan líneas auxiliares en gris
muy claro, y otros no son plegables en plano. Siguen siendo borradores para revisar.

Límites:

- El papel redondo es lo más flojo, y también cuesta más con ángulos cualesquiera y con valles
  discontinuos.
- No corrige la perspectiva: una foto tomada de lado no se lee bien.
- Los dibujos del banco son sintéticos. Falta probar con imágenes reales que tengan su `.cp`.

### Aviso y estimación

El aviso se muestra tras detectar la rejilla (barato): «Rejilla de N cuadros, unos M pliegues
posibles. Reconstruir tarda entre X e Y». **X e Y salen del banco** (pliegues → tiempo); sin esa
tabla no se muestra ningún número. Si no se detecta la rejilla, se pide «¿cuántas celdas?».

## Riesgos

- **Ajuste a pocos casos.** Las reglas del prototipo se afinaron con dos imágenes reales y cuatro
  dibujadas. El banco lo mitiga; lo que más ayudaría son **imágenes reales con su `.cp` conocido**.
- **Velocidad en Rust sin medir.** El prototipo en Python tarda unos minutos.
- **Plegable no es «el del autor».** En líneas negras hay varias soluciones: se avisa y se marca
  distinto lo calculado de lo leído.
- **Patrones grandes.** El motor no termina en el Weta (146.373 variables). Se entrega el borrador
  igualmente y se dice que no se comprobó.
- **Derechos.** Muchos patrones tienen autor: la función es para uso propio y sus imágenes no entran
  en el repositorio.
