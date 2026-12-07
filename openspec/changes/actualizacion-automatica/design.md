# Diseño: actualización desde la app con manifiesto firmado en GitHub Pages

Cambio `actualizacion-automatica` · fase `sdd-design` · 2026-11-29 · rama `feat/actualizacion-automatica` · base: `proposal.md` (aprobada) y `specs/` (en paralelo).

Convención: **[M]** medido el 2026-11-29 con el spike `spike-actualizacion` (crate temporal fuera del repo: `ehttp =0.7.1`, `ureq =3.3.0`, `ureq-proto =0.6.0`, las versiones del `Cargo.lock`) o en contenedor `ubuntu:24.04`; **[C]** leído en el código fuente citado; **[?]** queda para el E2E manual. WASM: TODO lo nuevo vive en `client/src/update_check/`, que ya es `cfg(not(target_arch = "wasm32"))`; las dependencias nuevas van SOLO en `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`. `project_session.rs` (que sí compila en wasm) solo gana una variante de enum y un mensaje, sin dependencias.

## Enfoque técnico

Motor propio en `update_check`, en capas: **lógica pura** (manifiesto, política de saltos, firma, tipo de instalación, decisión) con **adaptadores finos** inyectables (transporte `ureq`, sistema de archivos, lanzamiento). El feed y la descarga usan un transporte propio sobre `ureq` que sigue las redirecciones A MANO. La aplicación de la actualización (lanzar el instalador o renombrar el AppImage) ocurre en `main` DESPUÉS de que `app.run()` devuelve, cuando el `World` ya se soltó y con él el hilo del almacén (bloqueos liberados).

## Mediciones (evidencia)

### 1. Redirecciones y tope con `ehttp` / `ureq`

| Medida [M] | Resultado |
|---|---|
| `ehttp::fetch_blocking` sobre un activo de Release (`github.com/jedisct1/minisign/releases/download/0.11/…minisig`) | Sigue SOLO el 302 a `release-assets.githubusercontent.com`, 200, 318 B. Solo expone la URL FINAL |
| `ehttp` sobre `https://defunkt.github.io/` | Sigue el 301 a **`http://defunkt.io/`** y devuelve 200 con cuerpo: **baja a `http` sin avisar** |
| Por qué [C] | `ehttp-0.7.1/src/types.rs::fetch_raw_native` usa `ureq::get(url)` con la config por defecto (`max_redirects: 10`, `https_only: false`, `ureq-3.3.0/src/config.rs:868-877`) y `native.rs` lee con `read_to_end` SIN tope. No hay forma de pasarle un agente ni de ver cada salto |
| `ureq` directo, `max_redirects(0)` + `https_only(true)`, un GET por salto | Activo de Release: `302 github.com → 200 release-assets…`; `defunkt.github.io`: `301 → http://defunkt.io/` **RECHAZADO** por la regla; `parkr.github.io/x/y.json`: `301 → https://www.parkermoore.de/x/y.json` (conserva la ruta) → 404; `http://github.com/`: rechazado de entrada |
| `ureq` con redirección automática + `https_only(true)` | `defunkt.github.io` → `Err(RequireHttpsOnly("http://defunkt.io/"))`. Red de seguridad útil, pero no deja validar puerto ni credenciales por salto |
| Tope: `body_mut().with_config().limit(102400).read_to_vec()` sobre un zip de 2 058 893 B | Corta con `the response body is larger than request limit` en **27 ms** (lectura completa: 109 ms): no carga el cuerpo entero. `Content-Length` llega antes del cuerpo |
| `as_reader().take(N+1)` | Lee exactamente 102 401 B y para: sirve para leer por trozos con progreso y cancelación |

**Conclusión:** `ehttp` NO permite el control exigido. Se usa **`ureq` 3.3 directo**: ya está en el árbol (lo trae `ehttp`), así que cuesta **0 crates nuevos**. `base64 0.22.1` también está ya (lo traen `ureq` y `ureq-proto`, `cargo tree -i base64` [M]). `ehttp` sigue en el cliente para `/infer` (nativo y wasm); `update_check` deja de usarlo.

### 2. Firma en el CI y formato `.sig`

| Medida | Resultado |
|---|---|
| `apt-get install minisign` en `ubuntu:24.04` [M] | `minisign 0.11` (paquete `0.11-1`). Sin compilar nada |
| Contraseña sin TTY [M] | `printf 'pw\npw\n' \| minisign -G …` y `printf 'pw\n' \| minisign -S …` funcionan; `-W` genera clave sin contraseña (solo para la efímera del ensayo) |
| Firma [M] | `minisign -S -s k -m paquete -x paquete.minisig -t "timestamp:…<TAB>file:…<TAB>version:0.2.0"`; prefijo `RUQ` = prehash (Ed25519ph) |
| `minisign-verify 0.3.0` [M] | Verifica la firma CRUDA y la envuelta en base64; `trusted_comment()` devuelve el texto; byte alterado → `signature verification failed`; clave ajena → `created with a different key`; **comentario de confianza alterado (`version:9.9.9`) → rechazada**: el comentario está firmado. `cargo tree`: 0 dependencias |
| Formato cargo-packager [C] | `cargo-packager-0.11.8/src/sign.rs`: el `.sig` es **base64 del texto minisign** y las claves, base64 de su caja. El comentario que firma es `timestamp:N\tfile:NOMBRE` (sin `version`) |
| Corrección a la exploración [C] | `cargo-packager-updater 0.2.3` (`lib.rs::verify_signature`) **no** comprueba `version` en el comentario: solo `public_key.verify(…, true)`. Esa comprobación la añadimos nosotros; un comentario con `\tversion:X` sigue siendo compatible |

**Decisión:** CLI `minisign` 0.11 de apt. Alternativas: `rsign2` (exige `cargo install`: compila en el job con la clave), firmador de `cargo packager` (instalarlo en el job de firma compila o arrastra caché; firma sin `version`). La CLI no compila y es la herramienta de referencia del formato.

### 3. Salir para actualizar sin dejar bloqueos

[C] `bevy_winit-0.18.1/src/state.rs:883-910`: `winit_runner` posee el `App`; al salir el bucle devuelve el `AppExit` y el `App` (el `World`) se suelta al terminar la función, ANTES de que `app.run()` vuelva en `main`. El almacén nativo (`project_store/native.rs`) es un `ThreadBackend` cuyo `Drop` llama a `shutdown()`, que encola `Shutdown` y hace `join`: el `Release { id }` que `project_leave_driver` envía en `LeaveStep::Finish` se procesa antes (cola FIFO). Por tanto, cuando `app.run()` vuelve, `lock.json` está borrado y el bloqueo del SO soltado.

OJO (spec): `FileLocks::release` borra `lock.json` y suelta el bloqueo del SO, pero **el archivo vacío `lock` se queda por diseño** (`project-store/src/file_locks.rs`). El criterio comprobable es «sin `lock.json` y `is_locked_elsewhere == false`», no «no queda ningún `.lock`».

### 4. NSIS pasivo sobre una instalación existente

[C] `packaging/nsis/installer.nsi`: `/P` activa `PassiveMode` (`.onInit`), salta páginas (incluida la de reinstalación, cuya función de salida es la única que desinstala la versión previa: en pasivo NO desinstala, sobrescribe en `RestorePreviousInstallLocation`); `CheckIfAppIsRunning` **mata `origami-patterns.exe` sin preguntar** en pasivo (todas sus instancias); sin `/NS` crea accesos directos de escritorio y menú en cada instalación pasiva; `.onInstSuccess` con `/R` relanza `$INSTDIR\…exe`. La sección `Install` no tiene `RmDir` ni toca datos. **Decisión:** `setup.exe /P /NS /R` (`/NS` para no resucitar el acceso del escritorio que el usuario borró; el del menú lo vuelve a escribir el bloque `MUI_STARTMENU_WRITE` [?, E2E]) y, antes de salir, comprobar que no hay OTRA instancia (`tasklist`), porque el instalador la mataría con cambios sin guardar. Sin cambios en la plantilla: `desktop-packaging` sin delta.

### 5. Publicación del feed

[M] `VulnerablePlanet.github.io` no existe (API 404; `https://vulnerableplanet.github.io/` 404). Huella SSH de GitHub medida con `ssh-keyscan`: `SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU` (ED25519), coincide con la publicada por GitHub: se fija en `packaging/ci/github_known_hosts`. Caché de Pages `max-age=600` [M, propuesta].

### 6. `debug_assertions` y el binario

[M] Un literal dentro de `#[cfg(debug_assertions)] fn …` **no aparece** en el binario con `debug-assertions = false` (`grep -c` = 0) y sí con `true` (1). Una comprobación `grep` del binario de release es prueba real, no textual.

## Decisiones

| # | Decisión | Alternativas (tradeoff) |
|---|---|---|
| D1 | Transporte `ureq` directo, `max_redirects(0)` + `https_only(true)`, bucle manual de ≤5 saltos con `next_hop()` PURO; tope con `limit` y lectura por trozos | `ehttp` (no controla saltos ni tope, medido); `ureq` automático + `https_only` (sin regla de puerto/credenciales); `reqwest` (tokio/hyper, nuevo árbol) |
| D2 | Regla por salto: `https`, sin `userinfo`, sin puerto explícito; `Location` absoluta o de ruta absoluta (`/…`), lo demás se rechaza. Lista de hosts SOLO para la URL inicial del feed (la constante). Descargas: `https` + firma + tope, SIN lista de hosts (pregunta 2 resuelta) | Lista de hosts de descarga (hay que mantenerla al pasar a dominio propio; la firma ya decide) |
| D3 | `.sig` = base64 del minisig (formato cargo-packager); comentario firmado `timestamp:N\tfile:NOMBRE\tversion:X.Y.Z`; se lee la versión SOLO tras `verify` OK; se exige `version firmada == version del manifiesto > local` | `.minisig` crudo (rompe compatibilidad con cargo-packager); sin versión (permite servir un paquete viejo bajo versión nueva) |
| D4 | Dos claves embebidas con `include_str!("../../../packaging/keys/{principal,reserva}.pub")`; se prueba principal y luego reserva | Una clave (perderla = reinstalar a mano); claves en `build.rs` (más magia, misma garantía) |
| D5 | Un solo clic «Actualizar ahora» → descarga y verificación en un hilo con «Cancelar» → al terminar, salida para actualizar. Errores visibles SOLO en este flujo | Dos clics (descargar / «Reiniciar e instalar»): más control, pero se aparta del flujo aprobado y la spec; queda como mejora si el E2E lo pide |
| D6 | Salida: `AfterLeave::ExitForUpdate` (se comporta como `Exit`: `Leaving::exits()`); en `Finish` escribe `AppExit::Success` y el mensaje neutro `ExitForUpdate`. Un sistema del plugin en `Last` lo lee y hace `handoff.commit()`. Sin proyecto abierto, el plugin escribe ambos directamente. Un cierre de ventana durante la despedida NO degrada `ExitForUpdate` a `Exit` | Reusar `Exit` y «armar/desarmar» (si un camino olvida desarmar, el siguiente cierre normal instalaría sin pedirlo); lanzar el instalador desde el `World` (carrera con el `Release` en cola y con el `KillProcess` de NSIS) |
| D7 | Aplicar en `main` tras `app.run()`: re-verificar en disco el archivo preparado; NSIS → `spawn(setup /P /NS /R)`; AppImage → `rename(staged, $APPIMAGE)` + `spawn($APPIMAGE)`. Fallo → diálogo nativo `rfd::MessageDialog` (ya es dependencia) con el enlace manual; la versión instalada queda intacta | Proceso «esperador» lanzado antes de salir (PowerShell `Wait-Process`; Linux `sh` con `kill -0`): ve el fallo de *spawn* dentro de la app, pero añade shell y entrecomillado y el fallo de su propio lanzamiento sigue siendo invisible |
| D8 | AppImage: se prepara `.<nombre>.update.part` en la MISMA carpeta (mismo sistema de archivos), modo del original, `sync_all`, re-verificado; aplicar = `rename` atómico. El original nunca se toca hasta un paso atómico: no hay estado intermedio que restaurar. Se conserva el nombre de archivo (el `.desktop` de `linux_integration` apunta a él) | Copia de seguridad + escritura + restauración (lo de cargo-packager-updater: hay ventana sin archivo); archivo nuevo con nombre de versión (rompe el `.desktop`) |
| D9 | Tipo de instalación (puro, hechos inyectados): Windows con `uninstall.exe` junto a `current_exe()` → `Nsis`; Linux con `APPIMAGE` a archivo regular y carpeta escribible → `AppImage`; `current_exe()` bajo `/usr/` → `Deb` (solo aviso); resto → `Unmanaged` (solo aviso) | Registro de Windows (más código `unsafe`/crates por lo mismo) |
| D10 | E2E antes de `v0.1.0` (pregunta 1 resuelta, opción a): `#[cfg(debug_assertions)] fn test_endpoints()` lee `ORIGAMI_UPDATE_TEST_FEED` y `ORIGAMI_UPDATE_TEST_PUBKEY` (ambas o ninguna); con ellas: ese feed, SOLO esa clave, y se admite `http` a loopback (`127.0.0.1`, `localhost`, `[::1]`). En release la función no existe | Esperar a `v0.1.1` (primer E2E real con usuarios ya instalados) |
| D11 | Topes: feed 64 KiB y 10 s; paquete 128 MiB (×4 sobre los ~32 MB medidos), conexión 10 s, cuerpo 15 min | Sin tope (riesgo 4 de la propuesta) |
| D12 | CI: `sign` (etiqueta, entorno `release-signing`) y `sign-rehearsal` (dispatch, clave efímera `-W`, sin entorno ni secretos) comparten `packaging/ci/sign.sh`; `publish` sube `.sig` + `latest.json` y, antes de `--draft=false`, compara lo subido con lo local (nombres y bytes) y la forma exacta de cada `url` y de `page` (en un borrador los `browser_download_url` son provisionales, `untagged-…`: corregido en el lote 5); `publish-feed` (entorno `pages-feed`) baja lo publicado y lo verifica como la app, y solo después empuja con deploy key y `known_hosts` fijado, y se niega a BAJAR la versión del feed | Un job de firma con `environment` condicional (un nombre vacío no está documentado; la regla de etiquetas bloquearía el ensayo); acción de terceros para Pages (otro código con el secreto) |
| D13 | Enlace «Ver la versión»: campo `page` del manifiesto; se abre solo si es `https://github.com/<seg>/<seg>/releases/tag/v<version del manifiesto>` (segmentos `[A-Za-z0-9._-]`, sin `..`, sin puerto ni credenciales). El binario no nombra el repo | Lista de repos (vuelve a atar el binario al nombre) |

## Flujo

```
arranque
  └─ check_updates && !ORIGAMI_NO_UPDATE_CHECK ─ no ─> nada
        └─ hilo: transporte(feed_url, 64 KiB) ── salto: next_hop() ── fallo ─> silencio (debug!)
              └─ parse_manifest ─> decide(local, manifiesto, descartada, tipo)
                    ├─ Nothing ─> silencio
                    └─ toast: «Ver la versión»? | «No avisar de esta» | «Actualizar ahora» (Nsis|AppImage)
«Actualizar ahora»
  └─ hilo: transporte(url plataforma, 128 MiB, progreso, cancelar)
        └─ verify(bytes, sig, [principal, reserva]) ─> versión firmada == manifiesto > local
              └─ preparar: Nsis → %TEMP%\origami-patterns-update\origami-patterns-<v>-setup.exe
                           AppImage → <carpeta>/.<nombre>.update.part (modo, fsync, re-verificado)
                    └─ Nsis: ¿otra instancia? (tasklist) ─ sí ─> error «cierra las otras ventanas» + Reintentar
                    └─ handoff.prepare(plan) ─> salida para actualizar
cualquier fallo del flujo ─> toast de error con enlace; nada aplicado
```

Secuencia de la salida (proyecto abierto):

```
Plugin update     ProjectSession            project_leave_driver     Almacén (hilo)     main
  │ begin_leave(ExitForUpdate) ─>│                     │                      │              │
  │                              │ leave_step: Submit(guardar) ─────────────> │              │
  │                              │ ... Finish{ExitForUpdate} ─>│ Release{id} ─>│              │
  │                              │                     │ AppExit + ExitForUpdate (msg)        │
  │<─ Last: lee ExitForUpdate ── handoff.commit()      │                      │              │
  │                                  winit sale; World se suelta ─ Drop ─> shutdown+join ─>  │
  │                                                     (lock.json borrado, bloqueo libre)   │
  │                                                                  app.run() vuelve ─────> │
  │                                         handoff.take_committed() → re-verificar → aplicar│
  │                                         error → rfd::MessageDialog con enlace manual     │
```

La despedida falla → banner existente; «Seguir editando» cancela (no hay `commit`); «Salir sin guardar» confirma y sí instala (acción explícita).

## Manifiesto `latest.json` (compatible con cargo-packager)

```json
{
  "version": "0.2.0",
  "notes": "Origami Patterns v0.2.0",
  "pub_date": "2026-12-01T10:00:00Z",
  "page": "https://github.com/<owner>/<repo>/releases/tag/v0.2.0",
  "platforms": {
    "windows-x86_64": { "url": "https://github.com/<owner>/<repo>/releases/download/v0.2.0/<setup>.exe", "signature": "<base64 del .minisig>", "format": "nsis" },
    "linux-x86_64":   { "url": "https://github.com/<owner>/<repo>/releases/download/v0.2.0/<app>.AppImage", "signature": "<base64>", "format": "appimage" }
  }
}
```

Parser: campos desconocidos ignorados; `version` X.Y.Z (con o sin `v`) y SIN prerelease (si no, silencio); clave de plataforma `windows-x86_64`/`linux-x86_64` según `cfg!`; `url` empieza por `https://`; `signature` base64 no vacío; `format` ∈ {`nsis`, `appimage`} y coherente con el tipo de instalación. `<owner>/<repo>` sale de `github.repository` en el CI, nunca del binario. El `.deb` se firma (activo `.sig`) pero no entra en `platforms`.

## Interfaces (nuevas, en `client/src/update_check/`)

```rust
pub enum Hop { Follow(String), Final }                       // endpoints.rs, puro
pub fn next_hop(cur: &str, status: u16, location: Option<&str>, rule: TransportRule) -> Result<Hop, HopError>;
pub fn verify_package(bytes: &[u8], sig_b64: &str, keys: &[PublicKey], manifest_version: Version)
    -> Result<KeyUsed, SigError>;                             // signature.rs, puro
pub fn install_kind(facts: &InstallFacts) -> InstallKind;     // Nsis{dir} | AppImage{path} | Deb | Unmanaged
#[derive(Clone)] pub struct UpdateHandoff(Arc<Mutex<HandoffState>>); // prepare / commit / take_committed
```

`project_session.rs`: `AfterLeave::ExitForUpdate`, `Leaving::exits()` (sustituye las comparaciones `== AfterLeave::Exit`) y `#[derive(Message)] pub struct ExitForUpdate;`. `main.rs`: crea el `UpdateHandoff`, lo pasa al plugin y tras `app.run()` llama a `apply_after_exit`.

## Archivos por lote previsto

| Lote | Archivo | Acción |
|---|---|---|
| 1 Feed y transporte | `client/Cargo.toml` | Mod: `ureq = "3.3"`, `base64 = "0.22"` en la tabla nativa |
| | `update_check/endpoints.rs` | Nuevo: `UPDATE_FEED_URL`, topes, `TransportRule`, `next_hop`, regla de `page` |
| | `update_check/transport.rs` | Nuevo: ÚNICO archivo que nombra `ureq`; agente, bucle de saltos, lectura con tope/progreso/cancelar |
| | `update_check/feed.rs`, `policy.rs`, `driver.rs` | Mod: `parse_manifest`, `decide` con tipo de instalación; fuera `RELEASE_REPO`, `LATEST_RELEASE_URL`, `GITHUB_API_VERSION`, `ehttp` |
| | `client/src/toasts.rs` | Mod: `ToastAction::Update { tag, page: Option<String>, install: bool }`, estados de progreso/error, `UpdateRequest::{Install, Cancel}` |
| 2 Firma y claves | `client/Cargo.toml` | Mod: `minisign-verify = "0.3"` (nativo) |
| | `update_check/signature.rs`, `keys.rs` | Nuevos; `keys.rs` con `test_endpoints()` bajo `cfg(debug_assertions)` |
| | `update_check/testdata/` | Nuevo: par de PRUEBA sin contraseña, `carga.bin` y firmas (`version:0.2.0`, `0.3.0`, sin versión, reserva de prueba, clave ajena) + `generar.sh` (minisign 0.11) |
| | `packaging/keys/{principal,reserva}.pub` | Nuevos [U]: las públicas reales |
| 3 Instalación | `update_check/install_kind.rs`, `stage.rs` | Nuevos: detección y preparación (temp NSIS, `.part` AppImage, limpieza de restos al arrancar) |
| | `update_check/instances.rs` | Nuevo (Windows): parser puro de `tasklist /FO CSV /NH` + adaptador con `CREATE_NO_WINDOW` |
| 4 Salida | `client/src/project_session.rs` | Mod: `ExitForUpdate`, `exits()`, mensaje |
| | `update_check/handoff.rs`, `apply.rs` | Nuevos: estado compartido y aplicación post-`run` |
| | `client/src/main.rs` | Mod: handoff y `apply_after_exit` |
| 5 CI | `.github/workflows/release.yml` | Mod: `sign`, `sign-rehearsal`, `publish` (`.sig`, `latest.json`, comprobación de URLs), `publish-feed`; paso «sin `ORIGAMI_UPDATE_TEST_` en el binario» en ambos `package-*` |
| | `packaging/ci/sign.sh`, `publish-feed.sh`, `github_known_hosts` | Nuevos |
| | `client/src/packaging_guards.rs` | Mod: guardas nuevas y de 5 a 8 jobs |
| 6 Docs | `docs/adr/0016-actualizacion-desde-la-app.md` | Nuevo |
| | `docs/adr/0014-*.md`, `0015-*.md`, `openspec/changes/archive/2026-12-05-migracion-github/tasks.md` | Mod: «Superado en parte por ADR-0016»; criterio de 5.4 |

## Estrategia de pruebas (TDD estricto, `cargo test -p client update_check`)

| Capa | Qué | Cómo |
|---|---|---|
| Unitaria pura | `parse_manifest`, `next_hop` (http, puerto, `user@`, relativa, tope de saltos, loopback solo con regla de depuración), regla de `page`, `decide`, `verify_package` (válida, byte alterado, clave ajena, `version` distinta, sin `version`, reserva aceptada), `install_kind`, parser de `tasklist`, estados de `UpdateHandoff` | Tests en línea; firmas desde `testdata/` |
| Unitaria con disco | Preparar y aplicar AppImage: error al escribir el `.part` deja el original byte a byte; `rename` correcto; modo conservado (`cfg(unix)`); limpieza de restos | `tempfile` (ya en dev-deps) |
| Driver | Flujo completo con `FetchFn`/`DownloadFn` falsos: silencio en fallos, progreso, cancelar, error visible solo tras «Actualizar ahora», 0 peticiones con el ajuste apagado | Patrón `Mundo` actual de `driver.rs` |
| Bevy sin ventana | `ExitForUpdate` termina en `commit` solo en `Finish`; «Seguir editando» no compromete; sin proyecto → salida inmediata; cierre de ventana no degrada | `App` con `MinimalPlugins` y almacén en línea (patrón de `project_session.rs`) |
| Transporte | Lectura con tope sobre `Cursor`; sin red real en CI | Un test `#[ignore]` contra GitHub para ejecutar a mano |
| Guardas por mutación (`packaging_guards.rs`) | `UPDATE_FEED_URL` con su forma y en un solo archivo; 0 `api.github.com`/`VulnerablePlanet/origami-patterns`/`ehttp`/`process::exit` en `update_check`; `ureq` solo en `transport.rs`; deps nuevas solo en la tabla nativa; `ORIGAMI_UPDATE_TEST_` solo bajo `#[cfg(debug_assertions)]`; `keys.rs` incluye exactamente las dos `.pub`, distintas y ≠ clave de prueba; `release.yml`: 8 jobs, `MINISIGN_*` solo en `sign`, `PAGES_DEPLOY_KEY` solo en `publish-feed`, ambos con `environment` y condición de etiqueta, ningún `cargo` en `sign*`, `sign-rehearsal` sin secretos y solo dispatch, `publish` needs `sign` y comprueba URLs antes de publicar, `publish-feed` needs `publish`, paso del binario sin literal de prueba | Cada regla: test contra el archivo real + test que muta el texto y exige `Err` (patrón `muta_desde`) |
| CI real | Ensayo `workflow_dispatch`: `.sig` verificados con la pública efímera (`minisign -V`), `latest.json` como artefacto, 0 Releases/etiquetas/commits en Pages | Ejecutar el workflow |
| E2E manual [U] | (a) Windows: dos paquetes de depuración (`cargo packager --formats nsis -p client`, sin `--release`: perfil `debug` [C]) 0.0.1→0.0.2, feed en `http://127.0.0.1:8000`, clave de prueba; hash de proyectos, `config.json`, caché y registros antes/después; sin `lock.json`; accesos directos; SmartScreen/Smart App Control. (b) Igual con AppImage. (c) Real `v0.1.0`→`v0.1.1` | Lista de comprobación en `tasks.md` |

## Despliegue y vuelta atrás

Sin migración de datos. Orden: tareas [U] 1-5 de la propuesta (repo de Pages con `.nojekyll`, claves, entornos `release-signing` y `pages-feed` restringidos a etiquetas `v*`, deploy key, ruleset de etiquetas) ANTES del lote 2 (claves) y del primer push de etiqueta. Vuelta atrás: la de la propuesta (el feed es el interruptor remoto).

## Riesgos residuales

| Riesgo | Mitigación |
|---|---|
| Fallo al lanzar el instalador tras salir (antivirus que borra el `.exe`): la app ya cerró | Re-verificación en disco justo antes; diálogo nativo con enlace; versión instalada intacta. La spec dice «la app NO sale»: con D7 la verificación previa es la última oportunidad dentro de la app; hay que alinear el escenario |
| NSIS pasivo mata TODAS las instancias | Comprobación `tasklist` antes de salir; carrera residual si se abre otra ventana en ese segundo |
| `/NS` y el acceso del menú Inicio [?] | E2E; si desaparece, volver a `/P /R` |
| Smart App Control (Windows 11 limpio) bloquea ejecutables sin firmar aunque no tengan marca de la web [?] | E2E en máquina limpia; SignPath como salida |
| La spec de AppImage pide «copia + restaurar»; D8 lo cumple con `rename` atómico (más fuerte) | Alinear el texto del escenario |
| La spec pide «no queda ningún `.lock`»; el archivo `lock` persiste por diseño | Criterio: sin `lock.json` y bloqueo libre |
| Nombres de activos con espacios (GitHub los renombra) | `sign.sh` solo admite nombres que GitHub no cambia (hoy `origami-patterns_X.Y.Z_*`, sin espacios) y `publish` compara los nombres subidos antes de publicar (falla en borrador) |
| Relanzado del AppImage con el nombre de la versión vieja | Aceptado (D8) |

## ADR-0016 previsto

«Actualización desde la app: manifiesto firmado en GitHub Pages». Recoge D1-D13, las mediciones de este diseño, el procedimiento de dominio propio («Enforce HTTPS» antes del dominio), la custodia y rotación de claves, y supera lo que lista la propuesta (decisión 0.8 opción A de `migracion-github`, puntos 6-7 del ADR-0015, etapas 2-3 y parte de «Sin firma de código» del ADR-0014). Regla añadida: no crear un repo llamado `updates` con Pages.

## Preguntas abiertas

Ninguna bloqueante. Para la fase de tareas: alinear los tres escenarios de la spec señalados en Riesgos (fallo al lanzar, copia del AppImage, `.lock`).
