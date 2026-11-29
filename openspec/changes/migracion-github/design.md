# Design: migración del proyecto de GitLab a GitHub

Cambio `migracion-github` · fase `sdd-design` · 2026-11-25 · base: `proposal.md` (actualizada con las decisiones del usuario del 2026-11-25), `exploration.md` y las specs `ci-pipeline`, `release-pipeline`, `repo-hosting` y `update-notice`.

Convención: **[V]** verificado en una fuente (lista al final); **[M]** medido o leído en este repo o con `gh`; **[?]** se mide en el lote indicado.

## Enfoque técnico

El historial viaja TAL CUAL (decisión 2: sin reescritura, SHAs intactos), así que la migración ya no es un acontecimiento único sino una **sincronización**: GitHub (`VulnerablePlanet/origami-patterns`, privado hoy [M]) recibe nuestras ramas por `git push` mientras GitLab sigue siendo el remoto de trabajo, y el corte se reduce a cambiar `origin`. El CI se porta con **paridad de comandos** (decisión 5) a dos workflows: `ci.yml` (9 jobs de verificación) y `release.yml` (5 de release). La app solo cambia el origen del aviso (`driver.rs`, `feed.rs`). No toca código WASM: `update_check` es `cfg(not(wasm32))` y el resto de crates no cambia.

## Lotes reordenados

| Lote | Contenido | Dónde | Salida |
|---|---|---|---|
| 1 | gitleaks local de toda la historia (aviso temprano, ver D2); remoto `github`; force-push de `main` (con confirmación del usuario en ese momento), push de `staging` y `feat/migracion-github`; `ci.yml`; guardas de `ci.yml` | Destino privado (vía C) | `ci.yml` verde 2 veces; tabla `df -h` / `du -sh target` / tamaño de caché / minutos por job |
| 2 | `release.yml`, `upload.*` sin registro, guardas de release; borrar las guardas de `.gitlab-ci.yml` | Ídem | Ensayo: `.exe`, `.deb`, AppImage y `.sha256` como artefactos; `publish` omitido |
| 3 | App (`driver.rs`, `feed.rs`, tests), `Cargo.toml`, docs, ADR-0015, `openspec/config.yaml`, tareas 6.5-6.7 | Rama; MR a `staging` en GitLab | `cargo test -p client` verde en GitLab Y en `ci.yml` |
| 4 | **Corte** (decisión 4): congelar la otra sesión → último push de todas las ramas vivas y etiquetas `abandonado/*` → `set-url` de `origin` → PR en GitHub que borra `.gitlab-ci.yml` → espejo GitHub→GitLab (D-espejo) y GitLab en solo lectura (CI/CD off, ramas protegidas solo para el token, README) → baja del runner 57044373 → rulesets → gitleaks final → el usuario lo hace público | GitHub | Ramas en GitHub, CI verde en `staging`, 0 refs `refs/merge-requests/*` |
| 5 | `v0.1.0` | GitHub público | `releases/latest` la devuelve y el aviso la ve |

## Decisiones de arquitectura

### D1 — Sincronización hasta el corte: push manual a un segundo remoto

| Opción | Tradeoff | Decisión |
|---|---|---|
| **Push manual a `github`** | Cada push es deliberado: controla los minutos en privado; ningún token en GitLab; SHAs iguales, así que el push final del corte es fast-forward | **Elegida** |
| Espejo push GitLab→GitHub (Free) | Automático, pero guarda en GitLab un token con `contents`+`workflows`, empuja en cada push (gasta minutos si el workflow está en `main`/`staging`) y por defecto sobrescribe refs divergentes [V]; el force-push inicial del commit `LICENSE` se pelearía con él | Descartada |

Los 6 worktrees comparten un solo `.git` [M, `git worktree list`]: `git remote add github …` se ve en todos y no cambia `origin`; en el corte, UN `git remote set-url origin https://github.com/VulnerablePlanet/origami-patterns.git` cambia todos. No se usa `git remote rename` (reescribe `branch.*.remote` y dejaría ramas siguiendo a `gitlab`). Tras el `set-url`: `git remote remove github`, `git remote add gitlab <url>` (solo lectura) y `git fetch --prune origin`.

### D-espejo — GitLab como espejo de solo lectura, alimentado desde GitHub

Decisión del usuario (2026-11-25): GitLab NO se archiva y se sigue usando; GitHub es la única fuente de verdad. Un proyecto archivado no acepta push, por eso no se archiva.

| Opción | Tradeoff | Decisión |
|---|---|---|
| **Workflow `mirror-gitlab.yml`** en GitHub, en `push` de ramas y etiquetas, con token personal de GitLab (`GITLAB_MIRROR_TOKEN`, opción A: los de proyecto exigen Premium) | Captura TAMBIÉN los merges hechos en la web de GitHub; cuesta un secreto y minutos de Actions (segundos por push) | **Elegida** |
| Push dual desde local (a ambos remotos) | Sin secreto, pero NO captura los merges de la web de GitHub: GitLab divergería | Descartada |
| Espejo nativo de GitLab (pull) | Solo en planes de pago o con retrasos; el token vive en GitLab | Descartada |

Requisitos del workflow: permisos `contents: read` (el token de GitHub no escribe); acción o comandos fijados (SHA de 40 caracteres o `git push` a pelo); NO se ejecuta en PRs de forks (solo eventos `push`, sin `pull_request`); nunca empuja `refs/pull/*` (refspecs explícitos `refs/heads/*` y `refs/tags/*`); token de permisos mínimos (`write_repository`), sin `--force` salvo que se mida necesario. **Medido en el lote 4:** (1) NO fuerza, y la consecuencia es esta: si alguien escribe en GitLab, su rama diverge, el push no es fast-forward y el workflow FALLA (rojo visible) sin pisar nada; tampoco propaga a GitLab los borrados de rama ni los force-push hechos en GitHub (se replican a mano). El token de GitLab tiene que poder crear ramas/etiquetas nuevas; si una rama de GitLab es protegida, el token del espejo debe poder empujar a ella (tarea 4.7; con la opción A el token es del usuario, Maintainer, y empuja sin más). (2) Un refspec negativo (`^refs/remotes/origin/HEAD`) NO excluye esa ref en `git push` (git 2.55: creó `refs/heads/HEAD`), así que el workflow compone un refspec por rama en un bucle y excluye `HEAD` a mano; las etiquetas van por glob. (3) `actions/checkout` con `fetch-depth: 0` trae todas las ramas como `refs/remotes/origin/*` y todas las etiquetas; con `persist-credentials: false` el token de GitHub no queda en `.git/config`. Se crea en el lote 4 y empieza a correr en el corte, cuando se INVIERTE la dirección: hasta entonces GitLab es el remoto de trabajo y GitHub recibe push manual (D1).

**Decisión A del token (usuario, 2026-11-29).** `GITLAB_MIRROR_TOKEN` es un token PERSONAL de GitLab (`github-mirror-token`, solo `write_repository`, caduca 2027-01-31). Porqué: en GitLab.com los tokens de proyecto y de grupo requieren Premium (plan Free no los ofrece). Consecuencias: (1) el espejo empuja como el propio usuario (Maintainer), por lo que proteger ramas NO distingue espejo de push humano: se elimina el escenario «un push humano a GitLab es rechazado» y las ramas quedan protegidas para Maintainers, sin force-push; (2) hay que renovar el token antes de 2027-01-31, y al caducar el espejo falla en voz alta (rojo), sin pisar nada; (3) un token personal tiene el alcance de la cuenta, aunque su permiso se limite a `write_repository`. Alternativa B, descartada por ahora: deploy key SSH de escritura en el proyecto de GitLab (no caduca, no está atada a una persona, acotada a un solo repo) con el secreto de GitHub como clave privada; coste: cambiar el workflow a SSH y fijar `known_hosts`. Se retoma si el token personal molesta o antes de abrir el repo a más mantenedores.

Ajustes en GitLab: CI/CD desactivado (Settings → General → Visibility → CI/CD off), `.gitlab-ci.yml` borrado en el corte, runner 57044373 dado de baja, `main` y `staging` protegidas para Maintainers (opción A), y README/descripción que dicen que el desarrollo está en GitHub.

### D2 — gitleaks en dos puntos

Sin reescritura, gitleaks ya no depende del corte. Se corre **en local al empezar el lote 1** (versión fijada, `--log-opts=--all`, `--redact`): si encontrara un secreto que obligue a reescribir, el plan entero cambiaría, y es mejor saberlo antes del primer push (aunque el destino sea privado, es un tercero). El gate que decide la visibilidad sigue en el lote 4 (decisión 4), sobre todas las refs empujadas, y lo revisa el usuario (tarea 0.2 de `instalador-escritorio`).

### D3 — Disparo en privado: `workflow_dispatch` con rama por defecto temporal

`workflow_dispatch` exige que el workflow exista en la rama por defecto [V]; `push` solo dispara en `main`/`staging`, que no tienen `.github/` hasta el lote 3.

| Opción | Tradeoff | Decisión |
|---|---|---|
| **El usuario pone `feat/migracion-github` como rama por defecto del destino durante los lotes 1-2** (`gh repo edit --default-branch`) y lo devuelve a `main` al acabar | Ninguna ejecución accidental: solo corre lo que se lanza con `gh workflow run ci.yml --ref feat/migracion-github`; permite el ensayo de `release.yml`; cambio de un ajuste reversible en segundos, en un repo sin consumidores | **Elegida** |
| PR borrador `feat/migracion-github` → `staging` en el destino | `pull_request` usa el workflow del merge commit, sin tocar ajustes; pero cada push gasta un CI entero y no sirve para `release.yml` | Alternativa si el usuario no quiere tocar el ajuste |

Repetir solo lo que falló: `gh run rerun <id> --failed`.

### D4 — `ci.yml`: mapeo job → job

| GitLab | GitHub (`runs-on: ubuntu-24.04`) | Diferencias con causa |
|---|---|---|
| `engine:test` | `engine-test` | Ninguna en el comando (`--profile ci`) |
| `lint:fmt` | `lint-fmt` | Sin caché |
| `lint:clippy` | `lint-clippy` | — |
| `lint:clippy-client` | `lint-clippy-client` | `sudo apt-get install` de `libwayland-dev libxkbcommon-dev libudev-dev` (la imagen no los trae [V]); libera disco |
| `client:test` | `client-test` | Ídem |
| `client:wasm-build` | `client-wasm-build` | Sin `rustup target add` (lo da `rust-toolchain.toml`); libera disco |
| `figure-worker:wasm-build` | `figure-worker-wasm-build` | Ídem |
| `persistence:test` | `persistence-test` | `services.postgres` con `ports: 5432:5432` y `--health-cmd pg_isready`; `DATABASE_URL` pasa de `@postgres` a `@localhost` (job en el host [V]) |
| `db:migrate` | `db-migrate` con `container: postgres:16` + `services.postgres` | Paridad EXACTA: en contenedor el servicio se llama por su etiqueta [V], `PGHOST: postgres` y los 3 `psql` iguales. Corre SIEMPRE (sin `changes:`): cuesta segundos y el filtro de rutas no tiene equivalente por job |

Común: `on: pull_request` (a `main`/`staging`), `push` a `main`/`staging`, `workflow_dispatch`; nunca `pull_request_target`; sin etiquetas (sustituye a `.no_en_etiqueta`). `concurrency: {group: ci-${{ github.ref }}, cancel-in-progress: true}` (= `interruptible`). `permissions: contents: read`. `timeout-minutes` por job (30 motor/lint, 60 cliente) como tope de gasto. Acciones por SHA de 40 caracteres con la versión en comentario; los SHAs se resuelven en `sdd-apply` con `gh api repos/<accion>/git/ref/tags/<v>`, no se inventan aquí.

### D5 — Toolchain: `rust-toolchain.toml` como única fuente

En el host, `rustup toolchain install` (sin argumentos, lee el archivo) como primer paso: instala 1.97.1 con `rustfmt`, `clippy` y el target wasm, y separa su tiempo del de compilar. Descartado `dtolnay/rust-toolchain`: duplica la versión y añade una acción de terceros. Desaparece la duplicación «imagen `rust:1.97.1` = `channel`»; solo `package-linux` repite la versión (`rustup-init` y `RUSTUP_TOOLCHAIN`), y la vigila su guarda.

### D6 — Disco y caché

| Medida | Dónde | Por qué |
|---|---|---|
| `CARGO_INCREMENTAL=0` (env global) | Todos | Sin efecto en lo verificado; `incremental/` de Bevy no sirve en CI |
| Liberar disco (`sudo rm -rf /usr/local/lib/android /usr/share/dotnet /opt/ghc /usr/local/.ghcup`) con `df -h /` antes y después | Los 3 jobs de Bevy | 14 GB de SSD también en privado [V]; tres comandos, no una acción de terceros |
| `du -sh target` al final (`if: always()`) | Jobs Rust | Es la medida del lote 1 |
| `Swatinem/rust-cache` con `key: <job>` y `save-if: ${{ github.ref == 'refs/heads/main' \|\| github.ref == 'refs/heads/staging' \|\| github.event_name == 'workflow_dispatch' }}` | Jobs Rust de `ci.yml` | Los PR restauran de su rama base y no guardan (no llenan los 10 GB); el disparo manual guarda para poder medir en el lote 1 |
| `release.yml` NO cachea `target/`; solo `~/.cargo/bin` (cargo-about, cargo-packager) con `actions/cache` y clave por versión | Release | Corre en etiquetas y ensayos: guardar varios GB de `target/` release desplazaría la caché del CI |
| `CARGO_PROFILE_DEV_DEBUG=line-tables-only` | **Solo si** el lote 1 mide < 3 GB libres en un job | No cambia ningún comando, aserción ni resultado (solo quita variables locales de las trazas), pero sí cambia el perfil: se aplica únicamente si hace falta y se documenta con la medida |

Tope de caché: 7 cachés de dependencias; si la suma supera 10 GB [?, lote 1], se quita primero la de `figure-worker-wasm-build` (sin Bevy) y después se comparte nada (los `target/` son incompatibles, como ya advierte `.gitlab-ci.yml`).

### D7 — `release.yml`

```
on:
  push: { tags: ['v[0-9]+.[0-9]+.[0-9]+'] }   # filtro exacto [V]; corrige la exploración
  workflow_dispatch: {}                       # ensayo: sin inputs; NUNCA publica
permissions: { contents: read }
concurrency: { group: release-${{ github.ref }}, cancel-in-progress: false }
```

| Job | Runner | Puntos clave |
|---|---|---|
| `check-tag` | `ubuntu-24.04` | `if: github.event_name == 'push' && github.ref_type == 'tag'`; `env: CI_COMMIT_TAG: ${{ github.ref_name }}` y el mismo `rustc --test version.rs` (D10 de ADR-0014 intacto) |
| `licenses` | `ubuntu-24.04` | `cargo install cargo-about --locked --version 0.8.4`; `actions/upload-artifact` de `packaging/generated/`, `retention-days: 7` |
| `package-windows` | `windows-2022` | `shell: powershell` (5.1, conserva `$ErrorActionPreference = "Continue"`); mismos 4 comandos (D9); cargo-packager 0.11.8 descarga su NSIS 3.09 con SHA-1 [V]; plantilla `packaging/nsis/installer.nsi` sin cambios |
| `package-linux` | `ubuntu-24.04` + `container: ubuntu:22.04` | Primer paso `apt-get install … git` y DESPUÉS `actions/checkout` (clon real, no la descarga REST); rustup-init 1.29.3 con SHA-256; `$HOME/.cargo/bin` a `$GITHUB_PATH`; `APPIMAGE_EXTRACT_AND_RUN=1` |
| `publish` | `ubuntu-24.04` | ÚNICO con `permissions: contents: write`; mismo `if` que `check-tag`; sin checkout; `GH_TOKEN: ${{ github.token }}`, `GH_REPO: ${{ github.repository }}` |

Equivalente de `needs: optional` (en el ensayo `check-tag` se omite y GitHub omitiría también a sus dependientes): en los dos `package-*`, `if: ${{ !cancelled() && needs.licenses.result == 'success' && contains(fromJSON('["success","skipped"]'), needs.check-tag.result) }}`.

**El ensayo nunca publica, por construcción**: `publish` exige `push` de etiqueta, así que ningún `workflow_dispatch` publica, valga lo que valga `dry_run`. Decisión del usuario (2026-11-25): NO hay entrada `dry_run`; la puerta es el evento y la spec se alinea con ello.

Publicación idempotente (un reintento con `gh run rerun --failed` no duplica):

```
gh release view "$TAG" >/dev/null 2>&1 || gh release create "$TAG" --draft --verify-tag --title "Origami Patterns $TAG" --notes-file notes.md
gh release upload "$TAG" dist-release/* --clobber     # paquetes, .sha256 y SHA256SUMS
gh release edit "$TAG" --draft=false --latest
```

`releases/latest` excluye borradores [V]: el aviso nunca ve una Release a medio subir.

### D8 — Guardas de `packaging_guards.rs`

Lector nuevo, plano como el actual (sin dependencia YAML; la sintaxis la valida GitHub al disparar y, en local, `actionlint` opcional): `wf_top(yaml, clave)` trocea por claves de columna 0 (`on`, `permissions`, `concurrency`, `env`, `jobs`) y `wf_jobs(yaml)` por claves de 2 espacios bajo `jobs:`. Se prueba con fixtures en línea, como `el_lector_de_bloques_separa_trabajos_y_plantillas`.

| Grupo | Guardas | Destino |
|---|---|---|
| Invariantes del producto | packager = base de la plantilla NSIS (exactamente 2 instalaciones, en `package-windows` y `package-linux`); `package-linux` fija toolchain, `sha256sum -c`, deps, `--formats deb,appimage`, `APPIMAGE_EXTRACT_AND_RUN`; `check-tag` compila `version.rs` suelto y este es std puro; licencias donde el empaquetado las lee | **Sobreviven**, leyendo `release.yml` |
| Seguridad del workflow (nuevas) | Cada `uses:` con `@` + 40 hex; ningún `pull_request_target` ni `self-hosted`; `permissions` de nivel superior `contents: read` en los dos; `contents: write` solo en `publish`; `publish` y `check-tag` exigen `push` + etiqueta; `package-linux` usa `container: ubuntu:22.04` y ningún `runs-on: ubuntu-22.04` ni `*-latest` | **Nuevas** |
| Forma del CI | Los 9 jobs de `ci.yml` existen; `engine-test` con `--profile ci`; `ci.yml` sin `tags`; `release.yml` con exactamente los 5 jobs (ningún job de prueba: sustituye a «el ensayo solo empaqueta»); `cancel-in-progress` true/false | **Reescritas** |
| Scripts | `upload.*`: SHA-256, `.sha256`, `dist-release/`, y ahora que NO suben nada (sin `curl`, `JOB-TOKEN` ni `CI_API_V4_URL`) | **Reescrita** |
| Propias de GitLab | `stages`, `workflow:rules`, `.no_en_etiqueta`, `extends`/`rules`, `db:migrate` con `changes:`, `tags: [windows]`, `glab`/`RELEASE_TOKEN`/`release-cli`, `ci_blocks`/`ci_extends`/`CI_RESERVED` | **Se eliminan** en el lote 2: describen un mecanismo, no un invariante, y su sustituto es estructural |
| Coherencia del repo | `repository` de `Cargo.toml` = `https://github.com/` + `RELEASE_REPO` de `driver.rs` | **Nueva** (lote 3) |

Cada guarda nueva se prueba por mutación (patrón de la memoria «Puerta de lint en el CI»).

### D9 — Ajustes del repo (seguridad para el paso a público)

`Workflow permissions: Restricted` (lectura); «Require approval for all external contributors»; `sha_pinning_required: true` (existe en la API de permisos de Actions [M]); forks sin secretos y con `GITHUB_TOKEN` de solo lectura [V]; ningún secreto en `ci.yml`; secret scanning y push protection al hacerlo público; `dependabot.yml` para `github-actions` (actualiza los SHAs con PRs) como opcional del lote 4. **Precondición**: el usuario NO debe activar «Block command line pushes that expose my email»: con el email en el historial (decisión 2) rechazaría el push.

## Flujos

Transición y corte:

```
dev ──push──> GitLab (origin, CI GitLab) ──(manual, lotes 1-3)──> git push github ──> GitHub privado
                                                           gh workflow run ──> ci.yml / release.yml (dispatch)
Lote 4: congelar ─> push ramas+tags ─> set-url origin ─> PR borra .gitlab-ci.yml ─> espejo GitHub→GitLab (GitLab solo lectura, CI off)
        ─> baja runner ─> rulesets ─> gitleaks ─> [usuario] público
```

Release:

```
git push vX.Y.Z ─> check-tag ┐
                  licenses ──┼─> package-windows ─┐
                             └─> package-linux ───┴─> publish: create --draft ─> upload ─> edit --draft=false
workflow_dispatch: check-tag y publish omitidos; los paquetes quedan como artefactos
```

Aviso: arranque → `GET api.github.com/repos/VulnerablePlanet/origami-patterns/releases/latest` → `response_body` (no 2xx, incluidos 403/429 = silencio) → `parse_latest_release` (rechaza `draft`/`prerelease`) → `decide` → toast → «Ver la versión» → `is_allowed_release_url` → navegador.

## App: interfaces y cambios

```rust
// driver.rs
pub const RELEASE_REPO: &str = "VulnerablePlanet/origami-patterns";
pub const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/VulnerablePlanet/origami-patterns/releases/latest";
const RELEASE_HOST: &str = "github.com";
pub const GITHUB_API_VERSION: &str = "2026-03-10";
/// Petición pura (testeable): Accept vnd.github+json, X-GitHub-Api-Version, User-Agent.
pub fn release_request(url: &str) -> ehttp::Request;
```

- `is_allowed_release_url`: host exacto `github.com` (sin userinfo ni puerto, como hoy) Y ruta que empieza por `/VulnerablePlanet/origami-patterns/releases/tag/` seguida solo de `[A-Za-z0-9._+-]` y sin `..` (un `..` o `%2e` lo normaliza el navegador y saldría del repo).
- `X-GitHub-Api-Version: 2026-03-10`, no `2022-11-28`: esta pierde soporte el 10-mar-2028 [V] y quedaría grabada en binarios ya instalados; la nueva no cambia nada del endpoint de releases [V]. Cuando una versión deje de valer, la API contesta error y eso ya es silencio.
- `feed.rs`: lee `tag_name` y `html_url`; `FeedError::Upcoming` se sustituye por `Draft` y `Prerelease` (solo `Some(true)` rechaza, como hoy con `upcoming_release`). Fixture `GITHUB_LATEST` construido de la documentación (el repo es privado).
- Los 403/429 por límite (60/h anónima [V]) ya son `Err` en `response_body`; se añade un test explícito.

## Cambios de archivos

| Archivo | Acción | Lote |
|---|---|---|
| `.github/workflows/ci.yml` | Crear | 1 |
| `.github/workflows/release.yml` | Crear | 2 |
| `client/src/packaging_guards.rs` | Modificar (D8) | 1-3 |
| `packaging/ci/upload.sh`, `upload.ps1` | Modificar: fuera el bloque del registry | 2 |
| `client/src/update_check/{driver,feed}.rs` | Modificar | 3 |
| `client/src/projects_ui/{paint,tests_actualizacion}.rs` | `gitlab.example` → `github.example` | 3 |
| `Cargo.toml` | `repository` → GitHub; `authors` sin cambios (decisión 2) | 3 |
| `client/Cargo.toml` | `homepage = "https://github.com/VulnerablePlanet/origami-patterns"` en `[package.metadata.packager]`: el packager no lo toma de Cargo y lo escribe como `Homepage:` del `.deb` [M, código de 0.11.8] | 3 |
| `README.md`, `client/README.md`, `db/README.md`, `rust-toolchain.toml` (comentario), `openspec/config.yaml` | Modificar | 3 |
| `docs/adr/0015-ci-y-releases-en-github.md` | Crear: supera D12, la etapa 1 de la tabla, la mención a `.gitlab-ci.yml` de D10 y de la plantilla NSIS; D11 pasa a contenedor sobre `ubuntu-24.04`; D9 se mantiene | 3 |
| `docs/adr/0014-…` | Una línea «Superado en parte por ADR-0015» | 3 |
| `openspec/changes/instalador-escritorio/tasks.md` | 6.5, 6.6, 6.7 → «sustituida por migracion-github» | 3 |
| `.gitlab-ci.yml` | Borrar (PR en GitHub) | 4 |

## Estrategia de pruebas

| Capa | Qué | Cómo |
|---|---|---|
| Unidad (TDD) | `release_request` (cabeceras), `is_allowed_release_url` (~20 hostiles + ruta de otro repo, `..`, `%2e`, `gist.github.com`, `objects.githubusercontent.com`), `parse_latest_release` (GitHub, borrador, prerelease, `{"message":"Not Found"}`, límite), `response_body(403/429)` | `cargo test -p client update_check` |
| Guardas | Lector `wf_*` con fixtures; cada guarda nueva por mutación | `cargo test -p client packaging_guards` |
| Integración CI | `ci.yml` real | 2 ejecuciones verdes por dispatch |
| E2E release | Ensayo y `v0.1.0` | Artefactos del ensayo; `releases/latest` en el lote 5 |

## Minutos en privado (GitHub Free)

Fuente [V]: la cuota ya no es de minutos sino **12 USD/mes de cómputo** para repos privados; Linux 2 núcleos 0,006 USD/min, Windows 2 núcleos 0,010 USD/min (≈ 2 000 min Linux o 1 200 Windows; el «multiplicador» de Windows es 1,67×). Los runners privados son de **2 CPU / 8 GB / 14 GB** (los públicos, 4 / 16 / 14) [V]: todo irá ~1,5-2× más lento que en público. Artefactos: 500 MB (en GB-hora, compartidos con Packages); caché: 10 GB aparte. Sin método de pago, al agotarse se BLOQUEA (no se cobra). Público: gratis.

| Lote | Estimación [?] | Coste |
|---|---|---|
| 1 | 1 frío (~90 min) + ~4 tibios (~45 min), con reintentos solo de lo fallido | ~270 min Linux ≈ 1,6 USD |
| 2 | ~3 ensayos × (~55 min Linux + ~60 min Windows) | ≈ 2,8 USD |
| 3 | ~3 ejecuciones tibias | ≈ 0,8 USD |
| **Total** | | **≈ 5-6 USD de 12** |

Para minimizar: D3 (solo dispatch), `rerun --failed`, `timeout-minutes`, borrar los artefactos del ensayo tras descargarlos, y una alerta de presupuesto al 90 %. Si se agota: adelantar gitleaks y el paso a público (vía B).

## Migración y rollback

| Lote | Rollback |
|---|---|
| 1-2 | Borrar ramas/runs en el destino o revertir commits; GitLab intacto. Devolver la rama por defecto a `main` |
| 3 | Revert en la rama; con el destino privado la nueva URL da 404 = silencio, igual que hoy |
| 4 | Hasta activar el espejo: `git remote set-url origin <gitlab>` (después, borrar `mirror-gitlab.yml` y reactivar CI/CD en GitLab); los SHAs son iguales, no hay nada que reconciliar. Público no tiene rollback práctico (forks, cachés): de ahí gitleaks antes |
| 5 | Borrar Release y etiqueta |

## Riesgos

| Riesgo | Mitigación |
|---|---|
| Disco de 14 GB en Bevy | D6; medir en el lote 1 |
| Cuota privada agotada | D3, estimación ≈ 50 %; plan B: público antes |
| Rulesets no aplicables en privado con Free [?: la doc no lo dice; la API de lectura responde] | Crearlos antes; si no se aplican, crearlos o verificarlos justo DESPUÉS de hacerlo público |
| «Block command line pushes» activado | Precondición D9 |
| `ubuntu:22.04` sin `node` compatible para las acciones [?] | Glibc 2.35 basta para el Node de las acciones; se ve en el primer ensayo |
| Plugin ApplicationID de NSIS sin hash [V] | Riesgo conocido, igual que en GitLab |
| Guardas que dejan el release sin vigilar | D8 por mutación |

## Preguntas abiertas

- [x] `dry_run`: RESUELTO por el usuario (2026-11-25): se elimina la entrada; spec corregida.
- [x] Feed de versiones desde un dominio propio: RESUELTO por el usuario (2026-11-25), opción A: consulta directa a `api.github.com` con repo y host en constantes únicas; el dominio propio (opción B) se hace en `actualizacion-automatica` antes de `v0.1.0`.
- [ ] ¿El usuario acepta cambiar temporalmente la rama por defecto del destino (D3) o prefiere el PR borrador?
- [ ] Orden «rulesets → gitleaks → público»: si Free privado no aplica rulesets, pasan a justo después del cambio de visibilidad.

## Fuentes

Facturación de Actions (12 USD, tarifas, 500 MB, 10 GB): https://docs.github.com/en/billing/concepts/product-billing/github-actions · Runners hospedados (2/8/14 privado): https://docs.github.com/en/actions/reference/runners/github-hosted-runners · Eventos (`workflow_dispatch` en rama por defecto, forks): https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows · Sintaxis (filtro `v[12].[0-9]+.[0-9]+`, servicios por etiqueta o `localhost`): https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax · Versiones de la API: https://docs.github.com/en/rest/about-the-rest-api/api-versions y https://docs.github.com/en/rest/about-the-rest-api/breaking-changes · El resto, en `exploration.md` §13.

## Medidas del lote 1 (tarea 1.13, ejecuciones reales de `ci.yml`)

Ejecuciones de `workflow_dispatch` sobre `feat/migracion-github`: #1 `45716594792` (fría, 9/9 verde) y #2 `45718671453` (tibia, 9/9 verde). Runner `ubuntu-24.04`, repositorio privado.

| Job | #1 fría (min) | #2 tibia (min) |
|---|---|---|
| engine-test | 15,2 | 7,8 |
| client-test | 15,0 | 8,1 |
| client-wasm-build | 10,2 | 3,8 |
| lint-clippy-client | 4,4 | 3,0 |
| persistence-test | 3,2 | 1,7 |
| lint-clippy | 2,1 | 0,8 |
| figure-worker-wasm-build | 1,8 | 1,2 |
| db-migrate | 0,4 | 0,4 |
| lint-fmt | 0,2 | 0,4 |
| **Facturado** (redondeo hacia arriba por job) | **58 min** | **31 min** |
| **Coste estimado a 0,006 USD/min Linux** | **0,35 USD** | **0,19 USD** |

Duración de pared: #1 unos 15 min (la fija `engine-test`/`client-test`), #2 unos 10 min.

- **Disco** (`df -h /`, jobs de Bevy): antes de liberar 72 G de tamaño, 60 G usados, **13 G libres**; después de borrar android/dotnet/ghc, **33-34 G libres**. Liberar tarda 1-2 min por job. `target/` (`du -sh`, #1): engine-test 1,2 G, lint-clippy 542 M, lint-clippy-client 1,1 G, client-test **9,5 G**, client-wasm-build 4,4 G, figure-worker 618 M, persistence-test 1,3 G. Quedan > 20 G libres tras compilar: **NO** se aplica `CARGO_PROFILE_DEV_DEBUG=line-tables-only`.
- **Caché** (`gh cache list`, tras #1 y #2): 7 cachés, **3,22 GB** en total (client-test 922 MB, client-wasm-build 812 MB, lint-clippy-client 401 MB, engine-test 330 MB, persistence-test 329 MB, lint-clippy 256 MB, figure-worker 248 MB). Muy por debajo del tope de 10 GB: no se quita la de `figure-worker-wasm-build`. La #2 restauró todas (`Cache hit`).
- **Escenarios (1.14)**, en una rama desechable `prueba/sql-roto` (borrada después) con `SELEC esto no es sql;` añadido a `db/seed.sql`: `db-migrate` FALLÓ en el paso `psql -v ON_ERROR_STOP=1 -f db/seed.sql` (ejecución `45719840418`). Un segundo `workflow_dispatch` sobre la misma rama (`45719950838`) dejó la primera en `cancelled` (los 7 jobs en curso `cancelled`; `lint-fmt` ya había terminado): `concurrency` con `cancel-in-progress: true` funciona. La segunda se canceló a mano para no gastar minutos.

## Medidas del lote 2 (tareas 2.6-2.9, ensayo real de `release.yml`)

Ejecución verde: `45729401869` (`workflow_dispatch` sobre `feat/migracion-github`, commit `f818e66`). `licenses` OK 4 min 56 s, `package-linux` OK 20 min 03 s, `package-windows` OK 37 min 00 s, `check-tag` y `publish` OMITIDOS. 0 Releases (`gh release list`) y 0 etiquetas (`gh api .../tags`).

- **El ensayo destapó una licencia no aceptada (`45728460416`, rojo real).** `cargo about generate` falló con `MIT-0` en `encase`, `encase_derive` y `encase_derive_impl` 0.12.0 (dependencias de Bevy). `MIT-0` es MIT sin la cláusula de atribución (más permisiva); se añadió a `about.toml` y a la guarda de la lista aceptada. Aparece además un `ERROR ... failed to parse license 'GPL-2.0'` que NO hace fallar el job (sale de un crate cuyo `license` es `Apache-2.0 OR GPL-2.0-only`; se aceptó por la rama Apache); conviene revisarlo si cargo-about lo endurece.
- **Suelo de glibc (2.7):** máximo `GLIBC_2.35` en el binario del `.deb` y en el del AppImage (`objdump -T` en Docker `ubuntu:22.04`; también aparecen 2.33 y 2.34; ninguno supera 2.35). El AppImage empaqueta además `libffi.so.8` y `libwayland-client.so.0`. Cumple la spec «suelo de glibc».
- **Acciones de Node en el contenedor (2.8):** el contenedor es `docker.io/library/ubuntu:22.04`; el runner monta SUS `externals` (`/home/runner/actions-runner/cached/2.338.2/externals` → `/__e:ro`), así que las acciones de Node corren con el Node del runner y no con el de la imagen. `actions/checkout`, `actions/cache`, `actions/download-artifact` y `actions/upload-artifact` terminaron OK dentro del contenedor, y `checkout` vio `git version 2.34.1` (clon real, no descarga REST). Riesgo del diseño cerrado.
- **Licencia no aceptada hace fallar `licenses` (2.8):** rama `prueba/licencia-rechazada` (quitaba `MIT-0`; empujada solo a `github`, borrada en remoto y local): ejecución `45733083357`, `licenses` FALLÓ con `failed to satisfy license requirements ... license = "MIT-0"` y los demás jobs quedaron omitidos.
- **Disco en `package-linux` (contenedor):** `df -h /` = 72 G, 12 G libres antes de compilar y 7,6 G tras compilar y empaquetar (`target` = 2,6 G). En el contenedor no se puede liberar el disco del host (android/dotnet/ghc no están montados); alcanza, pero con margen menor que en `ci.yml`. Si el cliente crece, medir antes.
- **Artefactos** (size_in_bytes): `dist-linux` 60,5 MB (`.deb` 32,1 MB + AppImage 29,2 MB + 2 `.sha256`), `dist-windows` 15,9 MB (`*-setup.exe` + `.sha256`), `licenses` 39,5 kB. Las sumas de ambos se comprobaron con `sha256sum -c`: OK. Se borraron los tres con `gh api -X DELETE` tras descargarlos (`total_count` = 0).
- **Coste (2.9).** `.../runs/ID/timing` devuelve `total_ms: 0` en este repo, así que se estima por la duración de cada job (redondeo hacia arriba por job): el ensayo verde = 5 + 21 min Linux y 37 min Windows; más los dos rojos y la cancelada (6 + 2 + 1 min Linux). Total del lote ≈ 35 min Linux (0,21 USD) + 37 min Windows (0,37 USD) ≈ **0,58 USD** de 12 (la estimación del diseño era 2,8 USD para tres ensayos). `cargo-packager` y `cargo-about` se instalaron en frío (`actions/cache` solo guardará el binario tras un éxito: un segundo ensayo será más barato).
- **Rama por defecto:** sigue siendo `feat/migracion-github`; devolverla a `main` es la tarea 2.10 (del usuario).

Desviaciones del lote 2 respecto al diseño: (1) cada paso de `package-windows` fija `$ErrorActionPreference = "Continue"` y lleva un solo comando nativo al final, porque GitHub termina un paso PowerShell con el código del ÚLTIMO comando nativo; (2) los `upload.*` ya no leen `CI_COMMIT_TAG`: la versión sale siempre del `Cargo.toml` (igual a la etiqueta porque `check-tag` lo comprueba); (3) se conserva un lector mínimo de `.gitlab-ci.yml` (`ci_block`, `CI_JOBS_DE_PRUEBA`) porque la guarda de paridad 1.10 lo necesita, hasta el corte (4.6); (4) `actions/cache` (v6.1.0 `55cc8345863c7cc4c66a329aec7e433d2d1c52a9`), `actions/upload-artifact` (v7.0.2 `cf430e030ddbb5b0abf93d22962f4752f3646cd9`) y `actions/download-artifact` (v8.0.2 `9000827ccba6bdab643e8b6fd33ac0654aef8333`), SHAs resueltos con `gh api` (son commits directos).

## Medidas del lote 4 (corte y espejo, 2026-11-29)

- **Espejo:** `Mirror GitLab` tarda unos 12 s por ejecución: el merge del PR #1 (`614a26a`, run `46213478458`) llegó a `staging` de GitLab en 12 s con el mismo SHA, y el del PR #2 `staging` a `main` (`eba3062`, run `46226617159`) también. Los pushes del espejo no disparan pipelines en GitLab (CI/CD desactivado, 0 runners).
- **Token del espejo (opción A):** personal, `write_repository`, caduca 2027-01-31; ver D-espejo. Recordatorio: renovarlo antes.
- **Refs de GitLab:** el espejo no empuja `refs/pull/*` (0 medidas). GitLab conserva sus 14 `refs/merge-requests/*` propias (historial de MR de antes del corte); el espejo no las toca y GitHub tiene 0.
- **Ajustes de GitHub (4.10, 4.13):** ruleset «main y staging» activo sin bypass (`deletion`, `non_fast_forward`, `pull_request` con 0 aprobaciones y solo merge commit, `required_status_checks` con los 9 jobs de `ci.yml`, `strict` false); Actions con `sha_pinning_required`, permisos de `GITHUB_TOKEN` en `read`, sin aprobar PR desde Actions y aprobación a todos los externos; repo público con secret scanning y push protection.
