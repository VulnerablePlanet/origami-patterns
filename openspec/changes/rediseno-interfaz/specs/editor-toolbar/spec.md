# Delta: editor-toolbar

## ADDED Requirements

### Requirement: Barra flotante
Árbol y Patrón 2D DEBEN mostrar sobre el lienzo una barra compacta de iconos con sus herramientas, incluida la mano. Cada botón DEBE decir su nombre y su tecla al pasar el ratón. Si el lienzo es bajo, los botones pasan a otra columna.

### Requirement: Se ve qué está en uso
La barra DEBE distinguir la herramienta en uso, la elegida mientras otra la sustituye, la pluma y los interruptores encendidos.

#### Scenario: Mano prestada
- GIVEN «Dibujar» elegida
- WHEN se mantiene Espacio
- THEN la mano figura en uso y «Dibujar» sigue marcada como la elegida

## MODIFIED Requirements

### Requirement: panel acotado y con desplazamiento
El panel de propiedades pasa a la DERECHA. Conserva el ancho acotado y el desplazamiento.

### Requirement: ver marcas y rejilla
«Ver marcas» y la visibilidad de la rejilla pasan de casillas del panel a botones de la barra.
