# Apply-progress: migracion-github

Modo: openspec, STRICT TDD (`cargo test -p client --lib`). Lote 1 (tareas 0.x/1.1-1.11).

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
