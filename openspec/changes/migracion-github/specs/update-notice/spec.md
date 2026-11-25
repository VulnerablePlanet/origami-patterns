# Delta for update-notice

> Base: `openspec/changes/instalador-escritorio/specs/update-notice/spec.md`, cambio aún SIN archivar. Los requisitos no citados aquí (comparación de versiones, ajuste desactivable, el aviso se ve y no caduca solo, solo escritorio) NO cambian. [P] puro, [M] manual.

## ADDED Requirements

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

## MODIFIED Requirements

### Requirement: silencio sin red o con error

Cualquier fallo (red, HTTP incluidos 403 y 429 por límite de peticiones, JSON) MUST ser silencioso y NEVER bloquear el arranque ni la interfaz. [P/M]
(Previously: no citaba el límite de peticiones de la API de GitHub)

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

### Requirement: aviso sin acción automática

El aviso MUST mostrar la versión nueva y un enlace (`html_url`) a la Release que pase `is_allowed_release_url`, y NEVER descargar ni instalar. [M]
(Previously: enlace a la Release sin restricción de repo, ya que el origen era GitLab)

#### Scenario: hay versión nueva
- GIVEN una Release publicada más nueva con enlace permitido
- WHEN termina la consulta
- THEN se muestra aviso con enlace

#### Scenario: enlace no permitido
- GIVEN una Release más nueva cuyo `html_url` no pasa la validación
- WHEN termina la consulta
- THEN no hay aviso
