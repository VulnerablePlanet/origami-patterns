# Gramática generativa "principle of three units" para Miura-ori 1-GDL

Contrato del ESPACIO DE PARÁMETROS que alimenta al generador de dataset
sintético (`/data`) y, aguas abajo, al VAE de la Fase 1. Este documento se
escribe ANTES que el código (regla de oro del plan, `docs/plan.md`): define
formalmente la gramática, su espacio continuo de parámetros y el mapeo
determinista parámetros → crease pattern. La implementación (`data/src/grammar.rs`)
DEBE ser una transcripción exacta de lo aquí definido.

## 0. Honestidad sobre las fuentes

El nombre "principle of three units" está inspirado en el espíritu del trabajo
de Hochuli & Stanković (2025). NO se tuvo acceso al texto del paper al redactar
este documento, de modo que la formalización que sigue es una DERIVACIÓN PROPIA
desde primeros principios de origami rígido (Kawasaki, holonomía del vértice,
relación cerrada del grado 4 de `docs/analytic-degree4.md`). Cualquier
coincidencia con la formalización original es conceptual, no literal; las
decisiones de diseño (dimensión del vector, rangos, normalización) son de este
proyecto y se justifican aquí de forma autocontenida.

## 1. Objetivo: teselaciones Miura-ori generalizadas de UN grado de libertad

La gramática genera crease patterns rígidamente plegables cuyo estado de plegado
completo queda determinado por UN solo ángulo conductor (1-GDL). La base es la
teselación tipo **Miura-ori generalizada**: una malla de vértices interiores de
grado 4, cada uno plano-plegable por construcción (Kawasaki), con un par de
creases **colineales** (la recta horizontal que atraviesa el vértice) y un par de
creases **zigzag** (espejo respecto de esa recta). Los `target_fold_angle` se
derivan de la relación cerrada de `engine::analytic`
(`tan(ρ_col/2) = cos β · tan(ρ_zig/2)`) para que sean mutuamente consistentes.

El validador de la Fase 0 (`engine::validate::validate_crease_pattern`) es el
único juez de validez. Con su configuración por defecto las puertas DURAS son:

1. **Kawasaki** — suma alternada de sectores = 0 en cada vértice interior.
2. **Rigid-foldability** (`bar_hinge_solve`) — mecanismo de EXACTAMENTE 1 GDL y
   cierre de lazos convergente en toda la trayectoria de plegado.
3. **Colisiones** (Möller) — sin auto-intersección de paneles en ningún frame.

Maekawa es solo ADVERTENCIA por defecto (ADR-0001, `strict_flat_foldability =
false`) y NO invalida; aun así la gramática produce el patrón 3-1 correcto en
cada vértice, de modo que Maekawa también se satisface.

> **Nota sobre los targets:** `bar_hinge_solve` usa `target_fold_angle`
> únicamente para elegir el SIGNO de la rama de plegado; el cierre de lazos y las
> posiciones 3D los resuelve geométricamente. Por eso el contrato duro de la
> gramática sobre los targets es su ESTRUCTURA DE SIGNOS (par colineal opuesto,
> par zigzag igual), no la precisión absoluta de sus magnitudes.

## 2. Las tres unidades (símbolos de la gramática)

La gramática compone toda teselación a partir de TRES unidades primitivas. El
vértice de grado 4 no es una unidad primitiva sino un objeto EMERGENTE en la
intersección de las tres:

- **U1 — Panel** (`P`): la cara cuadrilátera rígida. Es el terminal geométrico;
  no se pliega, se transporta como cuerpo rígido.
- **U2 — Línea colineal** (`L`): la recta de pliegue HORIZONTAL que recorre una
  fila entera. Al cruzar un vértice se parte en dos creases colineales de signo
  OPUESTO (una montaña, una valle); a lo largo de la fila los signos alternan.
- **U3 — Columna zigzag** (`Z`): la polilínea de pliegue VERTICAL de una columna.
  Todas sus creases comparten signo (montaña) y forman, en cada vértice, el par
  zigzag espejo de la recta colineal.

Un **vértice interior** `V(i,j)` emerge donde una línea colineal `L_i` cruza una
columna zigzag `Z_j`. Su estructura local es exactamente el gadget de grado 4 de
`docs/analytic-degree4.md`: sectores `(β_j, π−β_j, π−β_j, β_j)`, par colineal =
segmentos de `L_i`, par zigzag = tramos de `Z_j`.

Alfabeto: `Σ = {P, L, Z}`. No terminal inicial: `Grid`.

## 3. Reglas de producción

La teselación es el producto cartesiano de un perfil de columnas por un perfil de
filas. Con `C` columnas de paneles y `R` filas de paneles (grilla de `(R+1)×(C+1)`
vértices):

```
Grid            → Rows(R) × Cols(C)
Rows(R)         → L_0 · L_1 · … · L_R              (R+1 rectas horizontales)
Cols(C)         → Z_0 · Z_1 · … · Z_C              (C+1 columnas zigzag)
Panel(i,j)      → P                                 para 0 ≤ i < R, 0 ≤ j < C
```

Terminación geométrica (mapeo determinista, sección 5): cada `Z_j` se instancia
con un ángulo sectorial `β_j`; cada intersección interior `L_i ∩ Z_j` instancia
un vértice de grado 4 cuyos targets se derivan de `β_j` y del ángulo conductor
global `ρ_drive`.

## 4. Espacio de parámetros

### 4.1 Discretos

- `n_cols_faces = C ∈ {2, 3, 4}` — columnas de paneles.
- `n_rows_faces = R ∈ {2, 3, 4}` — filas de paneles.

Rango: de `2×2` paneles (grilla `3×3` de vértices, **1** vértice interior, idéntico
en topología a la fixture `miura_3x3.json`) hasta `4×4` paneles (grilla `5×5`,
**9** vértices interiores).

### 4.2 Continuos

- `beta_base` — ángulo sectorial pequeño base `β`, en radianes.
- `beta_slope` — pendiente lineal de `β` por columna: `β_j = β_base + (j − C/2)·beta_slope`.
- `rho_drive` — magnitud del ángulo diédrico zigzag conductor `ρ_zig`, en radianes.
- `scale` — altura de fila `H` (y unidad de longitud global).
- `width_ratio` — razón ancho de columna / altura de fila (`w = width_ratio · H`).
- `drive_sign` — orientación global del plegado (`+1` o `−1`); invierte todos los
  signos M/V a la vez (reflexión del plegado, sigue siendo válido).

`beta_slope` materializa la sugerencia del plan de "β por columna" con solo DOS
parámetros continuos (base + pendiente), de dimensión fija para cualquier `C`, en
lugar de un vector de longitud variable con padding.

## 5. Mapeo determinista parámetros → CP

Coordenadas de papel (estado plano), con `H = scale`, `w = width_ratio · H`:

```
X_j          = j · w                                   (x base de la columna j)
β_j          = clamp(β_base + (j − C/2)·beta_slope, β_min, β_max)
s_j          = H / tan(β_j)                            (amplitud zigzag de la columna j)
pos(i, j)    = ( X_j + (i mod 2) · s_j ,  i · H )       (i = fila, j = columna)
```

El desplazamiento `(i mod 2)·s_j` produce el zigzag: filas pares en `X_j`, filas
impares desplazadas `+s_j`. Como el desplazamiento del vecino de ARRIBA y del de
ABAJO respecto de un vértice es idéntico (misma paridad `i±1`), el par zigzag
queda espejo respecto de la horizontal en TODO vértice interior — condición
necesaria de Kawasaki (sección 6).

`β_min = 1.0`, `β_max = 1.5` rad (~57°–86°): el `clamp` garantiza sectores
estrictamente positivos y aleja de las degeneraciones `β → 0` y `β → π/2`.

### 5.1 Vértices

`pos(i,j)` para `i ∈ [0,R]`, `j ∈ [0,C]`. `is_boundary` verdadero si
`i ∈ {0, R}` o `j ∈ {0, C}` (marco exterior); interior en caso contrario.

### 5.2 Creases

- **Horizontales** `(i,j)–(i,j+1)`, para `i ∈ [0,R]`, `j ∈ [0,C−1]`:
  - Si `i ∈ {0, R}` → `Border` (borde del marco), `target = 0`.
  - Si no → pliegue colineal. Signo `σ = (−1)^j · drive_sign`. Magnitud
    `|ρ_col| = collinear_from_zigzag(β_j, ρ_drive)`. `target = σ · |ρ_col|`.
    Asignación: `target > 0 → Valley`, `target < 0 → Mountain`.
- **Verticales** `(i,j)–(i+1,j)`, para `i ∈ [0,R−1]`, `j ∈ [0,C]`:
  - Si `j ∈ {0, C}` → `Border`, `target = 0`.
  - Si no → pliegue zigzag `Mountain`, `target = −ρ_drive · drive_sign`.

El signo horizontal `(−1)^j` alterna a lo largo de cada fila; por tanto en el
vértice `(i,j)` los dos segmentos colineales (índices `j−1` y `j`) tienen SIGNO
OPUESTO, exactamente la estructura de la única rama rígida suave
(`docs/analytic-degree4.md`). Los dos tramos zigzag comparten signo (`Mountain`).

### 5.3 Caras

Cuadrilátero CCW `[(i,j), (i,j+1), (i+1,j+1), (i+1,j)]` para `i ∈ [0,R−1]`,
`j ∈ [0,C−1]`.

### 5.4 Conteo Maekawa por vértice interior

2 verticales `Mountain` + 1 horizontal `Mountain` + 1 horizontal `Valley` = patrón
3-1, `|M − V| = 2`. Maekawa se satisface (aunque solo sea advertencia por defecto).

## 6. Restricciones de validez A PRIORI

Restricciones que la gramática garantiza por CONSTRUCCIÓN (no dependen del azar):

1. **Kawasaki exacto.** En un vértice de grado 4 con el par zigzag espejo de la
   horizontal, los sectores son `(β_j, π−β_j, π−β_j, β_j)` y la suma alternada es
   `β_j − (π−β_j) + (π−β_j) − β_j = 0`. La simetría espejo la fuerza la
   construcción `pos(i,j)`.
2. **Altura de fila UNIFORME (derivación).** La simetría espejo del par zigzag
   exige que la dirección hacia el vecino de arriba y hacia el de abajo tengan
   la MISMA componente horizontal y componentes verticales opuestas e IGUALES en
   magnitud. Esto obliga a que el hueco entre filas `i` e `i+1` iguale al hueco
   entre `i−1` e `i` en cada fila interior; encadenado sobre varias filas
   interiores, FUERZA altura uniforme `H`. Por eso "alturas de fila" NO puede ser
   un parámetro libre por fila sin romper Kawasaki: la altura es un único escalar
   (`scale`). Esta es una restricción REAL del tipo de vértice elegido, no una
   simplificación arbitraria.
3. **1-GDL fiable solo en TIRAS.** Hallazgo empírico contra el validador real
   (`bar_hinge_solve` de la Fase 0):
   - **Vértice único** (`R = C = 2`, topología de `miura_3x3.json`) → 1 GDL
     siempre.
   - **Tiras** — una única FILA interior (`R = 2`, `C` cualquiera) o una única
     COLUMNA interior (`C = 2`, `R` cualquiera): 1 GDL fiable, validadas ~100 %.
     Son arrays 1-D del gadget de grado 4, genuinamente de un grado de libertad.
   - **Mallas 2-D densas** (ambas dimensiones ≥ 3, p. ej. `3×3`, `4×4`): el
     detector de rango del Jacobiano de restricciones de `bar_hinge_solve`
     (evaluado por diferencias finitas en la semilla ligeramente plegada) NO
     resuelve de forma robusta el mecanismo de 1 GDL a medida que crece el número
     de vértices interiores acoplados; casi todas fallan como
     `NotSingleDof` o `LoopClosureDiverged`. Es un LÍMITE DEL GATE de la Fase 0
     (que no se puede modificar desde `/data`), no un error de la gramática.

## 7. Estrategia de muestreo y por qué la mayoría es válida pero NO el 100%

El ESPACIO de parámetros abarca la grilla completa `{2,3,4}²`, pero el MUESTREO
del generador (`GrammarParams::sample`) concentra masa donde el gate de la Fase 0
es fiable: con probabilidad `0.85` produce una TIRA (fila o columna interior
única) y con `0.15` una malla 2-D densa. Así el dataset queda dominado por
patrones válidos sin dejar de contener infactibles reales.

Fuentes de invalidez, en orden de frecuencia OBSERVADA (seed 42, 200 muestras):

- **Rigid-foldability en mallas 2-D densas (fuente dominante).** Los límites del
  detector de 1-GDL / cierre de lazos descritos en 6.3 hacen que casi todas las
  muestras 2-D densas fallen. Son la práctica totalidad del ~13 % inválido.
- **Colisiones (Möller) en plegado profundo (fuente secundaria).** Con
  `rho_drive` cerca del máximo y tiras largas puede haber auto-intersección de
  paneles no adyacentes en frames intermedios. Es rara en el rango calibrado
  (aparece si se amplía `rho_drive`), pero es una fuente estructural del residuo.
- **GDL ≠ 1 por `beta_slope`.** En configuraciones límite el Miura generalizado
  puede rigidizarse o exponer un modo extra; el detector lo marca como fallo.

Estos inválidos SE PERSISTEN igualmente (principio del plan: valor como dataset
futuro y como señal para el VAE — action-masking reimplementado en Rust). El
objetivo de la DoD es ≥ 70 % de validez sin post-procesado; con los rangos y el
sesgo de muestreo de este documento se alcanza ~86 % medido contra el validador
real. Si no se cumpliera, se ajustan los RANGOS o el sesgo, NUNCA los validadores.

## 8. Vector de parámetros normalizado (contrato con el VAE)

El dataset expone cada muestra como `params: Vec<f64>` de **dimensión fija 8**.
Cada componente está normalizada a `[0, 1]`. La codificación (`GrammarParams →
Vec<f64>`) y decodificación (`Vec<f64> → GrammarParams`) son deterministas e
inversas (los continuos hasta epsilon de f64; los discretos de forma exacta por
cuantización). Un vector arbitrario de `[0,1]^8` SIEMPRE decodifica a
`GrammarParams` legales (los discretos se cuantizan al bin más cercano, los
continuos se desnormalizan dentro de rango), de modo que el VAE puede muestrear
el cubo unidad sin producir parámetros ilegales.

| idx | nombre        | tipo      | rango crudo            | normalización `x` (crudo → [0,1])                          |
|-----|---------------|-----------|------------------------|------------------------------------------------------------|
| 0   | `n_cols_faces`| discreto  | `{2,3,4}`              | `(C−2)/2`; decodifica `C = round(x·2)+2`                    |
| 1   | `n_rows_faces`| discreto  | `{2,3,4}`              | `(R−2)/2`; decodifica `R = round(x·2)+2`                    |
| 2   | `beta_base`   | continuo  | `[1.0472, 1.4835]` rad | `(β−lo)/(hi−lo)` (≈ 60°–85°)                                |
| 3   | `beta_slope`  | continuo  | `[−0.06, 0.06]` rad    | `(s−lo)/(hi−lo)`                                            |
| 4   | `rho_drive`   | continuo  | `[0.35, 1.30]` rad     | `(ρ−lo)/(hi−lo)` (≈ 20°–74°)                                |
| 5   | `scale`       | continuo  | `[0.6, 1.8]`           | `(H−lo)/(hi−lo)`                                            |
| 6   | `width_ratio` | continuo  | `[0.7, 1.5]`           | `(w−lo)/(hi−lo)`                                            |
| 7   | `drive_sign`  | binario   | `{−1, +1}`             | `+1 → 1.0`, `−1 → 0.0`; decodifica `x < 0.5 ? −1 : +1`      |

Los rangos crudos exactos y su única fuente de verdad viven en las constantes de
`data/src/grammar.rs` (`PARAM_RANGES`); esta tabla es su reflejo documental y
DEBE mantenerse sincronizada con ellas.

### 8.1 Invariantes del contrato

- **Dimensión fija 8**, independiente de `C` y `R` (no hay padding: la variación
  por columna se codifica con `beta_slope`, no con listas de longitud variable).
- **Rango acotado:** toda componente ∈ `[0,1]`. Adecuado para la salida sigmoide
  de un decoder y para una prior gaussiana estándar reparametrizada.
- **Decodificación total:** `[0,1]^8 → GrammarParams` nunca falla; `expand` puede
  fallar solo por geometría degenerada extrema, y esos fallos se reportan como
  `GrammarError`, no como pánico.

## 9. Resumen del flujo

```
Vec<f64> (∈ [0,1]^8, salida del VAE)
   │  from_vector           (data/src/grammar.rs)
   ▼
GrammarParams
   │  expand                (mapeo determinista, secciones 4–5)
   ▼
CreasePattern (docs/cp-format.md)
   │  validate_crease_pattern (engine, Fase 0)
   ▼
ValidationReport → DatasetSample {params, cp, valid, stages}  (JSONL)
```
