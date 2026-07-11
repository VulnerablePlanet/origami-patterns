# crate `data` — gramática Miura-ori 1-GDL y generador de dataset sintético

Fase 1.2 del plan (`docs/plan.md`, issue #2). Implementa la gramática
documentada en `docs/grammar-three-units.md` y genera el dataset sintético de
crease patterns que alimenta al VAE, validado contra el gate de la Fase 0
(`engine::validate::validate_crease_pattern`).

## Módulos

- `grammar` — `GrammarParams`, conversión bidireccional con el vector normalizado
  de dimensión fija (`PARAM_DIM = 8`) y `expand(params) -> CreasePattern`
  determinista. Transcripción exacta de `docs/grammar-three-units.md`.
- `dataset` — `DatasetSample` (serde) y proyección del `ValidationReport` a
  cadenas por etapa.
- `bin/generate` — CLI del generador (RNG Rust puro `StdRng` con semilla).

## Uso

```bash
cargo run -p data --bin generate -- --seed 42 --count 200 --out data/fixtures/dataset_seed42_n200.jsonl
```

Flags: `--seed <u64>` (semilla del `StdRng`), `--count <n>` (número de muestras),
`--out <ruta>` (JSONL de salida). Cada línea es un `DatasetSample`:

```json
{"params":[...8 floats en [0,1]...],"cp":{"vertices":[...],"creases":[...],"faces":[...]},
 "valid":true,"stages":{"kawasaki":"Passed","maekawa":"Warning","rigid_foldability":"Passed","collision_free":"Passed"}}
```

Las muestras INVÁLIDAS también se escriben (principio del plan: valor como
dataset de infactibles y señal para el VAE).

## Vector de parámetros (contrato con el VAE)

Dimensión fija **8**, todo en `[0,1]`. Tabla completa en
`docs/grammar-three-units.md` §8:

| idx | significado    | idx | significado    |
|-----|----------------|-----|----------------|
| 0   | `n_cols_faces` | 4   | `rho_drive`    |
| 1   | `n_rows_faces` | 5   | `scale`        |
| 2   | `beta_base`    | 6   | `width_ratio`  |
| 3   | `beta_slope`   | 7   | `drive_sign`   |

## Dataset de referencia

`fixtures/dataset_seed42_n200.jsonl` — 200 muestras, `seed = 42`. Estadísticas
(reproducibles con el comando de arriba):

```
Total    : 200
Válidas  : 173 (86.5 %)
Inválidas: 27
Desglose de fallos: Rigid-foldability 27, Kawasaki 0, Maekawa(duro) 0, Colisiones 0
```

Kawasaki se satisface por construcción en el 100 % de las muestras. El residuo
inválido proviene íntegramente de mallas 2-D densas que exceden la región que el
detector de 1-GDL de `bar_hinge_solve` resuelve de forma fiable (ver
`docs/grammar-three-units.md` §6.3 y §7). El muestreo sesga hacia TIRAS (fila o
columna interior única), que son 1-GDL fiables.

## Tests

`cargo test -p data` (~45 s): expansión determinista, roundtrip params↔vector,
validez ≥ 70 % de un lote sembrado sin post-procesado, y re-validación de toda
muestra marcada válida.
