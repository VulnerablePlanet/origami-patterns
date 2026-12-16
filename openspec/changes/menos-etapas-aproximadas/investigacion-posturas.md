## H. Prueba corta: posturas intermedias reales

Fecha: 2026-12-15. Rama `spike/posturas-intermedias` (`4882ffc` trae la instrumentación de `spike/tope-por-etapa`; `23b8721` añade lo de esta parte). Nada va a producción. Una pasada por variante. La máquina tuvo de 2 a 5 bancos a la vez durante casi todo el lote: los segundos no se comparan, se comparan las **unidades**. Base y M son los volcados de la parte F (`m2/`), con las mismas unidades que entonces.

### H0. Resumen

1. **Una postura intermedia real existe cerca de cualquier fotograma de la interpolación**: relajando el modelo con un muelle blando hacia el fotograma (candidata P), los equilibrios estiran 0,004–0,012 (p99), frente a 0,14–0,44 de la interpolación. Lo que no da P es un **camino** mejor: el traspaso de la etapa sube en 4 de 6 colapsos y cuesta de 1,3 a 27 veces las unidades de la base. **P se descarta como producto.**
2. **La arruga viene de las bisagras de cara, que son tan blandas como las de pliegue** (`kf = kc = 1e-5`). Es un hallazgo no buscado: con `kf` ×100 el curvado de las caras baja en los 6 colapsos, con M y con P, y de forma monótona con `kf`. M con caras ×100 (candidata Mf) curva 3,4–7,5° frente a 8,5–35,3° de M, con las mismas unidades que M o menos. Esto **refuta** la conclusión de la parte G («ninguna variante barata del muelle quita la arruga»): G cambió el orden y F el contacto, pero nunca la rigidez de las caras.
3. **El traspaso no depende de la arruga.** Ni P ni Mf cumplen «traspaso ≤ línea base» en los 6. Mf lo cumple en GM16 (25,0 → 8,1), deja igual el 4x4 (83,3 → 83,6 por barra; 82,9 con la barra de la base) y lo empeora en Bookman, 5x5 y 6x6; en el 3x3_FC baja por barra (18,1 → 14,6) pero no con la barra de la base (18,7).
4. **La medida del traspaso por barra del patrón entero arrastra un sesgo** (el de E1, un nivel más arriba): las etapas invertidas se atraviesan en el 95–100 % de su tramo con **cualquier** método, también las certificadas por física; un método que alarga el colapso diluye esas etapas y «baja» el traspaso sin cruzar menos. Así salió la mejora de P en Bookman (79,4 → 76,1): dentro del colapso cruza más que la base (68 % frente a 64 %).
5. **La métrica de curvado de G estaba contaminada en Bookman** (y en cualquier patrón cuyos hitos intermedios pliegan algo dentro de una «cara» de la malla común): corregida aquí. Los números de G cambian (Bookman M 26,8° → 35,3°; base 4,6° → 2,7°), la conclusión de G no.

### H1. Qué es una postura intermedia real

Una configuración `x` de la malla de la etapa, a un avance parcial `s ∈ (0, 1)`, que:

1. **es casi isométrica al papel**: `strain_motion_p99(x, s) ≤ 5·10⁻³` (`APPROACH_STRAIN_MAX`, el mismo listón con que el banco certifica una etapa);
2. **tiene las caras planas**: el curvado (H3) de los pares de triángulos de una misma cara, planos en los dos hitos del tramo, es pequeño;
3. **la da el resolvedor**: es un equilibrio (`gmax ≤ gtol`) de la energía de siempre (barras, área, bisagras de pliegue y de cara con `θ*(s)`), como mucho con una «mano» externa (un muelle de posición) que la sujeta, y no un dibujo por interpolación de ángulos o de posiciones;
4. **no se atraviesa**. Ninguna marcha del motor tiene hoy energía de contacto (parte C): esto se **mide**, no se impone.

**Dónde se fabrican hoy los fotogramas de una etapa aproximada.**

- `StageJob::approximate` (`engine/src/fold_track/staged.rs`) llama a `approx::generate` (`approx.rs`): cada panel lleva su giro rígido (slerp) de `lo` a `hi`, cada nodo toma la media de sus paneles, 4 pasadas de proyección de largos (PBD) y un reajuste rígido por panel. No se resuelve ninguna energía; las caras rígidas no casan en las costuras y el papel estira un 14–44 % (p99).
- M (spike) entra por `StageJob::spring_rescue` → `StageJob::spring`: la marcha se sustituye por el muelle del acercamiento (`model.anchor`, rigidez de 10⁻⁸ a 10² en 21 escalones) hacia el hito de llegada. Sí resuelve, pero el único objetivo es el **final**.
- La marcha normal (`StageJob::march`) sí da equilibrios, pero con objetivos de ángulo `θ*(s)` lineales, y en los colapsos difíciles acaba en otro equilibrio (C3).

**Por qué no hay posturas reales ahí.** La interpolación no resuelve nada. La marcha resuelve, pero sus objetivos de ángulo no sacan el papel del equilibrio en que se queda (G3). M resuelve, pero tira de todos los nodos hacia el final a la vez. Y, medido aquí, en las tres el papel puede curvarse **dentro de una cara** igual de barato que por un pliegue: `Params::default()` pone `kf = kc = 1e-5` (`model.rs`). Una «postura real» tal como se ve en pantalla necesita las dos cosas: isometría y caras planas.

### H2. Candidatas

| Candidata | Supuestos | Coste esperado | Riesgo | Qué reutiliza | Estado |
|---|---|---|---|---|---|
| **P. Seguimiento de la interpolación** (continuación por posición) | Cerca de cada fotograma de la interpolación hay una postura isométrica; seguirla de `s = 1` a `s = 0` conserva el orden de la interpolación (que deja limpio el primer 20–40 % del colapso, E2) | Una relajación por fotograma clave (~1 % D de avance), varias decenas de pasos de Gauss-Newton cada una | La postura más cercana puede saltar de rama; el camino no sabe de capas | `approx::generate`, `Model.anchor`, `Relax`, el acercamiento final | **Hecha** (`SPIKE_POSTURAS=seguir`) |
| **Mf. M con caras rígidas** | La arruga de M viene de `kf = kc` | El de M (una constante) | Endurecer caras con isometría obliga a estirar o a plegar por los pliegues | Todo M | **Hecha** (`SPIKE_MUELLE_KF`) |
| NEB / cuerda entre los dos hitos | Un camino de mínima energía entre dos estados isométricos conocidos | Barridos × imágenes; en `physics.rs` (banda del afinado) 30 veces el coste del recorrido y no monótono (empeora antes de mejorar) | Alto en coste; la cuerda reposiciona interpolando y la CCD no puede frenarla (memoria «afinado NEB») | La banda de `physics::begin_refinement` (otro modelo, XPBD) o P como semilla | **No hecha**: P es su primera pasada (una cuerda de un barrido con muelle), y P ya sale 2–27 veces más cara que la base |
| Plegado rígido con objetivos parciales | Las caras rígidas bastan | Bajo (Cholesky disperso) | `bar_hinge_solve` exige 1 GDL; los 7 colapsos aproximados tienen ciclos de precedencia (tabla de C3): sin camino rígido monótono | `bar_hinge` | **Descartada por análisis** (no medida aquí) |
| Homotopía predictor-corrector en ángulos | Seguir `θ*(s)` lleva al hito | – | Es la marcha de hoy; acaba en otro equilibrio (C3) | – | **Descartada**: medida en B y C |

### H3. Cómo se mide

- Banco `sequence_bench_test` con `--profile ci`, corpus `corpus-3d/` (los hashes de la tabla A), `SPIKE_TOTAL_X=3` como M. Patrones de la puerta: 4x4 y Bookman; ampliación: GM16, 3x3_FC, 5x5, 6x6; controles: grulla y 3x3_SC.
- **P** (`SPIKE_POSTURAS=seguir`): solo en las etapas que hoy salen aproximadas. Se genera la interpolación de siempre. Fotograma clave cada vez que la interpolación se aleja 1·`dmax` (1 % D) del clave anterior (el temblor de fotograma a fotograma no cuenta). En cada clave, relajación de 20 pasos con el modelo de la etapa más un muelle `K = 10⁻³` hacia el fotograma (las barras van de 1 a 10³: mandan ellas). El predictor (desplazar el equilibrio anterior lo que se desplaza la interpolación) solo es punto de partida. Si el equilibrio se mueve más de `dmax`, el objetivo se parte (hasta 6 veces); si aun así salta, se dibuja el camino de la relajación. En `s = 0` el muelle se endurece hacia el hito (como el acercamiento) y se suelta. Si estira ≤ 5·10⁻³ y llega, la etapa queda **certificada**; si estira menos que la interpolación, aproximada con este movimiento; si no, la interpolación.
- **Mf** (`SPIKE_MUELLE_KF`): M de la parte D (`SPIKE_MUELLE_EN=rescate`, `SPIKE_MUELLE=0.1`) con `kf` multiplicado solo dentro del rescate.
- **Curvado de las caras (corregido)**: el de G1, pero solo con los pares de triángulos de una misma cara de la malla común que están planos (< 2°) **en los dos hitos del tramo**. En la malla común un pliegue que está plegado en un hito intermedio puede quedar dentro de una «cara»: los hitos planos y certificados de Bookman dan 440–1 088 pares de más de 10° (`hitos.py`). En el 4x4 no cambia nada (M 11,8° → 12,3°); en Bookman sí (M 26,8° → 35,3°, base 4,6° → 2,7°).
- **Traspaso**: el de la parte A (por barra). Además, (a) dentro de cada etapa (`etapas.py`) y (b) **con la barra de la base** (`ponderado.py`): la fracción de cada etapa con traspaso en la variante, pesada con la parte de barra que esa etapa ocupa en la base. Así un método que alarga su movimiento no cambia el peso de las demás etapas.
- Estirado p99, saltos y unidades, como en G.

### H4. Resultados

**Puerta (4x4 y Bookman), barrido de la rigidez de las caras.** `f` = multiplicador de `kf`.

| Patrón | Variante | Aprox. % | Etapas cert. | Estirado p99 | Traspaso % de barra | Traspaso con la barra de la base | Colapso: parte con traspaso | Curvado p90, colapso | Salto máx./mediana | Unidades |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 4x4 | base | 50,1 | 4/5 | 0,246 | 83,3 | 83,3 | 67 % | 1,7° | 28,3 | 88 601 |
| | M | 52,8 | 4/5 | 0,010 | 93,4 | 93,7 | 88 % | 12,3° | 2,1 | 84 229 |
| | Mf f=10 | 49,6 | 4/5 | 0,009 | 95,1 | 95,0 | 91 % | 9,2° | 2,1 | 84 677 |
| | **Mf f=100** | 47,9 | 4/5 | 0,011 | 83,6 | 82,9 | 66 % | **6,2°** | 1,4 | 84 852 |
| | Mf f=1000 | 50,4 | 4/5 | 0,024 | 86,5 | 86,6 | 74 % | 2,8° | 1,9 | 83 314 |
| | P f=1 | 69,1 | 4/5 | 0,006 | 84,0 | 88,3 | 77 % | 12,3° | 1,9 | 303 998 |
| | P f=10 | 63,5 | 4/5 | 0,009 | 94,1 | – | 91 % | 8,2° | 1,8 | 242 097 |
| | P f=50 | 59,5 | 4/5 | 0,009 | 88,0 | – | 80 % | 6,8° | 2,1 | 181 621 |
| | **P f=100** | 62,6 | 4/5 | 0,015 | 72,8 | 78,2 | 57 % | **5,6°** | 2,4 | 172 250 |
| | P f=200 | 62,1 | 4/5 | 0,009 | 77,9 | – | 65 % | 4,9° | 2,5 | 171 026 |
| | P f=10⁴ | 56,9 | 4/5 | 0,051 | 88,6 | – | 80 % | 1,7° | 2,3 | 146 459 |
| Bookman | base | 100 | 0/6 | 0,394 | 79,4 | 79,4 | 64 % | 2,7° | 2,3 | 170 328 |
| | M | 100 | 0/6 | 0,026 | 90,3 | 92,7 | 88 % | 35,3° | 2,1 | 867 993 |
| | Mf f=10 | 65,6 | 3/6 | 0,031 | 95,7 | 95,3 | 92 % | 21,8° | 2,1 | 738 674 |
| | **Mf f=100** | 83,0 | 3/6 | 0,022 | 94,5 | 94,2 | 90 % | **4,0°** | 2,1 | 573 758 |
| | Mf f=1000 | 69,4 | 4/6 | 0,033 | 95,2 | 95,4 | 93 % | 3,0° | 1,9 | 420 205 |
| | P f=1 | 85,2 | 5/6 | 0,010 | 98,5 | 98,4 | – | 39,6° | 2,2 | 3 023 037 |
| | P f=10 | 82,9 | 5/6 | 0,015 | 96,1 | – | – | 17,1° | 2,6 | 2 361 610 |
| | **P f=100** | **73,7** | **5/6** | **0,007** | 76,1 | 81,2 | 68 % | **6,6°** | 3,0 | 1 369 973 |

(La fila «K = 10⁻²» del 4x4, con `f` = 1: estirado 0,015, traspaso 78,0, curvado 14,9°, 350 711 u; más muelle no ayuda. Con 10 iteraciones y claves cada 2·`dmax` (P f=100 barato): 122 571 u, traspaso 86,8, curvado 7,4°.)

**Ampliación** (con `f` = 100 en las dos).

| Patrón | Variante | Aprox. % | Etapas cert. | Estirado p99 | Traspaso % de barra | Traspaso con la barra de la base | Colapso: parte con traspaso | Curvado p90, colapso | Salto máx./mediana | Unidades |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| GM16 | base | 30,5 | 3/4 | 0,441 | 25,0 | 25,0 | 81 % | 3,4° | 9,6 | 72 073 |
| | M | 35,4 | 3/4 | 0,009 | 28,2 | 24,4 | 79 % | 8,5° | 2,3 | 157 929 |
| | **Mf** | 30,8 | 3/4 | 0,006 | **8,1** | **8,0** | **25 %** | 4,8° | 2,3 | 142 762 |
| | P | 51,7 | 3/4 | 0,049 | 50,4 | 30,0 | 97 % | 12,8° | 1,9 | 1 925 592 |
| 3x3_FC | base | 42,9 | 8/9 | 0,144 | 18,1 | 18,1 | 42 % | 1,0° | 50,7 | 53 674 |
| | M | 0,0 | 9/9 | 0,000 | 18,5 | 16,1 | 38 % | 11,2° | 1,8 | 47 815 |
| | Mf | 33,4 | 8/9 | 0,019 | 14,6 | 18,7 | 44 % | 3,4° | 2,2 | 47 406 |
| | P | 53,5 | 8/9 | 0,020 | 19,2 | 15,4 | 36 % | 5,5° | 2,7 | 71 826 |
| 5x5 | base | 63,0 | 6/9 | 0,324 | 56,3 | 56,3 | 75 % | 1,9° | 6,8 | 273 854 |
| | M | 48,5 | 8/9 | 0,038 | 79,5 | 66,5 | 95 % | 22,8° | 2,2 | 434 092 |
| | Mf | 51,3 | 8/9 | 0,017 | 73,2 | 64,9 | 92 % | 7,5° | 2,1 | 427 791 |
| | P | 71,0 | 8/9 | 0,031 | 77,1 | 65,7 | 94 % | 8,4° | 2,6 | 1 765 806 |
| 6x6 | base | 82,9 | 4/7 | 0,255 | 69,3 | 69,3 | 73 % | 2,5° | 5,0 | 113 943 |
| | M | 70,8 | 6/7 | 0,022 | 83,8 | 79,2 | 90 % | 12,9° | 2,2 | 505 990 |
| | Mf | 65,2 | 6/7 | 0,037 | 79,0 | 75,4 | 83 % | 6,9° | 1,8 | 404 132 |
| | P | 85,3 | 6/7 | 0,045 | 91,4 | 83,1 | 96 % | 7,8° | 2,0 | 2 966 866 |
| Grulla, 3x3_SC | Mf y P | 0 | 9/9 | 0 | 61,2 y 30,1 | | | | | 267 058 y 83 378 (idénticas a la base) |

**De dónde sale el estirado de P** (colapso, `f` = 100; p99 del estirado propio): en los equilibrios de los fotogramas clave 0,004 (3x3_FC), 0,006 (4x4), 0,007 (Bookman), 0,009 (5x5 y 6x6) y 0,012 (GM16); en el acercamiento final al hito 0,007–0,049. Con `f` = 1 el 4x4 da 0,003 en los equilibrios y 0,006 al final. Las invertidas que P rehace salen todas certificadas (estirado 0,0002–0,0013): las 5 de Bookman y las 2 del 5x5 y del 6x6 (estas últimas ya las certificaba M).

**Las invertidas se atraviesan siempre.** Parte de cada invertida con traspaso: 95–100 % en la base (interpolación), en M, en Mf y en P, y también en las del 4x4 que llegan por física (e2–e5: 99–100 %). Con un traspaso casi constante dentro de ellas, el traspaso del patrón por barra se mueve sobre todo con **cuánta barra ocupa el colapso**: P alarga el colapso de Bookman del 57 al 74 % de la barra y el total baja de 79,4 a 76,1 aunque dentro del colapso cruce más (68 % frente a 64 %).

### H5. Lo que se ve

Tiras de 6 fotogramas del colapso (10–85 % de su barra); filas: base, M, Mf (`f` = 100), P (`f` = 100). Fuera del repositorio, en una carpeta de trabajo local (`4x4_SC_brown_2024_1.e1.png`, `bookman.e1.png`, `genericman16.e1.png`).

- **4x4.** Base: todos los pliegues a la vez, caras rígidas, se encoge por igual. M: la ola desde una esquina, caras curvadas. **Mf**: también pliega antes por un lado, pero con facetas planas y nítidas; el rojo aparece a mitad. **P**: el movimiento de la base (todo a la vez, se encoge por igual) con facetas planas; el rojo llega más tarde que en la base, pero al final ocupa la tira.
- **Bookman.** Base: acordeón. M: tela arrugada. **Mf**: se enrolla como un libro por paneles grandes y planos. **P**: el acordeón de la base con las caras planas; el rojo, al final.
- **GM16.** Base: la estrella de la interpolación con mucho rojo. M: dobla el cuadrado como tela. **Mf**: dobla la hoja por la mitad como una teja, salen las solapas y acaba en el pájaro, casi sin rojo. **P**: la estrella de la interpolación no se puede seguir sin estirar; la postura más cercana se pellizca en el centro y el rojo está desde el principio.

### H6. Hipótesis

| Hipótesis | Cómo se refutaría | Resultado |
|---|---|---|
| H1. Cerca de cada fotograma de la interpolación hay una postura isométrica | Equilibrios de P con estirado ≫ 5·10⁻³ | **Confirmada en lo grueso**: 0,003–0,012 en los equilibrios (la interpolación, 0,14–0,44). Bajo 5·10⁻³ en todo el camino solo en las invertidas |
| H2. Seguir la interpolación conserva su traspaso (el primer 20–40 % limpio) | Parte del colapso con traspaso mayor que la base | **Refutada**: menor en 3x3_FC (36 / 42 %) y 4x4 (57 / 67 %), mayor en Bookman (68 / 64), 5x5 (94 / 75), 6x6 (96 / 73) y GM16 (97 / 81). Y en el 4x4 oscila de 57 a 91 % con `f` sin orden: la mejora de `f` = 100 es suerte, no tendencia |
| H3. La arruga viene de `kf = kc` | El curvado no baja al endurecer las caras | **Confirmada**: monótono con `f` en M (4x4 12,3 → 9,2 → 6,2 → 2,8°; Bookman 35,3 → 21,8 → 4,0 → 3,0°) y en P (4x4 12,3 → 8,2 → 6,8 → 5,6 → 4,9 → 1,7°), y en los 6 colapsos con `f` = 100 |
| H4. Con caras rígidas el papel tiene que estirar más | Estirado igual o menor | **Confirmada, con poco precio** hasta `f` = 100: M 0,009–0,038 → Mf 0,006–0,037. Con `f` = 1000, 0,024–0,033; con P y `f` = 10⁴, 0,051 |
| H5. Quitar la arruga quita el traspaso | El traspaso no baja con `f` | **Refutada**: en Bookman, Mf da 94–96 % con `f` = 10, 100 y 1000 (M: 90 %); en el 4x4 oscila sin orden (83,6–95,1) |
| H6. La mejora de P en Bookman es real | El colapso cruza más que la base | **Refutada**: es la dilución de las invertidas (H4) |

### H7. Conclusión

1. **Las posturas reales existen y se pueden fabricar** (P), pero seguir la interpolación no es un buen **camino**: la interpolación de GM16 o de los colapsos grandes no se puede seguir sin estirar, y la postura más cercana se pellizca y cruza capas. Además cuesta de 1,3 (3x3_FC) a 27 veces (GM16, 6x6) las unidades de la base: 1,9–3,0 M de unidades en GM16, 5x5 y 6x6, muy por encima del tope de 1,5 M y de los 120 s. **Descartar P como rescate de los colapsos.**
2. P **sí** certifica todas las invertidas que rehace (Bookman 5 de 5, que M no certificaba), con estirado ≤ 0,0013, curvado 1,2–1,6° y 34 000–178 000 u por etapa. Es la única ganancia limpia de P, y no toca el traspaso (las invertidas se cruzan con cualquier método).
3. **El defecto que se veía en M (la arruga) tiene causa y arreglo barato**: las bisagras de cara valen lo mismo que las de pliegue. Con `kf` ×100 en el rescate, M deja de arrugarse (curvado 3,4–7,5°, cerca de un colapso certificado por física, que en 3x3_SC da 12,1° con la medida de G), no salta, estira 0,006–0,037 y cuesta lo mismo. En GM16 además baja el traspaso de 25,0 a 8,1 %.
4. **El traspaso sigue sin solución medida.** Ninguna de las dos lo deja ≤ base en los 6. Con la barra de la base: Mf cumple en 4x4 (82,9) y GM16 (8,0), y sube en 3x3_FC (+0,6), 6x6 (+6,1), 5x5 (+8,6) y Bookman (+14,8). Ningún método del motor sabe de capas; lo que cruza depende del camino, y el camino es caótico (cambiar `f` cambia qué cruza).

### H8. Recomendación para `menos-etapas-aproximadas`

- **Construir, si el usuario elige M (decisión de la parte D): M con las caras 100 veces más rígidas que los pliegues dentro del rescate.** Es una constante, no sube el coste, quita la arruga que hacía dudar de M y mejora el traspaso de M en 4 de 6 (con la barra de la base). El aviso de traspaso sigue haciendo falta: con los datos de hoy sube respecto a la base en 4 de 6.
- **Medir antes de construir**: `kf` > `kc` en la **marcha normal** (no solo en el rescate). Hipótesis, no medida: unas caras blandas dejan a la marcha más salidas laterales y alguna de ellas sea el «otro equilibrio» de C3. Se refuta si con `kf` ×100 en `Params::staged()` los colapsos C3 siguen sin llegar; hay que comprobar que la grulla y el 3x3_SC salen iguales.
- **Construir, aparte, P solo para las invertidas** que hoy salen aproximadas (en Bookman, 5 etapas que pasan a certificadas, unos 34 000–178 000 u cada una). Antes, medir en el dragón.
- **Descartar** P para los colapsos (traspaso, pellizcos, 2–27 veces el coste) y el NEB/cuerda como siguiente paso (P es su primera pasada y ya no cabe en el tiempo).
- **Decisión del usuario sobre el criterio**: comparar el traspaso con la barra de la **base** (o por etapa), no con la del método. Con la barra del método, alargar el colapso diluye las invertidas, que se cruzan siempre, y «mejora» el número sin que cambie nada (es el caso de P en Bookman). Los umbrales no se han tocado.

### H9. Lo que sigue sin saberse

- El efecto de `kf` en la marcha normal y en patrones que hoy llegan (solo se ha tocado dentro del rescate y de P; los controles salen idénticos porque no pasan por ahí).
- Mf en el dragón (no corrido; con 2 757 nodos el rescate ya costaba 2,35 M u).
- Por qué Mf baja tanto el traspaso de GM16 (81 → 25 % del colapso) y nada el de Bookman.
- El acercamiento final de P (0,007–0,049 de estirado) es lo que impide certificar los colapsos; no se ha probado endurecer el muelle a lo largo del tramo ni acabar con M.
- Una pasada por variante; el traspaso por etapa es caótico (P en el 4x4: 57–91 % según `f`).
- Una sola máquina Windows, con carga desigual.

### Reproducir

Rama `spike/posturas-intermedias`, banco con `--profile ci`. P: `SPIKE_POSTURAS=seguir`, `SPIKE_POSTURAS_K` (10⁻³), `SPIKE_POSTURAS_KF` (1), `SPIKE_POSTURAS_PASO` (1, en `dmax`), `SPIKE_POSTURAS_ITERS` (20), `SPIKE_POSTURAS_PRED=0` (sin predictor). Mf: las variables de M más `SPIKE_MUELLE_KF`. Medida: scripts locales `corre.py`, `mide2.py` (curvado corregido), `etapas.py` (traspaso por etapa), `ponderado.py` (con la barra de la base), `hitos.py` (curvado de los hitos), pintado con `spike_m_render_test`.

## I. Caras rígidas en la marcha normal, y Mf en el dragón

Fecha: 2026-12-15/16. Rama `spike/posturas-intermedias`, `cfac048` (`SPIKE_MARCHA_KF` multiplica `kf` en `Params::staged()`: la marcha, el afinado y el acercamiento de todos los tramos por etapas; el intento de una sola etapa usa `Params::default()` y no cambia). Como mucho 2 bancos a la vez y otro agente compilando en la máquina: se comparan **unidades**. Una pasada por variante. «Traspaso, barra base» como en H3.

### I1. Pregunta e hipótesis

¿Son las caras blandas (`kf = kc`) parte del «otro equilibrio» en que acaba la marcha (causa C3)? Si lo fueran, con caras más rígidas la marcha tendría que llegar más lejos o a más hitos, y el % aproximado bajaría. Se refuta si los colapsos siguen sin llegar, o si llegan menos.

### I2. Con el corte y los topes de hoy

| Patrón | Aprox. % base / ×10 / ×100 | Etapas cert. | Traspaso, barra base | Unidades base / ×10 / ×100 | Corte del colapso (t; la marcha va de 1 a 0) |
|---|---|---|---|---|---|
| 4x4 | 50,1 / 52,7 / 55,6 | 4/5 en las tres | 83,3 / 83,3 / 83,4 | 88 601 / 79 888 / 83 992 | 0,60 / 0,68 / 0,73 |
| Bookman | 100 / 100 / 100 | 0/6 | 79,4 / 79,4 / 79,4 | 170 328 / 163 648 / 155 198 | tope / 0,71 / 0,76 |
| GM16 | 30,5 / 30,5 / 30,5 | 3/4 | 25,0 / 25,0 / 25,0 | 72 073 / 53 602 / 48 148 | tope / 0,70 / 0,74 |
| 3x3_FC | 42,9 / 42,9 / 42,9 | 8/9 | 18,1 / 18,1 / 18,1 | 53 674 / 53 422 / 53 133 | 0,65 / 0,72 / 0,76 |
| 5x5 | 63,0 / 63,0 / **54,4** | 6/9 / 6/9 / **7/9** | 56,3 / 56,3 / 56,4 | 273 854 / 241 663 / 230 421 | tope / 0,72 / 0,75 |
| 6x6 | 82,9 / 82,9 / 82,9 | 4/7 | 69,3 / 69,3 / 69,3 | 113 943 / 113 996 / 101 589 | tope / tope / 0,76 |
| Grulla (control) | 0 / 0 / 0 | 9/9 | 61,2 / 61,2 / 61,3 | 267 058 / 219 391 / 219 009 | – |
| **3x3_SC (control)** | 0 / **24,2** / **44,2** | 9/9 / 10/11 / 9/10 | 30,1 / **71,8** / **61,9** | 83 378 / 106 438 / 92 466 | – |

- Ningún colapso llega. El corte temprano salta **antes** cuanto más rígidas son las caras (t = 0,60 → 0,68 → 0,73 en el 4x4): los ángulos siguen peor al objetivo.
- Lo único que se gana es una invertida del 5x5 con ×100 (aprox. 63,0 → 54,4 %, traspaso con la barra de la base igual).
- **Estropea un control**: en el 3x3_SC una etapa que hoy llega acaba a 0,086–0,157·D de su hito y su acercamiento estira 0,031–0,034 (diario de ×10); ni las fusiones la rescatan y sale aproximada (estirado 0,18–0,20). La grulla sigue certificada con el mismo traspaso.

### I3. Sin el corte, con tope ×30 (la prueba de C3)

Mismos ajustes que la columna «Sin corte, tope alto» de la parte B. La base la reproduce con las mismas unidades.

| Colapso | Base | Caras ×100 |
|---|---|---|
| 3x3_FC | **llega**: 17 210 u, estirado 0,0011 | se queda a **0,162·D** a las 8 128 u y sale aproximado |
| 4x4 | **llega**: 83 737 u, estirado 0,0025 | se queda a **0,131·D** a las 16 363 u y sale aproximado |
| GM16 | se queda a 0,168·D a las 638 034 u | se queda a **0,192·D** a las 87 759 u |

**La hipótesis queda refutada, y al revés de lo esperado**: las caras blandas no son parte del «otro equilibrio», son lo que deja a la marcha **salir** de él. Con caras rígidas la marcha se bloquea antes y más lejos, y dos colapsos que hoy llegan sin corte dejan de llegar. Cuadra con la parte C: con caras rígidas los 7 colapsos aproximados no tienen camino (ciclos de precedencia), y 3x3_FC, 4x4 y GM16 solo avanzan curvando las caras.

La diferencia con el rescate: en la marcha, el papel tiene que encontrar el camino solo, y curvar las caras es su vía de escape; en M, el muelle de posición le da el camino, y las caras blandas solo sirven para arrugarse (parte H).

### I4. Combinación (caras rígidas en la marcha + Mf como rescate)

**No se corre.** I2 e I3 muestran que endurecer las caras en la marcha no hace llegar ningún colapso y rompe un control; combinado con Mf, cada colapso que hoy llega sin corte pasaría a depender del rescate. No hay nada que ganar que Mf no dé ya sola.

### I5. Mf en el dragón

Dragón asignado (`corpus-3d/dragon_asignado.fold`, el de la tabla A), con las cotas `d6s2` del rescate como en la parte F (las pone `corre.py`), `f` = 100.

| Variante | Aprox. % | Etapas cert. | Estirado p99 | Traspaso % de barra | Traspaso, barra base | Colapso: parte con traspaso | Curvado p90, colapso | Salto máx./mediana | Unidades |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| base | 100 | 0/3 | 0,400 | 95,5 | 95,5 | 95 % | 2,3° | 5,4 | 81 623 |
| M (`d6s2`) | 77,1 | 2/3 | 0,095 | 98,0 | 98,0 | 98 % | 27,8° | 1,6 | 871 347 |
| **Mf (`d6s2`)** | **74,0** | 2/3 | 0,093 | 96,6 | **96,4** | 96 % | **6,7°** | 1,6 | 859 788 |

Mf hace en el dragón lo mismo que en los otros seis: el curvado baja a la cuarta parte (27,8 → 6,7°), con las mismas unidades que M y el mismo estirado. El traspaso queda entre M y la base (+0,9 puntos sobre la base con su barra). El reloj marcó 240 s con la máquina cargada (M, 48 s en la parte F con otra carga); con las mismas unidades, no se puede comparar.

### I6. Conclusión y recomendación

1. **No tocar `kf` en la marcha normal.** No resuelve C3, lo empeora (dos colapsos que hoy llegan sin corte dejan de llegar) y estropea el 3x3_SC.
2. **`kf` más rígido solo dentro del rescate (Mf)** sigue siendo la recomendación de H8: medido ya en los 7 patrones con colapso aproximado, curvado 3,4–7,5° frente a 8,5–35,3° de M, con las mismas unidades.
3. Un dato a favor de reabrir **C1** (el corte temprano): sin corte, 3x3_FC y 4x4 llegan **certificados** por la marcha normal (17 210 y 83 737 u), sin rescate ni arruga añadida. Es lo que ya decía la parte B; no se ha encontrado aquí el criterio que separe estos dos de GM16 y Bookman.

### Lo que sigue sin saberse (después de I)

- Un `kf` intermedio (×2–×5) en la marcha: solo se han medido ×10 y ×100, y los dos estropean el 3x3_SC.
- Si un `kf` que se endurece solo al **final** de la marcha (para el afinado y el acercamiento) ayudaría sin bloquearla.
- 5x5, 6x6 y Bookman sin corte con caras rígidas (no se corrieron: I3 ya refuta la hipótesis en los tres más baratos).
