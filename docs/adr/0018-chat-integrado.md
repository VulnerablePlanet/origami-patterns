# ADR-0018 — Chat integrado: Claude dentro del editor, con la clave de API del usuario

- **Estado:** aceptada (2026-12-23). Complementa el
  [ADR-0017](0017-agentes-externos-por-mcp.md): allí el usuario trae su herramienta; aquí no
  necesita ninguna. No reactiva la IA antigua (`AI_ENABLED = false`).
- **Contexto:** el usuario quiere pedir figuras y cambios con sus palabras sin salir del editor,
  con su propia clave y un bucle de agente nuestro que use TODAS las herramientas del editor.

## Decisión

1. **Las mismas herramientas que los agentes externos.** `mcp_server::LocalTools` las llama dentro
   del proceso, sin puerto ni token. Una herramienta nueva sirve a los dos.
2. **El bucle es nuestro**, sobre la API de mensajes y con el SDK oficial (`anthropic`), en el crate
   `agent-chat`: no conoce Bevy y se prueba entero con un Anthropic simulado.
3. **La clave solo vive en el almacén de credenciales del sistema** (`keyring`). Nunca en un
   archivo, un `.origami`, el autoguardado ni el registro (misma regla que el ADR-0011). Si no hay
   almacén, vale para esa sesión y se dice.
4. **Solo Claude por ahora.** Lo que depende del proveedor está en `agent-chat`.
5. **Solo escritorio**, como el ADR-0017. En la web la clave quedaría al alcance de la página.
6. **Nada arranca hasta abrir el panel:** ni hilo, ni red, ni almacén de credenciales.

## Por qué así

| Alternativa | Por qué no |
|---|---|
| Managed Agents (el bucle lo ejecuta Anthropic) | Las herramientas viven en esta ventana, y se pidió un bucle propio |
| Hablar MCP con nuestro propio servidor | Abrir un puerto y un token para llamarse a uno mismo |
| Clave en `config.json` | Un secreto que gasta dinero, en claro, y que se sube o comparte sin querer |
| Leer `ANTHROPIC_API_KEY` del entorno | Gastaría de una cuenta que el usuario no eligió aquí |
| Pedir permiso para cada cambio | Cada cambio ya es UN Ctrl+Z (ADR-0005); preguntar estorba más de lo que protege |

## Reglas del bucle

- **Solo se añade al final.** Los bloques de razonamiento valen detrás de lo mismo que tenían
  delante, y la caché también. La excepción: una petición rechazada sale entera, para que no
  envenene lo que sigue.
- **Cada llamada tiene su resultado**, también al detenerlo a mitad: lo que no llegó a ejecutarse
  consta como interrumpido, y lo que sí se hizo, como hecho.
- **Las herramientas se ejecutan solo si la respuesta acabó para eso**, y sus argumentos se validan
  contra el esquema antes de tocar nada.
- **Techo de 40 respuestas por petición:** es el dinero del usuario.
- **Otro proyecto, otra conversación.** Lo que quede en la cola de la anterior se tira.
- **Otra clave, otra conversación:** el razonamiento solo vale en la cuenta que lo produjo.
- **Relevo:** si un filtro de seguridad rechaza la petición, contesta otro modelo (`fallbacks:
  "default"`, en beta) y se avisa. Haiku no lo admite.

## Consecuencias

- El texto de la conversación y el patrón abierto se envían a Anthropic. Se dice antes de pedir la
  clave, junto con los 30 días de conservación que exige Claude Opus 5.6.
- El gasto que se enseña es aproximado: los precios están en `agent_chat::model` y hay que
  revisarlos cuando cambien. No cuenta lo gastado en una respuesta detenida a mitad.
- La conversación no se guarda: se pierde al cerrar.
- El cifrado usa `ring`, no `aws-lc`, para no añadir otra licencia a los instaladores.
- Pendiente: adjuntar una imagen y sacar de ella el árbol; guardar conversaciones; otros
  proveedores.
