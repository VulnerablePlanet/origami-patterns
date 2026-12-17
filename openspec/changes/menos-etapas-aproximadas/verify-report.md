# Verificación: rescate con caras rígidas (Mf)

**Cambio**: menos-etapas-aproximadas · **Rama**: `feat/rescate-caras-rigidas` · **Fecha**: 2026-12-16

## Pruebas

| Prueba | ROJO observado | VERDE |
|---|---|---|
| `el_veredicto_del_rescate_certifica_compite_o_vuelve_a_la_interpolacion` (engine, unidad) | E0432: `rescue_verdict` no existe | sí |
| `las_caras_rigidas_son_solo_del_rescate` (engine, unidad) | E0432: `rescue_params` no existe | sí |
| `las_cotas_del_muelle_del_rescate_dependen_del_tamano_de_la_malla` (engine, unidad) | E0432: `rescue_steps` no existe | sí |
| `el_rescate_que_no_certifica_compite_con_la_interpolacion` (figure-protocol) | E0599: `with_test_rescue_compete` no existe | sí. MUTACIÓN: con `r.strain >= a.strain` en vez de `<=`, FALLA |
| `el_rescate_es_determinista_con_cualquier_numero_de_hilos` (figure-protocol) | no se observó (se escribió junto al interruptor) | sí |
| `la_marcha_normal_sale_igual_con_el_rescate_y_sin_el` (figure-protocol) | no aplica: es una guarda (Miura y waterbomb 3 no pasan por el rescate) | sí |

Sonda medida, no versionada: en los patrones pequeños el rescate CERTIFICA siempre. Son las 3 etapas de Miura de 3 etapas y las 6 primeras del waterbomb 3 forzadas, todas sin tramo aproximado. Por eso la prueba de las dos ramas de la competición necesita el interruptor `with_test_rescue_compete`.

Ninguna prueba ni huella existente cambió. Fuera del cambio falla `update_check::instances::tests::el_adaptador_real_no_ve_otras_instancias_desde_el_ejecutable_de_prueba`: cuenta procesos `origami-patterns.exe` y en la máquina había uno abierto. No toca nada del rescate.

## Banco

Mismo equipo Windows, en serie, un proceso por patrón. «Base» es el binario del banco en `54255db` (la v0.2.0 más los documentos). «Mf» es esta rama. Las dos llevan un parche LOCAL del banco, no versionado, que vuelca la pista (`SPIKE_VOLCADO`) para medir el curvado y el traspaso con la barra de la base. El motor es el de la rama.

- **Traspaso, criterio**: % de barra del propio método, como hoy.
- **Traspaso, barra base**: informativo, NO aprobado como criterio. Es el traspaso de cada etapa pesado con la longitud de barra que esa etapa tiene en la base.
- **Curvado**: p90 del ángulo entre triángulos de la misma cara en la peor etapa que la base deja aproximada.

| Patrón | Aprox. % | Etapas cert. | Estirado p99 | Traspaso % barra (criterio) | Traspaso, barra base | Curvado ° | Unidades |
|---|---:|---:|---:|---:|---:|---:|---:|
| 3x3_FC | 42,9 → **33,4** | 8/9 → 8/9 | 0,144 → **0,019** | 18,1 → 14,6 | 18,7 | 1,0 → 3,4 | 53 674 → 49 575 |
| 4x4_SC | 50,1 → **47,9** | 4/5 → 4/5 | 0,246 → **0,011** | 83,3 → 83,6 | 82,9 | 1,7 → 6,2 | 88 601 → 87 645 |
| GenericMan16 | 30,5 → 30,8 | 3/4 → 3/4 | 0,441 → **0,006** | 25,0 → **8,1** | 8,0 | 3,4 → 4,8 | 72 073 → 150 308 |
| Bookman | 100 → **83,0** | 0/6 → **3/6** | 0,394 → **0,022** | 79,4 → 94,5 | 94,2 | 2,7 → 4,0 | 170 328 → 575 145 |
| 5x5_FC | 63,0 → **51,3** | 6/9 → **8/9** | 0,324 → **0,017** | 56,3 → 73,2 | 64,9 | 1,9 → 7,5 | 273 854 → 494 665 |
| 6x6_SC | 82,9 → **65,2** | 4/7 → **6/7** | 0,255 → **0,037** | 69,3 → 79,0 | 75,4 | 2,5 → 6,9 | 113 943 → 408 423 |
| Dragón | 100 → **74,0** | 0/3 → **2/3** | 0,400 → **0,093** | 95,5 → 96,6 | 96,4 | 2,3 → 6,7 | 81 623 → 871 465 |
| Grulla (control) | 0 → 0 | 9/9 | 0 → 0 | 61,2 → 61,2 | — | — | 267 058 → 267 058 |
| 3x3_SC (control) | 0 → 0 | 9/9 | 0 → 0 | 30,1 → 30,1 | — | — | 83 378 → 83 378 |

**Controles**: la grulla y el 3x3_SC salen IDÉNTICOS bit a bit. Son los mismos fotogramas volcados (`.f32` y `.json`) y las mismas unidades.

**Base**: coincide con la base de la investigación (partes H e I) en todas las columnas.

**Mf**: coincide con la prueba corta en todas las columnas MENOS las unidades. Producción gasta 1 400–12 000 unidades más por patrón y el 5x5 66 900 más (494 665 frente a 427 791). Hay un único rescate candidato por patrón, y producción genera la interpolación para compararla con él (se cuenta su coste, `a.units`); la prueba corta comparaba sin contar ese coste. Es una hipótesis consistente con los datos: la diferencia solo aparece en los patrones con candidato y cuadra con un candidato por patrón. No se ha medido el coste de esa interpolación por separado.

**El tope propio del rescate (400 000) no saltó en ningún patrón.** El rescate más caro, el del dragón, cabe en él. El tope de la pista (1,5 M) tampoco saltó: el máximo es el dragón, con 871 465.

## Objetivos del banco (objetivos, no barreras)

| Objetivo | Antes | Con Mf |
|---|---|---|
| Estirado p99 ≤ 0,10 | incumplido en los 7 | **cumplido en los 7** (el dragón, justo: 0,093) |
| Aproximado ≤ 25 % | incumplido en los 7 | sigue incumplido en los 7 (33–83 %) |
| Tiempo ≤ 120 s (pista, máquina libre) | cumplido en los 7 (12–110 s) | **cumplido en los 7** (21–107 s), ver «Reloj» |
| Traspaso | pendiente: sin línea base en los criterios | igual |

### Lo que sigue sin cumplirse: causa y soluciones evaluadas

- **Aproximado > 25 %.**
  - Causa medida: lo que queda aproximado es el COLAPSO de cada patrón. Es la etapa 1 en todos, y el rescate lo lleva al hito estirando de 0,006 a 0,093, por encima del 5e-3 que certifica un movimiento físico (partes H4 e I5).
  - Ya evaluado: P (posturas intermedias reales) certifica las invertidas pero no los colapsos, y cuesta de 2 a 27 veces más (H7). El calendario por profundidad (b) solo vale en GM16. Subir los topes solo rescata invertidas pequeñas.
  - Sin evaluar todavía: reabrir C1 (el corte temprano). Sin corte, 3x3_FC y 4x4 llegan certificados por la marcha normal (17 210 y 83 737 u, parte I6). Falta el criterio que los separe de GM16 y Bookman.
- **Traspaso.**
  - Con la barra del método sube en 5 de 7: 4x4 +0,3, dragón +1,1, 6x6 +9,7, Bookman +15,1 y 5x5 +16,9. Baja en GM16 (−16,9) y 3x3_FC (−3,5).
  - Con la barra de la base (no aprobada) sube en 5 de 7: 3x3_FC +0,6, dragón +0,9, 6x6 +6,1, 5x5 +8,6 y Bookman +14,8. Baja en 4x4 (−0,4) y GM16 (−17,0).
  - Causa (H7): ningún método del motor sabe de capas, y lo que cruza depende de un camino caótico. Las invertidas se cruzan con cualquier método; al certificarse salen de la parte aproximada y siguen cruzándose.
  - El aviso de traspaso de los tramos aproximados se mantiene. Las etapas certificadas se marcan como cualquier etapa física.
- **Curvado** (no es objetivo del banco). Sube de 1,0–3,4° a 3,4–7,5°. Es el precio de un movimiento físico frente a la interpolación rígida por caras, y es la cuarta parte que con M sin caras rígidas (H4, I5).

## Reloj

El reloj de la pista es MUY sensible a la carga de la máquina. La primera pasada corrió junto a compilaciones, la batería de pruebas y otros procesos, y dio de 2 a 5 veces más: 5x5 Mf 506 s y luego 107 s, dragón Mf 225 s y luego 88 s, con las MISMAS unidades y los mismos fotogramas bit a bit. La tabla da el menor reloj de las pasadas con la máquina libre. Las unidades son la comparación fiable.

| Patrón | Base (s) | Mf (s) | Unidades ×|
|---|---:|---:|---:|
| 3x3_FC | 14,0 | 50,7 (una sola pasada libre) | 0,92 |
| 4x4_SC | 25,2 | 21,5 | 0,99 |
| GenericMan16 | 12,4 | 22,9 | 2,1 |
| Bookman | 20,2 | 44,4 | 3,4 |
| 5x5_FC | 109,7 | 107,4 | 1,8 |
| 6x6_SC | 15,3 | 41,1 | 3,6 |
| Dragón | 21,0 | 88,4 | 10,7 |

Todos bajo los 120 s del objetivo. El dragón es el que más sube (×4,2 de reloj, ×10,7 de unidades): su rescate con las cotas `d6s2` cuesta 234 000–303 000 unidades por etapa. El 3x3_FC tarda más con MENOS unidades; no se ha investigado, y es una sola pasada.

## Riesgos

- `RESCUE_COARSE_NODES` (2 000) sale de un solo patrón por encima (el dragón).
- La física no es portable entre plataformas: las cifras son de una máquina Windows.
- Cancelación: el rescate avanza por pasos de Gauss-Newton dentro de las rondas, así que cancelar funciona como hoy. La interpolación que compite con él se genera en `approximate()`, el mismo sitio que hoy. El `keep_going` del trabajo de cancelación lo hereda si se lo pasa a `approx::generate` en esa llamada.
