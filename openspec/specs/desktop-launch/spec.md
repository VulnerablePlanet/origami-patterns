# desktop-launch Specification

## Purpose

Archivos recibidos por argumento de arranque: abrir proyecto o importar. Etiquetas: [P] puro, [M] manual.

## Requirements

### Requirement: extracción de archivos de los argumentos

`files_from_args` MUST devolver solo rutas de archivos existentes con extensión soportada (`.origami`, `.cp`, `.fold`, `.svg`, `.pdf`), ignorando banderas y el argv[0]. [P]

#### Scenario: argumentos mixtos
- GIVEN `["origami-patterns", "--x", "a.cp", "b.txt", "c.origami"]`
- WHEN se extraen
- THEN resultan `a.cp` y `c.origami` (los existentes), en orden

#### Scenario: sin argumentos
- GIVEN solo argv[0]
- WHEN se extraen
- THEN el resultado es vacío y el arranque es normal

### Requirement: proyecto dentro de la carpeta configurada

Un `.origami` es «dentro» si su ruta canónica es `<raíz canónica>/<proyecto>/project.origami` (carpeta del proyecto hija directa de la raíz). Si está dentro, MUST abrirse como proyecto. [P]

#### Scenario: proyecto en la raíz
- GIVEN raíz `R` y `R/plegado/project.origami`
- WHEN se pasa como argumento
- THEN se abre el proyecto `plegado`

#### Scenario: rutas con enlace o `..`
- GIVEN `R/x/../plegado/project.origami`
- WHEN se canoniza
- THEN se decide igual que la ruta directa

#### Scenario: nieta de la raíz
- GIVEN `R/a/b/project.origami`
- WHEN se pasa
- THEN NO es «dentro» (se trata como fuera)

### Requirement: archivo fuera de la carpeta

Un `.origami` fuera de la raíz, o cualquier `.cp/.fold/.svg/.pdf`, MUST importarse por la misma tubería que el arrastre y avisar al usuario. Si el lote trae UN archivo y crea UN proyecto, MUST abrirlo, y el resumen de importación (incluidas las notas de rejilla y de papel) MUST verse en la barra de estado del editor al abrirse el proyecto, sin perderse ni borrarse al reiniciar los recursos de sesión; si trae varios, MUST quedarse en la lista de proyectos con los importados visibles y el resumen en la lista, sin abrir ninguno ni filtrar nada al editor (design D5). [P] la decisión de abrir; [M] el flujo completo.
(Previously: solo exigía abrir y avisar; el resumen se perdía al arrancar con un archivo externo)

#### Scenario: .origami externo
- GIVEN un `.origami` fuera de la raíz
- WHEN se pasa por argumento
- THEN se importa como proyecto nuevo, se abre y se muestra un aviso

#### Scenario: .cp
- GIVEN un `.cp`
- WHEN se pasa
- THEN se importa con el mismo resultado que arrastrarlo

#### Scenario: varios archivos en un mismo arranque
- GIVEN dos o más archivos fuera de la raíz pasados en el mismo arranque
- WHEN se importan
- THEN se crea un proyecto por archivo, NO se abre ninguno y la lista de proyectos los muestra con un aviso

#### Scenario: el resumen llega a la barra de estado del editor
- GIVEN un `.fold` externo pasado como único argumento de arranque
- WHEN el arranque completo llega a `AppScreen::Editor`
- THEN la barra de estado del editor contiene «Se importó una copia de «…»» y su nota de rejilla

#### Scenario: un resumen largo no se corta sin remedio en la barra
- GIVEN un resumen de importación más ancho que la barra de estado del editor
- WHEN se pinta la barra
- THEN el texto se muestra recortado dentro del ancho disponible (sin desbordar la ventana) y el texto COMPLETO aparece al pasar el ratón por encima (decisión del usuario del 2026-12-05) [P]

#### Scenario: con varios archivos nada se filtra al editor
- GIVEN dos archivos externos en el mismo arranque
- WHEN termina la importación
- THEN la pantalla sigue siendo la lista de proyectos, el resumen está en la lista y el estado del editor está vacío

#### Scenario: se conserva el aviso de solo lectura
- GIVEN un archivo externo cuyo proyecto abierto queda en solo lectura
- WHEN se abre
- THEN la barra de estado contiene el resumen y el aviso de solo lectura

### Requirement: proyecto bloqueado

Si otra instancia bloquea el proyecto, MUST abrirse en solo lectura (ADR-0013) y avisarlo. [M]

#### Scenario: bloqueado
- GIVEN un proyecto abierto por otra instancia
- WHEN se pasa su `.origami`
- THEN se abre en solo lectura con aviso

### Requirement: orden de arranque (H9)

El cliente MUST comprobarse antes de drenar los archivos pendientes; un fallo MUST NOT perder el archivo silenciosamente. [P]

#### Scenario: cliente aún no listo
- GIVEN un archivo pendiente y el cliente sin inicializar
- WHEN se intenta drenar
- THEN el archivo permanece en cola hasta que haya cliente
