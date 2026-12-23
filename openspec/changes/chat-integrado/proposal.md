# Propuesta: chat integrado con la clave del usuario

## Por qué
Los agentes externos (ADR-0017) exigen tener y configurar otra herramienta. Quien solo quiere pedir «hazme un zorro» necesita poder hacerlo dentro del editor.

## Qué cambia
- Panel «Chat» a la derecha, en las tres pestañas, solo en escritorio.
- Crate `agent-chat`: bucle de agente sobre la API de Anthropic con las herramientas de `mcp-server`.
- Apartado «Chat» en los ajustes: clave y modelo.

## Fuera de alcance
Imágenes, guardar conversaciones, otros proveedores, servicio de pago propio y aprendizaje con patrones de la comunidad.

## Riesgos
- Gasto del usuario: techo por petición, gasto a la vista y nada se envía sin pulsar «Enviar».
- Fuga de la clave: solo en el almacén del sistema; nunca en archivos ni en el registro.
