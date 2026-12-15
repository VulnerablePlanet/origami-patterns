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

Cualquier fallo (red, HTTP incluidos 404 de Pages y 429 por límite, JSON, manifiesto inválido, firma inválida, redirección a `http`, salto no permitido, host inicial no permitido, tope de saltos) MUST ser silencioso en el aviso automático y NEVER bloquear el arranque ni la interfaz. [P/M]
(Previously: citaba red, HTTP con 403/429 de la API y JSON)

#### Scenario: sin red
- GIVEN sin conexión
- WHEN se consulta
- THEN no hay aviso ni error visible

#### Scenario: respuesta malformada
- GIVEN JSON inválido
- WHEN se interpreta
- THEN se descarta sin pánico

#### Scenario: Pages devuelve 404 o 429
- GIVEN una respuesta 404 o 429 del feed
- WHEN se procesa
- THEN no hay aviso, ni error visible, ni reintento

#### Scenario: redirección a http
- GIVEN una redirección a `http://…`
- WHEN se procesa
- THEN se rechaza y no hay aviso ni error visible

#### Scenario: salto con credenciales, con puerto o tope superado
- GIVEN una redirección con userinfo o puerto, o una cadena mayor que el tope
- WHEN se procesa
- THEN no hay aviso ni error visible

#### Scenario: host inicial distinto
- GIVEN una URL inicial cuyo host no es el de `UPDATE_FEED_URL`
- WHEN se evalúa
- THEN se rechaza sin petición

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

El aviso MUST mostrar la versión nueva, y MUST ofrecer un enlace «Ver la versión» (campo `page`) solo si pasa `is_allowed_notice_url`. MUST NEVER descargar ni instalar SIN una acción explícita del usuario; «Actualizar ahora» MUST aparecer solo en instalaciones que lo admiten (ver `auto-update`). [M]
(Previously: «NEVER descargar ni instalar», con enlace `html_url` a la Release)

#### Scenario: hay versión nueva
- GIVEN un manifiesto con versión mayor y `page` permitido
- WHEN termina la consulta
- THEN se muestra aviso con «Ver la versión» y «No avisar de esta»

#### Scenario: enlace no permitido
- GIVEN un manifiesto con `page` que no pasa la validación
- WHEN termina la consulta
- THEN el aviso se muestra SIN «Ver la versión»

#### Scenario: sin acción
- GIVEN el aviso visible
- WHEN no hay acción del usuario
- THEN no se descarga ni instala nada

#### Scenario: botón de actualizar solo donde se puede
- GIVEN una instalación `.deb` o de desarrollo
- WHEN se muestra el aviso
- THEN no incluye «Actualizar ahora»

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

La consulta MUST ser una única petición GET por arranque a `UPDATE_FEED_URL` (manifiesto en GitHub Pages) y MUST leer solo `version`, `notes`, `pub_date`, el campo opcional `page` y `platforms`. MUST NOT consultar `api.github.com`. La lista de hosts permitidos se aplica solo a la URL inicial; las redirecciones siguen la regla de `auto-update` (https, sin credenciales ni puerto, con tope). [P]
(Previously: la fuente era `api.github.com/repos/…/releases/latest` y se leían `tag_name`, `html_url`, `draft` y `prerelease`)

#### Scenario: manifiesto válido
- GIVEN `{"version":"0.2.0","notes":"…","pub_date":"2026-12-01T00:00:00Z","page":"https://github.com/<owner>/<repo>/releases/tag/v0.2.0","platforms":{…}}`
- WHEN se interpreta
- THEN devuelve la versión `0.2.0` y el enlace `page`

#### Scenario: campos ausentes
- GIVEN un JSON sin `version` o con `version` no textual
- WHEN se interpreta
- THEN se descarta sin pánico

#### Scenario: sin `page`
- GIVEN un manifiesto válido sin `page`
- WHEN se interpreta
- THEN hay aviso, pero sin el botón «Ver la versión»

#### Scenario: una sola petición
- GIVEN `check_updates` activo
- WHEN arranca la app
- THEN se emite exactamente una petición al feed y ninguna a `api.github.com`

#### Scenario: 0 apariciones de la API
- GIVEN `client/src/update_check/` fuera de tests
- WHEN se busca `api.github.com`, `LATEST_RELEASE_URL`, `GITHUB_API_VERSION`, `parse_latest_release` o `RELEASE_REPO`
- THEN no hay ninguna [G]

### Requirement: solo releases publicadas y estables

El feed MUST contener solo versiones estables. Una `version` con sufijo de prelanzamiento MUST descartarse como si no hubiera versión nueva, y MUST ignorarse cualquier campo `draft`/`prerelease` residual. [P]
(Previously: se descartaban respuestas de la API con `draft: true` o `prerelease: true`)

#### Scenario: prelanzamiento en el manifiesto
- GIVEN un manifiesto con `version` `0.3.0-rc.1`
- WHEN se interpreta
- THEN no hay aviso

#### Scenario: versión estable
- GIVEN un manifiesto con `version` `0.3.0`, mayor que la local
- WHEN se interpreta
- THEN hay aviso

### Requirement: enlaces del aviso permitidos

`is_allowed_notice_url` MUST aceptar solo `https://github.com/<seg>/<seg>/releases/tag/v<versión del manifiesto>`, con host EXACTO `github.com`, segmentos `<seg>` de `[A-Za-z0-9._-]`, sin userinfo, sin puerto, sin `..` y sin `\`. El binario MUST NOT contener el nombre del repositorio (la regla es genérica). [P]

#### Scenario: página de la Release de la versión
- GIVEN `https://github.com/<owner>/<repo>/releases/tag/v0.2.0` y un manifiesto con `version` `0.2.0`
- WHEN se valida
- THEN es aceptado

#### Scenario: etiqueta de otra versión o ruta distinta
- GIVEN `…/releases/tag/v0.1.0` con un manifiesto `0.2.0`, o una ruta que no es `/releases/tag/v…`, o el sitio de Pages
- WHEN se valida
- THEN es rechazado

#### Scenario: host disfrazado
- GIVEN `https://github.com.evil.example/…` o `https://github.com@evil.example/…`
- WHEN se valida
- THEN es rechazado

#### Scenario: http, puerto, credenciales o escape de ruta
- GIVEN `http://…`, `https://host:8443/…`, `https://u:p@host/…` o `https://host/../x`
- WHEN se valida
- THEN es rechazado
