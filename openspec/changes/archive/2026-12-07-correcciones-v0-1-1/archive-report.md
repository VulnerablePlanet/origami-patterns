# Informe de archivo: correcciones-v0-1-1

**Cambio**: correcciones-v0-1-1
**Archivado**: 2026-12-07
**Estado**: COMPLETO CON AVISOS (verify-report: PASS WITH WARNINGS, sin CRITICAL). Publicado como `v0.1.1`.
**Almacén de artefactos**: openspec

## Resumen

Correcciones de la primera versión pública: avisos de importación legibles y nota de «sin rejilla» explicada, migración heredada acotada y guardado idempotente en el almacén de proyectos, hook de pánico verificable, desinstalador NSIS que solo borra lo propio y admite `/P` (pasivo), job `client-trunk-build` en el CI (10 jobs) y mantenimiento mensual de acciones con Dependabot.

## Especificaciones sincronizadas con `openspec/specs/`

| Dominio | Acción | Detalle |
|---------|--------|---------|
| ci-pipeline | Modificada | MODIFIED 1: eventos de disparo. REMOVED 1: «los 9 jobs con los mismos comandos» (motivo: la cifra en el nombre caducó al añadir `client-trunk-build`). ADDED 2: los jobs de CI con los mismos comandos (sin cifra en el nombre); mantenimiento mensual de las acciones. Cierra C.6 |
| desktop-launch | Modificada | MODIFIED 1: archivo fuera de la carpeta |
| desktop-logging | Modificada | MODIFIED 1: hook de pánico |
| desktop-packaging | Modificada | MODIFIED 1: desinstalación que no toca datos. ADDED 1: desinstalación pasiva con `/P` |
| pattern-import | Modificada | ADDED 2: avisos de importación legibles; nota de «sin rejilla» explicada al usuario |
| project-store | Creada (capacidad nueva, sin base) | 3 requisitos: la migración heredada solo mira el directorio actual en desarrollo; guardar bytes idénticos no altera los metadatos; guardar bytes idénticos aplica la política de miniatura |

Todos los MODIFIED/REMOVED encontraron su requisito en la spec base; ningún conflicto.

## Estado de las tareas

Todas `[x]`, salvo la parte «en caliente» de Z.1 (ver pendientes).

- Z.4: PR #8 `fix/correcciones-v0-1-1` a `staging` fusionado (2026-12-06, `1eebfdf`), CI 10/10 en `7eb82d7` (47706807527), CI de `staging` verde (47707966451).
- Z.5: PR #9 `staging` a `main` fusionado (`7a767f4`), CI de PR 10/10 (47709048119).
- Z.6: etiqueta anotada `v0.1.1` en `7a767f4`; release (47717032052) y feed verificados.
- Z.7: C.4 y C.5 de `actualizacion-automatica` hechas (E2E real v0.1.0 a v0.1.1).
- Z.3 (guion manual del desinstalador) APROBADO el 2026-12-06.

## Desviaciones conocidas (del verify-report)

WARNING:
1. El escenario «el detalle técnico va al registro» no tiene test que capture el registro (`client/src/file_io.rs`, `info!`); solo se prueba la ausencia de jerga.
2. Desviaciones aceptadas: escape `\\{{` en `packaging/nsis/installer.nsi` (el diseño decía `\{{`: errata corregida en `design.md` al archivar); P3a a 600 px en `paint_projects` y 400 px solo con `paint_notices`; «Pluma:» puede salir de la barra con un resumen largo; hueco `cache_stale` de P4 (comentario en `DirStore::save`); C.5 sin cambios (no hay job agregador); test `4->1` movido a `thumbnails_respect_the_size_caps`.
3. «un job rojo tumba la puerta» depende de las reglas de protección de rama de GitHub (fuera del repo); sin job agregador no se comprueba en el repo.

SUGGESTION:
1. D.2 (mutación que prueba que `panic_log` detecta un hook roto) es manual, no automatizada.
2. La spec base `desktop-logging` dice `catch_unwind` en «la traza queda registrada»; la implementación usa un proceso hijo (mejor aislamiento, `client/tests/panic_log.rs`). La delta también decía `catch_unwind`, así que NO se reescribió la spec base: queda como desviación documentada.
3. «falta un artefacto» y «PR de Dependabot compatible con la guarda de SHA» sin evidencia viva; se verá en el primer caso real.
4. E2E de arranque no afirma la nota de rejilla, solo «Se importó una copia de».
5. app_screen: 37 tests frente a 36/38 anotados (diferencia de filtro, no regresión).

## Pendientes NO bloqueantes

- Z.1: medición de `client-trunk-build` en caliente. Medidas: 11m19s y 10m23s en frío (PR #8); 9 min en el push a `staging` `1eebfdf` (sin caché aún: la guardó esa ejecución) y 10 min en el PR #9 (los PR solo leen la caché de su rama base o la de por defecto, aquí `main`). Queda medirlo en el próximo CI hacia `staging`.
- Hallazgo menor diferido a v0.1.2: el desinstalador deja una clave vacía `HKCU\Software\Classes\.origami` (sin valores; Windows la ignora).

## Artefactos archivados

`exploration.md`, `proposal.md`, `design.md` (con errata de P5 corregida), `specs/` (delta), `tasks.md`, `apply-progress.md`, `verify-report.md`.
