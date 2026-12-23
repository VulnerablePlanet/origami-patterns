# Tareas: del árbol al patrón por rejilla

## Fase 0: bancos y línea base
- [x] Bancos A (69) y B (200) fijos en `engine/tests/fixtures/grid_design/`
- [x] Medidor en `engine/tests/grid_design_test.rs` y cifras del camino actual

## Fase 1: colocación y plegado
- [x] `grid_design::{lengths, placement, folding}`
- [x] Geometría válida en el 100 % de A y B
- [x] Demostración de que el plegado cierra (documentación de `folding`)

## Fase 2: montes, valles y capas
- [x] `grid_design::layers`: búsqueda con puntas separables y certificado aparte
- [x] Colocaciones por el borde en el orden del contorno del árbol
- [x] Criterios 1, 2, 3, 5, 8 y 10

## Fase 3: escala
- [x] Criterio 4 y el dragón (salieron con la fase 2)
- [ ] Decidir si aún hace falta construir el orden de capas en vez de buscarlo

## Fase 4: simetría, papel y longitudes no enteras
- [x] Criterio 7: papel perdido, de 13 % a 8,7 % (A); el objetivo no es alcanzable con rejilla recta
- [ ] Revisar ese objetivo con el usuario
- [x] Criterio 11: simetría, 63 de 63
- [x] Criterio 6: longitudes a ojo aproximadas y error a la vista

## Fase 5: editor y MCP
- [x] Conectar la pestaña Árbol, en segundo plano y cancelable
- [x] Probarlo a mano en la aplicación real
- [x] Herramienta MCP `design_from_tree` con partes en palabras (rama `feat/mcp-arbol-a-patron`)
- [ ] Probar la herramienta en la aplicación real con un agente

## Fase 6: animación 3D
- [x] La barra llega al 100 % en los 16 patrones medidos
- [x] Prueba corta de seis variantes para atravesar menos papel: ninguna sirve
- [ ] Decidir con el usuario si se adopta el movimiento directo (3 veces más rápido, mismos cruces)
- [ ] Repetir el banco de la comunidad con sus archivos
