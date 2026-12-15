# release-pipeline Specification

## Purpose

Una etiqueta `vX.Y.Z` produce paquetes y una GitHub Release con SHA-256, mediante `.github/workflows/release.yml`. [P] puro, [G] guarda sobre los workflows, [CI] solo verificable en Actions.

## Requirements

### Requirement: etiqueta igual a versión

`tag_matches(tag, version)` MUST aceptar solo `v<version>`. `release.yml` MUST dispararse solo con etiquetas `vX.Y.Z` y su job `check-tag` MUST fallar, antes de empaquetar, si la etiqueta difiere de la versión (compilando solo `version.rs` con `rustc --test`). [P][CI]

#### Scenario: coincide
- GIVEN etiqueta `v0.2.0` y versión `0.2.0`
- WHEN se comprueba
- THEN es válida

#### Scenario: no coincide
- GIVEN etiqueta `v0.2.1` y versión `0.2.0`
- WHEN corre `release.yml`
- THEN `check-tag` falla antes de empaquetar

#### Scenario: etiqueta ajena al formato
- GIVEN etiqueta `foo`
- WHEN se evalúa
- THEN no dispara el release

### Requirement: jobs existentes intactos

`ci.yml` MUST NOT correr en etiquetas y `release.yml` MUST NOT correr en ramas ni PR (salvo `workflow_dispatch`). Los jobs de empaquetado MUST depender de `check-tag` y `licenses`; `sign`, `sign-rehearsal`, `publish` y `publish-feed` MUST encadenarse según «orden de publicación con el feed el último». [G]
(Previously: `publish` dependía directamente de `check-tag` y `licenses`)

#### Scenario: rama
- GIVEN un push o PR de rama
- WHEN se evalúan los workflows
- THEN corre `ci.yml` y ningún job de `release.yml`

#### Scenario: etiqueta
- GIVEN una etiqueta `vX.Y.Z`
- WHEN se evalúa
- THEN corren `check-tag`, `licenses`, `package-windows`, `package-linux`, `sign`, `publish` y `publish-feed` (no `sign-rehearsal`, que es solo de `workflow_dispatch`)

### Requirement: paquetes por plataforma

`package-windows` MUST correr en un runner hospedado de Windows y producir `.exe`; `package-linux` MUST correr con `container: ubuntu:22.04` (glibc 2.35, nunca `runs-on: ubuntu-22.04`) y producir `.deb` y AppImage. [G][CI]

#### Scenario: artefactos
- GIVEN una etiqueta válida
- WHEN terminan los jobs
- THEN existen `.exe`, `.deb` y `.AppImage`, cada uno con su `.sha256`

#### Scenario: suelo de glibc
- GIVEN el binario de Linux empaquetado
- WHEN se inspeccionan sus símbolos
- THEN no exige una versión de glibc mayor que 2.35 [CI]

#### Scenario: imagen del contenedor
- GIVEN `release.yml`
- WHEN se lee `package-linux`
- THEN declara `container` `ubuntu:22.04` y ningún `runs-on: ubuntu-22.04` [G]

### Requirement: licencias generadas y vigiladas

`THIRD_PARTY_LICENSES.html` MUST generarse en el job `licenses` con cargo-about 0.8.4 contra la lista de licencias aceptadas y pasarse a los jobs de paquete; una licencia no aceptada MUST hacer fallar el job. No se versiona. [CI][G]

#### Scenario: licencia no aceptada
- GIVEN una dependencia con licencia fuera de la lista
- WHEN corre cargo-about
- THEN el job falla

#### Scenario: archivo no versionado
- GIVEN el repo
- WHEN se lista el árbol
- THEN `THIRD_PARTY_LICENSES.html` está en `.gitignore` [G]

### Requirement: Release con sumas

`publish` MUST adjuntar a la GitHub Release los paquetes, un archivo `.sha256` por paquete, un `.sig` por paquete, `latest.json` (registro auditable del manifiesto) y un `SHA256SUMS` que cubre paquetes, `.sig` y `latest.json`. [T][CI]
(Previously: solo paquetes, `.sha256` y `SHA256SUMS`)

#### Scenario: sumas
- GIVEN paquetes publicados
- WHEN se descarga una suma
- THEN coincide con el paquete

#### Scenario: firmas y manifiesto como activos
- GIVEN una Release publicada
- WHEN se listan sus activos
- THEN incluyen un `.sig` por cada paquete y `latest.json`, y el `latest.json` coincide byte a byte con el publicado en el feed

### Requirement: publicación como borrador y al final

`publish` MUST crear la Release como borrador con `gh release create --draft`, subir todos los assets y SOLO entonces publicarla, de modo que `releases/latest` nunca devuelva una Release a medias. Su fallo MUST dejar la Release en borrador. [CI]

#### Scenario: publicación completa
- GIVEN los paquetes y sumas de ambas plataformas
- WHEN corre `publish`
- THEN la Release pasa a publicada con todos los assets y `releases/latest` la devuelve

#### Scenario: falla la subida
- GIVEN un asset que no se sube
- WHEN falla `publish`
- THEN la Release sigue en borrador y `releases/latest` devuelve la anterior

### Requirement: ensayo sin publicación

`release.yml` MUST admitir `workflow_dispatch` SIN entradas y MUST publicar SOLO con el push de una etiqueta `vX.Y.Z`: `publish` y `publish-feed` MUST NOT correr ni crearse ninguna Release, etiqueta o commit en Pages en un `workflow_dispatch`, valga lo que valga cualquier entrada. Lanzado a mano, MUST empaquetar, firmar con clave efímera (`sign-rehearsal`) y dejar instaladores, `.sig` y `latest.json` como artefactos. [G][CI]
(Previously: solo empaquetaba y dejaba instaladores y `.sha256`; `publish` era el único job omitido)

#### Scenario: ensayo
- GIVEN un `workflow_dispatch` sobre `staging`
- WHEN termina
- THEN existen `.exe`, `.deb`, AppImage, `.sha256`, `.sig` y `latest.json` como artefactos y `publish` y `publish-feed` figuran omitidos

#### Scenario: ensayo sobre una etiqueta
- GIVEN un `workflow_dispatch` lanzado con `--ref` de una etiqueta
- WHEN se evalúa
- THEN `sign`, `publish` y `publish-feed` no corren

#### Scenario: sin entrada dry_run
- GIVEN `release.yml`
- WHEN se leen sus disparadores
- THEN `workflow_dispatch` no declara `inputs` y `sign`, `publish` y `publish-feed` exigen evento `push` de etiqueta [G]

### Requirement: sin rastro de GitLab ni runner propio

`release.yml` y `packaging/ci/upload.*` MUST NOT referenciar `CI_JOB_TOKEN`, `RELEASE_TOKEN`, el registro genérico de paquetes ni `self-hosted`. El único permiso `contents: write` MUST estar en `publish`; los demás jobs MUST declarar `contents: read`. `publish-feed` MUST escribir al repo de Pages solo con la deploy key y MUST NOT usar `contents: write` ni `GITHUB_TOKEN` para ello. `sign`, `sign-rehearsal` y `publish-feed` MUST declarar `contents: read`. Las acciones de terceros MUST fijarse por SHA. [G]
(Previously: igual, sin los jobs `sign` ni `publish-feed`)

#### Scenario: permiso de escritura acotado
- GIVEN `release.yml`
- WHEN se leen los permisos de cada job
- THEN `contents: write` solo aparece en `publish`, y `sign`, `sign-rehearsal` y `publish-feed` declaran `contents: read` [G]

#### Scenario: restos de GitLab
- GIVEN el repo
- WHEN se buscan las cadenas prohibidas en `release.yml` y `upload.*`
- THEN no hay ninguna [G]

#### Scenario: acciones fijadas
- GIVEN las acciones usadas en `sign`, `sign-rehearsal` y `publish-feed`
- WHEN se leen sus referencias
- THEN todas están fijadas por SHA [G]

### Requirement: job de firma sin compilación

`release.yml` MUST tener 8 jobs, entre ellos `sign` y `sign-rehearsal`, que comparten `packaging/ci/sign.sh`. `sign` MUST correr solo con `push` de una etiqueta `vX.Y.Z`, con `environment` (`release-signing`) restringido por regla de despliegue a etiquetas `v*`. `sign-rehearsal` MUST correr solo con `workflow_dispatch`, sin `environment` y sin secretos. Ninguno MUST compilar (ni `cargo build`, `cargo run`, `cargo install` ni `build.rs` de terceros): solo descargan los paquetes, los firman con minisign con un comentario firmado `timestamp:N<TAB>file:NOMBRE<TAB>version:X.Y.Z` y generan `latest.json`. `sign.sh` MUST quitar `\r` al volcar el secreto a un archivo (minisign en Windows escribe CRLF), con permisos 600 y borrado al salir. Antes de firmar MUST comprobar el `.sha256` de cada paquete descargado, y después MUST verificar cada `.sig` con la clave pública VERSIONADA `packaging/keys/principal.pub` (en el ensayo, con la efímera): un secreto que no sea su pareja falla aquí y no en las apps. El artefacto de `sign` MUST contener solo los `.sig` y `latest.json`. [G][CI]

#### Scenario: firma solo con etiqueta
- GIVEN `release.yml`
- WHEN se leen las condiciones de `sign`
- THEN exige evento `push` de etiqueta y declara `environment` [G]

#### Scenario: secreto con CRLF
- GIVEN un secreto cuyo texto termina líneas en `\r\n`
- WHEN `sign.sh` lo vuelca a un archivo
- THEN el archivo no contiene `\r`, tiene permisos 600 y se borra al salir [T]

#### Scenario: sin compilar
- GIVEN los jobs `sign` y `sign-rehearsal`
- WHEN se buscan `cargo build`, `cargo run`, `cargo install` o `cargo test`
- THEN no aparece ninguno (la guarda falla si se añade uno; probada por mutación) [G]

#### Scenario: un .sig por paquete
- GIVEN los paquetes `.exe`, `.deb` y `.AppImage`
- WHEN termina `sign`
- THEN existe un `.sig` por cada uno, cuyo comentario firmado declara la versión de la etiqueta [T][CI]

#### Scenario: secreto que no es la pareja de la clave embebida
- GIVEN un `MINISIGN_SECRET_KEY` cuya pública no es `packaging/keys/principal.pub`
- WHEN corre `sign`
- THEN falla y no sube ningún artefacto [T]

#### Scenario: manifiesto generado
- GIVEN los paquetes firmados
- WHEN termina `sign`
- THEN `latest.json` declara la versión de la etiqueta y `platforms.{windows-x86_64,linux-x86_64}.{url,signature,format}` con las firmas generadas [CI]

### Requirement: secretos de firma acotados

Los secretos `MINISIGN_SECRET_KEY` y `MINISIGN_PASSWORD` MUST aparecer solo en el job `sign`, y la deploy key del repo de Pages (`PAGES_DEPLOY_KEY`) solo en `publish-feed`. Ningún job de paquete (`package-*`), `licenses`, `check-tag`, `sign-rehearsal` ni `publish` MUST referenciarlos. [G]

#### Scenario: clave de firma en un solo job
- GIVEN `release.yml`
- WHEN se busca `MINISIGN_SECRET_KEY` y `MINISIGN_PASSWORD`
- THEN solo aparecen dentro de `sign` [G]

#### Scenario: deploy key en un solo job
- GIVEN `release.yml`
- WHEN se busca `PAGES_DEPLOY_KEY`
- THEN solo aparece dentro de `publish-feed` y su `environment` está restringido a etiquetas `v*` [G]

#### Scenario: secreto en un job que compila
- GIVEN un cambio que mueve un secreto a `package-windows`
- WHEN corre la guarda
- THEN falla (probada por mutación) [G]

### Requirement: orden de publicación con el feed el último

`sign` y `sign-rehearsal` MUST depender de `package-windows` y `package-linux`; `publish` MUST depender de `sign`; `publish-feed` MUST depender de `publish` y MUST empujar `latest.json` a la rama `gh-pages` del repo de Pages (no a `main`) con un commit por versión, con la deploy key y `known_hosts` fijado. Mientras la Release es un BORRADOR, la API da direcciones provisionales (`…/untagged-<hex>/…`) que dejan de valer al publicarla: por eso la comprobación va en dos tiempos. (1) `publish` MUST comprobar, antes de `--draft=false`, que los activos en estado `uploaded` son exactamente los archivos de esta ejecución (mismos nombres y, descargándolos, mismos bytes), que cada `url` del manifiesto es exactamente `https://github.com/<owner>/<repo>/releases/download/v<version>/<nombre>` con `<nombre>` uno de esos activos, que la firma que anuncia es la de su `.sig`, y que `page` es exactamente `https://github.com/<owner>/<repo>/releases/tag/v<version>`: la app no tiene enlace de reserva. (2) `publish-feed` MUST comprobar, con la Release ya publicada y ANTES de empujar el feed, sin credenciales y con reintentos acotados, que `page` y cada `url` responden 200, que el `latest.json` publicado coincide byte a byte con el firmado y que cada paquete descargado verifica con `packaging/keys/principal.pub` (prehash, versión y nombre firmados). Una versión ya publicada es INMUTABLE: re-ejecutar `publish` MUST NOT cambiar sus activos y MUST fallar si difieren. `publish-feed` MUST negarse a BAJAR la versión del feed (comparación numérica), MUST NOT hacer nada si ya publica la misma versión con el mismo contenido y MUST fallar si es la misma versión con otro contenido o si el feed previo no se puede leer. El feed MUST publicarse el ÚLTIMO, de modo que nunca apunte a activos inexistentes. Si `publish-feed` falla, la Release ya publicada MUST permanecer y el feed seguir en la versión anterior. [G][CI]

#### Scenario: cadena de dependencias
- GIVEN `release.yml`
- WHEN se leen los `needs`
- THEN `sign` y `sign-rehearsal` necesitan ambos `package-*`, `publish` necesita `sign` y `publish-feed` necesita `publish` [G]

#### Scenario: URL del manifiesto inexistente
- GIVEN un `latest.json` con una `url` cuyo nombre no es el de un activo subido de la Release (p. ej. nombre con espacios renombrado por GitHub)
- WHEN corre `publish`
- THEN falla mientras la Release sigue en borrador [T][CI]

#### Scenario: activo publicado que no responde o no verifica
- GIVEN una Release ya publicada y una `url` (o la `page`) que no da 200, o un paquete cuyos bytes no son los firmados
- WHEN corre `publish-feed`
- THEN falla antes de usar la deploy key y el feed sigue en la versión anterior [T][CI]

#### Scenario: versión ya publicada
- GIVEN la Release `v0.2.0` publicada y una re-ejecución completa del workflow (paquetes y firmas nuevos)
- WHEN corre `publish`
- THEN falla sin tocar sus activos, y `publish-feed` no corre [T]

#### Scenario: misma versión en el feed
- GIVEN un feed en `0.2.0`
- WHEN corre `publish-feed` para `v0.2.0`
- THEN con el mismo contenido no crea ningún commit y termina bien; con otro contenido falla y no lo cambia [T]

#### Scenario: dos etiquetas a la vez
- GIVEN dos ejecuciones de etiquetas distintas que empujan el feed a la vez
- WHEN el push de una se rechaza porque la otra se adelantó
- THEN vuelve a leer la rama y a comparar, con un número acotado de intentos y sin forzar: el feed acaba en la versión mayor [T]

#### Scenario: el feed no baja de versión
- GIVEN un feed en `0.3.0` y una etiqueta `v0.2.1`
- WHEN corre `publish-feed`
- THEN se niega a empujar y el feed sigue en `0.3.0` [T][CI]

#### Scenario: feed sin activos
- GIVEN una etiqueta cuyo `publish` falla
- WHEN termina el workflow
- THEN `publish-feed` no corre y el feed sigue en la versión anterior [CI]

#### Scenario: fallo del feed
- GIVEN `publish` completado y `publish-feed` fallido
- WHEN se inspeccionan los resultados
- THEN la Release está publicada, el feed no cambió y `rerun --failed` lo repara [CI][M]

#### Scenario: un commit por versión
- GIVEN una etiqueta `v0.2.0`
- WHEN corre `publish-feed`
- THEN la rama `gh-pages` del repo de Pages recibe un commit que cambia `updates/origami-patterns/latest.json` a `0.2.0` [CI]

### Requirement: ensayo con clave efímera sin publicar

En `workflow_dispatch`, `sign-rehearsal` MUST firmar con una clave EFÍMERA sin contraseña (`-W`) generada en el propio job y dejar `.sig`, `latest.json` y su clave PÚBLICA (`efimera.pub`) como artefactos; `sign`, `publish` y `publish-feed` MUST NOT correr, ningún secreto de firma ni la deploy key MUST usarse (por eso la contraseña real solo se prueba en la primera etiqueta), y MUST NOT crearse Release, etiqueta ni commit en el repo de Pages. La clave efímera MUST NOT coincidir con ninguna clave embebida. [G][CI]

#### Scenario: ensayo
- GIVEN un `workflow_dispatch` sobre `staging`
- WHEN termina
- THEN existen `.exe`, `.deb`, AppImage, sus `.sig` y `latest.json` como artefactos, y `sign`, `publish` y `publish-feed` figuran omitidos [CI]

#### Scenario: verificación con la pública efímera
- GIVEN los artefactos del ensayo
- WHEN se verifica cada `.sig` con la clave pública efímera del job
- THEN todos verifican [CI]

#### Scenario: ninguna app lo acepta
- GIVEN la clave pública efímera
- WHEN se compara con las dos claves embebidas
- THEN no coincide con ninguna [CI]

#### Scenario: sin efectos fuera del repo
- GIVEN un `workflow_dispatch` terminado
- WHEN se cuentan Releases, etiquetas y commits nuevos en el repo de Pages
- THEN son 0 [CI]

#### Scenario: ensayo sobre una etiqueta
- GIVEN un `workflow_dispatch` lanzado con `--ref` de una etiqueta
- WHEN se evalúa
- THEN corre `sign-rehearsal` con clave efímera y `sign`, `publish` y `publish-feed` no corren [G]

### Requirement: herramientas de empaquetado fijadas

`package-linux` MUST crear el AppImage SOLO con herramientas de versión fija: antes de `cargo packager`, `packaging/ci/appimage-tools.sh prepare` MUST dejar en la caché del packager (`$XDG_CACHE_HOME` si es absoluta o `$HOME/.cache`, más `.cargo-packager/AppImage`) `AppRun`, `linuxdeploy`, el plugin de AppImage y el runtime, con modo 0755, bajados por `https` de una etiqueta que no se mueve (nunca `continuous`) y con el SHA-256 versionado en el script. Lo que no tenga esa suma MUST sustituirse o hacer fallar el paso; nunca MUST quedar donde el packager lo usaría. El `linuxdeploy` que el propio packager modifica (3 bytes a cero en la posición 8) MUST reconocerse como el mismo, y solo ese cambio. El runtime MUST pasarse al packager como archivo local (`LDAI_RUNTIME_FILE`): es el código que se ejecuta al abrir el AppImage firmado. Después de empaquetar, `appimage-tools.sh check` MUST comprobar que en la caché solo están esas cuatro y que el AppImage empieza por el runtime fijado, byte a byte salvo los 16 de `.digest_md5`. Subir la versión de cargo-packager MUST obligar a revisar el script. [G][CI]

#### Scenario: herramientas antes de empaquetar
- GIVEN `package-linux`
- WHEN se lee el orden de sus pasos
- THEN `appimage-tools.sh prepare` va antes de `cargo packager`, `check` después y antes de las sumas, y ninguno es opcional [G]

#### Scenario: versión fija
- GIVEN la tabla del script
- WHEN se leen las direcciones y las sumas
- THEN cada una es un activo de una Release con etiqueta fija y lleva un SHA-256 de 64 dígitos hexadecimales, y ni `release.yml` ni `packaging/ci/` bajan nada de `continuous` [G]

#### Scenario: suma incorrecta o descarga fallida
- GIVEN un archivo servido con otros bytes, o una descarga que falla
- WHEN corre `prepare`
- THEN termina con error nombrando la herramienta, no queda en la caché y no se anuncia ningún runtime

#### Scenario: archivo previo con otra suma
- GIVEN una caché con otra versión de una herramienta
- WHEN corre `prepare`
- THEN se sustituye por la fijada o, si no se puede bajar, desaparece y el paso falla

#### Scenario: segunda ejecución
- GIVEN un `linuxdeploy` que el packager ya modificó
- WHEN corre `prepare` otra vez
- THEN lo reconoce sin bajarlo; con cualquier otro cambio, lo sustituye

#### Scenario: runtime sin descargar
- GIVEN las herramientas preparadas y el packager sin red
- WHEN se empaqueta
- THEN el AppImage se crea y lleva el runtime fijado

#### Scenario: otro runtime
- GIVEN un AppImage creado con el runtime que el plugin baja por su cuenta
- WHEN corre `check`
- THEN el job falla y no hay paquete que firmar

`package-windows` MUST crear el instalador NSIS SOLO con herramientas de versión fija, por la misma razón: NSIS (su stub es el código que se ejecuta al abrir el instalador firmado) y los plugins `ApplicationID` y `nsis_tauri_utils` van dentro del instalador, y cargo-packager 0.11.8 baja el primero sin comprobar nada y los otros dos solo por SHA-1, y solo al bajarlos. Antes de `cargo packager`, `packaging/ci/nsis-tools.ps1 prepare` MUST dejar en la caché del packager (la carpeta conocida LocalAppData, la de `dirs::cache_dir()`, NO `%LOCALAPPDATA%`, más `.cargo-packager`) la carpeta `NSIS` montada como la monta el packager con `nsis-3.09.zip`, `NSIS-ApplicationID.zip` y `nsis_tauri_utils.dll`, bajados por `https` de las mismas direcciones de etiqueta fija y con el SHA-256 de cada uno versionado en el script; y la carpeta que resulta MUST tener la suma de árbol versionada (SHA-256 de las líneas `<SHA-256> <ruta>` de sus archivos ordenadas por la ruta). Una carpeta `NSIS` distinta, o con un enlace dentro o en su lugar, MUST sustituirse o desaparecer haciendo fallar el paso; nunca MUST quedar donde el packager la usaría. Después de empaquetar, `nsis-tools.ps1 check` MUST comprobar que en la caché solo está `NSIS` y que sigue teniendo esa suma de árbol: el packager no bajó ni extrajo nada. El script MUST aceptar otra caché (`-Cache`) solo para sus tests. Subir la versión de cargo-packager MUST obligar a revisar el script. [G][CI]

#### Scenario: herramientas de NSIS antes de empaquetar
- GIVEN `package-windows`
- WHEN se lee el orden de sus pasos
- THEN `nsis-tools.ps1 prepare` va antes de `cargo packager`, `check` después y antes de las sumas, ninguno es opcional, y el job no pasa `-Cache` ni toca la carpeta conocida en el registro [G]

#### Scenario: versión fija en Windows
- GIVEN la tabla de `nsis-tools.ps1`
- WHEN se leen las direcciones y las sumas
- THEN cada una es un activo de una Release con etiqueta fija, el archivo de la dirección es el de la tabla, cada una lleva un SHA-256 de 64 dígitos hexadecimales, la carpeta lleva su suma de árbol y ninguna suma se repite [G]

#### Scenario: misma caché que el packager
- GIVEN el script sin `-Cache`
- WHEN se pregunta dónde está la caché (`where`), también con otro `%LOCALAPPDATA%`
- THEN es `dirs::cache_dir()` más `.cargo-packager`, y no se crea nada

#### Scenario: suma incorrecta o descarga fallida en Windows
- GIVEN un archivo servido con otros bytes, una descarga que falla (también después de escribir todos los bytes) o una carpeta montada con otra suma de árbol
- WHEN corre `prepare`
- THEN termina con error nombrando lo que falla y en la caché no queda nada: ni `NSIS` ni la descarga a medias

#### Scenario: carpeta NSIS previa distinta
- GIVEN una `NSIS` con un archivo cambiado, de más o de menos, uno de solo lectura, o un enlace (dentro o en su lugar, también a una carpeta con los bytes buenos)
- WHEN corre `prepare`
- THEN se sustituye por la fijada sin tocar lo que hay al otro lado del enlace o, si no se puede bajar, desaparece y el paso falla

#### Scenario: segunda ejecución en Windows
- GIVEN la carpeta `NSIS` fijada, preparada antes o dejada por el propio packager
- WHEN corre `prepare` otra vez
- THEN no baja nada

#### Scenario: el packager bajó algo por su cuenta
- GIVEN tras empaquetar, otra entrada en la caché junto a `NSIS` (otra herramienta, `nsis-3.09` a medio renombrar, un oculto) o un archivo de `NSIS` cambiado, de más, de menos o un enlace
- WHEN corre `check`
- THEN el job falla y no hay instalador que firmar
