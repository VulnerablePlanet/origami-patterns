# Estudio: zonas anchas y escamas

Fecha: 2026-12-28. Continúa `docs/estudio-texturas.md`. Todo lo medido sale de
`cargo run -p editor-core --example wide_study [ancho|escamas|3d]`, un prototipo que la aplicación no usa.

## Conclusión

**Es viable y no hace falta otro generador.** Se añade una franja lisa a lo largo de la espalda: el cuerpo
pasa a ser tan ancho como se quiera, las patas salen de sus bordes y sobre la franja caben escamas. Pliegan
las cuatro figuras probadas, también con escamas, según el resolvedor de capas general, que no sabe nada de
esta construcción.

## La idea

El generador lo pliega todo en una tira muy estrecha. Si el tronco (cabeza, cuerpo y cola) va sobre el eje
del papel, ese eje queda plegado como una línea recta en el BORDE de la tira. Entonces:

1. Se corta el patrón por el eje y se separan las dos mitades.
2. Se pone entre ellas una franja de papel lisa. Los pliegues que llegan al eje la cruzan rectos.
3. Al plegar, la franja queda extendida, con media figura a cada lado.

En un papel cuadrado, la franja sale de lo que las patas dejen libre en los lados.

Dos condiciones, y las dos las comprueba el programa:

- **El eje se pliega recto**: en cada tramo manda la cabeza o la cola, no una pata.
- **Media figura tiene orden de capas**. Mirar la figura entera no sirve: las patas la rodean y no hay orden.
  La franja separa las mitades, así que basta con una.

## Lo que cuesta en papel

Tamaño de la figura respecto al diseño de hoy, según el ancho de la franja en unidades de rejilla:

| Figura | 2 | 4 | 6 | 8 |
|---|---|---|---|---|
| Tortuga (rejilla 4) | 67 % | 50 % | 40 % | 33 % |
| Pangolín (rejilla 10) | 83 % | 83 % | 83 % | 71 % |
| Perro (rejilla 10) | 83 % | 71 % | 62 % | 56 % |
| Escarabajo (rejilla 10) | 100 % | 83 % | 56 % | no cabe |

El ancho de hoy es media unidad. Sale mejor en figuras largas de patas cortas, como el pangolín: con franja
de 6, un cuerpo de 4 de largo por 6 de ancho, y 20 capas en el montón más grueso de cada mitad, frente a 40
en el diseño de hoy.

La búsqueda del prototipo es sencilla: solo prueba rejillas pares y 150 colocaciones por tamaño. Son cotas,
no el mejor resultado posible.

## Escamas

Columnas (dobleces a lo largo de la franja) y filas (los anillos que ya existen, puestos en los huesos del
tronco) se cruzan en tejas. Con franja de 4 y 3 columnas:

| Figura | Rejilla con el papel de las filas | Pliegues | Comprobarla |
|---|---|---|---|
| Tortuga | 8 | 360 | menos de 0,1 s |
| Perro | 14 | 760 | 0,3 s |
| Escarabajo | 14 | 811 | 0,9 s |
| Pangolín | 16 | 1831 | 2,2 s |

Las columnas no agrandan el papel, pero gastan franja: las tres del prototipo esconden la mitad, así que de
4 unidades se ven 2.

## Barra 3D

Con franja de 4 y sin escamas llega al final en las cuatro, entre 23 y 51 s, con hasta un 4,7 % de estirado
y con traspasos. Con escamas no se ha medido.

## Límites

- La figura tiene que ser simétrica, con cabeza y cola en el eje.
- La franja va de borde a borde del papel: la cabeza y la cola salen tan anchas como el cuerpo, y las columnas
  las recorren también. Afinar la cabeza queda para quien pliega, o para otro estudio.
- Las filas cruzan también las patas que se pliegan sobre ese tramo del tronco, con el grosor que eso añade.
- Son cuatro figuras. Antes de darlo por bueno hay que pasarlo por los árboles simétricos de los bancos.
- Que las escamas se vean bien por fuera no lo dice ninguna medida: hay que verlo plegado.

## Propuesta

1. **Ancho del cuerpo** (HECHO, ver abajo): en el árbol, un valor para el tronco, en las mismas unidades que las longitudes. El
   generador busca colocaciones que dejen esa franja, y si no caben lo dice.
2. **Escamas**: columnas por filas sobre ese ancho.
3. Afinar cabeza y cola, solo si al verlo plegado hace falta.

## Lo que se hizo con el ancho del cuerpo

El árbol tiene un ancho del cuerpo, en las mismas unidades que las longitudes. `engine/src/grid_design/wide.rs`
hace la franja y el resolvedor general comprueba la figura entera antes de darla. Admite anillos.

Medido con los 34 árboles simétricos de los bancos que tienen una punta en cada extremo del tronco, de 4 a 16
puntas (`cargo test -p engine --test grid_wide_test -- --ignored --nocapture`):

| Ancho | Salen | Tamaño de la figura, mediana | El peor |
|---|---|---|---|
| 3 | 34 de 34 | 77 % | 50 % |
| 5 | 34 de 34 | 63 % | 43 % |

El que más tarda, 4,1 s. Las cuatro figuras de este estudio (`wide_study motor`), en rejilla:

| Figura | Estrecho | 3 | 5 | 7 |
|---|---|---|---|---|
| Tortuga | 4 | 6 | 8 | 10 |
| Pangolín | 10 | 12 | 12 | 12 |
| Perro | 10 | 12 | 14 | 16 |
| Escarabajo | 10 | 10 | 14 | 20 |

El ancho del cuerpo es el de la franja más una unidad: cada mitad de la figura pone media.

Lo que se aprendió al pasarlo por los bancos:

- **La raíz importa.** Vista desde un nodo del tronco, una pata estorba al eje si es más larga que el tronco que
  queda más allá de ella. Se prueban todos los nodos del tronco como raíz.
- **Cuando ninguna vale**, se alarga la cabeza o la cola lo justo y se dice. En los bancos pasó en 1 de 34.
- **La cabeza y la cola no van siempre pegadas al borde.** Dejarlas entrar en el papel, y separarlas más de lo justo,
  bajó la suma de rejillas de 1818 a 1174.

Falta una punta en cada extremo del tronco: sin cola, por ejemplo, no hay por dónde seguir la espalda, y el
programa pide añadirla.
