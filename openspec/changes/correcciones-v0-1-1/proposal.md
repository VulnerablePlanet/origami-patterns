# Propuesta: correcciones de la v0.1.1

> Fase `sdd-propose`, backend `openspec`. Base: `exploration.md` (8dd858f) y decisiones del usuario del 2026-12-05. La v0.1.1 lleva SOLO este cambio; la asignación saldrá como v0.2.0.

## Intención

La verificación manual de la v0.1.0 dejó nueve defectos y pendientes fuera de los cambios archivados. La app instalada lee archivos del directorio actual y pierde el aviso de importación al arrancar. Los avisos salen cortados y con jerga, y abrir un proyecto falsea «modificado». El desinstalador deja la asociación huérfana y no es pasivo. Y quedan tres pruebas sin cerrar: la web en CI, el pánico y los secretos. Todo se corrige en la v0.1.1.

## Alcance

| # | Punto | Decisión vinculante |
|---|-------|---------------------|
| P1 | Migración de `origami-autosave.origami` desde el cwd | Solo con `cfg!(debug_assertions)`; extraer `legacy_dirs_from(cwd, exe_dir, include_cwd)` comprobable |
| P2 | Resumen de importación perdido al arrancar con un archivo fuera de la carpeta | Se conserva y se vuelca en la barra de estado del editor cuando el lote abre el proyecto; incluye notas de rejilla y papel |
| P3 | Avisos de la lista sin ajuste de línea y con jerga | Ajuste de línea + texto de usuario traducido en el CLIENTE (texto aprobado abajo); N×N sale de la rejilla REAL; corregir los ~22 espacios de `file_io.rs:1069` |
| P4 | Abrir/cerrar sin cambios sube `revision` y `modified_at` | Guardar bytes idénticos no sube ninguno de los dos, pero SÍ aplica la política de miniatura; sin «última apertura» |
| P5 | Desinstalador | Quitar `(default)` de `HKCU\Software\Classes\.origami` si es nuestro ProgID o vacío; `un.onInit` y páginas del desinstalador respetan `/P` |
| P6 | Web sin construir en CI | Job SEPARADO con `trunk` precompilado fijado por SHA256; comprueba `dist/client-<hash>.js`, `client-<hash>_bg.wasm` y los `figure-worker*` sin hash |
| P7 | Hook de pánico sin prueba real | Test de integración en proceso propio + guarda de que `main.rs` instala el hook |
| P8 | [USUARIO] Secretos | Revisión; NO rotar la clave de firma del feed salvo filtración (exigiría planificar la clave de reserva) |
| P9 | Acciones sin mantenimiento | `.github/dependabot.yml` mensual, agrupado, SOLO `github-actions` |

Texto aprobado para P3: «Este patrón no encaja en una rejilla regular: sus pliegues no caen en divisiones iguales del papel (es lo normal con ángulos como 22,5° o con diseños de árbol). Hemos puesto una rejilla de ayuda de N×N a la escala del patrón; no es la suya, y puedes cambiarla en el panel Rejilla. El imán a extremos, cruces y puntos medios funciona igual sin rejilla.»

### Fuera de alcance

- Auditoría de jerga del resto de avisos de importación (papel inferido, `faltan_pliegues`, asignación).
- Cambiar `editor-core` (`grid_inference.rs`, su `reason` técnico, su spec y sus tests).
- Corregir `APP_ASSOCIATE` en la instalación (el desinstalador tolera también los `_backup` ya envenenados).
- Retirar la migración heredada o preguntarla con UI; «última apertura»; rotación de claves.
- Dependabot para `cargo`; prueba del pánico sobre el binario oficial.
- C.4 y C.5 de `actualizacion-automatica` (tras publicar) y la asignación (v0.2.0).

## Capacidades

> Decisión del usuario (2026-12-05): NO se crean `legacy-autosave-migration`, `project-save-idempotence` ni `import-notices`; sus requisitos se reparten como sigue.

### Nuevas
- `project-store` (P1, P4): spec completa del dominio del almacén de proyectos. P1: la migración del autoguardado heredado `origami-autosave.origami` busca en el cwd SOLO en desarrollo; en release, solo rutas conocidas. P4: guardar bytes idénticos no sube `revision` ni `modified_at`, pero sí aplica la política de miniatura (contrato común std y web).

### Modificadas
- `pattern-import` (P3): los avisos de importación se ven completos con ajuste de línea; la nota de «sin rejilla» usa el texto aprobado, sin jerga ni dobles espacios, con el N×N de la rejilla REAL puesta. Se añade como requisitos ADDED (la spec base no cambia).
- `desktop-launch` (P2): «archivo fuera de la carpeta» concreta el aviso: el resumen (con notas) llega a la barra de estado del editor; con varios archivos no se abre ninguno y el resumen va a la lista.
- `desktop-packaging` (P5): «desinstalación que no toca datos» añade quitar el `(default)` propio o vacío de `.origami`; requisito NUEVO de desinstalación pasiva con `/P`.
- `ci-pipeline` (P6, P9): «los 9 jobs» pasa a «los 10 jobs» con el job de `trunk build --release` (trunk fijado por SHA256, comprueba artefactos de `dist/`); requisito NUEVO de Dependabot mensual y agrupado solo para `github-actions`.
- `desktop-logging` (P7): «hook de pánico» pasa de [P/M] a test de integración en proceso propio + guarda de cableado en `main.rs`.

Sin delta: `grid-inference` (el texto técnico de `editor-core` se conserva), `paper-inference`, `release-pipeline`, `update-notice`.

## Enfoque

- **P1**: `legacy_dirs()` delega en `legacy_dirs_from(…, cfg!(debug_assertions))`. RED: la función pura no existe.
- **P2**: campo `report_after_open` en el estado de proyectos cuando el lote abre; se vuelca en `adopt_opened` (tras `reset_session_resources`), concatenado con el aviso de solo lectura. Hay dos causas apiladas (descarte en `report_to_editor` + reinicio de `FileStatusRes`): arreglar solo la primera no basta. RED: test de arranque completo hasta `AppScreen::Editor`.
- **P3**: `paint_notices` con ajuste de línea; `file_io.rs` compone el texto aprobado con el N de la rejilla puesta y deja el `reason` técnico para el registro. RED: el `used_rect` de egui desborda; la nota contiene `denominador`/`ADR-`/dobles espacios.
- **P4**: en `Store::save` (`project-store`), bytes iguales ⇒ no reescribir ni tocar `meta`, sí miniatura. RED en `contract.rs` (std y web). Se renombra y cambia la semántica de `volver_sin_cambios_guarda_igualmente_para_regenerar_la_miniatura`: sigue enviando `Save` con miniatura, sin efecto en `meta`.
- **P5**: sustituir `APP_UNASSOCIATE` por `DeleteRegValue` (propio o vacío) o restauración (ajeno); `un.onInit` lee `/P`; `un.SkipIfPassive` en las páginas. Guardas de TEXTO en `packaging_guards` con copia mutada. La actualización pasiva NO se ve afectada: `PageReinstall` llama `SkipIfPassive` (`installer.nsi:220`), así que en modo pasivo no se ejecuta el desinstalador viejo.
- **P6**: job nuevo (p. ej. `client-trunk-build`) con el patrón SHA256 de `release.yml:179`, `trunk build --release` y comprobación de artefactos; `WF_JOBS_DE_CI` a 10. Coste medido en el primer CI. Cierra 1.9 y 9.4.
- **P7**: `client/tests/panic_log.rs` (`init_log_file` en tempdir, hook, `catch_unwind`); probable verde de primera ⇒ rojo forzado por mutación y documentado. Guarda de texto sobre `main.rs`.
- **P9**: `dependabot.yml` + guarda «existe y cubre solo `github-actions`».

## Lotes

| Lote | Puntos | Crates/áreas | Verificación |
|------|--------|--------------|--------------|
| A | P1 + P2 + P3 | `client` | `cargo test -p client` (por test) |
| B | P4 | `project-store` + test de `client` | `cargo test -p project-store` |
| C | P5 + P6 + P9 | `packaging/`, `.github/`, guardas en `client` | guardas + primer CI + prueba manual de P5 |
| D | P7 | `client/tests`, guardas | `cargo test -p client --test panic_log` |
| — | P8 | usuario, en paralelo | evidencia en `tasks.md` |
| Cierre | release v0.1.1 | — | prueba manual de P5 y de abrir con archivo externo |

STRICT TDD en A-D; push al terminar cada lote. Capas respetadas: ningún punto toca `engine` ni reimplementa geometría. WASM: P2-P4 tocan código compilado a wasm32 (cliente y `project-store` web); P1 y P7 son solo de escritorio.

## Áreas afectadas

| Área | Impacto |
|------|---------|
| `client/src/legacy_autosave.rs` | Modificado (P1) |
| `client/src/projects_ui.rs`, `projects_ui/paint.rs`, `file_drop.rs`, `app_screen.rs` | Modificado (P2, P3) |
| `client/src/file_io.rs` | Modificado (P3) |
| `project-store/src/store.rs`, `contract.rs`; `client/src/project_session.rs` (test) | Modificado (P4) |
| `packaging/nsis/installer.nsi` | Modificado (P5) |
| `.github/workflows/ci.yml`; `.github/dependabot.yml` | Modificado; Nuevo (P6, P9) |
| `client/tests/panic_log.rs`; `client/src/packaging_guards.rs` | Nuevo; Modificado (P5-P7, P9) |

## Riesgos

| Riesgo | Prob. | Mitigación |
|--------|-------|------------|
| P5: sintaxis NSIS errónea, solo visible al empaquetar; usuario sin poder desinstalar | Media | Ensayo de `release.yml` sin publicación; prueba manual obligatoria antes de publicar |
| P5: la causa del `(default)` es PROBABLE, no reproducida | Media | La prueba manual del usuario (instalar dos veces → desinstalar → `uninstall.exe /P`), con scripts del agente, la confirma |
| P5: en una reinstalación INTERACTIVA el desinstalador viejo (v0.1.0) sigue mostrando su confirmación | Baja | Molestia de UX conocida, no de la actualización pasiva; desaparece al instalar la v0.1.1 |
| P4: algún consumidor asume `revision` creciente tras cada `save` | Baja | Revisar llamadores de `Saved.meta`; contrato común std/web; test inverso (un cambio real SÍ sube) |
| P4: `save_project` no determinista ⇒ la idempotencia nunca se activa | Baja | Test del contrato con el mismo documento guardado dos veces |
| P2: test no determinista por el hilo de importación | Media | Bucle acotado `hasta(...)`, sin `sleep` |
| P3: `collapsing("Detalles")` convive mal con el ajuste de línea | Baja | Revisión visual en el lote A |
| P6: red externa (wasm-bindgen-cli, wasm-opt) y minutos de CI | Media | Job separado y en paralelo; coste medido y anotado |
| P9: un PR de Dependabot rompe la guarda de SHA/comentario | Baja | Las guardas ya aceptan el formato SHA + `# vX.Y.Z` |

## Plan de vuelta atrás

- **P4**: el cambio vive en `Store::save` y su test de contrato; revertir los commits del lote B restaura el guardado incondicional y el test original. Sin migración de datos: `meta.json` no cambia de formato, solo deja de tocarse cuando no hay cambios; no hay estado que deshacer.
- **P5**: si la prueba manual falla, la v0.1.1 NO se publica (puerta). Revertir los commits de `installer.nsi` del lote C devuelve la plantilla de la v0.1.0 (comportamiento conocido: `(default)` huérfano, inofensivo). Si un defecto llegara a publicarse: reparación manual documentada (`reg delete HKCU\Software\Classes\.origami /ve /f` y borrar `%LOCALAPPDATA%\Programs\Origami Patterns`) y v0.1.2 con la plantilla anterior. Los datos del usuario no se tocan en ningún caso (guarda `desinstalar_nunca_borra_datos_del_usuario`).
- **P6/P9**: revertir el job o el archivo; no afectan al producto.
- **P1-P3, P7**: revertibles por lote, sin estado persistente.

## Dependencias

- Lotes independientes; dentro de A, P2 y P3 comparten el flujo de avisos (van juntos).
- Puerta de publicación: la v0.1.1 NO se publica sin la prueba manual de P5. Después: C.4 (E2E v0.1.0→v0.1.1, incluye el punto 3 de la 7.7) y C.5 de `actualizacion-automatica`.

## Criterios de éxito

- [ ] En release, `legacy_dirs_from(_, _, false)` no incluye el cwd; en debug sí, y primero.
- [ ] Arrancar con un `.fold` externo deja «Se importó una copia de «…»» (y su nota de rejilla) en el `FileStatusRes` del editor; con dos archivos, nada se filtra al editor.
- [ ] Un aviso de 300 caracteres no supera un ancho de 400 px; la nota de rejilla no contiene `denominador`, `tolerancia`, `ADR-` ni dobles espacios, y su N×N coincide con la rejilla aplicada.
- [ ] Guardar dos veces el mismo documento deja `revision` y `modified_at` iguales y aplica la miniatura (std y web).
- [ ] Guardas de P5 rojas contra la plantilla actual y verdes tras el cambio; prueba manual: tras desinstalar no queda `(default)` en `.origami` y `uninstall.exe /P` no muestra UI.
- [ ] Primer CI con el job de trunk en verde, artefactos comprobados y coste anotado.
- [ ] `panic_log` verde, y rojo bajo mutación; 9.1 cerrada con la salvedad del binario oficial.
- [ ] Evidencia de P8 en `tasks.md`; `dependabot.yml` con su guarda.
- [ ] v0.1.1 publicada tras pasar la puerta.

## Procedencia

- `openspec/changes/archive/2026-12-05-instalador-escritorio/`: tareas 0.2, 1.9, 2.7, 9.1 (pánico trasladado), 9.2, 9.4; `verify-report.md` §10.
- `openspec/changes/archive/2026-12-05-migracion-github/`: tarea 4.12.
- `openspec/changes/actualizacion-automatica/`: C.4 y C.5 (siguen allí).
- `openspec/changes/correcciones-v0-1-1/exploration.md` (8dd858f).
