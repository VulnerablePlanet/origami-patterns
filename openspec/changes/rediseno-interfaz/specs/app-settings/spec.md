# Delta: app-settings

## ADDED Requirements

### Requirement: Una sola ventana de ajustes
La aplicación DEBE ofrecer los ajustes en una ventana modal, desde el editor y desde la lista de proyectos, con el engranaje o `Ctrl+,`. Mientras está abierta, ni el lienzo ni los atajos ni la rueda del ratón de detrás DEBEN actuar.

#### Scenario: Cerrar con Escape
- GIVEN los ajustes abiertos
- WHEN se pulsa Escape
- THEN se cierran y nada más cambia

### Requirement: Temas
DEBE haber varios temas de serie, y elegir uno DEBE cambiar al momento la interfaz y el lienzo, sin tocar el proyecto. Los textos de todos los temas DEBEN tener un contraste de al menos 4,5:1.

### Requirement: Las preferencias se recuerdan
Tema, tamaño, ayudas al dibujo y ratón del 3D DEBEN conservarse entre arranques. Un archivo ausente, roto o con valores desconocidos NO DEBE impedir arrancar: lo que no se entienda toma su valor por defecto.

#### Scenario: Archivo dañado
- GIVEN un `preferences.json` ilegible
- WHEN se abre la aplicación
- THEN arranca con los valores por defecto

### Requirement: Temas propios
Se DEBE poder crear un tema a partir del que está en uso, ponerle nombre, cambiar cualquiera de sus colores (con selector o código `#RRGGBB`), duplicarlo y eliminarlo con confirmación. Los cambios se ven al momento en la aplicación y se recuerdan.

#### Scenario: Colores que no se leen
- GIVEN un tema propio con el texto casi del color del panel
- WHEN se edita
- THEN se dice qué cuesta leer y «Corregir el contraste» lo arregla
- AND los ajustes se siguen leyendo en todo momento

#### Scenario: Volver del editor de temas
- GIVEN el editor de un tema, que es otra página de la MISMA ventana
- WHEN se pulsa el botón de volver o Escape
- THEN se vuelve a la lista de temas sin cerrar los ajustes

#### Scenario: Eliminar el tema en uso
- GIVEN un tema propio elegido
- WHEN se elimina y se confirma
- THEN se pasa a un tema de serie igual de claro u oscuro

### Requirement: Carpeta de proyectos en los ajustes
La carpeta de proyectos DEBE cambiarse desde los ajustes, y la lista de proyectos NO DEBE repetir ese botón.
