# Tasks: Migración a GitHub (GitLab como espejo de solo lectura)

> Marcas: [T] test TDD (rojo real, sin `todo!()`), [G] guarda en `client/src/packaging_guards.rs` (rojo real por mutación), [CI] verificado en ejecución real de Actions, [M] manual, [U] tarea del usuario. «Dep» = dependencias.
> **Puertas de cierre de lote de código** (`CARGO_TARGET_DIR=/f/cargo-target/github`; nunca tests del engine en debug ni build release local): `cargo fmt --all -- --check`; `cargo clippy -p client --all-targets -- -D warnings`; `cargo clippy --workspace --exclude client --all-targets -- -D warnings`; `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client --all-targets -- -D warnings`; `cargo check --target wasm32-unknown-unknown -p client`; `cargo test -p client --lib`. Commit convencional en español SIN atribución de IA; `git push -o ci.skip origin feat/migracion-github` (hasta el corte el remoto de trabajo es GitLab).
> Hasta el corte GitHub se sincroniza con push manual al remoto `github` (D1); el espejo GitHub→GitLab se activa EN el corte y entonces se invierte la dirección. Este artefacto excede las 530 palabras a propósito (6 lotes, TDD, tareas del usuario).

## Lote 0: decisiones y tareas del usuario
- [x] 0.1 [U] Confirmar que el destino `VulnerablePlanet/origami-patterns` sigue PRIVADO. Hecho: `gh repo view --json visibility` = PRIVATE. Verificado: PRIVATE.
- [x] 0.2 [U] NO activar «Block command line pushes that expose my email» (rechazaría el push del historial). Hecho: ajuste desactivado antes de 1.5. Usuario: bloqueo de email NO activado.
- [ ] 0.3 [U] Crear alerta de gasto de Actions al 90 % de los 12 USD. Hecho: alerta visible en Billing.
- [ ] 0.4 [U] Crear el token de proyecto de GitLab (`recyclators/origami-patterns`, permisos mínimos: `write_repository`) y guardarlo como secreto `GITLAB_MIRROR_TOKEN` en GitHub (antes de 4.3). Hecho: el secreto aparece en Settings → Secrets.
- [x] 0.5 [U] Confirmar que se puede congelar la otra sesión (`feat/asignacion-automatica-y-reparacion`, `wip/lote-1`) en el corte. Dep: 4.1. Usuario: congelacion aceptada.
- [x] 0.6 [U] Decidir si se acepta cambiar la rama por defecto temporalmente (D3) o se prefiere el PR borrador. Hecho: respuesta escrita. Usuario: rama por defecto temporal aceptada.
- [x] 0.7 [U] Decidir la rotación del email/`authors`: ya decidido (público, sin reescritura); solo confirmar. Hecho: sin cambios. Usuario: email publico, sin reescritura.
- [ ] 0.8 [U] DECISIÓN PENDIENTE: ¿servir el feed de versiones desde un dominio propio para no grabar ningún host de GitHub en los binarios antes de `v0.1.0`? NO se resuelve aquí; si se acepta, abrir cambio aparte antes del lote 3. Hecho: decisión registrada en `proposal.md`.

## Lote 1: gitleaks, remoto y `ci.yml`
- [x] 1.1 Ejecutar gitleaks en local (Docker, versión fijada, `--redact`, `--log-opts=--all`) sobre TODA la historia; escribir informe redactado en el scratchpad. Hecho: 0 hallazgos, o lista para el usuario. Sin informe no se empuja nada. EVIDENCIA: gitleaks v8.30.1 (Docker, `--log-opts=--all --redact`): 690 commits, 0 hallazgos; `dir` del worktree: 0 hallazgos.
- [x] 1.2 [U] Revisar el informe de 1.1 y rotar secretos si los hay. Dep: 1.1. EVIDENCIA: revisado por el usuario, sin secretos.
- [x] 1.3 `git remote add github https://github.com/VulnerablePlanet/origami-patterns.git` (no tocar `origin`). Hecho: `git remote -v` lo muestra en los 6 worktrees. Dep: 1.2. EVIDENCIA: remoto `github` anadido (los worktrees comparten `.git`).
- [x] 1.4 [U] Confirmar explícitamente el force-push de `main` sobre el commit inicial (solo `LICENSE`). Dep: 0.2, 1.3. EVIDENCIA: el usuario confirmo el force-push.
- [x] 1.5 `git push --force-with-lease github main`; push de `staging` y `feat/migracion-github`. Hecho: `git ls-remote github` con SHAs iguales a GitLab. Dep: 1.4. EVIDENCIA: `main`->ecd7ddd (forced update sobre 926c254), `staging`->3c47d0e, `feat/migracion-github`->d2af58e; `git ls-remote github` coincide con GitLab.
- [x] 1.6 [U] Poner `feat/migracion-github` como rama por defecto (`gh repo edit --default-branch`) durante los lotes 1-2. Hecho: `gh repo view` la muestra. Dep: 1.5. EVIDENCIA: `gh repo view` = `feat/migracion-github` (confirmado por el orquestador).
- [x] 1.7 [G] RED: lector `wf_top`/`wf_jobs` en `packaging_guards.rs` con fixtures en línea (separa claves de columna 0 y de 2 espacios bajo `jobs:`). GREEN: implementarlo. Dep: 1.5. EVIDENCIA: `wf_top`/`wf_jobs` en `packaging_guards.rs`; rojo real con cuerpos triviales (`left: [""]`, `right: ["name","on","jobs","permissions"]`), verde con la implementacion.
- [x] 1.8 [G] RED sin `ci.yml`: guardas «los 9 jobs existen», `engine-test` con `--workspace --exclude client --profile ci`, sin `tags`/`pull_request_target`/`self-hosted`/`*-latest`, `permissions: contents: read`, toda versión de Rust = `rust-toolchain.toml` (escenarios ci-pipeline), cada `uses:` con `@`+40 hex, sin `secrets.*` salvo `GITHUB_TOKEN`, `concurrency` con `cancel-in-progress: true`. Cada una probada por mutación. Dep: 1.7. EVIDENCIA: 11 guardas `ci_*` + 11 mutaciones; rojo real sin `ci.yml` (22 fallos), verde con el (76 pasan).
- [x] 1.9 Resolver los SHA de las acciones (`gh api repos/<accion>/git/ref/tags/<v>`; sin inventarlos) y crear `.github/workflows/ci.yml` con los 9 jobs de D4 (paridad exacta con `.gitlab-ci.yml`, `rustup toolchain install`, `libwayland-dev libxkbcommon-dev libudev-dev`, `services.postgres`, `db-migrate` en `container: postgres:16`, `timeout-minutes`, `CARGO_INCREMENTAL=0`, liberar disco en los 3 jobs de Bevy, `du -sh target` con `if: always()`, `Swatinem/rust-cache` con `save-if`). Hecho: guardas 1.8 en verde. Dep: 1.8. EVIDENCIA: `.github/workflows/ci.yml` con 9 jobs; actions/checkout v7.0.1 = 3d3c42e5aac5ba805825da76410c181273ba90b1, Swatinem/rust-cache v2.9.3 = d1527c8f67ef9af357290475d4af4b0fab8f12e0 (resueltos con `gh api`).
- [x] 1.10 [G] Guarda de paridad: cada comando `cargo`/`psql` de `.gitlab-ci.yml` aparece sin variación en `ci.yml`. Dep: 1.9. EVIDENCIA: `ci_repite_sin_variacion_los_comandos_de_gitlab` + mutacion de 8 comandos.
- [x] 1.11 Cierre de lote 1 (puertas de código) + push a GitLab y al remoto `github`. Dep: 1.10. EVIDENCIA: las 6 puertas en verde (1351 tests del cliente); push a GitLab y a `github`.
- [x] 1.12 [CI] `gh workflow run ci.yml --ref feat/migracion-github`; 2 ejecuciones verdes (la 2.ª tibia; `gh run rerun <id> --failed` solo lo fallido). Hecho: 9/9 verdes dos veces. Dep: 1.6, 1.11. EVIDENCIA: `45716594792` (fria) y `45718671453` (tibia), 9/9 verdes ambas, sin fallos ni reintentos.
- [x] 1.13 [CI] Medir y anotar en `design.md`: `df -h` antes/después, `du -sh target`, tamaño de caché (tope 10 GB; si se supera, quitar la de `figure-worker-wasm-build`), minutos por job; aplicar `CARGO_PROFILE_DEV_DEBUG=line-tables-only` solo si queda < 3 GB libres. Dep: 1.12. EVIDENCIA: medidas en `design.md` (58 y 31 min facturados, 0,35 y 0,19 USD; cache 3,22 GB; >20 G libres, sin `line-tables-only`).
- [x] 1.14 [CI] Escenarios: un `.sql` roto en `db/` hace fallar `db-migrate`; un push nuevo cancela la ejecución previa. Dep: 1.12. EVIDENCIA: `db-migrate` falla con SQL roto (`45719840418`); el 2.o dispatch cancela el 1.o (`45719950838`).

## Lote 2: `release.yml` y ensayo
- [ ] 2.1 [G] RED sin `release.yml`: exactamente 5 jobs; disparadores `push.tags: v[0-9]+.[0-9]+.[0-9]+` y `workflow_dispatch` SIN `inputs`; `publish` y `check-tag` exigen `push` + etiqueta; `contents: write` solo en `publish`; `package-linux` con `container: ubuntu:22.04` y sin `runs-on: ubuntu-22.04`; sin `CI_JOB_TOKEN`/`RELEASE_TOKEN`/registro genérico/`self-hosted`; `THIRD_PARTY_LICENSES.html` en `.gitignore`; invariantes del producto (D8) leyendo `release.yml`. Dep: 1.7.
- [ ] 2.2 [G] RED/GREEN sobre `packaging/ci/upload.{sh,ps1}`: conservan SHA-256, `.sha256` y `dist-release/`; sin `curl`, `JOB-TOKEN` ni `CI_API_V4_URL`. Editar ambos scripts. Dep: 2.1.
- [ ] 2.3 Crear `.github/workflows/release.yml` (D7): `check-tag`, `licenses` (cargo-about 0.8.4), `package-windows` (`windows-2022`, PowerShell), `package-linux` (contenedor, rustup-init 1.29.3 con SHA-256, `actions/checkout` DESPUÉS de instalar git), `publish` (`create --draft --verify-tag`, `upload --clobber`, `edit --draft=false --latest`, sumas `.sha256` y `SHA256SUMS`). Hecho: guardas 2.1 en verde. Dep: 2.1, 2.2.
- [ ] 2.4 Borrar las guardas propias de GitLab de `packaging_guards.rs` (`stages`, `workflow:rules`, `.no_en_etiqueta`, `extends`, `glab`, `ci_blocks`, etc.) y sustituir las de forma por las de D8. Hecho: ninguna guarda lee `.gitlab-ci.yml` salvo 1.10. Dep: 2.3.
- [ ] 2.5 Cierre de lote 2 (puertas de código) + push. Dep: 2.4.
- [ ] 2.6 [CI] ENSAYO: `gh workflow run release.yml --ref feat/migracion-github` (sin inputs). Hecho: `.exe`, `.deb`, AppImage y `.sha256` como artefactos; `publish` y `check-tag` omitidos; 0 Releases y 0 etiquetas nuevas. Dep: 2.5.
- [ ] 2.7 [CI] Inspeccionar los símbolos del binario de Linux del ensayo (`objdump -T`/`readelf`) y comprobar que ningún `GLIBC_` supera 2.35 (spec «suelo de glibc»); anotar el máximo en `design.md`. Dep: 2.6.
- [ ] 2.8 [CI] Verificar que las acciones de Node corren en `ubuntu:22.04` (riesgo del diseño) y que la licencia no aceptada hace fallar `licenses` (rama de prueba con licencia fuera de lista, luego borrada). Dep: 2.6.
- [ ] 2.9 [M] Borrar los artefactos del ensayo tras descargarlos y anotar el coste de minutos. Dep: 2.7.
- [ ] 2.10 [U] Devolver la rama por defecto a `main` al terminar los lotes 1-2 (a `gh repo edit --default-branch main` solo cuando `main` tenga los workflows; si no, mantener hasta el lote 4). Dep: 2.9.

## Lote 3: app, docs y ADR (STRICT TDD)
- [ ] 3.1 [T] RED `release_request` en `update_check/driver.rs`: `Accept: application/vnd.github+json`, `X-GitHub-Api-Version: 2026-03-10`, `User-Agent`. GREEN: `LATEST_RELEASE_URL`, `RELEASE_REPO`, `GITHUB_API_VERSION`, `release_request`.
- [ ] 3.2 [T] RED `is_allowed_release_url` (~20 casos de update-notice: host disfrazado, `github.com@evil`, `http`, puerto, `origami-patterns-fork`, otro repo, `gist.github.com`, `objects.githubusercontent.com`, `..`, `%2e`, etiqueta con caracteres fuera de `[A-Za-z0-9._+-]`). GREEN: host exacto `github.com` + prefijo `/VulnerablePlanet/origami-patterns/releases/tag/`. Dep: 3.1.
- [ ] 3.3 [T] RED `feed.rs`: `GITHUB_LATEST` válido, `draft:true`, `prerelease:true`, sin `tag_name`, `html_url` no textual, `{"message":"Not Found"}`. GREEN: `parse_latest_release`, `FeedError::{Draft,Prerelease}` en lugar de `Upcoming`.
- [ ] 3.4 [T] RED `response_body(403)` y `(429)` = `Err` sin aviso ni reintento (spec «límite de peticiones»). GREEN solo si falla. Dep: 3.3.
- [ ] 3.5 Actualizar `projects_ui/{paint,tests_actualizacion}.rs` (`gitlab.example` → `github.example`) y fixtures. Dep: 3.2.
- [ ] 3.6 [G] RED/GREEN coherencia: `repository` de `Cargo.toml` = `https://github.com/` + `RELEASE_REPO`. Editar `Cargo.toml` (`repository`; `authors` intacto) y `client/Cargo.toml` (`homepage` en `[package.metadata.packager]`). Dep: 3.1.
- [ ] 3.7 Actualizar `README.md`, `client/README.md`, `db/README.md`, comentario de `rust-toolchain.toml`, comentario de `ai-service/Dockerfile`, `openspec/config.yaml` (GitHub fuente de verdad, GitLab espejo). Hecho: sin enlaces a GitLab como primario.
- [ ] 3.8 Crear `docs/adr/0015-ci-y-releases-en-github.md` (supera D12 de ADR-0014, etapa 1, la mención a `.gitlab-ci.yml` de D10 y la guarda NSIS; D11 en contenedor; incluye D-espejo y no-archivado) y una línea «Superado en parte por ADR-0015» en ADR-0014.
- [ ] 3.9 Marcar 6.5, 6.6 y 6.7 de `openspec/changes/instalador-escritorio/tasks.md` como «sustituida por migracion-github» (6.5 ensayo y 6.7 token: sustituidas; 6.6 runner Windows: ya no hace falta).
- [ ] 3.10 Cierre de lote 3 (puertas de código) + push; MR a `staging` en GitLab. Dep: 3.1-3.9.
- [ ] 3.11 [CI] `cargo test -p client --lib` verde en GitLab Y en `ci.yml` (dispatch). Dep: 3.10.

## Lote 4: corte y espejo GitLab
- [ ] 4.1 [U] Congelar la otra sesión; verificar con `git worktree list` que no hay pushes pendientes. Dep: 0.5.
- [ ] 4.2 Último push de TODAS las ramas vivas y etiquetas `abandonado/*` a `github` (nunca `refs/merge-requests/*`). Hecho: `git ls-remote github | grep -c merge-requests` = 0 y SHAs iguales. Dep: 4.1.
- [ ] 4.3 [G] RED/GREEN guardas de `mirror-gitlab.yml`: solo `on: push`, sin `pull_request(_target)`, `permissions: contents: read`, `uses:` con SHA, refspecs `refs/heads/*` y `refs/tags/*` (sin `refs/pull/*`), token solo vía `secrets.GITLAB_MIRROR_TOKEN`. Dep: 0.4.
- [ ] 4.4 Crear `.github/workflows/mirror-gitlab.yml` (D-espejo). Hecho: guardas 4.3 en verde. Dep: 4.3.
- [ ] 4.5 `git remote set-url origin https://github.com/VulnerablePlanet/origami-patterns.git` (uno solo: los worktrees comparten `.git`); `git remote remove github`; `git remote add gitlab <url>` (solo lectura); `git fetch --prune origin`. Dep: 4.2.
- [ ] 4.6 PR en GitHub que borra `.gitlab-ci.yml`, añade `mirror-gitlab.yml` y retira la guarda 1.10; CI verde en `staging`. Dep: 4.4, 4.5.
- [ ] 4.7 [U] En GitLab: desactivar CI/CD (Settings → General → Visibility → CI/CD off), proteger ramas para que solo el token del espejo pueda empujar, README/descripción que indiquen que el desarrollo está en GitHub, NO archivar. Dep: 4.6.
- [ ] 4.8 [U] Dar de baja el runner 57044373 (`gitlab-runner unregister`). Dep: 4.7.
- [ ] 4.9 [CI] Verificar el espejo: merge en la web de GitHub → mismo SHA en GitLab; 0 refs `refs/pull/*` en GitLab; un push humano a GitLab es rechazado. Dep: 4.7.
- [ ] 4.10 [U] Crear rulesets de `main` y `staging` (CI en verde, sin force-push ni borrado, merge commit); Settings de D9 (`Workflow permissions: Restricted`, aprobación a todos los externos, `sha_pinning_required`). Hecho: `gh api` los lista. Si Free privado no los aplica, tras 4.13.
- [ ] 4.11 gitleaks final sobre todas las refs empujadas. Hecho: 0 hallazgos o revisados por el usuario. Dep: 4.2.
- [ ] 4.12 Opcional: `.github/dependabot.yml` para `github-actions`. Dep: 4.6.
- [ ] 4.13 [U] Hacer público el repo (tras 4.11) y activar secret scanning y push protection; devolver la rama por defecto a `main` si sigue en la temporal. Dep: 4.10, 4.11.
- [ ] 4.14 [M] Checklist de `repo-hosting`: SHAs, refs, 0 `merge-requests`, visibilidad, ruleset, espejo. Dep: 4.13.

## Lote 5: v0.1.0
- [ ] 5.1 Confirmar versión `0.1.0` en `Cargo.toml` y que `check-tag` la acepta con `v0.1.0`. Dep: 4.14.
- [ ] 5.2 Empujar la etiqueta `v0.1.0`. Hecho: `check-tag`, `licenses`, `package-*` y `publish` verdes; Release publicada con paquetes, `.sha256` y `SHA256SUMS`. Dep: 5.1.
- [ ] 5.3 [CI] `releases/latest` devuelve `v0.1.0` (no borrador); una falla de `publish` simulada deja borrador. Dep: 5.2.
- [ ] 5.4 [M] La app lee `releases/latest` y muestra el aviso con una versión anterior; comprobar que el espejo recibe la etiqueta. Dep: 5.2.

## Cierre
- [ ] C.1 sdd-archive de `instalador-escritorio` (PRERREQUISITO de C.2: sus specs base). Dep: 5.4.
- [ ] C.2 sdd-archive de `migracion-github` (aplica los deltas sobre las specs base). Dep: C.1.
