# ci-pipeline Specification

## Purpose

Puerta de verificación del proyecto en GitHub Actions (`.github/workflows/ci.yml`), con paridad exacta de comandos respecto a la `.gitlab-ci.yml` que sustituye. Las mejoras de CI quedan fuera. [G] guarda sobre los workflows, [CI] verificable solo en Actions.

## Requirements

### Requirement: eventos de disparo

`ci.yml` MUST dispararse con `pull_request`, con `push` a `main` y `staging`, y a mano (`workflow_dispatch`). MUST NOT usar `pull_request_target`. Una rama sin PR ni push a esas dos ramas MUST NOT crear ejecución. [G]
(Previously: el escenario del PR decía «corren los 9 jobs»; ahora no fija un número, que vive solo en «los jobs de CI con los mismos comandos»)

#### Scenario: PR
- GIVEN un pull request abierto contra `staging`
- WHEN se evalúa `ci.yml`
- THEN corren todos los jobs de CI

#### Scenario: push a rama sin PR
- GIVEN un push a `feat/x` sin PR
- WHEN se evalúa
- THEN no hay ejecución

#### Scenario: sin pull_request_target
- GIVEN los archivos de `.github/workflows/`
- WHEN se buscan disparadores
- THEN ninguno declara `pull_request_target` [G]

### Requirement: toolchain fijada

Todo job Rust MUST usar la toolchain `1.97.1`, igual al `channel` de `rust-toolchain.toml`; MUST NOT usar `stable` ni `latest`. [G]

#### Scenario: versiones iguales
- GIVEN `rust-toolchain.toml` con `channel = "1.97.1"`
- WHEN se leen los workflows
- THEN toda versión de Rust declarada es `1.97.1` [G]

### Requirement: PostgreSQL de servicio

`persistence:test` MUST correr contra un servicio `postgres:16` con `DATABASE_URL` al servicio (en GitHub Actions, toda imagen oficial MUST bajarse de `public.ecr.aws/docker/library/`, nunca por su nombre corto de Docker Hub: la descarga anónima desde los runners falla por la IP compartida y `ci.yml` no lleva credenciales), y `db:migrate` MUST aplicar `0001_init.up.sql`, `seed.sql` y `0001_init.down.sql` con `ON_ERROR_STOP=1`. `db:migrate` MUST ejecutarse solo si cambia `db/**` en PR y siempre en `push`. [CI]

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

### Requirement: los jobs de CI con los mismos comandos

`ci.yml` MUST declarar los jobs equivalentes a `engine:test`, `lint:fmt`, `lint:clippy`, `lint:clippy-client`, `client:test`, `client:wasm-build`, `figure-worker:wasm-build`, `persistence:test` y `db:migrate`, ejecutando exactamente los mismos comandos `cargo`/`psql` que `.gitlab-ci.yml` (incluidos `--profile ci`, `--exclude client` y `-D warnings`), MÁS un job SEPARADO que ejecuta `trunk build --release` del cliente web. Los jobs del cliente MUST instalar `libwayland-dev libxkbcommon-dev libudev-dev`. El job de trunk MUST instalar `trunk` precompilado fijado por SHA256 (mismo patrón que `release.yml`) y MUST comprobar que `dist/` contiene `client-<hash>.js`, `client-<hash>_bg.wasm` y los artefactos sin hash de `figure-worker`, fallando si falta alguno. La lista de jobs de `ci.yml` MUST coincidir exactamente con la guarda `WF_JOBS_DE_CI` (10 jobs con este cambio). [G][CI]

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

#### Scenario: la lista de jobs coincide con la guarda y el de trunk es independiente
- GIVEN `ci.yml`
- WHEN se comparan sus jobs con `WF_JOBS_DE_CI`
- THEN coinciden exactamente (10 con este cambio) y el de `trunk build --release` no depende de otro job (corre en paralelo) [G]

#### Scenario: trunk fijado por SHA256
- GIVEN el job de trunk
- WHEN se lee su instalación
- THEN descarga un binario precompilado y verifica su SHA256 fijo; no usa `cargo install` sin versión [G]

#### Scenario: artefactos web comprobados
- GIVEN un `trunk build --release` correcto
- WHEN el job comprueba `dist/`
- THEN existen `client-<hash>.js`, `client-<hash>_bg.wasm` y los artefactos sin hash de `figure-worker` [CI]

#### Scenario: falta un artefacto
- GIVEN un build al que le falta `client-<hash>_bg.wasm`
- WHEN corre la comprobación
- THEN el job falla [CI]

### Requirement: mantenimiento mensual de las acciones

El repositorio MUST incluir `.github/dependabot.yml` que actualice SOLO el ecosistema `github-actions`, con frecuencia mensual, agrupando las actualizaciones y abriendo sus PR contra `staging` (`target-branch: staging`), para respetar el flujo rama → `staging` → `main`. MUST NOT cubrir `cargo` ni otros ecosistemas. [G]

#### Scenario: configuración existente y acotada
- GIVEN el repositorio
- WHEN corre la guarda sobre `.github/dependabot.yml`
- THEN el archivo existe, declara únicamente `package-ecosystem: github-actions`, intervalo `monthly`, un grupo y `target-branch: staging` [G]

#### Scenario: otro ecosistema
- GIVEN una copia mutada que añade `cargo`
- WHEN corre la guarda
- THEN falla [G]

#### Scenario: PR de Dependabot compatible con la guarda de SHA
- GIVEN un PR de Dependabot que actualiza una acción
- WHEN corre la guarda de acciones fijadas
- THEN el formato `@<sha40> # vX.Y.Z` la satisface [CI]
