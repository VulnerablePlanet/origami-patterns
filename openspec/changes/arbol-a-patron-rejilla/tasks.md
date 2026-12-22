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
- [ ] Criterio 7: papel perdido
- [ ] Criterio 11: simetría
- [ ] Criterio 6: medirlo con longitudes no enteras (los bancos solo tienen enteras)

## Fase 5: editor y MCP
- [ ] Conectar el camino nuevo y probarlo en la aplicación real
