# Apply-progress: migracion-github

Modo: openspec, STRICT TDD (`cargo test -p client --lib`). Lote 1 (tareas 0.x/1.1-1.14) y lote 2 (tareas 2.1-2.9; 2.10 es del usuario).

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
