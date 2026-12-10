# Delta for project-store

## ADDED Requirements

### Requirement: miniatura regenerada al reanudar

Al reanudar un borrador cuya miniatura es la de «en blanco» y cuyo documento no está en blanco, el cliente MUST regenerar y guardar la miniatura, sin cambiar `revision` ni `modified_at`. [C]

#### Scenario: borrador editado y cerrado sin volver
- GIVEN un proyecto con miniatura en blanco y documento con pliegues
- WHEN se pulsa «Reanudar»
- THEN la miniatura almacenada deja de ser la de blanco y `meta` no cambia

#### Scenario: miniatura ya válida
- GIVEN un proyecto con miniatura no en blanco
- WHEN se reanuda
- THEN no se regenera
