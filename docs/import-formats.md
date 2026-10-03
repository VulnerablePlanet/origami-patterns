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

| | `.fold` | `.cp` | `.svg` | `.pdf` | `.png` |
| --- | :--: | :--: | :--: | :--: | :--: |
| Asignación | explícita | explícita | color **o guion** | color **o guion** | **solo color** |
| ¿Exige rejilla? | no | no | no | no | **sí**: si no la halla, **rechaza** |
| Cortes (kirigami) | **sí** (`C`) | **no existen** en el formato | se reportan, no entran | no | no |
| Curvas | — | — | se reportan, se descarta el trazo entero | se descartan | no aplica |
| Geometría | exacta | exacta | exacta | exacta | **aproximada** |

## Qué familia de patrón admite cada uno

| Familia | `.fold` | `.cp` | `.svg` | `.pdf` | `.png` |
| --- | :--: | :--: | :--: | :--: | :--: |
| Box pleating en rejilla | ✅ | ✅ | ✅ | ✅ | ✅ |
| 22,5° | ✅ | ✅ | ✅ | ✅ | ❌ |
| Método del árbol (Lang) | ✅ | ✅ | ✅ | ✅ | ❌ |
| Teselaciones | ✅ | ✅ | ✅ | ✅ | ⚠️ solo si caen en rejilla |
| Pliegue curvo | ❌ | ❌ | ❌ | ❌ | ❌ |
| Kirigami (con cortes) | ✅ | ❌ | ❌ | ❌ | ❌ |

**El `.png` es el único que impone una familia.** Los demás aceptan cualquier
geometría.

---

## Dos matices que se confunden a menudo

**El pliegue curvo no lo limita el importador, sino el MOTOR.** `engine` pliega
segmentos rectos. Aunque leyéramos la curva, no habría nada que plegar. Por eso
una curva se reporta y se descarta en vez de aplanarse: aplanarla inventaría
pliegues que el autor no dibujó.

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
- **`.png`**: último recurso, y solo con box pleating limpio.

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
