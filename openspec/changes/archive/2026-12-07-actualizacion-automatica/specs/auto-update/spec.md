# auto-update Specification (capacidad NUEVA)

> Cambio `actualizacion-automatica`. Capacidad nueva: no hay base. Se aplica tras archivar `instalador-escritorio` y `migracion-github` (su aviso, `update-notice`, es la base sobre la que esta capacidad actúa). [P] puro, [G] guarda sobre código o workflows, [CI] solo en Actions, [M] manual en máquina real.

## Purpose

«Actualizar ahora»: la app descarga el paquete de su plataforma, verifica su firma minisign, cierra de forma ordenada e instala. Siempre a petición del usuario. La autenticidad la da la firma, no el transporte ni el host.

## ADDED Requirements

### Requirement: solo a petición del usuario

La app MUST NOT descargar ni instalar ninguna actualización sin una acción explícita del usuario («Actualizar ahora»). El aviso automático MUST limitarse a consultar el manifiesto. [P]

#### Scenario: aviso sin descarga
- GIVEN una versión nueva en el manifiesto y el aviso visible
- WHEN pasa el tiempo sin que el usuario pulse nada
- THEN no se emite ninguna petición al `url` de descarga y no se escribe ningún archivo de actualización

#### Scenario: acción explícita
- GIVEN el aviso visible en una instalación NSIS o AppImage
- WHEN el usuario pulsa «Actualizar ahora»
- THEN comienza la descarga del paquete de su plataforma

### Requirement: manifiesto y selección de plataforma

El manifiesto MUST tener formato compatible con cargo-packager: `version`, `notes`, `pub_date` y `platforms.<os>-<arch>` con `url`, `signature` y `format`. El parser MUST ignorar campos desconocidos (p. ej. `page`). La clave de plataforma MUST derivarse del sistema y la arquitectura en ejecución (`windows-x86_64`, `linux-x86_64`). [P]

#### Scenario: manifiesto mínimo válido
- GIVEN un manifiesto con `version`, `platforms.windows-x86_64.{url,signature,format}`
- WHEN se interpreta en Windows x86_64
- THEN devuelve la versión, la URL, la firma y el formato de esa plataforma

#### Scenario: campos extra
- GIVEN un manifiesto con el campo adicional `page` y otros desconocidos
- WHEN se interpreta
- THEN se aceptan y los campos desconocidos se ignoran

#### Scenario: plataforma ausente
- GIVEN un manifiesto sin entrada para la plataforma en ejecución
- WHEN el usuario pulsa «Actualizar ahora» o se evalúa el aviso
- THEN no se ofrece el botón y no hay error visible en el aviso automático

#### Scenario: formato incoherente con la instalación
- GIVEN un manifiesto cuyo `format` de la plataforma no coincide con el tipo de instalación (p. ej. `appimage` en una instalación NSIS) o no es `nsis`/`appimage`
- WHEN se evalúa el aviso
- THEN no se ofrece «Actualizar ahora» y no hay error visible en el aviso automático

#### Scenario: campos obligatorios ausentes
- GIVEN un manifiesto sin `version`, o con `url` o `signature` no textuales
- WHEN se interpreta
- THEN se descarta sin pánico

### Requirement: solo versiones estrictamente mayores

La app MUST ofrecer y aceptar únicamente una versión estrictamente mayor que la local; una versión igual, menor o inválida MUST ignorarse. No hay degradación de versión. [P]

#### Scenario: igual o menor
- GIVEN versión local `0.2.0` y manifiesto `0.2.0` o `0.1.9`
- WHEN se decide
- THEN no hay aviso ni botón

#### Scenario: versión inválida
- GIVEN un manifiesto con `version` `latest`
- WHEN se decide
- THEN se descarta sin pánico

### Requirement: tipos de instalación y oferta

La app MUST detectar su tipo de instalación y ofrecer según él: NSIS (Windows instalado) y AppImage con `APPIMAGE` apuntando a un archivo escribible ofrecen «Actualizar ahora»; el `.deb` MUST mostrar solo aviso («descarga el `.deb` e instálalo con tu gestor»); la ejecución de desarrollo MUST NOT ofrecer el botón. Un AppImage cuyo archivo no es escribible MUST degradar a aviso con enlace. [P]

#### Scenario: NSIS
- GIVEN una instalación NSIS y una versión nueva
- WHEN se muestra el aviso
- THEN incluye «Actualizar ahora»

#### Scenario: AppImage escribible
- GIVEN `APPIMAGE` apunta a un archivo escribible
- WHEN se muestra el aviso
- THEN incluye «Actualizar ahora»

#### Scenario: `APPIMAGE` heredada de otra aplicación
- GIVEN la app arranca con la variable `APPIMAGE` de OTRO programa (p. ej. desde un terminal que es un AppImage) y su ejecutable no está dentro de `APPDIR`
- WHEN detecta su tipo de instalación
- THEN MUST NOT tratarse como AppImage ni ofrecer «Actualizar ahora»: el archivo de `APPIMAGE` no es suyo

#### Scenario: AppImage no escribible
- GIVEN `APPIMAGE` apunta a un archivo de solo lectura
- WHEN se muestra el aviso
- THEN no hay botón de actualizar y sí el enlace a la versión

#### Scenario: .deb
- GIVEN una instalación desde `.deb`
- WHEN se muestra el aviso
- THEN no hay botón de actualizar y el texto indica instalar el `.deb` con el gestor de paquetes

#### Scenario: ejecución de desarrollo
- GIVEN la app lanzada desde `cargo run`
- WHEN hay versión nueva
- THEN no hay botón de actualizar

### Requirement: descarga con tope de tamaño y de tiempo

La descarga MUST tener un tope de tamaño (128 MiB, por encima del mayor paquete esperado, ~32 MB medidos) y tiempos máximos (conexión 10 s, cuerpo 15 min); la consulta del feed MUST tener su propio tope (64 KiB y 10 s). Superar un tope MUST abortar la descarga y descartar lo recibido. La descarga MUST mostrar progreso y MUST poder cancelarse. [P]

#### Scenario: dentro del tope
- GIVEN un paquete por debajo del tope
- WHEN se descarga
- THEN se entrega para verificar

#### Scenario: cuerpo excesivo
- GIVEN un servidor que sirve un cuerpo mayor que el tope (o con `Content-Length` mayor)
- WHEN se descarga
- THEN se aborta, se descarta lo recibido y el usuario ve un error comprensible

#### Scenario: cancelar
- GIVEN una descarga en curso
- WHEN el usuario pulsa «Cancelar»
- THEN se aborta, se descarta lo recibido, no se prepara ni se aplica nada y la app sigue usable

#### Scenario: tiempo agotado
- GIVEN un servidor que no termina de responder
- WHEN vence el tiempo máximo
- THEN se aborta y el usuario ve un error comprensible

### Requirement: redirecciones con https en cada salto

La URL inicial del feed (`UPDATE_FEED_URL`) MUST ser una constante única con `https`, sin credenciales ni puerto, y su host MUST ser el único host permitido para esa URL inicial. La app MUST seguir redirecciones con un tope de saltos y MUST validar cada destino: `https`, sin credenciales y sin puerto. Un salto a `http`, con credenciales o con puerto MUST rechazarse. Las descargas MUST exigir `https` en la URL inicial y en cada salto, SIN lista explícita de hosts de descarga. [P]

#### Scenario: forma de la URL del feed
- GIVEN `UPDATE_FEED_URL`
- WHEN se valida
- THEN es `https`, sin puerto ni credenciales [P][G]

#### Scenario: redirección a dominio propio con https
- GIVEN el feed responde 301 a `https://<dominio-propio>/updates/origami-patterns/latest.json`
- WHEN se consulta
- THEN se sigue la redirección y se interpreta el manifiesto

#### Scenario: salto a http
- GIVEN una redirección a `http://…`
- WHEN se procesa
- THEN se rechaza, no se lee ningún cuerpo y el aviso automático queda en silencio

#### Scenario: salto con credenciales o puerto
- GIVEN una redirección a `https://usuario@host/…` o `https://host:8443/…`
- WHEN se procesa
- THEN se rechaza

#### Scenario: forma de `Location`
- GIVEN una redirección cuyo `Location` es una URL absoluta `https` o una ruta absoluta (`/…`)
- WHEN se procesa
- THEN se sigue; cualquier otra forma (ruta relativa, esquema distinto, vacía) se rechaza

#### Scenario: demasiados saltos
- GIVEN una cadena de redirecciones mayor que el tope
- WHEN se procesa
- THEN se aborta

#### Scenario: descarga desde un host no listado
- GIVEN un `url` de descarga `https` que redirige por `https` a otro host
- WHEN se descarga
- THEN la descarga procede y la decisión de aceptar el paquete la toma solo la firma

#### Scenario: sin nombre de repo ni lista de descarga en el binario
- GIVEN el código de `client/src/update_check/` fuera de tests
- WHEN se busca `api.github.com`, `RELEASE_REPO` o una lista de hosts de descarga
- THEN no hay ninguna aparición [G]

### Requirement: verificación minisign con dos claves

Antes de usar un paquete, la app MUST verificar su firma minisign contra las claves públicas embebidas (principal y reserva); MUST valer una firma válida con CUALQUIERA de las dos. El comentario firmado MUST declarar una versión igual a la del manifiesto, y esa versión MUST ser mayor que la local. El paquete MUST verificarse ANTES de cerrar la app y MUST re-verificarse en disco justo antes de aplicarlo. Un paquete sin verificar MUST NOT escribirse como instalable ni lanzarse. [P]

#### Scenario: firma válida con la clave principal
- GIVEN un paquete firmado con la clave de prueba principal y versión firmada igual a la del manifiesto y mayor que la local
- WHEN se verifica
- THEN se acepta

#### Scenario: firma válida con la clave de reserva
- GIVEN un paquete firmado con la clave de reserva
- WHEN se verifica
- THEN se acepta

#### Scenario: byte alterado
- GIVEN un paquete válido con un byte modificado
- WHEN se verifica
- THEN se rechaza y no se lanza nada

#### Scenario: clave ajena
- GIVEN un paquete firmado con una clave no embebida
- WHEN se verifica
- THEN se rechaza

#### Scenario: versión firmada distinta de la del manifiesto
- GIVEN una firma válida cuyo comentario firmado declara `0.1.0` y un manifiesto con `0.2.0`
- WHEN se verifica
- THEN se rechaza

#### Scenario: versión firmada no mayor que la local
- GIVEN una firma válida cuya versión firmada es igual o menor que la local
- WHEN se verifica
- THEN se rechaza

#### Scenario: firma malformada
- GIVEN una `signature` que no es base64 minisign válido
- WHEN se verifica
- THEN se rechaza sin pánico

### Requirement: claves públicas embebidas y versionadas

Las dos claves públicas MUST estar versionadas en `packaging/keys/*.pub` y embebidas en el binario, y lo embebido MUST coincidir con lo versionado. [G]

#### Scenario: coinciden
- GIVEN `packaging/keys/*.pub` y las constantes embebidas
- WHEN corre la guarda
- THEN son idénticas

#### Scenario: desajuste
- GIVEN una clave embebida modificada o un `.pub` cambiado sin la otra mitad
- WHEN corre la guarda
- THEN falla (probada por mutación)

#### Scenario: dos claves distintas
- GIVEN las dos claves embebidas
- WHEN corre la guarda
- THEN son distintas entre sí y ninguna es la clave de prueba de los tests

### Requirement: cierre ordenado antes de instalar

El instalador o el reemplazo MUST lanzarse solo tras la despedida de sesión (guardar el proyecto y liberar el `.lock`, ADR-0013) y la salida MUST hacerse por `AppExit`, NEVER por `std::process::exit`. [P][M]

#### Scenario: proyecto abierto con cambios
- GIVEN un proyecto abierto con ediciones sin guardar
- WHEN el usuario pulsa «Actualizar ahora» y la verificación pasa
- THEN se guarda el proyecto y se libera el `.lock` antes de lanzar el instalador

#### Scenario: sin lock huérfano
- GIVEN una actualización completada desde un proyecto abierto
- WHEN se inspecciona la carpeta del proyecto
- THEN no queda `lock.json` y el bloqueo del sistema está libre (`is_locked_elsewhere == false`); el archivo vacío `lock` persiste por diseño (`FileLocks::release`)

#### Scenario: seguir editando
- GIVEN la despedida de sesión en curso por «Actualizar ahora» con cambios sin guardar
- WHEN el usuario elige «Seguir editando»
- THEN no se sale ni se aplica nada

#### Scenario: salir sin guardar
- GIVEN la misma despedida
- WHEN el usuario confirma «Salir sin guardar»
- THEN se sale y se aplica la actualización (acción explícita del usuario)

#### Scenario: la despedida falla
- GIVEN que guardar o liberar el `.lock` falla
- WHEN se intenta salir para actualizar
- THEN no se lanza el instalador, la app sigue abierta y el usuario ve el error

#### Scenario: sin salida abrupta
- GIVEN el código de `update_check`
- WHEN se busca `process::exit`
- THEN no aparece [G]

### Requirement: instalación en NSIS

En una instalación NSIS la app MUST lanzar el instalador verificado en modo pasivo, sin recrear el acceso directo del escritorio y con relanzado (`/P /NS /R`), tras salir por `AppExit` (el lanzamiento ocurre cuando `app.run()` ya volvió). Antes de salir MUST comprobar que no hay OTRA instancia de la app (el instalador pasivo las mata); si la hay, MUST NOT salir y MUST pedir cerrar las otras ventanas. [P][M]

#### Scenario: lanzamiento
- GIVEN un instalador verificado y la despedida completada
- WHEN se aplica la actualización
- THEN la app sale por `AppExit` y después se lanza `setup.exe /P /NS /R`

#### Scenario: otra instancia abierta
- GIVEN otra instancia de la app en ejecución
- WHEN el usuario pulsa «Actualizar ahora» y la verificación pasa
- THEN la app no sale, el usuario ve «cierra las otras ventanas» y puede reintentar

#### Scenario: fallo al lanzar
- GIVEN que el sistema no puede lanzar el instalador (la app ya cerró, p. ej. un antivirus borró el `.exe`)
- WHEN se aplica
- THEN el paquete se había verificado ANTES de cerrar, se re-verifica en disco justo antes de lanzar, y si el lanzamiento falla se muestra un diálogo nativo con el enlace de descarga manual y la versión instalada queda intacta

### Requirement: instalación en AppImage con cambio atómico

En un AppImage la app MUST preparar el archivo nuevo como `.<nombre>.update.part` en la MISMA carpeta (mismo sistema de archivos), con el modo del original, sincronizado a disco y re-verificado, y MUST sustituir el original por `rename` atómico. El original MUST NOT tocarse antes de ese paso, de modo que no hay estado intermedio que restaurar. Se conserva el nombre del archivo. [P][M]

#### Scenario: reemplazo correcto
- GIVEN un AppImage nuevo verificado
- WHEN se aplica
- THEN el archivo en `APPIMAGE` es el nuevo, conserva el modo (ejecutable) y la app se relanza tras `AppExit`

#### Scenario: fallo antes del renombrado
- GIVEN un fallo simulado al escribir o verificar el `.part`
- WHEN se aplica
- THEN el AppImage actual queda intacto byte a byte, el `.part` se limpia y el usuario ve un error comprensible

#### Scenario: restos de un intento anterior
- GIVEN un `.part` huérfano de una ejecución anterior
- WHEN arranca la app
- THEN se elimina

### Requirement: los datos del usuario no se tocan

Actualizar o desinstalar MUST NEVER borrar proyectos, `config.json`, caché ni registros. [M]

#### Scenario: actualización NSIS sobre instalación existente
- GIVEN proyectos, `config.json`, caché y registros con su hash
- WHEN se actualiza desde una versión anterior
- THEN los hashes son idénticos después, no queda `lock.json` y el bloqueo está libre (el archivo vacío `lock` persiste por diseño y su contenido vacío no cuenta)

#### Scenario: desinstalación
- GIVEN los mismos datos
- WHEN se desinstala
- THEN siguen presentes

### Requirement: errores visibles solo en la acción explícita

Un fallo de red, de descarga, de firma o de instalación MUST mostrar al usuario un error comprensible SOLO cuando proviene de «Actualizar ahora»; en el aviso automático MUST ser silencio. En ambos casos la versión instalada MUST seguir intacta. El «enlace manual» es el campo `page` del manifiesto y MUST mostrarse solo si pasa `is_allowed_notice_url`; si falta o no pasa, el error MUST mostrarse igualmente, SIN enlace: el binario MUST NOT llevar una dirección de descarga de reserva. Vale también para el diálogo posterior al cierre. [P]

#### Scenario: firma inválida en la acción explícita
- GIVEN una firma que no verifica
- WHEN el usuario pulsó «Actualizar ahora»
- THEN ve un error comprensible con el enlace manual, no se instala nada y la app sigue usable

#### Scenario: error sin enlace válido
- GIVEN un manifiesto sin `page`, o con un `page` que no pasa la validación
- WHEN falla una actualización pedida por el usuario, antes o después de cerrar
- THEN ve el mismo error comprensible sin enlace y la versión instalada sigue intacta

#### Scenario: Pages caído en el aviso automático
- GIVEN que el feed no responde o devuelve 404
- WHEN arranca la app
- THEN no hay aviso ni error visible y el arranque no se retrasa

#### Scenario: sin conexión en la acción explícita
- GIVEN que se pierde la red durante la descarga
- WHEN el usuario pulsó «Actualizar ahora»
- THEN ve un error comprensible y puede reintentar

### Requirement: modo de depuración para el E2E

SOLO las builds con `cfg(debug_assertions)` MAY leer por variable de entorno (`ORIGAMI_UPDATE_TEST_FEED` y `ORIGAMI_UPDATE_TEST_PUBKEY`, ambas o ninguna) un feed y una clave pública de prueba para ensayar la actualización antes de `v0.1.0`; con ellas se usa ese feed, SOLO esa clave, y se admite `http` únicamente a loopback (`127.0.0.1`, `localhost`, `[::1]`). En una build de release ese código MUST NOT existir. [G]

#### Scenario: build de depuración con variables
- GIVEN una build de depuración con el feed y la clave de prueba definidos por entorno
- WHEN se consulta
- THEN usa ese feed y verifica con la clave de prueba

#### Scenario: build de release ignora las variables
- GIVEN una build de release y las mismas variables definidas
- WHEN se consulta
- THEN usa `UPDATE_FEED_URL` y las claves embebidas

#### Scenario: guarda de ausencia
- GIVEN el código que lee esas variables
- WHEN corre la guarda
- THEN está bajo `#[cfg(debug_assertions)]` en su totalidad y la guarda falla si se quita el `cfg` (probada por mutación) [G]

### Requirement: ningún fallo impide arrancar ni solo escritorio

Ningún fallo del actualizador MUST impedir el arranque, y el módulo MUST NOT compilarse en wasm32 (incluida la dependencia `minisign-verify`). [G]

#### Scenario: módulo roto en runtime
- GIVEN cualquier error del actualizador
- WHEN arranca la app
- THEN el editor carga con normalidad

#### Scenario: build wasm
- GIVEN el cliente compilado para wasm32
- WHEN se compila
- THEN `update_check` y `minisign-verify` no están en el grafo (`client-wasm-build` verde)
