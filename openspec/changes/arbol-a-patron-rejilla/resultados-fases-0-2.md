# Resultados de las fases 0 a 2

Medido el 2026-12-22 en Windows, motor optimizado, 8 árboles a la vez en 16 núcleos lógicos. El banco B se generó antes de escribir el algoritmo y se midió por primera vez con el algoritmo ya terminado; no se ajustó nada después.

| # | Criterio | Camino actual | Rejilla | Objetivo |
|---|---|---|---|---|
| 1 | Árboles con nombre | 2 de 9 | **9 de 9** | 9 de 9 |
| 2 | Banco A | 5 de 69 | **69 de 69** | ≥ 66 |
| 3 | Banco B, hasta 10 puntas | 16 de 116 | **116 de 116** | ≥ 90 % |
| 4 | Banco B, 11 a 16 puntas | 0 de 84 | **84 de 84** | ≥ 60 % |
| 5 | Entregados sin certificado | – | **0 de 269** | 0 |
| 7 | Papel perdido frente a círculos, hasta 10 puntas | – | mediana 13 %, peor 35 % (**no cumple**) | mediana ≤ 6 %, peor ≤ 20 % |
| 7 | Lo mismo, 11 a 16 puntas | – | mediana 18 %, peor 36 % (**no cumple**) | |
| 8 | Tiempo hasta 10 puntas (banco B) | – | **mediana 0,11 s, p95 1,1 s**, cancelable | ≤ 1 s, ≤ 20 s |
| 8 | Tiempo, 11 a 16 puntas | – | mediana 2,8 s, p95 8,1 s | |
| 10 | Puntas separables | – | **269 de 269** | 100 % |

Pendientes de la fase 4: 6 (los bancos solo tienen longitudes enteras, así que no lo ponen a prueba) y 11. El 9 lo fija una prueba con la huella de dos patrones; falta que el CI la pase en Linux, y en web no se ha ejecutado.

«Certificado» es doble: las cuatro condiciones de `layers` comprobadas sobre el resultado con código distinto del de la búsqueda, y además Kawasaki, Maekawa, plegado local y el resolvedor de capas general del motor, que solo ve el patrón.

## Qué se descubrió

**Exigir puntas separables cambia el problema.** Sin exigirlo, el solucionador nuevo resuelve 65 de 69 con UNA colocación; exigiéndolo sobre esas mismas colocaciones salen 40, y en los otros 29 queda demostrado que las probadas no tienen solución.

**La causa es topológica.** Si unas puntas rodean por completo a otra o a un hueco, el contacto que cierra el anillo tiene que abrazar a todas las demás. Ocho puntas iguales en un cuadrado de 4×4 son el ejemplo mínimo, fijado en una prueba; en 6×6, con el anillo abierto, sale.

**La solución es colocar las puntas por el borde, en el orden del contorno del árbol.** En el borde sin ese orden, 59 de 69; con él, 69 de 69. Es lo que cuesta papel.

**No se usa `mv_assign`**, como preveía la propuesta: no sabe de puntas separables, y agotaba el tiempo en los árboles grandes. El orden de capas de esta construcción tiene mucha estructura: casi todo son igualdades entre variables, y al fundirlas el solucionador SAT que ya usa el motor apenas trabaja.

## Límites

- **Papel (criterio 7).** Es el precio de separar las puntas. La comparación no es del todo justa, porque un empaquetado de círculos no garantiza que las puntas se separen, pero el objetivo está sin cumplir. Vías para la fase 4: afinar la colocación por el borde y admitir puntas interiores cuando no cierran un anillo.
- **Puntas interiores.** Quien quiera una punta en el centro del papel, rodeada de otras, no la obtendrá separable por este camino.
- **Movimiento.** Ninguno de los 19 patrones comprobados pasa la etapa RÍGIDA de `validate`: 0 grados de libertad. Los del camino actual tampoco pasan, aunque conservan entre 3 y 12. El editor los plegará por física, de forma aproximada. El criterio 5 se ha medido, por tanto, sobre las etapas de plegado plano, no sobre la rígida.
- **No se ha plegado ninguno en papel ni se ha visto en la aplicación.**

# Después: papel, longitudes a ojo y conexión al editor

Mismo día, con las ramas unidas. El banco B se volvió a medir una vez terminado el ajuste, que se hizo solo con el A.

## Papel (criterio 7)

| | Antes | Ahora | Objetivo |
|---|---|---|---|
| Banco A | mediana 13,0 %, peor 34,9 % | mediana 8,7 %, peor 29,3 % | 6 % y 20 % |
| Banco B, hasta 10 puntas | mediana 13,4 %, peor 29,9 % | mediana 11,1 %, peor 29,3 % | 6 % y 20 % |
| Banco B, 11 a 16 puntas | mediana 18,3 %, peor 36,1 % | mediana 16,8 %, peor 36,1 % | |

Mejoró dejando que algunas puntas del borde entren en el papel. **Sigue sin cumplir**, y buscar más ya no ayuda (medido hasta 40 veces más intentos). Lo que queda viene de:

- **La rejilla.** Sin exigir puntas separables, la colocación más pequeña encontrada pierde ya un 3,4 % de mediana y un 29 % en el peor caso. En una estrella de 5 el 29 % es geometría pura: en diagonal, la distancia de rejilla vale menos que la real. Solo lo recuperarían los estiramientos de Pitágoras, fuera del alcance.
- **El tamaño entero.** Una unidad más de lado cuesta un 8 % de mediana.
- **Separar las puntas.** El resto, sobre todo con más de 10.

Por tanto, el objetivo «peor ≤ 20 %» no es alcanzable con rejilla recta.

Tiempos con la búsqueda más larga: hasta 10 puntas, mediana 0,11 s y p95 4,1 s (B); de 11 a 16, 4,4 s y 8,6 s. Siguen siendo 269 de 269 con el certificado independiente.

## Longitudes a ojo (criterio 6)

Los bancos solo tenían longitudes enteras. Con longitudes al azar entre 1 y 4, exigir un 5 % de error daba rejillas de 50×50 y 700 caras, y 15 de los 69 árboles no acababan en 25 s. Ahora el 5 % se exige mientras el árbol no pase de 24 unidades de punta a punta; más allá se toma la aproximación con menos error. Resultado: 69 de 69, error mediano del 6,5 %, peor del 16 %, y el editor dice cuánto. Con «Ajustar a medidas exactas», activado de fábrica, las ramas dibujadas salen enteras y el error es cero.

## Editor

«Generar patrón 2D» usa este camino para cualquier árbol, en segundo plano y con «Cancelar»; en la web, un paso por fotograma. Las seis plantillas dan un documento que pliega plano, con longitudes exactas y los vértices sobre la rejilla. El diálogo «Diseñar por empaquetado» sigue con los círculos. Falta la prueba a mano en la aplicación y conectar la herramienta MCP, que está en otra rama.

## Plegado 3D

`figure-protocol/tests/grid_design_track_test.rs`, cinco patrones:

| | Figura con capas | Animación | Cálculo de la animación |
|---|---|---|---|
| Estrella 4, estrella 5, pájaro | sí, al instante | completa, aproximada | 6 a 26 s |
| Insecto | sí, 0,8 s | completa, aproximada; casi todo el movimiento atraviesa papel | 173 s |
| Cuadrúpedo | sí, al instante | **solo el tramo final (del 75 % al 100 %)** | 77 s |

La figura final es fiable; el movimiento, no. Es el problema que ya trata el cambio `menos-etapas-aproximadas`.

### Arreglado el mismo día: la barra llega siempre

Dos defectos del motor, no del patrón:

- **Un tramo aproximado que saltaba se tiraba con todo lo anterior.** Ahora se conserva y el salto se cubre con un puente al armar la pista, como ya se hacía entre etapas.
- **Un movimiento físico que llegaba bien se descartaba por estirar más del 10 %**, y se cambiaba por una interpolación peor. En el cuadrúpedo, 10,3 % frente a 35 % con saltos. Ahora compite siempre y gana el que menos estira. Además, la interpolación ya no se calcula entera si una muestra de 24 pasos estira más.

Medido con el medidor de la prueba (perfil dev, seis patrones a la vez, límite de 240 s), con el primer arreglo ya puesto y luego con los dos:

| | Primer arreglo | Los dos |
|---|---|---|
| Llegan al 100 % | 11 de 14 (3 cortados por tiempo) | 16 de 16 |
| Cuadrúpedo: estirado | 35 % | 10 % |
| Cuadrúpedo: tiempo | 178 s | 40 s |
| Estrella 5 | 20 s | 8 s |
| Pájaro | 51 s | 26 s |

En la primera columna, los otros 2 no llegaron a medirse.

Lo que sigue pendiente, sobre los 16:

- **Entre el 45 % y el 100 % de la barra es aproximado.** 15 de los 16 estiran un 10 % o menos; el insecto, un 17 %.
- **El papel se atraviesa en 14 de los 16**, y en la mayoría durante casi todo el movimiento. Se libran las estrellas de 4 y 5.
- **Causa:** el patrón se pliega como uno o pocos colapsos con casi todos los pliegues a la vez, y el resolvedor no sabe de capas.
- **Por probar:** usar el plegado que la rejilla ya conoce (acordeón y orden de capas) para dar posturas intermedias.

Los patrones de la comunidad (dragón, GenericMan16, Bookman) NO se han vuelto a medir: sus archivos no están en este equipo. El cambio solo puede afectar a un rescate que estire más del 10 %, y en la última medición ninguno de los aceptados pasaba del 9,3 %.

### Prueba corta: que el papel se atraviese menos (2026-12-22)

**Ninguna variante lo consigue.** Código en la rama `spike/pista-rejilla`, sin fusionar. Fotogramas con papel atravesado:

| Variante | Estrella 5 | Pájaro | Cuadrúpedo |
|---|---|---|---|
| Hoy | 0/88 | 21/214 | 120/311 |
| Sin corte temprano | 0/88 | 376/604 | 265/627 |
| Sin corte, capas exteriores primero al abrir | 0/88 | 266/434 | 571/922 |
| Sin corte, orden inverso | 257/292 | 21/214 | 120/311 |
| Contacto que recuerda el lado de cada capa (la rigidez más suave) | 110/178 | 126/168 | 116/295 |
| Rescatar solo la etapa que falla, sin fusionar | 607/1028 | 522/997 | 382/567 |
| Un único movimiento directo | 0/88 | 21/214 | 202/239 |

- **Un movimiento físico «certificado» no atraviesa menos.** Sin el corte, el pájaro y el cuadrúpedo salen con un 0 % aproximado y cruzan más. «Aproximado» mide estirado, no cruces.
- **Más posturas planas intermedias, más cruces** en estos tres.
- **Movimiento directo en los 16 patrones:** media de fotogramas con cruces del 63 % al 64 % (4 mejoran, 4 empeoran, 8 igual), y el tiempo total baja de 1.025 a 311 s. No reduce cruces, pero es unas 3 veces más rápido. A cambio, toda la barra queda marcada como aproximada.
- **Sin probar:** posturas intermedias NO planas construidas desde `Folding`. Lo probado aquí son los hitos planos que ya encuentra el motor y el orden de capas de la figura.

# Simetría (criterio 11, 2026-12-22)

**63 de 63 árboles simétricos dan un patrón simétrico** (20 del banco A y 43 del B), montes y valles incluidos, y todos pasan el certificado independiente. El objetivo era el 80 %.

- **Qué cuenta como simétrico.** Que los nodos del eje formen una sola columna. Otros 166 árboles de los bancos tienen alguna rama repetida, pero obligarían a varias ramas distintas a ir sobre el eje y no se cuentan: salen por el camino libre. Una figura DIBUJADA simétrica cumple siempre la condición, porque dos ramas en el eje saliendo hacia el mismo lado se montarían.
- **Cómo.** Puntas en espejo respecto a la vertical central o la diagonal, y la pila de capas invertida al reflejarla (`grid_design::symmetry`). Son igualdades: se funden antes de buscar.
- **Papel** (B): de media un 1 % más de lado que sin simetría; mejora en 11 y empeora en 12 de 43. En el banco A el dragón baja de 20 a 18 y la estrella de 8 sin dibujar sube de 4 a 6.
- **Tiempo** (B, de 11 a 16 puntas): p95 de 10 a 14 s, peor de 14 a 24 s.
- **De paso**: el reparto compacto ya no se prueba si gasta más papel que el del borde. Sin simetría, mejora 7 de 200 y no empeora ninguno.
- **Editor**: casilla «Patrón simétrico», activada. Usa las parejas del dibujo; si el dibujo no es simétrico, las que encuentre. Si no lo consigue, da uno asimétrico y lo dice. Las seis plantillas salen simétricas.
- **3D**: 15 de los 16 patrones completan la barra dentro de los 240 s del medidor; el insecto, aparte, en 235 s. El cuadrúpedo y el pájaro pasan a 0 % aproximado, pero atraviesan más papel (216/339 y 198/394 fotogramas). El insecto empeora: estira un 33 % (antes 17 %).
