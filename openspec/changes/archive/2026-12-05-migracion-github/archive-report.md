# Informe de archivo: migracion-github

**Cambio**: migracion-github
**Archivado**: 2026-12-05
**Estado**: completo; release `v0.1.0` publicada desde GitHub (tareas 5.1-5.4)
**Almacén de artefactos**: openspec

## Resumen

Migración del desarrollo de GitLab a GitHub: CI en Actions (`ci.yml`), release en `release.yml` con Release como borrador publicada al final, feed de actualización, espejo de solo lectura hacia GitLab, rulesets, repo público y gitleaks sin hallazgos. Prerrequisito de archivo: `instalador-escritorio` (archivado antes, 2026-12-05), cuyas specs son la base de estos deltas.

## Especificaciones sincronizadas en `openspec/specs/`

| Dominio | Acción | Detalle |
|---------|--------|---------|
| release-pipeline | Actualizada | 3 añadidos (publicación como borrador y al final, ensayo sin publicación, sin rastro de GitLab ni runner propio), 5 modificados (etiqueta igual a versión, jobs existentes intactos, paquetes por plataforma, licencias generadas y vigiladas, Release con sumas), 1 eliminado (runner protegido) |
| update-notice | Actualizada | 3 añadidos (origen del feed, solo releases publicadas y estables, enlaces del repo permitidos), 2 modificados (silencio sin red o con error, aviso sin acción automática); el resto no cambia |
| ci-pipeline | Creada | 8 requisitos (spec completa, sin base previa) |
| repo-hosting | Creada | 8 requisitos (spec completa, sin base previa) |

Las frases «(Previously: …)» de los deltas no se copiaron a las specs base; quedan en este archivo.

### REMOVED autorizado

REMOVED autorizado por el usuario el 2026-12-05: «### Requirement: runner protegido» de `release-pipeline`. Sustituido por «sin rastro de GitLab ni runner propio» (ADDED en el mismo delta: sin `self-hosted`, `contents: write` solo en `publish`), de modo que no queda hueco. El archivado se detuvo hasta tener esa autorización (regla `rules.archive` de `openspec/config.yaml`).

## Estado de las tareas

C.1 y C.2 hechas en este archivo. 4.12 (`.github/dependabot.yml`, opcional) TRASLADADA a `correcciones-v0-1-1`. Sin otras tareas abiertas.

## Contenido del archivo

proposal.md, exploration.md, design.md, tasks.md, apply-progress.md, specs/ (4 capacidades, como deltas originales).
