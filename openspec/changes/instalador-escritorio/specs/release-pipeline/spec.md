# release-pipeline Specification

## Purpose

Una etiqueta `vX.Y.Z` produce paquetes y una Release de GitLab con SHA-256. [P] puro, [G] guarda sobre `.gitlab-ci.yml`, [CI] verificable solo en CI.

## Requirements

### Requirement: etiqueta igual a versión

`tag_matches(tag, version)` MUST aceptar solo `v<version>` y el pipeline MUST fallar si difiere. [P][CI]

#### Scenario: coincide
- GIVEN etiqueta `v0.2.0` y versión `0.2.0`
- WHEN se comprueba
- THEN es válida

#### Scenario: no coincide
- GIVEN etiqueta `v0.2.1` y versión `0.2.0`
- WHEN corre el pipeline
- THEN falla antes de empaquetar

#### Scenario: etiqueta ajena al formato
- GIVEN etiqueta `foo`
- WHEN se evalúa
- THEN no dispara el release

### Requirement: jobs existentes intactos

En etiquetas, los jobs existentes MUST excluirse y en ramas MUST seguir igual; los jobs de release MUST NOT correr fuera de etiquetas protegidas. [G]

#### Scenario: rama
- GIVEN un push de rama
- WHEN se evalúa `.gitlab-ci.yml`
- THEN los 9 jobs corren y ningún `package:*`/`release:*`

#### Scenario: etiqueta
- GIVEN una etiqueta `vX.Y.Z`
- WHEN se evalúa
- THEN corren `package:windows`, `package:linux` y `release:publish`

### Requirement: paquetes por plataforma

`package:windows` (runner shell) MUST producir `.exe`; `package:linux` (`ubuntu:22.04`) MUST producir `.deb` y AppImage. [CI]

#### Scenario: artefactos
- GIVEN una etiqueta válida
- WHEN terminan los jobs
- THEN existen `.exe`, `.deb` y `.AppImage`

### Requirement: licencias generadas y vigiladas

`THIRD_PARTY_LICENSES.html` MUST generarse con cargo-about contra una lista de licencias aceptadas; una no aceptada MUST hacer fallar el job. No se versiona. [CI][G]

#### Scenario: licencia no aceptada
- GIVEN una dependencia con licencia fuera de la lista
- WHEN corre cargo-about
- THEN el job falla

#### Scenario: archivo no versionado
- GIVEN el repo
- WHEN se lista el árbol
- THEN `THIRD_PARTY_LICENSES.html` está en `.gitignore` [G]

### Requirement: Release con sumas

`release:publish` MUST crear la Release con los paquetes y un archivo SHA-256 por paquete. [CI]

#### Scenario: sumas
- GIVEN paquetes publicados
- WHEN se descarga una suma
- THEN coincide con el paquete

### Requirement: runner protegido

El job shell MUST ejecutarse solo en etiquetas protegidas (`run_untagged=false`). [G][M]

#### Scenario: rama sin proteger
- GIVEN una rama cualquiera
- WHEN se evalúa
- THEN `package:windows` no se crea
