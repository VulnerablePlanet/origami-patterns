# fold-refinement Specification

## Purpose

Cuándo arranca, se avisa, se pausa y se libera el afinado NEB del plegado 3D. Solo arranca si aporta y con un coste acotado. Decisión del usuario (2026-12-11).

## Requirements

### Requirement: el afinado arranca solo si aporta

El afinado MUST NOT arrancar cuando la pista de etapas vaya a gobernar la malla del papel (`figure.drives`). MUST NOT arrancar si su ancla no es válida. En los demás casos MAY arrancar, sujeto al tope de coste. La decisión MUST tomarse antes de gastar cálculo de afinado. [S]

#### Scenario: la pista gobierna
- GIVEN una figura certificada cuya pista es recorrible (`figure.drives`)
- WHEN se construye el 3D
- THEN no se crea ninguna tarea de afinado y gobierna la pista

#### Scenario: sin figura y con ancla válida
- GIVEN un patrón sin pista que gobierne y con ancla válida, bajo el tope
- WHEN se construye el 3D
- THEN el afinado arranca

#### Scenario: ancla no válida
- GIVEN un patrón cuyo ancla estira más que `ANCHOR_TOLERANCE`
- WHEN se construye el 3D
- THEN el afinado no arranca y no se muestra aviso de coste

### Requirement: tope de coste estimado

`engine` MUST exponer una estimación del coste del afinado antes de arrancarlo. Si la estimación supera el tope (entre 1 y 2 minutos; el valor exacto lo fija el design), el afinado MUST NOT arrancar. La política (arrancar o no) MUST decidirla `client`; `client` MUST NOT reimplementar la estimación. [P]

#### Scenario: por encima del tope
- GIVEN un patrón cuya estimación supera el tope
- WHEN se decide si arrancar el afinado
- THEN no arranca y se muestra el aviso del siguiente requisito

#### Scenario: estimación contra mediciones
- GIVEN el waterbomb y Hu Tao con su coste real medido
- WHEN se calcula la estimación
- THEN el waterbomb queda bajo el tope y Hu Tao por encima, y el error relativo respecto al coste medido lo fija el banco antes de medir

### Requirement: aviso en español llano

Al no arrancar por coste, el panel «Plegado» MUST mostrar un aviso en español llano que diga que no se afina por ser demasiado costoso. El aviso MUST NOT usar jerga («NEB», «XPBD») ni aparecer cuando el afinado no arranca por otra causa (pista al mando). El plegado MUST seguir mostrándose sin afinar. [S]

#### Scenario: aviso visible
- GIVEN un afinado descartado por coste
- WHEN se pinta el panel «Plegado»
- THEN aparece el aviso en español llano y el modelo 3D sigue visible

#### Scenario: sin aviso si gobierna la pista
- GIVEN un afinado no arrancado porque gobierna la pista
- WHEN se pinta el panel
- THEN no aparece el aviso de coste

### Requirement: liberar el trabajo si se pausa para siempre

Si el afinado queda pausado sin posibilidad de reanudarse (se sale de la vista, se carga otro modelo o se descarta la sesión), MUST liberar su memoria y su tarea. MUST NOT quedar trabajo de afinado vivo sin consumidor. [S]

#### Scenario: se descarta el modelo
- GIVEN un afinado en curso
- WHEN el usuario carga otro modelo o sale de la vista 3D
- THEN la tarea y su memoria quedan liberadas y no hay ningún afinado activo

#### Scenario: pausa reanudable
- GIVEN un afinado pausado que aún puede reanudarse
- WHEN el usuario vuelve a la vista
- THEN conserva su estado y reanuda sin recomenzar

### Requirement: se conserva la ganancia medida del waterbomb

El afinado MUST seguir llevando el waterbomb de 12,95 % de deformación a 0,00 %. [M]

#### Scenario: waterbomb
- GIVEN el waterbomb, sin pista que gobierne y bajo el tope
- WHEN el afinado termina
- THEN la deformación de extremo es 0,00 % (con la tolerancia medida entre plataformas, no bit a bit)
