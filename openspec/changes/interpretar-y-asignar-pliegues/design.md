# Design: Asignación M/V automática y reparación mínima

## Technical Approach

Un módulo nuevo `engine::assignment` convierte el CP planarizado en un problema SAT
(tablas por vértice generadas con el oráculo de `flat_fold`) y ofrece TRES consultas
sobre la misma codificación: S1 `assign_mv` (todo plegado, elige M/V), S2
`minimize_broken_vertices` (todo plegado, relaja vértices) y S4 `partial_fold_plan`
(vértices duros, admite tramos sin plegar). La búsqueda es un objeto PASO A PASO con
presupuesto de CONFLICTOS (no de tiempo: `std::time::Instant` entra en pánico en
`wasm32-unknown-unknown`). `editor-core` traduce tramos ↔ elementos con la procedencia
que da `planarize`; `client` solo lanza, presenta y deshace. S3 extrae
`curar_vertices_cercanos` a `engine::vertex_merge`. Todo compila a wasm32 (BatSat,
Rust puro, sujeto al spike).

## Architecture Decisions

### D1 — Semántica de los estados por tramo

| Consulta | Dominio por tramo M/V dibujado | Vértices | Resultado |
|---|---|---|---|
| S1 | {M, V} (plegar TODO lo dibujado) | duros | `Assigned` / `Infeasible` / `BudgetExhausted` |
| S2 | {M, V} | blandos (indicador `ok_v`) | `Optimal(k)` / `BestFound{upper, lower}` |
| S4 | {no-plegado, M, V} | duros | siempre hay solución (todo plano es válida); mejor encontrada |

**Choice**: S1 NO borra ni desactiva líneas: solo elige M/V. «No-plegado» existe SOLO en
S4 y solo en el CP transitorio. **Rationale**: el documento no puede representar `Flat`
(`SegmentAssignment`, `planar.rs:138`) y quitar dibujo para «lograr plegar» es la trampa
que el tope del 20 % del import ya prohíbe. Los tramos `Cut`/`Border` no son variables.

### D2 — Codificación SAT

| Opción | Tradeoff | Decisión |
|---|---|---|
| Cláusula por tupla PROHIBIDA | Tamaño ∝ prohibidas (casi todas) | Rechazada |
| **Selector por tupla PERMITIDA** + cláusulas de soporte | Tamaño ∝ permitidas × d; propagación unitaria arco-consistente | **Elegida** |

Variables por tramo: `f` (plegado) y `m` (montaña); en S1/S2 `f` es unidad verdadera; si
`¬f` se fija `¬m` (rompe simetría). Por vértice: `s_t → literales(t)`, y
`(¬ok_v ∨ ⋁ s_t)` (sin `ok_v` en S1/S4). Simetría global M↔V: polaridad inicial = color
dibujado; tras la primera solución, descenso sobre «cambiado respecto al dibujo» si
quedan ≤ 64 cambios (mejor encontrado, no se promete mínimo).

### D3 — Tablas por vértice con el oráculo del motor

- `flat_fold.rs` gana `pub(crate) fn assignment_foldable(sectors, mountain_mask, tol)`
  (Kawasaki + `blb_scan` + `crimp_foldable`), que reutiliza
  `count_flat_foldable_assignments` sin cambiar su resultado.
- Binaria (S1/S2): 2^d, `d ≤ MAX_COUNT_DEGREE = 16`. Ternaria (S4): subconjuntos pares →
  cono reducido → 2^k; tope `MAX_TERNARY_DEGREE = 10` (3^10 = 59 049); por encima, tabla =
  binaria ∪ {todo plano}. Por encima de 16: vértice `Unchecked`, informado, sin restringir.
- Tabla vacía con todo plegado (Kawasaki, grado impar) ⇒ vértice ROTO POR GEOMETRÍA: no
  lleva indicador y suma a la cota inferior de S2. Separa «el dibujo» de «el M/V».
- Caché por huella: rotación cíclica mínima de los sectores redondeados a 1e-12 rad (muy
  por debajo de cualquier tolerancia: no cambia comparaciones). Tasa de acierto: NO
  medida; el test de integración la imprime.
- **Tolerancia**: UN parámetro `tolerance` que viaja a la tabla y al test cruzado
  (`local_flat_foldability_check(cp_asignado, tolerance)` debe dar `Ok`). Sin tolerancia
  BLB da mínimos falsos por ruido (medido en el prototipo). El cliente pasa
  `ASSIGN_DRAWN_TOLERANCE = 0,1°` (la del prototipo medido); el validador sigue en 1e-9
  rad (ver Open Questions).

### D4 — S2: cardinalidad y búsqueda

**Choice**: totalizer propio (≈ 80 líneas) sobre los `¬ok_v` no forzados, salida
recortada a `UB+1`; descenso SAT→UNSAT con ASUNCIONES (`¬o_{UB}`) en el mismo solver
incremental. `lower` = rotos por geometría, y pasa a `UB` al probar UNSAT. **Rechazado**:
`rustsat` (otra dependencia a validar en wasm); MaxSAT core-guided (más código, sin
medir ganancia). S4 usa la misma máquina sobre `¬f` por tramo, sembrada con la cascada
desde la mejor solución de S2.

### D5 — Presupuesto (cifras PROPUESTAS, a calibrar en el spike)

| Plataforma | Rebanada | Total S1/S2 | Ejecución |
|---|---|---|---|
| Escritorio | 20 000 conflictos | 2 000 000 | tarea `AsyncComputeTaskPool`, bucle de `step` |
| Web | 2 000 conflictos | 200 000 | sistema Bevy: UNA `step` por fotograma |

`Unsat` ⇒ `Infeasible` PROBADO. `Undef` al agotar ⇒ `BudgetExhausted` con lo mejor
encontrado y la cota. El tipo lo distingue; el texto al usuario también. Medición
obligatoria del spike: µs/conflicto del dragón en nativo release y en wasm; la rebanada
web se fija para ≤ 16 ms.

### D6 — Procedencia tramo → elemento y aplicar con deshacer

`planar.rs` gana `planarize_traced` / `planarize_with_border_traced` → `(CreasePattern,
Vec<Vec<usize>>)`: índices de segmento de entrada por crease, recogidos en
`split_and_dedupe` (un tramo solapado tiene varios) y reasociados por clave cuantizada
tras `apply_cuts`. **Rechazado**: emparejar por geometría en `editor-core` (reimplementa
la tolerancia de `planarize`).

`EditorDocument::apply_assignment(&TracedAssignment) -> ApplyOutcome`: un elemento cuyos
tramos reciben la misma asignación cambia en sitio; si cambian a lo largo, se PARTE solo
en esos puntos (el primer trozo conserva `id`, capa y grupo; `P2` de restricciones se
remapea al último trozo; `Length` sobre un elemento partido se elimina y se cuenta en
`ApplyOutcome`). Es UNA mutación ⇒ un `push_if_changed` en `EditorHistoryRes` ⇒ un Ctrl+Z
(el historial es de snapshots, `client/src/history.rs`). La procedencia se valida contra
`validation_hash`: si el documento cambió, el plan se descarta.

### D7 — S4 transitorio

`compute_build(cp, request, partial: Option<PartialFoldPlan>)`: si el plan casa con el CP
(misma huella y nº de creases) marca `Flat` sus `CreaseId` antes de `validate_and_solve`.
3D: `FoldModel.partial_flat` pinta SOLO esos tramos en gris (los `Flat` de triangulación
siguen invisibles, `fold_model.rs:349`). 2D: `RejectionInfo { warning: true }` con un ítem
por tramo en su punto medio (`RejectionInfo` solo localiza puntos; segmentos fuera de
alcance). Antes de depender del camino rígido: test en `engine/tests/` — cuadrado con
valle en x=½ y `Flat` en y=½; `bar_hinge_solve` debe llevar el diedro de cada `Flat` a
|θ| ≤ 1e-6 en toda la trayectoria. Si falla: S4 fuerza `BuildRequest::Physics`
(`Flat` = `HingeKind::Bending`, `physics.rs:411`).

### D8 — S3 fusión condicionada

`engine::vertex_merge::merge_nearby_vertices<T: Copy>(segs, tau, paso, filtro)` = la
función actual con un filtro de candidatos; `pdf_import` la llama con filtro «todos» y
`TOLERANCIA_VERTICES` (test de caracterización ANTES de extraer). En el editor: candidatos
solo a ≤ τ de un vértice roto de S2. Topes: `τ ≤ 3,5e-3 × extensión` (1,2 u medidos /
≈ 375 u de escala del dragón = 3,2e-3, deducida del barrido de `pdf_import.rs:1089`:
0,6 u ↔ 1,6e-3); vértices movidos ≤ 10 % de los interiores (NO medido cuántos necesita
34→24: lo mide la tarea). Se acepta solo si `UB_nuevo < lower_previo` (estricto y
honesto con resultados no óptimos). UNA mutación, aviso con las posiciones movidas.

## Data Flow

```
Usuario      client            editor-core           engine::assignment
  │ importar ─▶ file_io ─▶ document_from_crease_pattern_with
  │           avisos_de_asignacion (barato) ─▶ ofrece «Asignar M/V»
  │ Asignar ─▶ AssignmentJob ─▶ to_crease_pattern_traced ─▶ tablas+CNF
  │             │◀──────── step(rebanada) × N ─────────────▶ S1
  │             ├ Assigned ─▶ apply_assignment ─▶ push_if_changed (1 Ctrl+Z)
  │             └ Infeasible ─────────────────────────────▶ S2 (+S4 plan)
  │ ◀ RejectionInfo{warning} (rotos por geometría / por M/V, cota)
  │ Fundir ──▶ merge_near_defects ──────────────────────▶ S2 de nuevo
  │             acepta si UB_nuevo < lower ─▶ push_if_changed | descarta + aviso
  │ Enter ───▶ compute_build(cp, req, plan S4 si hash casa) ─▶ 3D con grises
```

## File Changes

| File | Action | Description |
|------|--------|-------------|
| `engine/Cargo.toml` | Modify | `batsat` (tras spike) |
| `engine/src/assignment/{mod,table,encode,sat,search}.rs` | Create | API, tablas+caché, selector+totalizer, envoltorio BatSat (único archivo a cambiar en plan B), búsqueda por pasos |
| `engine/src/flat_fold.rs` | Modify | `assignment_foldable` pub(crate) |
| `engine/src/planar.rs` | Modify | variantes `_traced` |
| `engine/src/vertex_merge.rs` | Create | fusión extraída |
| `formats/src/pdf_import.rs` | Modify | llama a `vertex_merge` (idéntico) |
| `editor-core/src/document.rs` | Modify | `to_crease_pattern_traced`, `apply_assignment`, partido |
| `editor-core/src/assignment.rs` | Create | `merge_near_defects`, `ApplyOutcome` |
| `client/src/assignment_task.rs` | Create | trabajo por pasos nativo/web |
| `client/src/build_task.rs`, `fold_model.rs` | Modify | plan S4, gris |
| `client/src/editor_ui.rs`, `file_io.rs` | Modify | acciones, informe, «calculando» |

## Interfaces / Contracts

```rust
pub struct AssignOptions { pub tolerance: f64, pub slice_conflicts: u64, pub total_conflicts: u64 }
pub enum Query { FoldAll, MinBrokenVertices, MaxFolded }
pub struct AssignmentSearch { /* solver + estado */ }
impl AssignmentSearch {
    pub fn new(cp: &CreasePattern, q: Query, o: &AssignOptions) -> Result<Self, AssignError>;
    pub fn step(&mut self) -> Progress; // Running | Done(AssignOutcome)
}
pub enum AssignOutcome {
    Assigned { assignment: Vec<CreaseAssignment>, flips: usize },
    Infeasible,
    Broken { vertices: Vec<BrokenVertex>, upper: usize, lower: usize, optimal: bool },
    Partial { flat: Vec<CreaseId>, optimal: bool },
    BudgetExhausted { best: Option<Box<AssignOutcome>>, lower: usize },
}
pub struct BrokenVertex { pub vertex: VertexId, pub position: (f64, f64), pub cause: BrokenCause } // Geometry | Assignment | Unchecked
```

## Testing Strategy

| Layer | What | Approach |
|---|---|---|
| Unit (engine) | tablas = oráculo | test cruzado: cada tupla permitida ⇒ `vertex_flat_foldable` Ok, prohibida ⇒ Err (Miura, waterbomb, estrellas proptest d≤8); d=2 colineal ⇒ {MM,VV} |
| Unit (engine) | totalizer, caché por rotación, presupuesto | `Unsat` ≠ `Undef`; misma salida con caché on/off |
| Integración (engine) | `Flat` en `bar_hinge` | D7, ANTES de S4 |
| Unit (editor-core) | partido + undo | elemento con M|V se parte en 2; `Length` eliminado y contado |
| Unit (formats) | extracción | caracterización de `curar_vertices_cercanos` antes/después |
| Medición (`#[ignore]`) | dragón, Hu Tao, Bookman, GenericMan16 | ruta por `ORIGAMI_FIXTURES` (no están en el repo; licencia de terceros) |

## Migration / Rollout

No migration required: `.origami` y exportadores intactos. Orden: spike → S1 lectura → S1
aplicar → S2 → test D7 → S4 → S3.

## Open Questions

- [ ] Las cifras 34/24 vienen del prototipo (OR-Tools: BLB CLÁSICO sin crimp, líneas
  grises auxiliares como candidatas, fusión 0,08 por primer vecino). El oráculo del motor
  es MÁS estricto y el editor no tiene líneas auxiliares: la cifra en Rust puede diferir;
  se re-mide y se explica la diferencia, no se fuerza.
- [ ] Con 1e-9 rad el validador en vivo seguirá marcando Kawasaki en vértices que el
  asignador certificó a 0,1° (aviso, no veto, ADR-0009). ¿Unificar? Medir primero cuántos
  vértices del dragón/Hu Tao tienen residuo en (1e-9, 0,1°].
- [ ] BatSat: el spike debe confirmar asunciones, presupuesto de conflictos y polaridad.
