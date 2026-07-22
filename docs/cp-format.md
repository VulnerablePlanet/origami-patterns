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
- `assignment`: `"Mountain" | "Valley" | "Border" | "Flat" | "Cut"`.
  - `Flat`: arista auxiliar de triangulación; no es pliegue real y no cuenta
    para Maekawa.
  - `Cut` (Fase 6.2, ADR-0003): corte kirigami — frontera LIBRE interior.
    No es pliegue (no cuenta para Maekawa) y sus dos vértices DEBEN ser
    `is_boundary: true` (`bar_hinge` rechaza lo contrario con
    `CutAtInteriorVertex`). En un CP bien formado cada corte aparece como
    DOS creases coincidentes (una por labio, cada una adyacente a una única
    cara) — es la salida de la cirugía de `planar::apply_cuts`; un CP
    externo debe venir ya operado así.
- `target_fold_angle`: ángulo diédrico objetivo en radianes, con signo.
  Opcional (default 0.0).

### faces
- Polígonos con vértices en orden antihorario (CCW). La triangulación para
  barra-bisagra/Möller es interna al engine.

## Convenciones
- Signo del ángulo de pliegue: **valle positivo, montaña negativo**;
  `Border`/`Flat`/`Cut` siempre 0.
- Ángulos en radianes; longitudes adimensionales.

## Nota sobre fixtures
Los `target_fold_angle` de las fixtures Miura (`single_vertex_miura.json` y
`miura_3x3.json`) son AHORA ANALÍTICOS: se calcularon con la relación cerrada
del vértice grado 4 (`tan(ρ_col/2) = cos β · tan(ρ_zig/2)`), fijando la crease
zigzag conductora en −π/2 y derivando las colineales en ±0.559618631424978.
Ver la derivación completa en `docs/analytic-degree4.md` y la implementación en
`engine/src/analytic.rs`.

Al refinarlos se corrigió también la asignación montaña/valle: el patrón
provisional (par colineal del mismo tipo + par zigzag opuesto) NO es
rígidamente plegable con `|ρ_col| < π`; la única rama rígida suave tiene el par
colineal con signos OPUESTOS (una montaña, una valle) y el par zigzag del mismo
tipo. Un conjunto de targets con la estructura de signos incorrecta debe hacer
fallar el solver, no aceptarse.
