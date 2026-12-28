# Doblar la figura: texturas sin recetas

2026-12-27. Las escamas, los segmentos y las demás texturas las decide el modelo para cada figura. El
programa no trae ninguna hecha: da lo que tiene un origamista, que es ver el papel, doblarlo por donde quiera
y notar cuándo no cabe.

## Cómo funciona

- **Ver**: `view_picture` con `what=folded` dibuja la figura plegada y lo que queda encima, por delante o por
  detrás.
- **Doblar**: `fold_figure` recibe hasta 80 dobleces. Cada uno es una línea, qué se mueve y hacia dónde
  (delante, detrás o como quepa).
- **Notar**: se comprueba el orden de capas de la figura entera. Si el papel se atraviesa no cambia nada, y el
  error dice en qué doblez y qué capas chocan.

Lo que se mueve son trozos enteros: todo el papel que queda al otro lado de la línea y sigue unido. Es la
condición para que el papel no se rompa, y vale para cualquier línea (`engine/src/refold.rs`).

## Lo comprobado

| Prueba | Resultado |
|---|---|
| 200 hojas con hasta cinco dobleces al azar, moviendo un trozo al azar | El papel cierra siempre |
| Cuatro plisados en cada dirección, rectos y oblicuos | Pliegan; 9 capas |
| Cinco plisados de inclinación, paso y fondo distintos | Pliegan; 7 capas |
| Tres filas y tres columnas sobre un perro de cuerpo ancho | Pliega; 102 capas, 1 a 1,5 s cada tanda |

No se ha probado con un modelo real, ni con papel.

## Límites

- **Grosor.** Una figura diseñada ya junta muchas capas: el perro, 50 antes de darle textura. Donde un plisado
  cruza las patas se duplican. El resultado da el número y el modelo avisa, pero no lo evita.
- **Esquinas hundidas.** En dos plisados que se cruzan en ángulo recto no se puede hundir la esquina de la
  teja: la tira vecina queda atrapada dentro. Es del papel, no del programa.
- **Dobleces de varias líneas a la vez** (giros, aplastados): no salen de reflejar trozos. El modelo dibuja sus
  pliegues con `edit_document`, calcula montes y valles y mira la figura.
- Cada pliegue nuevo parte las líneas que toca, así que el patrón gana trazos: el perro pasa de unos cientos a
  1.027.
- La vista se ancla a la hoja lisa más grande. Si cambia, el resultado lo dice (`view_moved`) y hay que volver
  a mirar.
