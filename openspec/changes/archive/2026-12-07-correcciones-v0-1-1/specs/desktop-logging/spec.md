# Delta for desktop-logging

## MODIFIED Requirements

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
