# Formatos de importación: qué entra, qué se infiere y qué se rechaza

Referencia de los cinco importadores de `formats`. Las tablas están ancladas al
código; si algo aquí no coincide con el comportamiento real, **el código manda y
este documento está desactualizado**.

Se confunden con facilidad tres ejes distintos. Separarlos aclara casi todo.

---

## Eje 1 — El contenedor: qué sobrevive dentro del archivo

| Formato | Qué trae | Qué hay que inferir |
| --- | --- | --- |
| `.fold`, `.cp` | topología **y** asignación explícitas | nada |
| `.svg`, `.pdf` | geometría exacta | la asignación (color o guion) |
| `.png` | píxeles | geometría **y** asignación |

Esta es la jerarquía real de fiabilidad, y no tiene que ver con que un formato
sea más moderno: mide **cuánta información se perdió al guardar**.

## Eje 2 — La familia geométrica del patrón

| Familia | Qué la define |
| --- | --- |
| Box pleating | todo cae en rejilla cuadrada más diagonales a 45° |
| 22,5° | ángulos de 22,5°; **no** caen en retículo cuadrado |
| Método del árbol / circle packing | ángulos arbitrarios (los patrones de Lang) |
| Teselaciones | periódicas, normalmente en rejilla |
| Pliegue curvo | las líneas no son rectas |
| Kirigami | incluye **cortes**, no solo pliegues |

## Eje 3 — El convenio de dibujo

- **Color**, con **dos paletas incompatibles**: la leyenda de ORIPA
  (`#d94033` / `#3373e6`, la que emite [`formats::svg`]) y la de Origami
  Simulator (rojo y azul **puros**, `#ff0000` / `#0000ff`). Por eso los
  importadores comparan por **proximidad** y no por igualdad: con comparación
  exacta, este proyecto rechazaría sus propios exports.
- **Guion**: montaña sólida, valle discontinuo. Es el convenio de los libros y
  el del perfil de Impresión de este proyecto. También el de Lang, cuyos trazos
  son **verde y marrón** — ahí el color no dice nada y el guion lo dice todo.
- **Ninguno**: todo negro continuo. Irrecuperable; se avisa, no se adivina.

---

## Qué soporta cada importador

| | `.fold` | `.cp` | `.svg` | `.pdf` | imagen |
| --- | :--: | :--: | :--: | :--: | :--: |
| Asignación | explícita | explícita | color **o guion** | color **o guion** | **solo color** |
| ¿Exige rejilla? | no | no | no | no | solo la lectura directa del `.png`; «Reconstruir», no |
| Cortes (kirigami) | **sí** (`C`) | **no existen** en el formato | se reportan, no entran | no | no |
| Curvas | ya vienen partidas en tramos | ya vienen partidas en tramos | tramos cortos, y se avisa | tramos cortos, y se avisa | tramos cortos (al reconstruir) |
| Geometría | exacta | exacta | exacta | exacta | **aproximada** |

## Qué familia de patrón admite cada uno

| Familia | `.fold` | `.cp` | `.svg` | `.pdf` | imagen |
| --- | :--: | :--: | :--: | :--: | :--: |
| Box pleating en rejilla | ✅ | ✅ | ✅ | ✅ | ✅ |
| 22,5° | ✅ | ✅ | ✅ | ✅ | ⚠️ al reconstruir |
| Método del árbol (Lang) | ✅ | ✅ | ✅ | ✅ | ⚠️ borrador para revisar |
| Teselaciones | ✅ | ✅ | ✅ | ✅ | ✅ en rejilla, ⚠️ al reconstruir |
| Pliegue curvo | ⚠️ solo simula | ⚠️ solo simula | ⚠️ solo simula | ⚠️ solo simula | ⚠️ solo simula |
| Kirigami (con cortes) | ✅ | ❌ | ❌ | ❌ | ❌ |

**La lectura directa del `.png` es la única que impone una familia**: rejilla, y
limpia. «Reconstruir» lee cualquier ángulo y también JPG y WebP, pero lo que da
es un borrador. Los formatos vectoriales aceptan cualquier geometría.

---

## Dos matices que se confunden a menudo

**Un pliegue curvo se importa, pero no pliega plano.** `engine` trabaja con
segmentos rectos, así que una curva entra como una cadena de tramos cortos (48
por vuelta) con un vértice en cada línea que la toca o la cruza
(`formats/src/curves.rs`). Con eso el 3D la pliega hasta donde da el papel, sin
estirarlo (`docs/adr/0021-plegado-de-curvas.md`); plana no queda nunca, porque no puede. Las curvas diminutas (la marca de un vértice) y las
negras sueltas (un logotipo) no entran, y se avisa de cuántas eran.

**Un anillo con radios no es un pliegue curvo**, aunque el dibujo parezca hecho
de círculos: si es un polígono con un vértice en cada radio, pliega plano.

**Que un patrón a 22,5° «no tenga rejilla» no significa que no importe.** Importa
perfectamente. Lo que ocurre es que `editor_core::grid_inference` devuelve
`GridSpec::Off` y el usuario se queda sin *snap* (ADR-0006). Son cosas
distintas: una es **leer** el patrón, otra es la **ayuda de dibujo**.

---

## Trampas verificadas contra fuente primaria

| Trampa | Dónde |
| --- | --- |
| El `CUT` (código 1) de ORIPA es el **contorno del papel**, o sea `Border` — **no** el `Cut` de este proyecto, que es kirigami. Mapearlo por el nombre da `CutAtInteriorVertex` en `bar_hinge`, o un patrón que pliega mal en silencio | `formats/src/cp.rs`, test `cut_de_oripa_es_border_no_cut` |
| `frame_parent` de FOLD usa la numeración **global**: la raíz es el frame 0 y `file_frames[i]` es el frame `i+1`. Leerlo como índice del array rompe el caso más común | `formats/src/fold.rs`, test `frame_parent_cero_es_la_raiz` |
| El eje `y` del **SVG** crece hacia abajo; el del PDF **no**. El importador de SVG voltea después de transformar; el de PDF no voltea | cabeceras de `svg_import` y `pdf_import` |
| Un PDF real trae **anotaciones** (firma, logotipo) dibujadas en negro que se colaban como contorno del papel | `pdf_import`: poda de extremos libres y regla «el papel contiene al patrón» |
| El negro **continuo** es ambiguo: borde y montaña se dibujan igual. Se emite `DashConvention` en vez de adivinar | `svg_import`, `pdf_import` |
| **Un PDF de imprenta no trae color RGB, trae CMYK.** Medido en el `dragon_drop` de Lang: cero `RG`, cero `G`, y sus 305 tramos pintados con `K`. Sin leer CMYK todo entra negro y la asignación se INVENTA (entraba 222 montañas / 70 valles; lo que el fichero dice es 149 / 148) | `pdf_import`: operadores `K`/`k`, test `el_color_cmyk_del_pdf_de_lang_se_lee` |
| El **gris** neutro es una línea AUXILIAR («gray lines represent auxiliary lines»), no un pliegue: colarlo como montaña mete pliegues que el autor no dibujó. Umbrales medidos contra lo que hay que separar: saturación 0,17 (la auxiliar de este proyecto), 0,00 (el gris de Lang) y **0,29 (su marrón, que sí es pliegue)** — el corte va en 0,20 | `pdf_import::es_auxiliar`, test `el_gris_neutro_es_auxiliar_y_no_pliega` |
| Un pliegue que cruza el papel de lado a lado muere **sobre la línea** del contorno, no en un vértice suyo. La poda por grado lo tomaba por extremo suelto y se lo comía —en el `dragon_drop` de Lang, casi todas sus montañas. Terminar sobre otro trazo es una terminación legítima | `pdf_import`: `anclados`, test `el_negro_continuo_de_dentro_es_montana_no_borde` |
| La inferencia de rejilla es un ACCESORIO y abortaba la importación entera. Un patrón que no pliega tiene que abrir igual: el editor existe para repararlo | `client/src/file_io.rs`, test `un_patron_que_no_pliega_se_abre_igual` |
| Curar los extremos **contra una copia y moviendo los dos a la vez** no cura nada: dos extremos sueltos de rectas paralelas se proyectan cada uno sobre la recta **del otro** y acaban igual de separados, solo que cruzados. Los extremos se juntan **entre sí** antes de proyectarse sobre trazos | `pdf_import` fase 1, test `dos_extremos_sueltos_se_juntan_en_uno_y_no_se_cruzan` |
| Curar el hueco tampoco basta: el trazo **anfitrión** sigue de una pieza y el extremo queda apoyado en una línea que nadie partió. `planar` resuelve el T-junction solo dentro de `RELATIVE_EPSILON` (1e-12 **relativo**), cinco órdenes por debajo del ruido de un dibujo real | `pdf_import`: la soldadura, test `un_extremo_que_muere_sobre_un_trazo_lo_parte` |
| Un trazo dibujado más largo de lo debido **asoma** por el otro lado de un nudo. El criterio no es que la punta esté cerca del nudo —el rabillo del dragón mide 0,526, **siete veces** la tolerancia— sino que el trazo **pase** por él y lo que asome sea un rabillo (≤ 20 % del largo) | `pdf_import` fase 3, tests `un_trazo_que_se_pasa_de_largo_se_recorta_en_el_nudo` y `media_linea_no_es_un_rabillo_y_no_se_recorta` |

---

## En la práctica

- **Para plegar**: `.fold` o `.cp`. La asignación es explícita, no inferida.
- **Para traer un patrón publicado**: `.pdf`. Es lo que usa la comunidad —Robert
  Lang publica **solo** PDF, sin imagen— y la geometría es exacta.
- **Una imagen** (`.png`, `.jpg`, `.webp`): último recurso. En rejilla y limpia se lee
  tal cual; con cualquier otra la app ofrece «Reconstruir», que da un borrador para revisar
  (medidas y límites en `docs/plan-importar-imagen.md`).

## Escritorio y navegador

Los cinco formatos entran en **las dos** plataformas. El diálogo lo abre `rfd`
en escritorio (modal y bloqueante, la UX estándar) y un `<input type="file">`
en el navegador, cuyos bytes llegan a la ECS **por canal** porque el usuario
elige en un evento del DOM, después de que la llamada haya terminado — el mismo
patrón que `InferenceChannelRes` usa para la IA.

«Pegar patrón…» es una entrada aparte y sirve en ambas: copiar un FOLD de un
foro y pegarlo no exige guardarlo antes en disco. **Solo acepta formatos de
texto**: un PNG o un PDF no se pegan.

## Mediciones que respaldan esto

No son estimaciones; salieron de abrir ficheros reales:

- **PDF de Lang** (Flying Owl, 17 KB): 528 `m`, 530 `l`, 454 `S`, 283 `cm`,
  303 `d`, **sin imagen incrustada**. 478 pliegues en 4 ms. Sus 536 extremos
  sueltos están a una mediana de **0,0157** del segmento vecino sobre un dibujo
  de 485 — un 0,0032 %, imperceptible: son microhuecos de dibujo, no del patrón.
- **PDF de Lang** (dragon_drop, 9,4 KB): 292 trazos, **222 montañas + 70 valles**
  y ningún borde —no dibuja el contorno del papel, así que el papel sale de la
  caja envolvente (373,35 × 373,35, cuadrado). Con la poda por grado a secas
  perdía 65 trazos y entraba con **0 montañas**. **Re-planariza** en 430 vértices
  y 831 tramos después de las tres reparaciones: 16 extremos curados, 3 rabillos
  recortados (el mayor, 1,26 = 0,34 % del dibujo) y 0 extremos sueltos.
- **PNG de box pleating** (904×901 px): rejilla de **32×32** deducida de la
  propia tinta con un 0,7 % de error; el **8,55 %** de los píxeles son mezclas
  de antialiasing, más del triple que los rojos o azules puros — por eso se
  muestrea el eje de cada arista y se decide por mayoría.

## Reparar un dibujo ajeno: TRES arreglos y su orden

Para que un patrón **pliegue** no basta leerlo: cada extremo tiene que morir en
otro pliegue o en el borde del papel, y un PDF dibujado a mano no cumple eso
nunca del todo. El importador de PDF hace tres reparaciones, **en este orden**,
y el orden es parte del arreglo:

1. **Los extremos, entre sí** (fase 1). Dos extremos sueltos a un pelo uno del
   otro son el mismo punto dibujado dos veces. Se resuelve el GRUPO y se le da
   un solo destino; si en el grupo hay un vértice de verdad, manda él.
2. **El extremo sobre el trazo** (fase 2) y la **soldadura**. Lo que muere en el
   INTERIOR de otro trazo se proyecta sobre él, y el anfitrión **se parte** ahí.
   Proyectar sin partir deja el extremo apoyado en una línea entera.
3. **El rabillo** (fase 3). Un trazo dibujado más largo de lo debido asoma por el
   otro lado de un nudo; se recorta hasta el nudo, y solo si lo que asoma es un
   rabillo (≤ 20 % de su largo).

Las tres **dicen lo que hicieron** (`HealedGaps`, `WeldedTJunction`,
`TrimmedOvershoot`): mover o borrar geometría ajena no puede ser invisible.

**El tope del 20 % es deliberado.** Sin él, «que pliegue» se consigue borrando
dibujo, y eso no es importar un patrón: es inventárselo. Media línea suelta se
queda suelta, el importador avisa y el editor la arregla a mano.

### Los patrones curvos publicados

Los cuencos, teselados y torres curvas que se publican en PDF traen trampas que un patrón de
rectas no trae. Medido con 25 ficheros ajenos (no están en el repositorio): entraban 8 y entran 24.

| Trampa | Qué hace el importador | Aviso |
| --- | --- | --- |
| La línea discontinua llega **deshecha en rayas sueltas**, cada una un trazo | `dashes.rs` las une por geometría: misma dirección, hueco menor que una raya, al menos 12 | `JoinedDashes` |
| El papel **no está dibujado**, o no cierra por un pelo | el papel es la silueta del dibujo (`paper_edge.rs`) | `PaperFromSilhouette` |
| Los colores no son rojo y azul, pero el fichero **distingue por guion** | continuo es monte, discontinuo es valle | `SolidAsMountain` |
| Va en **negro y gris** | negro es monte, gris es valle | `GrayAsValley` |
| Los pliegues acaban **justo antes del borde**, o se pasan un poco | se alargan o se cortan hasta el borde, como mucho un 1,5 % del papel | `ReachedEdge`, `TrimmedAtEdge` |
| Una curva sale de un vértice **casi en la dirección** de una recta | la recta no se parte por la curva: pondría un monte encima de un valle | — |
| El mismo vértice dibujado dos o tres veces | es uno solo | `MergedNearbyVertices` |
| La **página va en varios trozos** (Acrobat), o el negro es un gris de un número (macOS) | se lee seguida; `0 SC` es negro | — |

Lo que no se arregla: un dibujo que deja **abierto el centro**, con los pliegues acabados en un
hueco sin contorno. Cerrar ese hueco sería inventarse el patrón. Se abre en el editor y se cierra a
mano. El agujero central de un cuenco, si está dibujado, entra como una cara más: el motor no recorta
papel por dentro.

### Un patrón sin rejilla no es un patrón roto

El `dragon_drop` de Lang **no cae en ninguna rejilla y nunca va a caer**: es
método del árbol, y sus coordenadas no son fracciones del papel (medido: 0,045459
no ajusta a ninguna fracción con denominador ≤ 512). La inferencia devuelve
`GridSpec::Off` y hace bien; forzar una rejilla solo haría que cada *snap*
aterrizara fuera del patrón.

Lo que sí sirve ahí es el snap de **objeto** —extremo, intersección, punto medio y
cualquier punto sobre la línea con Ctrl—, que no necesita rejilla. Y si se quiere
una de todas formas, el panel **Rejilla** la pone: desmarcar «Sin rejilla» y elegir
preset (8/16/24/32/64) o el control fino V/H/45. El aviso del import lo dice.

### Y el PNG todavía no pliega

Sus 30 extremos sueltos están **todos a 25,129 exactos**, que es **una celda
entera** de la rejilla (779/31). No es ruido de dibujo: es una celda que el
detector de tinta no vio. Ninguna de las tres reparaciones aplica —no hay nada
cerca que soldar—; hay que detectar mejor. Mientras siga así, el importador
**avisa** («el patrón abre pero AÚN NO PLIEGA») en vez de rechazar el archivo.

### Cuidado al medir

Los microhuecos del PDF medidos **contra vértices** dan una mediana de 7,9 y
sugieren que el patrón está roto. Es una medición engañosa: en un PDF **los
cruces no son vértices**, así que un extremo que muere sobre otro trazo está a
distancia cero de ese **segmento** y lejos de cualquier vértice. Medir mal es
peor que no medir, porque da una respuesta con aspecto de dato.

---

## Qué formatos se importan (el registro)

Todo archivo entra por UN punto, `formats::registry::Registry::import`: `detect`
clasifica por el **contenido** y el registro lo pasa al importador que lo atiende.
Esta tabla sale del propio registro (un test comprueba que la documentación nombra cada
importador y cada extensión):

| Importador | Alcance | Extensiones |
| --- | --- | --- |
| FOLD | Pattern | `.fold` |
| CP de ORIPA | Pattern | `.cp` |
| SVG | Pattern | `.svg` |
| PDF vectorial | Pattern | `.pdf` |
| PNG en rejilla | Pattern | `.png` |
| Proyecto .origami | Project | `.origami` |

Los selectores de archivo (el diálogo nativo, la lista de proyectos y el navegador)
leen sus extensiones de aquí: un formato nuevo aparece solo.

## Lo que se detecta y no se importa

Antes de elegir un importador, `formats::detect` mira el **contenido** (firmas
binarias y la forma del texto); la extensión solo refina un resultado genérico. Lo que
reconoce pero no importa sale en un **diálogo de alerta** («Este archivo no se puede
abrir») con el tipo, el motivo y qué hacer, no en un mensaje que se pierde. Un texto que
no se reconoce ofrece además «Abrir igualmente como .cp» (se abre y se avisa de que se
revise el resultado). Un `.cp` válido abre directo, sin diálogo.

| Tipo detectado | Por qué no se importa | Qué hacer |
| --- | --- | --- |
| Proyecto de ORIPA (.opx) | formato interno de ORIPA, sin especificación pública; leerlo exigiría ingeniería inversa de un programa GPL | en ORIPA, guarda o exporta el patrón como FOLD (.fold) o CP (.cp) y abre ese archivo |
| Proyecto de Oriedita (.ori) | formato interno de Oriedita, sin especificación pública | en Oriedita, exporta el patrón como .cp o .fold y abre ese archivo |
| Proyecto de Orihime (.orh) | formato interno de Orihime, sin especificación pública | en Orihime, exporta el patrón como .cp o .fold y abre ese archivo |
| Proyecto de Box Pleating Studio (.bps) | formato de proyecto de Box Pleating Studio, sin especificación pública | Box Pleating Studio exporta FOLD, CP y SVG: usa cualquiera de ellos |
| Diseño de TreeMaker (.tmd5) | guarda el ÁRBOL del diseño, no un patrón de pliegues legible | imprime o exporta el patrón de pliegues como PDF vectorial y abre ese PDF |
| Imagen JPG | la compresión con pérdida mezcla los colores de montaña y valle en los bordes y no se puede leer con exactitud | exporta el patrón como PNG (sin pérdida) o, mejor, como FOLD, .cp, SVG o PDF |
| Imagen GIF | de las imágenes solo se lee con exactitud el PNG en rejilla | conviértela a PNG, JPG o WebP para poder reconstruir el patrón; una foto hecha en perspectiva no se puede importar |
| Imagen WebP | de las imágenes solo se lee con exactitud el PNG en rejilla | exporta el patrón como PNG (sin pérdida) o, mejor, como FOLD, .cp, SVG o PDF |
| Imagen BMP | de las imágenes solo se lee con exactitud el PNG en rejilla | conviértela a PNG, JPG o WebP para poder reconstruir el patrón; una foto hecha en perspectiva no se puede importar |
| Imagen TIFF | de las imágenes solo se lee con exactitud el PNG en rejilla | conviértela a PNG, JPG o WebP para poder reconstruir el patrón; una foto hecha en perspectiva no se puede importar |
| Imagen HEIC/AVIF | de las imágenes solo se lee con exactitud el PNG en rejilla | conviértela a PNG, JPG o WebP para poder reconstruir el patrón; una foto hecha en perspectiva no se puede importar |
| PostScript / EPS | no se interpreta PostScript | desde Illustrator o Inkscape, guárdalo como SVG o PDF |
| Dibujo DXF (CAD) | no se lee el formato DXF de los programas CAD | exporta el dibujo a SVG desde tu programa CAD |
| Documento de Office | es un documento de Word, Excel o PowerPoint, no un patrón | exporta el patrón como PDF o SVG y abre ese archivo |
| Página web (HTML) | es una página web, no el archivo del patrón | descarga el archivo del patrón (FOLD, .cp, SVG o PDF) y ábrelo |
| Archivo ZIP | es un archivo comprimido, no un patrón | descomprímelo y abre el patrón que contiene |
| Archivo comprimido gzip | es un archivo comprimido, no un patrón | descomprímelo y abre el patrón que contiene |
| Texto UTF-16 | solo se lee texto UTF-8 | guárdalo como UTF-8 (en el Bloc de notas: Guardar como, codificación UTF-8) |
| XML que no es SVG | es XML, pero su raíz no es <svg> | si viene de un programa de origami, expórtalo como FOLD, .cp o SVG |
| JSON que no es FOLD | es JSON, pero no trae ninguna clave FOLD (vertices_coords, edges_vertices…) | exporta como FOLD desde el programa de origen |
| JSON mal formado | el JSON está mal formado | el archivo está truncado o editado a mano: vuelve a exportarlo |
| Proyecto de este editor (.origami) | es un proyecto de este editor, no un patrón para importar | ábrelo con Archivo, Abrir proyecto |
| Modelo plegado (FOLD foldedForm) | solo trae el modelo PLEGADO (foldedForm), no el patrón de pliegues | vuelve a exportar desde el programa de origen eligiendo el patrón de pliegues (crease pattern) |
| Modelo plegado en 3D (FOLD) | los vértices se alejan de su plano: parece un modelo plegado en 3D, no un patrón | exporta el patrón PLANO (crease pattern), no la forma plegada |
| SVG que solo contiene una imagen | no hay trazos que leer, solo píxeles incrustados | si es un patrón en rejilla, expórtalo como PNG; si no, vectorízalo (Inkscape: Trazar mapa de bits) y revisa los colores |
| SVG vectorizado de una imagen | es una imagen vectorizada (rellenos con curvas, como los de potrace): sus pliegues son huecos entre rellenos y no líneas | importa la imagen original (PNG) o, mejor, un FOLD o .cp del patrón |
| PDF sin dibujo vectorial | el PDF no contiene dibujo vectorial (es una imagen escaneada o incrustada) | busca el PDF vectorial del autor o un PNG en rejilla |
| PNG sin rejilla | no se detectó una rejilla regular de pliegues en la imagen | usa FOLD, .cp, SVG o PDF vectorial: un patrón a 22,5° o de árbol no se lee de una imagen |
| Modelo 3D (OBJ) | es un modelo 3D (una malla de triángulos), no un patrón de pliegues | es un modelo 3D, no un patrón de pliegues: importa el patrón en FOLD, .cp, SVG o PDF |
| Modelo 3D (STL) | es un modelo 3D (una malla de triángulos), no un patrón de pliegues | es un modelo 3D, no un patrón de pliegues: importa el patrón en FOLD, .cp, SVG o PDF |
| Modelo 3D (PLY) | es un modelo 3D (una malla de triángulos), no un patrón de pliegues | es un modelo 3D, no un patrón de pliegues: importa el patrón en FOLD, .cp, SVG o PDF |
| Modelo 3D (glTF) | es un modelo 3D (una malla de triángulos), no un patrón de pliegues | es un modelo 3D, no un patrón de pliegues: importa el patrón en FOLD, .cp, SVG o PDF |
| Diagrama de pasos | parece un diagrama de pasos (viñetas de plegado), no un patrón de pliegues | busca el patrón de pliegues (crease pattern) del mismo diseño y ábrelo en FOLD, .cp, SVG o PDF |
| Texto no reconocido | no es FOLD, ni SVG, ni .cp (ninguna mayoría de líneas con 5 números) | si sabes que es un .cp, ábrelo con Archivo, Importar patrón y pulsa «Abrir igualmente como .cp» en el aviso; si no, exporta desde el programa de origen |
| Binario no reconocido | no coincide con ninguna firma conocida | exporta el patrón como FOLD, .cp, SVG, PNG o PDF |
| Archivo vacío | el archivo no tiene contenido útil | comprueba que la descarga o el guardado terminó |

Tres reglas que explican la tabla:

- **El contenido manda sobre la extensión.** Un JPEG llamado `.png` es un JPG; un
  FOLD llamado `.obj` es un FOLD.
- **El umbral del `.cp`.** Un texto es `.cp` si al menos la mitad de sus primeras mil
  líneas útiles son cinco números con el primero entre 0 y 9 (medido: el peor `.cp` real
  del repo llega a 0,67 y el mejor texto que no lo es, a 0,33).
- **El plano de un FOLD.** Se ajusta un plano por tres vértices y se mide la distancia
  máxima de los vértices a él, relativa a la diagonal del papel. Hasta `1e-12` es un
  plano exacto (una lámina inclinada importa sin aviso); hasta `1e-3` (el grosor del
  papel) se proyecta y se avisa de la altura despreciable; más allá es un modelo plegado
  y se alerta.

Los **diagramas de pasos** (viñetas de plegado) tienen su tipo y sus textos, pero
`detect` no los reconoce todavía: la heurística necesita PDFs reales de pasos para
medirse sin falsos positivos (ver `unsupported_from_steps`, la costura donde se enchufará).

Los avisos de calidad de un import que SÍ entra (opacidad ignorada, imagen incrustada,
altura despreciable proyectada, varios modelos en un FOLD…) salen en la barra de estado
y, desde la lista de proyectos, como aviso de esa importación.

## Cómo añadir un formato

Dos pasos, sin tocar el cliente:

1. **Un módulo** con el parser (como `svg_import`) y un `struct` que implemente
   `Importer` en `formats/src/importers.rs`: su nombre, sus extensiones, qué tipos de
   `detect` atiende (`kinds`) o, si `detect` no lo conoce, su propia regla de contenido
   (`claims`), y `import`, que devuelve el patrón y los avisos **ya en texto** (el mapeo de
   notas a texto vive junto al importador).
2. **Una entrada** en `formats::registry::IMPORTERS`.

Si el formato es un tipo nuevo que `detect` debe distinguir de los demás (por ejemplo, para
no confundirlo con un `.cp`), además se añade su regla en `detect.rs` y su `FormatKind`.
Después, esta documentación: el test `la_doc_tiene_la_tabla_de_formatos_del_registro` falla
hasta que el importador y sus extensiones aparecen aquí
(`cargo test -p formats imprime_las_tablas -- --ignored --nocapture` regenera las tablas).
