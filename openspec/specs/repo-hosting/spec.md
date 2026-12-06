# repo-hosting Specification

## Purpose

Estado verificable del repositorio `VulnerablePlanet/origami-patterns` tras la migración: ramas, etiquetas, historial, protecciones y GitLab como ESPEJO de solo lectura. Se verifica con comandos `git`/`gh api` en el lote de corte (checklist), no con tests de código. Decisiones del usuario (2026-11-25): privado durante la migración y público tras gitleaks; sin reescribir el historial; GitLab no se archiva (un proyecto archivado no acepta push) y se sigue usando como espejo.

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

### Requirement: GitHub única fuente de verdad

PRs, CI y releases MUST vivir solo en GitHub; GitLab MUST NOT ejecutar CI/CD (desactivado en Settings → General → Visibility), `.gitlab-ci.yml` MUST borrarse en el corte y el runner local `57044373` MUST desregistrarse.

#### Scenario: CI de GitLab apagado
- GIVEN el corte terminado
- WHEN se empuja una rama al espejo
- THEN GitLab no crea ningún pipeline y no hay runner registrado

### Requirement: espejo GitHub a GitLab

`.github/workflows/mirror-gitlab.yml` MUST empujar a `recyclators/origami-patterns` las ramas y etiquetas en cada `push`, con un token PERSONAL de GitLab de permisos mínimos (solo `write_repository`) guardado como secreto `GITLAB_MIRROR_TOKEN`. Decisión del usuario (2026-11-29, opción A): en GitLab.com los tokens de proyecto y de grupo exigen Premium, así que el espejo empuja como el propio usuario (Maintainer). MUST declarar `permissions: contents: read`, fijar por SHA de 40 caracteres cualquier acción de terceros, NO ejecutarse en eventos de PR de forks (ni `pull_request` ni `pull_request_target`) y MUST NOT empujar `refs/pull/*`. [G][CI]

#### Scenario: merge en la web
- GIVEN un PR fusionado desde la web de GitHub en `staging`
- WHEN termina el workflow
- THEN `staging` de GitLab apunta al mismo SHA

#### Scenario: PR de fork
- GIVEN un PR desde un fork
- WHEN se evalúan los workflows
- THEN `mirror-gitlab.yml` no corre y no se expone `GITLAB_MIRROR_TOKEN` [G]

#### Scenario: refs de PR
- GIVEN el espejo tras varios PR
- WHEN se listan las refs de GitLab
- THEN hay 0 refs `refs/pull/*`

### Requirement: renovación del token del espejo

El token `GITLAB_MIRROR_TOKEN` MUST tener fecha de caducidad (actual: 2027-01-31) y MUST renovarse antes de ella. Si caduca, el espejo MUST fallar en voz alta (workflow rojo), sin pisar nada en GitLab.

#### Scenario: token caducado
- GIVEN el token del espejo caducado
- WHEN se empuja a `main` o `staging` de GitHub
- THEN `Mirror GitLab` termina en rojo y GitLab conserva su último estado

### Requirement: GitLab en solo lectura

`main` y `staging` de GitLab MUST estar protegidas para Maintainers (push y merge) y sin force-push, y el README o la descripción del proyecto MUST indicar que el desarrollo está en GitHub. El proyecto MUST NOT archivarse (un proyecto archivado no acepta push).

Con la opción A el token es personal, así que la protección de ramas NO distingue el espejo de un push humano del mismo usuario: no se exige que un push humano sea rechazado. La garantía es otra: CI/CD desactivado, sin runners, ramas protegidas contra force-push y descripción que remite a GitHub.

#### Scenario: protección de ramas
- GIVEN `main` y `staging` de GitLab
- WHEN se consulta su protección
- THEN push y merge están limitados a Maintainers y el force-push está desactivado

#### Scenario: GitLab sin CI
- GIVEN el espejo tras el corte
- WHEN se empuja una rama
- THEN GitLab no crea pipelines y la API lista 0 runners

#### Scenario: README
- GIVEN el proyecto de GitLab tras el corte
- WHEN se abre su página
- THEN indica que el desarrollo está en `VulnerablePlanet/origami-patterns`
