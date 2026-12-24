# Propuesta: editor de árbol con pestaña propia

## Intención

El árbol es el punto de partida del diseño y era lo más pobre del editor: se dibujaba sobre el papel, con clics sueltos, sin deshacer, sin guardarse y sin copiar nada. Antes de mejorar la conversión de árbol a patrón (cambio `arbol-a-patron-rejilla`, aprobado el 2026-12-22) el usuario pidió una herramienta de árbol profesional y fácil de entender, en su propia pestaña y antes del 2D.

## Alcance

### Dentro
- Pestañas «Árbol», «Patrón 2D» y «Vista 3D» en la barra superior; un proyecto sin pliegues abre en «Árbol».
- Lienzo propio con unidades propias, longitudes a la vista y ajuste a medidas enteras y 15 grados.
- Figuras de partida: cuadrúpedo, pájaro, insecto, persona y estrellas.
- Duplicar, reflejar, repetir en círculo, copiar y pegar ramas, dividir huesos, longitud exacta, selección múltiple y simetría en vivo.
- El árbol forma parte del documento: se guarda, se autoguarda y se deshace.

### Fuera
- Qué árboles sabe convertir el motor: hoy, con seguridad, las estrellas de 4 y 5 puntas. Lo resuelve `arbol-a-patron-rejilla`.
- Ver en el patrón dónde cae cada punta del árbol (exige que el motor devuelva esa correspondencia).

## Decisiones

- **egui en vez de gizmos de Bevy**: líneas gruesas y texto nítido, y se prueba sin ventana con ratón y teclado fingidos. A cambio, el lienzo del árbol no comparte cámara con el del patrón.
- **El cuerpo (nodo 0) define las ramas**: «rama» es lo que cuelga alejándose del cuerpo. Es una regla visible y se puede cambiar con «Usar como cuerpo».
- **Unidades del árbol, no del papel**: el empaquetado solo usa proporciones, y las longitudes enteras son las que aprovechará el método de rejilla.
- **Compatibilidad**: un proyecto sin árbol se guarda igual que antes. Una versión anterior abre un proyecto con árbol, pero lo pierde si lo guarda.
