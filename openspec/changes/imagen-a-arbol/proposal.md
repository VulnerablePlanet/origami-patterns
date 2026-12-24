# De una imagen al esqueleto, y del esqueleto al patrón

Pedido el 2026-12-23. Acordado antes: de la imagen sale un ÁRBOL que el usuario corrige; el patrón
se calcula después, con el generador de siempre.

## Por qué no directamente el patrón

Un modelo de lenguaje reconoce bien qué partes tiene una figura y dónde están, y no sabe calcular
pliegues que cierren. El esqueleto es lo que cada uno hace bien: lo propone el modelo, lo corrige
una persona en segundos y el patrón lo garantiza el motor.

## Qué cambia

1. **Imagen de referencia** en la pestaña Árbol: debajo del esqueleto, con opacidad, tamaño, ocultar
   y quitar. PNG, JPG y WebP; se endereza según la cámara y se reduce a 1280 píxeles. Vale también
   sin chat, para calcar. Se ofrece en la pantalla de inicio del árbol.
2. **«Proponer el esqueleto»**: abre el chat con la imagen y el encargo escritos. NO envía: gasta el
   dinero del usuario y la imagen sale de su equipo. `/esqueleto` hace lo mismo con una imagen
   adjuntada al chat.
3. **Herramienta `draw_tree`** (chat y agentes externos): articulaciones con nombre y su sitio en la
   imagen. Solo cambia el árbol, en un Ctrl+Z. Si la imagen está en el lienzo, cae encima de ella.

## Criterios

| Criterio | Cómo se comprueba |
| --- | --- |
| Cada articulación cae en su punto de la imagen | `un_esqueleto_se_coloca_sobre_la_imagen_y_da_un_patron` |
| De ese esqueleto sale un patrón que se pliega por vértices | el mismo |
| Una figura de frente sale simétrica aunque el modelo apunte un poco mal | `las_parejas_salen_simetricas` |
| Proponer no envía nada ni pisa lo que se estaba escribiendo | `asking_for_the_skeleton_only_prepares_the_message` |
| Una foto de lado sale derecha | `a_sideways_photo_is_turned_upright` |
| La imagen de un proyecto no acaba en otro | `a_picture_for_another_project_is_dropped` |
| Un modelo real acierta con las puntas | PENDIENTE: lo prueba el usuario con su clave |

## Decisiones

- La imagen no se guarda con el proyecto: el archivo `.origami` se comparte, y una foto puede ser
  privada.
- Decodificadores sueltos (`zune-jpeg`, `image-webp`) y no el crate `image` con más opciones:
  cambiárselas recompila Bevy.
- Solo escritorio, como el chat.
