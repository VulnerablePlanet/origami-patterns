# fold-3d-responsiveness Specification

## Purpose

El trabajo 3D pesado no congela la interfaz y se puede cancelar, en escritorio y en la web.

## Requirements

### Requirement: la UI responde durante el cálculo

Mientras se construye el 3D de un patrón grande, la interfaz MUST seguir respondiendo: el lienzo se repinta y los controles reaccionan. El cálculo pesado MUST NOT ejecutarse en el hilo principal en la web. Con Hu Tao en la web, ningún fotograma MUST bloquearse más de un umbral fijado en el banco antes de medir. [B]

#### Scenario: Hu Tao en la web
- GIVEN Hu Tao cargado en el cliente web
- WHEN se pulsa «Simular en 3D»
- THEN la pestaña sigue respondiendo (se puede pulsar y desplazar) y se muestra «calculando»

#### Scenario: escritorio
- GIVEN el cliente de escritorio y un patrón grande
- WHEN se construye el 3D
- THEN la UI no se bloquea durante el cálculo [S]

### Requirement: cancelación del cálculo

Mientras dure el cálculo MUST ofrecerse «Cancelar». Al cancelar, el cálculo MUST detenerse, liberar su trabajo, dejar el modelo 3D anterior intacto y no modificar el documento. La cancelación MUST funcionar en escritorio y en la web. [S] [B]

#### Scenario: cancelar en la web
- GIVEN un cálculo de Hu Tao en curso en la web
- WHEN el usuario pulsa «Cancelar»
- THEN el cálculo se detiene en un tiempo acotado y la UI vuelve al estado previo sin modelo parcial

#### Scenario: cancelar en escritorio
- GIVEN un cálculo en curso en escritorio
- WHEN el usuario pulsa «Cancelar»
- THEN no queda tarea viva y el documento y la pila de deshacer no cambian

#### Scenario: cancelar sin cálculo
- GIVEN ningún cálculo en curso
- WHEN se evalúa la visibilidad de «Cancelar»
- THEN el botón no se ofrece [P]

### Requirement: resultado de un cálculo cancelado

El resultado de un cálculo cancelado o sustituido MUST descartarse y MUST NOT aplicarse al modelo mostrado. [S]

#### Scenario: resultado tardío
- GIVEN un cálculo cancelado cuyo resultado llega después
- WHEN se procesa
- THEN no cambia el modelo ni el panel «Plegado»

### Requirement: sin regresión del resultado

Mover el cálculo fuera del hilo principal MUST NOT cambiar el resultado de la construcción: mismo veredicto y misma malla dentro de la tolerancia medida entre plataformas. [S]

#### Scenario: mismo resultado
- GIVEN un patrón que pliega (waterbomb)
- WHEN se construye antes y después del cambio
- THEN veredicto idéntico y malla igual dentro de la tolerancia
