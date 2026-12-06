# update-notice Specification

## Purpose

Etapa 1 de actualización: aviso de versión nueva consultando la última Release de GitHub. [P] puro, [M] manual.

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

Cualquier fallo (red, HTTP incluidos 403 y 429 por límite de peticiones, JSON) MUST ser silencioso y NEVER bloquear el arranque ni la interfaz. [P/M]

#### Scenario: sin red
- GIVEN sin conexión
- WHEN se consulta
- THEN no hay aviso ni error visible

#### Scenario: respuesta malformada
- GIVEN JSON inválido
- WHEN se interpreta
- THEN se descarta sin pánico

#### Scenario: límite de peticiones
- GIVEN una respuesta 403 o 429 de la API
- WHEN se procesa
- THEN no hay aviso, ni error visible, ni reintento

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

El aviso MUST mostrar la versión nueva y un enlace (`html_url`) a la Release que pase `is_allowed_release_url`, y NEVER descargar ni instalar. [M]

#### Scenario: hay versión nueva
- GIVEN una Release publicada más nueva con enlace permitido
- WHEN termina la consulta
- THEN se muestra aviso con enlace

#### Scenario: enlace no permitido
- GIVEN una Release más nueva cuyo `html_url` no pasa la validación
- WHEN termina la consulta
- THEN no hay aviso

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

### Requirement: origen del feed

La consulta MUST ser una única petición GET por arranque a `https://api.github.com/repos/VulnerablePlanet/origami-patterns/releases/latest`, y MUST leer solo `tag_name`, `html_url`, `draft` y `prerelease`. [P]

#### Scenario: respuesta válida
- GIVEN `{"tag_name":"v0.2.0","html_url":"https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0","draft":false,"prerelease":false}`
- WHEN se interpreta
- THEN devuelve etiqueta `v0.2.0` y ese enlace

#### Scenario: campos ausentes
- GIVEN un JSON sin `tag_name` o con `html_url` no textual
- WHEN se interpreta
- THEN se descarta sin pánico

### Requirement: solo releases publicadas y estables

Una respuesta con `draft: true` o `prerelease: true` MUST descartarse como si no hubiera versión nueva. [P]

#### Scenario: borrador
- GIVEN `draft: true`
- WHEN se interpreta
- THEN no hay aviso

#### Scenario: prelanzamiento
- GIVEN `prerelease: true`
- WHEN se interpreta
- THEN no hay aviso

### Requirement: enlaces del repo permitidos

`is_allowed_release_url` MUST aceptar solo `https://github.com/VulnerablePlanet/origami-patterns/…`: host EXACTO `github.com` (sin userinfo ni puerto) y prefijo de ruta `/VulnerablePlanet/origami-patterns/`. [P]

#### Scenario: enlace del repo
- GIVEN `https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0`
- WHEN se valida
- THEN es aceptado

#### Scenario: otro repo del mismo host
- GIVEN `https://github.com/otro/repo/releases/tag/v0.2.0`
- WHEN se valida
- THEN es rechazado

#### Scenario: host disfrazado
- GIVEN `https://github.com.evil.example/VulnerablePlanet/origami-patterns/` o `https://github.com@evil.example/…` o `http://github.com/…`
- WHEN se valida
- THEN es rechazado

#### Scenario: prefijo parecido
- GIVEN `https://github.com/VulnerablePlanet/origami-patterns-fork/releases`
- WHEN se valida
- THEN es rechazado
