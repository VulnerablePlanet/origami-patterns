# Delta: app-settings

## ADDED Requirements

### Requirement: Una sola ventana de ajustes
La aplicación DEBE ofrecer los ajustes en una ventana modal, desde el editor y desde la lista de proyectos, con el engranaje o `Ctrl+,`. Mientras está abierta, ni el lienzo ni los atajos de detrás DEBEN actuar.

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
