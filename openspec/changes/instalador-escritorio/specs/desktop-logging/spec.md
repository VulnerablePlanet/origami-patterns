# desktop-logging Specification

## Purpose

Release sin consola, registros a archivo rotados y pánicos registrados. [P] puro, [M] manual.

## Requirements

### Requirement: sin consola en release

Un build sin `debug_assertions` en Windows MUST usar el subsistema `windows`; debug y `cargo run` MUST conservar consola. [G][M]

#### Scenario: release Windows
- GIVEN el `.exe` instalado
- WHEN se lanza por doble clic
- THEN no aparece ventana de consola

#### Scenario: desarrollo
- GIVEN `cargo run -p client`
- WHEN arranca
- THEN la salida va a la consola como hoy

### Requirement: registros en `data_local_dir()/Origami Patterns/logs`

Los registros MUST escribirse fuera de INSTDIR, con un archivo por arranque. [P]

#### Scenario: ruta del registro
- GIVEN un directorio de datos local
- WHEN se calcula la ruta del registro
- THEN es `<data_local_dir>/Origami Patterns/logs/<marca>.log`

### Requirement: rotación por arranque

Se MUST conservar como máximo N archivos (los más recientes) y borrar el resto. [P]

#### Scenario: exceso de archivos
- GIVEN N+3 registros previos
- WHEN arranca la aplicación
- THEN quedan N, los más recientes

#### Scenario: carpeta inexistente
- GIVEN que `logs` no existe
- WHEN se rota
- THEN se crea y no hay error

### Requirement: hook de pánico

Un pánico MUST escribir mensaje, ubicación y traza en el registro antes de terminar. [P/M]

#### Scenario: pánico
- GIVEN el hook instalado
- WHEN ocurre un `panic!`
- THEN el registro contiene el mensaje y la ubicación

### Requirement: fallo del registro no fatal

Si el archivo no se puede crear, la aplicación MUST arrancar igualmente. [P]

#### Scenario: carpeta de solo lectura
- GIVEN un destino no escribible
- WHEN se inicializa el registro
- THEN la aplicación continúa sin registro a archivo
