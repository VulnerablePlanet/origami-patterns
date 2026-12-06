# Informe de archivo: instalador-escritorio

**Cambio**: instalador-escritorio
**Archivado**: 2026-12-05
**Estado**: LISTO CON AVISOS (verify-report, sección 9) y pendientes manuales cerrados o trasladados (sección 10)
**Almacén de artefactos**: openspec

## Resumen

Instalador de escritorio para Windows (NSIS, sin UAC, por usuario) y Linux (`.deb` y AppImage con registro XDG), registro en archivo con hook de pánico, argumentos de arranque (abrir o importar), IA oculta sin endpoint, aviso de versión nueva y CI de release. La verificación manual con los paquetes oficiales de `v0.1.0` se hizo el 2026-12-05.

## Especificaciones promovidas a `openspec/specs/`

No existían specs base de estas capacidades: las siete specs del cambio eran completas y se copiaron tal cual (sin ADDED/MODIFIED/REMOVED).

| Dominio | Acción | Archivo |
|---------|--------|---------|
| desktop-launch | Creada | `openspec/specs/desktop-launch/spec.md` |
| desktop-logging | Creada | `openspec/specs/desktop-logging/spec.md` |
| desktop-packaging | Creada | `openspec/specs/desktop-packaging/spec.md` |
| inference-availability | Creada | `openspec/specs/inference-availability/spec.md` |
| linux-desktop-integration | Creada | `openspec/specs/linux-desktop-integration/spec.md` |
| release-pipeline | Creada | `openspec/specs/release-pipeline/spec.md` |
| update-notice | Creada | `openspec/specs/update-notice/spec.md` |

Nota: `release-pipeline` y `update-notice` describen aún GitLab; `migracion-github` (archivado a continuación) los modifica.

## Estado de las tareas

Sin tareas abiertas. Sustituidas por `migracion-github`: 6.5, 6.6, 6.7. Trasladadas a `correcciones-v0-1-1`: 0.2 (secretos), 1.9 y 9.4 (`trunk build` en el CI). Resto `[x]`.

## Trasladado a `correcciones-v0-1-1` (borrador)

Migración heredada desde el cwd, aviso de importación perdido, avisos sin ajuste de línea y con jerga, `revision`/`modified_at` al abrir sin cambios, desinstalador (`(default)` de `.origami`, `/P`), `trunk build` en el CI, prueba real del pánico y rotación de secretos.

## Contenido del archivo

proposal.md, exploration.md, design.md, tasks.md, apply-progress.md, verify-report.md, specs/ (7 capacidades).
