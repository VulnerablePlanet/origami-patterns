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

### Requirement: solo escritorio

La web MUST NOT hacer la consulta. [G]

#### Scenario: build wasm
- GIVEN el cliente compilado para wasm32
- WHEN se inicia
- THEN el módulo de consulta no está compilado
