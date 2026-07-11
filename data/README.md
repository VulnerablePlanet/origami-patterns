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
- `bin/evaluate` — métrica end-to-end de la Fase 1 (tarea 1.4): lee las
  decodificaciones del VAE (`{"params": [...]}`, salida de `sample` de
  `/ai-service`), expande y valida contra Fase 0 SIN post-procesado, y reporta
  el % que pasa con desglose de fallos por etapa.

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

## Métrica Fase 1 (pipeline completo, reproducible)

```bash
# 1. Dataset de entrenamiento (855/1000 = 85.5 % válidas)
cargo run --release -p data --bin generate -- --seed 42 --count 1000 --out dataset.jsonl
# 2. Entrenar el VAE (solo muestras válidas; β=0.01 evita el colapso posterior)
cargo run --release -p ai-service --bin train -- --data dataset.jsonl --epochs 200 --batch-size 64 --latent-dim 8 --seed 42 --beta 0.01 --out ckpt
# 3. Muestrear 200 decodificaciones del prior N(0, I)
cargo run --release -p ai-service --bin sample -- --checkpoint ckpt --count 200 --seed 7 --out samples.jsonl
# 4. Métrica: % de decodificaciones que pasan Fase 0 sin post-procesado
cargo run --release -p data --bin evaluate -- --in samples.jsonl
```

Resultado medido (2026-07-11): **200/200 = 100 %** con β=0.01 (recon val
0.016, KL ≈ 3.7 — latente informativo, sin colapso) y diversidad real: 5
tamaños de grilla distintos, sd(`rho_drive`) = 0.19, signo de plegado 50/50.
El VAE aprende a evitar la región de mallas densas (~100 % inválida) porque
entrena solo con muestras válidas. Con β=0.05 (cerca de la transición de
colapso) la métrica cae al 65 %: la elección de β importa.

## Tests

`cargo test -p data` (~45 s): expansión determinista, roundtrip params↔vector,
validez ≥ 70 % de un lote sembrado sin post-procesado, y re-validación de toda
muestra marcada válida.
