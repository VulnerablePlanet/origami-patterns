# Propuesta: correcciones de la v0.1.1

> **Borrador**: recoge lo trasladado al archivar `instalador-escritorio` y `migracion-github`; se completa con /sdd-new antes de implementar.

## Intención

Reunir en un solo cambio los defectos y pendientes que la verificación manual de la v0.1.0 (2026-12-05) dejó fuera de los dos cambios archivados, para corregirlos en la v0.1.1.

> Decisión del usuario (2026-12-05): la v0.1.1 lleva SOLO este cambio (`correcciones-v0-1-1`); la funcionalidad de asignación saldrá como v0.2.0.

## Alcance

1. La app instalada ejecuta la migración heredada de `origami-autosave.origami` desde el DIRECTORIO ACTUAL (lanzada desde un shell en el repo importó ese archivo como proyecto y escribió `proyectos/migrated.json`). Decidir si la app instalada debe migrar desde el cwd.
2. Aviso de importación perdido al abrir con un archivo de fuera de R: en el arranque la importación termina con la pantalla en la lista; `report_to_editor` (`client/src/file_drop.rs`) descarta el resumen si la pantalla no es Editor y los toasts de la lista (`projects_ui/paint.rs`) no se pintan en el editor. Test en ROJO del camino de arranque.
3. Avisos de la lista de proyectos: no ajustan línea (se cortan en el borde) y exponen jerga interna (ej.: nota de rejilla de `crane.fold` con «denominador ≤ 512», «tolerancia», «ADR-0006»).
4. Abrir y cerrar un proyecto SIN cambios sube `revision` y `modified_at` en `meta.json` (`project.origami` idéntico).
5. Desinstalador: quitar `(default)` de `.origami` si aún apunta a `OrigamiPatterns.Project`; `uninstall.exe /P` debería ser pasivo.
6. `trunk build` en el CI (cierra 1.9 y 9.4 de `instalador-escritorio`), comprobando que `dist/` conserva `client-<hash>.js` y `client-<hash>_bg.wasm`.
7. Prueba real del pánico en el registro (9.1 de `instalador-escritorio`).
8. [USUARIO] Revisión/rotación de secretos (0.2 de `instalador-escritorio`).
9. Opcional, pendiente de decisión del usuario: `.github/dependabot.yml` para `github-actions` (4.12 de `migracion-github`).

## Fuera de alcance

- La C.4 (E2E v0.1.0 a v0.1.1) y la C.5 (archivo) de `actualizacion-automatica`, que siguen en su propio cambio.
- Cualquier diseño o desglose de tareas: se decide al completar este borrador.

## Procedencia

- `openspec/changes/archive/2026-12-05-instalador-escritorio/` (tareas 0.2, 1.9, 2.7, 9.1, 9.2, 9.4 y su `verify-report.md`, sección 10).
- `openspec/changes/archive/2026-12-05-migracion-github/` (tarea 4.12).
