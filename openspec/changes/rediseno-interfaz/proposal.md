# Rediseño de la interfaz

## Por qué

- Las herramientas eran botones de texto dentro de un panel: la mano no se veía y no estaba claro cuál se usaba.
- En el árbol, cada línea salía del final de la anterior: había que deshacer o elegir otro nodo para empezar en otro sitio.
- Los ajustes estaban repartidos (F1-F3, «Carpeta de proyectos…», «Agentes») y los colores, fijos en el código.

## Qué cambia

- **Barra flotante** de iconos a la izquierda del lienzo, en Árbol y Patrón 2D, con aviso emergente (nombre, tecla y para qué sirve).
- **Panel de propiedades a la derecha**, en secciones plegables con icono. Lo que está en la barra no se repite en el panel.
- **Barra superior**: menús, pestañas del flujo, acciones con icono y una sola acción principal con color.
- **Líneas libres** en el árbol: cada una empieza donde se pulsa.
- **Ajustes** en una ventana única (`Ctrl+,`), con seis temas y tres tamaños. La carpeta de proyectos se cambia solo ahí.
- **Temas propios**: a partir de uno de serie, con cinco colores principales y el resto plegado.

## Decisiones

| Decisión | Alternativa | Motivo |
|---|---|---|
| Un tema es un dato (`theme::Palette`) | Colores en cada archivo | Los temas creados por el usuario serán otro `Palette`, sin tocar las pantallas |
| Iconos Phosphor como fuente (`egui-phosphor`, MIT) | Imágenes SVG | Se tiñen con el tema, son nítidos a cualquier tamaño y pesan unos 490 KB |
| Preferencias en `preferences.json` / `localStorage` | Dentro del proyecto | Son de la persona: un proyecto compartido no debe cambiar el tema de otra |
| Cinco colores principales; los secundarios se calculan | Enseñar los 25 de golpe | Un tema coherente en un minuto, y el detalle para quien lo busque |
| Avisar del contraste y ofrecer corregirlo | Impedir colores que no se lean | Los límites orientan, no prohíben |
| Cada ajuste se aplica al momento | «Aceptar» y «Cancelar» | Se ve el resultado sin cerrar la ventana |

## Fuera de alcance

- Compartir temas entre equipos o personas.
- Cambiar los atajos de teclado.
