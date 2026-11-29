# Delta for release-pipeline

> Base: `openspec/changes/instalador-escritorio/specs/release-pipeline/spec.md`, cambio aún SIN archivar. Este delta se aplica sobre ella tras archivarlo. Sustituye GitLab CI por `.github/workflows/release.yml`. [P] puro, [G] guarda sobre los workflows, [CI] solo en Actions.

## ADDED Requirements

### Requirement: publicación como borrador y al final

`publish` MUST crear la Release como borrador con `gh release create --draft`, subir todos los assets y SOLO entonces publicarla, de modo que `releases/latest` nunca devuelva una Release a medias. Su fallo MUST dejar la Release en borrador. [CI]

#### Scenario: publicación completa
- GIVEN los paquetes y sumas de ambas plataformas
- WHEN corre `publish`
- THEN la Release pasa a publicada con todos los assets y `releases/latest` la devuelve

#### Scenario: falla la subida
- GIVEN un asset que no se sube
- WHEN falla `publish`
- THEN la Release sigue en borrador y `releases/latest` devuelve la anterior

### Requirement: ensayo sin publicación

`release.yml` MUST admitir `workflow_dispatch` SIN entradas (no hay `dry_run`) y MUST publicar SOLO con el push de una etiqueta `vX.Y.Z`: `publish` MUST NOT correr ni crearse ninguna Release o etiqueta en un `workflow_dispatch`, valga lo que valga cualquier entrada. Lanzado a mano, MUST empaquetar y dejar los instaladores como artefactos. [G][CI]

#### Scenario: ensayo
- GIVEN un `workflow_dispatch` sobre `staging`
- WHEN termina
- THEN existen `.exe`, `.deb`, AppImage y `.sha256` como artefactos y `publish` figura omitido

#### Scenario: ensayo sobre una etiqueta
- GIVEN un `workflow_dispatch` lanzado con `--ref` de una etiqueta
- WHEN se evalúa
- THEN `publish` no corre

#### Scenario: sin entrada dry_run
- GIVEN `release.yml`
- WHEN se leen sus disparadores
- THEN `workflow_dispatch` no declara `inputs` y `publish` exige evento `push` de etiqueta [G]

### Requirement: sin rastro de GitLab ni runner propio

`release.yml` y `packaging/ci/upload.*` MUST NOT referenciar `CI_JOB_TOKEN`, `RELEASE_TOKEN`, el registro genérico de paquetes ni `self-hosted`. El único permiso `contents: write` MUST estar en `publish`; los demás jobs MUST declarar `contents: read`. Las acciones de terceros MUST fijarse por SHA. [G]

#### Scenario: permiso de escritura acotado
- GIVEN `release.yml`
- WHEN se leen los permisos de cada job
- THEN `contents: write` solo aparece en `publish` [G]

#### Scenario: restos de GitLab
- GIVEN el repo
- WHEN se buscan las cadenas prohibidas en `release.yml` y `upload.*`
- THEN no hay ninguna [G]

## MODIFIED Requirements

### Requirement: etiqueta igual a versión

`tag_matches(tag, version)` MUST aceptar solo `v<version>`. `release.yml` MUST dispararse solo con etiquetas `vX.Y.Z` y su job `check-tag` MUST fallar, antes de empaquetar, si la etiqueta difiere de la versión (compilando solo `version.rs` con `rustc --test`). [P][CI]
(Previously: la comprobación y el filtro de etiquetas vivían en `.gitlab-ci.yml`)

#### Scenario: coincide
- GIVEN etiqueta `v0.2.0` y versión `0.2.0`
- WHEN se comprueba
- THEN es válida

#### Scenario: no coincide
- GIVEN etiqueta `v0.2.1` y versión `0.2.0`
- WHEN corre `release.yml`
- THEN `check-tag` falla antes de empaquetar

#### Scenario: etiqueta ajena al formato
- GIVEN etiqueta `foo`
- WHEN se evalúa
- THEN no dispara el release

### Requirement: jobs existentes intactos

`ci.yml` MUST NOT correr en etiquetas y `release.yml` MUST NOT correr en ramas ni PR (salvo `workflow_dispatch`). Los jobs de empaquetado y `publish` MUST depender de `check-tag` y `licenses`. [G]
(Previously: se vigilaban reglas `workflow:rules` y `extends` de `.gitlab-ci.yml`)

#### Scenario: rama
- GIVEN un push o PR de rama
- WHEN se evalúan los workflows
- THEN corre `ci.yml` y ningún job de `release.yml`

#### Scenario: etiqueta
- GIVEN una etiqueta `vX.Y.Z`
- WHEN se evalúa
- THEN corren `check-tag`, `licenses`, `package-windows`, `package-linux` y `publish`

### Requirement: paquetes por plataforma

`package-windows` MUST correr en un runner hospedado de Windows y producir `.exe`; `package-linux` MUST correr con `container: ubuntu:22.04` (glibc 2.35, nunca `runs-on: ubuntu-22.04`) y producir `.deb` y AppImage. [G][CI]
(Previously: Windows en runner shell propio y Linux con la imagen `ubuntu:22.04` de GitLab)

#### Scenario: artefactos
- GIVEN una etiqueta válida
- WHEN terminan los jobs
- THEN existen `.exe`, `.deb` y `.AppImage`, cada uno con su `.sha256`

#### Scenario: suelo de glibc
- GIVEN el binario de Linux empaquetado
- WHEN se inspeccionan sus símbolos
- THEN no exige una versión de glibc mayor que 2.35 [CI]

#### Scenario: imagen del contenedor
- GIVEN `release.yml`
- WHEN se lee `package-linux`
- THEN declara `container` `ubuntu:22.04` y ningún `runs-on: ubuntu-22.04` [G]

### Requirement: licencias generadas y vigiladas

`THIRD_PARTY_LICENSES.html` MUST generarse en el job `licenses` con cargo-about 0.8.4 contra la lista de licencias aceptadas y pasarse a los jobs de paquete; una licencia no aceptada MUST hacer fallar el job. No se versiona. [CI][G]
(Previously: igual, pero en un job de GitLab)

#### Scenario: licencia no aceptada
- GIVEN una dependencia con licencia fuera de la lista
- WHEN corre cargo-about
- THEN el job falla

#### Scenario: archivo no versionado
- GIVEN el repo
- WHEN se lista el árbol
- THEN `THIRD_PARTY_LICENSES.html` está en `.gitignore` [G]

### Requirement: Release con sumas

`publish` MUST adjuntar a la GitHub Release los paquetes, un archivo `.sha256` por paquete y un `SHA256SUMS` con todos. [CI]
(Previously: enlaces a paquetes del registro genérico de GitLab)

#### Scenario: sumas
- GIVEN paquetes publicados
- WHEN se descarga una suma
- THEN coincide con el paquete

## REMOVED Requirements

### Requirement: runner protegido

(Reason: ya no hay runner propio; la restricción pasa a «sin runner propio y `contents: write` solo en `publish`», en «sin rastro de GitLab ni runner propio».)
