# linux-desktop-integration Specification

## Purpose

En AppImage, registrar `.desktop` y MIME en `~/.local/share` de forma idempotente. [P] puro, [M] manual.

## Requirements

### Requirement: plan de registro

`plan_registration` MUST producir la lista de archivos a escribir según el estado actual, y vacía si ya está al día. [P]

#### Scenario: primera ejecución
- GIVEN que no existen `.desktop` ni XML
- WHEN se planifica
- THEN el plan escribe ambos y actualiza las bases de datos

#### Scenario: idempotencia
- GIVEN archivos ya correctos con el AppImage en la misma ruta
- WHEN se planifica
- THEN el plan está vacío

#### Scenario: AppImage movido
- GIVEN un `.desktop` con `Exec` a otra ruta
- WHEN se planifica
- THEN el plan reescribe el `.desktop`

### Requirement: citado de `Exec`

`quote_exec_arg` MUST citar según la especificación Desktop Entry (espacios, comillas, `$`, `%` como `%%`). [P]

#### Scenario: ruta con espacios
- GIVEN `/home/u/My Apps/o.AppImage`
- WHEN se cita
- THEN el resultado es un único argumento válido de `Exec`

#### Scenario: porcentaje
- GIVEN una ruta con `%`
- WHEN se cita
- THEN el `%` sale como `%%`

### Requirement: solo en AppImage, fuente única del MIME

Solo MUST ejecutarse cuando existe `APPIMAGE`; el XML MUST venir de `packaging/linux/origami-patterns.xml`, compartido con el `.deb`. [P][G]

#### Scenario: fuera de AppImage
- GIVEN `APPIMAGE` sin definir
- WHEN arranca
- THEN no se escribe nada

#### Scenario: un solo XML
- GIVEN el repo
- WHEN se buscan definiciones MIME
- THEN existe un único XML y el cliente lo incluye desde ahí [G]

### Requirement: no robar predeterminados

El `.desktop` MUST declarar `.origami` y MAY declarar los demás formatos sin fijarlos como predeterminados. [G]

#### Scenario: otros formatos
- GIVEN el `.desktop` generado
- WHEN se inspecciona
- THEN no escribe entradas en `mimeapps.list`
