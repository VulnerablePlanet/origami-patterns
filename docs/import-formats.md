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
| Un pliegue que cruza el papel de lado a lado muere **sobre la línea** del contorno, no en un vértice suyo. La poda por grado lo tomaba por extremo suelto y se lo comía —en el `dragon_drop` de Lang, casi todas sus montañas. Terminar sobre otro trazo es una terminación legítima | `pdf_import`: `anclados`, test `el_negro_continuo_de_dentro_es_montana_no_borde` |
| La inferencia de rejilla es un ACCESORIO y abortaba la importación entera. Un patrón que no pliega tiene que abrir igual: el editor existe para repararlo | `client/src/file_io.rs`, test `un_patron_que_no_pliega_se_abre_igual` |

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
  perdía 65 trazos y entraba con **0 montañas**.
- **PNG de box pleating** (904×901 px): rejilla de **32×32** deducida de la
  propia tinta con un 0,7 % de error; el **8,55 %** de los píxeles son mezclas
  de antialiasing, más del triple que los rojos o azules puros — por eso se
  muestrea el eje de cada arista y se decide por mayoría.

## El límite de hoy: abren, pero todavía no pliegan

Un patrón ajeno **entra y se edita**; que además **pliegue** exige que cada
extremo muera en otro pliegue o en el borde, y eso no se cumple todavía en los
dos ficheros medidos. Las cifras dicen que son dos problemas DISTINTOS:

- **PDF (dragon_drop)**: 17 extremos sueltos por dentro. **16 están a ≤ 0,02 %**
  de la escala —ruido de dibujo, soldable— y **uno a 0,526 (0,14 %)**, que es un
  hueco de verdad del dibujo.
- **PNG (GenericMan16)**: 30 extremos sueltos, **todos a 25,129 exactos**. Eso es
  **una celda entera** de la rejilla (779/31). No es ruido: es una celda que el
  detector de tinta no vio. Soldar no arregla esto; hay que detectar mejor.

Mientras eso siga así, el importador **avisa** («el patrón abre pero AÚN NO
PLIEGA») en vez de rechazar el archivo.

### Cuidado al medir

Los microhuecos del PDF medidos **contra vértices** dan una mediana de 7,9 y
sugieren que el patrón está roto. Es una medición engañosa: en un PDF **los
cruces no son vértices**, así que un extremo que muere sobre otro trazo está a
distancia cero de ese **segmento** y lejos de cualquier vértice. Medir mal es
peor que no medir, porque da una respuesta con aspecto de dato.
