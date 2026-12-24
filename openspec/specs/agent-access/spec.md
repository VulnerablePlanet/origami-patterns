# agent-access Specification

## Purpose

Que un agente externo (Claude Code, Codex, Antigravity u otro cliente MCP) lea y edite el proyecto abierto en el editor de escritorio, sin pisar al usuario ni bloquear la ventana (ADR-0017). Etiquetas: [P] test automático, [M] verificación manual.

## Requirements

### Requirement: apagado hasta que el usuario lo enciende

El servidor MUST estar apagado por defecto y con un archivo de ajustes ausente o ilegible. Al encenderlo MUST crear un token, y los ajustes MUST recordarse entre arranques. [P]

#### Scenario: primer arranque
- GIVEN una instalación sin `agents.json`
- WHEN arranca la aplicación
- THEN no se abre ningún puerto

#### Scenario: puerto ocupado
- GIVEN otra ventana del editor con el servidor encendido
- WHEN se enciende en la segunda
- THEN el apartado «Agentes» de los ajustes dice qué puerto está ocupado y la aplicación sigue funcionando

### Requirement: solo entra quien trae el token

El servidor MUST escuchar solo en `127.0.0.1` y MUST exigir el token en cada petición. MUST rechazar cualquier `Origin` y cualquier `Host` no local, y MUST NOT anunciar OAuth. El token MUST NOT aparecer en el registro. [P]

#### Scenario: página web maliciosa
- GIVEN el servidor encendido
- WHEN llega una petición con `Origin` o con un `Host` ajeno
- THEN responde 403 y la petición no llega a la ventana

### Requirement: escrituras atómicas y sin pisar a nadie

Un lote de operaciones MUST aplicarse entero o no aplicarse. Una escritura calculada sobre un documento que ya cambió MUST responder conflicto sin cambiar nada. Una orden caducada MUST NOT aplicarse después. [P]

#### Scenario: el usuario edita entre medias
- GIVEN un agente que leyó la revisión A
- WHEN el usuario dibuja un trazo y el agente escribe exigiendo A
- THEN recibe `conflict` con la revisión actual y el trazo del usuario sigue ahí

#### Scenario: varios agentes a la vez
- GIVEN seis agentes que añaden trazos a la vez sin exigir revisión
- WHEN terminan
- THEN están los trazos de todos y cada llamada es una entrada de deshacer

### Requirement: mismas reglas que el editor

Cada escritura MUST ser una entrada de deshacer. En solo lectura MUST poderse leer y MUST NOT poderse escribir. Sin proyecto abierto MUST contestar `no_project`. Con un gesto del usuario a medias la petición MUST esperar. [P]

#### Scenario: deshacer un patrón generado
- GIVEN un agente que sustituyó el dibujo por un Miura
- WHEN el usuario pulsa Ctrl+Z
- THEN vuelve el dibujo anterior

### Requirement: diseñar una figura descrita con palabras

`design_from_tree` MUST aceptar partes con nombre, longitud y pareja, sin coordenadas, y MUST dejar en el documento el árbol del que sale el patrón. Sin partes MUST usar el árbol dibujado. El resultado MUST decir si salió simétrico y cuánto se aparta de las longitudes pedidas. El cálculo MUST poder cancelarse. [P]

#### Scenario: un cuadrúpedo
- GIVEN una hoja en blanco
- WHEN el agente describe cabeza, cadera, cola y dos pares de patas
- THEN el patrón pliega plano, es simétrico y tiene seis puntas
- AND el árbol aparece en la pestaña Árbol

#### Scenario: el usuario retoca el árbol
- GIVEN un patrón diseñado por el agente y una pata alargada después por el usuario
- WHEN el agente diseña sin partes
- THEN el patrón sale del árbol del usuario

#### Scenario: pestaña Árbol delante
- GIVEN el usuario en la pestaña Árbol
- WHEN un agente cambia los pliegues
- THEN la ventana pasa a la pestaña del patrón

### Requirement: la ventana no se bloquea

El cálculo MUST ocurrir fuera del hilo de la ventana, con plazo y como mucho dos a la vez. Las lecturas MUST ir paginadas. [P]

#### Scenario: conexión real
- GIVEN Claude Code, Codex o Antigravity configurados con el texto del apartado «Agentes» de los ajustes
- WHEN se les pide dibujar un pliegue
- THEN aparece en el lienzo al momento [M]
