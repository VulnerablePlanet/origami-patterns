# project-store Specification

## Purpose

Almacén de proyectos (carpeta por proyecto con `project.origami`, `meta.json` y miniatura), con el mismo contrato en el almacén std (escritorio) y el web. Esta spec recoge la migración del autoguardado heredado (solo escritorio) y la idempotencia del guardado. Etiquetas: [P] test puro, [C] test de contrato (std y web), [G] guarda, [M] manual.

## Requirements

### Requirement: la migración heredada solo mira el directorio actual en desarrollo

La migración del autoguardado heredado `origami-autosave.origami` MUST buscar en el directorio actual (cwd) SOLO en compilaciones de desarrollo (`debug_assertions`), y en ese caso el cwd MUST ir primero. En compilaciones release MUST buscar únicamente en las rutas conocidas (por ejemplo la carpeta del ejecutable) y MUST NOT leer nada del cwd. La decisión MUST ser comprobable con una función pura que reciba el cwd, la carpeta del ejecutable y un indicador de inclusión del cwd. [P]

#### Scenario: release excluye el cwd
- GIVEN un cwd `C` con `origami-autosave.origami` y una carpeta de ejecutable `E`
- WHEN se calculan las carpetas candidatas con el indicador del cwd en `false`
- THEN el resultado contiene `E` y NO contiene `C`

#### Scenario: desarrollo incluye el cwd primero
- GIVEN el mismo cwd `C` y carpeta `E`
- WHEN se calculan con el indicador en `true`
- THEN el resultado contiene `C` y `E`, con `C` en primer lugar

#### Scenario: el cwd no se duplica
- GIVEN un cwd igual a la carpeta del ejecutable
- WHEN se calculan con el indicador en `true`
- THEN esa carpeta aparece una sola vez

#### Scenario: la función de producción delega con el perfil de compilación
- GIVEN el código fuente de `legacy_autosave.rs`
- WHEN se inspecciona la función que calcula las carpetas reales
- THEN delega en la función pura pasando `cfg!(debug_assertions)` [G]

### Requirement: guardar bytes idénticos no altera los metadatos

`Store::save` MUST, cuando los bytes del proyecto a guardar son idénticos a los ya almacenados, NO reescribir el archivo del proyecto y NO modificar `revision` ni `modified_at` de `meta`. MUST NOT añadirse «última apertura» ni ningún campo que cambie al abrir. Un guardado con bytes distintos MUST seguir subiendo `revision` y actualizando `modified_at`. El contrato MUST cumplirse igual en el almacén std y en el web. [C]

#### Scenario: guardar dos veces el mismo documento
- GIVEN un proyecto guardado con `revision` R y `modified_at` T
- WHEN se guarda de nuevo el mismo documento (bytes idénticos)
- THEN `revision` sigue siendo R y `modified_at` sigue siendo T, en std y en web

#### Scenario: un cambio real sí sube la revisión
- GIVEN un proyecto guardado con `revision` R
- WHEN se guarda un documento con bytes distintos
- THEN `revision` es mayor que R y `modified_at` se actualiza

#### Scenario: abrir y cerrar sin cambios
- GIVEN un proyecto abierto sin editar
- WHEN se cierra (el cliente envía `Save`)
- THEN `meta` queda idéntico a antes de abrirlo

### Requirement: guardar bytes idénticos aplica la política de miniatura

Aunque los bytes sean idénticos, `Store::save` MUST aplicar la política de miniatura vigente (regenerarla o sustituirla según se reciba), sin tocar `meta`. [C]

#### Scenario: miniatura nueva con bytes idénticos
- GIVEN un proyecto sin miniatura
- WHEN se guarda el mismo documento junto con una miniatura
- THEN la miniatura queda almacenada
- AND `revision` y `modified_at` no cambian

#### Scenario: volver sin cambios sigue enviando Save con miniatura
- GIVEN un proyecto abierto sin cambios y la pantalla de proyectos
- WHEN el usuario vuelve a la lista
- THEN el cliente envía `Save` con miniatura, sin efecto sobre `meta`
