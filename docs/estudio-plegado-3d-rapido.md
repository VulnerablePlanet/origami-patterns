# Estudio: plegar en 3D sin simular

Fecha: 2026-12-29. Motivo: los patrones complejos tardaban minutos en llegar al 3D. El caso de prueba fue el
«Ryujin 3.5» de Satoshi Kamiya.

## Dónde se iba el tiempo

No en saber si pliega ni en ordenar las capas: 9.065 caras se ordenan en unos 2 s. Se iba en el **movimiento**: la
simulación del papel avanza a pasos pequeños y cada paso busca choques. Con 63 caras ya tardaba medio minuto.

## Cómo pliega ahora

El papel casi siempre se puede mover como **placas rígidas unidas por bisagras**. Entonces no hace falta simular:

1. **Una velocidad por pliegue.** Si el pliegue `i` lleva un ángulo `θ`, se le impone `tan(θ/2) = kᵢ·s`, con `s` igual
   para todos. En los vértices de cuatro pliegues que pliegan planos esa ley es exacta: es la que se usa para
   plegar Miuras. En el resto se buscan las `kᵢ` que mejor cierran todos los vértices a la vez.
2. **Cada momento se calcula aparte.** Con los ángulos se orientan las caras, y las posiciones salen de un ajuste por
   mínimos cuadrados. La matriz es la misma en todos los fotogramas: se factoriza una vez y se reparten los fotogramas
   entre los núcleos.
3. **Se cose en el tiempo.** Si el papel tiene que flexionar (una grulla), dos momentos vecinos pueden caer en
   posturas distintas y se vería un salto. Se detecta y se corrige mirando la película entera.
4. **El final es exacto.** El último fotograma es la figura certificada, con sus capas.

### Y la física

Sigue estando, pero ya no se espera por ella:

- Si el movimiento rápido estira el papel **un 1 % o menos**, es el definitivo.
- Si lo estira más y el patrón tiene hasta 800 caras, se enseña ya y la física lo afina en segundo plano. Solo lo
  sustituye si termina y estira menos. Se puede cancelar, y se queda el rápido.
- Con más de 800 caras no se intenta afinar.

El movimiento rápido se guarda en disco en cuanto se ve: si se sale o se cancela mientras la física afina, al volver se
lee de ahí, con un botón «Afinar el movimiento».

En los dos casos se dice cuánto se estira y dónde se cruza el papel. Un cruce en el camino se avisa; en la figura
final no puede haberlo.

## Medidas

Compilación optimizada, un patrón cada vez, mediana de tres a seis repeticiones. «Física» es lo que se hacía antes, con el mismo
ejecutable y en el mismo rato. El equipo tenía otros programas abiertos: con carga, los tiempos llegan a
multiplicarse por cuatro.

| Patrón | Caras | Figura plana | 3D rápido | 3D con física | Estirado (rápido) |
|---|---|---|---|---|---|
| Pliegues cruzados 4 × 3 | 63 | 0,02 s | 0,10 s | 32 s | 0,2 % |
| Pliegues cruzados 24 × 12 | 1.225 | 0,33 s | 0,19 s | — | 0,2 % |
| Pliegues cruzados 92 × 24 | 9.065 | 1,9 s | 0,95 s | — | 0,2 % |
| Ryujin, zona de prueba | 37 | 0,01 s | 0,01 s | más de 20 s | 0,2 % |
| Ryujin, centro | 101 | 0,07 s | 0,24 s | — | 10,9 % |
| Ryujin, columna | 400 | 0,25 s | 0,74 s | — | 6,3 % |
| Ryujin, tronco y pata | 438 | 0,46 s | 0,90 s | más de 35 s (etapa 1 de 16) | 6,0 % |

«—» es que no se midió. En las tres zonas mayores del Ryujin **el papel se cruza consigo mismo en parte del camino**: en
el tronco, en el 44 % de los fotogramas. La figura final sí está libre de cruces.

También se aceleró la importación: 92 × 24 pasó de 1,74 s a 0,03 s. Partía cada línea comparándola con todas las demás, y
ahora solo con las cercanas.

Para repetirlo: `cargo run --release -p figure-protocol --example medir_3d -- pliegues:24x12 --rapida` (`--pista` para
la física).

## El Ryujin 3.5

El PDF que circula **no trae líneas**: es una imagen de 834 × 833 puntos. Una unidad de la rejilla de 96 mide 8,6
puntos, y las bandas de escamas quedan por debajo de un punto. Esa parte no se puede leer, ni a mano.

Lo legible se transcribió eligiendo, en cada nudo, la combinación de pliegues que mejor explica los puntos de la imagen
**entre las que pliegan planas**. Es un programa entero: los errores de lectura se corrigen solos porque un pliegue
mal leído deja un nudo que no cierra. En la zona mayor (un cuarto del papel, 438 caras) corrigió 39 tramos de 5.315.
Con una zona mayor, el resolvedor no dio con ninguna solución en 13 minutos; tampoco salen la cabeza ni las garras.

Además, el dibujo del PDF no pliega plano tal cual: hay nudos de tres pliegues en (47, 41) y (47, 55), y para cerrarlos
se añadió un pliegue en `x = 47`. Encaja con lo que cuenta
[Mu-Tsun Tsai](https://origami.abstreamace.com/2021/10/13/fold-a-full-ryujin-3-5-with-orihime-algorithm/): el Ryujin
entero lo plegó en plano a partir de un archivo de aficionados con pliegues añadidos para que pliegue. Pasó de 44
minutos a unos 5 al mejorar el programa, y su última marca es de 65 segundos. Con ese archivo se podría probar aquí el
modelo completo.

El patrón es ajeno: las transcripciones no están en el repositorio.

## Qué se ha mirado en Oriedita

[Oriedita](https://github.com/oriedita/oriedita) (licencia MIT) es la referencia de la comunidad para dibujar y
plegar en plano. No calcula el movimiento, así que no sirve para acelerarlo.

| Idea | Decisión |
|---|---|
| Orden de capas por intercambio y cierre transitivo | No hace falta: el nuestro no es el cuello |
| Las dos caras, a dos colores | Hecho, con zoom a la vez en las dos, sombreado por capas y sin recalcular nada |
| Decir qué capa va delante cuando hay varias soluciones | **Lo siguiente que más aporta**, para usuarios y agentes |
| Completar un nudo para que pliegue plano | Ya está, para todo el patrón (`suggest_fixes`) |
| Bases de catálogo (pájaro, pez, rana) | No: va contra «sin recetas» |

## Lo que queda

1. **Leer patrones de imagen con el método del Ryujin.** El importador mira cada tramo por su cuenta; elegir nudo a
   nudo entre lo que pliega corregiría las lecturas dudosas. Haría falta un resolvedor en Rust.
2. **Elegir el orden de capas** pulsando en la vista de las dos caras.
3. **Menos estirado en las figuras que flexionan.** El rápido llega al 11 % en la grulla, y la física al 4 %.
