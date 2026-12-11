# Informe de archivo: interpretar-y-asignar-pliegues

**Cambio**: interpretar-y-asignar-pliegues
**Archivado**: 2026-12-10
**Estado**: COMPLETO CON AVISOS (verify-report: PASS WITH WARNINGS, sin CRITICAL).
**Almacén de artefactos**: openspec (engram: topic_key `sdd/interpretar-y-asignar-pliegues/archive-report`)
**Código**: ya integrado en `staging` (PR #11 y seguimientos #12 y #13).

## Resumen

Interpretación de los trazos de un patrón (rol por trazo, detección de la convención de color, paridad de contornos y polaridad), asignación automática de montañas y valles guiada por roles con informe localizable, propuestas de pliegue aceptables una a una con deshacer, y estado «sin plegar» para la referencia gris persistido y exportable.

## Especificaciones sincronizadas con `openspec/specs/`

| Dominio | Acción | Detalle |
|---------|--------|---------|
| crease-roles | Creada (capacidad nueva, sin base) | 3 requisitos: rol por trazo, detección de convención, paridad de contornos y polaridad |
| fold-proposals | Creada (capacidad nueva, sin base) | 3 requisitos: regla de oro, tipos de propuesta, aceptar una a una con deshacer |
| mv-auto-assignment | Creada (capacidad nueva, sin base) | 7 requisitos: una sola acción, asignación guiada por roles, sin regresión ni cambios a escondidas, reintento explícito, informe honesto y localizable, aviso único, ejecución acotada y web |
| unfolded-crease | Creada (capacidad nueva, sin base) | 3 requisitos: estado «sin plegar», persistencia, exportar «sin plegar»; sección «Fuera de alcance» |
| pattern-import | Modificada | ADDED 4: el import guarda el rol de cada trazo; la referencia gris es un rol; el código auxiliar de `.cp` es una referencia; aviso único de «colores no M/V». Sin MODIFIED ni REMOVED. Los 8 requisitos previos se conservan intactos |

Todos los deltas son aditivos: ningún MODIFIED ni REMOVED, así que no hay borrados destructivos que avisar. Los cuatro dominios nuevos se copiaron tal cual desde el delta (eran specs completas, no deltas).

## Estado de las tareas

`tasks.md`: 113 tareas `[x]` y 0 `[ ]` al archivar. Ninguna tarea abierta.

- 10.6 (prueba manual web): cerrada el 2026-12-09 con prueba headless sobre `trunk build` de la rama. La prueba de escritorio la hace el usuario y no figura en el cambio como tarea independiente.
- 11.2 (medición web del SAT): cerrada el 2026-12-08.

## Informe de verificación (verify-report)

Veredicto: PASS WITH WARNINGS. Sin hallazgos CRITICAL. Ejecutado el 2026-12-08: `cargo test --workspace --exclude client --profile ci` (1655 OK), `cargo test -p client --profile ci` (1749 OK), `cargo fmt --check`, `cargo clippy -D warnings` y `cargo check` para wasm32, todo en verde.

Nota de fecha: el verify-report es anterior al cierre de 10.6 (2026-12-09) y 11.2 en tasks.md. Sus avisos siguen vigentes salvo lo indicado.

## Avisos del verify-report (no resueltos en el código)

- W1. Prueba manual 10.6: la parte web quedó cerrada en headless el 2026-12-09; la de escritorio es responsabilidad del usuario.
- W2. Partir los trazos en sus puntos de rejilla (corrección del `ConflictingOverlap` del dragón) solo lo protege un test `#[ignore]` (`calibrar_ajuste_a_rejilla`). Sin fixture sintético, la CI normal no lo ejecutaría ante una regresión. Mitigación sugerida: fixture con tres rectas concurrentes.
- W3. Con `SAT_SLICE` 100, la peor rebanada en Hu Tao, GenericMan16 y Bookman sigue en 31-97 ms, por encima de un fotograma de 16 ms. Afecta a la fluidez de la UI en esos patrones, no a la corrección.
- S2. `REFERENCE_GLUE_TOLERANCE` (`editor-core/src/proposals.rs`) duplica la `TOLERANCIA_VERTICES` privada de `formats/src/pdf_import.rs` sin test que ate ambos valores.
- S4b. Los PDF exportados antes de la 7.6 no llevan la etiqueta de contenido marcado de la leyenda; no hay migración posible. Documentar en las notas de versión.

## Verificación del archivo

- Specs sincronizadas en `openspec/specs/` (pattern-import ampliada; cuatro dominios nuevos).
- Carpeta movida con `git mv` a `openspec/changes/archive/2026-12-10-interpretar-y-asignar-pliegues/`, con todos los artefactos (proposal, explore, design, specs, tasks, apply-progress, verify-report).
- `openspec/changes/` ya no contiene el cambio activo.

## Notas

- Las specs de `openspec/specs/` usan CRLF en el working copy (autocrlf=true); el blob del repo es LF. Coherente con el resto de specs.
