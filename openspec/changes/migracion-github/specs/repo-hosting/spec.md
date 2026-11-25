# repo-hosting Specification

## Purpose

Estado verificable del repositorio `VulnerablePlanet/origami-patterns` tras la migración: ramas, etiquetas, historial, protecciones y GitLab como archivo. Se verifica con comandos `git`/`gh api` en el lote de corte (checklist), no con tests de código. Decisiones del usuario (2026-11-25): privado durante la migración y público tras gitleaks; sin reescribir el historial.

## Requirements

### Requirement: historial intacto

El destino MUST conservar los SHAs del origen (sin `filter-repo`); el email del autor es público por decisión del usuario, y las specs MUST NOT copiarlo. El commit inicial del destino (solo `LICENSE`) MUST sustituirse por force-push sobre `main` al empezar el lote 1.

#### Scenario: SHAs conservados
- GIVEN un commit de `staging` en GitLab
- WHEN se busca su SHA en GitHub
- THEN existe con el mismo SHA

#### Scenario: primer push
- GIVEN `main` del destino con solo el commit inicial
- WHEN se hace el force-push del lote 1
- THEN `main` apunta al historial del origen

### Requirement: ramas y etiquetas migradas

El destino MUST contener `main`, `staging`, las ramas vivas y las etiquetas `abandonado/*`, y MUST NOT contener `refs/merge-requests/*`.

#### Scenario: refs
- GIVEN el destino tras el corte
- WHEN se listan sus refs
- THEN están las ramas y etiquetas citadas y 0 refs `refs/merge-requests/*`

### Requirement: visibilidad controlada

El repo MUST permanecer privado hasta que gitleaks sobre todo el historial dé 0 hallazgos o el usuario revise los existentes; el agente MUST NOT cambiar la visibilidad.

#### Scenario: antes de gitleaks
- GIVEN gitleaks sin ejecutar
- WHEN se consulta la visibilidad
- THEN es `private`

### Requirement: ramas protegidas por ruleset

`main` y `staging` MUST tener un ruleset que exija el CI en verde, prohíba el force-push y el borrado, y use merge commit; sin aprobaciones obligatorias.

#### Scenario: push directo con CI rojo
- GIVEN un PR contra `main` con el CI en rojo
- WHEN se intenta fusionar
- THEN GitHub lo bloquea

### Requirement: GitLab archivado y runner baja

Tras el CI verde en `staging`, el proyecto de GitLab MUST archivarse con un README que apunte a GitHub, y el runner local `57044373` MUST desregistrarse; `.gitlab-ci.yml` MUST borrarse en el corte.

#### Scenario: archivado
- GIVEN el CI verde en GitHub
- WHEN termina el corte
- THEN GitLab figura archivado y apunta a GitHub, y no hay runner registrado
