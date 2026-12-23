# Delta: integrated-chat

## ADDED Requirements

### Requirement: Servicios propios
El usuario DEBE poder añadir, cambiar y quitar servicios compatibles con OpenAI o con Anthropic, indicando dirección, clave y modelos. Buscar los modelos NO DEBE exigir guardar antes, y si falla DEBE poder escribirse su nombre a mano.

#### Scenario: Un modelo del propio equipo
- GIVEN un servicio en `localhost`
- WHEN se añade sin clave
- THEN se puede usar en el chat

### Requirement: Una clave solo va a su servicio
Una clave DEBE enviarse solo a la dirección para la que se guardó, sin seguir redirecciones, y cifrada salvo en el propio equipo o la red local.

#### Scenario: Cambia la dirección
- GIVEN un servicio con su clave guardada
- WHEN se cambia su dirección a otro sitio
- THEN la clave anterior se borra y se pide otra

### Requirement: Cambiar de modelo sin perder la conversación
El modelo DEBE poder cambiarse desde el chat en cualquier momento. El siguiente DEBE recibir lo dicho y lo hecho, y NO DEBE recibir los datos internos del anterior.

### Requirement: Adjuntar
Un mensaje DEBE admitir imágenes y patrones en texto. Las imágenes DEBEN salir sin sus datos ocultos, y NO DEBEN enviarse a un modelo que no las entiende.

### Requirement: Comandos
Al escribir «/» el chat DEBE ofrecer los comandos que casan, con el teclado o el ratón. Uno que no existe NO DEBE enviarse al modelo.

### Requirement: Lo pasajero se repite solo
Un fallo pasajero DEBE repetirse un máximo de tres veces, a la vista y sin duplicar texto. Los demás DEBEN decir qué pasa y ofrecer lo que lo arregla. La clave NO DEBE aparecer en ningún mensaje.
