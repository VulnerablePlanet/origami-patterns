# Propuesta: cualquier modelo en el chat

## Por qué
El chat solo hablaba con Claude. Quien ya paga otro servicio, o tiene un modelo en su equipo, no podía usarlo. Tampoco se podían adjuntar archivos.

## Qué cambia
- Apartado «Modelos» en los ajustes: proveedores de un catálogo o propios, su clave y sus modelos.
- Selector de modelos en el chat, con todos los servicios juntos y sin perder la conversación.
- Adjuntar imágenes y patrones: botón, soltar o pegar.
- Comandos con «/» para este editor.
- Reintentos automáticos y fallos con su arreglo al lado.

## Fuera de alcance
Nivel de razonamiento, conversaciones guardadas, PDF en el chat y perfiles de agente (ver ADR-0019).

## Riesgos
- Mandar una clave a quien no es: va unida a la dirección, sin redirecciones y cifrada.
- Servicios que entienden el protocolo a su manera: se manda lo mínimo y se lee con tolerancia.
