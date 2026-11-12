# ADR-0013 — Almacén local de proyectos por plataforma

- **Estado:** aceptada (2026-10-08). **ENMIENDA los puntos 3 y 4 del
  [ADR-0004](0004-persistencia-archivos.md)** (persistencia por plataforma y
  autoguardado): los puntos 1 y 2 (proyectos = archivos `.origami`, FOLD como
  intercambio) siguen intactos. No altera el ADR-0010. Es compatible con el
  ADR-0011 («Identidad en escritorio y web»): ver «Relación con la identidad».
- **Contexto:** hoy no hay «proyectos». Hay un único autoguardado global
  (relativo al directorio de trabajo en nativo, `localStorage` de ≤ 5 MiB en
  web), «Guardar» es siempre un diálogo de archivo y el nombre es el fijo
  `proyecto.origami`. Quien trabaja en varias cosas pierde avance o lo sobrescribe,
  y el autoguardado depende de desde dónde se lance la aplicación. El usuario
  necesita una **lista de proyectos** que no pierda trabajo. Las decisiones se
  apoyan en mediciones, no en suposiciones:
  - el lector JSON por defecto de `serde_json` NO devuelve los mismos `f64`
    (99 de 100 documentos de 10 pliegues no volvían iguales al releerlos; ≈ 9,4 %
    de los `f64` aleatorios), así que `load_project` usa un lector exacto propio;
  - tamaños: ≈ 380 B por pliegue (343 KB con 900), miniatura de ≈ 0,9 KB vacía;
  - `list` con 200 proyectos: 29,6 ms por la ruta normal; 1,56 s si hay que
    reescribir 200 `meta.json` con `fsync` dentro de la propia consulta;
  - en Windows un archivo bloqueado por el SO no se puede leer desde otro
    manejador (error 33), de ahí un `lock.json` hermano para dar el titular.

## Decisión

1. **Un proyecto = una carpeta `<uuid v4>/`** con `project.origami` (formato v1
   INTACTO, fuente de verdad), `meta.json` y `thumb.png` (cachés
   reconstruibles). El nombre no es único ni se usa como nombre de archivo.

2. **Ubicación.**
   - **Escritorio:** por defecto `dirs::data_dir()/Origami Patterns/proyectos`
     (Windows `%APPDATA%\Origami Patterns\proyectos`). El usuario PUEDE cambiarla
     desde la app: el ajuste vive en `dirs::config_dir()/Origami Patterns/config.json`,
     FUERA de la carpeta de proyectos. La app **recomienda**
     `Documentos\Origami Patterns` (`~/Documentos/Origami Patterns` en Linux) para
     que los proyectos entren en la copia de seguridad (OneDrive, etc.). Al cambiar
     de carpeta se ofrece **«Mover mis proyectos»** o **«Empezar en la carpeta
     nueva»**; la configuración solo cambia cuando la operación termina bien y la
     carpeta antigua NO se borra sin confirmación explícita. Si al mover aparece
     el mismo `ProjectId` en el destino, **se conserva el de `modified_at` más
     reciente** y se informa (la otra versión sigue en la carpeta antigua).
     **NUNCA la carpeta de instalación** (no es escribible sin administrador y se
     borra al desinstalar o actualizar) ni el directorio de trabajo.
   - Si la carpeta configurada desaparece (un USB desconectado), **no se crea otra
     en silencio**: la pantalla de proyectos dice «No se encuentra tu carpeta de
     proyectos» y decide el usuario (reintentar, elegir otra, usar la de por
     defecto sin borrar la configuración anterior).
   - **Web:** OPFS `origami-patterns/proyectos` + `navigator.storage.persist()`,
     sin servidor hasta que exista el login (un adaptador de servidor futuro iría
     detrás del mismo puerto). Desde F5 (L20) la web arranca en «Tus proyectos» sobre
     OPFS; el autoguardado de `localStorage` y su diálogo de recuperación se
     conservan SOLO si el navegador no ofrece OPFS (modo memoria, ver «Web»).

3. **Las reglas viven en un crate puro `project-store`**
   (`DirStore<V: Vfs, C: Clock, I: IdSource>`) sobre 7 primitivas de archivo
   asíncronas. Adaptadores: memoria (`MemVfs`, con inyección de fallos), `std::fs`
   (`StdVfs`), OPFS (F5); IndexedDB solo si F5 encuentra un navegador objetivo sin
   `createWritable`. Una **batería de contrato** común corre contra todos. Enmienda
   el punto 3 del ADR-0004: la persistencia ya no es «un diálogo de archivo por
   plataforma» sino un almacén con una única lógica.

4. **Escritura atómica** (enmienda el punto 4 del ADR-0004): `tmp + fsync + rename`
   en escritorio (con tres reintentos 20/40/80 ms ante `PermissionDenied` del
   antivirus), `createWritable`/`close` en OPFS. Un `.tmp` huérfano se barre en el
   arranque y en el siguiente `save`, **pero solo si tiene más de 5 minutos**: uno
   reciente puede ser la escritura en vuelo de OTRA instancia y barrerlo la haría
   fallar (error real medido al arrancar dos instancias sobre la misma carpeta).
   **`list` solo lee**: los `meta.json` que hay que reconstruir se devuelven en
   memoria marcados como pendientes y los persiste una operación aparte, DESPUÉS de
   contestar, sin `fsync` (son caché reconstruible; el `rename` sigue siendo atómico).

5. **Un escritor por proyecto:** bloqueo del sistema operativo (`File::try_lock`)
   en escritorio y Web Locks en el navegador. Si está ocupado, se abre en **solo
   lectura**. **«Abrir igualmente»** no roba el bloqueo: usa concurrencia
   optimista por huella de contenido; el segundo en guardar recibe `Conflict` y
   puede «Guardar como copia», «Sobrescribir» o «Exportar». Nada se pierde en
   silencio.

6. **Papelera = estado** (`trashed_at`, no se mueve la carpeta), 30 días, con reloj
   inyectable. Un reloj atrasado nunca purga.

7. **`load_project` lee los `f64` con un lector JSON exacto propio** (gramática
   RFC 8259 estricta); NO se activa `float_roundtrip` en `serde_json`.

8. **Autoguardado por proyecto** (cada 20 s si hubo cambios, con la huella leída al
   abrir), con guardado final al volver a la lista o al cerrar la ventana (espera
   máxima de 2 s al cerrar; al volver, 5 s antes de avisar de que el almacén no
   responde, sin cambiar de pantalla ni descartar nada). El autoguardado global
   anterior se **migra una vez** a un proyecto «Recuperado» y el original no se
   toca nunca. Tras un cierre inesperado, el proyecto activo se ofrece como tarjeta
   «Reanudar». Enmienda el punto 4 del ADR-0004: ya no hay diálogo de recuperación
   al arrancar en escritorio; la migración y «Reanudar» lo sustituyen.

9. **«Abrir proyecto…» y «Guardar proyecto…» pasan a ser «Importar» y «Exportar
   `.origami`»:** abrir es la pantalla de proyectos, guardar es implícito, y
   exportar es la acción explícita de sacar una copia (fuerza antes un guardado).
   «Proyecto nuevo» desde el editor guarda el actual y crea otro; **sustituye** la
   confirmación «¿Empezar un proyecto nuevo?» introducida en !31, que existía para
   que el autoguardado no pisara con un vacío un trabajo sin proyecto donde
   guardarse. Importar un FOLD, CP, SVG, PDF o PNG desde la pantalla de proyectos
   crea un proyecto nuevo cada uno.

## Justificación / alternativas descartadas

- **SQLite:** no compila a `wasm32` (ADR-0004) y un único archivo es un punto único
  de corrupción.
- **Un archivo índice único:** si se corrompe, se pierde la lista; aquí cada
  carpeta se explica a sí misma y `meta.json` se reconstruye.
- **Papelera como carpeta:** OPFS no mueve directorios y un movimiento a medias
  deja el proyecto en dos sitios.
- **PID + latido para el bloqueo:** deja huérfanos y reutiliza PIDs; el bloqueo del
  SO se libera solo cuando el proceso muere.
- **Carpeta de instalación como almacén:** no escribible y se borra al actualizar.
- **Almacén en servidor ahora:** exige backend e identidad, y el login está aparcado.
- **`States` de Bevy:** `bevy_state` no está compilado; las pantallas son un recurso.
- **`deserialize_with` por campo** para los `f64`: no cubre el documento completo.
- **Conservar ambas versiones al mover** (mismo id en el destino): duplica la lista
  sin que el usuario lo haya pedido.

## Consecuencias

- Los datos son `.origami` normales y exportables; volver a una build anterior los
  lee (rollback sin migración).
- Perder el `meta.json` de un proyecto en papelera lo devuelve a activos
  (dirección segura).
- Web: sin `persist()` el navegador puede borrar todo el origen; habrá aviso
  único, pie permanente y «Exportar todo» (F5).
- Windows: el perfil móvil (`%APPDATA%` itinerante) sincroniza al cerrar sesión;
  los proyectos pesan ≤ 350 KB y el usuario puede mover la carpeta. Las unidades de
  red no son fiables para el bloqueo y se advierte al elegirlas.
- Entre el guardado de despedida y la apertura del proyecto siguiente NO queda
  hueco editable: al terminar la despedida la pantalla pasa a la lista en ese
  mismo fotograma (`AppScreenRes::show_projects_now`) y la despedida corre
  después de todo el editor, de modo que ningún gesto de edición cae con la
  sesión vacía. «Proyecto nuevo» crea el proyecto desde la lista y entra al
  editor ya con él. Lo que se edita mientras se guarda la despedida se vuelve a
  guardar en el proyecto de origen (el guardado se repite hasta que coincide).
- `persistence` (PostgreSQL) sigue siendo solo del VAE.

## Riesgos aceptados

- **Insignia «solo lectura» y `try_lock` momentáneo.** Saber si otra instancia
  tiene un proyecto (`is_locked_elsewhere`) toma un `try_lock` exclusivo durante
  un instante. Si otra instancia hace su `acquire` justo en ese instante, esta
  puede ver un `WouldBlock` espurio y pintar «solo lectura» sin que lo sea. Es
  muy improbable (ventana de microsegundos), solo afecta a la insignia de la
  lista (el bloqueo real lo decide `acquire` al abrir) y el siguiente refresco
  la corrige. Se acepta en lugar de reintentar, que añadiría latencia a
  `list` (O(N), PS-CT-1).
- **`list` marca sano un `.origami` corrupto con `meta.json` válido.** `list` no
  abre los `.origami` (coste O(N) acotado, PS-CT-1): confía en `meta.json`. Un
  proyecto cuyo `project.origami` esté dañado pero cuyo `meta.json` se lea bien
  aparece como sano hasta que se abre o se reconstruye; `open` devuelve un error
  tipado y la interfaz lo trata (tarjeta dañada, «Exportar bruto», «Eliminar»).
  Esto es una tensión conocida con la lectura literal de PS-META-3 («un dañado
  se señala en la lista»): se cumple para lo detectable sin abrir (meta ausente
  o ilegible) y se difiere el resto a la apertura.
- **Borrar la copia antigua compara solo `project.origami`.** La revalidación de
  la huella (S2) protege el contenido; un renombrado hecho en otra instancia
  sobre la carpeta vieja (solo cambia `meta.json`) no se detecta y se pierde al
  borrar. Se acepta: el nombre se recupera de la copia nueva y el borrado exige
  confirmación explícita.
- **Cerrar la ventana con el almacén colgado o el guardado fallido NO sale.**
  Decisión deliberada (INV-3, «nada se pierde en silencio»): con cambios sin
  guardar la ventana queda abierta con «Reintentar», «Exportar mi versión…» y
  «Salir sin guardar» (con confirmación). El coste es que un almacén que no
  responde nunca deja salir sin una decisión del usuario.
- **La carpeta de proyectos se resuelve antes de la primera ventana.**
  `resolve_startup_root` (leer `config.json`, comprobar que la carpeta existe y se
  puede escribir) corre en `Plugin::build`, ANTES de que existan la ventana y el
  bucle de pintado: no congela ningún fotograma, solo retrasa la aparición de la
  ventana lo que tarde ese puñado de llamadas al disco (milisegundos en un disco
  local). Hacerlo asíncrono obligaría a arrancar sin saber la raíz (el ajuste
  «Carpeta de proyectos…», el almacén y la migración dependen de ella) y a una
  pantalla intermedia de «Abriendo tu carpeta…»; se difiere. El coste conocido es una
  carpeta en una unidad de red que no responde: la ventana tarda en salir lo que tarde
  el sistema en dar el error. Si se midiera como problema real, el siguiente paso es
  resolver en un hilo y arrancar en un estado «cargando».

### Respuesta tardía tras el tope de espera (L19d)

La pantalla de proyectos deja de esperar un «crear / abrir» a los 15 s
(`FLOW_TIMEOUT_SECS`). El riesgo: un almacén lento que contesta DESPUÉS con un
`Acquired` (o un `Opened` escribible) dejaría el bloqueo del SO tomado hasta cerrar la
aplicación, y otra ventana abriría ese proyecto en solo lectura. Por eso, al vencer el
tope las etiquetas pendientes no se descartan: pasan a `Tag::Abandoned`, y su respuesta
tardía NO cambia de pantalla ni toca la sesión; solo envía `Release` si trae un
bloqueo propio (`Acquired`, `Opened` o error de una apertura escribible). Una respuesta
de solo lectura no lo trae y no manda nada; un `Created` tardío no toma bloqueo y solo
deja vieja la lista. Como el bloqueo es uno por proyecto y ventana (`acquire` es
idempotente), si el usuario ya reabrió ese mismo proyecto (o lo tiene entregado al
editor), el bloqueo es el de ese flujo y la respuesta vieja NO lo suelta. «Abrir
igualmente», «Guardar como copia» y la importación no adquieren bloqueo por esta vía.

## Web: OPFS y modo memoria (F5, lote L20)

La web usa el mismo gestor que el escritorio. Lo que cambia es el adaptador y lo que
decide cada plataforma:

- **`OpfsVfs`** (`client/src/project_store/web.rs`, solo wasm32) implementa las siete
  primitivas sobre `navigator.storage.getDirectory()` → `origami-patterns/proyectos`.
  La escritura es `createWritable` → `write` → `close` (el contenido se confirma al
  cerrar); si algo falla, `abort()` y el archivo anterior queda íntegro, y si el
  archivo era NUEVO se borra para no dejar un proyecto vacío. `QuotaExceededError`
  ⇒ `QuotaExceeded`; `NotFoundError` ⇒ `NotFound`/`None`. OPFS no da fecha a las
  carpetas: `modified_ms` de una carpeta devuelve «existe» (0), que es todo lo que
  el almacén pregunta de ellas.
- **Cola FIFO con un conductor `spawn_local`** (`web_logic::WebQueue` + `drive`):
  una petición en vuelo cada vez, igual que el hilo del escritorio, y el trabajo de
  segundo plano (`PersistMeta` tras un `List`) va delante de lo que ya espera. Hasta
  que el navegador se ha comprobado (milisegundos) las peticiones esperan sin
  perderse.
- **Sin OPFS utilizable ⇒ modo memoria.** Si falta `getDirectory` o `createWritable`
  (Safari < 26), o abrir OPFS falla (modo privado), el gestor sigue funcionando sobre
  `MemVfs` con un aviso ROJO permanente («Tu navegador no permite guardar proyectos:
  exporta tu trabajo»). Solo en ese modo se conserva el autoguardado antiguo de
  `localStorage` y su recuperación: es lo único que protege el trabajo. NO se
  implementa `IdbVfs` (decisión del usuario).
- **`persist()` se pide con trabajo que proteger** (primer proyecto o primer guardado),
  no al arrancar, y una sola vez, en una tarea APARTE (Firefox espera al usuario y no
  debe frenar la cola). `persisted()`/`estimate()` fijan `Durability` y el aviso del
  80 % de la cuota (`project_store::durability`, lógica pura).
- Lo que sigue siendo solo de escritorio: carpeta configurable y explorador, arrastrar
  y soltar de winit y los diálogos `rfd`.

### Varias pestañas, cierre de pestaña, durabilidad y migración (F5, lote L21)

- **Bloqueo entre pestañas: Web Locks** (`web_locks::WebLocks`, implementa `Locks`).
  `navigator.locks.request(nombre, {ifAvailable: true}, cb)` por `Reflect` (las
  bindings tipadas son inestables y no se quiere `web_sys_unstable_apis`). El bloqueo
  vive mientras la promesa del callback siga pendiente: su `resolve` se guarda en un
  `thread_local!` (retrollamada de JS: R-10) y `release` lo llama. El navegador lo
  suelta solo si la pestaña muere. `locks.query()` alimenta la insignia «Abierto en
  otra pestaña», con caché de 500 ms (la lista pregunta por cada proyecto). Sin
  `navigator.locks` degrada a `MemLocks` (ninguna exclusión entre pestañas).
- **Sin bloqueo, la última NO gana.** Medido con dos `DirStore` sobre el mismo
  `MemVfs` (`project-store/tests/two_stores.rs`): la pestaña que guarda con una huella
  vieja recibe `Conflict` y no escribe. Lo afirmado en L20 («la última gana») era
  falso. Solo gana la última si el usuario elige «Sobrescribir» (`expected: None`).
  Queda una ventana mínima (leer la huella y escribir no son atómicos entre pestañas);
  el bloqueo la estrecha porque solo UNA pestaña edita por proyecto.
- **`BroadcastChannel("origami-projects")`.** Crear, guardar, renombrar, eliminar,
  restaurar, purgar, importar, migrar y tomar o soltar un bloqueo avisan
  (`web_logic::is_catalog_change`); las demás pestañas, si miran la lista, vuelven a
  pedirla con el refresco ligero (`mark_list_stale` → `refresh_list_if_stale`, nunca
  re-entrar en la pantalla). Al recuperar el foco se refresca si pasaron ≥ 2 s. Las
  ráfagas se funden (300 ms). La decisión es `web_tabs::RefreshPolicy` (pura).
- **Guardado de emergencia al ocultarse o cerrarse** (`visibilitychange→hidden`,
  `pagehide`). Una pestaña oculta NO recibe `requestAnimationFrame`: no habrá más
  fotogramas de Bevy. Por eso la petición `Save` (sin miniatura) se deja PREPARADA en
  cada fotograma con cambios (`web_tabs::HideSlot`, `ProjectSessionRes::hide_save`) y
  el manejador del DOM solo la envía, con un `ReqId` reservado
  (`StoreClientRes::reserve_id`). Al volver los fotogramas, la sesión la ADOPTA
  (`adopt_hide_save`, antes de procesar respuestas) para que la huella nueva llegue.
  Coste aceptado: un clon del documento por fotograma con cambios mientras haya algo
  sin guardar. Es de mejor esfuerzo: si el navegador mata la página antes de que OPFS
  confirme, queda el último autoguardado (≤ 20 s).
- **Durabilidad visible** (`web_durability`, pura). Aviso ÚNICO con «Entendido»
  (`StoreRequest::AckDurability` → `durability_ack` en `prefs.json`) solo si `persist()`
  no está concedido, hay proyectos, el navegador no está preguntando al usuario y las
  preferencias ya se leyeron. Pie permanente en la lista con el estado y «Exportar
  todo».
- **«Exportar todo» = varias descargas escalonadas** (700 ms), una `.origami` por
  proyecto activo (también los dañados, en bruto). No se hace un único archivo: sin
  crates nuevos sería un zip propio, que el import no lee, mientras que un `.origami`
  suelto se reimporta tal cual. El escalonado evita que el navegador bloquee la ráfaga.
- **Migración de `localStorage["origami-autosave"]`**: con OPFS se ofrece al almacén
  una vez por carga (`legacy_autosave::web_source`), igual que en escritorio
  («Recuperado» una vez, aviso con «Abrir», original intacto, repetida no duplica).
  En modo memoria no se migra: ese `localStorage` sigue siendo la red de seguridad.
- **Sin `IdbVfs`.** Los navegadores objetivo (Chrome/Edge, Firefox, Safari 26) tienen
  `createWritable`; Safari < 26 cae al modo memoria con aviso rojo. La tarea queda
  abierta solo si la checklist de navegador (ítems 72–95) demuestra lo contrario.
- Features de `web-sys` añadidas en L21: solo `BroadcastChannel`. Todas estables.

### Cierre de L21 (lote L21c)

- **`project.origami` de 0 bytes (S1).** En OPFS un archivo NUEVO solo se puede nombrar con
  `getFileHandle(create)`; la API estable no tiene un «renombrar» del escritor, así que
  `OpfsVfs::write_atomic` no puede escribir primero en otro sitio y nombrar después. Si la
  pestaña muere entre `create` y `close()` queda el archivo vacío. Se resuelve en el
  almacén (común a todas las plataformas): un `.origami` vacío SIN `meta.json` válido no es
  un proyecto (`list` lo ignora, `open` da `NotFound`) y el barrido de `init` lo retira
  pasado el mismo plazo de gracia que los `.tmp` (`TMP_GRACE_MS`: podría ser la creación EN
  VUELO de otra pestaña). Con `meta.json` válido NO se toca: es un proyecto truncado que
  el usuario ve y decide. Sobre un archivo que ya existe, `createWritable` conserva el
  contenido anterior hasta `close()`: allí no hay ventana.
- **Guardado en vuelo al cerrar la pestaña (S2).** Riesgo aceptado: `hide_save` no
  prepara nada si ya hay un guardado en vuelo. Si la pestaña se cierra durante un
  autoguardado, lo editado DESPUÉS de la instantánea de ese guardado se pierde; la
  ventana dura lo que tarde un guardado (milisegundos con proyectos de ≤ 350 KB). Es de
  mejor esfuerzo, igual que el resto del guardado de emergencia; el contenido ya guardado
  queda íntegro.
- **Archivo ocupado por otra pestaña (S3).** `NoModificationAllowedError` e
  `InvalidStateError` (Firefox rechaza un `createWritable` concurrente) se traducen a
  `VfsError::Busy` / `StoreError::Busy` («El proyecto está ocupado en otra pestaña; se
  reintentará en unos segundos»). La sesión lo anota como `SaveProblem::Busy`: sin banner
  alarmante, indicador «Sin guardar» (no «Error») con el texto en el globo, y el siguiente
  periodo lo reintenta solo.
- **Copia automática antigua corrupta (S4).** Su aviso «dañada» sale UNA vez: se anota en
  `migrated.json` como vista (origen + huella). El original sigue sin tocarse.
- **Descarga y revocación del object URL (S5).** `save_bytes` revoca la URL con 1 s de
  retardo (`setTimeout`): Safari puede abortar una descarga cuya URL se revoca justo
  tras `click()`, y «Exportar todo» hace una por proyecto.
- **`persist()` que no responde (S6).** Si pasan 30 s sin que `persist()` resuelva se
  considera no pendiente para que el aviso único pueda salir (el pie siempre estuvo
  visible).

## Relación con la identidad (ADR-0011)

Sin cuentas en este cambio. El `ProjectId` (UUID v4) y el puerto `Vfs` son el
enganche de una sincronización futura, sin código de sincronización hoy.
`session.json.active` permite, al volver del login, **reabrir el proyecto activo**,
sin tocar el ADR-0011 («Identidad en escritorio y web»).
