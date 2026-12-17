# fold-sequence-stages Specification

## Purpose

Reducir las etapas aproximadas de la secuencia de plegado. El enfoque lo eligieron los datos del banco (partes H e I de `investigacion-posturas.md`): el RESCATE con caras rígidas (Mf), aprobado por el usuario el 2026-12-16. Los umbrales del banco NO se fijan aquí: se fijan en los criterios del banco antes de medir.

## Requirements

### Requirement: la barra siempre llega al 100 %

La pista MUST llegar siempre al 100 % de la barra, también si algún tramo cae al respaldo aproximado. Ninguna mejora MUST dejar la barra sin completar. [S]

#### Scenario: respaldo aproximado
- GIVEN un patrón donde una etapa no se realiza por hitos
- WHEN se construye la pista
- THEN el tramo cae al aproximado y la barra llega al 100 %

#### Scenario: corpus completo
- GIVEN el corpus del banco
- WHEN se construye la pista de cada patrón
- THEN todas llegan al 100 % [M]

### Requirement: lo aproximado sigue marcado

Todo tramo aproximado MUST seguir marcado como tal en la barra y en las etiquetas de etapa. MUST NOT presentarse como etapa certificada. [S]

#### Scenario: marca visible
- GIVEN una pista con un tramo aproximado
- WHEN se pinta la barra
- THEN ese tramo lleva la marca de aproximado

#### Scenario: etapa certificada sin marca
- GIVEN un tramo realizado por hitos certificados
- WHEN se pinta la barra
- THEN no lleva la marca

### Requirement: sin regresión de cobertura

La cobertura del arnés de etapas (26/28) MUST NOT bajar: todo patrón que hoy completa sin aproximado MUST seguir completando sin aproximado. [M]

#### Scenario: arnés de cobertura
- GIVEN `stage_coverage_test` ejecutado
- WHEN termina
- THEN cubre al menos 26 de 28 y ningún patrón que hoy completaba pasa a aproximado

### Requirement: mejora medida contra los criterios del banco

Tras la fase 3, el porcentaje de barra aproximado y el estirado p99 del corpus MUST ser menores que antes de ella, y MUST cumplir los umbrales de los criterios del banco. Esos umbrales se fijan en los criterios del banco antes de medir, no en este spec. [M]

#### Scenario: Bookman y dragón
- GIVEN el estado previo medido (Bookman 6 etapas aproximadas, dragón 3)
- WHEN se mide tras la fase 3
- THEN el porcentaje aproximado y el estirado p99 mejoran respecto a la medición previa y cumplen los criterios

#### Scenario: la mejora no la oculta el traspaso
- GIVEN una etapa mejorada
- WHEN se mide
- THEN el porcentaje de fotogramas con traspaso se informa y no empeora respecto al criterio del banco

### Requirement: rescate con caras rígidas antes de interpolar

Una etapa que no llega a su hito por la marcha normal (tope por etapa agotado, o fallida sin fusión que la rescate) MUST intentar una vez el rescate Mf antes de caer a la interpolación. El rescate es un muelle de posición hacia el hito menos plegado, con las bisagras de cara 100 veces más rígidas que las de pliegue SOLO en ese intento. [S]

#### Scenario: el rescate certifica
- GIVEN una etapa cuyo rescate llega al hito estirando ≤ 5e-3 y sin saltos
- WHEN se construye la pista
- THEN la etapa sale como física, sin marca de aproximado

#### Scenario: el rescate mejora pero no certifica
- GIVEN una etapa cuyo rescate llega al hito estirando entre 5e-3 y 0,1, y menos que la interpolación
- WHEN se construye la pista
- THEN el tramo sale con el movimiento del rescate, MARCADO como aproximado y con la causa del fallo físico original

#### Scenario: respaldo si el rescate no mejora
- GIVEN una etapa cuyo rescate no llega, salta, estira más de 0,1 o estira más que la interpolación
- WHEN se construye la pista
- THEN el tramo es exactamente la interpolación de hoy

#### Scenario: tope propio del rescate
- GIVEN un rescate que gasta más que su tope propio de unidades
- WHEN se agota
- THEN la etapa sale por la interpolación y la barra llega al 100 %

#### Scenario: sin rescate con el tope de la pista agotado
- GIVEN una pista que agotó el tope del modo por etapas
- WHEN quedan etapas sin terminar
- THEN van a la interpolación sin intentar el rescate

### Requirement: la marcha normal no cambia

Las etapas que llegan por la marcha normal MUST salir idénticas, con las mismas unidades: el rescate y su `kf` no tocan los `Params` de la marcha, del afinado ni del acercamiento. [S]

#### Scenario: grulla con y sin rescate
- GIVEN la grulla por etapas
- WHEN se calcula con el rescate y sin él
- THEN las dos pistas son iguales bit a bit y gastan las mismas unidades

#### Scenario: controles del banco
- GIVEN la grulla y el 3x3_SC en el banco
- WHEN se miden con Mf
- THEN dan las mismas unidades y la misma pista que en la base [M]

### Requirement: rescate determinista

La pista con rescate MUST ser la misma con cualquier número de hilos. [S]

#### Scenario: hilos
- GIVEN una etapa que pasa por el rescate
- WHEN se calcula con 1 y con 4 hilos
- THEN las pistas y las unidades son iguales
