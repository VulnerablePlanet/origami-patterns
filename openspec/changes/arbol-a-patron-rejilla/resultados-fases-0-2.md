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
