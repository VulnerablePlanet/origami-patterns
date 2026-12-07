# Exploración: actualización automática del editor de escritorio

Cambio `actualizacion-automatica` · fase `sdd-explore` · 2026-11-24 · rama `feat/actualizacion-automatica` (desde `origin/staging` 3c47d0e).

Convención: **[V]** = verificado en una fuente citada (URL abajo); **[M]** = medido en este repo; **[?]** = no verificado, hay que probarlo.

## 1. Resumen

El cambio `instalador-escritorio` dejó la **etapa 1** (aviso con enlace, descarga a mano). Las etapas 2 y 3 del ADR-0014 (descarga asistida y autoactualización con firma) están solo documentadas. Esta exploración decide cómo cerrarlas.

Conclusiones, en una línea cada una:

1. **El motor de actualización debe ser independiente del host.** Si la app lee un `latest.json` propio (formato compatible con `cargo-packager-updater`) desde UNA URL constante, elegir GitLab público, GitHub público o espejo solo cambia esa constante y el CI. Hoy la app está acoplada a la API de Releases de GitLab (`feed.rs`, `LATEST_RELEASE_URL`, `RELEASE_HOST`); eso es lo que hay que desacoplar.
2. **UX recomendada: mixto (c)**. Aviso persistente (ya existe) + botón «Actualizar ahora» que descarga, verifica la firma e instala SOLO cuando el usuario lo pide. Nada de instalar en silencio. El interruptor `check_updates` y `ORIGAMI_NO_UPDATE_CHECK` siguen mandando.
3. **Motor recomendado: módulo propio fino** sobre lo que ya hay (`ehttp` + `minisign-verify` 0.3 + lógica de instalación propia), usando el **formato de manifiesto y de firma de cargo-packager** (el packager ya firma con minisign). Alternativa seria: `cargo-packager-updater` 0.2.3. Su coste: arrastra `reqwest` + hyper + tokio al cliente (medido: hoy NO están en el árbol del `client`) y llama a `std::process::exit(0)` tras lanzar el instalador, saltándose el cierre ordenado de la app (bloqueos de proyecto, ADR-0013).
4. **Seguridad**: firma minisign por artefacto (clave privada en variable protegida del CI, solo en etiquetas protegidas `v*`), clave pública compilada en el binario, **dos claves públicas embebidas (activa + reserva offline)** para poder rotar sin dejar a nadie atrás, solo versiones estrictamente mayores, host inicial fijo. Authenticode NO es necesaria para que el actualizador funcione; solo afecta a SmartScreen en la instalación inicial.
5. **Linux**: el AppImage se autorreemplaza; el `.deb` NO (lo gestiona apt): solo aviso con enlace. Un repositorio apt propio no compensa ahora (el registro Debian de GitLab es experimental y «no apto para producción» [V]).
6. **Host**: lo recomendable es no decidirlo dentro de este cambio. Quedarse en GitLab público funciona con el runner local sin gastar cuota; GitHub público da runners alojados gratuitos de Windows y Linux (quita la dependencia del PC del usuario) pero obliga a portar todo el CI.
7. **Migración**: no hay ninguna release publicada, así que **la primera release ya debe traer el actualizador y la clave pública**. Añadir o cambiar la clave después deja a los usuarios ya instalados sin camino automático.

## 2. Estado actual (leído del código)

| Pieza | Dónde | Qué hace hoy |
|---|---|---|
| Versión | `client/src/update_check/version.rs` (std puro, 218 líneas) | `Version::parse`, `is_newer`, prerelease < final, ignora `v`. También lo compila `release:check-tag` con `rustc --test` sin Bevy: **no puede usar `crate::`**. |
| Política | `policy.rs` | `should_check(enabled, env)`, `decide(local, fetched, dismissed) -> Notice`. Puro. |
| Feed | `feed.rs` | `parse_latest_release` lee `tag_name`, `_links.self`, `upcoming_release` de la API de Releases de GitLab. Rechaza URL no `https://`. |
| Driver | `driver.rs` (677 líneas) | `ehttp` 0.7.1 (ureq 3.3.0 en nativo), una consulta por arranque, `FetchFn`/`OpenFn` inyectables, `RELEASE_HOST = "gitlab.com"` (solo se abre un enlace a ese host exacto, sin userinfo ni puerto). Toast sin caducidad con «Ver la versión» / «No avisar de esta». |
| Ajustes | `project-store/src/settings.rs` | `check_updates` (por defecto activo) y `dismissed_update`, ambos con `serde(default)`. |
| Empaquetado | `client/Cargo.toml [package.metadata.packager]` | cargo-packager 0.11.8; NSIS `currentUser` con plantilla propia (`packaging/nsis/installer.nsi`, basada en la 0.11.8); `.deb` y AppImage. |
| CI release | `.gitlab-ci.yml` | `release:check-tag` → `release:licenses` → `package:windows` (runner shell local, etiqueta `windows`, Protected) / `package:linux` (`ubuntu:22.04`) → `release:publish` (Generic Package Registry + `glab release create`). |

Hallazgos relevantes **[M]**:

- La plantilla NSIS ya entiende `/P` (pasivo, salta páginas, `SetAutoClose`) y `/R` (relanzar la app al terminar) y mata la app en ejecución con `nsis_tauri_utils::FindProcess` (`installer.nsi` líneas ~368-372, 431-465, 546-575). Eso es exactamente lo que `cargo-packager-updater` invoca en modo Passive. **Lo que falta es probarlo en un Windows real con instalación por usuario** (reinstalar encima, conservar `INSTDIR`, sin tocar datos).
- El árbol de dependencias del `client` (1383 líneas de `cargo tree -e normal`, objetivo `x86_64-pc-windows-msvc`) **no contiene `hyper`, `tokio` ni `reqwest`**; el único cliente HTTP es `ureq` vía `ehttp`. `rustls 0.23` con `ring` ya está en el `Cargo.lock`.
- `minisign-verify` no está en el `Cargo.lock`.
- Los paquetes miden ~30 MB (`.deb` 32 MB, AppImage 29 MB, ADR-0014 D13): cabe en memoria para verificar antes de escribir.
- No hay ninguna Release publicada y el repo es privado: la consulta anónima da 404.

## 3. Opciones de actualización automática

| Opción | Versión / mantenimiento | Plataformas y formatos | Cómo reemplaza en Windows | Dependencias nuevas | Encaje con este repo |
|---|---|---|---|---|---|
| **`cargo-packager-updater`** | 0.2.3, publicada 2025-07-21 (10 versiones desde 2023; la última de `cargo-packager` es 0.11.8, 2025-11-27). 93 664 descargas totales [V] | Windows (`nsis`, `wix`), macOS (`app`), Linux (`appimage`). **`.deb` no existe** en `UpdateFormat` [V] | Escribe el `.exe` NSIS a un temporal y lo lanza con PowerShell `Start-Process` y `/P /R` (Passive, por defecto) o `/S /R` (Quiet); **`std::process::exit(0)`** inmediatamente después; si el spawn falla hace `expect` (pánico) [V, código fuente] | `reqwest` (0.12 en la 0.2.3 publicada; 0.13 en `main`) con `blocking`+`stream`, `rustls` 0.23, `minisign-verify`, `tempfile`, `time`, `url`, `dirs` 5.0 (el repo tiene `dirs` 7.0.0) [V]. **Trae hyper/tokio al cliente** [M] | Mismo ecosistema que el packager que ya usamos: manifiesto y firma ya definidos. Mal encaje: segundo cliente HTTP, `exit(0)` sin cierre ordenado, descarga completa en memoria, sin ancla en nuestro `RELEASE_HOST`. |
| **Módulo propio fino** (recomendada) | `ehttp` 0.7.1 (ya), `minisign-verify` 0.3.0 (2026-09-25; 24 M descargas; MIT; «sin dependencias externas» según su descripción [V], confirmar con `cargo tree` al añadirla [?]) | Windows NSIS, Linux AppImage; `.deb` solo aviso | Lanzar el instalador con `/P /R` desde nuestro código y salir por `AppExit` (cierre ordenado) | Una (`minisign-verify`) | Reutiliza `version.rs`, `policy.rs`, driver y ajustes. Hay que escribir y probar la lógica de instalación (≈ lo que ya hace la librería, pero con costuras inyectables para TDD). |
| **`self_update`** | 1.3.3 (2026-10-27), 13,7 M descargas, muy activo [V] | Binarios dentro de `.zip`/`.tar.gz`; backends GitHub, GitLab, Gitea, S3, `manifest.json`; **no** instala `.exe` NSIS ni `.msi` ni `.deb` (hay que delegar en `dpkg`/`msiexec`) [V] | `self_replace` (sustituye el ejecutable en marcha) | `reqwest` por defecto (o `ureq` como alternativa), firma `zipsign` solo para `.zip`/`.tar.gz`, SHA-256 opcional | **No encaja**: nuestro producto es un instalador NSIS (asociaciones de archivo, «Abrir con», desinstalador, ADR-0014 D2/D8) y un AppImage; reemplazar solo el binario se salta todo eso y dejaría el registro de Windows desactualizado. |
| **Velopack** | crate `velopack` 1.2.161 estable (2026-09-29) [V]; en uso real | Windows, macOS, Linux (AppImage); deltas | `Update.exe` reemplaza el directorio `current`; Setup.exe instala en **`%LocalAppData%\{packId}`** [V] | Crate pequeño, pero el empaquetado exige la CLI `vpk` y el **SDK de .NET 8** [V] | **Descartada**: sustituye todo el pipeline de empaquetado (cargo-packager, plantilla NSIS, `.deb`), y su carpeta de instalación es la MISMA donde viven los registros, que el ADR-0014 D2 separó a propósito. Desinstalación y conservación de datos sin documentar en lo leído. Es la opción con mejores deltas, pero reabre las 13 decisiones del ADR. |
| **AppImageUpdate** (zsync) | herramienta externa del ecosistema AppImage [V] | Solo AppImage | — | Binario externo + `appimagetool -u` | Solo cubre Linux AppImage y exige embeber información de actualización; alternativa menor al autorreemplazo, con deltas. No la usaría solo por esto. |
| Seguir solo con aviso (estado actual) | — | — | descarga manual | ninguna | Es el suelo: sigue siendo el comportamiento del `.deb` y el fallback ante cualquier fallo. |

Detalles verificados de `cargo-packager-updater` **[V, código fuente `crates/updater/src/lib.rs`]**:

- Manifiesto: `204` sin cuerpo = no hay actualización; `200` con JSON `{version, url, signature, format, notes?, pub_date?}` o `platforms: {"windows-x86_64": {url, signature, format}, "linux-x86_64": {...}}`. Placeholders `{{current_version}}`, `{{target}}`, `{{arch}}` en el endpoint.
- Firma: minisign; `signature` es el contenido del `.sig`; se verifica sobre el búfer completo ANTES de instalar; además exige en el *trusted comment* firmado `timestamp` y `version`, y la versión firmada debe coincidir con la del manifiesto (sin `v`). Esto impide servir un artefacto viejo firmado bajo una versión nueva.
- Antidowngrade: por defecto instala solo `release.version > current`; `version_comparator` permite sustituirlo (y uno que devuelva `true` siempre lo desactiva).
- AppImage: ruta `$APPIMAGE` o `current_exe()`; exige mismo dispositivo; renombra a copia de seguridad, escribe el nuevo, copia permisos, y **restaura la copia si la escritura falla**.
- Descarga: redirecciones máximas 5; rechaza https→http; `Accept: application/octet-stream`.
- Firma en el packager: `cargo packager --private-key … --password …` o variables `CARGO_PACKAGER_SIGN_PRIVATE_KEY` y `CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD`; `cargo packager signer generate [--path] [--password] [--ci]` genera el par (con `--ci` y sin contraseña genera la clave **sin contraseña**) [V, código fuente `crates/packager/src/cli`].

## 4. Modelos de UX

| Modelo | Qué hace | Ventajas | Inconvenientes |
|---|---|---|---|
| (a) Aviso + «Actualizar ahora» | Descarga, verifica e instala cuando el usuario pulsa | Control total; encaja con «ajustes desactivables»; el usuario decide el momento (puede tener un proyecto sin guardar) | Un clic más; quien ignora el aviso queda atrás |
| (b) Silenciosa en segundo plano | Descarga y aplica sola | Parque homogéneo | Reinicio sorpresa o instalar al cerrar con riesgo de pérdida de trabajo; en Windows el instalador mata la app si sigue abierta (`CheckIfAppIsRunning`); más superficie de ataque si la firma falla; choca con la costumbre de «avisar, no actuar» del producto |
| **(c) Mixto (recomendado)** | (a) por defecto; la descarga puede empezar antes (precarga) y el botón pasa a «Reiniciar para actualizar» | Instalación casi instantánea al pulsar; el usuario sigue mandando | Más estados de UI (comprobando, descargando con progreso, listo, error); precargar gasta datos sin permiso expreso: recomiendo NO precargar en la primera versión, solo descargar al pulsar |

Recomendación: **(c) en su forma mínima = (a)**: botón «Actualizar ahora» en el aviso existente, con progreso, verificación y reinicio. Un ajuste futuro «instalar automáticamente» queda fuera de alcance. Reglas heredadas que siguen: ningún fallo impide arrancar; cualquier fallo de descarga, firma o instalación deja la versión actual intacta y ofrece el enlace manual; web no compila nada de esto.

Condición de seguridad de datos: la app debe **cerrar ordenadamente (liberar bloqueos de proyecto, ADR-0013) ANTES de que el instalador empiece a sustituir archivos**, y las ediciones sin guardar deben respetar el flujo normal de cierre. Por eso conviene lanzar el instalador y salir por `AppExit`, no por `process::exit`.

## 5. Seguridad

| Tema | Decisión propuesta | Detalle |
|---|---|---|
| Autenticidad | Minisign por artefacto, `signature` en `latest.json` | Clave pública en el binario (constante). Clave privada solo en variable de CI **protegida y enmascarada**, disponible solo en etiquetas protegidas `v*` (ya están protegidas para el runner Windows). |
| Integridad | La firma cubre el archivo completo; además `SHA256SUMS` ya se publica | La firma minisign basta; el SHA-256 queda para quien descarga a mano. |
| Transporte | HTTPS; URL inicial constante; el host se fija en el CÓDIGO | Las redirecciones son legítimas (GitLab redirige al registro de paquetes; GitHub a `release-assets.githubusercontent.com`), así que la restricción de host aplica a la URL **inicial**, la autenticidad la da la firma, y se rechaza https→http. |
| Downgrade | Solo `remota > actual` con `is_newer` existente; versión firmada = versión del manifiesto | Un manifiesto congelado (ataque de congelación) no se detecta; aceptable en esta escala. |
| Fuga de la clave privada | Mitigación: **dos claves públicas embebidas** (activa y reserva guardada offline) | Si se filtra la activa, se publica una versión firmada con la reserva que deja de confiar en la activa. Solo con UNA clave embebida, rotar exige que los usuarios reinstalen a mano. Un atacante con la clave necesita ADEMÁS controlar el canal de distribución para aprovecharla. |
| Contraseña de la clave | La clave con contraseña, guardada en otra variable protegida | `signer generate --ci` sin contraseña genera una clave **sin** contraseña [V]: no usar ese modo para la clave real. |
| Ejecución de código ajeno | Runner Windows local solo con ramas/etiquetas protegidas | Si el repo pasa a ser público, el runner shell en el PC del usuario es un riesgo (código de forks). Con GitLab público hay que mantener `Protected` y no permitir pipelines de forks en ese runner; con GitHub se evita usando runners alojados. |

### Firma de código Authenticode (Windows)

- **No es necesaria para que el actualizador funcione**: la verificación es minisign, independiente. Solo afecta a SmartScreen y al reconocimiento del editor.
- Una descarga que hace la propia app (sin navegador) normalmente no lleva la marca «Mark of the Web» que dispara SmartScreen, así que **las actualizaciones automáticas probablemente no mostrarían el aviso** aunque el instalador no esté firmado **[?]** (hay que medirlo en una máquina limpia). La primera instalación, descargada en navegador, SÍ lo mostraría.
- Opciones: **Artifact Signing de Azure** (antes Trusted Signing): hay validación de identidad para **desarrolladores individuales, pero «deben estar en Estados Unidos o Canadá»**, exige una **suscripción de Azure de pago** (no gratuita ni de prueba), tiene niveles Basic (5 000 firmas/mes) y Premium (100 000), no emite certificados EV, y la reputación de SmartScreen se acumula con el tiempo [V]. **El precio no se pudo leer (la página mostró «$-»): [?]**. Certificado OV tradicional de una AC: no verificado aquí [?].
- `cargo-packager` ya soporta firma Authenticode en la config de Windows (`certificate_thumbprint`, `digest_algorithm`, `timestamp_url`, `tsp`, `sign_command`) [V, `config/mod.rs`]: añadirla después no exige rediseño.

## 6. Linux

| Formato | Autoactualizable | Propuesta |
|---|---|---|
| AppImage | Sí: reemplazo del propio archivo (`$APPIMAGE`), con copia de seguridad y vuelta atrás | Autoactualización con «Actualizar ahora». Detección: variable `APPIMAGE` presente y apuntando a un archivo escribible. Sin permisos de escritura → aviso con enlace. |
| `.deb` | No: lo gestiona apt/dpkg | **Solo aviso con enlace** y texto «descarga el `.deb` e instálalo con tu gestor». Detección: ejecutable bajo `/usr/` y sin `APPIMAGE`. |
| Cargo run / desarrollo | — | Sin botón (ni aviso en depuración, ya cubierto por `ORIGAMI_NO_UPDATE_CHECK`). |

Repositorio apt propio, dos vías:

1. **Registro Debian de GitLab**: es un **experimento tras bandera de característica, «no apto para producción» y con «vulnerabilidades de seguridad conocidas»** [V]. Descartado.
2. **Repositorio estático** (reprepro/aptly) publicado en GitLab Pages o GitHub Pages, con su propia clave GPG: viable pero añade un job de CI, otra clave que custodiar y soporte de `apt` para quien lo use. Coste medio-alto para un único paquete; mérito solo si hay base de usuarios Debian/Ubuntu que lo pida.

Recomendación: **solo aviso para el `.deb` ahora**; reabrir el repositorio apt si hay demanda.

Alternativa de menor interés para AppImage: AppImageUpdate con `zsync` (deltas; requiere `appimagetool -u`, un binario externo más en una cadena donde ya se descargan herramientas sin versión ni hash fijados, riesgo anotado en el ADR-0014).

## 7. Hosting del manifiesto y los binarios

### Resumen de los tres escenarios

| | A. GitLab público | B. GitHub público | C. GitLab primario + espejo a GitHub |
|---|---|---|---|
| URL estable del manifiesto | `https://gitlab.com/recyclators/origami-patterns/-/releases/permalink/latest/downloads/latest.json` (requiere subir `latest.json` como enlace de la Release con `filepath: "/latest.json"`) [V] | `https://github.com/<org>/<repo>/releases/latest/download/latest.json` [V] | La de A |
| Binarios | Generic Package Registry (ya implementado) + enlaces de la Release | Activos de la Release | Los de A |
| CI | `.gitlab-ci.yml` actual + 1 job nuevo | Reescritura completa a GitHub Actions | `.gitlab-ci.yml` + configuración del espejo |
| Runner de Windows | PC del usuario (sin registrar aún) | `windows-latest` alojado, gratis en repos públicos [V] | PC del usuario |
| Coste de CI | Runner local: sin minutos. Compartidos de gitlab.com: **400 min/mes** en Free [V]; Windows alojado de GitLab es **beta** y no admite `image` [V]; programa GitLab for Open Source: coste 0,5 por minuto en proyectos públicos del programa [V], cuota concreta no verificada [?] | Runners estándar alojados **gratis** en repos públicos (los «larger runners» sí se cobran) [V] | Igual que A |
| Autenticación para publicar | `CI_JOB_TOKEN` o `RELEASE_TOKEN` (el riesgo P7 de la exploración anterior sigue sin verificar [?]) | `GITHUB_TOKEN` del propio workflow | Igual que A |

### A. GitLab público

- Hacer público el repo: la consulta anónima pasa de 404 a respuesta; el registro de paquetes es descargable sin credenciales si el proyecto y el registro son públicos **[?]** (la doc solo dice que las Releases privadas requieren token [V]).
- Cambios en CI: añadir `release:manifest` (después de `package:*`, antes de `release:publish`): genera `latest.json` con las firmas `.sig` de cada plataforma, lo sube al Package Registry y `release:publish` lo enlaza con `filepath`. Los jobs `package:*` reciben la variable de firma y producen `.sig`. `RELEASE_DRY_RUN` debe poder correr sin la clave (omitir la firma o usar una clave de ensayo).
- Cambios en `driver.rs`: `LATEST_RELEASE_URL` → URL del permalink; `RELEASE_HOST` se mantiene `gitlab.com`.
- Riesgo: el permalink redirige al registro de paquetes; hay que comprobar que `ureq` 3 (vía `ehttp`) sigue la redirección con `Accept: application/json` **[?]**.

### B. GitHub público

- `releases/latest/download/<asset>` es la forma documentada [V]; «latest» excluye borradores y prelanzamientos (comportamiento conocido, la página citada no lo define [?]).
- Ventajas: cuenta gratis con runners de Windows y Linux alojados para repos públicos; se elimina el runner shell en un PC personal y su riesgo con código de forks; `GITHUB_TOKEN` simplifica publicar; comunidad e issues donde está el código abierto.
- Costes: **portar todo el CI** (hoy hay 9 jobs de verificación, lints, wasm, y los de release, más `.gitlab-ci.yml` de 492 líneas) a `.github/workflows/`; el ADR-0014 D9/D11/D12 cambian; `ubuntu-22.04` hospedado entra en deprecación (retirada en abril de 2027 según un blog, **sin confirmar en el changelog oficial** [?]); la solución es `container: ubuntu:22.04` sobre un runner reciente, que además conserva el suelo de glibc 2.35. `windows-latest` ya migró a VS 2026 (junio de 2026) [V]. Historial de MR, runner local, variables y ADR-0011 (login, Zitadel) están ligados a GitLab.
- Cambios en `driver.rs`: URL del manifiesto y `RELEASE_HOST` (GitHub redirige las descargas a otro host, de modo que la lista de hosts permitidos para ABRIR enlaces debe incluir solo `github.com`; la descarga sigue la redirección y se valida por firma).

### C. GitLab primario + espejo push a GitHub

- Código en ambos; releases y manifiesto siguen en GitLab. La app no cambia respecto a A.
- Coste: casi nulo; beneficio: visibilidad. Los issues, PR y estrellas se dividirían, y si alguien contribuye en GitHub no hay CI allí [?: el espejo push en el plan Free no se verificó].

### Lo que NO cambia entre escenarios

`latest.json` (formato), verificación minisign, `version.rs`, `policy.rs`, ajustes, UI, lógica de instalación. **Cambia solo** una constante de URL, la lista de hosts, y los jobs de CI. Por eso recomiendo implementar el motor sin esperar la decisión de host, y dejar el CI en un lote aparte.

## 8. Impacto en el código existente

Se reutiliza:

- `version.rs` (sin tocar; sigue std puro para `release:check-tag`).
- `policy.rs`: `should_check`, `decide`; `Notice::NewVersion` pasa a llevar lo que el aviso necesita (versión, URL de la página, y si hay instalación automática disponible).
- Ajustes `check_updates` y `dismissed_update`; ningún campo nuevo es imprescindible (con el modelo (a) no hace falta «instalar automáticamente»).
- `FetchFn`/`OpenFn`, el patrón de hilo + canal y el toast sin caducidad.

Cambia o se añade (solo `cfg(not(target_arch = "wasm32"))`):

| Pieza | Cambio |
|---|---|
| `feed.rs` | Nuevo parser de `latest.json` (`version`, `platforms[<os>-<arch>] {url, signature, format}`, `notes`, `pub_date`); el parser de la API de GitLab se elimina o se deja detrás de una constante si se quiere fallback. |
| `driver.rs` | URL constante nueva; consulta con `ehttp`; nuevas solicitudes de UI (`UpdateRequest::InstallNow`); estados de descarga/verificación/instalación. |
| Módulos nuevos (propuesta) | `install_kind` (Nsis/AppImage/Deb/Dev; puro, por entorno y ruta), `signature` (envoltorio de `minisign-verify` con dos claves públicas), `download` (`ehttp`, con tope de tamaño y de tiempo), `apply_windows` (lanzar instalador `/P /R` y salir por `AppExit`), `apply_appimage` (reemplazo con vuelta atrás, con el sistema de archivos inyectado). |
| `toasts.rs` | Botón «Actualizar ahora», progreso, «Reiniciar», error con enlace manual. |
| `client/Cargo.toml` | `minisign-verify` (nativo); `[package.metadata.packager]` sin cambios. |
| `.gitlab-ci.yml`, `packaging/ci/*` | Firma en `package:*`, job del manifiesto, variables protegidas, ensayo sin clave. |
| `installer.nsi` | Probablemente nada; **verificar** `/P /R` en reinstalación sobre instalación existente. |
| ADR | Un ADR nuevo (0015) que supera «etapas 2 y 3» del ADR-0014 y fija formato, claves y UX. |

Pruebas que habría que añadir (Strict TDD, lógica pura primero):

1. Parser de manifiesto: campos mínimos, ignora campos extra, plataforma ausente, `https` obligatorio, URL con userinfo/puerto/host ajeno.
2. Selección de plataforma y formato por `target_os`/`target_arch` y por `install_kind`.
3. Política de versiones: igual, menor, mayor, prerelease, manifiesto con versión distinta de la firmada, `dismissed_update`.
4. Firma con un par de claves **de prueba** versionado en `tests/`: firma válida, byte alterado, clave equivocada, versión firmada ≠ manifiesto, doble clave (activa y reserva).
5. `install_kind`: `APPIMAGE` definido, `/usr/bin`, ejecutable de Cargo, directorio sin permiso de escritura.
6. `apply_appimage` con directorio temporal: éxito, fallo a mitad (restaura la copia), distinto dispositivo, permisos.
7. Reglas duras: con `check_updates=false` o `ORIGAMI_NO_UPDATE_CHECK` no hay ninguna petición; ningún fallo impide arrancar; la web no compila el módulo (guarda `cfg`).
8. Guardas de `.gitlab-ci.yml`: la clave privada solo en jobs de etiqueta protegida, la clave pública embebida coincide con la esperada, versión de cargo-packager sincronizada.
9. Manuales **[M]**: instalar y actualizar en Windows real, actualizar un AppImage real, SmartScreen con descarga hecha por la app, rotación a la clave de reserva.

## 9. Migración de usuarios

- **No hay usuarios con la versión «solo aviso»**: no existe ninguna Release publicada. La primera etiqueta ya debe salir con el actualizador, la clave pública (activa + reserva) y el manifiesto.
- Si en cambio se publicara una primera versión solo con aviso, esos usuarios actualizarían a mano UNA vez (el aviso ya les lleva a la página); es el coste real de no hacerlo ahora, y es bajo, pero la clave pública tendría que estar en esa versión igualmente.
- Orden obligatorio antes de la primera etiqueta: generar el par de claves, guardar la privada y su contraseña como variables protegidas, guardar la copia de la reserva offline, e incrustar ambas públicas.
- Plan de recuperación si el actualizador falla: el aviso con enlace manual sigue existiendo (ya implementado), que es el comportamiento del `.deb`.

## 10. Recomendación

1. **Motor propio fino compatible con el formato de cargo-packager**, no `cargo-packager-updater` directamente. Razón principal: cerrar la app por `AppExit` y no meter reqwest/hyper/tokio en un cliente que hoy no los tiene. Coste: más código propio a probar. Alternativa si se prefiere menos código: usar la librería en un hilo y asumir `exit(0)` y la pila HTTP extra.
2. **UX mixto, en su versión mínima**: «Actualizar ahora» a petición, `.deb` solo aviso.
3. **Dos claves públicas embebidas**, firma en el CI con variable protegida, primera Release ya con actualizador.
4. **Authenticode: no ahora.** Revisar tras medir el SmartScreen con descargas hechas por la app y conocer el país de residencia (el programa de firma de Azure para individuos solo cubre EE. UU. y Canadá).
5. **Host: separar la decisión.** Implementar el motor contra una URL constante; decidir A/B/C en paralelo. Si hay que apostar: **A (GitLab público)** ahora porque no obliga a portar 492 líneas de CI ni a perder el historial de ADR/MR, y el runner local no gasta cuota; **B** es la mejor opción si la prioridad es comunidad de código abierto y quitar el runner del PC personal, a cambio de una migración completa del CI.

Tradeoffs principales:

| Decisión | Gana | Pierde |
|---|---|---|
| Módulo propio vs `cargo-packager-updater` | Árbol de dependencias pequeño, cierre ordenado, host fijo en código | Código de instalación propio que probar |
| «Actualizar ahora» a petición vs silencioso | Cero sorpresas, sin pérdida de trabajo | Parte del parque se queda atrás |
| `.deb` solo aviso | Sin repositorio ni clave GPG extra | Usuarios `.deb` actualizan a mano |
| Sin Authenticode | Sin coste ni custodia de certificado | SmartScreen en la primera instalación |
| Dos claves embebidas | Rotación posible tras una fuga | Custodiar una clave offline |

## 11. Riesgos

1. **Instalador NSIS en pasivo sobre una instalación existente** sin probar: puede reinstalar mal asociaciones o pedir interacción (la plantilla es una bifurcación de la 0.11.8).
2. **Clave privada**: pérdida (no se puede firmar más: sin reserva, hay que reinstalar a mano) o fuga (sin reserva, no hay recuperación automática).
3. **Cierre ordenado antes de instalar**: si el instalador mata la app con un bloqueo de proyecto vivo se deja un `.lock` huérfano; hay que cerrar primero.
4. **SmartScreen** en la primera instalación (sin firma); además el efecto sobre la actualización hecha por la app no está medido.
5. **Redirecciones del host**: GitLab (permalink → paquete) y GitHub (activos → `release-assets.githubusercontent.com`) redirigen; la restricción de host debe aplicar solo a la URL inicial, y hay que probar que `ehttp`/`ureq` las sigue.
6. **Runner Windows aún sin registrar** y repo privado: la primera etiqueta real destapará los riesgos P7 (`CI_JOB_TOKEN` en la API de Releases) y los pendientes de verificación manual del cambio anterior.
7. **Repo público con runner local**: ejecutar código de forks en el PC del usuario si no se mantiene `Protected` y se bloquean los pipelines de forks.
8. **Portar a GitHub** (escenario B) reabre ADR-0014 D9/D11/D12 y la guarda de `.gitlab-ci.yml`.
9. **Datos de terceros no verificados**: precio de Artifact Signing, cuota exacta del programa GitLab for Open Source, deprecación de `ubuntu-22.04` en GitHub, soporte de espejo push en el plan Free de GitLab.
10. **Descarga en memoria**: ~30 MB hoy; poner un tope para que un servidor malicioso no agote la memoria.

## 12. Preguntas abiertas para el usuario

1. **Host**: ¿te quedas en GitLab público (A), te mueves a GitHub (B) o espejo (C)? El motor no depende de ello, pero el CI sí.
2. **UX**: ¿te vale «Actualizar ahora» a petición, sin instalación silenciosa, y `.deb` solo con aviso?
3. **Motor**: ¿aceptas el módulo propio fino (más código nuestro) frente a `cargo-packager-updater` (menos código, pero reqwest/tokio y `exit(0)`)?
4. **Claves**: ¿quién genera y custodia la clave minisign y su copia de reserva offline? ¿Aceptas dos claves públicas embebidas desde la primera release?
5. **Firma Authenticode**: ¿en qué país resides (Artifact Signing para individuos solo en EE. UU. y Canadá) y hay presupuesto? Si no, ¿te vale SmartScreen en la primera instalación?
6. **Primera release**: ¿confirmas que sale ya con el actualizador (no hay versión previa publicada)? ¿Hace falta un canal de prelanzamientos?
7. **Runner de Windows**: ¿se registra antes de la primera etiqueta, o se prueba primero el ensayo `RELEASE_DRY_RUN`?

## 13. Fuentes consultadas

- cargo-packager-updater: <https://docs.rs/cargo-packager-updater/latest/cargo_packager_updater/>, <https://crates.io/api/v1/crates/cargo-packager-updater>, <https://github.com/crabnebula-dev/cargo-packager/blob/main/crates/updater/src/lib.rs>, `crates/updater/Cargo.toml` y `README.md` (mismo repositorio), releases en <https://api.github.com/repos/crabnebula-dev/cargo-packager/releases>
- cargo-packager (firma y CLI): `crates/packager/src/cli/mod.rs`, `cli/signer/generate.rs`, `config/mod.rs` (mismo repositorio); context7 `/crabnebula-dev/cargo-packager`
- minisign-verify: <https://crates.io/api/v1/crates/minisign-verify>
- self_update: <https://crates.io/api/v1/crates/self_update>, <https://raw.githubusercontent.com/jaemk/self_update/master/README.md>
- Velopack: <https://crates.io/api/v1/crates/velopack>, <https://docs.velopack.io/>, <https://docs.velopack.io/getting-started/rust>, <https://docs.velopack.io/reference/cli/content/vpk-linux>, <https://docs.velopack.io/packaging/installer>
- AppImageUpdate: <https://docs.appimage.org/packaging-guide/optional/updates.html>
- Registro Debian de GitLab: <https://docs.gitlab.com/user/packages/debian_repository/>
- Minutos de CI de GitLab: <https://docs.gitlab.com/ci/pipelines/compute_minutes/>; runners Windows: <https://docs.gitlab.com/ci/runners/hosted_runners/windows/>
- Enlaces permanentes de Releases de GitLab: <https://docs.gitlab.com/user/project/releases/release_fields/>
- GitHub: <https://docs.github.com/en/billing/concepts/product-billing/github-actions>, <https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases>; imágenes de runners: <https://github.blog/changelog/2026-05-14-github-actions-upcoming-image-migrations>
- Artifact Signing: <https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart>, <https://learn.microsoft.com/en-us/azure/artifact-signing/faq>, <https://azure.microsoft.com/pricing/details/artifact-signing/>
- Repo (medido): `client/src/update_check/*.rs`, `client/Cargo.toml`, `packaging/nsis/installer.nsi`, `.gitlab-ci.yml`, `docs/adr/0014-distribucion-de-escritorio.md`, `openspec/changes/archive/2026-12-05-instalador-escritorio/specs/{update-notice,release-pipeline}/spec.md`, `cargo tree -p client -e normal` (sin compilar).

## Listo para propuesta

Sí. Antes de `sdd-propose`, el orquestador debería obtener del usuario al menos las respuestas 1 a 4 (host, UX, motor, claves); las 5 a 7 pueden esperar a la fase de diseño.
