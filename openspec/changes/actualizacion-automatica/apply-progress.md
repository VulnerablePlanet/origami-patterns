# apply-progress: actualizacion-automatica, lotes 1, 2, 3, 4, 5 y 6

Rama `feat/actualizacion-automatica`. Estado: lote 1 (1.1 a 1.15), lote 2 (2.1 a 2.12), lote 3 (3.1 a 3.8) y lote 4 (4.1 a 4.10) hechos y verificados. 4.11 y 4.12 son pruebas manuales del usuario: pendientes. Lote 5 (5.1 a 5.13, con 5.11b y 5.11c) y lote 6 (6.1 a 6.5, documentación) hechos y verificados.

**Decisión del usuario (2026-12-04): la `v0.1.0` sale solo con la actualización automática**, sobre lo que hoy hay en `main`; el resto del trabajo pendiente llegará como actualizaciones. Recogida en el ADR-0016 (decisión 7 de «Decisiones del usuario»).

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

## Evidencia TDD, lote 3 (instalacion)

| Tarea | Rojo real (fallo de asercion) | Verde |
|---|---|---|
| 3.1 | 5 de 13: `left: Unmanaged right: AppImage / Nsis / Deb`; los 8 que esperan `Unmanaged` por MUTACION (6 mutaciones, todas cazadas) | 13/13 |
| 3.2 | 3 de 6: `left: Unmanaged right: AppImage`, `assertion failed: dir_writable(..)`, `assertion failed: con.uninstaller_beside_exe` | 19/19 (`install_kind`) |
| 3.3 | `Err(NoKeys)` (stub de `verify_into_package`, 3 tests); `stage_nsis` stub `Io("sin implementar")` (4 de 6) | `stage` 6/6, `signature` 17/17 |
| 3.4 | 4 de 12: `left: Io("sin implementar") right: Verify(Invalid)`, `..exists()` | 12/12 |
| 3.5 | 5 de 7: `CleanupReport { removed: 0.. } vs { removed: 1/2.. }`, `kept_recent: 2`, `failed: 1` | 19/19 |
| 3.6 | 6 de 7: `left: Ok(0) right: Ok(1)` | 7/7 |
| 3.7 | `left: Err(Unverifiable("sin implementar")) right: Ok(0)`; [G] sin cazar contra la guarda stub (`sin CREATE_NO_WINDOW en la llamada`, `paquete`) | `instances` 9/9; `packaging_guards` 136/136 |
| 3.8 | compuertas | ver abajo |

Mutaciones del lote 3 (cada una hace fallar >= 1 test): `exe.starts_with(appdir)` -> `Some(appimage)` (3), `depth < 2` -> `< 0` (1), sin `has_parent_dir(exe)` (1), `/usr` por texto (1), sin `in_cargo_target` (1), `dir_writable` con `Err(_) => false` (1), nsis sin borrar el `.tmp` (2), appimage sin borrar el `.part` (2), sin `kept_recent` (1), filtro de nombre `true` (1; detectado a la segunda: faltaba un archivo ajeno con el prefijo de la app), instancias contando ajenas (6), `recheck` vacio (2).

## Compuertas del lote 3
fmt --check OK; clippy -D warnings OK (normal y `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false`); wasm32 check OK (`-j 2`, target aparte); `cargo test -p client --lib` 1566 ok / 0 fallos / 11 ignorados; `update_check::` (incluye `stage`, `install_kind`, `instances`) y `packaging_guards` 136 ok. Sin dependencias nuevas (todo con `std`); Cargo.lock sin cambios.

## Evidencia TDD, lote 4 (salida y aplicacion)

| Tarea | Rojo real (fallo de asercion) | Verde |
|---|---|---|
| 4.1 | `left: false right: true`; `left: Some(Exit) right: Some(ExitForUpdate)`; `left: Wait right: Finish {..}` | `project_session` 150 ok antes, 163 ok despues |
| 4.2 | `left: (0, 0) right: (1, 1)`; `left: (1, 0) right: (1, 1)` | 13/13 |
| 4.3 | 7 de 8: `left: None right: Some("https://..")` | 9/9 |
| 4.4 | «no llego a pasar: cerrar / empezar la despedida» | `tests_instalar` 10/10 |
| 4.5 a 4.7 | 12 de 17: `left: Err(Unusable("sin implementar")) right: Ok(())`; `left: (0, []) right: (1, [])` | `apply` 17/17 |
| 4.8 | `install` 22 de 23; driver 9 de 10; editor 2 de 3 | `install` 23/23, `tests_instalar` 10/10 |
| 4.9 | «debe tener una vez `spawn_cleanup(` y lo tiene 0»; «el hilo arranca» | `packaging_guards` 138, limpieza 2/2 |
| 4.10 | compuertas | ver abajo |

Mutaciones: el detalle, tarea por tarea, en `tasks.md`. Todas cazadas salvo dos que quedaron vivas porque el codigo mutado sobraba; ese codigo se elimino.

## Compuertas del lote 4
fmt --check OK; clippy -D warnings OK (normal y `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false`); wasm32 check OK (`-j 2`, target aparte); `cargo test -p client --lib` 1644 ok / 0 fallos / 11 ignorados; `packaging_guards` 138 ok. Sin dependencias nuevas. Los modulos sin Bevy del actualizador, ademas, en un contenedor Linux: 100 ok con los tests `cfg(unix)`.

## Evidencia TDD, lote 5 (CI de release)
| Tarea | Rojo (real) | Verde | Mutaciones |
|---|---|---|---|
| 5.1 ocho jobs | «falta el job `sign` (hay [...5...])» | 166 `packaging_guards` (Windows) | las de 5.7-5.10 |
| 5.2 `lib-secreto.sh` | 6/6: `"644"` vs `"600"`, `\r` en el archivo, «codigo Some(0)» | 6/6 (Docker) | 10/10 |
| 5.3 `sign.sh`, `lib-release.sh` | 11: `left: [] right: ["latest.json", ...]`, «no coincide con su .sha256» | 11/11 (Docker; 2 con minisign 0.11 real) | 31/31 |
| 5.4 `publish-feed.sh`, `check-release.sh` | 11: «no se baja la version del feed», «byte a byte» | 11/11 (Docker) | 23/24, la viva es equivalente |
| 5.5 `github_known_hosts` | huella de una clave inventada | 1/1 + prueba contra GitHub real | por igualdad exacta |
| 5.6 guion de `publish` | 6/6: `Some(64)` vs `Some(0)` | 6/6 (Docker) | 13/13 |
| 5.6 `check-binary.{sh,ps1}` | «debia fallar con "en ASCII": Some(0)» | 3/3 (Windows y Docker) | 5/5 (el `.sh`) |
| 5.7-5.10 guardas | contra el `release.yml` de 5 jobs y contra reglas `Ok(())` (10/10) | 25/25 `release_update` | 133 en 10 tests |

Donde corrio cada cosa: los tests de scripts son `cfg(unix)` y NO corren en Windows; se ejecutaron en un contenedor `ubuntu:24.04` (bash, jq, git, openssh, minisign 0.11) con un crate minimo que incluye los modulos reales. En el CI corren en `client-test`, salvo los 2 `#[ignore]` que piden `minisign` de verdad.

## Compuertas del lote 5
fmt --check OK; clippy -D warnings OK (normal y con `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false`); wasm32 check OK (`-j 2`, target aparte); `cargo test -p client --lib` 1672 ok / 0 fallos / 11 ignorados; en Docker `packaging_guards` 201 ok con `--include-ignored`, clippy `cfg(unix)` OK, `shellcheck -x packaging/ci/*.sh` OK, `actionlint` 1.7.12 OK sobre los tres workflows. No se lanzo ningun workflow ni se creo ninguna Release, etiqueta o commit en Pages.

## 5.11b: herramientas del AppImage fijadas (tras el ensayo 5.12)
**Fallo** (ejecución 47456096951, `efe2f60`). `cargo-packager` 0.11.8 baja sin comprobar `AppRun`, `linuxdeploy` y el plugin de AppImage, y este de la etiqueta móvil `continuous`. El activo cambió el 2026-12-01 y su `appimagetool` (build 370) exige que `AppRun` lo pueda ejecutar cualquiera; el packager lo deja en 0764 y la copia queda en 0744. `appimagetool` baja además el runtime de otro `continuous`: es el código que se ejecuta al abrir el AppImage que firmamos. Un `chmod` habría tapado el síntoma y dejado sin control lo que se firma.

**Versiones y sumas** (calculadas sobre lo descargado):
| Archivo en la caché | Etiqueta | SHA-256 | `digest` de la API |
|---|---|---|---|
| `AppRun-x86_64` | tauri-apps/binary-releases `apprun-old` | `f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f` | coincide |
| `linuxdeploy-x86_64.AppImage` | tauri-apps/binary-releases `linuxdeploy` | `e762bea85c8eb0d4b3508d46e5c1f037f717d0f9303ae3b4aafc8b04991fa1ef` | no lo da; la misma suma la fijan otros proyectos (openclaw, unsloth) |
| `linuxdeploy-plugin-appimage.AppImage` | linuxdeploy-plugin-appimage `1-alpha-20250213-1` | `992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3` | no lo da; la misma suma la fijan otros proyectos (unsloth, nunchuk) |
| `runtime-x86_64` | type2-runtime `20251108` | `2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d` | coincide |

Por qué esas: son las últimas etiquetas fijas de cada repositorio. El plugin `1-alpha-20230713-1` también funciona, pero es más antiguo y comprime con gzip en vez de zstd. `LDAI_RUNTIME_FILE` está en el código del plugin en esa etiqueta (`src/main.cpp`: añade `--runtime-file`).

| Qué | Rojo (real) | Verde | Mutaciones |
|---|---|---|---|
| Guardas (`packaging_guards/appimage_tools.rs`) | 5: «`package-linux` debe tener UN paso … y tiene 0», «las herramientas son [...], hay []» | 6 tests (Windows y Docker) | 51 en 2 tests |
| `appimage-tools.sh prepare` | 7: `left: [] right: ["AppRun-x86_64", ...]`, `left: 500 right: 493`, «codigo Some(0)» | 7/7 (Docker) | 39/39 entre los dos |
| `appimage-tools.sh check` | 4 y 1 del uso: «debia fallar con "no lleva el runtime fijado"; codigo Some(0)» | 5/5 (Docker) | (las mismas) |

**Prueba real** (`ubuntu:22.04`, `cargo-packager` 0.11.8 compilado en el contenedor, app de juguete, pasos extraídos de `release.yml` y lanzados con `sh -e` y `HOME=/github/home`): (1) sin el arreglo, el mismo error que en el CI; (2) `prepare` con red y empaquetado con `--network none`: código 0, `check` conforme; (3) repetición sin red tras el `dd`: no baja nada y vuelve a empaquetar; (4) control sin `LDAI_RUNTIME_FILE` y con red: el packager termina BIEN con el runtime de `continuous` y `check` falla: sin ese paso sería invisible; (5) el AppImage arranca con `--appimage-extract-and-run` en 22.04 y 24.04 como uid 1234, y su `AppRun` es 0755. De los 944632 bytes del runtime solo cambian 16 (`.digest_md5`, en 932096).

**Desviaciones:** el paso `check` posterior no estaba en el encargo (lo justifica el control 4); la primera tanda de mutaciones dejó 4 vivas (una mutaba un comentario; las otras tres eran huecos de los tests, cubiertos) y la segunda se descartó porque corría sobre el árbol anterior.

**Compuertas:** fmt, clippy en sus dos variantes, clippy del código `cfg(unix)`, wasm32, `cargo test -p client --lib` 1678 ok / 0 fallos / 11 ignorados (Windows), `packaging_guards` 219 ok con `--include-ignored` (Docker `ubuntu:24.04`), `shellcheck -x packaging/ci/*.sh` y `actionlint` 1.7.12. NO ejecutado: el empaquetado de la app real (es el 5.12) ni el arranque por FUSE.

**Pendiente y riesgos:**
- Nadie avisa de versiones nuevas. Revisar cuando se suba cargo-packager (una guarda lo exige), cuando haya un aviso de seguridad o una etiqueta nueva de `type2-runtime`, y al menos antes de cada versión mayor. `continuous` ya lleva un arreglo que `20251108` no tiene (`8f39b89e`: con `--appimage-extract-and-run`, la carpeta de `/tmp` se crea 0755 en vez de 0700; afecta a la confidencialidad de lo extraído, que aquí es público).
- Si un autor borra o sustituye un activo, el job falla y no se publica: es lo que se busca, pero habría que alojar una copia.
- NSIS (Windows), sin cambiar: `package/nsis/mod.rs:317` baja `NSIS-ApplicationID.zip` (línea 34) SIN suma y no está en `NSIS_REQUIRED_FILES_HASH` (líneas 56-61); su `ApplicationID.dll` va DENTRO del instalador que firmamos (`packaging/nsis/installer.nsi:681` y `:687`). NSIS 3.09 y `nsis_tauri_utils.dll` se comprueban, pero con SHA-1 (líneas 303 y 325). **Cerrado en 5.11c.**

## 5.11c: herramientas de NSIS fijadas (el hueco de Windows de 5.11b)
**Qué hace el packager de verdad** (cargo-packager 0.11.8, `src/package/nsis/mod.rs`). `package` (612-644) mira `<cache>/NSIS`: (1) si no existe, `get_and_extract_nsis` (296-335); (2) si existe pero falta alguno de los 11 `NSIS_REQUIRED_FILES` (39-52), la BORRA entera y vuelve a bajarlo todo; (3) si están todos, solo comprueba `nsis_tauri_utils.dll` por SHA-1 (`NSIS_REQUIRED_FILES_HASH`, 59-64) y baja de nuevo ESA si no coincide. Nada más se comprueba nunca: ni `makensis.exe`, ni los stubs, ni `ApplicationID.dll`. `get_and_extract_nsis` baja `nsis-3.09.zip` con SHA-1 (303), lo extrae en la caché y renombra `nsis-3.09` a `NSIS` (304-308), baja `NSIS-ApplicationID.zip` SIN comprobar (317) y lo extrae en `NSIS/Plugins` (319), copia `Plugins/ReleaseUnicode/ApplicationID.dll` a `Plugins/x86-unicode/` (321-323) y escribe `nsis_tauri_utils.dll` con SHA-1 (325-332). `download` (util.rs 142-161) es `ureq` sin suma; `download_and_verify` (171-181) solo admite SHA-1 en esas llamadas. La caché: `Context::new` (context.rs 23-25) usa `dirs::cache_dir()` + `.cargo-packager`; `dirs` 6.0.0 en Windows: `cache_dir` = `data_local_dir` = `dirs_sys::known_folder_local_app_data()` = `SHGetKnownFolderPath(FOLDERID_LocalAppData)` (dirs-6.0.0/src/win.rs:7 y :11; dirs-sys-0.5.0/src/lib.rs:150-182), NO la variable `%LOCALAPPDATA%`. `build_nsis_app_installer` solo usa `NSIS/makensis.exe` (578) y no escribe en esa carpeta. Conclusión: si `NSIS` está completa y con la DLL buena, NO baja nada, y lo que hubiera dentro se usa sin mirar.

**Qué se fijó** (las tres, por SHA-256; la SHA-1 del packager protege solo al bajar y SHA-1 ya no es una suma de confianza; además el stub de NSIS es el código que corre al abrir el instalador y las dos DLL van dentro):
| Archivo | Dirección (etiqueta fija) | SHA-256 | Contrastes |
|---|---|---|---|
| `nsis-3.09.zip` | tauri-apps/binary-releases `nsis-3.9` | `f5dc52eef1f3884230520199bac6f36b82d643d86b003ce51bd24b05c6ba7c91` | SHA-1 `586855a7…` = la del packager; misma SHA-256 que el `nsis-3.09.zip` OFICIAL de SourceForge que fijan KDE Craft y xmake-repo; la API no da `digest` (activo de 2023) |
| `NSIS-ApplicationID.zip` | tauri-apps/binary-releases `nsis-plugins-v0` | `1c2772b0edfb0f96a7524734d6c8fac1fc011f26221faf88f3ed2c950f0c06c0` | el packager no tiene suma; la API no da `digest` (activo de 2022); la misma SHA-256 la fijan otros proyectos (Rykode/GodotHub, brk275/Morpheus, omensealed/omenbrowser) y la SHA-1 `e0951dc4…` curlless/codex-switcher; su `ReleaseUnicode/ApplicationID.dll` = `f6851dcb…`, igual que en Morpheus |
| `nsis_tauri_utils.dll` | tauri-apps/nsis-tauri-utils `nsis_tauri_utils-v0.2.1` | `0eed48313a7f904d7cc1977b70000ab3f11f18cadc8e6a69b807d288ca71f9db` | SHA-1 `53a7cfae…` = la del packager; misma SHA-256 en Morpheus y omenbrowser; la API no da `digest` |
| carpeta `NSIS` (451 archivos) | — | `373cc9d5dca4f9dbebab5c468543c531df75c6746c405aae70a41ef7ae8ea5ca` (suma de árbol) | calculada tres veces: `unzip`+`sha256sum` en Git Bash, el script (`.NET`) y, SOLO LEYENDO, la caché que dejó el packager real en este equipo (las pruebas de `F:\origami-e2e`): las tres iguales. Prueba que el script monta lo mismo que el packager y que `makensis` no escribe en su carpeta |

**Diseño.** `packaging/ci/nsis-tools.ps1 prepare|check|where` (`where` solo escribe la ruta; los tests la comparan con `dirs::cache_dir()`). `prepare`: si `NSIS` ya tiene la suma de árbol, no hace nada; si no, la borra (sin seguir enlaces, también de solo lectura) ANTES de bajar, baja las tres con `curl.exe` (`--proto =https --proto-redir =https`, tiempos y reintentos acotados, como el de Linux) a `.cargo-packager/descarga.<guid>`, comprueba cada SHA-256, monta la carpeta como `get_and_extract_nsis`, exige la suma de árbol y solo entonces la mueve a `NSIS`; la descarga se borra siempre (`finally`). `check`: en la caché solo `NSIS` y con la suma de árbol. Un enlace dentro o en lugar de `NSIS` anula la suma: se sustituye, nunca se sigue. La suma de árbol es un SHA-256 de las líneas `<SHA-256> <ruta>` (ruta relativa con `/`, orden ordinal, LF, UTF-8): una sola constante versionada cubre los 451 archivos.

| Qué | Rojo (real) | Verde | Mutaciones |
|---|---|---|---|
| Guardas (`packaging_guards/nsis_tools.rs`) | 5: «las herramientas son ["nsis-3.09.zip", ...], hay []», «`package-windows` debe tener UN paso `powershell ... nsis-tools.ps1 prepare` y tiene 0» (también `release_cumple_todas_las_reglas_juntas`) | 4 tests (Windows y Docker) | 48 en 2 tests (14 del job: quitar, condicionar, tolerar, `-Cache`, otra llamada al script, la carpeta conocida en el registro, empaquetar dos veces, y 3 reordenaciones; 34 de la tabla: etiqueta movil, `http`, otro host, otro archivo, suma corta, en mayusculas o no hexadecimal, otro nombre, sumas repetidas, la del arbol mal o duplicada o comentada, y otra version del packager) |
| `nsis-tools.ps1` (`nsis_tools/script.rs`, `cfg(windows)`) | 10/10 contra un esqueleto con los datos y `exit 0`: «debia fallar con "no es el fijado"; codigo Some(0)», «left: [] right: ["NSIS"]», «left: "" right: "C:\\Users\\...\\.cargo-packager"» | 10/10 (Windows, PowerShell 5.1) | 41/41, 0 vivas y 0 invalidas (comprobada la sintaxis de cada mutante con el analizador de PowerShell), contra el binario de tests final |

**Prueba con lo real** (sin ejecutar nada de lo bajado): el script con las sumas de verdad y una caché nueva del scratchpad (`-Cache`): baja las tres, monta la carpeta `373cc9d5…` (451 archivos, los 11 `NSIS_REQUIRED_FILES` presentes, la DLL con la SHA-1 que espera el packager), la segunda vez no baja nada y `check` la acepta. La caché real del equipo no se tocó: solo se leyó para sumarla.

**Desviaciones:** orden `where` (no pedida): sin ella no había forma de probar, sin tocar la caché real, que el script mira la MISMA carpeta que el packager, y si no fuese la misma `check` daría por buena una caché que el packager no usa. Refactor pequeño en `appimage_tools.rs` (`es_sha256`, `activo_fijado`, compartidas). Los tests del script son `cfg(windows)` y el CI no tiene job de Windows que corra tests: corren en local, como los de `check-binary.ps1`; el ensayo en GitHub es la prueba de punta a punta.

**Compuertas:** `cargo fmt --all -- --check` OK; clippy `-D warnings` OK en sus dos variantes (normal y `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false`); wasm32 check OK (`-j 2`, target aparte); `cargo test -p client --lib` 1692 ok / 0 fallos / 11 ignorados (Windows; `packaging_guards` 186); Docker `ubuntu:24.04` (crate minimo con los modulos reales): `packaging_guards` 223 ok / 0 fallos con `--include-ignored` (219 + las 4 guardas nuevas; los tests del script son `cfg(windows)`), clippy `-D warnings` del codigo `cfg(unix)` OK, `shellcheck -x packaging/ci/*.sh` OK; `actionlint` 1.7.12 sobre los tres workflows OK; PSScriptAnalyzer 1.25.0 (contenedor `pwsh`): 0 errores, solo avisos de estilo de las mismas reglas que ya da `check-binary.ps1` (`Write-Host`, `ShouldProcess`, nombre en plural) y un parametro posicional. No se lanzo ningun workflow.

**Pendiente y riesgos:**
- NO ejecutado: `cargo packager` real con la carpeta preparada ni el instalador (lo hace el ensayo en GitHub, que lanza el orquestador). Lo que lo sustituye: la suma de árbol coincide con la de la caché que dejó el packager real y se usó para empaquetar en este equipo.
- Si el runner trajera algo en `%LOCALAPPDATA%\.cargo-packager` (hoy no: es una máquina nueva), `check` fallaría aunque el packager no lo usase: es lo seguro.
- Nadie avisa de versiones nuevas: revisar al subir cargo-packager (una guarda lo exige). `nsis-3.09` es de 2023 (NSIS va por la 3.11); cambiarla es cambiar el packager o su plantilla, no solo este script.

## Evidencia TDD, lote 6 (documentación)
| Tarea | Rojo (real) | Verde | Mutaciones |
|---|---|---|---|
| 6.1 guardas (`packaging_guards/adr.rs`) | 4 de 4 por aserción: «falta docs/adr/0016-actualizacion-desde-la-app.md: el cambio `actualizacion-automatica` lo exige (6.2)» (3) y `left: Err("la cabecera `Estado` no dice «Superado en parte por [ADR-0016](0016-actualizacion-desde-la-app.md)»") right: Ok(())` | 4/4 | las propias de la guarda (24 fragmentos, correo, clave secreta, 5 formas de romper la marca) + 10 EXTERNAS sobre los archivos reales (marca de 0014 con otro ADR, enlace de 0015 cambiado, «Superado» sin «en parte», sin «Enforce HTTPS», sin la regla `updates`, sin la decisión de `v0.1.0`, ID de la reserva cambiado, título cambiado, correo, y sin el archivo del ADR): todas cazadas |
| 6.2 ADR-0016 | (cubierto por 6.1) | `el_adr_0016_existe_y_dice_lo_que_no_puede_faltar` | — |
| 6.3 marca en ADR-0014 y ADR-0015 | (cubierto por 6.1) | `adr_0014_y_adr_0015_se_declaran_superados_en_parte_por_el_0016` | — |
| 6.4 `migracion-github` 5.3 y 5.4 | n/a (texto de tareas) | `git diff`: dos líneas | — |

Qué hace la guarda: lee el texto, quita los `*` y reduce todo espacio (LF, CRLF y saltos de línea a media frase) a uno, de modo que una marca partida entre dos líneas o en negrita se reconoce. La marca debe estar DENTRO de la cabecera `Estado` y llevar el enlace al archivo del ADR nuevo (un ADR que supera a otro sin que el superado lo diga deja creer vigente lo viejo). Las mutaciones sustituyen TODAS las apariciones del fragmento: con una sola, un fragmento repetido (`AppImage`, `0.8`, `CRLF`) pasaría la mutación sin que la guarda lo viera.

## Compuertas del lote 6
fmt --check OK; clippy -D warnings OK (normal y con `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false`); wasm32 check OK (`-j 2`, target aparte); `cargo test -p client --lib` 1696 ok / 0 fallos / 11 ignorados (Windows); `packaging_guards` 190 (186 + 4). Sin Docker: el lote no toca scripts ni `release.yml`. No se lanzó ningún workflow ni se creó Release, etiqueta ni commit en Pages.

## Desviaciones (lote 6)
- ADR-0015: la marca incluye también el recuento de cinco jobs del punto 3, que el encargo no listaba (ahora son ocho).
- «Qué supera» añade una fila del ADR-0014 («Consecuencias»: herramientas del AppImage sin versión ni hash, ya fijadas) que el encargo no nombraba.
- El procedimiento de dominio propio sigue la redacción de la propuesta («Enforce HTTPS» activo ANTES de dar el dominio por puesto), que es ambigua en el orden con GitHub (la opción solo aparece cuando el dominio ya está configurado y GitHub ha emitido el certificado, hasta 24 h). El ADR añade una comprobación con `curl` de que el 301 va a `https://` y conserva la ruta, y la lista como «volver a medir» antes de configurar nada. No se ha ejecutado: es un paso [U] futuro.
- El ADR dice que el `\r` de una clave «se habría quedado dentro de la clave»; lo medido es que minisign 0.12 escribe CRLF y que el secreto se subió desde Windows (5.2). Lo que habría pasado sin quitarlo no se midió: no se afirma.

## No confirmado en los documentos
- Que el ensayo 47461646684 y la 47456096951 sean los únicos del lote (las cifras vienen de 5.11b y 5.12 en `tasks.md`).
- El nombre exacto de la regla de despliegue de etiquetas de los entornos (`Tag v*`) se toma de 0.3; no se volvió a consultar la API.

Lote 6: docs/adr/{0014-distribucion-de-escritorio,0015-ci-y-releases-en-github}.md; docs/adr/0016-actualizacion-desde-la-app.md; client/src/packaging_guards.rs; client/src/packaging_guards/adr.rs; openspec/changes/archive/2026-12-05-migracion-github/tasks.md; tasks.md; apply-progress.md.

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

Lote 3:
- `InstallKind` se queda como enum `Copy` SIN datos (lo usan `decide` y el driver). La ruta del AppImage se pide aparte: `appimage_target(&InstallFacts) -> Option<PathBuf>` (`Some` solo si el tipo es `AppImage`); `classify` es unico y `Detected { kind, appimage }` es publico. El `Nsis{dir}` del diseno no hace falta: la carpeta sale de `current_exe`.
- `InstallFacts` lleva `Os` inyectado (no `cfg!`) para probar Linux desde Windows; `from_system()` lee el entorno y `from_parts(os, exe, APPIMAGE, APPDIR)` hace el resto con el entorno inyectado. Canonicaliza ejecutable, `APPIMAGE` y `APPDIR` (la ruta del AppImage que devuelve es la CANONICA: si `APPIMAGE` es un enlace, se sustituye el archivo real).
- AppImage propio: `APPDIR` de >= 2 niveles (`/` o `/tmp` no valen) y sin `..`; `current_exe` dentro de `APPDIR` por componentes. Ademas `in_cargo_target` (`target/<perfil>/` o `target/<triple>/<perfil>/`, perfiles debug/release/ci) fuerza `Unmanaged`.
- Carpeta escribible = intentar crear el `.part` con `create_new` y borrarlo al momento (la unica prueba fiable con ACL/montajes de solo lectura; `std` no tiene `access(2)` y evitamos `libc`). Un `.part` ajeno existente cuenta como escribible y no se toca. Si la sonda acierta y la escritura falla, es un error normal de `stage_appimage` con el original intacto.
- `VerifiedPackage` + `Proof` en `signature.rs`: `verify_into_package(Vec<u8>, ..)` se construye sobre `verify_package` (sin cambiar sus tests). `Proof` (version + firma, sin bytes: el paquete puede pesar 128 MiB) re-verifica en disco con `recheck(bytes, keys)`; la usaran 4.5 y 4.6. `stage_*` devuelven `StagedNsis`/`StagedAppImage` con su `Proof`.
- `StageFs` minimo (`write_new`, `read`, `remove_file`); el `rename` va directo con `std::fs` (el fallo se prueba con una carpeta en el destino).
- `stage_nsis` no re-lee el archivo (la tarea solo lo pide para el AppImage; 4.5 re-verifica antes de lanzar).
- Limpieza (3.5): no borra restos de menos de 10 min (`LEFTOVER_MIN_AGE`) por si otra instancia esta preparando; el efecto es que tras actualizar el instalador (en uso o reciente) se borra en el SIGUIENTE arranque. Un enlace en el lugar de la carpeta o del `.part` se quita sin seguirlo. Nunca devuelve error.
- `tasklist` (3.6/3.7): se pide la lista SIN filtrar y se exige ver el PID propio; `INFO: No hay tareas` (o salida vacia/truncada) = `Err(Unverifiable)`, no 0 (la tarea decia 0). El lote 4 debe tratar el `Err` como «no seguro». Parser puro compilado en todas las plataformas; `other_instances` y `tasklist_path` solo `cfg(windows)`.
- Sin `#[allow(dead_code)]`: todo es `pub` en una lib. `production_install_kind()` sigue en `Unmanaged` y el driver no cambia.
- Tests `cfg(unix)` NO ejecutados aqui (Windows), los vera el CI de Linux: `el_part_conserva_el_modo_del_original`, `un_enlace_simbolico_en_el_lugar_del_part...`, `si_la_carpeta_es_un_enlace_simbolico...` (stage), `la_sonda_de_escritura_falla_en_una_carpeta_de_solo_lectura` (install_kind; se salta si es root) y `un_enlace_simbolico_se_quita_sin_seguirlo` (limpieza). Tests `cfg(windows)` SI ejecutados.

Lote 4:
- «El plan es dueno de su archivo»: `UpdatePlan` borra lo preparado al soltarse si no se aplico. No estaba en el diseno; cubre de una vez cancelar, «No avisar de esta», cerrar sin actualizar y un resultado que llega tarde.
- `UpdateHandoff::withdraw()` (nuevo): al elegir «Seguir editando» el plan SALE del relevo y se guarda; volver a pedirlo lo re-verifica en disco y vuelve a mirar las otras ventanas, sin descargar otra vez.
- Entre dos salidas manda la primera: si el usuario ya estaba cerrando la ventana cuando acaba la descarga, se cierra SIN instalar.
- `install.rs` nuevo (el diseno lo ponia en el driver). `UpdateCheckPlugin` pasa a tener datos (hechos de la instalacion y relevo).
- Tope total de la descarga 15 min 10 s (conexion + cuerpo): sin el, un servidor que acepta y no contesta no tenia limite.
- AppImage relanzado con su propia carpeta como directorio de trabajo, y sin las variables del runtime (`APPIMAGE`, `APPDIR`, `ARGV0`, `OWD`) ni rutas de `APPDIR` en ninguna variable con forma de lista. Los elementos vacios de las variables tocadas tambien se quitan.
- Si el AppImage nuevo quedo instalado y solo falla el relanzado, el aviso no lleva enlace (no hay nada que descargar); la tarea 4.7 pedia enlace en todo fallo.
- El progreso («Cancelar») y el error de una actualizacion se pintan TAMBIEN en el editor: antes los avisos solo salian en la lista, y la app se iba a cerrar sin que se viera. Los demas avisos siguen solo en la lista, incluido el de «Hay una version nueva».
- Los botones del aviso los atiende el sistema de la actualizacion antes de mirar el hilo: «Cancelar» gana a un resultado del mismo fotograma.
- La guarda de `main.rs` exige ademas que la limpieza vaya despues de la sonda de `from_system`.
- Se quitaron dos defensas que ninguna prueba podia distinguir (mutacion viva): la segunda comprobacion de cancelado en el hilo (el canal soltado ya tira el plan) y un caso aparte para «ya estaba cerrando» (lo resuelve `withdraw`).

Lote 5:
- `browser_download_url` NO se puede comparar en borrador: son `.../untagged-<hex>/...` y dejan de valer al publicar (confirmado con codigo y enlaces publicos de otros proyectos, no creando un borrador propio). Comparar contra ellas habria hecho fallar TODA release. En su lugar: (1) `publish`, en borrador, compara nombres `uploaded`, bytes descargados y la forma exacta de `url`/`page`; (2) `publish-feed`, ya publicada y antes de empujar, baja `page`, `latest.json` y los dos paquetes sin credenciales y los verifica (`check-release.sh`, nuevo). Ajustados spec, D12 y tareas 5.6/5.9.
- Una version ya PUBLICADA es inmutable: si la Release es publica, `publish` no sube ni edita, solo compara; distinta = fallo. Antes `--clobber` la habria pisado, dejando en el feed firmas que no verifican. Consecuencia: con la version ya publicada hay que usar `gh run rerun --failed`, no «re-run all jobs».
- El feed con la misma version y OTRO contenido es un fallo (no «no hacer nada»).
- `publish` pregunta con `gh api --paginate .../releases` y no con `gh release view`: ve los borradores y distingue «no hay» de un fallo de red.
- `publish-feed` sin `concurrency` de GitHub: cancela la ejecucion en espera, que podria ser la version mayor. Lo resuelven el push sin forzar, la relectura y la comparacion numerica.
- `sign.sh`, `check-release.sh` y `publish-feed.sh` vuelven a exigir evento `push` y la etiqueta de la version del workspace (segunda barrera, aparte del `if`).
- El ensayo deja tambien `efimera.pub` en el artefacto (hace falta para verificar las firmas en 5.12).
- El paso del binario es un script por sistema (`check-binary.{sh,ps1}`) con control positivo y busqueda tambien en UTF-16LE.
- `SHA256SUMS` cubre ademas los `.sig` y `latest.json`.
- Primera tanda de mutaciones descartada: el corredor anadia un salto de linea al sustituto y rompia la sintaxis de algunas; corregido, se repitieron las 83 marcando como invalida cualquiera con error de sintaxis (0 invalidas).

## Archivos
Lote 1: client/Cargo.toml, Cargo.lock; client/src/update_check/{mod,endpoints,transport,feed,policy,install_kind,driver}.rs; client/src/{toasts,projects_ui,packaging_guards}.rs; client/src/projects_ui/{paint,tests_actualizacion}.rs; tasks.md.
Lote 2: client/Cargo.toml, Cargo.lock; .gitattributes; client/src/update_check/{mod,signature,keys,feed,driver}.rs; client/src/update_check/testdata/*; client/src/packaging_guards.rs; tasks.md; apply-progress.md.
Lote 3: client/src/update_check/{mod,install_kind,stage,instances,signature}.rs; client/src/packaging_guards.rs; tasks.md; apply-progress.md.

Lote 4: client/src/{main,project_session,projects_ui,toasts,packaging_guards}.rs; client/src/project_session/tests_actualizar.rs; client/src/projects_ui/{paint,tests_actualizacion}.rs; client/src/update_check/{mod,version,handoff,apply,install,driver,stage,test_support}.rs; client/src/update_check/install/tests.rs; client/src/update_check/driver/tests_instalar.rs; tasks.md; apply-progress.md.

Lote 5: .github/workflows/release.yml; .gitattributes; packaging/ci/{lib-secreto,lib-release,sign,check-release,publish-feed,check-binary}.sh; packaging/ci/check-binary.ps1; packaging/ci/github_known_hosts; client/src/packaging_guards.rs; client/src/packaging_guards/{scripts,check_binary,release_update}.rs; client/src/packaging_guards/scripts/publish.rs; specs/release-pipeline/spec.md; design.md; tasks.md; apply-progress.md.

5.11b: .github/workflows/release.yml; packaging/ci/appimage-tools.sh; client/src/packaging_guards.rs; client/src/packaging_guards/{appimage_tools,release_update,scripts}.rs; client/src/packaging_guards/scripts/appimage_tools.rs; specs/release-pipeline/spec.md; tasks.md; apply-progress.md. Fuera del repositorio: `F:\origami-e2e\linux\compilar-appimage.sh`.

5.11c: .github/workflows/release.yml; packaging/ci/nsis-tools.ps1; client/src/packaging_guards.rs; client/src/packaging_guards/{appimage_tools,nsis_tools}.rs; client/src/packaging_guards/nsis_tools/script.rs; specs/release-pipeline/spec.md; tasks.md; apply-progress.md. Fuera del repositorio, nada (el corredor de mutaciones y las descargas de contraste, en el scratchpad).

### Lote 3: corrección tras el CI
La ejecución 47438783261 (Linux, `222e22f`) falló en `windows_con_el_desinstalador_junto_al_ejecutable_es_nsis` (`left: Unmanaged right: Nsis`): el test usaba `C:\...`, que en Linux no tiene raíz. Era el test, no el código: los tres tests de Windows construyen ahora la ruta con la raíz del sistema donde corren. Los cinco tests solo-unix pasaron en esa misma ejecución.
