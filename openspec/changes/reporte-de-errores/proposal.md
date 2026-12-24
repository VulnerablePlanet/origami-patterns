# Reportar un problema (fase 1, sin servidor)

Aprobado el 2026-12-24. Contexto y fase 2 en `docs/arquitectura.md`.

## Qué cambia

1. **«Reportar un problema…»** en el menú Ayuda, en la paleta de comandos y en Ajustes › Acerca de
   (también desde la lista de proyectos). Escritorio y web.
2. **Tras un cierre inesperado**, el siguiente arranque ofrece contarlo, una sola vez (escritorio).
3. **El editor no envía nada.** Abre GitHub con el issue escrito; lo publica la persona con su
   cuenta. Antes ve y puede cambiar todo el texto.
4. **Datos incluidos:** versión, sistema, gráfica, pantalla, número de trazos, último aviso y fallo
   anterior. Se quitan rutas, correos y claves. El patrón nunca se incluye solo: se guarda una copia
   `.json` para arrastrarla.
5. **`report-label.yml`** pone la etiqueta `bug`.

## Decisiones medidas

- La etiqueta no va en la dirección: GitHub documenta un 404 para quien no tiene permiso.
- La dirección no pasa de 6 000 caracteres: con 7 000 GitHub ya falla (500, 502 y 414). Si el texto no
  cabe, se copia entero y se pide pegarlo.

## Criterios

| Criterio | Cómo se comprueba |
| --- | --- |
| No salen carpetas personales, correos ni claves en los datos | `lo_personal_no_sale_en_los_datos` |
| Llega a GitHub lo mismo que se enseñó | `la_direccion_lleva_el_reporte_entero` |
| Un texto largo no se pierde | `un_reporte_largo_se_copia_en_vez_de_perderse` |
| Cerrar por descuido no borra lo escrito | `lo_escrito_sobrevive_a_cerrar_y_no_a_enviar` |
| Solo se pregunta por el fallo del arranque anterior | `solo_cuenta_el_fallo_del_arranque_anterior` |
| La marca del editor y la del flujo son la misma | `el_flujo_reconoce_la_marca_del_editor` |

## Fuera

Receptor propio y reportes sin cuenta (fase 2). Guardar los fallos en la web: va con la web beta.
