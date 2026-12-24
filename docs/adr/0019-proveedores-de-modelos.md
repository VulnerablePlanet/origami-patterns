# ADR-0019 — Cualquier modelo en el chat: proveedores propios, adjuntos y comandos

- **Estado:** aceptada (2026-12-23). Sustituye el punto 4 («Solo Claude por ahora») del
  [ADR-0018](0018-chat-integrado.md) y su regla «otra clave, otra conversación». Lo demás sigue.
- **Contexto:** el usuario quiere usar el modelo que ya paga o uno de su equipo, cambiar de uno a
  otro en mitad de la conversación, adjuntar archivos y tener comandos. La referencia de uso es el
  apartado de modelos de DeepSeek Harness; se toman las ideas, no su código.

## Decisión

1. **Dos protocolos bastan:** el de Anthropic, con su SDK, y Chat Completions de OpenAI, que hablan
   casi todos los demás (Gemini, DeepSeek, OpenRouter, Ollama, LM Studio…). Este va directo sobre
   `reqwest`, que ya traía el SDK.
2. **Un proveedor es un dato, no código:** nombre, protocolo, dirección y modelos, en
   `preferences.json`. Al principio no hay ninguno: Anthropic es uno más del catálogo
   (`provider::CATALOG`), que trae nombre, protocolo, dirección y página de claves de los conocidos.
3. **La conversación no es de ningún proveedor** (`agent_chat::conversation`); cada protocolo la
   traduce. Lo que solo entiende quien contestó (el razonamiento firmado de Claude, la firma de las
   llamadas de Gemini, el razonamiento de DeepSeek) vuelve solo a él y con la misma clave.
4. **La clave va unida a la dirección.** Se guarda en el almacén del sistema con el nombre
   `proveedor@origen`: si cambia la dirección, la clave no se manda al sitio nuevo. Sin
   redirecciones, y `http://` solo en el propio equipo o la red local.
5. **Los modelos se preguntan al servicio** con lo que hay en el formulario, sin guardar. Si no
   contesta, se escriben a mano: preguntar nunca es obligatorio.
6. **Los adjuntos viajan en el mensaje:** imágenes sin sus datos ocultos (una foto lleva dentro
   dónde se hizo) y patrones como texto, marcados como material y no como instrucciones.
7. **Sin proveedor, modelo o clave no se envía** (`client::chat::gate`). El chat se abre igual, deja
   escribir y dice qué falta con el botón que lo arregla. Si el modelo elegido desaparece no se pasa
   a otro: la conversación y el gasto irían a quien nadie ha elegido.
8. **El formulario comprueba antes de guardar:** nombre repetido, dirección, clave mal pegada (con
   comillas, o la línea entera de un archivo de configuración) y al menos un modelo. Lo mal escrito
   se dice al momento; lo vacío, al intentar guardar.

## Fallos

- **Lo pasajero se repite solo:** sin conexión, saturado, límite de uso, sin contestar a tiempo,
  respuesta cortada o en blanco. Hasta tres veces, esperando el doble cada vez o lo que pida el
  servicio (como mucho 30 segundos), y a la vista. Los reintentos del SDK están apagados para no
  multiplicarlos.
- **Lo demás se explica** con lo que lo arregla al lado: revisar el proveedor, elegir otro modelo o
  empezar otra conversación. El mensaje original va en «Detalles», sin la clave.
- **Lo que no serviría no se envía:** un comando mal escrito, o una imagen a un modelo que no las ve.

## Lo que se ha dejado fuera

| De la referencia | Por qué |
|---|---|
| Nivel de razonamiento por modelo | Cada servicio lo llama distinto; Claude va en el punto medio |
| Perfiles de agente, complementos, terminal | No hay código que ejecutar: solo el patrón |
| Guardar y resumir conversaciones | Es otro cambio; al llenarse, se ofrece empezar otra |
| Claves de las variables de entorno | Una aplicación de escritorio no las recibe siempre, y usar una sin decirlo gastaría dinero de alguien |
| Protocolo propio de Gemini | Google ofrece también el de OpenAI, que es el que se usa |
| PDF en el chat | El editor ya los importa como patrón, que es para lo que sirven aquí |

## Consecuencias

- Un modelo pequeño puede no saber usar las herramientas. Se detecta y se dice, pero la calidad
  del resultado depende del modelo elegido.
- El coste solo se calcula con los modelos de Claude conocidos y donde el servicio lo dice
  (OpenRouter). Con los demás se enseñan los tokens, sin inventar un precio.
- Si un modelo entiende imágenes se supone por su nombre; el usuario lo corrige en el formulario.
- Con el chat abierto, un archivo soltado sobre el editor se adjunta en vez de importarse. La
  indicación en pantalla lo dice.
- Pendiente: probarlo con cada servicio real. Las pruebas usan servidores simulados.
