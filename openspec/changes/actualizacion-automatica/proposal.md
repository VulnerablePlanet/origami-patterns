# Propuesta: actualización desde la app con manifiesto firmado en GitHub Pages

Cambio `actualizacion-automatica` · fase `sdd-propose` · 2026-11-29 · rama `feat/actualizacion-automatica` · base: `exploration.md` (mismo directorio; sus §7 «Hosting» y la recomendación 5 quedan OBSOLETAS: la migración a GitHub ya está hecha, ver `openspec/changes/archive/2026-12-05-migracion-github/` y ADR-0015).

Convención: **[V]** verificado en una fuente citada al final; **[M]** medido en este repo o con `curl`/`gh` el 2026-11-29; **[?]** no verificado, se mide en diseño o en aplicación.

## Intención

Hoy la app solo AVISA (etapa 1): consulta `api.github.com/repos/VulnerablePlanet/origami-patterns/releases/latest` y ofrece un enlace. Este cambio la lleva a **actualizarse a petición**: «Actualizar ahora» descarga el paquete de su plataforma, verifica su firma minisign, cierra la app de forma ordenada y reinstala. Y, de paso, cumple la condición que la decisión 0.8 de `migracion-github` dejó escrita: **antes de `v0.1.0` la app debe dejar de estar atada a `api.github.com` y al nombre del repositorio**.

Por qué ahora, y no después: no hay ninguna Release publicada [M, `gh release list` vacío]. La primera instalación que salga sin actualizador, o con la clave equivocada, solo se puede corregir con una reinstalación a mano. Por eso este cambio va **ANTES del lote 5 (`v0.1.0`) de `migracion-github`** (decisión 1 del usuario).

## Decisiones del usuario (2026-11-29), vinculantes

| # | Decisión |
|---|---|
| 1 | Este cambio va ANTES de `v0.1.0`: la primera Release ya sale con el actualizador y las claves públicas. |
| 2 | El feed se sirve desde **GitHub Pages en `vulnerableplanet.github.io`** (gratis), para no atar la app a `api.github.com` ni al nombre del repo. Un dominio propio futuro (que alojaría también la app web) debe poder llegar sin romper instalaciones. |
| 3 | UX: «Actualizar ahora» a petición, NUNCA silencioso. NSIS y AppImage se actualizan desde la app; el `.deb` solo avisa (se actualiza con apt/dpkg). |
| 4 | Motor: módulo propio fino (`ehttp` + `minisign-verify`), formato de manifiesto compatible con cargo-packager, cierre por `AppExit`. NO `cargo-packager-updater`. |
| 5 | Dos claves minisign custodiadas por el usuario: principal (secreto de Actions, firma en `release.yml`) y reserva offline; las DOS públicas embebidas desde la primera Release. |
| 6 | Authenticode fuera de alcance (residencia en Colombia; Artifact Signing de Azure para particulares solo cubre EE. UU./Canadá [V, exploración §5]). Se acepta SmartScreen en la primera instalación. |

## Alcance

### Dentro
- **Sitio de Pages** del feed (recomendación abajo) y un job nuevo de `release.yml` que publica en él el manifiesto, DESPUÉS de `publish`.
- **Firma** minisign de los tres paquetes en `release.yml`, en un job aparte que no compila, con la clave principal como secreto de entorno.
- **Manifiesto** `latest.json` en formato cargo-packager (`version`, `notes`, `pub_date`, `platforms.{windows-x86_64,linux-x86_64}.{url,signature,format}`), generado por el CI y subido también como activo de la Release (registro auditable).
- **App** (`client`, solo `cfg(not(target_arch = "wasm32"))`): consulta al manifiesto en lugar de la API de GitHub; botón «Actualizar ahora»; descarga con tope; verificación con dos claves públicas; detección del tipo de instalación (NSIS, AppImage, `.deb`, desarrollo); instalación por plataforma; cierre ordenado por la despedida de sesión existente (`begin_leave` → `AppExit`).
- **Guardas** en `client/src/packaging_guards.rs` para los invariantes nuevos del workflow y de las claves.
- **ADR-0016** y deltas de spec.

### Fuera
- Authenticode (decisión 6). Alternativa futura verificada: **SignPath Foundation** firma gratis proyectos de código abierto [V]; condiciones: licencia OSI sin doble licencia comercial en todos los componentes, proyecto mantenido y YA publicado, build automatizado verificable desde el código, aprobación manual de cada firma, MFA para todo el equipo y una política de firma publicada en la web del proyecto; no indica restricción por país, y el editor que figura en el certificado es SignPath Foundation, no el proyecto [V]. Se reevalúa tras `v0.1.0`.
- Instalación silenciosa, precarga en segundo plano, ajuste «instalar automáticamente», canal de prelanzamientos, deltas.
- Repositorio apt propio (el `.deb` sigue con aviso; exploración §6).
- Comprar o configurar el dominio propio (solo se deja el camino preparado).
- La app web (ADR-0011, otro repo) y su despliegue.
- macOS (no hay paquete hoy).

## Dónde vive el sitio de Pages: recomendación

| | (a) Repo de usuario `VulnerablePlanet/VulnerablePlanet.github.io` | (b) Pages del propio `origami-patterns` (Actions) |
|---|---|---|
| URL del feed | `https://vulnerableplanet.github.io/updates/origami-patterns/latest.json` | `https://vulnerableplanet.github.io/origami-patterns/latest.json` |
| ¿Atada al nombre del repo? | **No**: la ruta la elegimos nosotros | **Sí**: renombrar el repo rompe la URL grabada en los binarios |
| Sitios por repo / cuenta | Usa el ÚNICO sitio de usuario de la cuenta («máximo un sitio de Pages por cuenta» para el de usuario) [V] | Usa el ÚNICO sitio de `origami-patterns` («máximo uno por repositorio») [V]; si un día ese repo quiere publicar la demo wasm, choca con el feed |
| App web (ADR-0011, otro repo) | Compatible: el sitio raíz puede alojar la web estática (wasm sin login) o la web vive en su propio repo (`/<repo-web>/` o subdominio propio) | Compatible solo si la web nunca quiere Pages en este repo |
| Credencial de publicación | `release.yml` empuja a OTRO repo: necesita una deploy key de escritura del repo de Pages (el `GITHUB_TOKEN` no escribe en otros repos) | `GITHUB_TOKEN` con `pages: write` + `id-token: write`; sin credencial extra |
| Historial del feed | Cada manifiesto es un commit en el repo de Pages: auditable y revertible con `git revert` | Despliegue por artefacto, sin historial en git |
| Dominio propio futuro | Al ponerlo en el sitio de usuario, lo heredan también los sitios de proyecto de la cuenta (se puede sobrescribir por repo) [V] | Igual |

**Recomendación: (a), repo de usuario.** Es lo único que cumple el objetivo de la decisión 2: que la URL grabada en el binario no dependa del nombre del repo del proyecto. Deja libre el sitio de Pages de `origami-patterns` y encaja con una futura web estática. Su coste es una credencial más: una **deploy key** de escritura limitada a ESE repo (mismo razonamiento que la alternativa B de D-espejo en `migracion-github`: no caduca, no está atada a una persona y alcanza a un solo repo), guardada como secreto de un entorno restringido a etiquetas. Detalles [M]: `VulnerablePlanet` es una cuenta de tipo `User` y el repo `VulnerablePlanet.github.io` aún no existe.

Por qué la ruta `/updates/origami-patterns/` y no `/origami-patterns/`: un sitio de proyecto de la cuenta se sirve en `/<repo>/`. Si `origami-patterns` activara Pages algún día, se solaparía con esa ruta del sitio de usuario (qué gana no lo documenta GitHub en lo leído [?]). Se evita con un prefijo que no es un repo; la regla «no crear un repo llamado `updates` con Pages» queda en el ADR.

## Enfoque

### 1. Sustituir la consulta a la API, no convivir con ella

**Decisión: sustituir.** `LATEST_RELEASE_URL` (API de GitHub), `GITHUB_API_VERSION` y `parse_latest_release` desaparecen. En su lugar queda `UPDATE_FEED_URL` (Pages) y un parser del manifiesto.

| Opción | Gana | Pierde |
|---|---|---|
| **Sustituir** (elegida) | Una fuente de verdad. Ningún `api.github.com` ni nombre de repo en el binario. Sin el límite de 60 peticiones/hora anónimas de la API. El aviso y la actualización leen lo MISMO | Si Pages cae, no hay aviso (silencio, igual que hoy con la API caída) |
| Convivir (API como reserva) | Aviso aunque Pages caiga | Mantiene justo la atadura que la decisión 0.8 quería quitar. Dos fuentes que pueden discrepar (Release publicada y feed aún sin publicar). Doble petición por arranque |

No hay instalaciones que dependan de la API (no hay Releases), así que sustituir no deja a nadie atrás. Esto supera los puntos 6 y 7 del ADR-0015.

### 2. Constantes únicas de host (patrón de `migracion-github`)

En `driver.rs` (o un módulo `endpoints`), y en ningún otro sitio:

- `UPDATE_FEED_URL = "https://vulnerableplanet.github.io/updates/origami-patterns/latest.json"`, la única URL de red grabada en el binario. Un test fija su forma (`https`, sin puerto ni credenciales).
- Lo demás SE DERIVA: el host inicial permitido sale de `UPDATE_FEED_URL`. Los hosts de descarga y de enlace se validan con una regla (punto 4), no con listas sueltas.
- `RELEASE_REPO` deja de estar en la app. El `repository` de `Cargo.toml` y el `homepage` del packager siguen vigilados por su guarda, contra una constante del propio test, no del binario.

### 3. Flujo

```
arranque ─> (check_updates && !ORIGAMI_NO_UPDATE_CHECK) ─> GET UPDATE_FEED_URL (ehttp, hilo, timeout)
        ─> parse manifiesto ─> decide(local, remota, dismissed) ─> toast
toast: «Ver la versión» | «No avisar de esta» | «Actualizar ahora» (solo NSIS y AppImage)
«Actualizar ahora» ─> GET platforms[<os>-<arch>].url (tope de tamaño) ─> minisign con clave principal O reserva,
        y versión del comentario firmado == versión del manifiesto > versión local
        ─> escribir en temporal ─> despedida de sesión (guardar y liberar el .lock, ADR-0013)
        ─> NSIS: AppExit y después `setup.exe /P /NS /R`  |  AppImage: `.part` en la misma carpeta + `rename` atómico tras AppExit (relanzar)
cualquier fallo ─> versión actual intacta + enlace manual
```

- **Cierre ordenado**: el instalador se lanza cuando la despedida de la sesión ya guardó y liberó el bloqueo, no antes. Hoy esa despedida existe (`project_session.rs`: `begin_leave(AfterLeave::Exit)` → `AppExit::Success`) [M]. Se añade un destino «salir para actualizar» o un paso equivalente; el diseño decide cuál. Nunca `std::process::exit`.
- **NSIS**: modo pasivo `/P` (ventana de progreso, sin preguntas) y `/R` (relanzar). La plantilla ya los entiende y mata la app si sigue viva [M, exploración §2]. Por eso salimos ANTES.
- **AppImage**: solo si `APPIMAGE` apunta a un archivo escribible. Si no, aviso con enlace.
- **`.deb`** y ejecución de desarrollo: sin botón; el `.deb` muestra «descarga el `.deb` e instálalo con tu gestor».
- **Datos**: actualizar NUNCA borra proyectos, `config.json`, caché ni registros. Viven fuera de la carpeta de instalación (ADR-0014 D2) y la plantilla NSIS no tiene `RmDir /r` de datos (ADR-0014). Hay que COMPROBARLO en la reinstalación pasiva encima de una instalación existente (riesgo 1).

### 4. Redirecciones y dominio propio futuro

Medido el 2026-11-29 [M] con `curl` sobre sitios reales de Pages (la documentación oficial NO describe esta redirección: ni «About custom domains» ni «Managing a custom domain» ni «Troubleshooting» la mencionan [V]):

| Medida | Resultado |
|---|---|
| `https://<usuario>.github.io/x.json` con dominio propio configurado | **301** al dominio propio, **conservando la ruta** (`/some/path/latest.json` → `…/some/path/latest.json`) |
| Dominio propio servido por Pages con «Enforce HTTPS» (`parkr` → `www.parkermoore.de`) | 301 **directo a `https://`** |
| Dominio propio sin «Enforce HTTPS» (`defunkt` → `defunkt.io`, `Server: GitHub.com`) | 301 a **`http://`** |
| Cabecera de caché de Pages | `Cache-Control: max-age=600` (hasta 10 min de feed viejo) |
| Recurso inexistente | 404 |

Consecuencias, que la propuesta fija como regla de la app:

1. **La lista de hosts se aplica a la URL INICIAL** (`UPDATE_FEED_URL`, constante). La app sigue redirecciones con un tope (p. ej. 5) y **valida cada destino con su propia regla**: `https`, sin credenciales ni puerto. Un salto a `http://` se RECHAZA, y eso es silencio, no error.
2. Con esa regla, el paso a dominio propio no rompe instalaciones siempre que **«Enforce HTTPS» esté activo ANTES de poner el dominio en el sitio**. GitHub tarda hasta 24 h en ofrecer esa opción [V]; mientras no esté, la redirección iría a `http://` y las apps instaladas solo verían silencio, nunca un manifiesto por texto plano. El procedimiento va al ADR-0016 como paso [U] futuro.
3. La autenticidad NO depende del transporte: la da la firma minisign de cada paquete. Un manifiesto manipulado puede, como mucho, callar o señalar una versión legítima ya firmada. Quien sirva el feed no puede colar un binario.
4. **Descargas**: el `url` de cada plataforma viene del manifiesto (hoy, activos de la Release en `github.com/.../releases/download/...`, que redirigen a otro host de GitHub [V, exploración §5]). Se exige `https` en la URL inicial y en cada salto, y la firma decide. La lista concreta de hosts de descarga (si la hay) la fija el diseño. Requisito: no grabar el nombre del repo en el binario y no romper el paso a dominio propio.
5. **Enlace «Ver la versión»**: el manifiesto puede llevar un campo extra (p. ej. `page`). El parser ignora campos desconocidos, así que el formato sigue siendo compatible con cargo-packager. Se abre solo si pasa la regla de enlaces (https, host exacto permitido, sin credenciales, puerto ni `..`). El diseño fija la regla. Sin enlace válido, el aviso sigue, pero sin ese botón.
6. Si `ehttp` (`ureq` 3 debajo) sigue redirecciones, cuántas, y si deja validar cada salto o rechazar `https`→`http`, está sin medir [?]. Si no lo permite, el diseño sigue las redirecciones a mano (una petición por salto) o elige otra opción. Lo que no puede cambiar es la regla.

### 5. Pipeline de release

```
check-tag ┐
licenses ─┼─> package-windows ─┐
          └─> package-linux ───┴─> sign ─> publish ─> publish-feed
```

- **`sign`** (nuevo): solo con `push` de etiqueta, `environment` con regla de despliegue para etiquetas `v*`. **No compila**: descarga los paquetes, los firma (la herramienta la elige el diseño: CLI de minisign, `rsign2` o el firmador de cargo-packager [?]) con un comentario firmado que incluya `version` y `timestamp`, y genera `latest.json`. Por qué aparte: los jobs `package-*` ejecutan `build.rs` de dependencias de terceros; ahí la clave en una variable de entorno podría exfiltrarse.
- **`publish`**: sube también los `.sig` y `latest.json` a la Release, con el mismo orden de ahora (borrador → subir → publicar).
- **`publish-feed`** (nuevo): `needs: publish`. Empuja `latest.json` al repo de Pages con la deploy key (entorno restringido a etiquetas), con un commit por versión. Va el ÚLTIMO: el feed nunca apunta a activos que aún no existen. Si falla, la Release ya está y el feed sigue en la versión anterior; un `rerun --failed` lo repara.
- **Ensayo** (`workflow_dispatch`): firma con una clave EFÍMERA generada en el propio job. Así se ejercitan la firma y el manifiesto, pero el resultado no lo acepta ninguna app. Lo deja todo como artefacto y NUNCA publica ni toca Pages, igual que hoy.

### 6. Claves

- Dos pares minisign con contraseña, generados por el usuario en su máquina (nunca con un modo sin contraseña: exploración §5).
- **Principal**: secreto `MINISIGN_SECRET_KEY` + `MINISIGN_PASSWORD` en el entorno de firma. **Reserva**: offline, en dos soportes.
- Las dos públicas, versionadas en el repo (p. ej. `packaging/keys/*.pub`) y embebidas en el binario. Una guarda comprueba que lo embebido coincide con lo versionado.
- **Rotación tras fuga** de la principal: se publica una versión firmada con la reserva que embebe una pareja nueva y deja de confiar en la filtrada. **Pérdida** de la principal: igual, con la reserva. Perder AMBAS exige reinstalar a mano: de ahí la custodia separada.

## Capacidades afectadas

Las bases de `update-notice` y `release-pipeline` siguen en cambios SIN archivar (`instalador-escritorio`, con deltas de `migracion-github`). Los deltas de este cambio se escriben sobre el estado que deja `migracion-github`, y este cambio se archiva DESPUÉS de C.1 y C.2 de `migracion-github`.

### Nueva
- **`auto-update`**: «Actualizar ahora» a petición; manifiesto y selección de plataforma; descarga con tope de tamaño y tiempo; verificación minisign con dos claves y versión firmada igual a la del manifiesto; solo versiones estrictamente mayores; tipos de instalación y qué ofrece cada uno; cierre ordenado antes de instalar; AppImage con vuelta atrás; regla de redirecciones; datos intactos; ningún fallo impide arrancar ni deja la versión actual rota; nada de esto compila en wasm.

### Modificadas
- **`update-notice`**: «origen del feed» pasa al manifiesto de Pages (MODIFIED). «Solo releases publicadas y estables» se reformula (el feed solo publica estables; una versión con prerelease en el manifiesto no avisa). «Enlaces del repo permitidos» pasa a la regla de enlaces sin nombre de repo. «Silencio sin red o con error» añade 404 de Pages, redirección a `http` y salto no permitido. **«Aviso sin acción automática» se MODIFICA**: hoy dice «NEVER descargar ni instalar»; pasa a «nunca SIN una acción explícita del usuario».
- **`release-pipeline`**: nuevos requisitos de firma (job sin compilación, entorno restringido a etiquetas), manifiesto como activo, `publish-feed` tras `publish`, y ensayo con clave efímera que no publica ni toca Pages. Se modifica «sin rastro de GitLab ni runner propio» en lo relativo a permisos: el secreto solo existe en `sign` y `publish-feed`.
- **`desktop-packaging`**: solo si el diseño cambia la plantilla NSIS (p. ej. por la reinstalación pasiva). Si no, sin delta.

## Áreas afectadas

| Área | Impacto |
|---|---|
| `client/src/update_check/{driver,feed,policy}.rs` | Modificados: URL del feed, parser de manifiesto, `Notice` con la información de instalación |
| `client/src/update_check/` módulos nuevos | `install_kind`, `signature`, `download`, `apply_windows`, `apply_appimage` (nombres a fijar en diseño), con costuras inyectables para TDD |
| `client/src/update_check/version.rs` | Sin cambios (std puro: lo compila `check-tag` suelto) |
| `client/src/toasts.rs`, `client/src/project_session.rs` | Botón, estados (descargando, verificando, error con enlace) y salida para actualizar |
| `client/src/packaging_guards.rs` | Guardas nuevas, cada una probada por mutación |
| `client/Cargo.toml` | `minisign-verify` en `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]` |
| `.github/workflows/release.yml` | Jobs `sign` y `publish-feed`; `publish` sube `.sig` y `latest.json` |
| `packaging/keys/` (nuevo), quizá `packaging/ci/` | Claves públicas; script de generación del manifiesto |
| Repo `VulnerablePlanet/VulnerablePlanet.github.io` (nuevo, fuera de este repo) | Sitio de Pages con `.nojekyll` y `updates/origami-patterns/latest.json` |
| `docs/adr/0016-…` (nuevo); ADR-0014 y ADR-0015 | Una línea «Superado en parte por ADR-0016» en cada uno |
| `openspec/changes/archive/2026-12-05-migracion-github/tasks.md` | 5.3/5.4 dicen «`releases/latest`»; tras este cambio el criterio de 5.4 es «la app lee el manifiesto de Pages» |
| `engine`, `editor-core`, `formats`, `data`, `persistence`, `ai-service`, `project-store` | Sin cambios previstos (`project-store` solo si hiciera falta un ajuste nuevo; el modelo a petición no lo exige) |

WASM: todo el módulo sigue en `cfg(not(target_arch = "wasm32"))`. El job `client-wasm-build` lo vigila.

## ADR previsto: ADR-0016

«Actualización desde la app: manifiesto firmado en GitHub Pages». Recoge las decisiones 1-6, la ubicación (a), la sustitución de la API, la regla de redirecciones y el procedimiento de dominio propio («Enforce HTTPS» antes de configurar el dominio), las claves y la rotación, y el job de firma sin compilación. **Supera**: la decisión 0.8 opción A de `migracion-github` y los puntos 6 y 7 del ADR-0015 (origen `api.github.com`, `RELEASE_REPO` en el binario); las etapas 2 y 3 del ADR-0014 (la 2, descarga verificada solo con SHA-256, se salta; la 3 se hace con motor propio, no con `cargo-packager-updater`); y, en parte, «Sin firma de código» del ADR-0014 (hay firma minisign; sigue sin haber Authenticode).

## Riesgos

| # | Riesgo | Prob. | Mitigación |
|---|---|---|---|
| 1 | **NSIS pasivo sobre una instalación existente**: reinstala mal asociaciones, pide interacción o toca datos (la plantilla es una bifurcación de la 0.11.8) | Media | Prueba manual obligatoria en un Windows real con instalación por usuario: listado con hash de proyectos, `config.json`, caché y registros antes y después |
| 2 | **Custodia de claves**: pérdida de la principal (no se puede firmar) o fuga | Baja | Reserva offline embebida; procedimiento de rotación en el ADR; perder AMBAS = reinstalación manual |
| 3 | **Redirecciones**: comportamiento github.io → dominio propio no documentado por GitHub (solo medido); `ehttp`/`ureq` sin medir | Media | Regla «host en la URL inicial, `https` en cada salto»; «Enforce HTTPS» antes del dominio; tests de la política con un `FetchFn` falso; volver a medir antes de configurar el dominio |
| 4 | **Descarga en memoria**: un servidor hostil agota la memoria | Baja | Tope de tamaño (los paquetes miden ~16-32 MB [M, ensayo de `migracion-github`]) y de tiempo; el diseño mide si `ehttp` permite cortar antes de leer el cuerpo entero [?] |
| 5 | **Cierre ordenado**: el instalador arranca con un proyecto abierto y deja un `.lock` huérfano o pierde ediciones | Media | Lanzar el instalador solo tras la despedida de sesión; test de que no queda `.lock`; nunca `process::exit` |
| 6 | **SmartScreen**: aviso en la primera instalación; efecto sobre el instalador descargado por la app sin medir [?] | Alta (1.ª instalación) | Aceptado (decisión 6); medir en máquina limpia; notas de la Release lo explican; SignPath como opción futura |
| 7 | **Pages caído o 429** (Pages puede limitar peticiones [V]) | Baja | Silencio (regla existente); descarga manual desde Releases |
| 8 | **`publish-feed` falla tras `publish`**: Release visible y feed viejo | Baja | Feed último a propósito; `rerun --failed`; el aviso sigue funcionando con la versión anterior |
| 9 | **Clave en un job que compila código de terceros** | Media si se hiciera | Job `sign` sin compilación y entorno restringido a etiquetas; guarda que lo vigila |
| 10 | **Primer E2E real solo posible con dos Releases** (`v0.1.0` → `v0.1.1`) | Alta | Ensayo con clave efímera y feed local en build de depuración (pregunta abierta 1); E2E real en `v0.1.1` |
| 11 | **Feed viejo hasta 10 min** (`max-age=600` [M]) | Cierta | Irrelevante en esta escala |
| 12 | **Congelación del manifiesto** (un atacante sirve uno viejo) | Baja | Aceptado: no puede bajar de versión ni colar binarios; solo retrasa |

## Plan de rollback

- **Antes de `v0.1.0`**: revertir los commits de la rama. `release.yml` vuelve a publicar sin firma y la app a la API (opción A del ADR-0015, con su riesgo documentado). El repo de Pages se puede borrar sin efecto.
- **Tras `v0.1.0`**: el actualizador ya está en las instalaciones y no se puede retirar de ellas. Pero el **feed es el interruptor remoto**: revertir el último commit del repo de Pages (o no publicar) deja a todas las apps en silencio o en la versión anterior. Una versión mala se arregla publicando otra mayor (no hay downgrade).
- **Fuga de clave**: rotación con la reserva (sección 6).
- **Pages inutilizable**: el aviso calla y la descarga manual desde Releases sigue disponible. Mover el feed a otro host exige una versión nueva, salvo que el host nuevo se alcance por redirección desde github.io (dominio propio).

## Tareas del usuario previsibles [U]

1. Crear el repo público `VulnerablePlanet/VulnerablePlanet.github.io` y activar Pages (desde rama, con `.nojekyll`).
2. Generar los dos pares minisign con contraseña en su máquina; guardar la reserva offline en dos soportes.
3. Crear el entorno de firma en `origami-patterns`, restringido a etiquetas `v*`, con los secretos `MINISIGN_SECRET_KEY` y `MINISIGN_PASSWORD`.
4. Crear una deploy key de escritura en el repo de Pages y guardar su parte privada como secreto del entorno (p. ej. `PAGES_DEPLOY_KEY`).
5. Ruleset de etiquetas `v*` en `origami-patterns` (quién puede crearlas): la regla del entorno depende de ellas.
6. Pruebas manuales: actualizar en un Windows real (NSIS pasivo, datos intactos, sin `.lock`), en un AppImage real, y SmartScreen con la descarga hecha por la app.

## Criterios de éxito

- [ ] `cargo test -p client update_check` verde con: parser de manifiesto (campos mínimos, extra ignorados, plataforma ausente, `https` obligatorio); política de redirecciones (salto a `http` rechazado, tope, host inicial distinto rechazado); firma con un par de PRUEBA versionado (válida, byte alterado, clave ajena, versión firmada ≠ manifiesto, clave de reserva aceptada); `install_kind`; AppImage con fallo antes del renombrado que deja el original intacto.
- [ ] `grep` del binario/código: 0 apariciones de `api.github.com` y de `RELEASE_REPO` en `client/src/update_check/` (fuera de tests).
- [ ] `check_updates=false` u `ORIGAMI_NO_UPDATE_CHECK`: 0 peticiones (test existente sigue verde).
- [ ] Ensayo de `release.yml`: `.exe`, `.deb`, AppImage, sus `.sig` y `latest.json` como artefactos; los `.sig` verifican con la pública efímera del job; 0 Releases, 0 etiquetas y 0 commits nuevos en el repo de Pages.
- [ ] Guardas nuevas, cada una probada por mutación: secreto solo en `sign`/`publish-feed`; `sign` sin `cargo build`; `publish-feed` después de `publish`; públicas embebidas = `packaging/keys/*.pub`; `UPDATE_FEED_URL` con la forma fijada.
- [ ] `v0.1.0`: `curl` a `UPDATE_FEED_URL` = 200 con `version` `0.1.0`; la app con versión menor muestra el aviso.
- [ ] Manual Windows: actualización de una versión menor a la publicada con proyectos, `config.json`, caché y registros idénticos (hash) antes y después, y sin `lock.json` huérfano (el archivo vacío `lock` persiste por diseño).
- [ ] `client-wasm-build` verde: nada del actualizador compila en wasm.

## Dependencias

- `migracion-github` lotes 1-4 cerrados (hecho); su lote 5 espera a este cambio.
- Archivado: después de C.1 (`instalador-escritorio`) y C.2 (`migracion-github`).
- Tareas [U] 1-5 antes del primer push de etiqueta.

## Preguntas abiertas

**RESUELTAS por el usuario el 2026-11-29, opción a en ambas** (detalle en `design.md`).

1. **E2E antes de `v0.1.0`** — RESUELTA: SOLO las builds de depuración (`cfg(debug_assertions)`) leen un feed y una clave pública de prueba por variable de entorno; en release ese código no existe. Diseño D10: `ORIGAMI_UPDATE_TEST_FEED` y `ORIGAMI_UPDATE_TEST_PUBKEY` (ambas o ninguna), solo esa clave, y `http` admitido únicamente a loopback. Lo prueban una guarda de código (las variables solo bajo `#[cfg(debug_assertions)]`) y un paso de `release.yml` que busca el literal en el binario empaquetado (medido: con `debug-assertions = false` el literal no llega al binario).
2. **Hosts de descarga** — RESUELTA: `https` en la URL inicial y en cada salto + firma minisign + tope de tamaño, SIN lista de hosts de descarga. La lista de hosts aplica solo a `UPDATE_FEED_URL`. Diseño D2.

## Fuentes

- GitHub Pages, límites (1 GB, 100 GB/mes de ancho de banda «blando», 429 por límite, sin uso comercial): <https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits>
- GitHub Pages, tipos de sitio (repo `<owner>.github.io`, «máximo un sitio por cuenta» y «uno por repositorio», solo estático): <https://docs.github.com/en/pages/getting-started-with-github-pages/about-github-pages>
- Dominio propio (herencia por los sitios de proyecto, sobrescritura por repo; no describe la redirección desde github.io): <https://docs.github.com/en/pages/configuring-a-custom-domain-for-your-github-pages-site/about-custom-domains-and-github-pages>, <https://docs.github.com/en/pages/configuring-a-custom-domain-for-your-github-pages-site/managing-a-custom-domain-for-your-github-pages-site> («Enforce HTTPS», hasta 24 h), <https://docs.github.com/en/pages/configuring-a-custom-domain-for-your-github-pages-site/troubleshooting-custom-domains-and-github-pages>
- Redirecciones medidas [M] (2026-11-29): `curl -w '%{redirect_url}'` sobre `sindresorhus.github.io`, `jlord.github.io`, `mojombo.github.io`, `benbalter.github.io`, `holman.github.io` (301 a `http://`; sus dominios están tras Cloudflare/Netlify), `defunkt.github.io` (301 a `http://defunkt.io`, servido por GitHub sin forzar HTTPS) y `parkr.github.io` (301 a `https://www.parkermoore.de`, servido por GitHub con HTTPS forzado).
- SignPath Foundation (gratis para OSS; condiciones; editor = SignPath Foundation): <https://signpath.org/>, <https://signpath.org/terms>
- El resto (cargo-packager-updater, minisign-verify, Artifact Signing, `.deb`): `exploration.md` §13.
