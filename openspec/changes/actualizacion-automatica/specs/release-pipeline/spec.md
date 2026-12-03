# Delta for release-pipeline

> Base: `openspec/changes/instalador-escritorio/specs/release-pipeline/spec.md` más el delta de `openspec/changes/migracion-github/specs/release-pipeline/spec.md`, ambos SIN archivar. **Este delta se aplica tras archivar `instalador-escritorio` y `migracion-github`.** Los requisitos no citados (etiqueta igual a versión, paquetes por plataforma, licencias generadas y vigiladas, publicación como borrador y al final) NO cambian. [P] puro, [G] guarda sobre los workflows, [CI] solo en Actions, [M] manual.

## ADDED Requirements

### Requirement: job de firma sin compilación

`release.yml` MUST tener 8 jobs, entre ellos `sign` y `sign-rehearsal`, que comparten `packaging/ci/sign.sh`. `sign` MUST correr solo con `push` de una etiqueta `vX.Y.Z`, con `environment` (`release-signing`) restringido por regla de despliegue a etiquetas `v*`. `sign-rehearsal` MUST correr solo con `workflow_dispatch`, sin `environment` y sin secretos. Ninguno MUST compilar (ni `cargo build`, `cargo run`, `cargo install` ni `build.rs` de terceros): solo descargan los paquetes, los firman con minisign con un comentario firmado `timestamp:N<TAB>file:NOMBRE<TAB>version:X.Y.Z` y generan `latest.json`. `sign.sh` MUST quitar `\r` al volcar el secreto a un archivo (minisign en Windows escribe CRLF), con permisos 600 y borrado al salir. [G][CI]

#### Scenario: firma solo con etiqueta
- GIVEN `release.yml`
- WHEN se leen las condiciones de `sign`
- THEN exige evento `push` de etiqueta y declara `environment` [G]

#### Scenario: secreto con CRLF
- GIVEN un secreto cuyo texto termina líneas en `\r\n`
- WHEN `sign.sh` lo vuelca a un archivo
- THEN el archivo no contiene `\r`, tiene permisos 600 y se borra al salir [T]

#### Scenario: sin compilar
- GIVEN los jobs `sign` y `sign-rehearsal`
- WHEN se buscan `cargo build`, `cargo run`, `cargo install` o `cargo test`
- THEN no aparece ninguno (la guarda falla si se añade uno; probada por mutación) [G]

#### Scenario: un .sig por paquete
- GIVEN los paquetes `.exe`, `.deb` y `.AppImage`
- WHEN termina `sign`
- THEN existe un `.sig` por cada uno, cuyo comentario firmado declara la versión de la etiqueta [CI]

#### Scenario: manifiesto generado
- GIVEN los paquetes firmados
- WHEN termina `sign`
- THEN `latest.json` declara la versión de la etiqueta y `platforms.{windows-x86_64,linux-x86_64}.{url,signature,format}` con las firmas generadas [CI]

### Requirement: secretos de firma acotados

Los secretos `MINISIGN_SECRET_KEY` y `MINISIGN_PASSWORD` MUST aparecer solo en el job `sign`, y la deploy key del repo de Pages (`PAGES_DEPLOY_KEY`) solo en `publish-feed`. Ningún job de paquete (`package-*`), `licenses`, `check-tag`, `sign-rehearsal` ni `publish` MUST referenciarlos. [G]

#### Scenario: clave de firma en un solo job
- GIVEN `release.yml`
- WHEN se busca `MINISIGN_SECRET_KEY` y `MINISIGN_PASSWORD`
- THEN solo aparecen dentro de `sign` [G]

#### Scenario: deploy key en un solo job
- GIVEN `release.yml`
- WHEN se busca `PAGES_DEPLOY_KEY`
- THEN solo aparece dentro de `publish-feed` y su `environment` está restringido a etiquetas `v*` [G]

#### Scenario: secreto en un job que compila
- GIVEN un cambio que mueve un secreto a `package-windows`
- WHEN corre la guarda
- THEN falla (probada por mutación) [G]

### Requirement: orden de publicación con el feed el último

`sign` y `sign-rehearsal` MUST depender de `package-windows` y `package-linux`; `publish` MUST depender de `sign`; `publish-feed` MUST depender de `publish` y MUST empujar `latest.json` a la rama `gh-pages` del repo de Pages (no a `main`) con un commit por versión, con la deploy key y `known_hosts` fijado. `publish` MUST comprobar, antes de `--draft=false`, que cada `url` del manifiesto está entre los `browser_download_url` de la Release, y que `page` existe y es exactamente la página de esa Release (`https://github.com/<owner>/<repo>/releases/tag/v<version>`): la app no tiene enlace de reserva. `publish-feed` MUST negarse a BAJAR la versión del feed. El feed MUST publicarse el ÚLTIMO, de modo que nunca apunte a activos inexistentes. Si `publish-feed` falla, la Release ya publicada MUST permanecer y el feed seguir en la versión anterior. [G][CI]

#### Scenario: cadena de dependencias
- GIVEN `release.yml`
- WHEN se leen los `needs`
- THEN `sign` y `sign-rehearsal` necesitan ambos `package-*`, `publish` necesita `sign` y `publish-feed` necesita `publish` [G]

#### Scenario: URL del manifiesto inexistente
- GIVEN un `latest.json` con una `url` que no está entre los `browser_download_url` de la Release (p. ej. nombre con espacios renombrado por GitHub)
- WHEN corre `publish`
- THEN falla mientras la Release sigue en borrador [CI]

#### Scenario: el feed no baja de versión
- GIVEN un feed en `0.3.0` y una etiqueta `v0.2.1`
- WHEN corre `publish-feed`
- THEN se niega a empujar y el feed sigue en `0.3.0` [CI]

#### Scenario: feed sin activos
- GIVEN una etiqueta cuyo `publish` falla
- WHEN termina el workflow
- THEN `publish-feed` no corre y el feed sigue en la versión anterior [CI]

#### Scenario: fallo del feed
- GIVEN `publish` completado y `publish-feed` fallido
- WHEN se inspeccionan los resultados
- THEN la Release está publicada, el feed no cambió y `rerun --failed` lo repara [CI][M]

#### Scenario: un commit por versión
- GIVEN una etiqueta `v0.2.0`
- WHEN corre `publish-feed`
- THEN la rama `gh-pages` del repo de Pages recibe un commit que cambia `updates/origami-patterns/latest.json` a `0.2.0` [CI]

### Requirement: ensayo con clave efímera sin publicar

En `workflow_dispatch`, `sign-rehearsal` MUST firmar con una clave EFÍMERA sin contraseña (`-W`) generada en el propio job y dejar `.sig` y `latest.json` como artefactos; `sign`, `publish` y `publish-feed` MUST NOT correr, ningún secreto de firma ni la deploy key MUST usarse (por eso la contraseña real solo se prueba en la primera etiqueta), y MUST NOT crearse Release, etiqueta ni commit en el repo de Pages. La clave efímera MUST NOT coincidir con ninguna clave embebida. [G][CI]

#### Scenario: ensayo
- GIVEN un `workflow_dispatch` sobre `staging`
- WHEN termina
- THEN existen `.exe`, `.deb`, AppImage, sus `.sig` y `latest.json` como artefactos, y `sign`, `publish` y `publish-feed` figuran omitidos [CI]

#### Scenario: verificación con la pública efímera
- GIVEN los artefactos del ensayo
- WHEN se verifica cada `.sig` con la clave pública efímera del job
- THEN todos verifican [CI]

#### Scenario: ninguna app lo acepta
- GIVEN la clave pública efímera
- WHEN se compara con las dos claves embebidas
- THEN no coincide con ninguna [CI]

#### Scenario: sin efectos fuera del repo
- GIVEN un `workflow_dispatch` terminado
- WHEN se cuentan Releases, etiquetas y commits nuevos en el repo de Pages
- THEN son 0 [CI]

#### Scenario: ensayo sobre una etiqueta
- GIVEN un `workflow_dispatch` lanzado con `--ref` de una etiqueta
- WHEN se evalúa
- THEN corre `sign-rehearsal` con clave efímera y `sign`, `publish` y `publish-feed` no corren [G]

## MODIFIED Requirements

### Requirement: Release con sumas

`publish` MUST adjuntar a la GitHub Release los paquetes, un archivo `.sha256` por paquete, un `SHA256SUMS` con todos, un `.sig` por paquete y `latest.json` (registro auditable del manifiesto). [CI]
(Previously: solo paquetes, `.sha256` y `SHA256SUMS`)

#### Scenario: sumas
- GIVEN paquetes publicados
- WHEN se descarga una suma
- THEN coincide con el paquete

#### Scenario: firmas y manifiesto como activos
- GIVEN una Release publicada
- WHEN se listan sus activos
- THEN incluyen un `.sig` por cada paquete y `latest.json`, y el `latest.json` coincide byte a byte con el publicado en el feed

### Requirement: ensayo sin publicación

`release.yml` MUST admitir `workflow_dispatch` SIN entradas y MUST publicar SOLO con el push de una etiqueta `vX.Y.Z`: `publish` y `publish-feed` MUST NOT correr ni crearse ninguna Release, etiqueta o commit en Pages en un `workflow_dispatch`, valga lo que valga cualquier entrada. Lanzado a mano, MUST empaquetar, firmar con clave efímera (`sign-rehearsal`) y dejar instaladores, `.sig` y `latest.json` como artefactos. [G][CI]
(Previously: solo empaquetaba y dejaba instaladores y `.sha256`; `publish` era el único job omitido)

#### Scenario: ensayo
- GIVEN un `workflow_dispatch` sobre `staging`
- WHEN termina
- THEN existen `.exe`, `.deb`, AppImage, `.sha256`, `.sig` y `latest.json` como artefactos y `publish` y `publish-feed` figuran omitidos

#### Scenario: ensayo sobre una etiqueta
- GIVEN un `workflow_dispatch` lanzado con `--ref` de una etiqueta
- WHEN se evalúa
- THEN `sign`, `publish` y `publish-feed` no corren

#### Scenario: sin entrada dry_run
- GIVEN `release.yml`
- WHEN se leen sus disparadores
- THEN `workflow_dispatch` no declara `inputs` y `sign`, `publish` y `publish-feed` exigen evento `push` de etiqueta [G]

### Requirement: jobs existentes intactos

`ci.yml` MUST NOT correr en etiquetas y `release.yml` MUST NOT correr en ramas ni PR (salvo `workflow_dispatch`). Los jobs de empaquetado MUST depender de `check-tag` y `licenses`; `sign`, `sign-rehearsal`, `publish` y `publish-feed` MUST encadenarse según «orden de publicación con el feed el último». [G]
(Previously: `publish` dependía directamente de `check-tag` y `licenses`)

#### Scenario: rama
- GIVEN un push o PR de rama
- WHEN se evalúan los workflows
- THEN corre `ci.yml` y ningún job de `release.yml`

#### Scenario: etiqueta
- GIVEN una etiqueta `vX.Y.Z`
- WHEN se evalúa
- THEN corren `check-tag`, `licenses`, `package-windows`, `package-linux`, `sign`, `publish` y `publish-feed` (no `sign-rehearsal`, que es solo de `workflow_dispatch`)

### Requirement: sin rastro de GitLab ni runner propio

`release.yml` y `packaging/ci/upload.*` MUST NOT referenciar `CI_JOB_TOKEN`, `RELEASE_TOKEN`, el registro genérico de paquetes ni `self-hosted`. El único permiso `contents: write` MUST estar en `publish`; los demás jobs MUST declarar `contents: read`. `publish-feed` MUST escribir al repo de Pages solo con la deploy key y MUST NOT usar `contents: write` ni `GITHUB_TOKEN` para ello. `sign`, `sign-rehearsal` y `publish-feed` MUST declarar `contents: read`. Las acciones de terceros MUST fijarse por SHA. [G]
(Previously: igual, sin los jobs `sign` ni `publish-feed`)

#### Scenario: permiso de escritura acotado
- GIVEN `release.yml`
- WHEN se leen los permisos de cada job
- THEN `contents: write` solo aparece en `publish`, y `sign`, `sign-rehearsal` y `publish-feed` declaran `contents: read` [G]

#### Scenario: restos de GitLab
- GIVEN el repo
- WHEN se buscan las cadenas prohibidas en `release.yml` y `upload.*`
- THEN no hay ninguna [G]

#### Scenario: acciones fijadas
- GIVEN las acciones usadas en `sign`, `sign-rehearsal` y `publish-feed`
- WHEN se leen sus referencias
- THEN todas están fijadas por SHA [G]
