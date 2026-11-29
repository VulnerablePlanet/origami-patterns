# Apply-progress: migracion-github

Modo: openspec, STRICT TDD (`cargo test -p client --lib`). Lote 1 (tareas 0.x/1.1-1.14), lote 2 (tareas 2.1-2.9; 2.10 es del usuario), lote 3 (3.1-3.11) y parte del agente del lote 4 (4.2-4.6 abierto, 4.11).

## Estado

| Tarea | Estado | Evidencia |
|---|---|---|
| 0.1, 0.2, 0.5, 0.6, 0.7 | hecho | decisiones del usuario, vease tasks.md |
| 1.1 a 1.5 | hecho (orquestador) | gitleaks 0 hallazgos; push a `github` con SHAs iguales |
| 1.6 | hecho (usuario) | rama por defecto = `feat/migracion-github` |
| 1.7 | hecho | lector `wf_top`/`wf_jobs` |
| 1.8 | hecho | 11 guardas + 11 mutaciones |
| 1.9 | hecho | `.github/workflows/ci.yml`, SHAs resueltos con `gh api` |
| 1.10 | hecho | guarda de paridad + mutacion de 8 comandos |
| 1.11 | hecho | 6 puertas verdes; commit y push a ambos remotos |
| 1.12 | hecho | `45716594792` (fria) y `45718671453` (tibia): 9/9 verdes |
| 1.13 | hecho | medidas en `design.md` |
| 1.14 | hecho | `45719840418` (db-migrate rojo con SQL roto) y `45719950838` (cancelacion) |

## TDD Cycle Evidence

| Tarea | RED (mensaje real) | GREEN | REFACTOR |
|---|---|---|---|
| 1.7 lector | cuerpos triviales incorrectos: `assertion left == right failed  left: [""]  right: ["name", "on", "jobs", "permissions"]` (packaging_guards.rs:1021) | implementacion real: 1 test ok | let-chain (solo edicion 2024) reescrito como `match` |
| 1.8/1.10 guardas | sin `ci.yml`: 22 tests fallan, p. ej. `no se pudo leer C:\Projects\origami-patterns-github\.github/workflows/ci.yml: The system cannot find the file specified. (os error 2)` (11 guardas `ci_*` y 11 `mutacion_*`; 54 pasaban) | con `ci.yml`: 75/76 | la mutacion de toolchain falló: `muta` mutaba la primera aparicion, que caia en un COMENTARIO de la cabecera (`assertion failed: wf_comprueba_toolchain(&fija_otra, &channel).is_err()`); `muta` ahora solo muta lineas de codigo -> 76/76; clippy `manual_contains` corregido |

Nota de orden: el `ci.yml` se escribio antes de ejecutar el rojo de las guardas; para obtener el rojo real se aparto el archivo (`mv` al scratchpad), se midieron los 22 fallos y se restauro.

## Resultado de las puertas de cierre (1.11)

- `cargo fmt --all -- --check`: exit 0
- `cargo clippy -p client --all-targets -- -D warnings`: exit 0 (a la primera salio `manual_contains` en la guarda de paridad; corregido y repetido todo)
- `cargo clippy --workspace --exclude client --all-targets -- -D warnings`: exit 0
- `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client --all-targets -- -D warnings`: exit 0
- `cargo check --target wasm32-unknown-unknown -p client`: exit 0
- `cargo test -p client --lib`: 1351 passed, 0 failed, 7 ignored

## Decisiones y desviaciones

- Acciones: `actions/checkout` v7.0.1 (`3d3c42e5aac5ba805825da76410c181273ba90b1`, commit directo) y `Swatinem/rust-cache` v2.9.3 (`d1527c8f67ef9af357290475d4af4b0fab8f12e0`, etiqueta anotada desreferenciada a commit). Version mas reciente publicada, no la 4.x que cita el ejemplo.
- Cada regla es una funcion pura `wf -> Result<(), String>`: se prueba contra el `ci.yml` real y contra copias mutadas.
- Edicion 2021: sin let-chains.
- "Los 3 jobs de Bevy" (liberar disco): `lint-clippy-client`, `client-test`, `client-wasm-build`; `figure-worker-wasm-build` no libera (no tiene Bevy). La tabla D4 dice "Ídem" en la fila de figure-worker; se siguio D6.
- Extra no pedido: guarda `ci_declara_postgres_...` (services/container/ON_ERROR_STOP) por la spec «PostgreSQL de servicio».
- `ci.yml` validado como YAML con PyYAML; sin actionlint disponible. La validacion real es 1.12.

## Ejecuciones de Actions (continuacion del lote 1)

| id | rama | resultado | minutos facturados |
|---|---|---|---|
| 45716594792 | feat/migracion-github | success 9/9 | 58 (0,35 USD) |
| 45718671453 | feat/migracion-github | success 9/9 | 31 (0,19 USD) |
| 45719840418 | prueba/sql-roto (borrada) | cancelled; `db-migrate` failure | parcial |
| 45719950838 | prueba/sql-roto | cancelled a mano | ~0 |

4 ejecuciones en total (limite del orquestador); sin cambios de codigo, sin reintentos. Rama desechable creada y borrada solo en `github`.


---

# Lote 2: `release.yml` y ensayo (tareas 2.1 a 2.9)

## Estado

| Tarea | Estado | Evidencia |
|---|---|---|
| 2.1 | hecho | guardas `release_*` + mutaciones; rojo medido 34 fallos |
| 2.2 | hecho | `upload.sh`/`upload.ps1` sin subida; `.gitignore` por nombre |
| 2.3 | hecho | `.github/workflows/release.yml` (5 jobs) |
| 2.4 | hecho | borradas las guardas de GitLab; queda la paridad 1.10 |
| 2.5 | hecho | fmt, clippy y 1369 tests del cliente en verde; push a ambos remotos |
| 2.6 | hecho | `45729401869` verde; 0 Releases y 0 etiquetas |
| 2.7 | hecho | GLIBC maximo 2.35 |
| 2.8 | hecho | Node en contenedor OK; licencia rechazada hace fallar `licenses` |
| 2.9 | hecho | artefactos borrados; ~0,58 USD |
| 2.10 | pendiente (usuario) | devolver la rama por defecto a `main` |

## TDD Cycle Evidence

| Tarea | RED (mensaje real) | GREEN | REFACTOR |
|---|---|---|---|
| 2.1/2.2 guardas | `cargo test -p client --lib packaging_guards` con el codigo compilado y SIN `release.yml`: 34 fallos y 78 pasaban. 32 por `no se pudo leer ...release.yml: The system cannot find the file specified`; 2 por asercion: `` `packaging/ci/upload.sh` no puede contener `curl`: no sube nada `` y `` `THIRD_PARTY_LICENSES.html` va al .gitignore ``. Un primer intento no compilo (nombre de test duplicado `release_licenses_escribe_donde...`): no cuenta como rojo, se renombro. El `release.yml` NO se escribio hasta medir el rojo | scripts + `.gitignore`: 80 pasan; con `release.yml`: 109/111 | dos mutaciones NO detectaban (`shell: pwsh` solo mutaba el primer paso; `SHA256SUMS` aparecia en 3 sitios): guardas endurecidas (cada paso `run:` con `shell: powershell` y `Continue`; comando `cat ... > dist-release/SHA256SUMS` literal) -> 111/111 |
| 2.4 | n/a (borrado de guardas obsoletas) | 94 pasan en `packaging_guards`; 1369 en todo el cliente | `la_base_de_la_plantilla_coincide...` lee `release.yml` y falla en vacio si no instala el packager |
| fix MIT-0 | guarda con `"MIT-0"` en la lista: `falta la licencia aceptada MIT-0` (aserciones) | `about.toml` con `MIT-0`: 94/94 | - |

Incidente de proceso: el commit `469dd6d` (guarda de MIT-0) salio ANTES del `about.toml` porque el script Python de edicion fallo en silencio (CRLF) y encadene el commit y el push sin comprobarlo; ese commit queda con una guarda en rojo y `f818e66` la pone en verde. No hubo force-push.

## Commits del lote 2

`87bcb92` test guardas; `8784487` ci upload.* y `.gitignore`; `bab3bdf` ci release.yml; `9b08315` test borrar guardas GitLab; `469dd6d` fix guarda MIT-0; `f818e66` fix `about.toml`; mas el commit de docs de este cierre. Push a `origin` (con `-o ci.skip`) y `github`.

## Ejecuciones de Actions

| id | rama | resultado | detalle |
|---|---|---|---|
| 45728460416 | feat/migracion-github | failure | `licenses`: `MIT-0` (encase) fuera de la lista; resto omitido |
| 45729351388 | feat/migracion-github | cancelled a mano | lanzada por error con la guarda aun sin `about.toml`; cancelada a los 20 s |
| 45729401869 | feat/migracion-github | success | ensayo verde: licenses 4:56, package-linux 20:03, package-windows 37:00; check-tag y publish omitidos |
| 45733083357 | prueba/licencia-rechazada (borrada) | failure esperado | `licenses` falla por licencia no aceptada |

Detalle de medidas, GLIBC, disco y coste: `design.md`, seccion «Medidas del lote 2».

---

# Lote 3: app, docs y ADR (tareas 0.8 y 3.1 a 3.9, codigo de 3.10, parte GitHub de 3.11)

## Estado

| Tarea | Estado | Evidencia |
|---|---|---|
| 0.8 | hecho (usuario) | opcion A: consulta directa a `api.github.com`, constantes unicas; `proposal.md`, `design.md`, `dc7ae00` |
| 3.1 | hecho | `release_request`, `RELEASE_REPO`, `LATEST_RELEASE_URL`, `GITHUB_API_VERSION` (`b306d0d`) |
| 3.2 | hecho | `is_allowed_release_url` (`ce91717`) + aviso solo con enlace permitido (`f502c3c`) |
| 3.3 | hecho | `parse_latest_release`, `FeedError::{Draft,Prerelease}` (`6037dd3`) |
| 3.4 | hecho, GREEN sin cambios de codigo | 2 tests sobre `response_body` 403/429 (`f020e3c`) |
| 3.5 | hecho | fixtures a `github.example` y a la forma de GitHub (`6037dd3`) |
| 3.6 | hecho | guarda `repository`/`homepage` = `https://github.com/` + `RELEASE_REPO` (`199227e`) |
| 3.7 | hecho | `17958ce` |
| 3.8 | hecho | ADR-0015 y linea en ADR-0014 (`6d9f288`) |
| 3.9 | hecho | 6.5-6.7 de `instalador-escritorio` marcadas sustituidas (`6d9f288`) |
| 3.10 | codigo hecho | puertas verdes y push a ambos remotos; MR a `staging` PENDIENTE DE DECISION DEL USUARIO (no se abre) |
| 3.11 | parte GitHub hecha | `45740658222` (ci.yml, rama `feat/migracion-github`, SHA `6d9f288`): success 9/9; parte GitLab pendiente del MR |

## TDD Cycle Evidence

| Tarea | RED (medido) | GREEN | REFACTOR |
|---|---|---|---|
| 3.1 | 2 fallos de asercion: `left: "recyclators/origami-patterns"  right: "VulnerablePlanet/origami-patterns"` y `left: Some("application/json")  right: Some("application/vnd.github+json")` (firma con valores de GitLab) | 52/52 en `update_check` | `release_request` sacada de `fetch_with_ehttp` para poder probarla |
| 3.2 | (a) con la implementacion de GitLab: 2 fallos (acepta nada de github); (b) con el host a `github.com` y la logica vieja: 3 fallos (otro repo/prefijo, etiqueta, abrir) | 54/54; host exacto + ruta + lista `[A-Za-z0-9._+-]` | - |
| 3.2b (enlace no permitido sin aviso) | 1 fallo: se creaba el aviso con `html_url` ajeno | 60/60 | - |
| 3.3 | 7 fallos de asercion con las variantes `Draft`/`Prerelease` ya declaradas pero sin producirse | 57/57 en `update_check` | `FeedError::Upcoming` borrada; test de `policy` actualizado |
| 3.4 | no hubo rojo: `response_body` ya devolvia `Err` fuera de 2xx y el conductor no reintenta | 27/27 en `driver` | - |
| 3.6 | 3 fallos: `repository` de Cargo.toml es GitLab, `homepage` None, y la mutacion falla en su precondicion | 97/97 en `packaging_guards`; la mutacion cubre repo ajeno, homepage ajeno, repo de codigo cambiado, claves ausentes y `homepage` fuera de la seccion | - |

Notas:
- 3.4: `response_body` NO se tocó; es el escenario «GREEN sin cambios» de la tarea.
- 3.2b no figura en `tasks.md` pero lo exige el escenario «enlace no permitido: no hay aviso» de la spec `update-notice`; sin el, solo se validaba al ABRIR el enlace.
- El repo nunca se nombra GitHub fuera de `RELEASE_REPO`, `LATEST_RELEASE_URL` (literal, fijada por test) y `RELEASE_HOST` en `driver.rs`: pasar al dominio propio (opcion B) toca ese bloque y el prefijo permitido.
- Incidente de proceso evitado: los fines de linea. Los `.rs` del worktree son CRLF y el indice LF; `sed -i` y `rustfmt` los pasan a LF, lo que git ignora (el indice es LF). Las ediciones se hicieron con un ayudante que cuenta ocurrencias y aborta si no hay exactamente una; cada commit se reviso con `git diff --stat` antes.

## Puertas (3.10), con `CARGO_TARGET_DIR=/f/cargo-target/github`

- `cargo fmt --all -- --check`: exit 0
- `cargo clippy -p client --all-targets -- -D warnings`: exit 0
- `cargo clippy --workspace --exclude client --all-targets -- -D warnings`: exit 0
- `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo clippy -p client --all-targets -- -D warnings`: exit 0
- `cargo check --target wasm32-unknown-unknown -p client`: exit 0
- `cargo test -p client --lib`: 1382 passed, 0 failed, 7 ignored (lote 2: 1369; +13)

## Commits del lote 3

`dc7ae00` docs decision 0.8; `b306d0d` release_request; `ce91717` is_allowed_release_url; `6037dd3` parse_latest_release y fixtures; `f020e3c` test 403/429; `f502c3c` enlace no permitido sin aviso; `199227e` guarda de coherencia y manifiestos; `17958ce` docs; `6d9f288` ADR-0015 y tareas 6.5-6.7.

## Ejecuciones de Actions (lote 3)

| id | rama | resultado | detalle |
|---|---|---|---|
| 45740658222 | feat/migracion-github (`6d9f288`) | success 9/9 | `engine-test`, `client-test`, `lint-fmt`, `lint-clippy`, `lint-clippy-client`, `client-wasm-build`, `figure-worker-wasm-build`, `persistence-test`, `db-migrate`; 1 ejecucion, sin reintentos |

---

# Lote 4 (corte): parte del agente

Rama de trabajo `feat/corte-github` (desde `staging` = `d6e8643`; `feat/migracion-github` ya estaba mergeada por el MR !42 de GitLab).

## Estado

| Tarea | Estado | Evidencia |
|---|---|---|
| 0.4, 3.10, 3.11, 4.1 | marcadas hechas | secreto `GITLAB_MIRROR_TOKEN` en GitHub; MR !42 (`d6e8643`); pipeline GitLab 3117080998 y `ci.yml` 45740658222 9/9; la otra sesion congelada y limpia |
| 4.2 | hecho | 25 ramas vivas + 2 etiquetas `abandonado/*` empujadas a `github` sin forzar; 30 refs con el mismo SHA en origen y destino; 0 `merge-requests`, 0 `refs/pull` |
| 4.3 | hecho | 8 guardas + 7 mutaciones; rojo medido: 15 fallos de asercion con un borrador violador a proposito |
| 4.4 | hecho | `.github/workflows/mirror-gitlab.yml` (`428de13`); NO forzado |
| 4.5 | hecho | `origin` = GitHub, `gitlab` = GitLab, `github` borrado; 5 ramas locales con upstream `gone`, todas en `staging` |
| 4.6 | `[~]` codigo hecho, PR #1 abierto | `faad7a0` borra `.gitlab-ci.yml` y la guarda 1.10; merge pendiente del usuario |
| 4.11 | hecho | gitleaks v8.30.1, 714 commits, 0 hallazgos |
| 4.7-4.10, 4.12-4.14 | pendientes | del usuario o dependen de el |

## TDD Cycle Evidence (4.3)

| Tarea | RED (medido) | GREEN | REFACTOR |
|---|---|---|---|
| 4.3 | con un `mirror-gitlab.yml` borrador violador (`on: [push, pull_request]`, `ubuntu-latest`, `actions/checkout@v4`, `git push --force --mirror` con token literal): 15 fallos de aserción (8 guardas `espejo_*` + 7 `mutacion_*`; p. ej. el de `espejo_solo_se_dispara_con_push`: debe declarar SOLO push, declara []); el unico test que pasa es el del lector. Sin el archivo seria un rojo por lectura, no por aserción: por eso se midio con el borrador | 113/113 en `packaging_guards` con el workflow real | el primer diseno excluia `origin/HEAD` con un refspec negativo; medido que `git push` NO lo respeta (creo `refs/heads/HEAD`), asi que el workflow compone un refspec por rama y las guardas se reescribieron para ese diseno (`mir_comprueba_refspecs`) |

Notas:
- Decision forzado/no forzado: NO forzado. `design.md` D-espejo ya decia «sin `--force` salvo que se mida necesario» y no se midio ninguna necesidad: GitLab no recibe pushes humanos (4.7), asi que sus refs solo avanzan por fast-forward; si alguien escribe alli, el workflow falla en vez de pisar. Consecuencia: no propaga borrados de rama ni force-push de GitHub.
- El script de empuje se ejecuto en local contra un repo bare (38 refs, 0 `refs/heads/HEAD`); el workflow SI corrio en Actions al empujar `feat/corte-github`: run `46210736103` verde en 12 s, empujo `feat/corte-github` y `feat/migracion-github` (las unicas refs nuevas para GitLab), el token salio enmascarado (`***`). Pendiente el escenario de merge en la web (4.9).
- Las guardas no leen ya `.gitlab-ci.yml`: `grep -rn gitlab-ci client/` solo encuentra una mencion en un comentario (`WF_JOBS_DE_CI`). Los documentos vivos corregidos: `docs/plan.md` y el comentario de `ci.yml`.

## Push a `github` (4.2): ramas y etiquetas

Ramas empujadas con el SHA de origen (todas `new branch`): `diag/patrones-sin-figura` 17f8b87, `feat/actualizacion-automatica` 2282bac, `feat/asignacion-automatica-y-reparacion` 393b721, `feat/asignar-montes-y-valles` 543b981, `feat/corte-temprano-de-la-pista` 25e6a85, `feat/estado-plano-con-capas` f2f6c22, `feat/etapas-en-cualquier-patron` 2ed8ab2, `feat/modelo-energia` 3c48f19, `feat/pista-de-plegado` 3c61dff, `feat/pista-por-etapas` dd285bf, `feat/solver-newton` 686d1a7, `feat/tramo-aproximado` 37dae3b, `fix/import-dragon-pdf` bc96718, `fix/pliegues-fantasma` 73fb01a, `spike/{barra-hasta-el-final 290f130, contacto-en-la-bisagra f0763eb, etapas-simples-generadas 19ffd7c, figura-sin-pellizcos 7934021, invertido-fusionado a97ccab, plegado-por-etapas 6af551a, plegado-por-pasos 916d4d4, solapa-desplegada a6fb1fc, solver-contacto-capas 5d09fe9, solver-disperso 47d9493, traspaso-por-etapas ae01250}`. Ya iguales: `main` ecd7ddd, `staging` d6e8643. Etiquetas: `abandonado/fase-5.6-layer-ordering` (97a75c6) y `abandonado/fase-5.7-box-pleating` (85f7bf1). Solo en GitHub: `feat/migracion-github` (7736a26), borrada en GitLab tras su MR.

## Puertas (4.6), con `CARGO_TARGET_DIR=/f/cargo-target/github`

`cargo fmt --all -- --check`, `cargo clippy -p client --all-targets -- -D warnings` y `cargo check -p client --target wasm32-unknown-unknown`: exit 0. `cargo test -p client --lib`: 1396 passed, 0 failed, 7 ignored (lote 3: 1382).

## Commits del lote 4

`4b069a8` docs (marcas 0.4/3.10/3.11/4.1), `428de13` espejo y guardas, `faad7a0` borrado de `.gitlab-ci.yml` y de la guarda 1.10; un commit final de docs (este archivo, `tasks.md`, `design.md`).

## gitleaks final (4.11)

gitleaks v8.30.1 en Docker (`git /repo --log-opts=--all --redact`, `.git` compartido montado en solo lectura): 714 commits escaneados (rev-list --all da 768: la diferencia son merges sin diff), 0 hallazgos. Informe en el scratchpad de la sesion (`gitleaks/report-final.json`, `[]`); el del lote 1 tambien `[]` con 690 commits.

## Ejecuciones de Actions (lote 4)

| id | rama | resultado | detalle |
|---|---|---|---|
| 46210736103 | feat/corte-github | success | `Mirror GitLab`, 12 s; primera ejecucion real del espejo |
| 46210786749 | PR #1 (`feat/corte-github`, cabeza previa a este commit de docs) | success 9/9 | `ci.yml`: los 9 jobs verdes a la primera, sin reintentos |

## Cierre del lote 4 (2026-11-29)

Estado: lote 4 COMPLETO salvo 4.12 (dependabot, opcional, decisión del usuario). Rama `docs/cierre-lote-4`, solo documentación; no se tocó código Rust ni workflows.

| Tarea | Estado | Evidencia |
|---|---|---|
| 0.3 | `[-]` ya no aplica | repo público, Actions gratis |
| 2.10 | hecha | `main` con workflows (PR #2, `eba3062`), `default_branch` = `main` |
| 4.6 | hecha | PR #1 mergeado (`614a26a`) |
| 4.7 | hecha (opción A) | CI/CD off, `main`/`staging` protegidas para Maintainers, descripción, no archivado |
| 4.8 | hecha | 3 runners borrados, 0 en la API; contenedor parado |
| 4.9 | hecha (opción A) | espejo en 12 s con el mismo SHA (runs `46213478458`, `46226617159`); 0 `refs/pull/*` |
| 4.10 | hecha | ruleset «main y staging» activo sin bypass + ajustes de Actions |
| 4.13 | hecha | público, `main`, secret scanning y push protection |
| 4.14 | hecha | checklist verificada abajo |

Decisión del usuario, opción A: `GITLAB_MIRROR_TOKEN` es un token PERSONAL de GitLab (`write_repository`, caduca 2027-01-31) porque los de proyecto/grupo exigen Premium. El espejo empuja como el usuario (Maintainer): proteger ramas no distingue espejo de push humano, así que se elimina el escenario «push humano rechazado». Spec `repo-hosting` y D-espejo reescritos; nuevo requisito de renovar el token antes de 2027-01-31 (el espejo falla en rojo al caducar). Alternativa B (deploy key SSH de escritura) descartada por ahora.

### Checklist 4.14 (comprobada por el agente)

- `main`: `origin` = `gitlab` = `eba3062bc723e8dea1ac2c1a8a4bc339954b6c88`. `staging`: ambos = `614a26a4700cba452ec81bfd43da7a925c63d517`.
- `git ls-remote gitlab | grep -c refs/pull/` = 0; `git ls-remote origin | grep -c merge-requests` = 0. Matiz: GitLab conserva 14 `refs/merge-requests/*` propias (anteriores al corte); el espejo no las empuja.
- `gh api repos/VulnerablePlanet/origami-patterns`: `visibility` `public`, `default_branch` `main`.
- `gh api .../rulesets`: «main y staging», `enforcement: active`.
- `gh run list --workflow "Mirror GitLab"`: últimas tres success; la más reciente `46226617159` sobre `eba3062`.

Riesgos abiertos: caducidad del token (2027-01-31); el espejo no propaga borrados ni force-push (ver D-espejo); el ruleset trae `require_extra_approval_for_unattributed_changes` por defecto (se anota en el PR de cierre si afecta).
