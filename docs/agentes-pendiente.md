# Lo que un agente todavía no puede hacer

Revisado el 2026-12-29 comparando las herramientas de `mcp-server` con lo que hace el editor. Vale
igual para el chat integrado y para los agentes externos: usan las mismas herramientas (ADR-0018).

## Diseñar

| No puede | Hace falta |
|---|---|
| Diseñar en papel que no sea cuadrado | Investigación: el generador supone un cuadrado |
| Quitar grosor antes de dar textura: las patas de una figura diseñada juntan decenas de capas | Investigación en el generador |
| Elegir entre varios órdenes de capas: si la figura admite más de uno, sale siempre el mismo | Restricciones al resolver las capas («esta zona, delante») |

## Lo que NO debe poder, a propósito (ADR-0017)

Abrir o borrar archivos y proyectos, importar o exportar, leer claves, cambiar ajustes y saltarse una
capa bloqueada. Si se añade exportar, que sea pidiendo confirmación en la ventana.

## Orden propuesto

1. Quitar más grosor en el generador: es lo que impide dar escamas a un animal con muchas puntas. El primer
   intento con un modelo real (pangolín, DeepSeek, 2026-12-28) chocó con eso: 268 capas. La búsqueda ya da
   la más fina de las colocaciones que caben en el mismo papel (un pangolín con dedos, de 168 a 114 capas;
   en los bancos, un 6 % menos de media). Bajar más exige otra construcción: la figura cae en una tira de
   media unidad.
2. Escamas solo en el lomo: hechas hasta 4 crestas por figura (`docs/estudio-escamas-lomo.md`). Falta aprovechar el
   papel que asoma a los lados, que es lo que impide tener muchas.
3. Repetir la prueba con un modelo real, ahora que puede leer la figura sin verla.

## Hecho

- `view_picture` con `what=motion`: el papel en 3D en cualquier momento del plegado (`fold`) y desde cualquier
  ángulo (`turn`, `tilt`), ampliando la zona del papel que se quiera. Dice cuánto se estira y dónde se
  atraviesa. No abre nada en la ventana del usuario. Usa la pista rápida (`docs/estudio-plegado-3d-rapido.md`).
- `design_from_tree` compara otros anchos del cuerpo (`other_widths`): capas y tamaño. El mismo cocodrilo va
  de 80 capas estrecho a 38 con ancho 1.
- Volver a un estado anterior en una llamada (`history` con `restore`): los 30 últimos que dejaron los agentes.
  Es un paso nuevo, que se deshace, y se niega si el usuario ha cambiado el dibujo después.
- `fold_figure` con `dry_run` da la figura que saldría, y `edit_document` avisa si deja sin plegar un patrón que
  plegaba (comprobaciones locales).
- Pausa antes del 3D: el chat para en el patrón 2D y pregunta. Si el patrón cambió en esa misma petición,
  `simulate_3d` no se ejecuta y el modelo recibe que tiene que preguntar. Botones «Plegar en 3D» y «Ver el
  patrón». A los agentes externos (MCP) solo se les pide en las instrucciones.
- `read_figure`: la figura plegada en texto (puntas, ancho y capas a lo largo, qué se ve encima), para los
  modelos que no ven. Antes doblaban a ciegas.
- El diseño y los dobleces avisan si la figura es muy gruesa, para decírselo al usuario antes de gastar.
- El plazo detiene de verdad el cálculo de capas, y el chat se para tras seis fallos seguidos.
- `fold_figure`: el modelo dobla la figura ya plegada por la línea que quiera, tantas veces como quiera, y
  salen los pliegues del papel. No hay texturas de catálogo: escamas, placas o segmentos los inventa él.
  Detalles y límites en `docs/doblar-la-figura.md`.
- `view_picture` con `what=folded`: la figura plegada con lo que queda encima, por delante y por detrás. Si
  no pliega entera, lo dice.
- Cuerpo ancho: `body_width` al dibujar o diseñar y `set_body_width` en `edit_tree`. El resultado dice si
  hubo que alargar la cabeza o la cola. El usuario lo tiene en el panel del árbol.
- Cada fallo de `validate` y `assign_folds` trae sus líneas, sus ángulos y hacia dónde tendría que ir
  una línea para arreglarlo.
- `edit_document` con `dry_run` enseña los fallos que tendría un cambio, sin aplicarlo.
- Las partes del árbol tienen nombre, que se guarda con el proyecto. `edit_tree` las retoca una a una:
  alargar, añadir, quitar, mover y renombrar, a los dos lados a la vez.
- `flaps`: qué zona del papel es cada punta. Caduca al mover, añadir o quitar líneas.
- `simulate_3d` espera al plegado y dice si se completó, cuántas etapas son aproximadas, cuánto se
  cruza y se estira el papel, y dónde están los fallos.
- `edit_document` copia en fila, en vuelta y en espejo; parte un pliegue; lo deja sin plegar; y dibuja
  un pliegue por lo que hace (los siete axiomas de Huzita-Justin).
- `min_grid` pide una rejilla mayor e `ignore_imported` recalcula los montes y valles importados.
- El agente ve la selección del usuario, las capas y la rejilla.
- `view_picture` devuelve el patrón o el árbol dibujados: amplía una zona, resalta líneas, numera las
  aletas y rodea lo que no pliega. Solo se ofrece a los modelos que ven imágenes.
- `edit_document` crea, elige, renombra, oculta y borra capas y pasa líneas de una a otra; cambia o
  apaga la rejilla; recorta el papel; y hace pliegue una línea de referencia (`set_kind`).
- `suggest_fixes` dice qué le falta a un dibujo para plegar y `accept_fixes` lo aplica.
- `constrain` mueve líneas para que sean paralelas, simétricas, de una longitud… sin despegar las que se
  tocan ni sacarlas del borde. `get_document` enseña las restricciones, si se cumplen, y las guías.
