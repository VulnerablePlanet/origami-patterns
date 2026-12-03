# apply-progress: actualizacion-automatica, lote 1 (feed y transporte)

Rama `feat/actualizacion-automatica`. Estado: tareas 1.1 a 1.15 hechas y verificadas.

## Evidencia TDD (rojo real -> verde)

| Tarea | Rojo real (fallo de asercion) | Verde |
|---|---|---|
| 1.1 | n/a (dependencias) | `cargo tree`, Cargo.lock +2 lineas, wasm OK |
| 1.2 | `left: "" right: "https://vulnerableplanet.github.io/updates/origami-patterns/latest.json"`; `left: 0 right: 65536` | 4/4 |
| 1.3 | `left: Ok(Final) right: Err(Insecure/Port/Credentials/MissingLocation)` | 9/9 |
| 1.4 | `left: Ok(Final) right: Err(Status(300))`; `Ok(Follow) vs Err(TooManyHops)` | 15/15 |
| 1.5 | `left: Err(Insecure) right: Ok(Follow("http://127.0.0.1:8000/..."))` | 20/20 |
| 1.6 | positivos fallan contra stub `false` | 25/25 |
| 1.7 | `left: Err(Malformed("")) right: Ok(Manifest..)` (11 de 12) | 12/12 |
| 1.8 | `left: Nothing right: NewVersion(Offer{..})` (8) | 19/19 |
| 1.9 | `left: Err(Io("")) right: Err(TooLarge/Cancelled)` (7) | 7/7 |
| 1.10 | `left: Err(Network("")) right: Err(Hop(..))` (10) | 17/17 |
| 1.11 | `left: 10 right: 0` (max_redirects); `Err(Network("sin implementar")) vs Ok` | 21/21 + 4 manuales |
| 1.12 | 16 de 28 fallan (API de Releases en vez del feed) | update_check 112 ok |
| 1.13 | 12 fallos (`[] vs [Install(..)]`, `Update vs UpdateProgress`, ...) | 338 ok |
| 1.14 | 5 fallos de mutacion contra guardas stub | packaging_guards 120 ok |
| 1.15 | compuertas | ver tasks.md |

## Compuertas
fmt OK; clippy -D warnings OK (dos perfiles); wasm32 OK; lib 1474 ok / 11 ignorados; `transporte_real` 4/4.

## Desviaciones
- `next_hop` recibe `hops_done` (5.º parametro).
- `read_limited` recibe `content_length` y comprueba el tope por trozo en vez de `take(N+1)`.
- `HttpFn` recibe `(url, Option<Duration>)` para respetar los 10 s totales entre saltos.
- El cambio de forma de `ToastAction`/`push_update` se hizo en 1.12 (el plan lo tenia en 1.13).
- Las guardas `RELEASE_REPO` se sustituyen por coherencia `repository` <-> `homepage` (el binario ya no nombra el repo).
- Una entrada de plataforma invalida (no https, firma o formato malos) = aviso sin instalar, no descarte.
- `install_kind` de produccion fijo en `Unmanaged` (con test): "Actualizar ahora" no se muestra hasta el lote 4. `Install`/`Cancel` solo hacen `debug!` en el driver.
- `cargo check` wasm necesita `-j 2` y target aparte (rustc cayo en `faer` por memoria al ir en paralelo).
- Se eliminaron los tests de `response_body`, `is_allowed_release_url` y casos "draft" junto con sus funciones; su cobertura paso a endpoints/transport/feed/driver.

## Archivos
client/Cargo.toml, Cargo.lock; client/src/update_check/{mod,endpoints,transport,feed,policy,install_kind,driver}.rs; client/src/{toasts,projects_ui,packaging_guards}.rs; client/src/projects_ui/{paint,tests_actualizacion}.rs; tasks.md.
