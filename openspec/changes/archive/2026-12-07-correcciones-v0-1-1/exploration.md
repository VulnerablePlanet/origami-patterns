# Exploración: correcciones-v0-1-1

> Fase `sdd-explore`, backend `openspec`. Solo lectura de código: no se ha compilado ni ejecutado nada. Base: `origin/staging` 038311d. Las «pistas medidas» de la propuesta se han VERIFICADO contra el código; donde no se pudo verificar sin ejecutar (instalador real), se dice.

## Resumen ejecutivo

| # | Punto | Causa raíz | Veredicto |
|---|-------|-----------|-----------|
| 1 | Migración desde el cwd | `legacy_dirs()` incluye siempre `current_dir()` | CONFIRMADA |
| 2 | Aviso de importación perdido al arrancar | DOS causas apiladas: `report_to_editor` lo descarta y, aunque no lo hiciera, `adopt_opened` reinicia `FileStatusRes` | CONFIRMADA (y ampliada) |
| 3 | Avisos sin ajuste de línea + jerga | `ui.horizontal` (no envuelve) y texto técnico de `editor-core` mostrado tal cual | CONFIRMADA (+ un defecto de espacios en el literal) |
| 4 | Abrir/cerrar sin cambios sube `revision` | `leave_step` guarda SIEMPRE al volver (decisión DELIBERADA, con test que la defiende) y `Store::save` no es idempotente | CONFIRMADA, pero NO es un olvido: es un diseño a corregir |
| 5 | Desinstalador | (a) `APP_ASSOCIATE` guarda su propia clase como `_backup` en reinstalaciones y `APP_UNASSOCIATE` la restaura; (b) `PassiveMode` nunca se lee en el desinstalador | (a) PROBABLE por código, sin reproducir; (b) CONFIRMADA |
| 6 | `trunk build` en CI | El job solo hace `cargo build --target wasm32-unknown-unknown` | CONFIRMADA |
| 7 | Prueba real del pánico | El hook solo se instala en release (`main.rs`) | Sin bug; hay vía de test barata |
| 8 | Secretos | Tarea del usuario | — |
| 9 | Dependabot | No existe `.github/dependabot.yml` | Opcional |

---

## 1. Migración heredada desde el directorio actual

**Estado actual.** `client/src/legacy_autosave.rs:98-109` `legacy_dirs()` devuelve `[current_dir(), carpeta del ejecutable]`. `start_migration` (línea ~118) la llama sin condiciones desde `client/src/projects_startup.rs:102` (`install_root`, rama `StartupRoot::Ready`), es decir en CADA arranque de escritorio. `collect_sources` hace `canonicalize` (de ahí el `origin` `\\?\C:\...` en `migrated.json`) y el almacén importa como «Recuperado» una vez por (origen, huella).

**Causa raíz CONFIRMADA.** La búsqueda en el cwd es incondicional. Contexto histórico: el editor ANTERIOR a los proyectos escribía `origami-autosave.origami` junto al cwd (`client/tests/schedules.rs:272` documenta que ya no se escribe). `v0.1.0` es la primera versión publicada (único tag) y nunca escribió ese archivo: solo pueden tenerlo builds de desarrollo. En el `.exe` instalado, el cwd es arbitrario (un shell, o la carpeta del documento al abrir un `.origami` con doble clic), así que la app lee un archivo cuyo origen no controla. La carpeta del ejecutable instalado (`%LOCALAPPDATA%\Programs\Origami Patterns`) nunca lo contiene.

**Importante**: el cwd SÍ importa en desarrollo: con `cargo run` el cwd es la raíz del repo (donde estaba el archivo) y el exe vive en `target/debug`.

**Opciones.**

| Opción | Pros | Contras | Tamaño |
|--------|------|---------|--------|
| A. Cwd solo con `cfg!(debug_assertions)`; en release solo la carpeta del ejecutable | Cambio mínimo; conserva la recuperación para el desarrollador; el instalado deja de leer rutas arbitrarias | Código con dos comportamientos (ya hay precedente: `ORIGAMI_UPDATE_TEST_*` solo en debug) | XS |
| B. Retirar la migración de escritorio (dejar la web) | Menos superficie; nadie fuera del desarrollo tiene el archivo | Rompe PM-MIG-1 (spec/ADR archivados) y la recuperación del propio desarrollador | S + delta de spec |
| C. Preguntar al usuario («se encontró un autoguardado antiguo en X, ¿importar?») | Respeta el control; funciona en cualquier build | UI nueva, estado nuevo, más tests para un caso que casi nadie tiene | M |
| D. Lista de rutas conocidas de versiones antiguas | Explícita | No hay rutas conocidas: el archivo era relativo al cwd, por definición | — (no viable) |

**Recomendación: A.** Es la corrección más pequeña que elimina el comportamiento en producción sin perder la ayuda al desarrollador.

**Test en ROJO.** Hoy `legacy_dirs()` no tiene parámetros y lee el entorno: no es comprobable. RED: extraer `legacy_dirs_from(cwd: Option<PathBuf>, exe_dir: Option<PathBuf>, include_cwd: bool) -> Vec<PathBuf>` y probar que con `include_cwd = false` el resultado es solo la carpeta del exe y que con `true` va primero el cwd (falla porque la función no existe; el rojo real es que el test "release no incluye el cwd" no puede compilar/pasar con el código actual). Más una guarda de que `legacy_dirs()` pasa `cfg!(debug_assertions)`. Test de integración opcional con `tempfile`: un `origami-autosave.origami` en un cwd simulado no produce fuentes con `include_cwd = false`.

**Riesgos.** Quien tenga el archivo en un cwd de release deja de recuperarlo (aceptable: nadie, ver arriba). `migrated.json` del usuario que lo provocó queda con un origen espurio: limpieza manual, no de código.

---

## 2. Aviso de importación perdido al arrancar con un archivo fuera de R

**Flujo real (verificado).**
1. `dispatch_launch_args` (`client/src/launch_args.rs:194-221`) clasifica los argumentos y llama `drop.start_reading_launch(plan.imports, plan.open_after_import)`. Un solo archivo ⇒ `open_after_import = true`.
2. El importador termina el lote en `import_finished_if_done` (`client/src/projects_ui.rs:1021-1064`): fija `open_after_import = Some(id)` y construye el resumen en `said`; hace `self.import_report = Some(texto)` (para el editor) y `push_notice(...)` (para la lista).
3. `report_to_editor` (`client/src/file_drop.rs:205-214`) toma `take_import_report()` SIEMPRE y solo lo escribe en `FileStatusRes` si `screen == Editor`. En ese momento la pantalla sigue siendo `Projects`: el resumen se consume y se tira.
4. `open_after_import` (sistema de `LaunchArgsPlugin`) llama `open_project`, que es asíncrono (lectura en el almacén); la transición a Editor ocurre después, en `First` (`apply_screen_transition`, `app_screen.rs:196-224`).
5. Los avisos de la lista (`push_notice`) solo se pintan en `projects_ui/paint.rs` (`paint_notices`). En el editor, `update_toasts_ui` pinta solo los avisos de ACTUALIZACIÓN (`paint_update_toasts`).

**Hallazgo adicional (la propuesta solo mencionaba la causa 1).** Aunque `report_to_editor` conservara el resumen, **entrar al editor lo borraría**: `apply_screen_transition` ejecuta `reset_session_resources` (la lista `for_each_session_resource!` incluye `FileStatusRes`, `app_screen.rs:171-174`) y luego `adopt_opened` hace `FileStatusRes.0 = message` (`projects_ui.rs:2015`), donde `message` solo lleva el aviso de «solo lectura» (`projects_ui.rs:1156`). Un arreglo que solo toque `report_to_editor` seguiría fallando. Hay que inyectar el resumen en `adopt_opened`/`PendingOpen.message`, o en un sistema que corra DESPUÉS de la transición.

**Causa raíz CONFIRMADA** (dos eslabones: descarte en pantalla `Projects` + reinicio del estado de sesión al entrar).

**Tests cercanos.** `projects_ui/tests_import_hilo.rs` prueba el despacho de arranque y que `open_after_import` queda fijado (líneas ~99-135 y 182) pero no mira la pantalla ni `FileStatusRes`. `app_screen.rs` tiene `soltar_un_archivo_en_el_editor_...` (línea ~1285), que prueba el caso arrastrar-desde-el-editor (ahí SÍ funciona) pero no el de arranque. `tests_avisos.rs` es de acumulación/caducidad de avisos de la lista.

**Enfoques.**

| Enfoque | Pros | Contras | Tamaño |
|---------|------|---------|--------|
| A. Guardar el resumen en un campo `report_after_open` del estado de proyectos cuando `open_it` es cierto y volcarlo en `adopt_opened` (concatenado con el aviso de solo lectura) | Único punto donde el estado ya está limpio; no hay carrera de orden de sistemas; el resumen de un arrastre en la lista sigue descartándose (no sale «más tarde en otra pantalla», que es la invariante del comentario de `report_to_editor`) | Un campo más en `ProjectsScreenRes`; hay que decidir qué pasa si el proyecto no se abre | S |
| B. Hacer que `report_to_editor` no consuma el resumen si hay `open_after_import` pendiente y reaplicarlo tras la transición | Cambio local | Depende del orden de sistemas respecto a `apply_screen_transition` y del reinicio de `FileStatusRes`: frágil | S, riesgo medio |
| C. Pintar los avisos de la lista también en el editor | Cubre otros casos futuros | Cambia UX más allá del defecto; avisos con botón «Abrir» no tienen sentido en el editor | M |

**Recomendación: A.**

**Test en ROJO (camino de arranque completo).** En `app_screen.rs` `tests` (reutiliza `app_en_proyectos`, `hasta_el_editor`, `almacen`): app con `ProjectsPlugin + ProjectSessionPlugin + FileDropPlugin + LaunchArgsPlugin`, `FolderSettingsRes` con raíz distinta, un `.fold` válido fuera de la raíz en un `tempdir`, `LaunchArgsRes::new(vec![ruta])`; actualizar hasta `AppScreen::Editor(_)`; afirmar `FileStatusRes.0` contiene `Se importó una copia de «<nombre>»`. Rojo real hoy: `FileStatusRes` es `None`. Segundo test: con DOS archivos (se queda en la lista) el resumen NO aparece luego en el editor al abrir uno a mano (invariante de no-fuga). Tercer test: el archivo con nota (p. ej. rejilla) lleva el aviso al editor.

**Riesgos.** El hilo de lectura/planificación hace el test no determinista si se espera con `sleep`; seguir el patrón `hasta(...)` con bucle acotado (ya usado). La concatenación con el mensaje de solo lectura debe cubrirse.

---

## 3. Avisos de la lista: sin ajuste de línea y con jerga

**Estado actual.**
- `client/src/projects_ui/paint.rs:46-71` `paint_notices`: cada aviso va en `ui.horizontal(|ui| { colored_label; botón «Abrir»; botón «×» })`. En egui, un `horizontal` no envuelve etiquetas (modo `Extend`), de ahí el recorte al borde.
- La nota de rejilla nace en `editor-core/src/grid_inference.rs:151-160` (`reason: "coordenada {c:.6} no ajusta a ninguna fracción con denominador ≤ {MAX_DENOMINATOR} dentro de la tolerancia — límite geométrico (p. ej. un pliegue a 22.5°, ADR-0006), no un fallo"`) y la compone `client/src/file_io.rs:1045-1078`, que la envuelve en `"{alcance} ({motivos}){puesta} — y el snap de extremo/intersección/punto medio funciona sin rejilla"`. En la lista se antepone `«nombre»: ` (`projects_ui.rs:1013-1018`).
- **Defecto extra**: el literal de `file_io.rs:1069` contiene una racha de ~22 espacios en mitad de la frase (`no es su rejilla:                      el patrón`): falta el `\` de continuación de línea de Rust. En egui los espacios NO se colapsan.

**Restricciones.** El texto técnico de `editor-core` está protegido por la spec `grid-inference` («explicarlo como límite geométrico, no fallo») y por el test de `grid_inference.rs:454`. Los tests del cliente (`file_io.rs:1790`, `2131`) exigen `"escala"`, `"no es su rejilla"` y `"sin rejilla"`. Por tanto: NO cambiar la cadena de `editor-core`; traducir en el cliente.

**Enfoques.**

| Enfoque | Pros | Contras | Tamaño |
|---------|------|---------|--------|
| A. Ajuste: `horizontal_wrapped` (o etiqueta con `.wrap()` y los botones en un `right_to_left`) | Trivial | Con `horizontal_wrapped` los botones saltan de línea tras el texto largo: aceptable | XS |
| B. Jerga: añadir a `GridNote::NoGridDetected` una causa tipada (`enum GridCause { NoFraction, LcmOverflow }`) y que el cliente componga la frase de usuario | El mensaje de usuario deja de depender de parsear texto; `reason` técnico se conserva para logs/spec | Toca `editor-core` (API pública) y sus tests | S-M |
| C. Jerga: reescribir solo el texto del cliente (`file_io.rs`), descartando `reason` del aviso y dejándolo para el registro | No toca editor-core | Pierde el dato de qué eje/coordenada (que sí ayuda al diagnóstico) salvo que se loguee | S |

**Recomendación: A + C** (y B solo si se quiere conservar el eje). Propuesta de texto para el usuario (sin «denominador», «tolerancia», «m.c.m.» ni «ADR»):

> «Este patrón no encaja en una rejilla regular: sus pliegues no caen en divisiones iguales del papel (es lo normal con ángulos como 22,5° o con diseños de árbol). Hemos puesto una rejilla de ayuda de 8×8 a la escala del patrón; no es la suya, y puedes cambiarla en el panel Rejilla. El imán a extremos, cruces y puntos medios funciona igual sin rejilla.»

Conviene revisar de paso las demás cadenas de `avisos.push` del mismo flujo (`papel inferido de la caja envolvente…`, `faltan_pliegues`, `avisos_de_asignacion`) con el mismo criterio de jerga; no se han auditado una a una.

**Test en ROJO.**
- Ajuste: con `egui::Context::default()` + `ctx.run(RawInput{ screen_rect: 400×300 }, …)` (patrón ya usado en `folder_settings/tests_panel.rs:87` y `editor_panels.rs:1211`), pintar `paint_notices` con un aviso de 300 caracteres dentro de un `CentralPanel` y afirmar que `ctx.used_rect().right() <= 400`. Hoy se desborda: rojo real.
- Jerga: `parse_incoming` sobre el `.cp` de 22.5° de `ningun_aviso_del_import_se_traga` y afirmar que la nota NO contiene `denominador`, `tolerancia`, `ADR-` ni dobles espacios, y SÍ `rejilla`. Rojo hoy.
- Doble espacio: `assert!(!nota.contains("  "))`.

**Riesgos.** `ui.collapsing("Detalles")` bajo cada aviso convive mal con `horizontal_wrapped`: probar visualmente. El cambio de texto toca tests que buscan subcadenas (`escala`, `no es su rejilla`): mantenerlas o actualizarlas a la vez.

---

## 4. Abrir y cerrar sin cambios sube `revision` y `modified_at`

**Estado actual.** `ProjectSessionRes::leave_step` (`client/src/project_session.rs:756-805`): para `AfterLeave::ToProjects`, `nothing_at_risk` solo vale para `then.exits()`; el resto cae a `save_request(document, view, ThumbPolicy::regenerate(), true)` SIN mirar `is_dirty`. Después `Store::save` (`project-store/src/store.rs:487-530`) reescribe `project.origami` (bytes idénticos), hace `meta.revision += 1` y `meta.modified_at = now`. El autoguardado periódico SÍ comprueba `is_dirty` (`tick`, línea 524); la salida no.

**Causa raíz CONFIRMADA, y es DELIBERADA.** El test `volver_sin_cambios_guarda_igualmente_para_regenerar_la_miniatura` (`project_session.rs:2004`) fija este comportamiento: se guarda al salir para regenerar la miniatura. El coste colateral: la lista ordena y muestra `modified_at` (`projects_view.rs:212`, `projects_ui.rs:1850`), así que abrir un proyecto lo marca como «modificado hace un momento» y lo sube al primer puesto sin haberlo tocado. Eso es información falsa, no cosmética.

**Enfoques.**

| Enfoque | Pros | Contras | Tamaño |
|---------|------|---------|--------|
| A. Idempotencia en el almacén: en `Store::save`, si los bytes nuevos == los actuales, NO escribir, NO subir `revision`/`modified_at`, pero SÍ aplicar la política de miniatura | Un solo sitio; lo cubre el contrato compartido (`project-store/src/contract.rs`, que ejecutan los almacenes std y web); protege también cualquier otro llamador | Hay que confirmar que `save_project` es determinista (el usuario midió `project.origami` idéntico) y que el contrato de `Saved.meta` sigue valiendo | S |
| B. En el cliente: si `!dirty` al salir, no enviar `Save`; la miniatura se regenera solo si falta o está obsoleta, con una petición nueva que no toque `meta` | Evita incluso la escritura de la miniatura | Petición nueva en `StoreRequest`/servicio/web_logic; hay que saber si la miniatura existe (¿`has_thumb` en meta?) | M |
| C. Mantener el guardado y no tocar `modified_at` cuando no hay cambios de contenido | Mínimo | Deja `revision` subiendo; semántica rara | S |

**Recomendación: A.** Es de la capa correcta (el almacén es dueño de `revision`/`modified_at`) y deja la rama de miniatura de `leave_step` intacta. Hay que cambiar el nombre/semántica del test `volver_sin_cambios_guarda_igualmente_…`: sigue enviando `Save` con miniatura, pero ya no tiene efecto en `meta`.

**Test en ROJO.** En el contrato (`project-store/src/contract.rs`, junto a los de `revision`, línea ~444/672): crear, guardar un documento, volver a guardar el MISMO documento con `ThumbPolicy::regenerate()` y afirmar `revision` y `modified_at` iguales a los del primer guardado (con reloj de prueba que avanza) y huella igual. Rojo hoy: `revision` sube a 2. Test del cliente (e2e de sesión): abrir → volver sin tocar → `meta.revision` no cambia. Y el inverso: un cambio real SÍ sube `revision`.

**Riesgos.** Cambio de contrato visible para quien lea `Saved.meta`; revisar los que asumen `revision` creciente tras cada `save`. La vista (`view_prefs`) cuenta como contenido: si cambia solo el encuadre, los bytes difieren y se guarda (correcto: `un_cambio_solo_de_vista_tambien_cuenta`).

---

## 5. Desinstalador NSIS

**Estado actual.** Plantilla propia `packaging/nsis/installer.nsi` (la base de cargo-packager 0.11.8 es `installer-0.11.8.nsi`, de referencia). Guardas en `client/src/packaging_guards.rs` (p. ej. `desinstalar_nunca_borra_datos_del_usuario`, `el_desinstalador_itera_las_extensiones_de_cada_asociacion`), que leen el texto de la plantilla.

**5a. `(default)` de `.origami` huérfano.** El desinstalador (`installer.nsi:603-616`) lee el predeterminado y, si es nuestra clase, llama `APP_UNASSOCIATE`. Esa macro (verificada en `cargo-packager-0.11.8/src/package/nsis/FileAssociation.nsh:108-114`) hace `ReadRegStr $R0 … "<clase>_backup"` y `WriteRegStr … "" "$R0"`. `APP_ASSOCIATE` (líneas 68-80) guarda como `<clase>_backup` el predeterminado ACTUAL **sin comprobar si ya es nuestra clase**. Consecuencia: en una reinstalación o actualización (el predeterminado ya es `OrigamiPatterns.Project`) el backup pasa a ser nuestra propia clase; al desinstalar se restaura `(default) = OrigamiPatterns.Project` aunque la clave de la clase se borre. Incluso en una primera instalación limpia, el backup es cadena vacía y se escribe un `(default)` vacío en vez de quitar el valor. Encaja con lo medido. **Estado: PROBABLE por lectura de código; NO reproducido** (requiere instalar dos veces y desinstalar con el instalador real, tarea manual).

Enfoque recomendado: no usar `APP_UNASSOCIATE`; en el desinstalador, tras leer el backup: si está vacío o es nuestra clase → `DeleteRegValue SHCTX "Software\Classes\.origami" ""`; si es otra clase → restaurarla. Y en la instalación, no sobrescribir un `_backup` válido con nuestra propia clase (`APP_ASSOCIATE` se puede sustituir por escrituras explícitas). Alternativa: solo corregir el uninstall (más pequeño; el backup envenenado ya instalado en máquinas existentes se tolera igual con la regla «si es nuestra clase, borrar»). **Recomiendo corregir solo el desinstalador con esa regla**: cubre también los backups ya envenenados.

**5b. `uninstall.exe /P` no es pasivo.** `Var PassiveMode` se rellena SOLO en `.onInit` (`installer.nsi:368-372`). `un.onInit` (576-583) no lee `/P`, y las páginas del desinstalador (`MUI_UNPAGE_CONFIRM`, `MUI_UNPAGE_INSTFILES`, 336-339) no tienen la función `SkipIfPassive` (que sí tienen las del instalador). Al final de la sección se lee `/P` otra vez para `SetAutoClose`, pero la página de confirmación ya salió. **CONFIRMADA por código.** Esto importa también para actualizar: el instalador lanza al desinstalador viejo con `ExecWait '$R1 /P _?=$4'` (línea 283) y espera que no muestre UI.

Enfoque: `un.onInit` parsea `/P` y marca `PassiveMode`; `!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive` antes de `MUI_UNPAGE_CONFIRM`; `CheckIfAppIsRunning` ya respeta `PassiveMode` (línea 436) pero hay que comprobar que en el desinstalador la variable vale lo correcto. Cuidado: las funciones del desinstalador deben llamarse `un.…`.

**Test en ROJO (guardas, texto de la plantilla).** Funciones puras sobre el texto (patrón del módulo: cada regla se prueba contra la plantilla real y contra una COPIA MUTADA):
- «el desinstalador no usa `APP_UNASSOCIATE` para `.origami` y contiene `DeleteRegValue SHCTX "Software\Classes\.{{ext}}" ""`» (rojo hoy: usa la macro).
- «`un.onInit` contiene `GetOptions $CMDLINE "/P"`» y «existe `MUI_PAGE_CUSTOMFUNCTION_PRE un.…` antes de `MUI_UNPAGE_CONFIRM`» (rojo hoy).
Límite de honestidad: son guardas de TEXTO. El comportamiento real solo se prueba instalando dos veces/desinstalando con `/P` en una máquina Windows; eso es una tarea [USUARIO] de la tarea de verificación (como la 9.2).

**Tamaño.** M (plantilla + 3-4 guardas + verificación manual). **Riesgos.** NSIS es sensible a la sintaxis: un error no se ve hasta empaquetar (el CI de `release` es el único que compila el instalador). Un cambio mal hecho puede dejar al usuario sin poder desinstalar; por eso la verificación manual es obligatoria antes de publicar.

---

## 6. `trunk build` en el CI

**Estado actual.** Job `client-wasm-build` (`.github/workflows/ci.yml:134-158`): `cargo build --target wasm32-unknown-unknown -p client` y nada más. El `dist/` web nunca se genera en CI. `client/index.html` declara DOS artefactos de Trunk: el cliente (`data-trunk rel="rust"`, con hash en el nombre) y el worker de la figura (`figure-worker`, `data-type="worker" data-loader-shim`, SIN hash: `figure-worker.js`, `figure-worker_bg.wasm`, `figure-worker_loader.js`). Hay también `figure-worker-wasm-build` aparte. La versión de trunk local es 0.21.14. `Cargo.lock` fija `wasm-bindgen 0.2.126`; trunk descarga el `wasm-bindgen-cli` correspondiente en tiempo de ejecución (red).

**Enfoque recomendado.** Paso nuevo en `client-wasm-build` (o job propio `client-trunk-build`), tras el `cargo build`:
1. Instalar trunk con versión FIJADA: `cargo install trunk --locked --version <X>` (patrón ya usado en `release.yml:77,119` para `cargo-about` y `cargo-packager`) o binario precompilado verificado por SHA256 (patrón `release.yml:179`). `cargo install` compila trunk: del orden de 5-10 min la primera vez; con `Swatinem/rust-cache` o `actions/cache` sobre `~/.cargo/bin` se amortiza. El binario precompilado cuesta segundos pero exige fijar URL + SHA256 y mantenerlos.
2. `cd client && trunk build --release` (el README documenta `--release` para el deploy; en debug el wasm es mucho mayor).
3. Comprobar con un `ls`/glob que existen `dist/client-*.js` y `dist/client-*_bg.wasm` (exactamente uno de cada), `dist/figure-worker.js`, `dist/figure-worker_bg.wasm`, `dist/figure-worker_loader.js` y `dist/index.html`.

**Coste estimado** (a medir en el primer run): +4-8 min con caché caliente (compilación wasm release del cliente Bevy + `wasm-opt` + descarga de wasm-bindgen-cli/wasm-opt); +12-18 min en frío con `cargo install trunk`. El job ya tiene 60 min de tope. Alternativa para no alargar el camino crítico: job separado en paralelo con `needs: []`.

**Guarda.** En `packaging_guards.rs`, sección de `ci.yml` (helpers `wf_job`, `wf_comandos`, `ok_en_ci`, con copia mutada): «el job que contiene `trunk build` instala trunk con `--locked --version` o `sha256sum -c`, ejecuta `trunk build --release` y comprueba `client-*.js` y `client-*_bg.wasm`». Y que `WF_JOBS_DE_CI` (hoy 9) se actualice si se crea job nuevo. RED: la guarda falla contra el `ci.yml` actual (no hay `trunk`).

**Riesgos.** Red externa en CI (descarga de wasm-bindgen-cli, wasm-opt): fallos intermitentes. `rustup toolchain install` con el target wasm ya cubre `wasm32-unknown-unknown` vía `rust-toolchain.toml`. Disco: ya se libera espacio, pero un build release de Bevy en wasm pesa; vigilar el `du -sh target` existente.

---

## 7. Prueba real del pánico en el registro

**Estado actual.** `logging::install_panic_hook` (`client/src/logging.rs:152-168`) escribe `panic_report` en el registro global (`LOG_FILE`, un `OnceLock<Mutex<File>>`) y encadena el hook previo. `main.rs:14-18` solo lo instala en `not(debug_assertions)` y solo si `init_log_file` salió bien. Hay tests de `panic_report` (puro) pero ninguno que instale el hook y mire el archivo (`git grep install_panic_hook` solo da `main.rs` y `logging.rs`). La nota del encargo se confirma: el «registro vacío» fue un artefacto de medición; no es un bug.

**Opciones.**

| Opción | Pros | Contras | Tamaño |
|--------|------|---------|--------|
| A. Test de integración en proceso propio (`client/tests/panic_log.rs`): `init_log_file` en un `tempdir`, `install_panic_hook()`, `catch_unwind(|| panic!("sentinela"))`, leer el archivo y afirmar mensaje + ubicación + «backtrace» | Prueba REAL del camino completo hook→`LogWriter`→archivo sin tocar el binario; sin variables ocultas; cada archivo de `tests/` es su propio proceso, así que el estado global (`LOG_FILE`, hook) no contamina otros tests | No prueba el cableado de `main.rs` (release) | S |
| B. Variable de entorno oculta en release que provoque un pánico | Prueba el binario oficial de extremo a extremo | Es justo lo que las guardas de release evitan (`check_binary` prohíbe `ORIGAMI_UPDATE_TEST_*` en el exe; habría que abrir una excepción); superficie de ataque/soporte; el hook solo existe en release | M, y contradice la política |
| C. Nada (se cubre con `panic_report` + revisión) | Cero coste | La tarea 9.1 queda abierta; nadie ha visto el hook escribir | — |

**Recomendación: A**, más una guarda de texto en `packaging_guards` (patrón de `main_conserva_el_subsistema_windows_en_release`) que exija que `main.rs` llame `install_panic_hook` tras `init_log_file(...).is_ok()` en la rama release. Con eso el único eslabón sin prueba es el binario oficial, que se acepta explícitamente.

**Test en ROJO.** El propio test A sería el RED si `install_panic_hook` tuviera un fallo (p. ej. orden del `previous(info)`); hoy probablemente nacería en verde, lo cual es información útil que el apply debe registrar como «verde de primera, mutación comprobada»: forzar el rojo quitando la línea `w.write_all` del hook y viendo que el test cae. Atención: `LOG_FILE.set` solo vale una vez por proceso, de ahí el archivo de `tests/` aparte.

---

## 8. [USUARIO] Revisión/rotación de secretos

Tarea del usuario, no de código: revisar qué secretos existen (clave privada de firma del feed de actualización, tokens del repo, claves de despliegue del espejo GitLab, credenciales del runner/CI), cuáles pudieron exponerse mientras el repo era privado/mirror o al hacerse `PUBLIC` (el 2026-12-05 solo hay evidencia de `gitleaks: 0 hallazgos` sobre el árbol), y rotar los que corresponda. Debe constar la evidencia (fecha, qué se revisó, qué se rotó) en `tasks.md`. Ojo: rotar la clave de firma del feed obliga a que la app instalada confíe en la nueva (`packaging/keys/principal.pub` / `reserva.pub`): coordinar con el diseño de actualización antes de tocar nada.

---

## 9. Opcional: `.github/dependabot.yml` (`github-actions`)

**Estado actual.** No existe. Todos los `uses:` están fijados por SHA de 40 hex con comentario `# vX.Y.Z` (17 `checkout`, 7 `rust-cache`, 7 `download-artifact`, 5 `upload-artifact`, 3 `cache`), y hay guarda que lo exige (`packaging_guards.rs:~1804`).

| | Pros | Contras |
|---|------|---------|
| Añadirlo (`package-ecosystem: github-actions`, semanal, agrupado) | Dependabot mantiene los SHA y el comentario de versión (soporta ese formato); las acciones fijadas por SHA no se actualizan solas y quedan obsoletas; el repo es público | PRs recurrentes que pasan por el CI de ~minutos; un PR que sube una acción puede romper una guarda de texto del CI; ruido para un mantenedor único |
| No añadirlo | Cero ruido | Las actualizaciones de seguridad de las acciones dependen de acordarse |

**Recomendación (sujeta a decisión del usuario):** añadirlo con frecuencia mensual y `groups` para un único PR; el coste es una guarda `existe y cubre github-actions` (S). El ecosistema `cargo` queda fuera de este cambio.

---

## Agrupación recomendada en lotes

Orden por independencia y riesgo (cada lote = commits propios, STRICT TDD, push al terminar el lote):

1. **Lote A — cliente, pantalla de proyectos/arranque (P2 + P3 + P1).** Archivos comunes: `projects_ui.rs`, `projects_ui/paint.rs`, `app_screen.rs`, `file_io.rs`, `legacy_autosave.rs`. P1 es XS e independiente; P2 y P3 comparten el flujo de avisos de importación (si no se hacen juntos, P3 puede romper el texto que P2 verifica).
2. **Lote B — almacén (P4).** Toca `project-store` (contrato) + un test de cliente. Aislado y con riesgo de contrato: merece su lote y verificación propia (`cargo test -p project-store`).
3. **Lote C — empaquetado y CI (P5 + P6 + P9).** Todo `packaging/` y `.github/` más sus guardas en `packaging_guards`. P5 exige verificación manual del instalador real antes de publicar.
4. **Lote D — registro de pánico (P7).** Un test de integración y una guarda; independiente de todo.
5. **P8** corre en paralelo, a cargo del usuario.
6. **Cierre:** versión 0.1.1, release, verificación manual (reinstalar, desinstalar, `/P`, abrir con archivo externo).

Dependencias reales: ninguna entre lotes salvo A (P2↔P3). C y D no tocan código de producción del cliente (D toca `tests/` y guardas).

## Preguntas abiertas para el USUARIO (no decididas aquí)

1. **P1:** ¿Opción A (cwd solo en debug), B (retirar la migración de escritorio) o C (preguntar al usuario)? ¿Existe alguien más, además del desarrollo, con un `origami-autosave.origami`? (v0.1.0 es la primera versión pública.)
2. **P2:** ¿Qué debe verse en el editor tras abrir un archivo externo: solo el texto en la barra de estado (alcance mínimo) o un aviso visible igual que en la lista? ¿Debe incluir también las notas (rejilla, papel inferido)?
3. **P3:** ¿Apruebas la redacción propuesta de la nota de rejilla? ¿Se audita el resto de cadenas de aviso de importación en este cambio o solo la de rejilla?
4. **P4:** ¿Está bien que abrir un proyecto sin tocarlo NO cambie «modificado»/orden en la lista (opción A)? ¿Necesitas conservar un «última apertura» aparte (hoy no existe)?
5. **P5:** ¿Basta corregir el desinstalador (tolerando backups ya envenenados) o quieres también cambiar la instalación para no escribir `_backup` propio? ¿Quién hace la prueba manual de instalar dos veces → desinstalar → `/P`?
6. **P6:** ¿Trunk instalado con `cargo install --locked` (lento, sin dependencias externas) o binario precompilado con SHA256 (rápido, más mantenimiento)? ¿Job separado o dentro de `client-wasm-build`? ¿Aceptas +4-8 min por ejecución en CI?
7. **P7:** ¿Se acepta el test de integración (opción A) como sustituto de la prueba real sobre el binario oficial, dejando la 9.1 cerrada con esa salvedad?
8. **P8:** ¿Cuándo y qué revisarás/rotarás? ¿Entra la rotación de claves de firma del feed en la v0.1.1 o se difiere?
9. **P9:** ¿Dependabot sí/no, y con qué frecuencia?
10. **Alcance de versión:** ¿v0.1.1 solo si P5 queda verificado a mano, o se publica sin esa verificación?
