# ci-pipeline Specification

## Purpose

Puerta de verificación del proyecto en GitHub Actions (`.github/workflows/ci.yml`), con paridad exacta de comandos respecto a la `.gitlab-ci.yml` que sustituye. Las mejoras de CI quedan fuera. [G] guarda sobre los workflows, [CI] verificable solo en Actions.

## Requirements

### Requirement: eventos de disparo

`ci.yml` MUST dispararse con `pull_request`, con `push` a `main` y `staging`, y a mano (`workflow_dispatch`). MUST NOT usar `pull_request_target`. Una rama sin PR ni push a esas dos ramas MUST NOT crear ejecución. [G]

#### Scenario: PR
- GIVEN un pull request abierto contra `staging`
- WHEN se evalúa `ci.yml`
- THEN corren los 9 jobs

#### Scenario: push a rama sin PR
- GIVEN un push a `feat/x` sin PR
- WHEN se evalúa
- THEN no hay ejecución

#### Scenario: sin pull_request_target
- GIVEN los archivos de `.github/workflows/`
- WHEN se buscan disparadores
- THEN ninguno declara `pull_request_target` [G]

### Requirement: los 9 jobs con los mismos comandos

`ci.yml` MUST declarar los jobs equivalentes a `engine:test`, `lint:fmt`, `lint:clippy`, `lint:clippy-client`, `client:test`, `client:wasm-build`, `figure-worker:wasm-build`, `persistence:test` y `db:migrate`, ejecutando exactamente los mismos comandos `cargo`/`psql` que `.gitlab-ci.yml` (incluidos `--profile ci`, `--exclude client` y `-D warnings`). Los jobs del cliente MUST instalar `libwayland-dev libxkbcommon-dev libudev-dev`. [G][CI]

#### Scenario: paridad de comandos
- GIVEN la lista de comandos de `.gitlab-ci.yml` en el commit base
- WHEN se comparan con los `run:` de `ci.yml`
- THEN cada comando aparece sin variación de banderas

#### Scenario: la puerta matemática no compila el cliente
- GIVEN el job de pruebas del motor
- WHEN se lee su comando
- THEN contiene `--workspace --exclude client --profile ci` [G]

#### Scenario: un job rojo tumba la puerta
- GIVEN un aviso de clippy nuevo
- WHEN corre el job de clippy
- THEN el job falla y el PR no cumple la comprobación requerida [CI]

### Requirement: toolchain fijada

Todo job Rust MUST usar la toolchain `1.97.1`, igual al `channel` de `rust-toolchain.toml`; MUST NOT usar `stable` ni `latest`. [G]

#### Scenario: versiones iguales
- GIVEN `rust-toolchain.toml` con `channel = "1.97.1"`
- WHEN se leen los workflows
- THEN toda versión de Rust declarada es `1.97.1` [G]

### Requirement: PostgreSQL de servicio

`persistence:test` MUST correr contra un servicio `postgres:16` con `DATABASE_URL` al servicio, y `db:migrate` MUST aplicar `0001_init.up.sql`, `seed.sql` y `0001_init.down.sql` con `ON_ERROR_STOP=1`. `db:migrate` MUST ejecutarse solo si cambia `db/**` en PR y siempre en `push`. [CI]

#### Scenario: migración con error de SQL
- GIVEN un `.sql` con error de sintaxis en `db/`
- WHEN corre `db:migrate`
- THEN el job falla

#### Scenario: sin cambios en db
- GIVEN un PR que no toca `db/`
- WHEN se evalúa
- THEN `db:migrate` no corre

### Requirement: permisos mínimos y acciones fijadas

Cada workflow MUST declarar `permissions: contents: read` a nivel de workflow, y cada acción de terceros `uses:` MUST fijarse por SHA de 40 caracteres (con la versión en comentario). [G]

#### Scenario: acción sin SHA
- GIVEN un `uses: owner/accion@v4`
- WHEN corre la guarda
- THEN la guarda falla

#### Scenario: permisos por defecto
- GIVEN `ci.yml`
- WHEN se lee su cabecera
- THEN solo concede `contents: read`

### Requirement: forks sin secretos

`ci.yml` MUST NOT referenciar `secrets.*` distintos de `GITHUB_TOKEN`, de modo que un PR desde un fork se verifique sin secretos. [G]

#### Scenario: PR de fork
- GIVEN un PR desde un fork
- WHEN corre `ci.yml`
- THEN completa sin necesitar ningún secreto del repo

### Requirement: concurrencia y runners hospedados

`ci.yml` MUST declarar `concurrency` por rama o PR con `cancel-in-progress: true`, y MUST usar solo runners hospedados por GitHub (sin `self-hosted`). [G]

#### Scenario: push nuevo en el mismo PR
- GIVEN una ejecución en curso de un PR
- WHEN llega un push nuevo al mismo PR
- THEN la ejecución anterior se cancela

#### Scenario: sin runner propio
- GIVEN los workflows
- WHEN se buscan `runs-on`
- THEN ninguno contiene `self-hosted` [G]

### Requirement: ninguna ejecución en etiquetas de release

`ci.yml` MUST NOT dispararse con etiquetas; la verificación de una etiqueta es la de la rama que la origina. [G]

#### Scenario: etiqueta
- GIVEN un push de la etiqueta `v0.1.0`
- WHEN se evalúan los workflows
- THEN corre `release.yml` y no `ci.yml`
