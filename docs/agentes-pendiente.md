# Lo que un agente todavía no puede hacer

Revisado el 2026-12-27 comparando las herramientas de `mcp-server` con lo que hace el editor. Vale
igual para el chat integrado y para los agentes externos: usan las mismas herramientas (ADR-0018).

## Ver

| No puede | Hoy | Hace falta |
|---|---|---|
| Ver el 3D como imagen | `simulate_3d` da medidas y sitios | Capturar la vista de la ventana |
| Saber si la figura entera pliega plana sin abrir el 3D | `validate` es local; `simulate_3d` sí lo dice, en la ventana | Exponer el cálculo de la figura con capas, con plazo |
| Leer guías y restricciones | Nada | Añadirlas al resumen de `get_document` |

## Cambiar el patrón

| No puede | Hace falta |
|---|---|
| Poner restricciones | Exponer `editor_core::constraints` |
| Crear, elegir u ocultar capas | Operaciones de capa; respetando las que bloqueó el usuario |
| Cambiar la rejilla o recortar el papel | Operaciones sobre funciones que ya existen |
| Convertir referencias en pliegues y aceptar propuestas | Exponer `editor_core::proposals` |

## Diseñar

| No puede | Hace falta |
|---|---|
| Diseñar en papel que no sea cuadrado | Investigación: el generador supone un cuadrado |
| Añadir texturas (escamas, Miura, waterbomb) a una zona | Investigación: hay que reservar papel al diseñar y absorber los pliegues alrededor |

## Lo que NO debe poder, a propósito (ADR-0017)

Abrir o borrar archivos y proyectos, importar o exportar, leer claves, cambiar ajustes y saltarse una
capa bloqueada. Si se añade exportar, que sea pidiendo confirmación en la ventana.

## Orden propuesto

1. Capas, rejilla y propuestas.
2. Texturas, con un estudio previo sobre una sola aleta. El mapa de aletas ya da su zona.

## Hecho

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
