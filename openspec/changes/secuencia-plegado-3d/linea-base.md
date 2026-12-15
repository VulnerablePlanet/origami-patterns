# Línea base del banco y causa de las etapas aproximadas

Tareas 5.6 (línea base) y material para la puerta 6.1. Fecha: 2026-12-14. Código de producción medido: `765baca`. Los experimentos están en la rama `spike/tope-por-etapa`, que no se fusiona. Los umbrales son objetivos (ver `sequence_criteria.json`, fijado antes de medir); ninguno se ha tocado.

## Resumen

1. **Dar más trabajo solo arregla 4 etapas pequeñas** (las invertidas del 5x5 y del 6x6). Ningún colapso llega por subir el tope.
2. **El 79,6 % de la barra aproximada es `Collapse`**, así que la puerta del diseño (≥ 50 %) señala a los colapsos. Pero por causa no hay una sola: son tres, y ninguna llega al 50 %.
3. **El corte temprano se equivoca en dos patrones**: los colapsos del 3x3_FC y del 4x4 llegan si no se les corta.
4. **Lo que más estira no es la física, es el respaldo geométrico.** Cuando la etapa no llega, se tira el camino físico y se interpola. Llevar el papel al hito con el muelle que ya existe («acercamiento»), cuando la etapa normal falla, baja el estirado p99 de los 7 patrones afectados por debajo de 0,10. El precio: el traspaso sube en 5 de los 7 y el dragón tarda 189 s.
5. **El calendario por profundidad de capa** (nunca medido hasta hoy) pliega GM16 entero sin aproximar nada, pero no funciona en ningún otro de los colapsos difíciles y, aplicado siempre, estropea un patrón que hoy va bien.

## A. Línea base

Dos pasadas completas. Traspaso: porcentaje de fotogramas marcados. El build rígido se incluye en el total. Ningún patrón sale vetado por el rígido.

| Patrón | Pliegues | Hash | Barra % | Aprox. % (etapas) | Estirado p99 | Traspaso % | Total s | Unidades | Objetivos incumplidos |
|---|---:|---|---:|---:|---:|---:|---:|---:|---|
| 2x2_IDSC | 24 | ec1169f091458e0a | 100 | 0 | 0 | 33,9 | 0,2 | 4 374 | ninguno |
| 2x2_PC | 70 | 6491ab6eabdf7a97 | 100 | 0 | 0 | 68,7 | 2,5 | 15 622 | ninguno |
| 2x2_fC | 12 | 76ef953c9723b61d | 100 | 0 | 0 | 0 | 0,0 | 302 | ninguno |
| 3x3_FC | 132 | 9677043e3a751b95 | 100 | 42,9 (1/9) | 0,144 | 45,2 | 10,0 | 53 674 | aproximado, estirado |
| 3x3_SC | 124 | a05173b119bf9823 | 100 | 0 (0/9) | 0 | 26,4 | 9,3 | 83 378 | ninguno |
| 4x4_SC | 162 | c5276e0a85b19961 | 100 | 50,1 (1/5) | 0,246 | 71,3 | 17,7 | 88 601 | aproximado, estirado |
| 5x5_FC | 434 | 788697f7b9315d3e | 100 | 63,0 (3/9) | 0,324 | 52,2 | 64,2 | 273 854 | aproximado, estirado |
| 6x6_SC | 578 | 57727df740c80690 | 100 | 82,9 (3/7) | 0,255 | 49,2 | 12,1 | 113 943 | aproximado, estirado |
| Bookman | 482 | 92e4a8595aac70fd | 100 | 100 (6/6) | 0,394 | 79,8 | 10,5 | 170 328 | aproximado, estirado |
| Grulla | 114 | bdd2f9b2eddecac0 | 100 | 0 (0/9) | 0 | 55,3 | 18,5 | 267 058 | ninguno |
| Dragón asignado | 717 | 593940a86ed34f05 | 100 | 100 (3/3) | 0,400 | 90,1 | 16,2 | 81 623 | aproximado, estirado |
| GM16 | 650 | cd557fcc747cbc87 | 100 | 30,5 (1/4) | 0,441 | 46,7 | 12,9 | 72 073 | aproximado, estirado |
| Hu Tao | 1 481 | a599486d0207ef48 | 0 | - | - | - | 0,6 | 0 | barra: el solver de capas responde «no pliega plano», no hay figura |
| 12x12_C, 12x12_PC, 15x15_C | - | - | - | - | - | - | > 600 | - | OMITIDOS por el límite de 600 s |

**Repetición.** Todas las métricas que no son tiempo salen idénticas en las dos pasadas. Tiempo total: 174,7 s y 175,4 s. En los patrones de más de 5 s la diferencia va de -6,3 % a +6,3 %: el 4x4 (-5,9 %), el 6x6 (-6,3 %) y Bookman (+6,3 %) pasan del 5 %, que para el tiempo es informativo. El 2x2_PC difiere un 11 % sobre 2,5 s.

**Los omitidos.** Medido en el 12x12_C (14 657 nodos, límite 900 s): el intento de una etapa acaba a los 14 s y después la **búsqueda de la cadena de hitos** no termina en los 887 s restantes. No es el solver de la marcha. No se ha medido en el 12x12_PC ni en el 15x15_C.

## B. ¿Es el tope la causa?

`x1` reproduce la línea base en todas las métricas que no son tiempo. `x4`, `x10` y `x30` multiplican a la vez el tope por etapa y el total. «Corte» es el corte temprano de `cut.rs`, que actúa igual con cualquier tope. «Sin corte» es el mismo tope con ese corte desactivado.

| Etapa (pliegues) | x1 | x4 | x10 | x30 | Sin corte, tope alto |
|---|---|---|---|---|---|
| 3x3_FC colapso (76) | corte t=0,65, 773 u | igual | igual | igual | **LLEGA**: 17 210 u, 3,1 s, estirado 0,0011 |
| 4x4 colapso (118) | corte t=0,60, 2 069 u | igual | igual | igual | **LLEGA**: 83 737 u, 13,7 s, estirado 0,0025 |
| 5x5 colapso (299) | tope, t=0,68 | corte t=0,65, 62 558 u | igual | igual | acaba a 0,100·D (1,49 M u, 524 s con carga) |
| 5x5 invertidas 2 y 3 | tope en el afinado | **LLEGAN**: 93 973 y 86 977 u, ~10 s | = x4 | = x4 | = x4 |
| 6x6 colapso (490) | tope | corte t=0,66, 43 115 u | igual | igual | tope a 842 581 u en t=0,28 |
| 6x6 invertida 2 | tope | **LLEGA**: 110 532 u, 10,3 s | = x4 | = x4 | = x4 |
| 6x6 invertida 3 | tope | tope en el afinado | **LLEGA**: 179 746 u, 16,7 s | = x10 | = x10 |
| GM16 colapso (568) | tope, t=0,83 | corte t=0,66, 66 064 u | igual | igual | acaba a 0,168·D (638 034 u, 53 s) |
| Bookman colapso (356) | tope | corte t=0,64, 83 349 u | igual | igual | tope a 778 293 u en t=0,016, a 0,172·D |
| Bookman invertidas 2 y 3 | tope | tope | tope | acaban a 0,033 y 0,034·D (475 000 y 565 000 u) | = x30 |
| Bookman invertidas 4, 5 y 6 | tope | corte (4 y 6); tope (5) | corte t=0,66 / 0,45 / 0,53 | igual | acaban a 0,055 / 0,044 / 0,034·D |
| Dragón colapso (514) | tope, ningún equilibrio | ninguno | t=0,99 | t=0,98 | x300: **t=0,85** con 1,11 M u, 382 s |
| Dragón invertidas 2 y 3 | tope, ningún equilibrio | t=0,99 | t=0,98 y 0,97 | t=0,88 y 0,94 | x300: t=0,38 y 0,27 con 1,11 M u |

Efecto en el patrón completo. El estirado no cambia en ninguno, porque lo fija el colapso:

| Patrón | Aprox. % x1 / x4 / x10 / x30 | Traspaso % x1 / x10 | Total s x1 / x10 / x30 |
|---|---|---|---|
| 5x5 | 63,0 / 37,9 / 37,9 / 37,9 | 52,2 / 59,3 | 52 / 59 / 81 |
| 6x6 | 82,9 / 66,6 / 52,2 / 52,2 | 49,2 / 58,7 | 9 / 23 / 24 |
| 3x3_FC, 4x4, GM16, Bookman, dragón | sin cambio | sin cambio | Bookman 8 / 35 / 64; dragón 14 / 17 / 25 |

Cómo avanza la marcha: en los colapsos el papel apenas se estira (≤ 0,0009), pero los pliegues no siguen al objetivo. Entre el 3 y el 26 % del largo que debe moverse hace menos del 10 % de su giro, y el error angular crece casi en línea recta con `1 − t`. El dragón es distinto: avanza despacio y sin atascarse (~1 160 u por paso con 2 757 nodos).

## C. Causa de cada tramo

**El contacto queda descartado por construcción**: la marcha no tiene energía de contacto, y el traspaso solo se mide después.

| Causa medida | Tramos | Barra aproximada |
|---|---|---:|
| **C1. Corte temprano equivocado.** Llegan si no se les corta | colapsos 3x3_FC y 4x4 | 93,0 (19,8 %) |
| **C2. Falta de trabajo.** Avanza sin atascarse y se acaba el tope | invertidas 5x5, 6x6 y dragón; colapso del dragón (hasta t=0,85; más allá, sin medir) | 134,5 (28,7 %) |
| **C3. La marcha acaba en otro equilibrio**, lejos del hito, con el papel casi sin estirar | colapsos 5x5, GM16 y Bookman (este se queda en t=0,016 por el tope, aún a 0,172·D); las 5 invertidas de Bookman | 181,8 (38,7 %) |
| **Sin identificar.** A 842 581 u sigue en t=0,28 | colapso 6x6 | 60,0 (12,8 %) |

Suma de la barra aproximada del corpus: 469,4 puntos, de los que 373,8 (79,6 %) son `Collapse` y 95,6 (20,4 %) `Inverted`.

**Por qué el corte falla (C1).** Corta con error angular medio ≥ 0,6 rad en dos equilibrios seguidos. El umbral se calibró con un corpus en el que nada que llegara lo pasaba; 3x3_FC y 4x4 lo pasan (hasta 1,25 rad) y llegan.

**¿Existe un camino rígido? (C3).** Análisis exacto de los vértices de grado 4 con caras rígidas: si dos pliegues alineados tienen el mismo signo, ese par se dobla antes que el otro. Juntando esas condiciones:

| Colapso | Vértices que se contradicen | Pliegues en un ciclo de precedencias | ¿Llega hoy? |
|---|---:|---:|---|
| Grulla, 3x3_SC | 0 | 0 | sí |
| 3x3_FC | 4 | 40 de 76 | no (sí sin corte) |
| 4x4 | 4 | 56 de 118 | no (sí sin corte) |
| 5x5 | 2 | 105 de 299 | no |
| 6x6 | 0 | 116 de 490 | no |
| GM16 | 10 | 544 de 568 | no |
| Bookman | 18 | 316 de 356 | no |
| Dragón | 29 | 435 de 514 | no |

Los 7 colapsos aproximados tienen ciclos y los 2 que llegan no. Con caras rígidas y cada pliegue girando sin volver atrás, esos 7 no se pueden plegar de una vez: las caras tienen que curvarse. Eso es una dificultad, **no una prueba de imposibilidad**: 3x3_FC, 4x4 y GM16 llegan curvando las caras con un estirado ≤ 0,0025.

### Qué se había probado ya (engram)

| Idea | Resultado anterior | ¿Vale aquí? |
|---|---|---|
| Corte temprano (#2770) | GM16 y Bookman no llegan | Confirmado para la marcha base; el corpus de calibración no tenía 3x3_FC ni 4x4 |
| Partir el colapso por rectas del papel (#2750) | 0 rectas válidas en GM16 y Bookman | Sí, descartado |
| Calendario escalonado en **invertidas** (#2750) | 0 de 4 | Sí; no se había probado en colapsos |
| Calendario por profundidad (#2754) | propuesto, **sin medir** | Medido aquí |
| Contacto con barrera, contacto en la bisagra, invertido fusionado, solapa abierta (#2683, #2765, #2767, #2726, #2313) | descartados | Sí; la barrera resuelve estirando |
| Fusionar etapas (#2752) | rescata mallas pequeñas, no GM16 | Sí |
| Muelle hacia el hito | solo como remate final, con estirado ≤ 0,005 | Empezarlo antes no se había probado |

## D. Soluciones evaluadas

### Prueba corta del muelle (candidata M)

Medida como **rescate**: la etapa se intenta como hoy, con los topes y el corte de hoy. Si no llega, se repite entera con el muelle del acercamiento desde el principio. Si el estirado p99 pasa de 0,005 sigue marcada como **aproximada**, con el movimiento que menos estire de los dos (muelle o interpolación). Única condición distinta: tope total x3, porque el dragón gasta 2,35 M de unidades y el tope de hoy es 1,5 M.

| Patrón | Aprox. % base → M | Estirado p99 base → M | Traspaso % base → M | Total s, sin build | Unidades |
|---|---|---|---|---|---:|
| 3x3_FC | 42,9 → 0,0 | 0,144 → 0,000 | 45,2 → 9,5 | 10 → 9 | 47 815 |
| 4x4 | 50,1 → 52,8 | 0,246 → 0,010 | 71,3 → 95,4 | 18 → 23 | 84 229 |
| 5x5 | 63,0 → 48,5 | 0,324 → 0,038 | 52,2 → 52,9 | 58 → 107 | 434 092 |
| 6x6 | 82,9 → 70,8 | 0,255 → 0,022 | 49,2 → 49,7 | 12 → 35 | 505 990 |
| GM16 | 30,5 → 35,4 | 0,441 → 0,009 | 46,7 → 27,8 | 12 → 26 | 157 929 |
| Bookman | 100,0 → 100,0 | 0,394 → 0,026 | 79,8 → 90,3 | 10 → 54 | 867 993 |
| Dragón | 100,0 → 73,5 | 0,400 → 0,095 | 90,1 → 96,9 | 16 → 189 | 2 350 051 |
| Grulla (hoy bien) | 0,0 → 0,0 | 0,000 → 0,000 | 55,3 → 55,3 | 18 → 24 | 267 058 |
| 3x3_SC (hoy bien) | 0,0 → 0,0 | 0,000 → 0,000 | 26,4 → 26,4 | 9 → 13 | 83 378 |

- Estirado: los 7 patrones cumplen el objetivo de 0,10 (hoy, ninguno).
- Aproximado ≤ 25 %: solo el 3x3_FC lo cumple. Los demás siguen marcados, con un movimiento mucho menos falso.
- **El traspaso empeora en 5 de 7**, y su objetivo es no pasar de la línea base: mucho en el 4x4 (+24 puntos), Bookman (+10) y el dragón (+7); menos de 1 punto en el 5x5 y el 6x6. Baja en el 3x3_FC (-36) y GM16 (-19). Causa sin identificar: el muelle no sabe de contacto, pero no se ha medido qué capas se cruzan.
- **El dragón pasa a incumplir el tiempo**: 189 s frente a 120 s. El 5x5 se queda cerca (107 s más 6 s de build). El reloj de esta máquina varía mucho entre pasadas con casi las mismas unidades (el 4x4, de 10 a 23 s): para comparar, mejor las unidades.
- Lo que hoy llega no cambia: la grulla y el 3x3_SC dan las mismas métricas y las mismas unidades. Aplicado **siempre**, en cambio, los estropea (46 % y 61 % aproximado).
- Las cinco invertidas de Bookman estiran menos con la interpolación (0,008–0,026) que con el muelle (0,028–0,045): por eso se compara.
- Todas las invertidas que hoy fallan en el 5x5, el 6x6 y el dragón llegan certificadas con el muelle, sin subir el tope por etapa. Subirlo además a x10 no aporta: mismo estirado y más traspaso (5x5 57,6 %, 6x6 60,6 %).
- Empezar el muelle en el corte, en vez de al principio, también funciona (3x3_FC y 4x4 certificados, estirado 0,0032 y 0,0030), pero Bookman pasa a 187 s con carga y su traspaso a 98,2 %. El 4x4, en cambio, solo queda certificado así o sin corte: con el muelle desde el principio estira 0,0099.

### Prueba corta del calendario por profundidad (candidata b)

Las capas exteriores se abren primero; cada pliegue se mueve durante una fracción `w` de la etapa. Sin corte temprano y con tope x30.

| Colapso | Sin calendario | Profundidad w=0,6 |
|---|---|---|
| GM16 | no llega (0,168·D) | **LLEGA**: estirado 0,0009, traspaso 46,7 → 15,8 % |
| 3x3_FC | llega | llega |
| 4x4 | llega | **no llega** (0,124·D) |
| 5x5 | no llega (0,100·D) | no llega (0,197·D) |
| Bookman | tope en t=0,016 | tope en t=0,36 |
| 6x6 | tope en t=0,28 | tope en t=0,50 |
| 3x3_SC (hoy bien) | 0 % aproximado | **47,5 % aproximado** (4/14) |

Controles en GM16: llega con w = 0,5, 0,6 y 0,7 (488 000, 772 000 y 585 000 u). No llega con orden al azar (0,080·D), con el orden inverso (tope en t=0,28) ni con el orden por precedencia de vértices (tope en el afinado, 0,092·D). Importa el orden por profundidad, no el simple hecho de escalonar.

### Tabla de decisión

La columna de barra usa la barra aproximada de la línea base (469,4 puntos).

| Candidata | Barra a la que da respuesta medida | Coste | Riesgo | Prueba que la confirma o la descarta |
|---|---|---|---|---|
| **(a) Reajustar topes** hacia los 120 s | 7,3 % (invertidas 5x5 y 6x6). El dragón no cabe: 441 s y sin llegar | Bajo: constantes | Bajo. Sube el tiempo de los que no llegan (Bookman 8 → 35 s con x10) y el traspaso de 5x5 y 6x6 | Hecha (parte B): x10 basta para esas 4 etapas, pero M ya las resuelve sin subirlo |
| **(a') Corregir el corte** | 19,8 % (3x3_FC y 4x4) | Bajo | Medio: sin corte, los que no llegan gastan todo el tope; el traspaso del 4x4 sube de 71 a 93 % | Hecha. Falta un criterio que separe estos dos de GM16 y Bookman |
| **(b) Calendario por profundidad** | 6,5 % (solo GM16) | Medio: ventanas por pliegue y profundidad de capa | Alto si se aplica siempre (estropea 3x3_SC); bajo si solo es rescate | Hecha: pasa en GM16, falla en 4x4, 5x5 y Bookman |
| **(c) Maniobras ORIZU** (squash, pétalo, oreja) | Sin medir | Alto: nuevas operaciones en `flat_milestones` y búsqueda más cara, que ya es lo que no termina en el 12x12 | Alto: en GM16 y Bookman no hay recta que separe (#2750) | Sin hacer: contar, en los 7 colapsos, cuántos admiten una maniobra certificable como paso previo |
| **(M) Muelle hacia el hito en vez de la interpolación** | Estirado: 100 % de los tramos que incumplen. Certifica además 7 tramos, el 20,3 % de la barra: el colapso 3x3_FC y las 6 invertidas de 5x5, 6x6 y dragón | Medio: el muelle ya existe; faltan la política y sus tests | Medio: traspaso al alza en 5 de 7; el dragón tarda 189 s; el movimiento no se ha mirado en pantalla | Hecha: estirado < 0,10 en 7 de 7; el criterio del diseño (mitad de estirado **sin** subir el traspaso) lo cumplen 3x3_FC y GM16 |

### Recomendación

La puerta señala a los colapsos, y la solución prevista para ellos, el calendario, solo resuelve GM16. Propongo **M como rescate**, en este orden y solo cuando la etapa normal no llega:

1. Etapa normal, como hoy. Lo que hoy llega no cambia (comprobado en la grulla y el 3x3_SC).
2. Si no llega: muelle desde el principio. Si estira ≤ 0,005, certificada; si no, aproximada con el movimiento que menos estire de los dos.
3. Después, y por separado, (b) como segundo rescate de los colapsos: en GM16 cuesta 102 s y 512 000 u con w=0,5, dentro de los 120 s, y lo deja sin nada aproximado. La combinación de los dos rescates no se ha medido.

(a) no hace falta si se construye M.

Antes de construir hay una decisión del usuario: **M mejora mucho el estirado a cambio de más traspaso** y de más tiempo en el dragón. Con los objetivos tal como están escritos, 4x4, 5x5, 6x6, Bookman y dragón incumplirían el de traspaso, y el dragón el de tiempo.

### Lo que sigue sin saberse

- Cómo se ve el movimiento del muelle. Solo hay números: estirado, salto entre fotogramas y traspaso.
- Por qué sube el traspaso y entre qué capas.
- Si el colapso del dragón llegaría con la marcha normal más allá de t=0,85, y la causa del colapso del 6x6.
- Por qué la profundidad funciona en GM16 y no en Bookman ni en el 5x5.
- El objetivo de aproximado ≤ 25 % sigue sin solución medida para 5x5, 6x6, Bookman y dragón. Con M, el 4x4 y GM16 suben un poco (el movimiento del muelle es más largo y ocupa más barra).
- Los tiempos de la parte B posteriores a x10 se midieron con otros procesos a la vez.
- Todo se ha medido en una sola máquina Windows; la física no es idéntica entre plataformas.

## E. Prueba corta de M: de dónde sale el traspaso, cómo se mueve y qué cuesta

Medido el 2026-12-14 en `spike/tope-por-etapa` (`54bf712`, no se fusiona). M es el de la parte D: muelle desde el principio solo si la etapa no llega, `SPIKE_MUELLE=0.1` y tope total x3. Base y M reproducen la parte D con las mismas unidades. Durante parte de las medidas la máquina tenía otra carga, así que los segundos de esta sección no se comparan entre sí; se comparan las **unidades**.

### E1. El traspaso del banco cuenta fotogramas, y M cambia cuántos hay

El banco mide el traspaso como % de **fotogramas** marcados. La interpolación de un colapso tiene muchos fotogramas (2 165 en el 3x3_FC y 2 788 en el 4x4) y el muelle unos 240. Al cambiar el reparto de fotogramas, el % se mueve aunque el papel no cambie. Medido también como % de la **barra** (arco) con traspaso:

| Patrón | % fotogramas, base → M | % barra, base → M |
|---|---|---|
| 4x4 | 71,3 → 95,4 | 83,5 → 93,5 |
| Bookman | 79,8 → 90,3 | 79,5 → 90,4 |
| Dragón | 90,1 → 96,9 | 95,6 → 98,0 |
| 5x5 | 52,2 → 52,9 | 56,4 → **79,4** |
| 6x6 | 49,2 → 49,7 | 69,6 → **83,7** |
| GM16 | 46,7 → **27,8** | 25,0 → 28,1 |
| 3x3_FC | 45,2 → **9,5** | 18,2 → 18,5 |

**Corrección de la parte D:** el traspaso no baja en el 3x3_FC ni en GM16, ni sube menos de 1 punto en el 5x5 y el 6x6. Por barra, M lo sube en 6 de 7 y deja igual el 3x3_FC. Con el objetivo escrito en % de fotogramas, un tramo con menos fotogramas «mejora» sin que cambie nada en pantalla. Cambiar la métrica es decisión del usuario; los umbrales no se han tocado.

### E2. Dónde está el traspaso de más

**Solo en las etapas que rehace el muelle.** Las etapas que M no toca conservan los mismos pares y los mismos fotogramas (4x4 e2–e5, 5x5 e4–e9, las invertidas de Bookman, que se quedan con la interpolación porque estira menos); solo cambia cuánta barra ocupan.

| Etapa rehecha | Parte de la etapa con traspaso, base → M | Barra que ocupa, base → M | Primer quinto con traspaso, base → M |
|---|---|---|---|
| 4x4 colapso | 67 → 88 % | 50 → 53 % | 0 → 38 % |
| Bookman colapso | 65 → 88 % | 57 → 78 % | 0 → 36 % |
| 5x5 colapso | 75 → 95 % | 51 → 49 % | 0 → 71 % |
| 6x6 colapso | 74 → 90 % | 60 → 71 % | 0 → 46 % |
| Dragón colapso | 95 → 98 % | 82 → 74 % | 61 → 88 % |
| GM16 colapso | 81 → 79 % | 31 → 35 % | 2 → 0 % |
| 3x3_FC colapso (certificado con M) | 42 → 38 % | 43 → 49 % | 0 → 0 % |
| Invertidas 5x5, 6x6 y dragón | 92–98 → 95–99 % | 5,8 → 16,3 y 13,9 % en el 5x5 | 80–88 → 88–95 % |

Las invertidas ya se atraviesan en la base, también las que llegan por física (4x4 e2–e5: 98 % de la etapa). Con M pesan más porque su movimiento es más largo. En los colapsos, la interpolación deja limpio el primer 20–40 % de la etapa; el muelle cruza capas desde el principio, en el frente que se pliega.

**Qué pares.** Cada par marcado se clasifica por la distancia entre sus caras en el grafo del patrón y por la separación de capas en los dos hitos de su tramo (grosor τ = 4,7·10⁻⁵ D). Clases: vecinas de bisagra (caras adyacentes), capa contigua (≤ 2,5 τ en un hito), capas lejanas, y sin solape (no apiladas en ninguno de los dos hitos: una parte que barre otra zona del papel).

| Colapso | Pares por fotograma con traspaso, base → M | Vecinas de bisagra, base → M | Sin solape, base → M | Hundimiento mediano / p90 (τ), base → M | Hundimiento mediano / tamaño de cara, base → M |
|---|---|---|---|---|---|
| 4x4 | 306 → 58 | 1 → 13 % | 0 → 38 % | 13 / 85 → 34 / 104 | 0,021 → 0,051 |
| Bookman | 912 → 728 | 3 → 5 % | 14 → 13 % | 8 / 84 → 45 / 129 | 0,008 → 0,036 |
| 5x5 | 846 → 187 | 2 → 10 % | 16 → 16 % | 18 / 97 → 35 / 106 | 0,027 → 0,046 |
| 6x6 | 1 129 → 278 | 1 → 10 % | 3 → 34 % | 18 / 91 → 54 / 130 | 0,026 → 0,080 |
| Dragón | 2 218 → 2 488 | 2 → 7 % | 29 → 19 % | 9 / 48 → 29 / 84 | 0,013 → 0,044 |
| GM16 | 2 206 → 317 | 3 → 3 % | 6 → 31 % | 26 / 113 → 41 / 125 | 0,017 → 0,027 |

El hundimiento es lo que asoma, por el lado menor, cada triángulo del plano del otro (la menor de las dos medidas). El muelle da **menos cruces y más hondos**: una cara entra en otra entre un 3 y un 8 % de su tamaño (mediana) y hasta un 22 % (p90). Los pares de más de 50 τ pasan del 9–27 % al 28–53 %. Además los cruces entre vecinas de bisagra pasan del 1–3 % al 5–13 % en 5 de 6 patrones y, en 4x4, 6x6 y GM16, aparecen muchos cruces de partes que no están apiladas en ningún hito. La interpolación, en cambio, cruza sobre todo capas que ya están apiladas, a poca profundidad.

### E3. Cómo se mueve

Imágenes sin ventana (`spike_m_render_test`). Cada imagen tiene dos filas: arriba la base y abajo M. Las columnas son posiciones dentro de la etapa (10, 25, 40, 55, 70 y 85 % de su barra). El papel es crema por delante y azul por detrás, los triángulos con traspaso van en rojo, y la barra roja bajo cada celda mide la fracción de triángulos marcados (llena = 10 %). Las imágenes no entran en el repo.

- **Colapso con la base:** todos los pliegues se cierran a la vez, con las caras casi rígidas, y el papel se encoge por igual. El rojo aparece en la segunda mitad, cuando las capas se juntan.
- **Colapso con el muelle:** se pliega como una ola que empieza en un borde o una esquina mientras el resto sigue plano (4x4, 6x6), o se arruga como una tela (Bookman, dragón). Las caras se curvan y los pliegues se desdibujan. El rojo va en el frente de la ola desde el principio. El curvado de las caras (p90 del ángulo entre triángulos de una misma cara, mediana de la etapa) pasa de 1,8–4,7° a 10–31°, de 3 a 8 veces más.
- **Invertidas con el muelle:** la solapa gira con un arco más amplio y, a media etapa, la capa de arriba del montón cambia de color. Las capas se cambian de orden **atravesándose** (5x5). En el dragón, que es una tira apilada, el cruce recorre la tira entera.
- **Sin saltos:** en todos los movimientos del muelle el mayor paso entre fotogramas es como mucho 2 veces la mediana (unos 0,0065·D por fotograma). La interpolación de la base sí salta: el paso mayor llega a 28 veces la mediana en el 4x4 y a 51 en el 3x3_FC.

### E4. El dragón y el tiempo

**Dónde van las unidades.** El tope por etapa con 2 757 nodos deja a la marcha normal unas 4 700 unidades, así que las **tres** etapas pasan al rescate casi enseguida. Cada rescate cuesta entre 748 000 y 792 000 unidades: 21 escalones de rigidez con 40 iteraciones cada uno. Las etapas corren en paralelo, de modo que el reloj lo marca la más lenta: 152 s en esta pasada y 189 s en la de la parte D. En las dos invertidas, los escalones 0 a 8 (rigidez ≤ 10⁻⁴) no acercan nada (la distancia al hito sigue en ~0,004·D) y se llevan el 43 % de las unidades.

| Variante del rescate (dragón) | Unidades | Etapa mayor | Aprox. % | Estirado p99 | % barra con traspaso |
|---|---:|---:|---:|---:|---:|
| M, como en la parte D | 2 350 051 | 792 482 | 73,5 | 0,095 | 98,0 |
| Desde el escalón 6 (`DESDE=6`) | 1 515 992 | 528 991 | 73,9 | 0,095 | 98,2 |
| Escalones de 2 en 2 (`SALTO=2`) | 1 283 809 | 415 168 | 73,3 | 0,095 | 97,9 |
| 20 iteraciones por escalón | 1 338 017 | 440 831 | **88,9** (una invertida estira 0,0050 y deja de certificarse) | 0,095 | 96,9 |
| Desde el 6 y de 2 en 2 (`d6s2`) | 871 347 | 286 551 | 77,1 | 0,095 | 97,7 |
| Tope del rescate, 300 000 u | 983 860 | 305 910 | 100 (las tres agotan el tope y vuelven a la interpolación) | 0,400 | 95,6 |

Un tope de unidades sin abaratar el muelle tira la ganancia: las unidades se gastan y el resultado es el de la base. Abaratar el muelle sí funciona en el dragón: `d6s2` deja su etapa mayor en un 36 % y el mismo resultado. **Estimación** por unidades de la etapa mayor: unos 55 s más ~5 s de hitos, dentro de los 120 s. Medido con la máquina cargada: 127 s. No se ha medido con la máquina libre.

**Pero esa cota estropea los colapsos de los demás:**

| Patrón | Estirado p99: M / `SALTO=2` / `d6s2` | Aprox. %: M / `SALTO=2` / `d6s2` | % barra con traspaso: M / `SALTO=2` / `d6s2` |
|---|---|---|---|
| 3x3_FC | **0,000** / 0,009 / 0,018 (deja de certificarse) | 0 / 44,3 / 38,7 | 18,5 / 25,8 / 32,1 |
| 4x4 | 0,010 / 0,029 / 0,031 | 52,8 / 50,9 / 44,7 | 93,5 / 95,9 / 95,5 |
| 5x5 | 0,038 / 0,042 / 0,069 | 48,5 / 41,1 / 44,2 | 79,4 / 76,6 / 73,6 |
| 6x6 | 0,022 / 0,037 / 0,056 | 70,8 / 68,4 / 67,5 | 83,7 / 85,7 / 81,0 |
| Bookman | 0,026 / 0,046 / 0,038 | 100 / 100 / 100 | 90,4 / 97,2 / 90,1 |
| GM16 | 0,009 / 0,010 / 0,019 | 35,4 / 32,3 / 29,9 | 28,1 / 27,5 / 28,3 |
| Grulla, 3x3_SC | sin cambios (mismas unidades que la base) | | |

Todos siguen por debajo de 0,10, pero los escalones blandos sí importan en los colapsos: sin ellos el muelle estira de 2 a 3 veces más y el 3x3_FC pierde la certificación. La cota solo es gratis en el dragón, que es además el único patrón de más de 2 000 nodos del corpus. Aplicarla solo a las mallas grandes conservaría M en los demás y el dragón con `d6s2`, pero ese umbral saldría de un solo patrón.

### E5. M con el calendario por profundidad (b)

Calendario por profundidad con w = 0,5 en GM16 y en el 4x4:

| Variante | GM16 | 4x4 |
|---|---|---|
| b con el corte y los topes de hoy, más M | el corte para la marcha en t = 0,82 y el muelle la rescata: **lo mismo que M** (35,4 % aproximado, estirado 0,009) | corte en t = 0,75 y rescate: lo mismo que M (52,8 %, estirado 0,010) |
| b sin corte y con tope x30, más M | **llega por b**: 0 % aproximado, estirado 0,0009, 22,1 % de barra con traspaso (base: 25,0 %), 512 000 u | b no llega (0,123·D) y el acercamiento final lo deja **peor que M**: 67,2 % aproximado, estirado 0,006, 95,6 % de barra con traspaso |

Combinarlos solo ayuda si b va **sin** el corte de hoy, y entonces depende del patrón: arregla GM16 y empeora el 4x4. Sigue faltando un criterio para saber de antemano a qué colapso le sirve b.

### E6. Recomendación

1. **M sí, como rescate**, pero sabiendo lo que se cambia. M convierte el estirado (caras alargadas un 14–44 % en la interpolación) en arrugas y cruces más hondos, sobre todo entre vecinas de bisagra y entre partes que no están apiladas. Los dos movimientos son falsos. El de M llega al hito, no salta y no estira por encima del 0,10. La regla previa del usuario admite el traspaso en el movimiento de los patrones complejos si se avisa (2026-11-13), y el estirado tiene objetivo; eso apoya a M. Pero el objetivo escrito («traspaso ≤ línea base») lo incumple en 6 de 7 midiendo por barra. Decide el usuario.
2. **Antes de construir: medir el traspaso por barra**, no por fotogramas. Con fotogramas, M parece arreglar el 3x3_FC y GM16 y parece no tocar el 5x5 ni el 6x6, y las cuatro cosas son falsas.
3. **Cotas del rescate:** una por etapa, como ya está. **Nada de tope de unidades** (tira la ganancia). Para el tiempo del dragón, abaratar el muelle (`d6s2`) solo en mallas grandes; en el resto, el muelle completo. El umbral de tamaño necesita más patrones grandes para no salir de uno solo.
4. **b**, todavía no junto con M: sin el corte de hoy y con un tope 30 veces mayor, sirve a GM16 y perjudica al 4x4.

### Lo que sigue sin saberse (después de E)

- El tiempo del dragón con `d6s2` con la máquina libre (la estimación es de ~60 s).
- Si algún criterio barato (nodos, profundidad, ciclos de precedencia) separa los colapsos a los que sirve b.
- Si una energía de contacto ligera en el muelle (que hoy no sabe de capas) bajaría los cruces hondos sin volver a estirar. No se ha probado.
- La parte D usó el traspaso por fotogramas en su tabla de decisión; las conclusiones sobre traspaso de esa tabla deben leerse con E1.

## Reproducir

Rama `spike/tope-por-etapa`, banco `sequence_bench_test` con `--profile ci`. Variables: `SPIKE_TOPE_X`, `SPIKE_TOTAL_X`, `SPIKE_SIN_CORTE=1`, `SPIKE_DIARIO=<archivo>`, `SPIKE_CAL=prof|profinv|prec|precinv|azar` con `SPIKE_ANCHO`, `SPIKE_MUELLE=<estirado máximo>` y `SPIKE_MUELLE_EN=fin|corte|inicio|rescate`. Sin variables, la rama da la línea base.

Parte E: `SPIKE_PARES=<archivo>` (pares marcados por fotograma, con su corte, su hundimiento y la separación de capas en los dos hitos), `SPIKE_VOLCADO=<prefijo>` (la pista entera, `.json` y `.f32`), las cotas del rescate `SPIKE_MUELLE_DESDE`, `SPIKE_MUELLE_SALTO`, `SPIKE_MUELLE_ITERS` y `SPIKE_MUELLE_TOPE`, y el pintado `spike_m_render_test` (`SPIKE_R_DUMPS=base;m`, `SPIKE_R_STAGE`, `SPIKE_R_FRACS`, `SPIKE_R_OUT`).
