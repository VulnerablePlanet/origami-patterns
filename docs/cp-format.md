# Formato de Crease Pattern (JSON)

Contrato de serialización entre `ai-service`, `engine` y `client`. La
implementación de referencia es `engine/src/cp.rs` (`CreasePattern::from_json_str`).

## Estructura
```json
{
  "vertices": [ { "position": [x, y], "is_boundary": bool } ],
  "creases":  [ { "v0": n, "v1": n, "assignment": "...", "target_fold_angle": rad } ],
  "faces":    [ { "vertices": [n, n, n, ...] } ]
}
```

### vertices
- `position`: posición en el papel sin plegar (f64, unidades adimensionales).
- `is_boundary`: los vértices de borde quedan excluidos de Kawasaki/Maekawa.

### creases
- `v0`, `v1`: índices en `vertices` (0-based). Índices fuera de rango o aristas
  degeneradas (v0 == v1) se rechazan en la carga.
- `assignment`: `"Mountain" | "Valley" | "Border" | "Flat"`.
  - `Flat`: arista auxiliar de triangulación; no es pliegue real y no cuenta
    para Maekawa.
- `target_fold_angle`: ángulo diédrico objetivo en radianes, con signo.
  Opcional (default 0.0).

### faces
- Polígonos con vértices en orden antihorario (CCW). La triangulación para
  barra-bisagra/Möller es interna al engine.

## Convenciones
- Signo del ángulo de pliegue: **valle positivo, montaña negativo**;
  `Border`/`Flat` siempre 0.
- Ángulos en radianes; longitudes adimensionales.

## Nota sobre fixtures
Los `target_fold_angle` de las fixtures Miura (±π/2) son PROVISIONALES: se
refinarán con la relación analítica del vértice grado 4 al implementar
`bar_hinge_solve` (tarea 0.6 del issue #1). Un conjunto de targets
inconsistente entre creases debe hacer fallar el solver, no aceptarse.
