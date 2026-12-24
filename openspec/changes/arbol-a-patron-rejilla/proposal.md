# Propuesta: del árbol al patrón 2D por plegado en rejilla

**Cambio**: arbol-a-patron-rejilla
**Estado**: APROBADA el 2026-12-22. Fases 0 a 2 hechas: ver `resultados-fases-0-2.md`.
**Respaldo**: `investigacion.md` (literatura, mediciones y lo que no se pudo comprobar); `prototipo.rs.txt` (código desechable que produjo las cifras).

## Problema

`engine::design::design_from_tree` convierte un árbol en patrón por empaquetado de círculos y molécula universal. Medido con 69 árboles (9 con nombre y 60 al azar, de 3 a 10 puntas): **resuelve 5**. Fallan el pájaro, el cuadrúpedo, el insecto y el dragón.

No es un fallo suelto. Cada región del papel se rellena por separado y luego hay que hacer coincidir los bordes; los fallos salen de ahí (regiones no convexas, bisagras que no casan, vértices de grado impar). Las fases 8.10 a 8.18 fueron cerrando causas una a una y siempre apareció otra.

## Propuesta

Un segundo camino, `engine::grid_design`, que trabaja en rejilla y **define el plegado de todo el papel a la vez**, sin regiones que pegar:

1. **Longitudes enteras.** Se redondean las del árbol a unidades de rejilla y se informa del error.
2. **Colocación.** Cada punta va a un nodo de la rejilla, con `max(|dx|,|dy|)` entre dos puntas mayor o igual que su distancia en el árbol. Se busca la rejilla N×N más pequeña.
3. **Plegado.** Para cada punto `p` del papel, `g(p) = max_i (d_i − ‖p − a_i‖∞)`, donde `a_i` es la punta `i` y `d_i` su distancia a la raíz; la coordenada perpendicular va en zigzag de media unidad. Los pliegues son las líneas donde esa función cambia de fórmula, siempre a 0°, 45° o 90°.
4. **Montes, valles y capas.** Los calcula `engine::mv_assign`, que ya existe. Si agota su tope, se prueba otra colocación.
5. **Certificado.** Nada se entrega sin pasar `validate` y tener un orden de capas. Si no se consigue, error con causa, como hoy.

El camino actual se conserva hasta que el nuevo lo iguale o supere en todos los casos que hoy salen.

## Prueba previa

| Camino | Geometría válida | Patrón completo |
|---|---|---|
| Actual | – | 5 de 69 |
| Rejilla, una colocación | 69 de 69 | 42 de 69 |
| Rejilla, tope de búsqueda 50 veces mayor | – | 42 de 60 (ningún caso nuevo) |
| **Rejilla, probando otras colocaciones, 25 s** | 69 de 69 | **65 de 69** |

«Patrón completo» incluye orden de capas global. Los 4 que faltan (dragón y tres de 9 y 10 puntas) agotan el tiempo; en ninguno se demostró que no haya solución.

## Criterios de aceptación

Son objetivos, no barreras: si uno no se alcanza, se investiga la causa antes de decidir. Dos bancos fijos en el repositorio: **A**, los 69 árboles medidos; **B**, 200 árboles nuevos de 3 a 16 puntas, generados con otra semilla y que no se usan para ajustar nada.

| # | Criterio | Hoy | Objetivo |
|---|---|---|---|
| 1 | Árboles con nombre resueltos | 2 de 9 | 9 de 9 |
| 2 | Banco A resuelto | 5 de 69 | ≥ 66 de 69 |
| 3 | Banco B, hasta 10 puntas | sin medir | ≥ 90 % |
| 4 | Banco B, de 11 a 16 puntas | sin medir | ≥ 60 % |
| 5 | Patrones entregados que no pasan `validate` o sin orden de capas | 0 | **0, sin excepción** |
| 6 | Longitud de cada punta frente a la pedida | sin medir | error ≤ 5 %, mostrado al usuario |
| 7 | Papel: longitud perdida frente al empaquetado de círculos actual | mediana 6 %, peor 41 % | mediana ≤ 6 %, peor ≤ 20 % |
| 8 | Tiempo hasta 10 puntas, motor optimizado | sin medir por percentiles | mediana ≤ 1 s, percentil 95 ≤ 20 s, cancelable |
| 9 | Misma entrada y semilla | – | mismo patrón en Windows, Linux y web |
| 10 | Puntas separables: ninguna queda atrapada entre capas de otra | sin medir | 100 % de los entregados |
| 11 | Simetría: árbol simétrico, patrón simétrico | no existe | ≥ 80 % de los árboles simétricos de A y B |

## Fases

| Fase | Contenido | Puerta de salida |
|---|---|---|
| 0 | Bancos A y B, medidor y línea base | cifras de «hoy» completas |
| 1 | Colocación en rejilla y plegado, en `engine` | geometría válida en el 100 % de A y B |
| 2 | Montes, valles y capas con reintentos; comprobador de puntas separables | criterios 1, 2, 3, 5, 8 y 10 |
| 3 | Escala: orden de capas construido desde la estructura, no buscado | criterio 4 y el dragón |
| 4 | Simetría, menos papel perdido, longitudes no enteras | criterios 6, 7 y 11 |
| 5 | Editor y herramienta MCP `design_from_tree` por el camino nuevo | prueba en la aplicación real |

La fase 2 decide si se sigue: si el criterio 10 falla de forma general, los patrones pliegan pero no sirven como base, y habría que replantear el paso 4.

## Alternativas

| Opción | A favor | En contra |
|---|---|---|
| **Rejilla con plegado global** (propuesta) | 65 de 69 ya medidos; sin regiones que pegar; coordenadas exactas | más pliegues; puntas de media unidad de ancho; gasta algo más de papel |
| Reparar círculos y molécula | aprovecha lo hecho; menos pliegues | 5 de 69 tras nueve fases; añadir círculos hasta dejar solo triángulos y cuadriláteros (Tsai, 2026) resuelve la forma de las regiones, no el pegado |
| Ríos y rectángulos, como COrigami | publicado y probado a gran escala | sus autores dicen que no escala a topologías complejas; empaquetado 55 % y resolución 79 % |
| Integrar Box Pleating Studio (MIT) | maduro, con estiramientos de Pitágoras | no asigna montes y valles; su propio manual dice que lo exportado no es plano-plegable; TypeScript y C++ |

## Fuera de alcance

Estiramientos de Pitágoras, cambios de nivel, papel no cuadrado, dar forma a la figura, chat e imagen a árbol. La secuencia de plegado 3D usa lo que ya hay; no se promete que estos patrones se animen sin tramos aproximados.

## Riesgos

- **Puntas atrapadas (criterio 10).** El riesgo principal: el orden de capas encontrado es válido, pero no se ha comprobado que deje mover cada punta por separado.
- **Coste de las capas.** Es NP-duro en general y ya limita a partir de 9 o 10 puntas. La fase 3 existe por esto.
- **Densidad.** El dragón sale en rejilla de 36×36 con 494 trazos: correcto, pero difícil de plegar a mano.
- **Banco B.** Sus objetivos se fijan sin línea base. Si la fase 0 los desmiente, se revisan contigo.

**Crates afectados**: `engine` (nuevo módulo), `editor-core` (`generators.rs`), `client` (textos y selección), `agent-tools` cuando se fusione su rama. Todo en Rust puro, compatible con wasm32.
**Reversión**: el módulo es aditivo; basta con que `tree_design_from_sketch` vuelva a llamar al camino actual.
