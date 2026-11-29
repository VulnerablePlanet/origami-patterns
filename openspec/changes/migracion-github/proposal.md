# Propuesta: migración del proyecto de GitLab a GitHub

Cambio `migracion-github` · fase `sdd-propose` · 2026-11-25 (actualizada el mismo día con las decisiones del usuario; ver la última tabla) · base: `exploration.md` (mismo directorio) · diseño: `design.md`.

## Intención

GitHub pasa a ser el host primario y público (Apache-2.0) en **`VulnerablePlanet/origami-patterns`**; GitHub es la ÚNICA fuente de verdad (PRs, CI, releases); GitLab (`recyclators/origami-patterns`) queda como **espejo de solo lectura que se sigue usando** (no se archiva: un proyecto archivado no acepta push), alimentado por un workflow de GitHub Actions. Motivos: runners hospedados gratis en Windows y Linux (adiós al runner del PC del usuario y a la cuota de 400 min/mes) y base para `actualizacion-automatica`, que va DESPUÉS.

**Hecho que condiciona todo** (medido con `gh`, 2026-11-25): el usuario pasó el repo destino a **privado**; rama por defecto `main`, un commit «Initial commit» con solo `LICENSE`. Mientras sea privado sirve de banco de pruebas de los lotes 1-2 (vía C). Se hará público al final del corte, tras gitleaks, y la visibilidad la cambia SOLO el usuario.

**El historial viaja intacto**: el usuario decidió que `authors` lleve su nombre y su email personal (ya está así en `Cargo.toml`) y acepta que ese email sea público. Por tanto NO hay reescritura: sin `git filter-repo`, SHAs iguales en GitLab y GitHub, sin `commit-map` y sin rebase de la otra sesión.

## Alcance

### Dentro
- `.github/workflows/ci.yml` (9 jobs, paridad exacta de comandos con `.gitlab-ci.yml`) y `release.yml` (`check-tag`, `licenses`, `package-windows`, `package-linux` en `container: ubuntu:22.04`, `publish` con `gh release create`, ensayo por `workflow_dispatch`, que NUNCA publica: solo el push de una etiqueta publica).
- `packaging/ci/upload.{sh,ps1}`: fuera la subida al Generic Package Registry.
- App (`client`): `update_check/driver.rs` (URL de `releases/latest`, `RELEASE_HOST = "github.com"` + prefijo de ruta `/VulnerablePlanet/origami-patterns/`), `feed.rs` (`tag_name`, `html_url`, rechazo de `draft`/`prerelease`), sus tests y fixtures.
- Guardas de `client/src/packaging_guards.rs` reescritas contra los workflows (solo invariantes reales; ver `design.md` D8).
- `Cargo.toml` (`repository`; `authors` NO cambia), `homepage` del empaquetado, README, `client/README.md`, `db/README.md`, `openspec/config.yaml`.
- Push del historial (ramas y etiquetas), rulesets, espejo GitHub→GitLab (`mirror-gitlab.yml`), GitLab en solo lectura con CI/CD desactivado y baja del runner local.
- `.github/workflows/mirror-gitlab.yml` (se activa en el corte; ver `design.md` D-espejo).
- ADR-0015 y deltas de spec.

### Fuera
- Reescribir el historial o el email (decisión del usuario).
- MRs, issues, trazas de pipelines y variables de GitLab (se quedan en GitLab, espejo de solo lectura).
- Mejoras de CI (clippy con `DEBUG_ASSERTIONS=false`, `check` frente a `build` en wasm, `--lib`): en un cambio posterior.
- Descarga y autoactualización (`actualizacion-automatica`), inmutabilidad de releases, `environment` con revisores.
- Reescribir el histórico de `instalador-escritorio`: se supera con deltas, no se edita.

## Capacidades

### Nuevas
- `ci-pipeline`: la puerta de verificación en GitHub Actions. Disparadores (`pull_request` y nunca `pull_request_target`, `push` a `main`/`staging`, `workflow_dispatch`), `concurrency`, `permissions: contents: read`, acciones fijadas por SHA completo, `[profile.ci]` en `engine-test`, sin runners propios.
- `repo-hosting`: historial intacto, ramas y etiquetas migradas, visibilidad controlada por el usuario, rulesets, GitLab como espejo de solo lectura.

### Modificadas
- `release-pipeline` (definida en `instalador-escritorio`, aún sin archivar): «Release con sumas» pasa a assets de una GitHub Release creada como borrador y publicada al final; «runner protegido» se sustituye por «sin runner propio; `contents: write` solo en `publish`»; «jobs existentes intactos» se reescribe para workflows; el ensayo no publica.
- `update-notice`: el origen pasa a la API de Releases de GitHub; solo se abren enlaces `https://github.com/VulnerablePlanet/origami-patterns/…`; se rechazan `draft` y `prerelease`; un 403/429 por límite de peticiones es silencio.

## Enfoque por lotes

| Lote | Contenido | Criterio de salida |
|---|---|---|
| 1 | gitleaks local (aviso temprano); remoto `github`; force-push de nuestro `main` sobre el commit inicial (con confirmación del usuario en ese momento), push de `staging` y de la rama; `ci.yml`; guardas de CI | CI verde ≥ 2 veces + tabla `df -h` / `du -sh target` / tamaño de caché / minutos por job |
| 2 | `release.yml`, `upload.*`, ensayo | `.exe`, `.deb`, AppImage y `.sha256` como artefactos; sin Release |
| 3 | App, `Cargo.toml`, docs, ADR, `config.yaml`, deltas | `cargo test -p client` verde en GitLab y en el CI nuevo |
| 4 | **Corte**: congelar la otra sesión → último push de todas las ramas vivas y etiquetas → cambio de remoto (uno solo: los worktrees comparten `.git`) → borrar `.gitlab-ci.yml` → activar el espejo GitHub→GitLab (token de proyecto de GitLab como secreto `GITLAB_MIRROR_TOKEN`) → GitLab: CI/CD desactivado, ramas protegidas solo para el token, README que apunta a GitHub → baja del runner 57044373 → rulesets → gitleaks → el usuario lo hace público | Ramas en GitHub; CI verde en `staging`; gitleaks revisado |
| 5 | Primera Release real `v0.1.0` | `releases/latest` la devuelve y el aviso de la app la ve |

Hasta el corte, GitLab sigue siendo el remoto de trabajo y GitHub se sincroniza con **push manual a un segundo remoto** (`design.md` D1). Los lotes 1-2 se prueban en el destino privado (vía C) disparando a mano para gastar lo mínimo de la cuota privada (`design.md` D3 y «Minutos en privado»). Descartadas: vía A (repo de ensayo aparte: ya no hace falta) y vía B (corte primero).

## Áreas afectadas

| Área | Impacto |
|---|---|
| `client/src/update_check/{driver,feed}.rs`, `client/src/packaging_guards.rs`, `client/src/projects_ui/{paint,tests_actualizacion}.rs` | Modificadas (solo nativo; wasm no cambia) |
| `.github/workflows/*` | Nuevas |
| `.gitlab-ci.yml` | Se borra en el corte |
| `packaging/ci/upload.*`, `Cargo.toml`, `client/Cargo.toml`, docs, `openspec/config.yaml` | Modificadas |
| `engine`, `editor-core`, `formats`, `data`, `persistence`, `ai-service` | Sin cambios de código; solo un comentario en `ai-service/Dockerfile` |
| `docs/adr/0015-…` | Nuevo: supera ADR-0014 D12, la etapa 1 de su tabla, la referencia a `.gitlab-ci.yml` de D10 y la guarda de la plantilla NSIS; D9 y D11 se mantienen, con D11 en `container: ubuntu:22.04` sobre `ubuntu-24.04` |
| `openspec/changes/instalador-escritorio/tasks.md` | 6.5, 6.6 y 6.7 se marcan «sustituida por migracion-github»; 0.2 se funde con el gitleaks del lote 4 |

## Riesgos

| Riesgo | Probabilidad | Mitigación |
|---|---|---|
| Cuota privada (12 USD/mes de cómputo; Windows 1,67× Linux) agotada en los lotes 1-2 | Media | Disparo solo manual, reintentar solo lo fallido, `timeout-minutes`; estimado ≈ 5-6 USD; plan B: hacerlo público antes |
| Disco de 14 GB en los jobs de Bevy (también en privado, con 2 CPU) | Alta | `CARGO_INCREMENTAL=0`, liberar disco a mano; `line-tables-only` solo si se mide que falta; medir en el lote 1 |
| Caché de más de 10 GB | Media | `rust-cache` con `save-if`; el release no cachea `target/` |
| gitleaks encuentra un secreto que obligue a reescribir | Baja | Se corre al empezar el lote 1, antes del primer push |
| «Block command line pushes…» activado rechazaría el push del historial | Media | Precondición: no activarlo (el email es público por decisión) |
| Guardas reescritas que dejan el release sin vigilancia | Media | Una guarda por invariante real, probada por mutación |
| `ubuntu-22.04` hospedado retirado el 17-abr-2027 | Baja | Contenedor `ubuntu:22.04`, nunca `runs-on` |
| `owner/repo` grabado en el binario | Baja | Ya está decidido; renombrarlo exige otra release |

## Rollback

- Lotes 1-3: revert de commits en la rama y borrar ramas/ejecuciones del destino privado; GitLab sigue siendo el primario.
- Lote 4: hasta activar el espejo, volver atrás = `git remote set-url origin <gitlab>`. Como los SHAs son iguales no hay nada que reconciliar. No se activa el espejo ni se desactiva el CI de GitLab hasta tener el CI verde en GitHub (desactivar el espejo = borrar el workflow). Hacerlo público no tiene vuelta atrás práctica: de ahí gitleaks antes.
- Lote 5: borrar la Release y la etiqueta.

## Dependencias

- gitleaks (versión fijada) en local.
- La otra sesión en un punto de corte (lote 4).
- Archivar `instalador-escritorio` (sdd-archive) es PRERREQUISITO de archivar `migracion-github` (sus specs base); va como tarea de CIERRE, no de inicio.
- Token de proyecto de GitLab (permisos mínimos) guardado como secreto de GitHub, para el espejo.

## Criterios de éxito

- [ ] `git log --all` en GitHub con los mismos SHAs que GitLab para cada rama migrada.
- [ ] gitleaks sobre toda la historia: 0 hallazgos o hallazgos revisados por el usuario.
- [ ] `ci.yml` verde ≥ 2 veces con tabla de disco y tiempo; ningún job por encima de 14 GB.
- [ ] El ensayo produce los 3 paquetes y los `.sha256`; `publish` no corre.
- [ ] En GitHub están `main`, `staging`, las ramas vivas y `abandonado/*`; 0 refs `refs/merge-requests/*`.
- [ ] GitLab es espejo de solo lectura: un push a `staging` en GitHub aparece en GitLab; CI/CD desactivado; el runner local desregistrado.
- [ ] `v0.1.0`: el aviso de la app la detecta desde `releases/latest`.

## Decisiones del usuario

| # | Decisión | Estado |
|---|---|---|
| 1 | Repo destino `VulnerablePlanet/origami-patterns`, ya PRIVADO: los lotes 1-2 se prueban en él (vía C), no en un repo de ensayo; se hace público tras gitleaks | **Tomada por el usuario, 2026-11-25** |
| 2 | `authors` = nombre + email personal (ya está así); el email será público, así que NO se reescribe el historial (sin filter-repo, SHAs intactos, sin commit-map ni rebase de la otra sesión) | **Tomada por el usuario, 2026-11-25** |
| 3 | El commit inicial del destino (solo `LICENSE`, blob distinto al nuestro: un merge daría conflicto add/add y una raíz espuria) se sustituye con force-push de nuestro `main` al empezar el lote 1, con confirmación del usuario en ese momento | **Tomada por el usuario, 2026-11-25** |
| 4 | Se puede congelar la otra sesión (`feat/asignacion-automatica-y-reparacion`, `wip/lote-1`) durante el corte, que queda: congelar → último push → cambio de remoto → espejo GitHub→GitLab y GitLab en solo lectura → baja del runner 57044373 → rulesets → gitleaks → el usuario lo hace público | **Tomada por el usuario, 2026-11-25** |
| 5 | CI con paridad exacta de comandos (mejoras después); ramas `main`, `staging`, las vivas y las etiquetas `abandonado/*`, nunca `refs/merge-requests/*`; merge commit; `main` exige solo el CI verde | **Tomada por el usuario, 2026-11-25** |
| 6 | GitLab NO se archiva: queda como ESPEJO de solo lectura y se sigue usando; GitHub es la única fuente de verdad. Espejo por workflow de GitHub Actions (`mirror-gitlab.yml`) con token de proyecto de GitLab; el push dual desde local se descarta (no captura los merges hechos en la web) | **Tomada por el usuario, 2026-11-25** |
| 7 | Ensayo de release: sin input `dry_run`; `workflow_dispatch` NUNCA publica, solo el push de una etiqueta `vX.Y.Z` | **Tomada por el usuario, 2026-11-25** |
| 8 | Servir el feed de versiones desde un dominio propio para no grabar ningún host en los binarios antes de `v0.1.0` | **Tomada por el usuario, 2026-11-25: opción A.** La app consulta directamente `https://api.github.com/repos/VulnerablePlanet/origami-patterns/releases/latest`, SIN dominio propio por ahora. Condición: repo y host AISLADOS en constantes únicas (`RELEASE_REPO`, `LATEST_RELEASE_URL`, `RELEASE_HOST`), de las que se deriva todo lo demás, de modo que pasar a dominio propio (opción B, prevista en el cambio `actualizacion-automatica` antes de `v0.1.0`) sea tocar un solo sitio. Razón: no bloquear la migración con la compra y el despliegue de un dominio. Riesgo: si `v0.1.0` sale antes de B, esas instalaciones quedan atadas a la URL de GitHub (y a su límite de 60 peticiones/hora anónimas) hasta que el usuario actualice a mano. |
