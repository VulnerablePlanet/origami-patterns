# apply-progress: actualizacion-automatica, lotes 1 y 2

Rama `feat/actualizacion-automatica`. Estado: lote 1 (1.1 a 1.15) y lote 2 (2.1 a 2.12) hechos y verificados.

## Evidencia TDD, lote 1 (feed y transporte)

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
| 1.15 | compuertas | fmt, clippy x2, wasm32, lib 1474 ok / 11 ignorados, `transporte_real` 4/4 |

## Evidencia TDD, lote 2 (firma y claves)

| Tarea | Rojo real (fallo de asercion) | Verde |
|---|---|---|
| 2.1 | n/a (orquestador: claves publicas) | `git ls-files --eol` `i/lf w/lf`, IDs = 0.2 |
| 2.2 | n/a (dependencia) | `cargo tree` 0.3.0 sin deps; fuera del grafo wasm; Cargo.lock +1 crate |
| 2.3 | n/a (datos, [M]) | `minisign -V` de cada firma al generarla; `generar.sh` en `ubuntu:24.04`, minisign 0.11 |
| 2.4 | `left: Err(NoImplementado) right: Ok(KeyUsed(0))` / `Ok(KeyUsed(1))` | 2/2 |
| 2.5 | `left: Err(Invalid) right: Err(Legacy / UnknownKey / NoKeys)` (3 de 5; 2 pasaban ya: confirmados por mutacion) | 7/7 |
| 2.6 | `left: Ok(KeyUsed(0)) right: Err(VersionMismatch / MissingVersion / DuplicateVersion)` (4 de 5) | 12/12 |
| 2.7 | `left: Err(Invalid) right: Err(Malformed)` (2 de 2) | 14/14 |
| 2.8 | `left: 0 right: 2` (claves embebidas) | 2/2 |
| 2.9 | 3 de 7 (`select_endpoints` y destinos de prueba); los de «se ignoran» confirmados por mutacion | 7/7 |
| 2.10 | feed: `left: None right: Some(PlatformEntry{http://127.0.0.1:8000/..})`; driver: `left: [feed de produccion] right: ["http://127.0.0.1:8000/latest.json"]` (2 de 4) | update_check 139 ok |
| 2.11 | 7 guardas stub fallan en sus mutaciones; `minisign-verify en [dependencies]` | packaging_guards 132 ok |
| 2.12 | compuertas | ver abajo |

## Compuertas del lote 2
fmt --check OK; clippy -D warnings OK (normal y `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false`); wasm32 OK (`-j 2`); `cargo test -p client --lib` 1512 ok / 0 fallos / 11 ignorados; `update_check` 139 ok / 4 ignorados; `packaging_guards` 132 ok.

## Desviaciones
Lote 1:
- `next_hop` recibe `hops_done` (5.º parametro).
- `read_limited` recibe `content_length` y comprueba el tope por trozo en vez de `take(N+1)`.
- `HttpFn` recibe `(url, Option<Duration>)` para respetar los 10 s totales entre saltos.
- El cambio de forma de `ToastAction`/`push_update` se hizo en 1.12 (el plan lo tenia en 1.13).
- Las guardas `RELEASE_REPO` se sustituyen por coherencia `repository` <-> `homepage` (el binario ya no nombra el repo).
- Una entrada de plataforma invalida (no https, firma o formato malos) = aviso sin instalar, no descarte.
- `install_kind` de produccion fijo en `Unmanaged` (con test): "Actualizar ahora" no se muestra hasta el lote 4. `Install`/`Cancel` solo hacen `debug!` en el driver.
- `cargo check` wasm necesita `-j 2` y target aparte (rustc cayo en `faer` por memoria al ir en paralelo).
- Se eliminaron los tests de `response_body`, `is_allowed_release_url` y casos "draft" junto con sus funciones; su cobertura paso a endpoints/transport/feed/driver.

Lote 2:
- Las claves privadas de PRUEBA no se versionan (la tarea 2.3 dejaba abierta la opcion): `generar.sh` las crea en un directorio temporal del contenedor y solo copia las publicas y las firmas. Asi la guarda de claves privadas (2.11) no tiene excepciones y escanea hasta `testdata/` y su propio archivo. Coste: cada regeneracion cambia TODAS las claves y firmas de prueba.
- Los nombres de los datos de prueba son `prueba-{principal,reserva,ajena}.pub` y `prueba-<clave>-<caso>.sig` (evita confundirlos con `packaging/keys/{principal,reserva}.pub`). Casos extra respecto a la tarea: `version-duplicada`, `prefijo-x`, `cero-extra`, `prerelease`, `heredada` (sin prehash, `-l`).
- `verify_package` devuelve, ademas, `SigError::{Malformed, Invalid, UnknownKey, NoKeys, Legacy, MissingVersion, DuplicateVersion, VersionMismatch}`. `NoKeys` (sin claves no se acepta nada) y `Legacy` (`allow_legacy = false`: se rechaza la firma sin prehash) no estaban en la tarea; son la opcion segura.
- La version firmada se compara como TEXTO canonico `X.Y.Z` del manifiesto (no como numero): `0.2.00`, `v0.2.0` y un prerelease no valen. Un campo `version` duplicado se rechaza aunque coincida.
- `parse_manifest(json, clave, regla)` valida el `url` del paquete con `endpoints::validate_url`: ademas de `https://` literal, ahora rechaza credenciales y puerto (igual que el transporte). Antes un `https://host:8443/...` se habria ofrecido y habria fallado al descargar.
- `keys.rs` expone `UpdateEndpoints`, `production_endpoints`, `select_endpoints(get_env)` y el modulo `prueba` (todo el modo de depuracion, bajo un unico `#[cfg(debug_assertions)]`). `UpdateCheckRes::with_env` inyecta entorno, transporte y navegador; `keys()` las expone (sin consumidor hasta el lote 4, pero es `pub` en una lib: sin `allow(dead_code)`).
- La guarda de `ORIGAMI_UPDATE_TEST_` recorre todo `client/src` (no solo `update_check/`) y excluye `packaging_guards.rs` (archivo solo de pruebas que cita la variable para vigilarla).
- La guarda de claves privadas detecta por el CUERPO de la clave (base64 que empieza por `Ed`+`Sc`/`00 00`+`B2`, >= 150 caracteres: medido, minisign 0.11 escribe el MISMO comentario con contrasena y con `-W`) y por la frase del comentario seguida de una linea larga; lista los archivos con `git ls-files --cached --others --exclude-standard`.
- No se ejecutaron tests con `debug_assertions` apagado (la mitad `cfg(not(debug_assertions))` de `select_endpoints` solo se compila-comprueba con clippy): reconstruiria todo el arbol en codegen.
- Los edits con Python sobre archivos CRLF del arbol de trabajo los dejan en LF; el indice ya es LF (`autocrlf`), sin efecto en el diff.

## Archivos
Lote 1: client/Cargo.toml, Cargo.lock; client/src/update_check/{mod,endpoints,transport,feed,policy,install_kind,driver}.rs; client/src/{toasts,projects_ui,packaging_guards}.rs; client/src/projects_ui/{paint,tests_actualizacion}.rs; tasks.md.
Lote 2: client/Cargo.toml, Cargo.lock; .gitattributes; client/src/update_check/{mod,signature,keys,feed,driver}.rs; client/src/update_check/testdata/*; client/src/packaging_guards.rs; tasks.md; apply-progress.md.
