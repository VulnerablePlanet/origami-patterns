# fold-sequence-bench Specification

## Purpose

Banco de medición reproducible del corpus complejo, con criterios fijados antes de medir. Gatea la fase 3.

## Requirements

### Requirement: corpus del banco

El banco MUST cubrir como mínimo el dragón asignado, Hu Tao, GenericMan16, Bookman y los checkerboards que aporte el usuario. Añadir un patrón al corpus MUST NOT exigir tocar el código de las métricas. [M]

#### Scenario: corpus completo
- GIVEN el banco ejecutado
- WHEN termina
- THEN hay una fila por cada patrón del corpus, o un motivo explícito de omisión

#### Scenario: patrón nuevo
- GIVEN un fichero de patrón añadido al directorio del corpus
- WHEN se ejecuta el banco
- THEN aparece medido sin cambios de código

### Requirement: métricas

Por patrón, el banco MUST informar: porcentaje de la barra en tramos aproximados, estirado p99 del largo de arista, porcentaje de fotogramas con traspaso y tiempo de cálculo. [M]

#### Scenario: informe
- GIVEN una medición terminada
- WHEN se emite el informe
- THEN cada fila incluye las cuatro métricas con unidades

#### Scenario: la barra siempre llega al 100 %
- GIVEN cualquier patrón del corpus
- WHEN se mide
- THEN la pista cubre la barra hasta el 100 %, o la fila lo marca como fallo

### Requirement: criterios fijados antes de medir

Los criterios de aceptación (umbrales por métrica) MUST fijarse y commitearse ANTES de la primera medición, y MUST NOT cambiarse tras ver los resultados sin un commit aparte que lo justifique. [P]

#### Scenario: orden de commits
- GIVEN el historial de la rama
- WHEN se compara el commit de criterios con el de la primera medición
- THEN el de criterios es anterior

### Requirement: un límite superado abre una investigación

Los criterios son OBJETIVOS de calidad, no un límite para el usuario. La app MUST NOT rechazar, ocultar ni bloquear un patrón por no cumplirlos. Cada criterio que un patrón incumpla MUST llevar en el informe la causa medida (o «causa sin identificar», nunca una supuesta) y las soluciones evaluadas con su coste y su riesgo. MUST NOT relajarse un umbral para dar por bueno un patrón. [M]

#### Scenario: patrón que incumple
- GIVEN un patrón cuyo estirado p99 supera el objetivo
- WHEN se emite el informe
- THEN su fila dice qué tramos y operaciones lo causan y qué soluciones se evaluaron
- AND la app sigue abriendo y plegando ese patrón

### Requirement: banco ignorado por defecto y reproducible

El banco MUST ser `#[ignore]` y MUST NOT ejecutarse en el CI por defecto. MUST ser reproducible: mismo corpus y mismo comando dan el mismo informe dentro de la tolerancia medida entre plataformas, no bit a bit. MUST NOT compararse con huellas exactas. [M]

#### Scenario: CI por defecto
- GIVEN `cargo test --workspace --exclude client --profile ci`
- WHEN corre
- THEN el banco no se ejecuta

#### Scenario: repetición
- GIVEN dos ejecuciones del banco en la misma plataforma
- WHEN se comparan los informes
- THEN coinciden dentro de la tolerancia declarada

### Requirement: detección del veto rígido

El banco MUST registrar si algún patrón del corpus fue vetado por la validación rígida antes de abrir el 3D. Si ocurre, MUST marcarlo como bloqueo que reabre la decisión del veto rígido. [M]

#### Scenario: patrón vetado
- GIVEN un patrón cuyo rígido tiene traspaso intermedio
- WHEN se mide
- THEN la fila lo marca como «vetado por el rígido»
