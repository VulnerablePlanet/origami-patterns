# Investigación: qué implica convertir un árbol en un patrón 2D

Fecha: 2026-12-22. Las cifras propias son de un prototipo desechable en modo optimizado, 5 o 6 hilos.

## Factores técnicos

| Factor | Qué exige | Estado en el proyecto | Decisión propuesta |
|---|---|---|---|
| Métrica del árbol | dos puntas no pueden estar en el papel más cerca que en el árbol | `tree`, `packing` | igual, con distancia `max(|dx|,|dy|)` |
| Tramos interiores (cuerpo, cuello) | reservar su longitud entre grupos de puntas | contados en la distancia del árbol | igual; no se dibujan ríos aparte |
| Colocación óptima | NP-duro (Demaine, Fekete y Lang) | multiarranque continuo | búsqueda voraz con reintentos y semilla |
| Relleno del papel | todo el papel debe quedar plegado, también esquinas y sobrante | regiones y añadidos en borde y esquina | la función `g` cubre todo el papel |
| Paridad de la rejilla | los zigzags de zonas vecinas deben casar en las diagonales | no aplica | media unidad: con unidades enteras se rompe (medido) |
| Vértices interiores | Kawasaki, Maekawa y grado par | `validate` | salen de la construcción; se comprueban igual |
| Montes y valles | coherentes en todo el patrón | `mv_assign` | reutilizar |
| Orden de capas | sin atravesarse; NP-duro incluso en rejilla (Akitaya y otros) | `flat_layers` | reutilizar; construirlo desde la estructura en la fase 3 |
| Puntas separables | cada punta se mueve sin arrastrar otras | no se comprueba | comprobador nuevo |
| Precisión numérica | nodos repetidos crean pliegues de longitud ~0 | causa de fallos en 8.12 y 8.17 | coordenadas enteras y trazos partidos en los nodos |
| Ancho de las puntas, simetría, longitudes no enteras | calidad del modelo, no validez | no existe | fase 4 |

## Por qué cierra la geometría

`g` es el máximo de funciones que decrecen a ritmo 1 al alejarse de cada punta. En cada zona avanza a lo largo de un solo eje y el zigzag conserva la longitud en el otro, así que cada trozo de papel se mueve sin deformarse. En la frontera entre dos zonas ambas fórmulas deben coincidir; el prototipo lo comprueba en cada lado de cada celda y no hubo ni una discrepancia en los 69 árboles. Falta escribir la demostración general; es tarea de la fase 1.

## Mediciones

**Motor actual**: 5 de 69 (estrellas de 4 y 5 y tres al azar). La causa más repetida es la región no convexa; le siguen vértices de grado impar, bisagras que la molécula no puede servir y pliegues colgantes.

**Rejilla**:

- Primera versión: 15 de 69. Casi todos los fallos eran pliegues de longitud ~1e-11, porque el planarizador recalculaba cruces ya conocidos. Partiendo los trazos en los nodos: 42.
- Los 27 restantes se quedaban en el tope de búsqueda de `mv_assign`; ninguno dio contradicción.
- Tope de 400 a 20 000: ningún caso nuevo en 60 árboles; los 18 fallos agotan 25 s.
- Otras colocaciones: 65 de 69. De ellos, 42 al primer intento, 8 al segundo, 7 al tercero y 8 entre el cuarto y el sexto. En los que necesitaron reintento se comprobó el veredicto de `mv_assign`, no se repitió `validate`.
- Rejilla entera, sin medias unidades: 10 de 69, con discrepancias en las fronteras.
- Papel: longitud de punta con círculos dividida por la de rejilla: mínimo 0,90, mediana 1,06, máximo 1,41. Los valores por debajo de 1 indican además que la búsqueda actual de círculos no siempre halla la mejor escala.

El tiempo de colocar y dibujar fue de milisegundos; casi todo el coste está en las capas.

## Literatura

- **COrigami** (<https://arxiv.org/html/2606.26299v1>): caso publicado más cercano. Rectángulos y ríos en rejilla entera, montes y valles por búsqueda voraz. Pasa el 55,3 % en empaquetado y el 79,2 % en resolución. Dice de sus algoritmos: «do not scale to more complex topologies». TreeMaker obtuvo un 1,1 % en su prueba automática, cifra que ellos mismos consideran poco representativa. Sus apéndices se leyeron por resumen, no literalmente.
- **Tsai, «Triangles and quadrilaterals suffice»** (<https://arxiv.org/abs/2610.13986>, septiembre de 2026): añadiendo círculos, toda región se reduce a triángulos y cuadriláteros, sin exigir convexidad. Es la mejor vía si algún día se retoma el camino de círculos. En lo leído no trata montes, valles ni capas.
- **Box Pleating Studio** (<https://github.com/bp-studio/box-pleating-studio>, MIT): coloca y dibuja bisagras, crestas y pliegues paralelos al eje. Su manual advierte que lo exportado «strictly speaking, is not flat-foldable».
- **Demaine, Fekete y Lang** (<https://arxiv.org/abs/1008.1224>): colocar las puntas de forma óptima es NP-duro. Por eso se promete una buena solución y no la mejor.
- **Akitaya y otros, «Box Pleating is Hard»**: decidir si un patrón en rejilla pliega es NP-duro. Leído en la fase 5.7, no de nuevo.
- **Ori Studio** (GPL): no se copia código.

## Lo que no se pudo comprobar

- Lang y Demaine, «Facet ordering and crease assignment in uniaxial bases»: los enlaces probados dan 404. Según las notas de la fase 5.7, sus autores no demuestran que su orden cumpla todas las condiciones de capas. Es la lectura prioritaria antes de la fase 3.
- *Origami Design Secrets* (Lang) y los artículos de estiramientos de Pitágoras no se consultaron directamente.
- No se ha comprobado si las puntas quedan libres, ni se ha plegado ninguno de estos patrones en 3D o en papel.
