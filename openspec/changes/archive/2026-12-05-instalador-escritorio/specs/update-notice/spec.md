# update-notice Specification

## Purpose

Etapa 1 de actualización: aviso de versión nueva consultando las Releases. [P] puro, [M] manual.

## Requirements

### Requirement: comparación de versiones

`is_newer(actual, remota)` MUST comparar semver y MUST ignorar el prefijo `v`; prelanzamientos son anteriores a su versión final. [P]

#### Scenario: más nueva
- GIVEN actual `0.1.0` y remota `v0.2.0`
- WHEN se compara
- THEN es más nueva

#### Scenario: igual o anterior
- GIVEN remota `0.1.0` o `0.0.9` con actual `0.1.0`
- WHEN se compara
- THEN no es más nueva

#### Scenario: versión inválida
- GIVEN remota `latest`
- WHEN se compara
- THEN devuelve falso sin pánico

### Requirement: silencio sin red o con error

Cualquier fallo (red, HTTP, JSON) MUST ser silencioso y NEVER bloquear el arranque ni la interfaz. [P/M]

#### Scenario: sin red
- GIVEN sin conexión
- WHEN se consulta
- THEN no hay aviso ni error visible

#### Scenario: respuesta malformada
- GIVEN JSON inválido
- WHEN se interpreta
- THEN se descarta sin pánico

### Requirement: ajuste desactivable

`AppSettings.check_updates` MUST existir con `#[serde(default)]` (por defecto activo); si es falso, MUST NOT hacerse ninguna petición. [P]

#### Scenario: config antigua
- GIVEN un `config.json` sin `check_updates`
- WHEN se lee
- THEN carga y vale activo

#### Scenario: apagado
- GIVEN `check_updates = false`
- WHEN arranca
- THEN no se lanza consulta

### Requirement: aviso sin acción automática

El aviso MUST mostrar la versión nueva y un enlace a la Release, y NEVER descargar ni instalar. [M]

#### Scenario: hay versión nueva
- GIVEN una Release más nueva
- WHEN termina la consulta
- THEN se muestra aviso con enlace

### Requirement: el aviso se ve y no caduca solo

Un aviso de versión nueva MUST quedar PENDIENTE, sin caducar, hasta que la pantalla de proyectos esté visible (enseguida, o al volver del editor), y una vez visible MUST NOT caducar por tiempo: sigue en pantalla hasta que el usuario pulse «Ver la versión», «No avisar de esta» o lo cierre. Cerrarlo sin «No avisar de esta» MUST ocultarlo solo en esa sesión (no guarda `dismissed_update`; el siguiente arranque vuelve a avisar). Si el usuario apaga la casilla «Avisar de versiones nuevas» (y el ajuste se guarda) con el aviso pendiente o visible, MUST desaparecer. Los demás avisos MUST NOT cambiar su caducidad. [P]

#### Scenario: la respuesta llega con el usuario en el editor
- GIVEN la consulta termina estando el usuario en el editor
- WHEN pasa mucho tiempo y vuelve a la lista de proyectos
- THEN el aviso se muestra entonces, con sus dos botones

#### Scenario: sin caducidad
- GIVEN el aviso visible
- WHEN pasan muchos más de 20 s
- THEN sigue en pantalla

#### Scenario: cerrar no descarta
- GIVEN el aviso visible
- WHEN el usuario lo cierra con la X
- THEN no se guarda `dismissed_update` y el siguiente arranque vuelve a avisar

#### Scenario: apagar la casilla
- GIVEN el aviso pendiente o visible
- WHEN el usuario apaga «Avisar de versiones nuevas» y se guarda
- THEN el aviso desaparece

### Requirement: solo escritorio

La web MUST NOT hacer la consulta. [G]

#### Scenario: build wasm
- GIVEN el cliente compilado para wasm32
- WHEN se inicia
- THEN el módulo de consulta no está compilado
