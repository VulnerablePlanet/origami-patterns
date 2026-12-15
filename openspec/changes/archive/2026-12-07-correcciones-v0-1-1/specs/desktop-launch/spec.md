# Delta for desktop-launch

## MODIFIED Requirements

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
