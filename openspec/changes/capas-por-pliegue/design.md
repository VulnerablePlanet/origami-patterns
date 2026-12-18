# Diseño: el sombreado por capas avanza pliegue a pliegue

**Cambio**: capas-por-pliegue
**Spec**: [specs/fold-layer-shading/spec.md](specs/fold-layer-shading/spec.md)
**WASM**: todo lo que se añade es Rust puro en `client`, sin dependencias nuevas; compila en wasm32 igual que hoy.

## 1. Qué hay hoy (verificado en el código)

| Pieza | Qué hace | Defecto |
|---|---|---|
| `track_layers::track_layers` (`client/src/track_layers.rs`) | Cuenta FINAL de capas por triángulo de la pista, desde el overlay de la figura certificada (`FigureMesh`). Exacta. | — |
| `layers_job::compute_track_layers` | La calcula bajo demanda en una tarea del `AsyncComputeTaskPool` (en la web, en el hilo principal fuera del fotograma). Solo con pista COMPLETA (`complete_track()`). | Las parciales no tienen capas. |
| `layer_shading::shown_layers(final, bar)` | `1 + (final − 1)·bar`: rampa lineal hacia la cuenta FINAL. | Tiñe desde el primer fotograma lo que el pliegue de la etapa 7 todavía no ha puesto. |
| `appearance_render::sync_paper_appearance`, modo «Número de capas por color» | Pinta `cache.layers.counts` (la final) sin mirar la barra; la barra ni entra en su huella de repintado. | Con el papel PLANO enseña los colores de la figura terminada. |

La pista expone sus hitos en `track.metrics.milestones` (`frame`, `index`, `op`), y la barra es la longitud de arco: `u = track.arc[frame]` (igual que `track_stages::milestone_marks`). Las pistas de una sola etapa no tienen hitos. `metrics` viaja por el cable y se guarda en la caché de disco: el cliente ya tiene todo lo que necesita.

## 2. Decisión: de dónde sale la cuenta de cada hito

### Opciones

| | (a) Geométrica en el cliente | (b) La entrega el motor/worker |
|---|---|---|
| Cómo | Del fotograma del hito (plano): proyectar sobre su plano medio y contar las caras distintas que cubren el centroide de cada triángulo. | `FoldTrackJob` mapea cada triángulo de la malla común a la `FlatFigure`/`FlatState` de cada hito y añade las cuentas a `TrackMetrics`. |
| Exactitud | MEDIDA igual al oráculo exacto (ver §3). | Exacta por construcción. |
| Resolución | Un valor por triángulo (centroide). | La MISMA: la malla de la pista es fija; el motor también tendría que muestrear por triángulo. |
| Protocolo / caché | No cambian. | Cambia `TrackMetrics` (cable), `PROTOCOL` y `GENERATOR_VERSION`: se invalida la caché de pistas de todos los usuarios. |
| Peso en el cable | 0. | Hitos × triángulos × 4 B por pista (grulla: 10 × 1 692 × 4 = 68 KB; los grandes, MB). |
| Coste | Cliente, bajo demanda, solo si se usa un modo de capas. | Siempre, en cada pista, se use o no. |
| Riesgo | Depende de que el fotograma del hito sea plano (guarda, §4.3). | Toca el motor por un dato de pintado. |

### Elegida: (a)

Los fotogramas de los hitos SON estados planos: cada etapa termina a ≤ `FLAT_RMS_MAX`·D de su hito (marcha, afinado, acercamiento y rescate lo exigen), los tramos aproximados interpolan entre dos hitos certificados, y los puentes de costura (`fold_track/bridge.rs`) insertan fotogramas ENTRE el final de una etapa y el principio de la siguiente sin mover el fotograma del hito (solo lo renumeran). Contar caras sobre ese fotograma no reimplementa el plegado (la regla de capas del proyecto se respeta): mide lo que el motor ya entregó. La medida de §3 confirma que es exacto, así que (b) solo añadiría coste (protocolo, caché invalidada, peso) sin ganar exactitud ni resolución.

(b) queda como camino si algún día la guarda de planitud (§4.3) saltara en un patrón real: entonces el dato tendría que venir del estado certificado y no del fotograma.

## 3. Evidencia (MEDIDO al planificar)

Prueba temporal en `figure-protocol/tests` (no se subió), `--profile ci`. Para cada hito de la pista se comparó la cuenta geométrica del fotograma con un ORÁCULO exacto: el estado plano certificado de la cadena de hitos del motor (`MilestoneJob` → `Milestone::state.maps`, la afinidad papel → plano plegado de cada cara). Para el centroide `p` (en el papel) de cada triángulo de cara `f`: `q = maps[f](p)` y la verdad es el número de caras `g` cuyo polígono de papel contiene `maps[g]⁻¹(q)`.

| Patrón (pista) | Triángulos | Hitos | Distintos del oráculo | Partidos por una frontera de celda del hito |
|---|---|---|---|---|
| Miura 4x4 (forzada a etapas: 1 etapa) | 96 | 2 | 0 | 0 |
| Waterbomb 3 (forzada: 13 etapas) | 108 | 14 | 0 | 0 |
| Waterbomb 4 (forzada: 18 etapas, 1 tramo aproximado) | 192 | 19 | 0 | 0 |
| Waterbomb 5 (forzada: 24 etapas, con fusiones) | 300 | 25 | 0 | 0 |
| Grulla (por etapas, política por defecto) | 1 692 | 10 | 0 | 40–82 por hito intermedio (2,4–4,8 %) |

Además:

- En el ÚLTIMO fotograma, la cuenta geométrica coincide triángulo a triángulo con la de `track_layers` (la de hoy) en los 5 casos (96/96, 108/108, 192/192, 300/300 y la Miura de una etapa).
- En el fotograma 0 de toda pista completa sale 1 capa en todos los triángulos.
- Planitud: la dispersión de alturas sobre el plano medio en los hitos va de 2,6e-8·D (papel) a 9,2e-3·D (waterbomb 4 final, 64 capas, grosor 1,45e-4·D): es la pila (`k`·grosor), no torsión. El ángulo entre normales de triángulos NO sirve de guarda: en la waterbomb 5 final llega a 25,8° por los triángulos pequeños con nodos a distinta `k` (cada nodo lleva la `k` de su cara en SU punto), y aun así la cuenta es exacta.
- Coste por hito (perfil ci, nativo): ≤ 0,2 ms con 108 triángulos; 0,4–2,7 ms con 300 triángulos y pilas de hasta 100 capas. Es O(T·s) (s = capas de la pila del cubo de la rejilla). Tarea 2.4 (perfil ci, nativo, `measure_layer_work`): grulla 1 692 triángulos, 10 hitos, máximo 3,85 ms por hito (total 28,0 ms); GenericMan16 2 520 triángulos, 5 hitos, máximo 5,01 ms (total 20,0 ms); ningún hito sin pasar la guarda. Muy por debajo de 16 ms: un hito por tarea basta, sin trocear.

**Triángulos partidos.** La malla común de la pista sale de las celdas de la FIGURA final (`build_stage_mesh` del hito más plegado, y el resto se remuestrea a ella). Las fronteras de celda de un hito intermedio no tienen por qué caer en aristas de esa malla: en la grulla, 40–82 triángulos de 1 692 tienen dentro una frontera del hito (medido comprobando sus tres esquinas, encogidas un 10 % hacia el centroide, contra el oráculo). Ese triángulo toma la cuenta de su centroide: el borde de la zona se ve en dientes de sierra durante esa etapa. Cualquier opción que pinte por triángulo tiene el mismo límite; quitarlo exige refinar la malla común con las celdas de todos los hitos (motor, `GENERATOR_VERSION`): fuera de alcance, riesgo aceptado y revisado a mano [M].

## 4. Diseño

### 4.1 Módulo puro nuevo: `client/src/layer_steps.rs`

Sin ECS ni assets, como `layer_shading.rs`.

```rust
/// Fracción FINAL de cada tramo en la que se pasa del escalón anterior al siguiente.
pub const STEP_FADE: f64 = 0.15;
/// Guarda de planitud de un fotograma de hito: dispersión de alturas sobre su plano medio,
/// en fracción de D, por encima de lo que explica la pila ((capas + 1)·grosor).
pub const MILESTONE_FLAT_MAX: f64 = 0.01;

/// La cuenta de capas de cada triángulo de la pista en un hito y su posición en la barra.
pub struct LayerStep { pub u: f64, pub counts: Vec<u32> }

/// Los escalones de una pista, ordenados por `u` (el primero, el fotograma 0; el último, u = 1)
/// y el mayor número de capas de todos ellos (el de la leyenda).
pub struct LayerSteps { steps: Vec<LayerStep>, max: u32 }

/// Qué se enseña con la barra en `bar`: el escalón `from`, el `to` y cuánto de `to` (0..=1).
pub struct StepBlend { pub from: usize, pub to: usize, pub alpha: f32 }

/// Los hitos que aportan escalón: `(fotograma, u)`. Pista con hitos: los suyos. Pista completa
/// sin hitos: el fotograma 0 (u = 0) y el último (u = 1). Parcial sin hitos: ninguno.
pub fn step_frames(track: &FoldTrack) -> Vec<(usize, f64)>;

/// Cuenta geométrica del fotograma `frame` (plano): `None` si no pasa la guarda de planitud.
/// `thickness` y `max_stack` son los de la figura certificada (`FigureMesh`): acotan la altura
/// que explica la pila.
pub fn flat_frame_counts(
    track: &FoldTrack,
    frame: usize,
    thickness: f64,
    max_stack: u32,
) -> Option<Vec<u32>>;

/// La mezcla en `bar` para los escalones en `us` (puro, ver 4.2).
pub fn blend_at(us: &[f64], bar: f64) -> StepBlend;

impl LayerSteps {
    pub fn new(steps: Vec<LayerStep>) -> LayerSteps;      // descarta los `None`, calcula `max`
    pub fn blend(&self, bar: f64) -> StepBlend;
    /// Capas (fraccionarias en la ventana) del triángulo `tri`: «Densidad de capas».
    pub fn shown(&self, tri: usize, b: StepBlend) -> f32;
    /// Las dos cuentas y el peso: «Número de capas por color».
    pub fn pair(&self, tri: usize, b: StepBlend) -> (u32, u32, f32);
    pub fn max(&self) -> u32;
}
```

### 4.2 La política (función pura de la barra)

Con los escalones en `u_0 < u_1 < … < u_n` (`u_n = 1`):

1. `bar` no finita → 0; fuera de `[0, 1]` → se acota.
2. `bar ≤ u_0` → `StepBlend { from: 0, to: 0, alpha: 0 }` (el primer escalón).
3. Si no, el tramo `i` con `u_i < bar ≤ u_{i+1}`; `L = u_{i+1} − u_i`; `start = u_{i+1} − STEP_FADE·L`.
   - `L ≤ 0` → `alpha = 1` (sin división).
   - `bar < start` → `alpha = 0`: se ve el escalón `i`.
   - si no, `alpha = smoothstep((bar − start) / (STEP_FADE·L))`, que vale 0 en `start` y 1 en `u_{i+1}`.
4. Densidad: `(1 − α)·c_from + α·c_to` capas, por la tabla `DensityLut` de hoy (ya interpola cuentas fraccionarias en OKLab).
5. Número de capas por color: `layer_color(c_from)` y `layer_color(c_to)` mezclados linealmente en sRGB lineal con `α`; fuera de la ventana `α = 0` y es el color exacto de la leyenda.

Por qué la ventana va al FINAL del tramo y no al principio del siguiente: en el hito la cuenta tiene que ser la exacta del hito (y en la barra al 100 %, la de la figura), así que la transición tiene que terminar EN el hito. `STEP_FADE` se afina a mano [M]; con 24 etapas la ventana es ~0,6 % de la barra; en una sola etapa, el 15 % final.

**Mezcla de colores en «Número de capas por color»**, alternativa: cambiar de golpe en `α = 0,5`. Una paleta categórica mezclada da durante la ventana un color que no está en la leyenda; el salto de golpe es justo lo que el usuario dice que se ve raro. Se elige la mezcla (ventana corta, mismo criterio que la densidad); cambiarla es tocar una función pura.

### 4.3 La cuenta geométrica de un hito (`flat_frame_counts`)

1. Normal del plano: suma de las normales de los triángulos (ponderadas por área), cada una con el signo que la alinea con la del triángulo de mayor área (en un estado plano las caras volteadas miran al lado contrario).
2. Guarda: dispersión de alturas de los nodos sobre la normal ≤ `MILESTONE_FLAT_MAX`·D + (capas máximas de la figura + 1)·grosor. Si no, `None` (el hito no aporta escalón: §spec «un fotograma que no es plano no se usa»).
3. Proyección a 2D en una base del plano; rejilla uniforme de `⌈√T⌉²` cubos con las cajas de los triángulos.
4. Para cada triángulo: su cara cuenta siempre; más cada cara distinta con un triángulo que contiene su centroide ESTRICTAMENTE (distancia a cada lado > `1e-7`·D). Es la configuración medida en §3.

El fotograma 0 de una pista COMPLETA es 1 capa por definición (papel plano): se usa ese valor sin contar (el test de integración comprueba que contar da lo mismo). El ÚLTIMO escalón usa la cuenta de hoy (`track_layers`), para que la barra al 100 % sea idéntica a la de hoy y a la figura que se pinta aparte.

### 4.4 Datos: `TrackLayers` gana los escalones

`TrackLayers { per_triangle, counts, max, steps: LayerSteps }` (aditivo). `max` sigue siendo el de la figura; la leyenda usa `steps.max()` (en la práctica, el mismo).

### 4.5 El trabajo en segundo plano: un hito por tarea

`layers_job::LayersJob` pasa de una tarea a una SECUENCIA de tareas de la misma huella:

```
fotograma N   compute_track_layers: lanza Final  (track_layers, como hoy)
fotograma N+k recoge Final; lanza Step(1)        (flat_frame_counts del hito 1)
fotograma …   recoge Step(i); lanza Step(i+1)
fotograma M   recoge el último Step: cache.layers = TrackLayers{.., steps}; layers_done = true
```

```mermaid
sequenceDiagram
    participant Sys as compute_track_layers (ECS)
    participant Pool as AsyncComputeTaskPool
    participant Cache as TrackCache
    Sys->>Pool: spawn Final(track, pose, mesh)
    Pool-->>Sys: TrackLayers (cuenta final)
    loop un hito por tarea
        Sys->>Pool: spawn Step(track, frame_i, thickness, max_stack)
        Pool-->>Sys: Option<Vec<u32>>
    end
    Sys->>Cache: layers = TrackLayers{.., steps}; layers_done = true
    Note over Sys,Cache: otra huella: se sueltan las tareas (cancelar = soltar)
```

- En nativo corre en otro hilo; en la web, en el hilo principal, pero cada tarea es UN hito: el bloqueo por fotograma está acotado por el coste de un hito (tarea 2.6 lo mide en la grulla y GenericMan16; si un hito pasa de ~16 ms nativo, se trocea por rangos de triángulos — PARADA en tasks).
- `layers_done` solo se pone con TODOS los escalones: hasta entonces `LayerSupport::Calculating` y el papel en modo básico, como hoy. La barra nunca espera.
- Recoger antes de lanzar (como hoy), y una tarea de otra huella se suelta.

### 4.6 Pintar: `layer_shading.rs`, `appearance.rs`, `appearance_render.rs`

- `shown_layers` se ELIMINA (y su test, que garantizaba la rampa que se quita). `density_colors_into(.., steps: Option<&LayerSteps>, bar)`: sin escalones, 1 capa (como hoy sin datos).
- `appearance::paper_side_colors_into` en «Número de capas por color» recibe `Option<(&LayerSteps, StepBlend)>` y usa `pair()` + la mezcla de 4.2. Sin datos, gris neutro como hoy.
- `sync_paper_appearance`: la huella de repintado lleva la MEZCLA (`StepBlend`, comparada bit a bit) en los dos modos, en vez de los bits de la barra solo en densidad. Dentro de un tramo fuera de la ventana la mezcla no cambia: sin geometría nueva no se recolorea.
- La documentación del módulo `layer_shading.rs` («Qué es exacto y qué es aproximado») y `ViewMode::LayerDensity.explanation()` se reescriben: exacto en cada estado plano; cada zona cambia al completarse el pliegue que le añade capas.

### 4.7 Pistas parciales por etapas

- `step_frames` de una `Partial` con `milestones[0].frame == 0`: sus hitos. Sin hitos: ninguno → sin capas.
- `compute_track_layers` usa `playable_track()` cuando la parcial tiene escalones (la `FigureMesh` sigue siendo la de la figura certificada: el último fotograma de la parcial ES la figura; la pose es la identidad, y `track_layers` solo la usa para «abajo» en pantalla).
- `track_systems::sync_track_view` pasa a `layer_support` «hay pista con escalones» en vez de `complete_track().is_some()`. `layers_figure()` (la figura pintada aparte al 100 % en «Densidad» y «Transparencia») sigue exigiendo pista completa: en la parcial, al 100 % se pinta el papel de la pista con la cuenta final (la misma).
- El primer escalón de la parcial es la cuenta GEOMÉTRICA de su primer hito, no 1.

## 5. Constantes

| Constante | Valor | De dónde sale |
|---|---|---|
| `STEP_FADE` | 0,15 del tramo | Propuesta; se afina a mano [M]. |
| `MILESTONE_FLAT_MAX` | 0,01·D más (capas + 1)·grosor | Lo medido en hitos: ≤ 9,2e-3·D, explicado por la pila; el papel de la waterbomb 3 tiene 1,5e-3·D. Un fotograma a mitad de pliegue está en décimas de D. |
| Tolerancia de «dentro» | `1e-7`·D, estricta | La configuración medida contra el oráculo (§3). |

## 6. Qué NO cambia

`engine`, `figure-protocol`, `figure-worker`, `PROTOCOL`, `GENERATOR_VERSION` y la caché de disco; la figura final pintada aparte (`sync_figure_appearance`); «Capas por transparencia»; el overlay de traspaso; las marcas de hitos y tramos aproximados de la barra.

## 7. Pruebas (STRICT TDD)

Todas en `client` salvo que se diga: `CARGO_TARGET_DIR='F:\cargo-target\origami-capas' CARGO_BUILD_JOBS=6 cargo test -p client --profile ci --lib <filtro> -- --test-threads=4`.

- [P] `layer_steps`: política (4.2), guarda (4.3) con pistas hechas a mano.
- [I] `layer_steps` con patrones reales: oráculo de `FlatState::maps` en la waterbomb 3 y 4 forzadas a etapas (el motor es dependencia de `client`; se usa `FoldTrackJob::with_layers` directamente, NO el protocolo, para no pasar por la renumeración canónica de caras), y último escalón = `track_layers` en Miura, waterbomb y grulla (`track_layers::tests::crane` ya existe).
- [S] `layers_job`, `appearance_render`, `track_systems`: sistemas reales con `run_system_once`, como los tests de hoy.
- [M] revisión en escritorio y web.
