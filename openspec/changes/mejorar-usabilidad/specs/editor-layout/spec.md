# editor-layout Specification

## Purpose

Maquetación del editor: lienzo web, panel izquierdo, barra superior, ayuda, foco del título y vista tras deshacer. Etiquetas: [P] test puro, [S] test de sistema Bevy, [B] navegador headless.

## Requirements

### Requirement: el lienzo web ocupa su contenedor

La ventana MUST activar el ajuste del lienzo al elemento padre (`fit_canvas_to_parent`), sin efecto en escritorio. [P] [B]

#### Scenario: configuración de la ventana
- GIVEN la configuración de `window_plugin`
- WHEN se inspecciona la ventana primaria
- THEN `fit_canvas_to_parent` es `true`

#### Scenario: el lienzo sigue al navegador
- GIVEN la web abierta a 1280×720
- WHEN el navegador se redimensiona a 1600×900
- THEN el lienzo mide 1600×900 [B]

### Requirement: panel izquierdo acotado y con desplazamiento

El panel izquierdo MUST tener ancho acotado (mínimo y máximo) y su contenido MUST estar en un `ScrollArea` vertical, de modo que ningún mensaje lo ensanche ni deje secciones fuera de pantalla. [S] [B]

#### Scenario: un mensaje largo no ensancha el panel
- GIVEN un panel de 230 px y un mensaje de 600 caracteres
- WHEN se pinta
- THEN el ancho del panel no supera el máximo y el texto se parte en líneas

#### Scenario: contenido más alto que la ventana
- GIVEN la ventana a 720 px de alto con las propuestas desplegadas
- WHEN el usuario desplaza el panel
- THEN todas las secciones son alcanzables [B]

### Requirement: ayuda en tabla

La ayuda MUST pintarse como cuadrícula tecla/descripción con ajuste de línea en la descripción, con acentos y ñ correctos, sin filas duplicadas y citando la importación de PDF. [P]

#### Scenario: sin duplicados
- GIVEN el catálogo de ayuda
- WHEN se enumeran sus filas
- THEN ninguna descripción aparece dos veces (Shift+T una sola vez)

#### Scenario: descripción larga
- GIVEN una descripción de 90 caracteres y ancho de 520 px
- WHEN se pinta
- THEN la continuación queda en la columna de descripción, no en la de teclas

#### Scenario: PDF citado
- GIVEN el catálogo de ayuda
- WHEN se busca la sección de importar
- THEN menciona PDF

### Requirement: el indicador de guardado no desplaza la barra

El indicador de guardado MUST reservar ancho fijo (el del texto más largo) de modo que los elementos siguientes no se muevan al cambiar de estado. [P] [B]

#### Scenario: estados con distinto texto
- GIVEN los estados «Guardado», «Sin guardar», «Guardando…»
- WHEN se mide el ancho reservado
- THEN es idéntico en los tres

### Requirement: nuevo proyecto sin foco en el título

Al crear un proyecto el título MUST NOT quedar en edición ni con foco; los atajos (M/V/E/Enter) MUST funcionar de inmediato. El renombrado MUST iniciarse haciendo clic en el título. [S]

#### Scenario: proyecto recién creado
- GIVEN «+ Nuevo proyecto» recién pulsado
- WHEN se abre el editor
- THEN no hay renombrado pendiente y M cambia la herramienta

#### Scenario: renombrar con clic
- GIVEN un proyecto abierto
- WHEN el usuario hace clic en el título
- THEN entra en edición con foco

### Requirement: deshacer reencuadra si cambia el papel

Al deshacer o rehacer, si la extensión del papel del documento restaurado difiere de la actual, la vista MUST reencuadrarse; si no difiere, MUST conservarse. [S]

#### Scenario: Ctrl+Z tras «Empezar de cero»
- GIVEN un documento de papel 373 y tras «Empezar de cero» papel 2.0
- WHEN se deshace
- THEN la vista se reencuadra al papel de 373

#### Scenario: mismo papel
- GIVEN un deshacer que no cambia el papel
- WHEN se aplica
- THEN el zoom y la posición no cambian
