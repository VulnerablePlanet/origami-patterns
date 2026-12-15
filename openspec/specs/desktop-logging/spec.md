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

### Requirement: registros en `Origami Patterns/logs` del directorio de estado o de datos local

Los registros MUST escribirse fuera de INSTDIR, con un archivo por arranque. La base es `state_dir()` si la plataforma lo ofrece (Linux: `~/.local/state`) y, si no, `data_local_dir()` (Windows). [P]

#### Scenario: ruta del registro en Windows
- GIVEN un directorio de datos local y ningún directorio de estado
- WHEN se calcula la ruta del registro
- THEN es `<data_local_dir>/Origami Patterns/logs/<marca>.log`

#### Scenario: ruta del registro en Linux
- GIVEN un directorio de estado y uno de datos local
- WHEN se calcula la ruta del registro
- THEN es `<state_dir>/Origami Patterns/logs/<marca>.log` (el estado manda sobre los datos)

#### Scenario: sin directorio de estado
- GIVEN solo un directorio de datos local
- WHEN se calcula la ruta del registro
- THEN cae a `<data_local_dir>/Origami Patterns/logs/<marca>.log`

#### Scenario: sin ningún directorio
- GIVEN ni estado ni datos local
- WHEN se calcula la ruta del registro
- THEN no hay registro a archivo y la aplicación arranca igualmente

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

Un pánico MUST escribir mensaje, ubicación y traza en el registro antes de terminar. Esto MUST verificarse con un test de integración en proceso propio (inicializa el registro en un directorio temporal, instala el hook y provoca un pánico capturado) y con una guarda que compruebe que `main.rs` instala el hook. [P][G]
(Previously: [P/M] sin prueba real del cableado)

#### Scenario: pánico
- GIVEN el hook instalado
- WHEN ocurre un `panic!`
- THEN el registro contiene el mensaje y la ubicación

#### Scenario: la traza queda registrada
- GIVEN el hook instalado y un registro en un directorio temporal
- WHEN ocurre un pánico capturado con `catch_unwind`
- THEN el archivo de registro contiene el mensaje, la ubicación (archivo y línea) y una sección de traza

#### Scenario: el test corre en proceso propio
- GIVEN `client/tests/panic_log.rs`
- WHEN se ejecuta `cargo test -p client --test panic_log`
- THEN corre como binario de integración propio, sin compartir el hook global con otros tests

#### Scenario: el test detecta un hook roto
- GIVEN una mutación que quita la escritura de la traza del hook
- WHEN corre el test
- THEN falla

#### Scenario: main.rs instala el hook
- GIVEN el código de `main.rs`
- WHEN corre la guarda de texto
- THEN encuentra la instalación del hook de pánico tras inicializar el registro; una copia mutada sin ella hace fallar la guarda [G]

### Requirement: fallo del registro no fatal

Si el archivo no se puede crear, la aplicación MUST arrancar igualmente. [P]

#### Scenario: carpeta de solo lectura
- GIVEN un destino no escribible
- WHEN se inicializa el registro
- THEN la aplicación continúa sin registro a archivo
