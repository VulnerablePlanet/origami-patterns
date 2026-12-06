# Delta for ci-pipeline

## MODIFIED Requirements

### Requirement: eventos de disparo

`ci.yml` MUST dispararse con `pull_request`, con `push` a `main` y `staging`, y a mano (`workflow_dispatch`). MUST NOT usar `pull_request_target`. Una rama sin PR ni push a esas dos ramas MUST NOT crear ejecución. [G]
(Previously: el escenario del PR decía «corren los 9 jobs»)

#### Scenario: PR
- GIVEN un pull request abierto contra `staging`
- WHEN se evalúa `ci.yml`
- THEN corren los 10 jobs

#### Scenario: push a rama sin PR
- GIVEN un push a `feat/x` sin PR
- WHEN se evalúa
- THEN no hay ejecución

#### Scenario: sin pull_request_target
- GIVEN los archivos de `.github/workflows/`
- WHEN se buscan disparadores
- THEN ninguno declara `pull_request_target` [G]

### Requirement: los 10 jobs con los mismos comandos

(Renamed from: los 9 jobs con los mismos comandos)

`ci.yml` MUST declarar los jobs equivalentes a `engine:test`, `lint:fmt`, `lint:clippy`, `lint:clippy-client`, `client:test`, `client:wasm-build`, `figure-worker:wasm-build`, `persistence:test` y `db:migrate`, ejecutando exactamente los mismos comandos `cargo`/`psql` que `.gitlab-ci.yml` (incluidos `--profile ci`, `--exclude client` y `-D warnings`), MÁS un décimo job SEPARADO que ejecuta `trunk build --release` del cliente web. Los jobs del cliente MUST instalar `libwayland-dev libxkbcommon-dev libudev-dev`. El job de trunk MUST instalar `trunk` precompilado fijado por SHA256 (mismo patrón que `release.yml`) y MUST comprobar que `dist/` contiene `client-<hash>.js`, `client-<hash>_bg.wasm` y los artefactos sin hash de `figure-worker`, fallando si falta alguno. El número de jobs de `ci.yml` MUST ser 10 (la guarda `WF_JOBS_DE_CI` lo refleja). [G][CI]
(Previously: 9 jobs; la web con trunk no se construía en CI)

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

#### Scenario: hay 10 jobs y el de trunk es independiente
- GIVEN `ci.yml`
- WHEN se cuentan sus jobs
- THEN son 10 y el de `trunk build --release` no depende de otro job (corre en paralelo) [G]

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

## ADDED Requirements

### Requirement: mantenimiento mensual de las acciones

El repositorio MUST incluir `.github/dependabot.yml` que actualice SOLO el ecosistema `github-actions`, con frecuencia mensual y agrupando las actualizaciones. MUST NOT cubrir `cargo` ni otros ecosistemas. [G]

#### Scenario: configuración existente y acotada
- GIVEN el repositorio
- WHEN corre la guarda sobre `.github/dependabot.yml`
- THEN el archivo existe, declara únicamente `package-ecosystem: github-actions`, intervalo `monthly` y un grupo [G]

#### Scenario: otro ecosistema
- GIVEN una copia mutada que añade `cargo`
- WHEN corre la guarda
- THEN falla [G]

#### Scenario: PR de Dependabot compatible con la guarda de SHA
- GIVEN un PR de Dependabot que actualiza una acción
- WHEN corre la guarda de acciones fijadas
- THEN el formato `@<sha40> # vX.Y.Z` la satisface [CI]
