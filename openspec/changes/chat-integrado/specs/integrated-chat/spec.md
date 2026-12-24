# Delta: integrated-chat

## ADDED Requirements

### Requirement: Claude maneja el patrón abierto
El chat DEBE ofrecer al modelo las mismas herramientas que ven los agentes externos, y cada cambio DEBE ser una sola entrada de deshacer.

#### Scenario: Pedir un patrón
- GIVEN una clave válida y un proyecto abierto
- WHEN se pide «dibuja un Miura»
- THEN el patrón cambia en el lienzo, se ve qué herramienta se usó y llega la respuesta

### Requirement: La clave no se expone
La clave DEBE guardarse solo en el almacén de credenciales del sistema. NO DEBE aparecer en archivos, en el proyecto, en el registro ni en pantalla.

#### Scenario: Clave que no vale
- GIVEN una clave que Anthropic no reconoce
- WHEN se guarda
- THEN se dice y no se almacena

#### Scenario: Sin almacén de credenciales
- GIVEN un sistema sin almacén
- WHEN se guarda una clave válida
- THEN funciona hasta cerrar la aplicación y se avisa de ello

### Requirement: Nada se gasta sin querer
Nada DEBE enviarse a Anthropic sin que el usuario lo pida, salvo la comprobación gratuita de la clave. Una petición NO DEBE pasar de 40 respuestas del modelo, y se DEBE poder detener en cualquier momento.

#### Scenario: Detener a mitad
- GIVEN una respuesta con herramientas en marcha
- WHEN se pulsa «Detener»
- THEN lo pendiente no se aplica, lo hecho se conserva y la conversación puede seguir

### Requirement: Una conversación no cruza de proyecto
Al abrir otro proyecto la conversación DEBE empezar de cero, y nada pedido en la anterior DEBE aplicarse al nuevo.

### Requirement: Los fallos se entienden
Sin red, sin saldo, con el límite alcanzado o con la conversación demasiado larga, el chat DEBE decir qué pasa en español y ofrecer reintentar cuando tenga sentido.
