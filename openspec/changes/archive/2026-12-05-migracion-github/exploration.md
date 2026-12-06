# Exploración: migración del proyecto de GitLab a GitHub (público, Apache-2.0)

Cambio `migracion-github` · fase `sdd-explore` · 2026-11-24 · rama `feat/migracion-github` (desde `origin/staging` 3c47d0e).

Convención: **[V]** = verificado en una fuente citada (URL al final); **[M]** = medido o leído en este repo; **[?]** = no verificado, hay que medirlo o preguntarlo.

## 1. Resumen

Decisión del usuario: GitHub pasa a ser el host primario (público, Apache-2.0); GitLab queda archivado como registro. Este cambio va ANTES de `actualizacion-automatica`.

Conclusiones, una línea cada una:

1. **El CI se porta casi uno a uno** (9 jobs de verificación + 5 de release → 2 workflows). Lo que NO tiene equivalente directo son las reglas `workflow:rules`/`.no_en_etiqueta` (en GitHub se resuelven por `on:` + un `if:` por job) y las ~20 guardas de `client/src/packaging_guards.rs` que parsean `.gitlab-ci.yml` con un lector de bloques propio: hay que reescribirlas contra `.github/workflows/*.yml`.
2. **`ubuntu-22.04` hospedado muere el 17-abr-2027** [V parcial, ver §3.3]. El `.deb`/AppImage necesita glibc 2.35 como suelo (ADR-0014 D11), así que `package:linux` debe correr en `container: ubuntu:22.04` sobre un runner `ubuntu-24.04`, no en `runs-on: ubuntu-22.04`.
3. **Windows deja de depender del PC del usuario**: `windows-2022` hospedado trae VS 2022 y NSIS; cargo-packager 0.11.8 además descarga su propio NSIS 3.09 con SHA-1 comprobado [V]. Las tareas 6.5/6.6/6.7 de `instalador-escritorio` quedan obsoletas y el runner local se desregistra.
4. **Disco (14 GB) es el riesgo técnico nº 1**, no el tiempo: el CI hospedado es gratis e ilimitado en repos públicos [V, dado]. Mitigaciones baratas y medibles: `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=line-tables-only`/`0`, `Swatinem/rust-cache` (no guarda crates del workspace ni incremental [V]) y liberar disco preinstalado en los jobs de Bevy. Hay que MEDIR en el primer lote (`df -h` antes y después).
5. **La app solo cambia en 2 sitios con lógica** (`driver.rs`: URL y `RELEASE_HOST`; `feed.rs`: parser) más tests, `Cargo.toml` (`repository`) y docs. `releases/latest` de GitHub excluye borradores y prelanzamientos [V]; la API anónima da 60 peticiones/h por IP [V]: una consulta por arranque casi nunca la agota, y un 403 ya es SILENCIO en la política actual.
6. **Email: hallazgo que cambia el problema.** Además de los 737 commits (autor Y committer con el Gmail del usuario), el email está en `Cargo.toml` (`authors`) y de ahí sale al campo `Maintainer:` del `.deb` publicado (guarda `el_maintainer_del_deb_sale_de_authors_del_workspace`). Un `--mailmap` solo no basta: hay que decidir también `authors`. **Recomendación: `git filter-repo` (mailmap + `--replace-text` del `Cargo.toml`) UNA vez, antes de publicar nada, y `authors` con un identificador neutro** (§7).
7. **Migrar historia**: `git push` explícito de `refs/heads/*` y `refs/tags/*` (27 ramas, 2 etiquetas anotadas `abandonado/*`), NO `--mirror` desde el clon de trabajo: GitLab expone 64 refs `refs/merge-requests/*` que no deben viajar [M, `git ls-remote`].
8. **Secuencia**: lote 1 CI de pruebas en un repo GitHub PRIVADO de ensayo (gratis hasta cierta cuota privada, ver pregunta 3) o directamente público tras limpiar el email → lote 2 release → lote 3 app → lote 4 corte de remoto → lote 5 público + gitleaks.

## 2. Inventario del CI actual y su equivalente (job → job)

Fuente: `.gitlab-ci.yml` (492 líneas, leído entero) [M]. Imagen de verificación `rust:1.97.1`; `variables.CARGO_HOME` se redirige al workspace SOLO porque la caché de GitLab únicamente admite rutas bajo el project dir (en GitHub no hace falta).

### 2.1 Cuándo corre (`workflow:rules` y plantillas)

| GitLab | Qué hace | Equivalente GitHub |
|---|---|---|
| `workflow:rules` MR / rama por defecto / `web`/`api` / etiqueta `^v\d+\.\d+\.\d+$` | Limitaba pipelines por la cuota de 400 min/mes (31-40 min por pipeline, 55 pipelines en septiembre) | `on: pull_request` (a `main`/`staging`), `push` a `main` y `staging`, `workflow_dispatch`. **Sin cuota** en público [V, dado]: ya no hace falta ahorrar; se puede además verificar ramas por `push` si se quiere. |
| `default.interruptible: true` | Un push cancela el pipeline anterior de la rama/MR | `concurrency: { group: ci-${{ github.workflow }}-${{ github.ref }}, cancel-in-progress: true }` en `ci.yml`; en `release.yml` **`cancel-in-progress: false`** (equivale a `.release.interruptible: false`) [V sintaxis]. |
| `.no_en_etiqueta` (8 jobs de prueba no corren en etiqueta ni en dry-run) | Ahorra cuota | `ci.yml` no se dispara por etiquetas (`on.push.branches` sin `tags`). El ensayo vive en `release.yml`, que ya no contiene jobs de prueba: la plantilla desaparece. |
| `.release` (corre en etiqueta o en ensayo `RELEASE_DRY_RUN=1` desde `web`) | Empaquetado | `release.yml`: `on: push: tags: ['v*.*.*', '!v*-*']` + `workflow_dispatch` con `inputs.dry_run: {type: boolean, default: true}` [V sintaxis]. El glob de GitHub NO expresa «dígitos»: `v*.*.*` también casa `v1.2.3.x`, por eso `release:check-tag` se queda como job y valida el regex `^v[0-9]+\.[0-9]+\.[0-9]+$` con bash antes de empaquetar. |
| `.release_solo_etiqueta` (`check-tag`, `publish` nunca en ensayo) | | `if: github.ref_type == 'tag' && !(inputs.dry_run)` en esos dos jobs. |

### 2.2 Jobs

| Job GitLab (imagen; deps; comando) | Caché / extras | Job GitHub (`runs-on`) | Notas |
|---|---|---|---|
| `engine:test` (`rust:1.97.1`; `cargo test --workspace --exclude client --profile ci`) | `target/`+`.cargo/registry/`, key por job | `ci.yml` `engine-test` (`ubuntu-24.04`) | `[profile.ci]` obligatorio: en debug eran 50-60 min [M, Cargo.toml]; con perfil 3 min 15 s con 616 tests [M]. `timeout-minutes: 30`. La aritmética flotante difiere entre plataformas (ADR/ memoria: waterbomb Windows≠Linux): el runner es Linux como hoy, sin riesgo nuevo. |
| `lint:fmt` (`cargo fmt --all --check`) | sin caché | `lint-fmt` | No compila: instalar solo rustfmt (rustup lo hace por `rust-toolchain.toml`). |
| `lint:clippy` (`cargo clippy --workspace --exclude client --all-targets -- -D warnings`) | caché | `lint-clippy` | |
| `lint:clippy-client` (apt `libwayland-dev libxkbcommon-dev libudev-dev`; `cargo clippy -p client --all-targets -- -D warnings`) | caché | `lint-clippy-client` | `sudo apt-get install` (la imagen hospedada NO trae esos `-dev` [V, README de la imagen: no figuran]). **Disco**: Bevy en debug. |
| `client:test` (mismas apt; `cargo test -p client`) | caché | `client-test` | Mismo job de disco crítico. |
| `client:wasm-build` (`rustup target add wasm32…`; `cargo build --target wasm32-unknown-unknown -p client`) | caché | `client-wasm-build` | El target ya lo declara `rust-toolchain.toml`. En GitLab pasó de ~15 min a superar 60 al optimizar dependencias [M, Cargo.toml]: no tocar `[profile.dev.package."*"]`. |
| `figure-worker:wasm-build` | caché | `figure-worker-wasm-build` | No necesita librerías gráficas. |
| `persistence:test` (`services: postgres:16`, `DATABASE_URL=postgres://origami:origami@postgres:5432/…`) | caché | `persistence-test` con `services.postgres` (`image: postgres:16`, `env`, `ports: 5432:5432`, `options: --health-cmd pg_isready …`) | **Cambia el host**: el job corre en el host, no en contenedor → `DATABASE_URL=…@localhost:5432/…` [?: comportamiento estándar de `services`, confirmar en el primer run]. |
| `db:migrate` (imagen `postgres:16` + service; `until pg_isready`; 3 `psql -v ON_ERROR_STOP=1`; `rules: changes: db/**/*`, nunca en etiqueta/ensayo) | — | `db-migrate` con `services.postgres` y `psql` del runner (o `apt install postgresql-client`) | `changes:` → `on.pull_request.paths` no sirve por job. Con minutos gratis: **correrlo siempre** (cuesta segundos) y se evita un filtro de rutas que además ya fallaba en silencio por diseño. [?] confirmar `psql` en la imagen. |
| `release:check-tag` (`.pre`; `rustc --edition 2021 --test client/src/update_check/version.rs`; el test lee `CI_COMMIT_TAG`) | — | `release.yml` `check-tag` (`ubuntu-24.04`) | `env: CI_COMMIT_TAG: ${{ github.ref_name }}` conserva el test sin tocar `version.rs` (std puro). Añade la comprobación del regex de §2.1. |
| `release:licenses` (`.pre`; `cargo install cargo-about --locked --version 0.8.4`; genera `packaging/generated/THIRD_PARTY_LICENSES.html`; artefacto 1 semana) | caché de `.cargo/bin` | `licenses` + `actions/upload-artifact` (`retention-days: 7`) | Los jobs de paquete lo bajan con `actions/download-artifact` (GitLab lo pasaba solo vía `needs`). `cargo install` cuesta minutos: cachear `~/.cargo/bin` con `actions/cache`. |
| `package:windows` (runner shell local, etiqueta `windows`, Protected; `cargo install cargo-packager --locked --version 0.11.8`; `cargo build --release -p client --locked`; `cargo packager --release --formats nsis -p client`; `upload.ps1`) | `GIT_CLEAN_FLAGS` para conservar `target/` | `package-windows` en `windows-2022` | Sin runner propio. `cargo install cargo-packager` tardó 366 s en Windows [M, design.md]: cachear el binario. `shell: powershell` o `pwsh`: el script usa 5.1 (`$ErrorActionPreference = "Continue"` aún necesario para el stderr de cargo). |
| `package:linux` (`ubuntu:22.04`; rustup-init 1.29.3 con SHA-256; `RUSTUP_TOOLCHAIN=1.97.1`; `APPIMAGE_EXTRACT_AND_RUN=1`; `cargo packager --release --formats deb,appimage`; `upload.sh`) | `target/`, `.cargo/`, `.rustup/`, `.cache/` | `package-linux`: `runs-on: ubuntu-24.04` + `container: ubuntu:22.04` | Se conserva la instalación de rustup con SHA-256 (guarda `package_linux_fija_la_toolchain_del_repo`). En un contenedor `ubuntu:22.04` pelado `actions/checkout` no encuentra git y cae a descarga REST [?]: instalar `git` antes o aceptarlo. `FUSE` no hace falta (`APPIMAGE_EXTRACT_AND_RUN`). |
| `release:publish` (`alpine:3.21` + `glab`; sube al Generic Package Registry, `SHA256SUMS`, `glab release create … --assets-links`) | — | `publish` (`ubuntu-24.04`, `permissions: contents: write` SOLO este job) | `gh release create "$TAG" dist-release/* --title … --notes-file notes.md --verify-tag` [V flags]. Los assets cuelgan DIRECTAMENTE de la Release: desaparece el registro de paquetes, `RELEASE_TOKEN` y el riesgo P7. `GITHUB_TOKEN` del workflow basta [V que existe en Actions; el manual de `gh` no lo dice: confirmar con `GH_TOKEN: ${{ github.token }}`]. |

Variables GitLab con equivalente: `CI_COMMIT_TAG` → `github.ref_name` (si `ref_type == 'tag'`), `CI_PROJECT_DIR` → `GITHUB_WORKSPACE`, `CI_JOB_TOKEN`/`CI_API_V4_URL`/`CI_PROJECT_ID` → desaparecen con el registro.

### 2.3 Discrepancia a resolver antes de portar

El brief cita como «puertas exactas» `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client …`, `cargo check --target wasm32-unknown-unknown -p client` y `cargo test -p client --lib`. El `.gitlab-ci.yml` de esta rama (`origin/staging` 3c47d0e) corre `cargo build --target wasm32… -p client` (enlaza de verdad) y `cargo test -p client` (todos los targets, no solo `--lib`) y NO tiene la variante con `DEBUG_ASSERTIONS=false`. Son comandos de las ramas de la otra sesión o de la lista de cierre de lote (`tasks.md` línea 4). **Propuesta**: portar el YAML TAL CUAL (paridad), y añadir/cambiar puertas en un cambio posterior. Pregunta 6.

## 3. Disco y tiempo en runners de 14 GB

### 3.1 Datos

- Runner público estándar: 4 CPU, 16 GB RAM, **14 GB SSD**, 6 h por job [V, dado]. Más disco solo con runners grandes (de pago) [V, discusión comunitaria: «no hay forma de ampliarlo»].
- `target/` de un worktree completo local: **24 GB** [dado]. Spike NSIS Windows: 2,1 GB «tras el primer build release» en un `CARGO_TARGET_DIR` dedicado [M, design.md 382]; binario de 136 MB, `.deb` 32 MB, AppImage 29 MB [M, ADR-0014 D13].
- No hay medición de `target/` por job en comentarios del CI ni en el repo: **[?] medir** `du -sh target` y `df -h /` por job en el lote 1.
- Tiempos medidos: `engine:test` 3 min 15 s con `--profile ci` [M]; `client:wasm-build` ~15 min antes de la regresión y 60+ con dependencias optimizadas [M]; pipeline completo 31-40 min de cómputo sumado (8 jobs en los runners compartidos de GitLab) [M]. En GitHub la métrica útil es el tiempo del job más largo, no la suma.
- Caché de Actions: **10 GB por repositorio**, se evicta lo no usado en 7 días y, al llegar al tope, lo más antiguo por último acceso; ampliable por admins (hasta 10 TB, lo que excede de 10 GB se cobra) [V]. Alcance: una ejecución restaura cachés de su rama, de la rama base y de la por defecto; las de ramas hermanas no [V].

### 3.2 Estrategias (ordenadas por coste/beneficio)

| Estrategia | Efecto | Coste/riesgo |
|---|---|---|
| `CARGO_INCREMENTAL=0` (env global) | Sin `target/*/incremental`, que en Bevy es gigante y no sirve en CI | Ninguno; `rust-cache` ya lo fija y lo poda [V] |
| `CARGO_PROFILE_DEV_DEBUG=line-tables-only` (o `0`) en los jobs de clippy/test/wasm | Recorta mucho los `.rlib`/`.pdb`/`.dwo` de Bevy; el `Cargo.toml` raíz hoy no declara `debug` en `dev` | Las trazas de pánico de TESTS pierden variables locales, no líneas. **[?] medir el ahorro.** No toca `debug-assertions` (el motor las necesita) |
| `Swatinem/rust-cache@<SHA>` por job (`shared-key` explícito por job, `save-if: github.ref == 'refs/heads/staging'` o `main`) | Guarda solo dependencias (no crates del workspace) y borra incremental y artefactos de más de 1 semana [V]; PRs restauran de su rama base | Ocho jobs Rust × varios GB puede pasar los 10 GB: **medir tamaño de cada caché** y, si no cabe, compartir `shared-key` entre `lint-clippy-client` y `client-test` NO (target incompatibles, el comentario del CI ya lo advierte) → en su lugar no cachear `figure-worker` ni fmt, o subir el límite |
| Liberar disco preinstalado antes de compilar Bevy (Android ≈ 12 GiB, .NET ≈ 1,7 GiB, paquetes grandes ≈ 4,6 GiB en ubuntu-22.04; la raíz parte con ~29 GB libres de 84) [V comunidad, cifras de terceros] | +20 GB aprox. | `rm -rf /usr/local/lib/android /usr/share/dotnet /opt/ghc …` a mano (5-15 s) es preferible a una acción de terceros (supply chain, §9). **[?] confirmar con `df -h` en el runner real: el «14 GB» del doc y los ~29 GB libres de la raíz no cuadran entre sí y hay que verlo** |
| Partir jobs (clippy-client y client-test son los gordos) | Cada uno con su `target/` | Ya están separados hoy |
| `sccache` | Comparte compilados entre jobs | Backend de GitHub Actions cache (misma cuota de 10 GB); no compensa con tan pocos jobs. Descartado de partida |
| `CARGO_TARGET_DIR` en `/mnt` (disco temporal extra) | En Ubuntu hospedado hay un volumen `/mnt` separado [?] | Sin verificar; solo si el resto no basta |
| `cargo clean -p client` / borrar `target/debug/incremental` antes de guardar | Reduce lo cacheado | `rust-cache` ya lo hace |

Windows: el workspace vive en `D:\a\…` y `C:` tiene lo suyo [?: confirmar]. `package-windows` es un build release de Bevy (~2-3 GB según el spike) y debería caber.

### 3.3 Otros hechos de runners

- `windows-2022`: VS Enterprise 2022 17.14, **NSIS 3.10**, Rust/cargo 1.100.0 y rustup 1.29.3, Git, 7-Zip, Chocolatey [V, README de la imagen]. La toolchain preinstalada (1.100.0) NO es la nuestra: rustup instalará 1.97.1 desde `rust-toolchain.toml` en la primera invocación de `cargo` (descarga ~ minutos por job, incluyendo `clippy`, `rustfmt` y el target wasm) [?: medir]. Alternativa explícita: `dtolnay/rust-toolchain@1.97.1` con `components`/`targets` [V]; se descarta como paso adicional porque duplica la fuente de verdad (`rust-toolchain.toml` + una guarda que ya compara versiones) y añade una acción de terceros. Recomendado: **una guarda nueva que compare `channel` con el `RUSTUP_TOOLCHAIN` del contenedor de Linux**, como hoy.
- `ubuntu-22.04`: el README de la imagen anuncia «will begin deprecation on September 17th» y «fully unsupported by April 17th» (sin año en el texto) [V]; fuentes secundarias fijan **17-abr-2027** [V parcial; el aviso oficial no se pudo abrir]. Además la imagen NO lista `libwayland-dev`, `libxkbcommon-dev` ni `libudev-dev` [V].
- `ubuntu-24.04` hospedado: glibc 2.39; compilar el `.deb` aquí produce un binario que exige GLIBC_2.39 y rompe Ubuntu 22.04 (D11) → contenedor `ubuntu:22.04`.

## 4. Empaquetado y release

| Pieza | Hoy (GitLab) | En GitHub | Verificado |
|---|---|---|---|
| NSIS (Windows) | cargo-packager 0.11.8 en shell local | En Windows, cargo-packager **descarga** `nsis-3.09.zip` de `tauri-apps/binary-releases` y verifica SHA-1, más `nsis_tauri_utils.dll` v0.2.1 (SHA-1) y el plugin ApplicationID (**sin hash**) [V, código de `package/nsis/mod.rs`]. El NSIS 3.10 de la imagen no se usa en Windows. En Linux usaría `makensis` del PATH (no aplica: Linux no genera NSIS). | [V] El directorio de caché de herramientas (`tools_path`) no se vio: **[?]** (cachearlo ahorra la descarga) |
| `cargo-packager` 0.11.8 | `cargo install --locked` en cada job (366 s en Windows, [M]) | Igual, pero cachear `~/.cargo/bin`; la guarda `la_base_de_la_plantilla_coincide_con_la_version_del_packager_de_la_ci` y `ci_packager_versions` leen el YAML y hay que apuntarlas al workflow | [M] |
| `.deb` + AppImage | `ubuntu:22.04`, `APPIMAGE_EXTRACT_AND_RUN=1`, `file`, `libwayland-dev` | Ídem en `container: ubuntu:22.04` | [M] |
| `cargo-about` 0.8.4 | `cargo install` en `.pre` | Ídem + artefacto | [M] |
| Etiqueta = versión | `rustc --test version.rs` (lee `CI_COMMIT_TAG`) | Ídem con `env: CI_COMMIT_TAG` | [M] |
| Publicación | Generic Package Registry + `glab release create` | `gh release create` con los ficheros como assets; `.sha256` y `SHA256SUMS` también assets | [V flags: `--title`, `--notes-file`, `--verify-tag`, `--draft`, `--prerelease`, `--latest`, `fichero#etiqueta`] |
| Ensayo | `RELEASE_DRY_RUN=1` + «Run pipeline» | `workflow_dispatch` con `dry_run=true` (por defecto) → `actions/upload-artifact`; sin Release | [V sintaxis] |

Cambios en `packaging/ci/upload.{sh,ps1}`:

- Se conserva todo menos el bloque «SOLO con etiqueta sube al registry con JOB-TOKEN» (curl a `CI_API_V4_URL/projects/…/packages/generic/…`). Queda: copiar a `dist-release/`, escribir `.sha256`. La guarda `los_scripts_de_subida_calculan_sha256_y_solo_suben_con_etiqueta` (busca `CI_COMMIT_TAG` en ambos scripts) hay que revisarla: la lógica de «versión desde la etiqueta o desde `Cargo.toml`» sigue usando `CI_COMMIT_TAG`, que el workflow exporta solo en etiquetas.
- Renombrar los scripts (`upload.*` → `collect.*`/`stage.*`) es opcional; si se renombran, las guardas también.

Patrón recomendado de publicación (no estaba en GitLab): crear la Release **como borrador**, subir todos los assets y publicarla después (`gh release create --draft …` y luego `gh release edit --draft=false`). `releases/latest` excluye borradores [V], así que el aviso de la app NUNCA ve una Release a medio subir. Si más adelante se quiere inmutabilidad de releases: el JSON de la API ya trae el campo `immutable` [V]; activar la función es decisión posterior [?].

## 5. Cambios en la app y en el repo

### 5.1 `client/src/update_check/`

| Archivo | Cambio |
|---|---|
| `driver.rs` | `LATEST_RELEASE_URL` → `https://api.github.com/repos/<propietario>/<repo>/releases/latest`. `RELEASE_HOST` `"gitlab.com"` → `"github.com"` (`html_url` es `https://github.com/<propietario>/<repo>/releases/tag/vX`). Mejora de seguridad barata: exigir también el prefijo de ruta `/<propietario>/<repo>/` (hoy cualquier `github.com/...` valdría, y en GitHub cualquiera puede alojar contenido). Cabeceras: añadir `Accept: application/vnd.github+json` y opcional `X-GitHub-Api-Version` [?: verificar el valor vigente]; **GitHub exige `User-Agent`** [?: documentado en la guía de la API, no refetcheado aquí]; ya se envía. Tests a reescribir: líneas ~299, 409, 606 (fixtures `gitlab.example`) y `solo_se_abren_enlaces_https_de_gitlab_com` (~640-666, ~20 casos hostiles: se conservan cambiando el host). |
| `feed.rs` | `parse_latest_release`: leer `tag_name` y **`html_url`** (hoy `_links.self`); sustituir `upcoming_release` por rechazar `draft == true` o `prerelease == true` (la propia API ya los excluye en `/latest` [V], es defensa en profundidad). Sustituir el fixture `GITLAB_LATEST` por una respuesta real de GitHub recortada. Tests de 404 (`{"message":"Not Found"}`) y de JSON mal formado se conservan. |
| `mod.rs`, `policy.rs`, `version.rs` | Sin cambios de lógica. `version.rs` sigue std puro (lo compila `release:check-tag`). |
| `projects_ui/paint.rs:1105`, `tests_actualizacion.rs:9` | Fixtures con host ficticio `gitlab.example`: no rompen, pero conviene renombrar a `github.example` por coherencia. |
| `client/src/packaging_guards.rs` | ~20 guardas (líneas 506-935) leen `.gitlab-ci.yml`: `ci_blocks`, `ci_extends`, `ci_tiene_rules_propias`, `CI_JOBS_DE_PRUEBA`, `CI_RESERVED` (claves de primer nivel, `extends`, `rules`) están hechos a medida de GitLab. Con GitHub los jobs están anidados bajo `jobs:` (2 espacios) y no hay `extends`/`rules`. Opciones: (a) adaptar el lector de bloques plano (jobs a 2 espacios bajo `jobs:`); (b) una dependencia YAML solo de dev (el árbol no tiene ninguna hoy [M, comentario del propio fichero]); (c) reducir las guardas a las que defienden invariantes reales (toolchain fijada, versión del packager = plantilla NSIS, etiqueta = versión, ensayo no publica, solo `publish` con `contents: write`, acciones fijadas por SHA) y borrar las que describen GitLab (`.no_en_etiqueta`, `extends`, runner etiquetado `windows`, `glab`). **Recomendación: (c) con lector plano adaptado**, decidir en `sdd-design`. |
| `Cargo.toml` raíz | `repository = "https://github.com/<propietario>/<repo>"`; `authors` (§7). Los 10 manifiestos heredan `repository`. |

Rate limit: sin autenticar, **60 peticiones/hora por IP** [V]; una consulta por arranque y desactivable. Riesgo real solo en redes con NAT compartido (aula, oficina, VPN): la respuesta 403 llega como `HTTP 403` → `Err` → silencio [M, `response_body`]. No hace falta token en el binario (y NO debe llevarlo). Alternativa sin límite de API: `https://github.com/<o>/<r>/releases/latest/download/latest.json` (descarga, no API) que es justo el camino de `actualizacion-automatica`; para este cambio se mantiene la API (diff mínimo, parser casi igual).

### 5.2 Documentación y configuración con referencias a GitLab

`grep -rIil gitlab` excluyendo `target/` y `.git` (28 ficheros) [M]:

- Código y config: `.gitlab-ci.yml` (se archiva/borra), `Cargo.toml` (`repository` + 2 comentarios sobre el tope de 60 min de GitLab), `rust-toolchain.toml` (comentario), `ai-service/Dockerfile` (comentario «con la `image:` de `.gitlab-ci.yml`»), `client/src/update_check/{driver,feed}.rs`, `client/src/packaging_guards.rs`, `client/src/projects_ui/{paint,tests_actualizacion}.rs`.
- Docs vivos: `README.md` (5 sitios: línea 25 CI, 233 aviso a gitlab.com, 277-278 runner de GitLab, 377 CI; **la sección «Publicar un release (mantenedores)» (líneas ~258-285) se reescribe entera**), `client/README.md` (88 «GitLab Pages» como ejemplo de hosting estático: puede quedarse, 123, 141), `db/README.md` (178, 193: snippet de referencia de GitLab CI → ejemplo de Actions), `docs/plan.md:19`.
- ADRs: `docs/adr/0014-distribucion-de-escritorio.md` (3 sitios; D12 «Publicación en el Generic Package Registry» y la tabla de etapas: **superar con un ADR nuevo** o enmienda, no reescribir historia), `docs/adr/0010-shell-web-separado-del-editor.md:83`, `docs/historial-prompts-recuperados.md` (3, histórico: se deja).
- OpenSpec: `openspec/config.yaml` (3: «CI: GitLab CI (.gitlab-ci.yml), NOT GitHub Actions» — hay que invertirlo, y el bloque `testing.ci`), `openspec/changes/instalador-escritorio/{apply-progress,design,exploration,proposal,tasks,verify-report}.md` y `specs/release-pipeline/spec.md` (2: «Release de GitLab», «`.gitlab-ci.yml`»). El cambio `instalador-escritorio` NO está archivado (está en `openspec/changes/`, junto a `archive/`): sus specs describen GitLab. Propuesta: un delta de spec en `migracion-github` para `release-pipeline` y `update-notice`, y NO reescribir el histórico de `instalador-escritorio`.
- ADR-0011 (identidad escritorio/web, Zitadel) y la memoria del proyecto hablan de GitLab; ADR-0011 no menciona el host de CI. Sin impacto.

## 6. Migración del repositorio

### 6.1 Qué se mueve y qué no

| Elemento | Se migra | Cómo |
|---|---|---|
| 27 ramas (`refs/heads/*`, incluidas `spike/*`, `fix/*`, `feat/*`, `test/*`, `integracion/*`, `staging`, `main`) y 2 etiquetas anotadas `abandonado/fase-5.6-layer-ordering`, `abandonado/fase-5.7-box-pleating` | Sí | `git push github 'refs/heads/*:refs/heads/*'` y `git push github --tags` desde un clon NUEVO (`git clone --mirror` y borrar refs ajenas, o clon normal) |
| 64 refs `refs/merge-requests/*` (32 MR × `head` y `merge`) | **No** | `--mirror` las empujaría. Al hacer `clone --mirror` hay que borrar `refs/merge-requests` (y `refs/pipelines`, `refs/keep-around`, `refs/environments` si aparecen) antes del push [M, `git ls-remote` solo ve `heads`, `merge-requests`, `tags`] |
| MRs (descripciones, comentarios, discusión de revisión), issues, pipelines/jobs/trazas, variables de CI, runners, wiki | **No** | No hay herramienta gratuita que los lleve a PRs de GitHub con fidelidad [?: existen migradores de terceros, no evaluados]. El registro queda en GitLab archivado |
| Releases | No hay ninguna [M, dado] | — |
| Hooks/protecciones de GitLab | No | Se recrean como rulesets (§6.3) |

### 6.2 GitHub Importer

Importa «el código fuente y el historial de commits de repositorios Git alojados en servicios externos»; hace un `git clone` de la URL (con credenciales si es privado) [V, docs «Importing a repository with GitHub Importer»]. **No nombra GitLab como fuente específica** y la página no enumera ramas/etiquetas ni MR/issues [V parcial]; no trae MRs. Conclusión: no aporta nada sobre `git push` y no deja controlar qué refs viajan. **No usarlo**.

### 6.3 Qué hacer con GitLab, y GitHub tras el corte

- **Archivar** el proyecto GitLab (solo lectura) y poner arriba del `README` en una rama final (o en la descripción del proyecto) «Movido a github.com/<propietario>/<repo>». No borrar: es el registro de MRs y la fuente de los SHA originales.
- Durante la transición (opcional): espejo push GitLab→GitHub, **disponible en el plan Free**, con token fino de contenido (más «Workflows» si existe `.github/workflows`) y la opción de ramas protegidas [V]. Aviso: por defecto «el upstream sobrescribe» las refs divergentes del espejo [V]; sirve para el periodo de convivencia, no como arquitectura final. Con el email reescrito (§7) el espejo es inviable (historias divergentes): ver §8.
- Protección en GitHub: **rulesets** para `main` y `staging`: exigir PR, estados de CI requeridos, bloquear force-push y borrado (por defecto activos) y, opcionalmente, historial lineal [V reglas disponibles]. Que estén disponibles en público con plan Free: la página de planes dice «repositorios públicos ilimitados con todas las funciones» y lista las ramas protegidas solo bajo «repos privados» de Pro/Team [V parcial]. **[?]** confirmar al crear. Añadir un ruleset de **etiquetas** `v*` (restringir creación y borrado) para sustituir el «etiquetas protegidas `v*`, solo Maintainers» de GitLab.
- Flujo `staging → main`: se mantiene. Ramas de trabajo → PR a `staging` (CI requerido) → PR `staging` → `main`. Merge con `gh pr merge --merge|--squash|--rebase` (decidir método; el historial actual usa merges `Merge branch … into 'staging'` [M]). `main` por defecto en GitHub.
- Configuración del repo: `Settings → Actions → Workflow permissions: Restricted` (solo lectura de `contents`; ya es el predeterminado en cuentas personales [V]; las organizaciones heredan el suyo), «Require approval for all external contributors» (§9).

## 7. El email del historial

Hechos [M]: 737 commits alcanzables, **todos con el mismo email Gmail como autor y como committer** (649 en la rama actual); nombre de autor «Sergio» (633) y «Sergio Andrés Botero Castro» (16). Además el email aparece en **un fichero rastreado: `Cargo.toml` (`authors`)**, que tocó 1 commit (`git log -S`); de `authors` sale el `Maintainer:` del `.deb` [M, guarda]. `git config user.email` local también es el Gmail (no se escribe aquí).

GitHub: `ID+USUARIO@users.noreply.github.com` es el formato nuevo (cuentas posteriores al 18-jul-2017) [V]; «Keep my email addresses private» + «Block command line pushes that expose my email» bloquea el push desde línea de comandos cuando el commit MÁS RECIENTE lleva un email privado de la cuenta [V]; **no dice que revise commits antiguos del push** [V], así que NO protege del historial ya escrito.

| Opción | Qué pasa | Ventajas | Inconvenientes |
|---|---|---|---|
| **A. Aceptar el email + noreply en adelante** | El Gmail queda en 737 commits públicos para siempre y en el `.deb` | Cero trabajo; los SHAs no cambian; la otra sesión no se entera | **Irreversible**: scrapers de spam y direcciones indexadas; una vez público no se retira (forks, cachés). Contradice la preferencia expresada por el usuario (lo considera privado). |
| **B. `git filter-repo --mailmap` (+ `--replace-text` para `Cargo.toml`)** | Reescribe autor, committer y tagger [V] y el contenido de `Cargo.toml` (no lo toca el mailmap: `--replace-text` aplica a contenido de ficheros, `--replace-message` a mensajes [V]) | Historia, blame, bisect y las etiquetas `abandonado/*` se conservan; autoría atribuida a la cuenta de GitHub (noreply vinculado) | **Todos los SHAs cambian** (737). Impactos: (1) ~26 SHAs citados en 23 ficheros de docs/openspec/ADR y en `.git-blame-ignore-revs` [M, búsqueda aproximada]; (2) engram y la memoria del proyecto citan SHAs (p. ej. `03865e2`, `7ea9fb2`); (3) los 5 worktrees y las 27 ramas locales; (4) **la otra sesión** (`feat/asignacion-automatica-y-reparacion`, `wip/lote-1`) trabaja contra GitLab y tendría que reubicar su trabajo sobre la nueva historia (`git rebase --onto` con la tabla `commit-map`) [V: `.git/filter-repo/commit-map` mapea viejo→nuevo]; (5) GitLab (privado, archivado) conserva los SHAs originales y sirve de tabla de equivalencias; (6) filter-repo se niega en clones no recién hechos sin `--force` [V]: hacerlo en un clon NUEVO dedicado, no en un worktree. Y las ramas con commits de terceros no existen (un solo autor). |
| **C. Snapshot (un commit inicial)** | La historia no viaja | Imposible filtrar nada; repo pequeño | Se pierden 737 commits: blame, bisect, la razón de cada decisión (los comentarios de código y los ADR citan commits), `.git-blame-ignore-revs`. Es la pérdida mayor para un proyecto cuyo valor es el razonamiento documentado. Solo si hubiera un secreto en el historial que no se pudiera reescribir (la tarea 0.1 corrió gitleaks sobre toda la historia; el informe lo debe confirmar [?]). |

**Recomendación: B**, con estas condiciones:

1. Se ejecuta UNA vez, en un clon nuevo de GitLab, en una **ventana de congelación**: la otra sesión termina y sube su lote; se ejecuta filter-repo; se publica la historia nueva en GitHub; la otra sesión rebasa con `commit-map`.
2. Identidad nueva: `Sergio <ID+usuario@users.noreply.github.com>` (el ID lo da la configuración de GitHub tras activar el email privado; **[?]** el usuario debe darlo o crearlo ANTES). `authors` en `Cargo.toml` pasa al mismo identificador o a solo el nombre (`authors = ["Sergio Andres Botero Castro"]`): el `.deb` mostrará `Maintainer: Sergio Andres Botero Castro` (sin email). Si cargo-packager exige email en el campo [?], usar el noreply. La guarda `el_maintainer_del_deb_sale_de_authors_del_workspace` solo comprueba que existe `authors = ["`.
3. Orden respecto al repo público: **no publicar NADA antes** (ni un push de ensayo a un repo público). El lote 1 puede probarse en un repo privado de GitHub ya con la historia reescrita, o con rama huérfana desechable.
4. Guardar `commit-map` fuera del repo (no se versiona) y generar un script que sustituya los ~26 SHAs de docs y de `.git-blame-ignore-revs`.
5. Configurar `user.email` noreply en TODOS los worktrees/clones antes de seguir (`git config user.email …`; `git config --global` si se quiere uniforme) y activar «Keep my email addresses private» + «Block command line pushes…» [V] para que ningún commit futuro lo filtre.

Alternativa de menor impacto si la otra sesión no puede congelarse: A temporal (publicar privado, sin cambiar SHAs) y reescribir justo antes de hacer público (lote 5). Es viable porque el repo privado no expone nada; el coste es que el CI y las referencias se montan sobre SHAs que luego cambian.

## 8. Plan de corte por lotes

Principio: nada se hace público hasta que el email, gitleaks y el CI estén resueltos; cada lote sale como commits pequeños, con subida de commits al terminar (preferencia del usuario). La rama `feat/migracion-github` ya existe sin upstream.

| Lote | Contenido | Dónde | Salida / criterio |
|---|---|---|---|
| **0** | Decisiones (§10): propietario/repo en GitHub, email (A/B/C), método de merge, qué hacer con las 27 ramas. Crear cuenta/org y activar email privado. | — | Preguntas 1-5 contestadas |
| **1** | `.github/workflows/ci.yml` (9 jobs) con paridad de comandos; medir disco/tiempo/caché; `concurrency`, `permissions: contents: read`, acciones fijadas por SHA. Reescribir guardas de CI. | Repo GitHub **privado** de ensayo (cuenta personal: el uso de minutos en privado tiene cuota, ver pregunta 3) o público si ya se resolvió el email | CI verde ≥ 2 veces; tabla de medidas de `df -h`, `du -sh target`, tamaño de cada caché y duración por job |
| **2** | `.github/workflows/release.yml` (`check-tag`, `licenses`, `package-windows`, `package-linux`, `publish`), `workflow_dispatch` con `dry_run`; adaptar `packaging/ci/upload.*`. | Ídem | Ensayo `dry_run` produce `.exe`, `.deb`, AppImage y `.sha256`; después una etiqueta real de prueba `v0.0.1` en el repo privado (las etiquetas con `-` quedan excluidas del disparo por `!v*-*`), borrando etiqueta y Release al terminar |
| **3** | App: `driver.rs`, `feed.rs`, tests, `Cargo.toml` `repository`/`authors`, guardas, README, `client/README.md`, `db/README.md`, ADR nuevo (supera ADR-0014 D12 y la etapa 1), `openspec/config.yaml`, delta de specs `release-pipeline`/`update-notice`. | Rama `feat/migracion-github` | `cargo test -p client` verde en el CI nuevo |
| **4** | **Corte de remoto**: congelar la otra sesión; reescritura del email (si B); `git push` de ramas y etiquetas a GitHub; la otra sesión cambia `origin` (`git remote set-url origin …`, `git fetch`, `rebase --onto` con `commit-map`); borrar `.gitlab-ci.yml`; archivar GitLab con mensaje; **desregistrar el runner local** (memoria del proyecto: runner 57044373 en Docker del PC; en GitLab: `gitlab-runner unregister` o borrarlo en Settings → CI/CD → Runners) y el runner Windows si llegó a registrarse (no se registró: 6.6 sin hacer). | GitHub, aún privado | Todas las ramas en GitHub; rulesets puestos; CI verde en `staging` |
| **5** | Antes de hacer público: gitleaks sobre TODO el historial NUEVO (`--log-opts=--all`, versión fijada, `--redact`, ya hay antecedente en tarea 0.1); revisión del informe por el usuario; «Require approval for all external contributors»; secret scanning/Dependabot; cambiar visibilidad **la hace el usuario** (el agente NO la toca). | GitHub | Repo público, `LICENSE` Apache-2.0 visible |
| **6** | Primera Release real `v0.1.0` desde GitHub (la app ya apunta aquí). Después, `actualizacion-automatica`. | GitHub | `releases/latest` devuelve la Release; el aviso de la app la ve |

Tareas pendientes de `instalador-escritorio` (`tasks.md`):

- **6.5 ensayo** (`RELEASE_DRY_RUN=1` en GitLab): obsoleta → se rehace como el ensayo `dry_run` del lote 2.
- **6.6 runner Windows**: obsoleta (runner hospedado). Anotar «sustituida por migracion-github» en `tasks.md`.
- **6.7 `RELEASE_TOKEN`**: obsoleta (`GITHUB_TOKEN`).
- **0.2** (el usuario lee el informe de gitleaks, rota secretos y decide la visibilidad): **sigue viva** y se fusiona con el lote 5.
- Del lote 6 solo cambia el destino; el resto de lotes de ese cambio (aviso, instalador) no se toca.

## 9. Seguridad en repo público

| Tema | Postura | Fuente |
|---|---|---|
| PRs de forks | Por defecto exigen aprobación los primeros contribuyentes [V]; subir a «Require approval for all external contributors». Los workflows de forks no reciben secretos [V]. Esta CI NO usa secretos en `ci.yml`: puede ser `pull_request` plano. | docs de ajustes de Actions |
| `pull_request` vs `pull_request_target` | Usar **solo `pull_request`**. `pull_request_target` corre con el contexto de la rama base y siempre, sin aprobación [V], y es la causa clásica de robo de secretos si hace checkout de código del fork [V]. No hay motivo para usarlo. | docs seguridad |
| Runner propio | **Ninguno.** Las políticas de aprobación no protegen a los self-hosted y GitHub aconseja casi nunca usarlos en repos públicos [V]. Esto elimina el riesgo que la exploración de `actualizacion-automatica` anotaba (runner shell en el PC del usuario ejecutando código de forks). | docs seguridad |
| `permissions` | Nivel superior `contents: read`; `contents: write` solo en el job `publish`. Si se fija cualquiera, el resto pasa a `none` [V]. | sintaxis de workflows |
| Acciones de terceros | Fijar por **SHA completo** (checkout, cache, rust-cache, upload/download-artifact); la recomendación oficial [V]. Trade-off: Dependabot no crea alertas para acciones fijadas por SHA [V], pero las actualizaciones por versión de Dependabot sí abren PRs; activar `dependabot.yml` para `github-actions` (+ `cargo`, opcional). Evitar acciones de terceros para tareas que son 3 comandos (liberar disco). | docs seguridad |
| Etiquetas de release | Ruleset de etiquetas `v*`: quién puede crearlas = quién puede publicar. El job `publish` solo corre en etiqueta + `workflow_dispatch` con `dry_run=false` NO debe poder publicar sin etiqueta. | — |
| Secretos | Ninguno hoy en CI. `actualizacion-automatica` añadirá la clave minisign: secreto en un **environment** `release` con revisores requeridos, no en secretos de repo (visibles a quien tiene write [V]). | docs seguridad |
| Descargas de `cargo-packager` | El plugin ApplicationID se descarga SIN hash [V]; ya era así en GitLab. Anotar como riesgo conocido. | código del packager |
| Escaneo | Habilitar secret scanning/push protection y revisar las alertas: gratuito para repos públicos [?: la página de planes no lo confirma, comprobar al activar]. | — |

## 10. Riesgos

1. **Disco 14 GB** en `lint-clippy-client`/`client-test`/`package-*` (Bevy): sin medir. Plan B: liberar disco a mano, `debug=line-tables-only`, y en último caso runner grande de pago o cachear menos.
2. **Caché > 10 GB** con 8-9 `target/` distintos: evicciones constantes y CI más lento sin avisar. Medir y limitar con `save-if`.
3. **`ubuntu-22.04` hospedado retirado el 17-abr-2027** si alguien reintroduce `runs-on: ubuntu-22.04`; el contenedor lo evita. `windows-latest` se mueve (ya pasó a VS 2026 según la exploración hermana [V allí]): fijar `windows-2022` y revisar en cada deprecación.
4. **Reescritura del email**: rompe SHAs citados y a la otra sesión; hacerla sin congelar produce dos historias. Si se olvida `Cargo.toml`/`authors` el email vuelve a salir en el `.deb`.
5. **Nombre de propietario/repositorio** queda grabado en el binario (URL y host). Renombrar/transferir después exige nueva release; las redirecciones de GitHub existen para la web, para la API [?]. Decidir org vs cuenta personal antes del lote 3.
6. **Guardas de packaging**: reescribirlas mal puede dejar el release sin vigilancia. Mantener cada invariante real con test (toolchain, versión del packager, etiqueta, ensayo no publica).
7. **Hallazgo no verificado de `services`/contenedor**: `DATABASE_URL` en `localhost` y `psql` del runner; contenedor `ubuntu:22.04` sin git. Se resuelven en el primer run del lote 1.
8. **Límite 60/h de la API**: bajo, con silencio ya implementado; subirlo exigiría token en el binario (no) o pasar a `latest.json` (plan de `actualizacion-automatica`).
9. **Convivencia mientras GitLab sigue vivo**: otra sesión trabaja contra GitLab. Sin congelación se pierde trabajo o se duplica.
10. **La otra sesión y el cambio `instalador-escritorio`** tienen specs/tareas que dicen GitLab: no se reescriben, se superan con deltas.

## 11. Preguntas abiertas (para el usuario)

1. ¿**Propietario y nombre** del repo en GitHub (cuenta personal u organización)? Se graba en el binario (`LATEST_RELEASE_URL`, `RELEASE_HOST`, `Cargo.toml`).
2. ¿**Email**: A (aceptar), B (filter-repo, recomendado) o C (snapshot)? Con B: ¿ID del noreply, y qué va en `authors` (solo nombre o noreply)?
3. ¿El lote 1 se prueba en un repo **privado** de ensayo? Los minutos de Actions en repos privados tienen cuota [?, no verificada aquí; en público son ilimitados]. Alternativa: hacer público primero tras resolver email y gitleaks.
4. ¿Se puede **congelar la otra sesión** (`feat/asignacion-automatica-y-reparacion`, `wip/lote-1`) un rato para el corte? ¿O prefieres A temporal y reescribir al final?
5. ¿Cuántas de las 27 ramas se migran? Hay 13 `spike/*`/`fix/*`/`feat/*` antiguas que quizá ya estén fusionadas: ¿se suben todas o solo `main`, `staging` y las vivas (y las `abandonado/*`)?
6. ¿Portar el CI con **paridad exacta** del `.gitlab-ci.yml` actual (`cargo test -p client`, `cargo build --target wasm32…`) o con las «puertas exactas» del brief (`--lib`, `cargo check` wasm, clippy con `DEBUG_ASSERTIONS=false`)? Mi propuesta: paridad ahora, cambios después.
7. Método de merge en GitHub (`merge`/`squash`/`rebase`) y si `main` exige 1 aprobación (un solo mantenedor: probablemente 0 aprobaciones, solo CI requerido).
8. ¿Se activa la inmutabilidad de releases y/o `environment` con revisores para el release? (no urgente).

## 12. Qué NO se verificó

- Que `services: postgres` en un job de host use `localhost` y `psql` del runner (estándar, no refetcheado en la página larga de sintaxis: la página se truncó antes de `services`/`container`).
- Disco real libre en `ubuntu-24.04`/`windows-2022` y tamaño de cada `target/` en CI.
- Cuota de minutos de Actions en repos privados.
- Que los rulesets estén en Free para públicos (inferido de la página de planes).
- Si GitHub Importer conserva ramas/etiquetas (no se usa).
- `tools_path` de cargo-packager y si `actions/checkout` funciona en `ubuntu:22.04` sin git.
- Que `GITHUB_TOKEN` autentique `gh` (práctica estándar con `GH_TOKEN`, el manual de `gh release create` no lo dice).

## 13. Fuentes

- Caché de dependencias (10 GB, 7 días, alcance): https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching
- Límites de la API REST (60/h anónima, 5 000 autenticada, 1 000/h `GITHUB_TOKEN`): https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api
- Última release (excluye borradores y prelanzamientos; campos del JSON): https://docs.github.com/en/rest/releases/releases#get-the-latest-release
- GitHub Importer: https://docs.github.com/en/migrations/importing-source-code/using-github-importer/importing-a-repository-with-github-importer
- Imagen `windows-2022` (NSIS 3.10, Rust 1.100.0, VS 2022): https://github.com/actions/runner-images/blob/main/images/windows/Windows2022-Readme.md
- Imagen `ubuntu-22.04` (deprecación 17-sep / 17-abr, sin libwayland-dev): https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2204-Readme.md ; fecha 17-abr-2027 en fuentes secundarias: https://endoflife.date/github-actions-runner-images
- cargo-packager, descarga de NSIS: https://raw.githubusercontent.com/crabnebula-dev/cargo-packager/main/crates/packager/src/package/nsis/mod.rs
- Aprobación de PRs de forks / permisos de `GITHUB_TOKEN`: https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/enabling-features-for-your-repository/managing-github-actions-settings-for-a-repository y https://docs.github.com/en/actions/how-tos/manage-workflow-runs/approve-runs-from-forks
- Uso seguro de Actions (SHA, `pull_request_target`, Dependabot, self-hosted): https://docs.github.com/en/actions/reference/security/secure-use
- Rulesets: https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets ; planes: https://docs.github.com/en/get-started/learning-about-github/githubs-plans
- Sintaxis de workflows (`workflow_dispatch`, `concurrency`, `permissions`, filtros de etiquetas): https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax
- Espejo push de GitLab (Free): https://docs.gitlab.com/user/project/repository/mirror/push/
- Email privado: https://docs.github.com/en/account-and-profile/how-tos/email-preferences/blocking-command-line-pushes-that-expose-your-personal-email-address y https://docs.github.com/en/account-and-profile/reference/email-addresses-reference
- `git filter-repo` (`--mailmap`, `--replace-text`, `commit-map`, `--force`): https://raw.githubusercontent.com/newren/git-filter-repo/main/Documentation/git-filter-repo.txt
- `gh release create`: https://cli.github.com/manual/gh_release_create
- `Swatinem/rust-cache`: https://github.com/Swatinem/rust-cache ; `dtolnay/rust-toolchain`: https://github.com/dtolnay/rust-toolchain
- Liberar disco en runners (cifras de terceros): https://dev.to/mathio/squeezing-disk-space-from-github-actions-runners-an-engineers-guide-3pjg y https://docs.github.com/en/actions/reference/runners/github-hosted-runners
