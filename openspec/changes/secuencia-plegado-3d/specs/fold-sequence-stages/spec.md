# fold-sequence-stages Specification

## Purpose

Reducir las etapas aproximadas de la secuencia de plegado. El enfoque (calendario por profundidad de capa y/o maniobras ORIZU) lo eligen los datos del banco; aquí solo van los requisitos válidos sea cual sea. Los umbrales numéricos NO se fijan aquí: se fijan en los criterios del banco antes de medir.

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
