# Estudio: textura en una sola aleta

2026-12-27. Medido con `cargo run -p editor-core --example texture_study` sobre siete árboles (un perro
y las seis plantillas) del generador en rejilla. «Pliega» quiere decir que el resolvedor de capas
encuentra un orden para la figura ENTERA con los montes y valles dados. No es una prueba con papel.

## Conclusión

- **Anillos** (cola, antenas, patas o cuerpo segmentados): viables ya. Pliegan en las 41 aletas probadas.
- **Escamas en cuadrícula**: el papel las admite, pero cuestan papel en toda la hoja, marcan todas las
  aletas y solo cabe una franja estrecha.
- **Miura y waterbomb en una aleta**: no se recomiendan. No se han medido; ver abajo.

## Lo que limita: la figura es una tira

El generador pliega todo en una tira de media unidad de rejilla de ancho. Una aleta de 3 unidades se ve
como un rectángulo de 3 × 0,5, formado casi siempre por una sola cara por delante y otra por detrás. Con
un papel de 40 cm y rejilla 10 son 12 × 2 cm. Una espalda ancha cubierta de escamas, como la de un
pangolín, necesita primero un generador que deje zonas anchas.

## Manera 1: plisar la aleta ya plegada

Pliegues dobles que cruzan todas las capas de la aleta. En el papel son contornos alrededor de su punta.

| | Medido |
|---|---|
| Pliegan con tres anillos | 41 de 41 aletas |
| Montes y valles que ya había | No cambian |
| Otras aletas | No cambian: las capas de cada aleta están juntas en el montón (24 de 24 miradas) |
| Tiempo de comprobarlo | Hasta 1 s; el insecto, hasta 7 s (con otras mediciones a la vez) |

En 8 aletas el control por vértices avisa por un residuo de 1,3 a 2,8 × 10⁻⁹ rad con un límite de 10⁻⁹.
La figura pliega; parece redondeo en tramos muy cortos, sin confirmar.

**Papel.** Cada anillo esconde dos veces su profundidad, y hay que alargar la aleta en el árbol antes de
diseñar. En la cola del perro, con 3 unidades a la vista:

| Unidades escondidas | Rejilla | Tamaño del resto de la figura |
|---|---|---|
| 0 | 10 | 100 % |
| 1 a 3 | 11 | 91 % |
| 4 | 12 | 83 % |
| 6 | 14 | 71 % |

**Inconvenientes.**

- Grosor: cada anillo triplica las capas donde se dobla. Una pata del perro pasa de 8 a 24; su cola, de
  24 a 72, que en papel real puede ser imposible.
- Barra 3D: la estrella de 5 pasa de 10 s sin anillos a 17 s con uno y 51 s con tres, y con tres el
  papel se estira un 99 % en algún momento. El perro no acaba en 60 s ni sin anillos.
- Un anillo no puede caer a una altura entera de la rejilla: puede coincidir con un pliegue que ya existe.
- La zona de la raíz no es un cuadrado; hay que seguir la altura del plegado.

## Manera 2: plisar el papel antes de plegar

Dobleces de lado a lado y el resto se pliega como si el papel fuera más grueso. Cruzando filas y columnas
salen tejas cuadradas. Pliegan los tres árboles comprobados (perro, cuadrúpedo y pájaro) con 3 filas, y con
3 filas y 2 columnas; el insecto no acabó en el tiempo dado.

- Cada doblez cruza toda la hoja: esconder 3 unidades lleva el papel del perro de 10 a 13 unidades y la
  figura al 77 %, frente al 91 % de la manera 1 (calculado).
- Aparecen dobleces en las demás aletas y en las capas de dentro.
- Hay que colocar las filas sobre la cara que queda a la vista. El plegado ya dice cuál es.

## Miura y waterbomb

Encogen el papel en las dos direcciones, así que sus pliegues tendrían que seguir hasta el borde de la
hoja, como en la manera 2. Además, un Miura plegado plano queda reducido a un paquete: su relieve
solo se ve a medio abrir.

> Las recetas de este estudio ya no son el camino para las texturas: ver `doblar-la-figura.md`.

## Propuesta

1. **Anillos por aleta** (HECHO, ver abajo): el usuario o el agente dice en qué parte, cuántos y cuánto se esconde. El programa
   alarga esa parte en el árbol, diseña, añade los pliegues y comprueba la figura entera antes de darla.
   Avisa del número de capas.
2. **Zonas anchas en el generador**, como estudio aparte. Es lo que hace falta para escamas de verdad.
3. Tejas con la manera 2 solo después, y sobre esas zonas anchas.

## Lo que se hizo con los anillos

- Van en cualquier hueso del árbol, también en el tronco: de 1 a 6 anillos que esconden entre todos del 10
  al 100 % de la longitud a la vista, redondeado a unidades de rejilla (una como mínimo).
- `engine/src/grid_design/rings.rs` los coloca, y el resolvedor de capas general comprueba la figura entera
  antes de darla. Si no llega a comprobarla, no la da.
- Medido: pliegan los 48 huesos de los 8 árboles con nombre, uno a uno, y 60 de 60 árboles al azar con dos
  huesos anillados a la vez (`engine/tests/grid_rings_test.rs`).
- Los avisos de vértice por redondeo del prototipo venían de tramos demasiado cortos y de recalcular los
  cruces al cambiar de tamaño de papel. Los anillos ya no se acercan a las líneas de la rejilla y los
  pliegues se parten en el punto exacto; se comprueba con seis tamaños de papel.
- Con simetría, los huesos gemelos dan un patrón simétrico, montes y valles incluidos.
