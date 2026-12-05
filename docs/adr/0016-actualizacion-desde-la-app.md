# ADR-0016 — Actualización desde la app: manifiesto firmado en GitHub Pages

- **Estado:** aceptada (2026-12-04). Cambio SDD `actualizacion-automatica`. **SUPERA EN
  PARTE** el [ADR-0014](0014-distribucion-de-escritorio.md) (etapas 2 y 3 de la estrategia
  de actualización y parte de «Sin firma de código»), el
  [ADR-0015](0015-ci-y-releases-en-github.md) (puntos 6 y 7, y el recuento de cinco jobs
  del punto 3) y la decisión 0.8, opción A, del cambio `migracion-github`. El detalle,
  punto por punto, está en «Qué supera». Es compatible con el
  ADR-0011 («Identidad en escritorio y web») y con el ADR-0013
  ([almacén local](0013-almacen-local-de-proyectos.md)): no añade cuentas, puertos ni
  protocolos registrados, y actualizar nunca toca la carpeta de proyectos.
- **Contexto:** hasta aquí la app solo AVISABA de una versión nueva: consultaba
  `api.github.com/repos/VulnerablePlanet/origami-patterns/releases/latest` y ofrecía un
  enlace. Eso dejaba grabados en el binario un host de GitHub y el nombre del repositorio
  (riesgo asumido en el ADR-0015, punto 7, con la condición de resolverlo antes de
  `v0.1.0`), y obligaba a reinstalar a mano en cada versión. No hay ninguna Release
  publicada, de modo que este es el momento barato: la primera instalación que salga sin
  actualizador, o con la clave equivocada, solo se corrige con una reinstalación manual.

## Decisiones del usuario (vinculantes)

1. El cambio va ANTES de `v0.1.0`: la primera Release ya sale con el actualizador y con
   las dos claves públicas embebidas.
2. El feed se sirve desde **GitHub Pages**, en el repositorio de usuario
   `VulnerablePlanet/VulnerablePlanet.github.io`, para no atar la app a `api.github.com`
   ni al nombre del repositorio. Un dominio propio futuro debe poder llegar sin romper
   instalaciones.
3. «Actualizar ahora» a petición, NUNCA silencioso. NSIS y AppImage se actualizan desde la
   app; el `.deb` solo avisa (se actualiza con apt o dpkg).
4. Motor propio y fino (no `cargo-packager-updater`), con formato de manifiesto
   compatible con cargo-packager y cierre por `AppExit`.
5. Dos claves minisign custodiadas por el usuario: la principal firma en `release.yml` y
   la reserva vive offline. Las DOS públicas van embebidas desde la primera Release.
6. Authenticode queda fuera de alcance (residencia en Colombia; Artifact Signing de Azure
   para particulares solo cubre EE. UU. y Canadá). Se acepta SmartScreen en la primera
   instalación. Alternativa futura verificada: SignPath Foundation (gratis para código
   abierto, con condiciones; el editor del certificado sería la fundación).
7. **`v0.1.0` sale solo con la actualización automática**, sobre lo que hoy hay en `main`.
   El resto del trabajo pendiente llegará como actualizaciones (2026-12-04).

## Decisión

Sustituir la consulta a la API de GitHub por un **manifiesto `latest.json` firmado**
servido por Pages, y llevar la app a descargar, verificar e instalar el paquete de su
plataforma. La autenticidad la da la firma minisign de cada paquete, no el transporte ni el
host: quien sirva el feed puede, como mucho, callar o señalar una versión legítima ya
firmada; no puede colar un binario. D1–D13 del diseño:

- **D1 — Transporte propio sobre `ureq` 3.3**, `max_redirects(0)` y `https_only(true)`, con
  un bucle manual de 5 saltos como máximo cuya decisión (`next_hop`) es una función pura.
  El tope de tamaño se aplica al leer, no después. Cuesta 0 crates nuevos (`ureq` ya
  estaba en el árbol). `ehttp` sigue solo para `/infer`.
- **D2 — Regla por salto:** `https`, sin credenciales, sin puerto explícito; `Location`
  absoluta o de ruta absoluta (`/…`), lo demás se rechaza. La lista de hosts se aplica
  SOLO a la URL inicial del feed (la constante). Las descargas exigen `https`, firma y tope,
  SIN lista de hosts: así no se vuelve a atar el binario a un nombre.
- **D3 — Formato de la firma:** `.sig` = base64 del texto minisign (como cargo-packager).
  El comentario firmado es `timestamp:N<TAB>file:NOMBRE<TAB>version:X.Y.Z`. La versión solo
  se lee tras un `verify` correcto y se exige que la versión firmada sea idéntica, como
  TEXTO canónico, a la del manifiesto y mayor que la instalada. Sin ello se podría servir
  un paquete viejo bajo una versión nueva.
- **D4 — Dos claves embebidas** con `include_str!` de `packaging/keys/{principal,reserva}.pub`;
  se prueba la principal y luego la reserva. Una guarda comprueba que lo embebido es lo
  versionado, que son distintas entre sí y distintas de la de prueba.
- **D5 — Un solo clic:** «Actualizar ahora» descarga y verifica en un hilo con «Cancelar»
  y, al terminar, sale para actualizar. Los errores solo se ven dentro de este flujo.
- **D6 — Salida para actualizar:** `AfterLeave::ExitForUpdate` se comporta como `Exit` en la
  despedida de sesión (guardar y liberar el bloqueo, ADR-0013) y, en `Finish`, escribe
  `AppExit::Success` y el mensaje `ExitForUpdate`. Un cierre de ventana durante la despedida
  no lo degrada. «Seguir editando» cancela; «Salir sin guardar» confirma y sí instala.
- **D7 — Aplicar en `main` tras `app.run()`**, cuando el `World` ya se soltó y con él el hilo
  del almacén. Se re-verifica en disco el archivo preparado; NSIS lanza
  `setup.exe /P /NS /R` y el AppImage hace `rename` y relanza. Un fallo muestra un diálogo
  nativo con el enlace manual y deja la versión instalada intacta. Nunca `process::exit`.
- **D8 — AppImage atómico:** se prepara `.<nombre>.update.part` en la MISMA carpeta (mismo
  sistema de archivos), con el modo del original y `sync_all`, y se aplica con un `rename`.
  El original no se toca hasta ese paso atómico, de modo que no hay estado intermedio que
  restaurar. Se conserva el nombre del archivo (el `.desktop` apunta a él).
- **D9 — Tipo de instalación,** como función pura de hechos inyectados: `uninstall.exe` junto
  al ejecutable en Windows es `Nsis`; `APPIMAGE` a un archivo regular en carpeta escribible
  es `AppImage`; un ejecutable bajo `/usr/` es `Deb` (solo aviso); lo demás, `Unmanaged`
  (solo aviso). Un ejecutable bajo `target/` también es `Unmanaged`.
- **D10 — E2E antes de `v0.1.0`:** SOLO las builds con `debug_assertions` leen
  `ORIGAMI_UPDATE_TEST_FEED` y `ORIGAMI_UPDATE_TEST_PUBKEY` (ambas o ninguna): ese feed, SOLO
  esa clave, y `http` admitido únicamente a loopback. En release esa función no existe y
  el CI lo comprueba en el binario empaquetado (ver «El binario no lleva el modo de prueba»).
- **D11 — Topes:** feed 64 KiB y 10 s; paquete 128 MiB (cuatro veces los ~32 MB medidos),
  conexión 10 s y cuerpo 15 min (total 15 min 10 s: sin él, un servidor que acepta y calla
  no tenía límite); 5 saltos.
- **D12 — CI:** `sign` y `sign-rehearsal` comparten `packaging/ci/sign.sh`; `publish` sube
  las firmas y el manifiesto y comprueba antes de publicar; `publish-feed` va el último
  (ver «Pipeline de release»).
- **D13 — Enlace «Ver la versión»:** campo `page` del manifiesto; se abre solo si es
  `https://github.com/<seg>/<seg>/releases/tag/v<versión del manifiesto>` (segmentos
  `[A-Za-z0-9._-]`, sin `..`, sin puerto ni credenciales). El binario no nombra el
  repositorio. Sin enlace válido el aviso sigue, sin ese botón.

## Manifiesto `latest.json`

Compatible con cargo-packager (el parser ignora campos desconocidos): `version`, `notes`,
`pub_date`, `page` (extra) y `platforms.{windows-x86_64,linux-x86_64}.{url,signature,format}`.
`version` es `X.Y.Z` sin prerrelease (si no, silencio); `format` es `nsis` o `appimage` y
debe cuadrar con el tipo de instalación. El `.deb` se firma (activo `.sig`) pero NO entra en
`platforms`. `<owner>/<repo>` sale de `github.repository` en el CI, nunca del binario. El
manifiesto también se sube como activo de la Release (registro auditable).

## Mediciones (2026-11-29, spike fuera del repo y contenedor `ubuntu:24.04`)

| Qué | Resultado |
|---|---|
| `ehttp` sobre `defunkt.github.io` | Sigue el 301 a `http://defunkt.io/` y devuelve 200: **baja a `http` sin avisar**. Usa `ureq::get` con `max_redirects: 10`, `https_only: false` y lee sin tope: no deja ver cada salto. Por eso D1 |
| `ureq` con `max_redirects(0)` y `https_only(true)` | Activo de Release: 302 `github.com` → 200 `release-assets…`; el 301 a `http://` se RECHAZA; un 301 conserva la ruta |
| Tope con `limit` sobre un zip de 2 058 893 B | Corta en 27 ms (lectura completa: 109 ms); no carga el cuerpo entero |
| Pages con dominio propio | 301 al dominio, **conservando la ruta**; a `https://` si tiene «Enforce HTTPS» y a **`http://`** si no. `Cache-Control: max-age=600`. Recurso inexistente: 404. La documentación de GitHub NO describe esta redirección: es solo medida |
| `minisign-verify` 0.3.0 | 0 dependencias. Verifica la firma cruda y la envuelta en base64; un byte alterado, una clave ajena o un comentario de confianza alterado (`version:9.9.9`) se rechazan: el comentario está firmado |
| `cargo-packager-updater` 0.2.3 | NO comprueba `version` del comentario firmado; esa comprobación es nuestra (un comentario con `\tversion:X` sigue siendo compatible) |
| Salir sin bloqueos | `bevy_winit` devuelve el `App` antes de que `app.run()` vuelva; el almacén (`ThreadBackend`) cierra con `Drop` y `join`, y el `Release` va antes en la cola. Al volver, `lock.json` está borrado y el bloqueo del SO soltado. El archivo vacío `lock` PERSISTE por diseño: el criterio es «sin `lock.json` y bloqueo libre» |
| NSIS pasivo sobre una instalación existente | `/P` salta las páginas, no desinstala (sobrescribe) y MATA `origami-patterns.exe` sin preguntar; sin `/NS` crea accesos directos en cada instalación. Se usa `/P /NS /R` y, antes de salir, se comprueba que no hay otra instancia. La plantilla no necesita cambios |
| `debug_assertions` | Un literal dentro de `#[cfg(debug_assertions)] fn` no aparece en el binario con `debug-assertions = false` (`grep -c` = 0) y sí con `true` (1) |
| Huella SSH de GitHub (ED25519) | `SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU`, fijada en `packaging/ci/github_known_hosts` (`StrictHostKeyChecking yes`) |

## Pipeline de release

```
check-tag ┐
licenses ─┼─> package-windows ─┐
          └─> package-linux ───┴─> sign ─> publish ─> publish-feed
                                   sign-rehearsal (solo workflow_dispatch)
```

`release.yml` pasa de cinco a ocho jobs.

- **`sign`:** solo con `push` de etiqueta, `environment: release-signing` (regla de
  despliegue para etiquetas `v*`), `contents: read`. NO compila: los jobs `package-*`
  ejecutan `build.rs` de dependencias de terceros y la clave en un entorno de ese job
  podría exfiltrarse. Comprueba los `.sha256` ANTES de firmar, firma `.exe`, `.deb` y
  `.AppImage` con la CLI `minisign` 0.11 de apt (contraseña por stdin) y verifica cada
  `.sig` con `packaging/keys/principal.pub`. Los secretos `MINISIGN_SECRET_KEY` y
  `MINISIGN_PASSWORD` solo existen en este job, cada uno en el `env` de su paso.
- **`sign-rehearsal`:** solo `workflow_dispatch`, sin `environment` ni secretos; firma con
  una clave EFÍMERA (`-W`) que ninguna app acepta. Ejercita la firma y el manifiesto sin
  publicar nada ni tocar Pages.
- **`publish`:** crea la Release como BORRADOR, sube paquetes, `.sig`, `latest.json` y
  `SHA256SUMS`, y ANTES de `--draft=false` comprueba que los activos están en estado
  `uploaded`, que sus bytes son los firmados y que `url` y `page` tienen la FORMA exacta
  de esa Release. Se comparan formas y no direcciones porque en un borrador los
  `browser_download_url` son provisionales (`untagged-<hex>`) y dejan de valer al
  publicar: compararlos habría hecho fallar TODA release. Una versión ya PUBLICADA es
  inmutable: `publish` no sube ni edita, solo compara, y una diferencia es un fallo
  (antes `--clobber` habría pisado bytes cuyas firmas ya anuncia el feed).
- **`publish-feed`:** `environment: pages-feed`, deploy key, `contents: read`, sin
  `GITHUB_TOKEN`. Antes de usar la clave baja lo YA publicado (`page`, `latest.json` y los
  dos paquetes, sin credenciales) y lo verifica como lo haría la app (`check-release.sh`).
  Solo entonces empuja a `gh-pages` un commit por versión, sin `--force`; se niega a BAJAR
  la versión del feed; la misma versión con otro contenido es un fallo y con el mismo no
  duplica; una carrera entre dos etiquetas (push rechazado) relee y vuelve a comparar, hasta
  5 intentos. Va el ÚLTIMO a propósito: el feed nunca apunta a activos que no existen.

**Reparar una ejecución:** con la Release ya publicada se usa `gh run rerun --failed`,
NUNCA «Re-run all jobs». Re-empaquetar cambiaría los bytes y las firmas de lo que el feed
anuncia, y el artefacto `signatures` solo dura 7 días (`retention-days: 7`). Si `publish-feed`
falla, la Release queda visible y el feed sigue en la versión anterior (la app avisa con
ella); `rerun --failed` lo repara. Una versión mala se arregla con otra mayor: no hay
downgrade.

### El ensayo y lo que NO cubre

`gh workflow run release.yml --ref <rama>` (sin entradas) corrió dos veces. La primera
(47456096951) falló en `package-linux` y destapó el problema de las herramientas del
AppImage (siguiente sección); la segunda (47461646684) salió en verde: `licenses`,
`package-windows`, `package-linux` y `sign-rehearsal` bien; `check-tag`, `sign`, `publish` y
`publish-feed` omitidos. Los artefactos, comprobados fuera del job, dieron: las tres sumas
SHA-256 correctas; cada `.sig` verifica con la pública efímera y lo rechazan `principal.pub`
y `reserva.pub`; y 0 Releases, las mismas etiquetas y `gh-pages` sin commits nuevos.

El ensayo NO cubre: la clave y la contraseña reales, los entornos, `publish` con el `gh`
real, la deploy key ni que Pages sirva el feed. Todo eso se ejerce por primera vez con la
primera etiqueta (`v0.1.0`). Para no llegar a ciegas: la contraseña de cada clave real se
probó firmando y verificando un archivo con la CLI (tarea 0.5), porque `sign-rehearsal` no
usa secretos; `publish` y los scripts se ejecutan en tests contra un `gh` y un `ssh` de
mentira con estado; y el CI de la etiqueta lo mide con `curl` al feed y con la comparación
byte a byte de `latest.json` (tarea C.3).

### Herramientas de empaquetado fijadas por SHA-256

`cargo-packager` 0.11.8 baja herramientas al empaquetar sin controlarlas bien, y esas
herramientas acaban DENTRO de lo que firmamos. Se fijaron las dos familias, cada una con
dos pasos en su job (`prepare` y `check`):

**AppImage** (`packaging/ci/appimage-tools.sh`; guardas en `packaging_guards/appimage_tools.rs`).
El ensayo falló porque el plugin de la etiqueta móvil `continuous`, cambiado el 2026-12-01,
lleva un `appimagetool` que rechaza un `AppRun` con modo 0744. Un `chmod` habría tapado el
síntoma y dejado sin control lo que se firma (incluido el runtime, que es el código que se
ejecuta al abrir el AppImage). Se fijó, con modo 0755 y el runtime por `LDAI_RUNTIME_FILE`:

| Archivo | Etiqueta fija | SHA-256 |
|---|---|---|
| `AppRun-x86_64` | tauri-apps/binary-releases `apprun-old` | `f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f` |
| `linuxdeploy-x86_64.AppImage` | tauri-apps/binary-releases `linuxdeploy` | `e762bea85c8eb0d4b3508d46e5c1f037f717d0f9303ae3b4aafc8b04991fa1ef` |
| `linuxdeploy-plugin-appimage.AppImage` | linuxdeploy-plugin-appimage `1-alpha-20250213-1` | `992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3` |
| `runtime-x86_64` | type2-runtime `20251108` | `2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d` |

Sin `LDAI_RUNTIME_FILE` el packager termina bien con el runtime de `continuous` y el fallo
sería invisible; por eso `check` posterior lo exige.

**NSIS** (`packaging/ci/nsis-tools.ps1`; guardas en `packaging_guards/nsis_tools.rs`). El
packager baja `NSIS-ApplicationID.zip` SIN comprobar y `nsis-3.09.zip` y
`nsis_tauri_utils.dll` solo con SHA-1; los tres van dentro del instalador firmado. Se fijaron
por SHA-256 de etiquetas fijas, montados como los monta el packager, y la carpeta `NSIS`
resultante (451 archivos) por una suma de árbol versionada. `check` exige después que en la
caché solo esté esa carpeta, intacta:

| Archivo | SHA-256 |
|---|---|
| `nsis-3.09.zip` (misma suma que el oficial de SourceForge) | `f5dc52eef1f3884230520199bac6f36b82d643d86b003ce51bd24b05c6ba7c91` |
| `NSIS-ApplicationID.zip` | `1c2772b0edfb0f96a7524734d6c8fac1fc011f26221faf88f3ed2c950f0c06c0` |
| `nsis_tauri_utils.dll` | `0eed48313a7f904d7cc1977b70000ab3f11f18cadc8e6a69b807d288ca71f9db` |
| carpeta `NSIS` (suma de árbol) | `373cc9d5dca4f9dbebab5c468543c531df75c6746c405aae70a41ef7ae8ea5ca` |

La API de GitHub no da `digest` de estos activos (son de 2022-2023): las sumas se calcularon
sobre lo descargado y se contrastaron con SHA-1 del packager y con proyectos ajenos que
fijan las mismas.

**Cuándo y cómo actualizarlas.** Nadie avisa de versiones nuevas, así que se revisan: al subir
`cargo-packager` (una guarda lo exige), ante un aviso de seguridad o una etiqueta nueva de
`type2-runtime`, y al menos antes de cada versión mayor. Se elige la última etiqueta FIJA (nunca
una móvil), se calcula el SHA-256 sobre lo descargado, se contrasta con otra fuente, y se
cambian a la vez los datos del script y los de su guarda (la guarda cae si solo cambia uno).
Para NSIS hay que recalcular además la suma de árbol. Límites conocidos: `nsis-3.09` es de
2023 y cambiarlo es cambiar el packager o su plantilla; `continuous` ya lleva un arreglo
(`8f39b89e`, carpeta de `/tmp` 0700 con `--appimage-extract-and-run`) que `20251108` no tiene
y que afecta solo a lo extraído, que aquí es público; y si un autor borra un activo el job falla
y no se publica, que es lo buscado, aunque habría que alojar una copia.

### El binario no lleva el modo de prueba

Un paso de ambos `package-*` (`packaging/ci/check-binary.sh` y `.ps1`) busca el literal
`ORIGAMI_UPDATE_TEST_` en el ejecutable de release, en ASCII y en UTF-16LE, y antes exige
encontrar las dos claves públicas embebidas: si no las ve, es que no sabe leer ese binario y
un «no hay literal» no valdría nada (control positivo). Su prueba negativa: una rama
desechable sin los tres `#[cfg(debug_assertions)]` de `keys.rs` hizo fallar el ensayo
47476488749 en ese paso, en `package-windows` y `package-linux` (`contiene
ORIGAMI_UPDATE_TEST_ en ASCII`), sin paquetes ni firma; la rama se borró después.

## Claves: custodia y rotación

- **Dos pares minisign con contraseña**, generados por el usuario en su equipo (nunca sin
  contraseña: `-W` solo existe en el ensayo). Públicas en `packaging/keys/{principal,reserva}.pub`
  (siempre LF: `.gitattributes`) y embebidas. IDs públicos: principal `AF05B142A5A6D8FB`,
  reserva `6B836BABA0B8FACB`.
- **Principal:** secreto del entorno `release-signing`, restringido a etiquetas `v*`.
  **Reserva:** offline, en dos soportes. Perder AMBAS exige reinstalar a mano, de ahí la
  custodia separada. Las copias offline y borrar las privadas del disco de trabajo son la
  tarea 0.6 del usuario, que debe estar cerrada antes de empujar `v0.1.0` (tarea 5.14).
- **Rotación tras fuga o pérdida de la principal:** se publica una versión firmada con la
  reserva que embebe una pareja nueva y deja de confiar en la afectada. Es posible porque cada
  app ya embebe las dos desde la primera Release.
- **La reserva se sustituyó el 2026-12-04:** la inicial (`B2FAB7F68D6C076D`) se descartó por
  contraseña olvidada, sin ninguna versión publicada, y la nueva es `6B836BABA0B8FACB`. Por eso
  existe la tarea 0.5: firmar y verificar un archivo con CADA clave para probar las dos
  contraseñas.
- **Hallazgo CRLF de minisign:** `minisign` 0.12 en Windows escribe los archivos de clave con
  CRLF (medido) y el secreto se subió desde allí. Un `\r` pegado al secreto de
  Actions se habría quedado dentro de la clave. `packaging/ci/lib-secreto.sh` (compartido por `sign.sh` y
  `publish-feed.sh`) lo quita, vuelca el secreto a un archivo 600 en una carpeta 700 de
  `RUNNER_TEMP`, borra la variable, apaga `set -x` y lo borra todo al salir, también con fallo o
  señal. Los datos de prueba de firmas no se versionan con claves privadas y se comparan byte a
  byte (`-text`).

## Sitio de Pages y rama `gh-pages`

El feed vive en `VulnerablePlanet/VulnerablePlanet.github.io`, servido desde la rama
**`gh-pages`** (con `.nojekyll`) en
`https://vulnerableplanet.github.io/updates/origami-patterns/latest.json`. Cada versión es un
commit que cambia solo ese archivo y conserva el resto (auditable, y revertible con
`git revert`). El repositorio de usuario se eligió, frente a Pages del propio
`origami-patterns`, porque es lo único que no ata la URL grabada en los binarios al nombre del
repositorio del proyecto y deja libre su sitio de Pages. Cuesta una credencial: una deploy key
de escritura limitada a ESE repositorio (no caduca, no depende de una persona, alcanza a uno
solo), secreto del entorno `pages-feed`.

**Regla: no crear un repositorio llamado `updates` con Pages** en la cuenta. Un sitio de proyecto
se sirve en `/<repo>/`; ese sitio se solaparía con la ruta `/updates/` del sitio de usuario, y
qué gana no lo documenta GitHub. El prefijo `/updates/` se eligió precisamente por no ser un
repositorio.

## Dominio propio futuro: procedimiento

Paso [U] futuro, NO ejecutado. La app acepta que `github.io` redirija a un dominio propio con
301 si cada salto es `https` sin puerto ni credenciales (D2); un salto a `http://` se rechaza y
es silencio, nunca un manifiesto por texto plano. Por eso:

1. **«Enforce HTTPS» activo ANTES de dar el dominio por puesto en el sitio.** GitHub tarda hasta
   24 h en ofrecer esa opción; mientras no esté, la redirección iría a `http://` y las apps
   instaladas solo verían silencio.
2. Volver a medir la redirección antes de configurar nada (solo está medida, no documentada):
   `curl -sI https://vulnerableplanet.github.io/updates/origami-patterns/latest.json` debe dar
   301 con `Location` que empiece por `https://` y conserve la ruta.
3. Comprobar que el nuevo host sirve `latest.json` con 200 y el mismo contenido.
4. Mantener el sitio de usuario sirviendo esa ruta: las instalaciones ya hechas siguen grabadas
   con la URL de `github.io`. Cambiar el host del feed sin redirección exige publicar antes una
   versión nueva.

## Qué supera

| Documento | Punto | Qué pasa |
|---|---|---|
| `migracion-github`, decisión 0.8 | Opción A: consulta directa a `api.github.com`, host y repo en constantes | **Superada.** Lo que su «plan de la opción B» pedía (feed propio antes de `v0.1.0`) se hace con Pages, sin proxy ni dominio propio todavía |
| ADR-0015 | Punto 6: etapa 1 sobre la API de GitHub (`releases/latest`, `Accept`, `X-GitHub-Api-Version`, 403 y 429, `is_allowed_release_url`) | **Superado.** La app lee el manifiesto; no queda `api.github.com` ni `RELEASE_REPO` en `update_check` (una guarda lo vigila). El enlace se valida con la regla de D13 |
| ADR-0015 | Punto 7: `RELEASE_REPO`, `LATEST_RELEASE_URL` y el riesgo de atarse a la URL de GitHub | **Superado.** La única URL grabada es `UPDATE_FEED_URL`, que no depende del repositorio |
| ADR-0015 | Punto 3: «Cinco jobs» y `publish` sin firmas | Cambia: ocho jobs y la cadena firma → publicar → feed |
| ADR-0014 | Etapa 2 (descarga asistida con SHA-256) | **Saltada:** da integridad, no autenticidad |
| ADR-0014 | Etapa 3 (`cargo-packager-updater`) | **Hecha con motor propio**, no con esa crate (D1–D13) |
| ADR-0014 | «Sin firma de código (por ahora)» | **En parte:** hay firma minisign de cada paquete; sigue sin Authenticode y SmartScreen sigue avisando |
| ADR-0014 | «Consecuencias»: herramientas del AppImage sin versión ni hash | **Superado:** fijadas por SHA-256, y las de NSIS también |

Siguen vigentes el resto del ADR-0014 (D1–D13, la plantilla NSIS, la etapa 1 como aviso) y del
ADR-0015 (GitHub como fuente única, CI, espejo de GitLab).

## Alternativas descartadas

| Alternativa | Por qué no |
|---|---|
| `ehttp` para el feed y la descarga | No controla saltos ni tope (medido) y baja a `http` sin avisar |
| `ureq` con redirección automática y `https_only` | Sin regla de puerto ni credenciales por salto |
| `reqwest` | Árbol nuevo (tokio, hyper) por lo que `ureq` ya da |
| Lista de hosts de descarga | Hay que mantenerla al pasar a dominio propio; la firma ya decide |
| `.minisig` crudo; comentario sin `version` | Rompe la compatibilidad con cargo-packager; permite servir un paquete viejo bajo versión nueva |
| `rsign2` o el firmador de `cargo packager` en el job de firma | Instalarlos compila o arrastra caché con la clave presente; el segundo firma sin `version` |
| Dos clics (descargar, luego «Reiniciar e instalar») | Se aparta del flujo aprobado; queda como mejora si el E2E lo pide |
| Reusar `Exit` «armado»; lanzar el instalador desde el `World` | Un camino que olvide desarmar instalaría en el siguiente cierre normal; carrera con el `Release` en cola y con el `KillProcess` de NSIS |
| Copia de seguridad, escritura y restauración del AppImage | Hay una ventana sin archivo; el `rename` atómico es más fuerte |
| Proceso «esperador» (PowerShell o `sh`) | Añade shell y entrecomillado y su fallo sigue siendo invisible |
| Registro de Windows para el tipo de instalación | Más código `unsafe` o crates por lo mismo |
| Pages del propio `origami-patterns` (Actions) | Ata la URL al nombre del repositorio y ocupa su único sitio |
| Un job de firma con `environment` condicional | Un nombre vacío no está documentado y la regla de etiquetas bloquearía el ensayo |
| Acción de terceros para publicar en Pages | Otro código con el secreto |
| Convivir con la API como reserva | Mantiene la atadura; dos fuentes que pueden discrepar |
| Sin tope de tamaño | Un servidor hostil agotaría la memoria |

## Consecuencias

- Un `git push` de una etiqueta `vX.Y.Z` produce `.exe`, `.deb` y `.AppImage`, sus `.sig`,
  `latest.json` y la Release, y mueve el feed, sin pasos manuales. El ensayo no publica nada.
- El feed es el interruptor remoto: revertir su último commit deja a todas las apps en la
  versión anterior o en silencio. El actualizador ya instalado no se puede retirar.
- Si Pages cae, no hay aviso (silencio, como antes con la API caída); la descarga manual desde
  Releases sigue. La caché de Pages (`max-age=600`) puede dar un feed de hasta 10 min de edad.
- Se asume SmartScreen en la primera instalación y, en Windows 11 limpio, un posible bloqueo de
  Smart App Control a ejecutables sin firmar: sin medir, es la razón para el E2E en una máquina
  limpia y para reevaluar SignPath tras `v0.1.0`.
- Un manifiesto congelado o viejo solo retrasa: no puede bajar de versión ni colar binarios.
- Un paquete firmado y publicado es inmutable; se corrige con una versión mayor.
- Fuera de este ADR y aún pendientes: las pruebas manuales de Windows y de AppImage (tareas 4.11
  y 4.12), las copias offline de las claves (0.6), la prueba del primer feed real y la de
  `v0.1.0` → `v0.1.1` con usuarios reales (C.3 y C.4).
