# Delta for pattern-import

## ADDED Requirements

### Requirement: SVG vectorizado abre una alerta accionable

El rechazo de un SVG que es una imagen vectorizada (p. ej. potrace) MUST emitir un `ImportAlert` con diálogo que indique cómo seguir (importar el PNG original o el `.cp`/FOLD), no solo texto en la barra de estado. [S]

#### Scenario: SVG de potrace
- GIVEN un SVG vectorizado
- WHEN se importa
- THEN se abre el diálogo de alerta con la salida accionable

#### Scenario: otro error
- GIVEN un fichero ilegible
- WHEN se importa
- THEN el comportamiento (barra de estado) no cambia
