# Propuesta: migración del proyecto de GitLab a GitHub

Cambio `migracion-github` · fase `sdd-propose` · 2026-11-25 · base: `exploration.md` (mismo directorio).

## Intención

GitHub pasa a ser el host primario y público (Apache-2.0) en **`VulnerablePlanet/origami-patterns`**; GitLab (`recyclators/origami-patterns`) queda archivado como registro de MRs y SHAs originales. Motivos: runners hospedados gratis en Windows y Linux (adiós al runner del PC del usuario y a la cuota de 400 min/mes) y base para `actualizacion-automatica`, que va DESPUÉS.

**Hecho que condiciona todo** (medido con `gh`, 2026-11-25): el repo destino YA es **público**, rama por defecto `main`, un commit «Initial commit» con solo `LICENSE`. Todo push es público al instante: el email y gitleaks se resuelven ANTES del primer push. El agente nunca cambia la visibilidad.

## Alcance

### Dentro
- `.github/workflows/ci.yml` (9 jobs, paridad exacta con `.gitlab-ci.yml`) y `release.yml` (`check-tag`, `licenses`, `package-windows`, `package-linux` en `container: ubuntu:22.04`, `publish` con `gh release create`, ensayo `workflow_dispatch` `dry_run`).
- `packaging/ci/upload.{sh,ps1}`: fuera la subida al Generic Package Registry.
- App (`client`): `update_check/driver.rs` (URL de `releases/latest`, `RELEASE_HOST = "github.com"` + prefijo de ruta `/VulnerablePlanet/origami-patterns/`), `feed.rs` (`tag_name`, `html_url`, rechazo de `draft`/`prerelease`), sus tests y fixtures.
- Guardas de `client/src/packaging_guards.rs` reescritas contra los workflows (solo invariantes reales; la forma se decide en `sdd-design`).
- `Cargo.toml` (`repository`, `authors`), README, `client/README.md`, `db/README.md`, `openspec/config.yaml`.
- Reescritura del email del historial, migración de ramas y etiquetas, rulesets, archivado de GitLab y baja del runner local.
- ADR nuevo y deltas de spec.

### Fuera
- MRs, issues, trazas de pipelines y variables de GitLab (se quedan en GitLab archivado).
- Mejoras de CI (clippy con `DEBUG_ASSERTIONS=false`, `check` frente a `build` en wasm, `--lib`): en un cambio posterior.
- Descarga y autoactualización (`actualizacion-automatica`), inmutabilidad de releases, `environment` con revisores.
- Reescribir el histórico de `instalador-escritorio`: se supera con deltas, no se edita.

## Capacidades

### Nuevas
- `ci-pipeline`: la puerta de verificación en GitHub Actions. Disparadores (`pull_request` y nunca `pull_request_target`, `push` a `main`/`staging`), `concurrency`, `permissions: contents: read`, acciones fijadas por SHA completo, `[profile.ci]` en `engine-test`, sin runners propios.

### Modificadas
- `release-pipeline` (definida en `instalador-escritorio`, aún sin archivar): «Release con sumas» pasa a assets de una GitHub Release creada como borrador y publicada al final; «runner protegido» se sustituye por «sin runner propio; `contents: write` solo en `publish`»; «jobs existentes intactos» se reescribe para workflows; el ensayo no publica.
- `update-notice`: el origen pasa a la API de Releases de GitHub; solo se abren enlaces `https://github.com/VulnerablePlanet/origami-patterns/…`; se rechazan `draft` y `prerelease`; un 403 por límite de peticiones es silencio.

## Enfoque por lotes

| Lote | Contenido | Criterio de salida |
|---|---|---|
| 0 | El usuario confirma las decisiones pendientes; activa «Keep my email addresses private» y «Block command line pushes…»; da el ID del noreply | Decisiones registradas |
| 1 | `ci.yml` con paridad; medir disco, caché y tiempo; guardas de CI | CI verde ≥ 2 veces + tabla `df -h` / `du -sh target` / tamaño de caché / duración por job |
| 2 | `release.yml`, `upload.*`, ensayo `dry_run` | `.exe`, `.deb`, AppImage y `.sha256` como artefactos; sin Release |
| 3 | App, `Cargo.toml`, docs, ADR, `config.yaml`, deltas | `cargo test -p client` verde en el CI nuevo |
| 4 | **Corte**: congelar la otra sesión, `git filter-repo` en un clon nuevo, gitleaks sobre la historia NUEVA (revisa el usuario), push de ramas y etiquetas (force-push sobre `main` con confirmación del usuario), rulesets, la otra sesión rebasa con `commit-map`, borrar `.gitlab-ci.yml`, archivar GitLab, desregistrar el runner 57044373 | Todas las ramas en GitHub; CI verde en `staging`; gitleaks limpio |
| 5 | Primera Release real `v0.1.0` | `releases/latest` la devuelve y el aviso de la app la ve |

**¿Dónde se prueban los lotes 1-2?** Dos vías:

| Vía | Ventajas | Inconvenientes |
|---|---|---|
| **A. Repo privado de ensayo** (p. ej. `VulnerablePlanet/origami-patterns-ensayo`; recibe la rama `feat/migracion-github` sin reescribir, porque es privado) | El CI está listo ANTES del corte: no hay ningún periodo sin puerta de CI; la congelación es corta; el destino recibe un único push limpio; permite ensayar `filter-repo` en paralelo | Cuota de minutos en privado y almacenamiento de artefactos (Windows cuenta doble) **[?] medir**; un repo extra que borrar después; las cachés se recalientan en el destino |
| **B. Corte primero** (lote 4 antes que 1-2) y CI en ramas del destino público | Minutos ilimitados y medidas sobre el repo real; sin un segundo repo | La congelación ocurre al principio y la otra sesión trabaja SIN puerta de CI mientras duren los lotes 1-2; los fallos de CI quedan a la vista |

**Recomendación: A.** Si la cuota no da, se pasa a B. Variante C, que decide solo el usuario: poner el destino en privado de forma temporal y usarlo como ensayo.

## Áreas afectadas

| Área | Impacto |
|---|---|
| `client/src/update_check/{driver,feed}.rs`, `client/src/packaging_guards.rs`, `client/src/projects_ui/{paint,tests_actualizacion}.rs` | Modificadas (solo nativo; wasm no cambia) |
| `.github/workflows/*` | Nuevas |
| `.gitlab-ci.yml` | Se borra en el corte |
| `packaging/ci/upload.*`, `Cargo.toml`, docs, `openspec/config.yaml` | Modificadas |
| `engine`, `editor-core`, `formats`, `data`, `persistence`, `ai-service` | Sin cambios de código; solo un comentario en `ai-service/Dockerfile` |
| `docs/adr/0015-…` (el número se confirma al escribirlo: 0011 está ocupado en otra rama) | Nuevo: supera ADR-0014 D12, la etapa 1 de su tabla, la referencia a `.gitlab-ci.yml` de D10 y la guarda de la plantilla NSIS; D9 y D11 se mantienen, con D11 en `container: ubuntu:22.04` sobre `ubuntu-24.04` |
| `openspec/changes/instalador-escritorio/tasks.md` | 6.5, 6.6 y 6.7 se marcan «sustituida por migracion-github»; 0.2 se funde con el gitleaks del lote 4 |

## Riesgos

| Riesgo | Probabilidad | Mitigación |
|---|---|---|
| Repo destino ya público: un push prematuro filtra el email | Alta | Ningún push al destino antes del lote 4; gitleaks y comprobación de autores antes del push |
| Disco de 14 GB en los jobs de Bevy | Alta | `CARGO_INCREMENTAL=0`, `debug=line-tables-only`, liberar disco a mano; medir en el lote 1 |
| Caché de más de 10 GB | Media | `rust-cache` con `save-if` en `staging`/`main`; medir el tamaño de cada caché |
| Cambian los 737 SHAs: unos 26 citados en docs, `.git-blame-ignore-revs`, engram y la otra sesión | Alta | `commit-map` fuera del repo, script de sustitución, congelación |
| Guardas reescritas que dejan el release sin vigilancia | Media | Una guarda por invariante real, probada por mutación |
| `ubuntu-22.04` hospedado retirado el 17-abr-2027 | Baja | Contenedor `ubuntu:22.04`, nunca `runs-on` |
| `owner/repo` grabado en el binario | Baja | Ya está decidido; renombrarlo exige otra release |

## Rollback

- Lotes 1-3: revert de commits en la rama; GitLab sigue siendo el primario.
- Lote 4: hasta archivar GitLab, el `origin` de GitLab está intacto (filter-repo se ejecuta en un clon aparte). Volver atrás = `git remote set-url` de vuelta y descartar las ramas de GitHub. No se archiva GitLab hasta tener el CI verde en GitHub. El email publicado NO tiene rollback: de ahí la puerta previa.
- Lote 5: borrar la Release y la etiqueta.

## Dependencias

- Cuenta `VulnerablePlanet` con el email privado activado y el ID del noreply.
- `git filter-repo` y gitleaks (versión fijada) disponibles en local.
- La otra sesión en un punto de corte (lote 4).
- Archivar `instalador-escritorio` antes que este cambio, para que los deltas se apliquen sobre las specs principales.

## Criterios de éxito

- [ ] `git log --all --format='%ae%n%ce'` en GitHub: solo el noreply; `Cargo.toml` y el `Maintainer:` del `.deb` sin el Gmail.
- [ ] gitleaks sobre toda la historia nueva: 0 hallazgos o hallazgos revisados por el usuario.
- [ ] `ci.yml` verde ≥ 2 veces con tabla de disco y tiempo; ningún job por encima de 14 GB.
- [ ] El ensayo `dry_run` produce los 3 paquetes y los `.sha256`; `publish` no corre.
- [ ] En GitHub están `main`, `staging`, las ramas vivas y `abandonado/*`; 0 refs `refs/merge-requests/*`.
- [ ] GitLab archivado y el runner local desregistrado.
- [ ] `v0.1.0`: el aviso de la app la detecta desde `releases/latest`.

## Decisiones pendientes del usuario (propuesta por defecto, pendiente de confirmar)

| # | Propuesta por defecto | Alternativa |
|---|---|---|
| 1 | Email: **B**, `git filter-repo --mailmap` + `--replace-text` para `authors`, una sola vez en un clon nuevo y con congelación | A (aceptar el email, irreversible) o C (snapshot, se pierde el historial) |
| 2 | `authors`: solo el nombre «Sergio Andres Botero Castro» | El noreply de GitHub (si cargo-packager exigiera email) |
| 3 | Lotes 1-2 en un repo privado de ensayo (vía A) | Vía B (corte primero), o C (destino privado temporal) |
| 4 | Commit inicial del destino: sustituirlo con un force-push sobre `main` en el corte (el `LICENSE` ya está en el repo) | Descartarlo de otra forma que el usuario decida |
| 5 | CI con paridad exacta; las mejoras, después | Las «puertas exactas» del brief ya en el lote 1 |
| 6 | Ramas: `main`, `staging`, las vivas y las etiquetas `abandonado/*`; sin `refs/merge-requests/*` | Las 27 ramas |
| 7 | Merge con merge commit; `main` protegida exigiendo solo el CI verde (0 aprobaciones) | squash o rebase |
| 8 | Congelar `feat/asignacion-automatica-y-reparacion` y `wip/lote-1` durante el lote 4 | A temporal y reescribir al final |
