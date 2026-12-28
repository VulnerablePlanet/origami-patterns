# ADR-0017 — Agentes externos: el editor de escritorio es un servidor MCP

- **Estado:** aceptada (2026-12-22). Independiente de la IA propia de la app, que sigue
  oculta (`AI_ENABLED = false`). Se apoya en el
  [ADR-0013](0013-almacen-local-de-proyectos.md) (datos locales) y no cambia el ADR-0011.
- **Contexto:** el usuario quiere que cualquier herramienta que ya use (Claude Code, Codex,
  Antigravity…) maneje el proyecto abierto, sin retrasos ni inconsistencias. Quien lleva
  la conversación y paga el modelo es ESA herramienta: el editor no necesita modelo ni
  clave de API, solo una puerta bien hecha.

## Decisión

1. **La app es SERVIDOR MCP, no cliente.** Con el SDK oficial en Rust, `rmcp`.
2. **Transporte: Streamable HTTP en `127.0.0.1`**, sin sesiones y con respuesta JSON.
3. **Tres piezas.** `agent-tools` (puro, compila a wasm32) tiene el contrato: operaciones,
   esquemas y consultas. `mcp-server` (nativo) pone transporte, herramientas y límites.
   `client::agents` aplica el resultado en el hilo de la ventana.
4. **Una sola primitiva de escritura:** «sustituye el documento BASE por ESTE». Todo se
   calcula fuera del hilo de la ventana, sobre una copia, y solo se escribe si el documento
   abierto sigue siendo el base. Si no, conflicto y nada cambia.
5. **Apagado por defecto**, con un token que se crea al encenderlo.
6. **Solo escritorio.** Un navegador no puede escuchar en un puerto.

## Por qué así

| Alternativa | Por qué no |
|---|---|
| Function calling propio | Ata a un proveedor, exige clave de API y no sirve a las herramientas que el usuario ya tiene |
| MCP por stdio | El cliente LANZA el proceso: sería otro editor sin ventana, no el que está abierto. Haría falta un segundo binario de puente |
| WebSocket o JSON-RPC propio | Ningún agente lo habla: habría que escribir un adaptador por herramienta |
| Escribir en el archivo `.origami` | Choca con el autoguardado y el bloqueo de proyecto, y no se ve en vivo |

## Cómo se garantiza la consistencia

- **Todo o nada:** un lote que falla en la operación 7 no aplica las 6 primeras.
- **Revisión:** huella del documento entero. El agente puede exigir la que leyó.
- **Varios agentes:** las ediciones van de una en una; ninguna se pierde.
- **Una orden caducada no se aplica tarde:** si la ventana no la cogió a tiempo, se anula.
- **Una llamada = un Ctrl+Z** (ADR-0005), también al generar un patrón entero.
- **Nada en silencio:** un punto fuera del papel o un id inexistente es un error. El editor
  recorta e ignora por comodidad del ratón; un agente necesita saberlo.
- **Imán:** los puntos se llevan al vértice, cruce, nodo o borde que ya hay a menos de una
  milésima del papel. El planarizador exige coincidencia de `1e-12` y un modelo escribe
  pocos decimales.

## Cómo se evita el retraso

- La ventana solo copia, compara y sustituye; como mucho 16 peticiones por fotograma.
- Cada petición DESPIERTA el bucle de la ventana, que dormita con el foco en la terminal.
- Lecturas resumidas y paginadas (100 trazos por defecto, 500 como mucho).
- Cálculos pesados: dos a la vez y 45 s como máximo, por debajo de los 60 s con los que
  Codex abandona. Todos se cancelan si vence el plazo o el agente se va.
- `validate` hace solo las comprobaciones locales: la completa tarda más de un minuto con
  886 pliegues.

## Diseñar una figura

`design_from_tree` recibe PARTES con nombre («cabeza de 2, sale del cuello», «patas de 3, por
parejas»), no coordenadas: un modelo de lenguaje describe bien un esqueleto y calcula mal
posiciones, y con coordenadas a ojo ni las longitudes salen enteras ni los lados iguales.
`editor_core::tree_parts` dibuja el árbol y el patrón sale por el mismo camino que «Generar patrón
2D». El árbol queda en el documento: el usuario lo retoca en la pestaña Árbol y el agente puede
diseñar otra vez a partir de él, sin `parts`.

`sketch_figure` recibe las mismas partes y deja SOLO el árbol: el modelo lo dibuja, explica qué ha
elegido y espera. El usuario lo corrige, pide cambios o dice que siga, y entonces
`design_from_tree`, sin `parts`, parte de lo que haya. Un árbol malo no se arregla después: medido
con un pangolín (2026-12-26), uno de 14 puntas dio 1584 pliegues y no terminó de plegarse en 9
minutos; el de 6 puntas, 190 pliegues y 17 segundos.

`edit_tree` retoca ese árbol nombrando sus partes. Los nombres se guardan con cada nodo, así que un
retoque conserva lo que el usuario corrigió, cosa que volver a dibujar no hace. Un nodo sin nombre
(dibujado con el ratón) se nombra por su número, que no cambia durante el lote.

El documento guarda además dónde quedó cada punta en el papel (`flaps`), con la huella de las líneas a
las que corresponde. Si las líneas cambian, el mapa deja de valer solo; al deshacer, vuelve.

`draw_tree` es para copiar una figura de una IMAGEN, y ahí sí van coordenadas (de 0 a 1000 en cada
lado): lo que importa es que cada articulación caiga sobre la imagen que el usuario tiene en el
lienzo, para corregirla de un vistazo. Solo deja el esqueleto. Las longitudes salen aproximadas y
las redondea el generador; `mirror_of` hace exactas las parejas, que a ojo nunca lo serían.

**Mirar el dibujo (2026-12-27).** `view_picture` devuelve un PNG del patrón o del árbol. Se dibuja a
partir del documento, no de la pantalla: no depende de lo que el usuario tenga abierto ni ampliado, y
se prueba sin ventana. Lo marcado va numerado y los números se explican en el texto, así que no hace
falta una fuente. En el chat, el resultado de una herramienta de Chat Completions solo admite texto:
la imagen va detrás, como un mensaje del usuario. A un modelo que no ve imágenes no se le ofrece.

**Capas y arreglos (2026-12-27).** Una capa bloqueada es del usuario: un agente no la desbloquea, ni la
oculta, ni la borra, ni pierde líneas al recortar el papel. `suggest_fixes` y `accept_fixes` son dos
herramientas para que la primera sea de solo lectura. No se guarda nada entre las dos: el cálculo es
determinista y aceptar lo repite, así que exige la revisión que se miró.

**Restricciones (2026-12-27).** El panel del editor resuelve las restricciones moviendo cada línea por
su cuenta, y el usuario ve si algo se despega. Un agente no lo ve, así que `constrain` le añade al mismo
solucionador lo que se da por supuesto (lo unido sigue unido, lo del borde se desliza por él, lo
bloqueado no se mueve) y comprueba el resultado. Si algo no se cumple, o el patrón cerraba y dejaría de
cerrar, no cambia nada.

## Seguridad

- Escucha solo en `127.0.0.1`; no hay opción para abrirlo a la red.
- Token de 122 bits en CADA petición. Se rechaza todo `Origin` y todo `Host` que no sea
  local: una página web no puede usar el navegador del usuario para llegar aquí.
- Las herramientas solo tocan el documento abierto: ni archivos, ni otros proyectos, ni
  órdenes del sistema.
- El token va en claro en `agents.json`, en la carpeta de configuración (`0600` en Unix).
  La prohibición del ADR-0011 es para el refresh token de OAuth, que abre una cuenta en
  la nube desde cualquier sitio; este solo sirve en este equipo, y quien puede leer ese
  archivo ya puede leer los proyectos. Nunca va al registro.
- No se anuncia OAuth: Claude Code puede ignorar la cabecera fija si lo encuentra.

## Consecuencias

- Dos crates nuevos y `tokio` con red en el binario de ESCRITORIO. La web no los compila.
- Dos ventanas del editor no comparten puerto: la segunda lo dice y no se conecta.
- Pendiente, si hace falta: exportar, restricciones y axiomas como herramientas; elegir
  proyecto desde el agente.
