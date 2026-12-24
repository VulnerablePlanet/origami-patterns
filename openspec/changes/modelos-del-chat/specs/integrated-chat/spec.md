# Delta: integrated-chat

## ADDED Requirements

### Requirement: Proveedores
NO DEBE haber ningún proveedor puesto de antemano. El usuario DEBE poder añadir, cambiar y quitar los de un catálogo, con solo su clave, o servicios propios compatibles con OpenAI o con Anthropic, indicando dirección, clave y modelos. Buscar los modelos NO DEBE exigir guardar antes, y si falla DEBE poder escribirse su nombre a mano.

#### Scenario: Un modelo del propio equipo
- GIVEN un servicio en `localhost`
- WHEN se añade sin clave
- THEN se puede usar en el chat

### Requirement: Nada se envía sin destino
El chat DEBE abrirse siempre listo para escribir. Sin proveedor, sin modelo o sin una clave que valga NO DEBE enviar nada, y DEBE decir qué falta y ofrecer arreglarlo sin perder lo escrito.

#### Scenario: Se elimina el proveedor en uso
- GIVEN dos proveedores y un modelo elegido del primero
- WHEN se elimina el primero
- THEN no se elige ningún modelo del segundo hasta que lo haga el usuario

#### Scenario: Una clave mal pegada
- GIVEN el formulario de un proveedor
- WHEN se pega `API_KEY=sk-…` o la clave entre comillas
- THEN se avisa en el campo y no se guarda ni se envía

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
