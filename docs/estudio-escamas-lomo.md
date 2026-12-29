# Estudio: reservar papel para las escamas del lomo

Fecha: 2026-12-28. Continúa `docs/estudio-zonas-anchas.md`. Prototipo en la rama `estudio/escamas-lomo`
(`cargo run -p agent-tools --example ridge_study <carpeta>`), que no es para fusionar.

## Lo que se ha hecho

El usuario eligió la opción 1 el 2026-12-28. **Hasta 4 crestas por figura**, en huesos del tronco de un cuerpo
ancho:

- **En el árbol** (`tree_sketch::Ridge`): un dato del hueso, no una punta. Guarda la parte del hueso recorrida, así
  aguanta que cambie de longitud. Se guarda con el proyecto.
- **En el motor** (`GridDesigner::with_body`): cada una va a la unidad de rejilla libre más cercana, a una de los
  extremos y de las demás. Así la rejilla no se afina por ellas. Si no caben, lo dice.
- **Para los agentes**: `ridges` en `design_from_tree` y `sketch_figure`, y `set_ridges` en `edit_tree`. El resultado
  dice dónde han quedado y cuánto asoman los lados (`sides_past_back`). El sitio y el alto los decide el modelo.
- **Para el usuario**: se ven sobre el tronco, y se añaden, mueven y quitan al elegir un hueso del tronco.

Medido en los 34 árboles simétricos de los bancos que admiten cuerpo ancho, con ancho 3 y pidiendo 2 y 4 (se ponen
menos donde el tronco es corto): **pliegan 33**, ninguno en más de 5 s. En el que falta no caben, y sale el
motivo. Las capas, en media figura, quedan entre un 36 % menos y un 33 % más que sin crestas, salvo en uno
pequeño que pasa de 12 a 24. Los lados asoman hasta 5 unidades. Para repetirlo:
`cargo test -p engine --test grid_wide_test -- --ignored --nocapture ridges`.

Sigue sin probarse con papel.

### Barra 3D

Cuatro figuras con 0, 2 y 4 crestas, con los ajustes de la aplicación. **La barra llega al papel plano en las
12.** «Aprox.» son las etapas que no se pudieron calcular con la física del papel.

| Figura | Crestas | Caras | Capas | Etapas | Aprox. | Estirado | Tiempo |
|---|---|---|---|---|---|---|---|
| Tortuga, ancho 5 | 0 | 70 | 24 | 1 | 1 | 2,7 % | 23 s |
| | 2 | 172 | 34 | 8 | 2 | 1,8 % | 190 s |
| | 4 | 242 | 40 | 13 | 12 | 1,5 % | 442 s |
| Cocodrilo, ancho 3 | 0 | 138 | 42 | 3 | 1 | 5,5 % | 135 s |
| | 2 | 217 | 42 | 7 | 1 | 2,9 % | 303 s |
| | 4 | 354 | 48 | 3 | 1 | 6,0 % | 192 s |
| Lagarto, ancho 3 | 0 | 153 | 40 | 5 | 4 | 3,8 % | 391 s |
| | 2 | 238 | 40 | 3 | 1 | **31,9 %** | 373 s |
| | 4 | 350 | 48 | 13 | 13 | **31,5 %** | 506 s |
| Pangolín, ancho 3 | 0 | 101 | 28 | 8 | 6 | 6,6 % | 215 s |
| | 2 | 225 | 36 | 13 | 8 | 3,1 % | 279 s |
| | 4 | 394 | 52 | 11 | 7 | **29,4 %** | 377 s |

- En tres de las ocho con crestas el papel se estira cerca de un 30 % en algún momento del movimiento; sin
  crestas, como mucho un 6,6 %. La figura final no cambia: se calcula aparte. La causa, abajo.
- Hay traspasos en todas, también sin crestas.
- Los tiempos son con 2 hilos por figura y cuatro a la vez, a baja prioridad; la aplicación usa todos los núcleos.
- Las proporciones no son las del estudio previo: solo se comparan entre sí.

Para repetirlo: `SECONDS=600 cargo run -p editor-core --example ridge_track_study [figura]`.

#### Por qué se estira un 30 %

Pasa siempre en la PRIMERA etapa, la que pliega de golpe lo que no se pudo separar en pasos: 425 pliegues en el
lagarto con 2 crestas. El cálculo con la física agota su tope de trabajo y el tramo se interpola entre el papel y el
hito, y esa interpolación es la que estira. No son las crestas en sí: con más pliegues, el cálculo no cabe en el tope.

Con los topes subidos (barra, de 1,5 a 8 millones de unidades; rescate, de 400.000 a 3 millones):

| Figura | Estirado hoy | Con más tope | Aprox. hoy | Con más tope | Tope que se agota |
|---|---|---|---|---|---|
| Lagarto, 2 crestas | 31,9 % | 3,7 % | 1 de 3 | 1 de 3 | El del rescate (`RESCUE_UNITS_CAP`) |
| Lagarto, 4 crestas | 31,5 % | 4,4 % | 13 de 13 | 4 de 13 | El de la barra (`DEFAULT_STAGED_CAP`) |
| Pangolín, 4 crestas | 29,4 % | 3,8 % | 7 de 11 | 5 de 11 | El de la barra, por el gasto; no se separaron |

En el lagarto con 4 basta el de la barra: con el del rescate como hoy sale igual. No tardaron más en estas tres
(81, 202 y 173 s, frente a 137, 207 y 224 s), pero una figura que no llegue nunca sí gastaría todo el tope nuevo.

#### El menor tope que basta

| Tope | Antes | No basta | Basta | Aplicado |
|---|---|---|---|---|
| Barra (`DEFAULT_STAGED_CAP`) | 1.500.000 | 2.500.000 (lagarto con 4: 31,5 %) | 3.011.023 gastadas | 3.500.000 |
| Rescate (`RESCUE_UNITS_CAP`) | 400.000 | 400.000 (lagarto con 2) | 500.000 | 600.000 |

Aplicados el 2026-12-28; las tablas de arriba son de antes. Con margen de sobra, ninguna de las 12 figuras gasta más de 3.011.023 en total. Con los aplicados:

- Las 16 figuras corrientes de rejilla (`measure_the_track_of_grid_designs`) salen igual en todas las medidas.
- Bookman (573.933), la grulla (267.058) y GenericMan16 (142.813) no llegaban a los topes de antes: no cambian.
- El dragón y Hu Tao del banco no pliegan planos con esos archivos: no dicen nada de los topes. El dragón asignado, el
  del rescate más caro que se conocía, no está en este equipo.
- Lo que cuesta: el lagarto con 4 hace el doble de trabajo que antes, y una figura que no llegue nunca, hasta 2,3 veces.

Lo que sigue es el estudio previo, con el prototipo.

## Conclusión

**Es viable, y con pocas filas compensa claramente.** Con muchas filas sobra papel a los lados, y recogerlo
engorda la figura tanto o más que el método de hoy. No conviene llevarlo a la aplicación sin resolver eso, o
sin limitarlo a pocas filas.

## La idea

Cada fila de escamas es una CRESTA: una punta corta del árbol puesta sobre el eje del cuerpo. El generador ya
sabe reservar papel para una punta. Si la punta está en el eje, el eje sigue plegándose recto, y el pliegue
que deja cruza la franja del lomo de lado a lado. Nadie decide un patrón fijo: el modelo dice en qué sitio va
cada cresta y cuánto sobresale.

Las columnas no necesitan nada nuevo: son plisados a lo largo con `fold_figure`, después de diseñar.

## Lo medido

«Pliega» quiere decir que el resolvedor general encuentra un orden de capas para la figura ENTERA. No hay prueba
con papel. Crestas de una unidad. «Sobra» es lo que asoman los lados más allá del lomo, en unidades.

| Figura | Filas | Rejilla | Capas | Sobra | Capas al recogerlo | Diseñar |
|---|---|---|---|---|---|---|
| Cocodrilo, ancho 3 | 0 | 18 | 44 | 1 | no se midió | 0,3 s |
| Cocodrilo, ancho 3 | 2 | 18 | 46 | 3 | 84 | 0,6 s |
| Tortuga, ancho 7 | 3 | 16 | 36 | 2 | 50 | 0,8 s |
| Cocodrilo, ancho 3 | 6 | 26 | 78 | 5 | 148 | 7 s |
| Cocodrilo, ancho 5 | 6 | 26 | 64 | 7,5 | 106 | 7 s |
| Lagarto, ancho 3 | 7 | 30 | 84 | 8 y 1 | 100 | 10 s |
| Pangolín, ancho 5 | 8 | 30 | 70 | 9 | 132 | 15 s |

- **Pliegan las seis con filas.**
- **Dos columnas encima** forman tejas y no suben el máximo de capas en ninguna; comprobarlo tarda menos de 2 s.
- **El lomo queda fino**: de 1 a 6 capas donde menos hay en cada corte con filas. El grosor está en los lados.

Con el método de hoy, plisando ese cocodrilo ya plegado: 2 filas, 108 a 112 capas; 4 filas, 108; 5 filas, 108 a
114. No sobra nada y el papel no crece, pero el cuerpo se acorta.

## El problema: lo que sobra

Las filas acortan el lomo, y los lados, que no las llevan, siguen midiendo lo mismo. El papel no puede
desaparecer: asoma en dos tiras. Con 6 filas de una unidad se gastan 12 de papel.

- Doblarlas hacia dentro con `fold_figure` pliega siempre, con el grosor de la tabla.
- Elegir entre las colocaciones la figura más corta no lo arregla: en casi todas sobra algo menos, pero las
  capas suben (el pangolín, de 70 a 116).

## Límites

- Son cuatro figuras. Antes de darlo por bueno hay que pasarlo por los bancos.
- Una rejilla más fina, para crestas menores que la unidad, dobla las capas de los lados: el cocodrilo con 5
  crestas de media unidad da 94.
- El prototipo confunde una cresta con la punta de la cola si miden lo mismo. En el árbol, la cresta tendría que
  ser un dato propio del hueso, no una punta más.

## Opciones

1. **Pocas filas (2 a 4), dichas por el modelo**: posición y saliente de cada cresta. Avisa de lo que sobra. Es lo
   que ya compensa.
2. **Muchas filas**: antes hay que aprovechar lo que sobra en los lados, por ejemplo para patas más largas o
   placas laterales. Otro estudio, sin resultado asegurado.
3. **Seguir como hoy**: plisar la figura plegada. Sirve para cualquier zona, con unas 110 capas en este cocodrilo.
