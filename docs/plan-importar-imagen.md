# Plan: reconstruir patrones desde una imagen en el importador

Fecha: 2026-12-30. **Nada de esto está implementado.** El porqué y las medidas están en
[`estudio-importar-imagen.md`](estudio-importar-imagen.md).

## Qué se entrega

Cuando una imagen (o un PDF que solo trae imagen) no se puede leer con el importador actual, la app
ofrece reconstruirla: avisa del método y del tiempo estimado, calcula sin bloquear la ventana, se
puede cancelar y abre un **borrador** que dice si se pliega y marca las dudas.

**Alcance:** rejilla (*box pleating*), digital, a color o en negro. **Fuera:** 22,5°, método del
árbol, fotos y escaneos. No se promete resolver patrones como el Weta o el grillo: hoy no se pliegan.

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

La fase 6 puede adelantarse: hoy `formats` solo lee PNG (y en PDF, `FlateDecode` sin predictor), así
que una imagen JPEG no llega ni al lector.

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
