# Lo que un agente todavía no puede hacer

Revisado el 2026-12-27 comparando las herramientas de `mcp-server` con lo que hace el editor. Vale
igual para el chat integrado y para los agentes externos: usan las mismas herramientas (ADR-0018).

## Ver

| No puede | Hoy | Hace falta |
|---|---|---|
| Ver el patrón, el árbol o el 3D como imagen | Solo lee coordenadas | Una herramienta que devuelva un PNG, para modelos con visión |
| Saber cómo quedó el plegado 3D | `simulate_3d` dice si se construyó | Devolver etapas, tramos aproximados, estirado y traspaso, que la pista ya mide |
| Saber si la figura entera pliega plana | `validate` es local | Exponer el cálculo de la figura con capas, con plazo |
| Saber qué aleta es cada zona del papel | Huesos y longitudes, sin nombres | Nombre, punta, bisagra y zona; caducan si se edita el patrón |
| Saber qué tiene seleccionado el usuario | Nada | Añadir la selección a `session`: «cambia ESTO» |
| Leer capas, rejilla, guías y restricciones | Solo si un trazo está bloqueado | Añadirlas al resumen de `get_document` |

## Cambiar el patrón

| No puede | Hace falta |
|---|---|
| Copiar, repetir en fila o alrededor de un punto | Operaciones en `edit_document`; el editor ya duplica |
| Partir un trazo o marcarlo «sin plegar» | Operaciones sobre funciones que ya existen |
| Construir con los axiomas de Huzita-Justin | Exponer `editor_core::axioms`: puntos exactos sin que el modelo haga cuentas |
| Poner restricciones | Exponer `editor_core::constraints` |
| Crear, elegir u ocultar capas | Operaciones de capa; respetando las que bloqueó el usuario |
| Cambiar la rejilla o recortar el papel | Operaciones sobre funciones que ya existen |
| Convertir referencias en pliegues y aceptar propuestas | Exponer `editor_core::proposals` |
| Reintentar montes y valles ignorando los importados | Un parámetro explícito, como el botón del editor |

## Diseñar

| No puede | Hace falta |
|---|---|
| Retocar un hueso | Redibuja el árbol entero. Operaciones sobre el árbol: mover, alargar, añadir, quitar |
| Pedir una rejilla mínima | Un parámetro que solo suba la que se calcula; más rejilla es más papel y más lento |
| Diseñar en papel que no sea cuadrado | Investigación: el generador supone un cuadrado |
| Añadir texturas (escamas, Miura, waterbomb) a una zona | Investigación: hay que reservar papel al diseñar y absorber los pliegues alrededor |

## Lo que NO debe poder, a propósito (ADR-0017)

Abrir o borrar archivos y proyectos, importar o exportar, leer claves, cambiar ajustes y saltarse una
capa bloqueada. Si se añade exportar, que sea pidiendo confirmación en la ventana.

## Orden propuesto

1. Mapa de aletas y resultado del 3D: sin ellos el modelo trabaja a ciegas.
2. Retocar el árbol por partes: es lo que más se pide después de ver el primero.
3. Copiar y repetir, sin plegar, axiomas.
4. Imagen del patrón.
5. Rejilla mínima y reintento de montes y valles.
6. Texturas, con un estudio previo sobre una sola aleta.

## Hecho en esta revisión

- Cada fallo de `validate` y `assign_folds` trae sus líneas, sus ángulos y hacia dónde tendría que ir
  una línea para arreglarlo.
- `edit_document` con `dry_run` enseña los fallos que tendría un cambio, sin aplicarlo.
