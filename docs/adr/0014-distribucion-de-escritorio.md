# ADR-0014 — Distribución de escritorio: instaladores para Windows y Linux

- **Estado:** aceptada (2026-11-24). **Superado en parte por
  [ADR-0015](0015-ci-y-releases-en-github.md)** (CI y releases pasan a GitHub: D12, la
  etapa 1 de la actualización, la mención de `.gitlab-ci.yml` en D10 y en la guarda NSIS,
  y la forma de D11). **Superado en parte por
  [ADR-0016](0016-actualizacion-desde-la-app.md)** (las etapas 2 y 3 de la estrategia
  de actualización, parte de «Sin firma de código» y la consecuencia de las herramientas del
  AppImage sin versión ni hash: ahora hay firma minisign, actualización desde la app con
  motor propio y herramientas fijadas por SHA-256). Cambio SDD `instalador-escritorio`. Es
  compatible con el [ADR-0013](0013-almacen-local-de-proyectos.md) (la carpeta de
  proyectos es de la persona usuaria, nunca de la instalación) y con el ADR-0011
  («Identidad en escritorio y web», loopback `127.0.0.1`, sin esquema URI): este
  cambio no añade cuentas, ni protocolos registrados, ni puertos.
- **Contexto:** hasta ahora el editor de escritorio se obtenía compilando el
  repositorio. Para repartirlo hacen falta instaladores, un nombre de binario
  estable, registros que sobrevivan a un cierre inesperado, asociación del archivo
  `.origami` y un modo de saber que existe una versión nueva. Las decisiones se
  apoyan en un spike medido (2026-11-23), no en suposiciones:
  - `data-target-name="client"` en `index.html` ROMPE `trunk build` («cargo artifacts
    not found for target crate»); sin atributos, Trunk ya nombra `client-<hash>.js`
    por el nombre del PAQUETE;
  - el instalador por defecto de cargo-packager 0.11.8 instala en
    `%LOCALAPPDATA%\Origami Patterns`, la MISMA carpeta donde van los registros;
    registra el comando de `.origami` con la ruta del ejecutable SIN comillas
    (`INSTDIR` tiene espacios) y su bloque «Delete app associations» sale VACÍO
    (itera `association.ext`, que no existe en el modelo de datos);
  - el binario de Linux exige `GLIBC_2.35` (`hypot`/`hypotf`): compilado en una
    imagen con glibc 2.41 no arrancaría en Ubuntu 22.04;
  - sin símbolos (`strip`) el binario baja de 136 MB a 83 MB, pero las trazas de
    pánico dejan de decir dónde.

## Decisión

El producto de escritorio se distribuye como instalador NSIS por usuario (Windows),
`.deb` y AppImage (Linux), generados con **cargo-packager 0.11.8** (versión fijada)
al empujar una etiqueta `vX.Y.Z`. Las decisiones D1–D13 del diseño quedan así:

1. **D1 — La IA se oculta sin servicio.** Con `debug_assertions` (debug y
   `--profile ci`) se conserva `http://127.0.0.1:8080/infer`. En release nativo sin
   `ORIGAMI_INFERENCE_ENDPOINT` (leída al COMPILAR con `option_env!`) no hay endpoint:
   sin botón «Generar», sin la tecla `G`, sin la línea de la ayuda y sin ninguna
   petición. La web de producción fija `/infer` y no ve diferencia. Alternativa
   descartada: una feature `ai` (añade combinaciones de compilación y cambia
   `cargo run`/`trunk serve`). Desviación respecto del diseño: la función pura lleva un
   tercer parámetro `wasm`, de modo que un build web sin variable usa `/infer`
   (antes caía a `127.0.0.1:8080`); una variable vacía o solo espacios cuenta como no
   definida. Solo se oculta «Generar»: candidatos y presets no necesitan servicio.
2. **D2 — Instalación por usuario fuera de la carpeta de datos.** NSIS con
   `installer-mode = "currentUser"` (sin UAC) en
   `%LOCALAPPDATA%\Programs\Origami Patterns`, mediante una plantilla propia. Evita
   mezclar programa y datos (los registros viven en `%LOCALAPPDATA%\Origami Patterns`)
   y sigue la convención de Windows para instalaciones por usuario.
3. **D3 — Registros a archivo.** `data_local_dir()/Origami Patterns/logs` en Windows;
   `state_dir()/Origami Patterns/logs` en Linux (cae a `data_local_dir()`). Un archivo
   por arranque (`origami-patterns-<ms>-<pid>.log`, el `pid` evita que dos instancias,
   permitidas por el ADR-0013, escriban el mismo), poda a 10 y un hook de pánico que
   escribe mensaje, ubicación y traza. Cero dependencias nuevas (solo
   `tracing-subscriber`, ya en el árbol); descartado `tracing-appender`. El release de
   Windows se enlaza como aplicación gráfica (`windows_subsystem = "windows"`), sin
   consola; si el registro no se puede abrir, la aplicación arranca igual.
4. **D4 — «Dentro de la carpeta» es canónico.** Un archivo pasado por argumento abre
   el proyecto solo si, canonicalizado, es `<raíz>/<uuid-v4>/project.origami` (padre
   hijo DIRECTO de la raíz, carpeta que `ProjectId::parse` acepta). Un prefijo de ruta
   sin canonizar falla con `..`, enlaces y mayúsculas de unidad. Si está bloqueado por
   otra instancia, se abre en solo lectura por el camino `Locked` del ADR-0013.
5. **D5 — Fuera de la carpeta se importa.** Cualquier otro archivo entra por la misma
   tubería que el arrastre y, SOLO si el lote trae un archivo y crea un proyecto, se
   abre, con el aviso «se importó una copia». No existe «abrir sin copiar» y el
   ADR-0013 da a la carpeta la propiedad de los proyectos. El origen del lote (arranque
   o arrastre) viaja con los archivos: emparejarlo por tamaño dejaba la apertura
   colgada de un arrastre posterior (error real, corregido). Desde esta decisión,
   `deliver_dropped` comprueba que existe el almacén ANTES de drenar el canal (antes
   tiraba en silencio los archivos si aún no existía, el caso normal del arranque).
6. **D6 — Licencias de terceros generadas, no versionadas.**
   `THIRD_PARTY_LICENSES.html` sale de `cargo-about` (0.8.4) en el job
   `release:licenses` con la lista cerrada de `packaging/about/about.toml`: una licencia
   fuera de la lista deja el job en rojo. Un archivo generado y versionado envejecería
   en silencio a cada `Cargo.lock`; el repositorio lo ignora (`/packaging/generated/`).
   El proyecto es Apache-2.0 (`LICENSE`, `[workspace.package]` heredado por los 10
   crates).
7. **D7 — Binario `origami-patterns`, `index.html` intacto.** `[[bin]] name =
   "origami-patterns"`; el crate sigue llamándose `client`. NO se toca
   `client/index.html` (el atributo `data-target-name` rompe Trunk, medido): los
   nombres del `dist/` web no cambian (los bytes del wasm sí). Una guarda lo vigila.
8. **D8 — Asociaciones de Windows sin robar predeterminados.** `.origami` va por
   `file-associations`; `.cp`, `.fold`, `.svg` y `.pdf` solo se registran en
   `OpenWithProgids` desde la plantilla (ProgId `OrigamiPatterns.Import`,
   `Applications\origami-patterns.exe`), porque `APP_ASSOCIATE` sobrescribe el
   predeterminado de la extensión y robaría `.pdf` y `.svg` a otros programas. La
   plantilla entrecomilla el ejecutable y desasocia de verdad (itera
   `association.extensions`; restaura el predeterminado de `.origami` solo si sigue
   siendo nuestra clase).
9. **D9 — Compilar y empaquetar son pasos distintos.** `cargo build --release -p
   client --locked` y luego `cargo packager --release --formats … -p client`, sin
   `before-packaging-command`: separa lo caro y cacheable de lo barato y el registro
   del CI dice qué falló.
10. **D10 — La etiqueta debe igualar la versión.** `update_check/version.rs` es std puro
    (sin `crate::`): el job `release:check-tag` lo compila SOLO con `rustc --test`
    (segundos, sin Bevy) y su test `la_etiqueta_de_ci_coincide` compara
    `CI_COMMIT_TAG` con `[workspace.package].version`. Si no coinciden falla antes de
    empaquetar. Descartados: `cargo test -p client` en el job (compila Bevy) y scripts
    duplicados en bash y PowerShell.
11. **D11 — `.deb` y AppImage se compilan en `ubuntu:22.04`.** No en la imagen de
    `rust` (glibc 2.41): 22.04 es el SUELO, no una elección conservadora. Funciona en
    Ubuntu 22.04+, Debian 12+ y Fedora 36+. Rust se instala con rustup-init de versión
    y SHA-256 fijados. Para compilar solo hace falta `libwayland-dev` (más `file` para
    el AppImage); `APPIMAGE_EXTRACT_AND_RUN=1` evita necesitar FUSE.
12. **D12 — Publicación en el Generic Package Registry.** Los paquetes y su `.sha256`
    se suben al registro de paquetes del proyecto y la Release se crea con `glab release
    create … --assets-links` (no la clave `release:` del YAML, que usa `release-cli`,
    deprecado en GitLab 18.0), con un `SHA256SUMS` agregado. Si la API de releases
    rechaza `CI_JOB_TOKEN`, el plan B es una variable protegida `RELEASE_TOKEN`
    (verificación pendiente hasta la primera etiqueta real).
13. **D13 — No se stripean los símbolos.** El binario ocupa 136 MB (`.deb` de 32 MB,
    AppImage de 29 MB), pero así las trazas de pánico del registro dicen dónde. No se
    crea `[profile.release]` (además `[profile.ci]` hereda de él).

### Plantilla NSIS propia

`packaging/nsis/installer.nsi` parte de la plantilla de cargo-packager 0.11.8 y
guarda una copia prístina (`installer-0.11.8.nsi`) para que subir de versión sea un
`diff` de tres vías. Cambios: `INSTDIR` en `Programs`, ejecutable entrecomillado,
«Abrir con», desasociación real y SIN el bloque que borra datos de la aplicación
(`RmDir /r`): **desinstalar nunca toca proyectos, `config.json`, caché ni registros**.
Una guarda compara la versión base del encabezado con la `--version` del packager en
`.gitlab-ci.yml`, de modo que no se puede subir una sin la otra. Hallazgo no obvio:
en Handlebars de cargo-packager `\{{x}}` es una expresión ESCAPADA (sale literal);
en rutas NSIS hay que escribir `\\{{x}}`.

### Estrategia de actualización en tres etapas

| Etapa | Qué | Estado |
|-------|-----|--------|
| 1. Aviso | Una consulta al arrancar a `GET /projects/:id/releases/permalink/latest` de gitlab.com; si la última Release es más nueva (SemVer, con prerrelease anterior a su final) sale un aviso con «Ver la versión» y «No avisar de esta» | **Implementada** |
| 2. Descarga asistida | La aplicación descarga el paquete de su plataforma, lo comprueba contra el SHA-256 publicado y lanza el instalador o sustituye el AppImage | Solo documentada: da integridad, no autenticidad |
| 3. Autoactualización | `cargo-packager-updater` con firmas minisign por artefacto y `latest.json`; clave privada en una variable protegida | Solo documentada: exige gestión de claves y, idealmente, firma de código |

Detalles de la etapa 1. La consulta es desactivable con la casilla «Avisar de
versiones nuevas» (panel «Carpeta de proyectos…», guardada en `config.json` como
`check_updates`) o con la variable `ORIGAMI_NO_UPDATE_CHECK` (cualquier valor la apaga
salvo vacío, `0` o `false`); en una primera ejecución, sin `config.json`, el aviso está
ACTIVO. Cualquier fallo (sin red, 404, JSON raro, enlace no `https://`) es silencio.
Una versión descartada no vuelve a avisar; una más nueva sí (`dismissed_update`).
El aviso es un toast de la pantalla de proyectos SIN caducidad: si la respuesta llega
con la persona ya en el editor queda pendiente y se muestra al volver a la lista; una
vez visible sigue ahí hasta que pulse «Ver la versión», «No avisar de esta» o lo cierre
(cerrar solo lo oculta en esa sesión; el siguiente arranque vuelve a avisar). Apagar la
casilla con el aviso pendiente lo retira. No existe en la web
(`cfg(not(wasm32))`). Con el repositorio privado la API contesta 404 y no hay aviso.
`AppSettings` solo añade campos con `serde(default)` (`SETTINGS_SCHEMA` sigue en 1) y
`commit_settings` ahora lee antes de escribir: al cambiar de carpeta perdía los
ajustes nuevos (error real, hallado con un test).

## Sin firma de código (por ahora)

Los instaladores NO llevan firma Authenticode: **Windows SmartScreen avisará** al
ejecutar el `.exe` («Windows protegió su PC»; hay que elegir «Más información» y
«Ejecutar de todas formas»). Es un coste conocido: un certificado de firma implica
gestión de claves y un coste recurrente que hoy no se justifican. La integridad de la
descarga se comprueba con el `.sha256` de cada paquete o con `SHA256SUMS`; eso protege
de una descarga corrupta, no de un publicador falso. Revisar al llegar a las etapas 2 y 3.

## Alternativas descartadas

El diseño las descartó sin documentar el motivo de cada una; aquí solo se deja
constancia de que se consideraron y no se eligieron: **cargo-dist**, **cargo-wix**
(MSI) y **NSIS escrito a mano**, frente a cargo-packager (un solo configurador para
NSIS, `.deb` y AppImage). Con motivo documentado: **`tracing-appender`** (dependencia
nueva para lo que resuelve una rotación pura, D3) y **la IA tras una feature de Cargo**
(D1).

## Consecuencias

- Un `git push` de una etiqueta `vX.Y.Z` produce `.exe`, `.deb` y `.AppImage` con sus
  sumas y una Release, sin pasos manuales; el empaquetado de Windows corre en un
  runner shell del PC del autor (etiqueta `windows`, Protected, etiquetas `v*`
  protegidas): ejecuta código en esa máquina, por eso solo toma jobs de ramas o
  etiquetas protegidas.
- El ensayo `RELEASE_DRY_RUN=1` (pipeline manual sobre una rama protegida) SOLO
  empaqueta (`release:licenses`, `package:windows`, `package:linux`): no corre pruebas,
  no sube al registro ni crea Release, y deja los paquetes como artefactos.
- Se mantiene una bifurcación de la plantilla NSIS, vigilada por una guarda de versión.
- El `.deb` declara a mano las librerías que se cargan por `dlopen` (X11 y xkbcommon de
  winit, Vulkan o EGL de wgpu), invisibles a `ldd`; el AppImage confía en el sistema
  anfitrión para ellas. Las herramientas del AppImage (`linuxdeploy`, `appimagetool`,
  el runtime) se descargan sin versión ni hash fijados: riesgo de reproducibilidad
  documentado.
- El icono es PROVISIONAL (`packaging/icons/make-icon.ps1`); falta el definitivo.
- La ventana de Linux corre por X11 (en una sesión Wayland, vía XWayland): `winit/x11`
  llega por `bevy_egui`; Wayland nativo queda fuera de alcance.
- Con el repositorio privado el aviso de versión y las descargas públicas no funcionan;
  la visibilidad es decisión del autor tras revisar el informe de secretos.
- Verificaciones manuales pendientes (instalar y desinstalar en Windows real, AppImage
  y `.deb` en un Ubuntu 22.04 limpio, primera Release real) se listan en
  `openspec/changes/archive/2026-12-05-instalador-escritorio/apply-progress.md`.
