# Design: Interpretar el patrón y asignar montes y valles

> Base leída: `origin/feat/estado-plano-con-capas` @ f2f6c22 (motor, editor-core, protocolo, cliente) y
> `origin/staging` @ 5dcb6c6 (`formats/src/{importers,registry}.rs`, `client/src/file_io.rs`).
> Etiquetas: **[V]** verificado en código · **[M]** medido (lote 0 / `RESULTADO.md`) · **[S]** supuesto, con su test.
> WASM: `engine`, `editor-core`, `formats` y `client` siguen compilando a `wasm32-unknown-unknown` (BatSat ya verde, lote 0).

## Technical Approach

Tres pasos dentro de la acción ÚNICA «Calcular montes y valles»: **interpretar** (cada trazo trae un ROL), **resolver**
(dominio por rol → tablas locales interiores y de borde → SAT BatSat elige QUÉ se pliega → `MvAssignJob` elige M/V con los
contornos fijados → si contradice, nogood al SAT y otra vuelta) y, solo si no hay solución sobre lo dibujado, **proponer**
(ajuste a rejilla, completaciones, promover referencias), nunca aplicar. Sin roles estructurales el camino es el de `estado-plano`, con UNA excepción declarada: con trazos `MvReal` ya no hay
reintento automático «desde cero» (botón explícito).

## Architecture Decisions

| # | Decisión | Elegida | Rechazadas (por qué) |
|---|---|---|---|
| D1 | Dónde vive el ROL | `CreaseRole` en `engine::assignment::role` (serde); `formats` lo CLASIFICA; el documento lo GUARDA por trazo (`Element.info`) | En `engine::cp::Crease` (toca protocolo, igualdad bit a bit y cientos de constructores); tabla aparte en el documento (hay que podarla al partir/borrar; el campo viaja solo con `split_crease`/copiar) |
| D2 | «Sin plegar» y «sin asignar» | Campo nuevo `Element.info: StrokeInfo {role, fold: Assigned\|Unassigned\|Unfolded, computed}` con `serde(default, skip_serializing_if)`; `ElementKind::Crease.assignment` sigue siendo M/V/Cut (el último M/V, o la lectura del color como marcador en `Unassigned`) | Variante en `SegmentAssignment` guardada en el documento: un lector antiguo FALLA («unknown variant») y la spec exige que lo ignore; convertir a `ElementKind::Reference`: pierde identidad y no entra al planarizado (es lo que hace hoy `F` del FOLD) |
| D3 | Rol → dominio | En `engine` (es semántica de plegado: regla de capas) | En `editor-core` (reimplementaría matemática) |
| D4 | Tablas por vértice | Interiores: `assignment_foldable` (en la copia de trabajo, sin commit) sobre cada subconjunto plegado; BORDE: predicado 1D abierto (crimps + end folds) nuevo en `flat_fold`; tolerancia ÚNICA `LOCAL_ANGLE_TOLERANCE` (1e-6) | 0,1° del lote 0: el SAT aceptaría vértices que `diagnose_flat` rechaza; ignorar el borde: es donde falla (`TacoTortilla`, [M] `h4_asignado.out`) |
| D5 | Global y nogoods | `MvAssignJob` sin cambios de contrato; nogood = literales de pliegue de la cadena de caras en conflicto | Asignador nuevo (decisión 2 del usuario); nogood = conjunto global entero (sólido pero inútil: queda de RESPALDO) |
| D6 | Propuestas | Se calculan en un job aparte (`engine::proposals`) y se aceptan en `editor-core`, una a una | Aplicarlas en el import o en el cálculo (regla de oro) |
| D7 | Ejecución | El patrón de `estado-plano`: hilo principal, `step(1)` en rebanadas de `FRAME_BUDGET_MS`=12 ms, escritorio y web [V `mv_assign_ui.rs`]; sin worker (el de la web es de la figura [V]) | Hilo/worker propio (el diseño previo lo pedía; no hay infraestructura y rompe la igualdad escritorio/web) |

### D1/D2 — Rol y estado en el documento

| Origen | Rol | Estado |
|---|---|---|
| PDF con convención Lang detectada | verde→`Contour{parity:0}`, marrón→`Contour{parity:1}` [S: Lang no publica qué N es cada color; la alternancia sí está medida], rojo→`Ridge`, azul→`Hinge`, gris→`Reference` (ahora elemento `Reference`, ya no se tira), negro→`Border` | `Unassigned` |
| FOLD/.cp/SVG/PNG con M/V, PDF con convención M/V | `MvReal` | `Assigned` |
| `.cp` código 4 (auxiliar) | `Reference` (igual que el gris del PDF) | `Unassigned` |
| PDF con colores no M/V fuera de la paleta conocida | `Free` | `Assigned` (como hoy) |
| Trazo dibujado por el usuario, `.origami` antiguo | `MvReal` (por defecto) | `Assigned` |
| Propuesta aceptada | `Reference` (promovida) / `Completion` | `Unassigned`, `computed` |

Detección: el criterio de Maekawa YA existe (`pdf_import::assignment_not_mountain_valley` [V]) ∧ paleta ⊂ Lang → estructural.
`formats::conventions` (enum `Convention`) deja sitio a convenciones nuevas. `PdfOutcome.roles` y `PatternImport.roles: Option<Vec<CreaseRole>>`
viajan EN PARALELO a `cp.creases` (1 crease → 1 elemento en `document_from_crease_pattern_with` [V]).

`to_crease_pattern`: `Unfolded` → `SegmentAssignment::Unfolded` (nueva, SOLO de entrada a `planarize`; `check_integrity` la rechaza
dentro de `ElementKind`) → `CreaseAssignment::Flat`, que el motor ya trata como no-pliegue [V `flat_fold.rs:358`, `bar_hinge`, `maekawa`].
`Unassigned` → el marcador M/V: el CP es IDÉNTICO al de hoy (avisos, validación y 3D no cambian). `validation_hash` añade el estado
de pliegue (cambia el CP); rol y `computed` no. Exportar: FOLD `Flat`→`F` [V `fold.rs:234`]; `.cp` → código de auxiliar; SVG/PDF → `Stroke::Auxiliary` (trazo gris) [V]. Al reimportar vuelven como `Reference`: fuera de `.origami` se pierde la identidad «sin plegar».
`.origami`: `PROJECT_VERSION` SUBE a 2 SOLO si el documento contiene algún trazo `Unfolded`; sin ninguno se escribe 1, idéntico a hoy. Un lector antiguo
ante versión 2 AVISA en vez de plegar en silencio la bisagra con su último M/V (decisión del usuario 2026-11-18).

### D3 — Dominio por rol

| Rol | Pliega (`f`) | M/V (`m`) |
|---|---|---|
| `Contour{parity}` | siempre | `m = P xor parity` (UNA variable global `P`, polaridad inicial verde=M) |
| `Ridge`, `Completion` | siempre | libre |
| `Hinge`, `Reference` promovida | libre (polaridad inicial: plegada) | libre |
| `MvReal` (en modo estructural) | siempre | fija |
| `Border` | — | — |
| Candidata (solo fase de propuestas) | libre, con coste | libre |

Modo estructural ⇔ algún trazo con rol `Contour/Ridge/Hinge/Reference/Completion`. Si no: `AssignRequest` con `roles: None` = camino
de hoy (`free_mask`, `keep_current`). `Reference` solo entra en el dominio DESPUÉS de que el usuario acepte su promoción; sin aceptar, queda fuera del cálculo.
Con `MvReal` el reintento automático «desde cero» de `estado-plano` DESAPARECE y pasa a un botón explícito «Recalcular ignorando la asignación del archivo»
(decisión del usuario; CAMBIA el comportamiento de `estado-plano` solo en patrones con `MvReal`; sin `MvReal` es el de hoy).

### D4/D5 — Algoritmo

1. **Tablas** (1 vértice por unidad: el lote 0 midió 25–30 ms wasm de tablas en el dragón, más de un fotograma [M]). Por vértice
   (interior y borde), tuplas permitidas sobre sus pliegues según dominio. Grado efectivo con estado ternario > `MAX_TERNARY_DEGREE`
   (10) → vértice `Unchecked` (sin restricción local; decide el global; se informa). Caché por huella de sectores.
2. **SAT** (`assignment::sat`, + `unsat_core()`, que BatSat expone [V `interface.rs:144`]): selector por tupla permitida + soporte
   (codificación del diseño previo, se conserva). Literal de activación por vértice como asunción → el núcleo localiza los vértices.
3. **Global**: CP' = CP con `¬f` → `Flat`, contornos y `MvReal` fijados, resto plegado LIBRE → `MvAssignJob::new(cp', free)`.
4. **Nogood** ante `Unsatisfiable(Constraint{conflict_faces})` (caras del convexificado [V]): `E` = pliegues de entrada (índice < n:
   `convexify` añade al final [V]) que bordean una cara en conflicto o están en el camino dual más corto que las une; cláusula
   `∨_{e∈E} f_e ≠ F_e` (+ `P` si `E` toca un contorno). **[S] sólido** porque la posición relativa de esas caras solo depende de los
   pliegues de un camino que las une (el desarrollo cierra por Kawasaki) y `error_faces` solo recorre restricciones entre ellas.
   Test de fuerza bruta lo verifica; si falla, `E` = pliegues de la componente (sólido, débil). `Component{faces}` → igual con sus caras.
5. **Topes declarados**: `SAT_SLICE` conflictos por unidad (constante del job: el troceo NO cambia el resultado), `SAT_CONFLICT_CAP`,
   `MAX_ROUNDS` y el `work_cap` de capas. Cifras provisionales (lote 0: ≤ 4,75 µs/conflicto wasm sintético [M]; real NO medido) que fija
   el lote de calibración. Un mismo tope en escritorio y web (resultado idéntico en ambos).

### D6 — Veredictos (`InterpretOutcome`, viajan como `AssignVerdict` ampliado; `PROTOCOL` 6→7)

| Veredicto | Cuándo | Localización |
|---|---|---|
| `Assigned{…, unfolded, rounds}` | global `Solved` | — |
| `NotFlat{odd, kawasaki, unchecked}` | tabla vacía en algún vértice | vértice + motivo + residuo |
| `LocallyUnsat{vertices}` | SAT `Unsat` con tablas no vacías | núcleo de asunciones |
| `Unsatisfiable{faces, rounds}` | cláusula vacía tras nogoods | caras del último conflicto |
| `TooExpensive{stage: Local\|Global\|Rounds, explored}` | tope agotado: NUNCA `Unsatisfiable` | componente/fase |

Los tres primeros arrancan el job de propuestas. Reutiliza `Culprit`/`CulpritCause` y las marcas 2D de `mv_assign_ui` [V].

### D7 — Propuestas

- **Rejilla con ruido**: `grid_inference` actual usa 1e-6 [V `GRID_TOLERANCE`] y no ve la del dragón (0,05 celdas). Nueva
  `infer_noisy_lattice` (subdivisión /1, /2, /3… la mínima que encaja) en `editor-core`.
- **Ajuste**: se propone si mueve ≤ `SNAP_MAX_MOVE_CELLS` y BAJA los vértices con Kawasaki > tolerancia, sin crear impares ni degenerados.
  **Punto de calibración**: esa constante ÚNICA + test `#[ignore] calibrar_ajuste_a_rejilla` sobre `ORIGAMI_FIXTURES` que imprime por CP
  movimiento máximo, subdivisión y Kawasaki antes/después; criterio: cero propuestas en el corpus que ya pliega y la del dragón ofrecida.
- **Completaciones**: candidatas = rayos desde los vértices defectuosos por las direcciones de la rejilla hasta el siguiente vértice o el
  borde (2 niveles, como el arnés [M]); la promoción de la referencia entra como candidata SOLO para calcular la PROPUESTA; el cálculo de asignación la ve únicamente tras aceptarla. SAT con candidatas de coste y descenso por asunciones con
  totalizador (del diseño previo) → conjunto MÍNIMO en número de tramos. Si hay ajuste, se calculan sobre la geometría ajustada VIRTUAL y
  llevan `requires: snap` (la spec pide las tres a la vez).
- **Aceptar**: `editor_core::proposals::apply_proposal` = UNA mutación → `push_if_changed` → un Ctrl+Z. Ningún camino aplica solo.
  El conjunto se ata a `validation_hash`; al aceptar uno, el cliente re-ata el resto; cualquier otra edición lo descarta.

## Data Flow

```
Usuario   client(mv_assign_ui)        editor-core                 figure-protocol / engine
 │Calcular─▶ start ─▶ to_crease_pattern + roles(crease_elements·info)
 │          ├ sin rol estructural ─▶ AssignRequest{roles:None} ─▶ MvAssignJob (hoy)
 │          └ estructural ─────────▶ AssignRequest{roles} ─▶ AssignRun ─▶ InterpretJob
 │   cada fotograma: step(1) ≤12 ms ◀────────── Tablas ─▶ SAT ─▶ MvAssignJob
 │                                                  ▲ nogood ◀─ Unsatisfiable │
 │          ◀ Assigned ─▶ apply_assignment (Flat→Unfolded, computed) ─▶ 1 Ctrl+Z
 │          ◀ NotFlat/LocallyUnsat/Unsatisfiable ─▶ informe + ProposalJob(segmentos, rejilla)
 │Aceptar p ─────────▶ apply_proposal ─▶ 1 Ctrl+Z   (luego, «Calcular» otra vez)
 │Invertir todo ─────▶ invert_all ─▶ 1 Ctrl+Z
```

## File Changes

| Archivo | Acción | Qué |
|---|---|---|
| `engine/src/assignment/{role,domain,table,encode,job,nogood}.rs` | Crear | rol/dominio, tablas+caché, CNF, `InterpretJob`, nogoods |
| `engine/src/assignment/sat.rs`, `spike.rs` | Modificar | `unsat_core`, cardinalidad; mediciones reorientadas al nuevo objetivo |
| `engine/src/flat_fold.rs` | Modificar | `assignment_foldable` (copia de trabajo del usuario) + `border_assignment_foldable` |
| `engine/src/planar.rs` | Modificar | `SegmentAssignment::Unfolded` → `Flat` |
| `engine/src/proposals.rs` | Crear | ajuste, candidatas, selección mínima (`ProposalJob`) |
| `figure-protocol/src/{assign,lib}.rs` | Modificar | `roles` permutados como `free` [V canon], veredictos nuevos, `PROTOCOL`=7 |
| `editor-core/src/document.rs` | Modificar | `StrokeInfo`, `to_crease_pattern`, `validation_hash`, integridad, `set_unfolded`, `invert_all` |
| `editor-core/src/{assign_apply,import,grid_inference}.rs`, `proposals.rs` (nuevo) | Modificar/Crear | `Flat`→`Unfolded`, roles al importar, rejilla con ruido, aplicar propuestas |
| `formats/src/{pdf_import,conventions,importers,registry,svg,pdf}.rs` | Modificar/Crear | clasificar, gris→referencia, `roles`, notas, exportar `Unfolded` |
| `client/src/{mv_assign_ui,file_io,editor_ui,editor_panels}.rs` | Modificar | enrutado, panel de propuestas, aviso único, ver roles, invertir todo |

## Interfaces / Contracts

```rust
// engine::assignment::role
pub enum CreaseRole { MvReal, Free, Border, Ridge, Hinge, Contour { parity: u8 }, Reference, Completion }
// editor_core::document
pub struct StrokeInfo { pub role: CreaseRole, pub fold: FoldState, pub computed: bool } // Default = MvReal/Assigned/false
pub enum FoldState { Assigned, Unassigned, Unfolded }
// engine::assignment::job
impl InterpretJob {
    pub fn new(cp: &CreasePattern, roles: &[CreaseRole], p: InterpretParams) -> Self;
    pub fn step(&mut self, max_units: u64) -> InterpretStatus; // resultado independiente del troceo
}
```

## Testing Strategy (Strict TDD, `cargo test -p <crate>`)

| Capa | Qué | Cómo |
|---|---|---|
| engine unit | tablas interiores = `assignment_foldable`; borde = oráculo | predicado de borde contra `FlatLayerJob` en tiras (`strip` de `mv_assign_test.rs` [V]) y abanicos d≤6 (proptest) |
| engine unit | nogood sólido | fuerza bruta en tiras y rejillas 3×3 con bisagras: ningún nogood excluye un conjunto que el global resuelve |
| engine unit | topes y troceo | `TooExpensive`≠`Unsatisfiable`; mismo veredicto troceando a 1 y a ∞ |
| engine integración | `interpret_assign_test.rs` | estructural sintético: crimp en franja de borde (el `TacoTortilla` del dragón en pequeño) → nogood → `Solved`; bisagra que debe quedar `Flat` |
| engine propuestas | sintéticos | quitar un pliegue de un plisado → propone ESE; ruido ≤ umbral → ajuste; limpio → vacío |
| engine física | `Flat` en `bar_hinge` rígido | diedro ≤ 1e-6 en toda la trayectoria antes de mostrar 3D con bisagras sin plegar [S] |
| editor-core | `.origami` | ida y vuelta de `info`; JSON antiguo abre igual (`PartialEq`); `split_crease` conserva `info`; aceptar+Ctrl+Z = idéntico |
| formats | import/export | PDF sintético con paleta Lang → roles; gris → `Reference`; sin texto para `AssignmentNotMountainValley`; FOLD `F` |
| figure-protocol / client | contrato y UI | `roles` siguen la permutación canónica; una sola acción; aceptar = 1 entrada de historia |
| No regresión | CI: Miura 3×3, waterbomb, tiras → `AssignReport` idéntico con `roles: None`/`MvReal`; el 3D se compara con TOLERANCIA, no bit a bit (la física no es portable entre plataformas). `#[ignore]` (`ORIGAMI_FIXTURES`, licencia de terceros): grulla, Bookman, GenericMan16 (misma asignación, 3D dentro de tolerancia, cero propuestas), Hu Tao (veredicto), dragón de punta a punta |

## Migration / Rollout

Sin migración: `.origami` v1 abre igual y se sigue escribiendo v1 salvo que haya trazos `Unfolded` (entonces v2). Orden: rebase sobre `estado-plano` → L1 tablas+SAT (motor, solo lectura) → L2 `InterpretJob`
+ nogoods + protocolo 7 → L3 documento/`Unfolded`/exportar → L4 import con roles (REQUIERE `staging` con `estado-plano` dentro:
`importers.rs`/`file_io.rs` solo están ahí [V]) → L5 cliente → L6 propuestas → L7 calibración. Revertir un lote deja el anterior estable.

## Open Questions (a confirmar)

Resueltas por el usuario (2026-11-18) o aceptadas por defecto:

- [x] `Unassigned` guarda el M/V leído como MARCADOR (CP idéntico al de hoy).
- [x] `.origami` sube a versión 2 SOLO con algún trazo «sin plegar»; el lector antiguo avisa.
- [x] Con `MvReal`, el «desde cero» automático pasa a botón «Recalcular ignorando la asignación del archivo».
- [x] Ajuste a rejilla: UNA propuesta con todos los movimientos. Completaciones: mínimo en nº de tramos.
- [x] Reimportar fuera de `.origami` da `Reference` (FOLD `F`, `.cp` auxiliar, SVG/PDF gris).
- [x] `Referencia` solo entra en el cálculo tras aceptar su promoción (las specs ya coinciden).
- [x] Edición manual de «sin plegar» y del rol: FUERA de este cambio (fase posterior).

## Riesgos y dependencias a resolver antes/durante el lote 1-2

- La medición de 0,8 s del dragón corrió SIN tope (`work_cap: None`) [V `dragon_capas_test.rs`]; con el tope por defecto (400) puede dar `TooExpensive`. PRIMERA medición obligatoria de la implementación (L2).
- `assignment_foldable` (D4, tablas por vértice) existe SOLO en el cambio sin commitear del usuario en `engine/src/flat_fold.rs`; no está en ninguna rama. DEPENDENCIA a resolver antes de implementar L1: commitearlo o reimplementarlo.
