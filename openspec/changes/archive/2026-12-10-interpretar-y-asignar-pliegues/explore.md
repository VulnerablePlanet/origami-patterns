# Exploración: asignación automática M/V, reparación mínima, fusión de vértices y plegado parcial

Cambio: `asignacion-automatica-y-reparacion` · rama `feat/asignacion-automatica-y-reparacion` · store: openspec.
Fase: sdd-explore (solo lectura de código; sin tocar producción). Las cifras del CSP (OR-Tools sobre el dragón de Lang, Hu Tao) las midió el orquestador y no se repiten aquí salvo para razonar.

## 1. Estado actual

### 1.1 Qué ofrece YA el motor (y dónde acaba)

| Pieza | Dónde | Qué da | Límite para este cambio |
|---|---|---|---|
| Maekawa | `engine/src/maekawa.rs:21` (`maekawa_check`) | Cuenta M/V por vértice interior | Solo VERIFICA una asignación dada. O(V·C): recorre TODAS las creases por vértice |
| Kawasaki | `engine/src/kawasaki.rs:29` (`kawasaki_check`) | Residuo por vértice, ignora `Flat` | Verifica; el residuo sirve para decidir qué vértices admiten asignación |
| Plano-plegabilidad LOCAL por vértice | `engine/src/flat_fold.rs:156` (`vertex_flat_foldable`), `:181` (`local_flat_foldability_check`) | Kawasaki + Big-Little-Big generalizado (`blb_scan`, :402) + crimp recursivo (`crimp_foldable`), con asignación dada | Verifica. NO busca asignación |
| Contar asignaciones por vértice | `engine/src/flat_fold.rs:215` (`count_flat_foldable_assignments`) | Enumera 2^d asignaciones de UN cono y cuenta las válidas (tope `MAX_COUNT_DEGREE=16`, :60) | Es EXACTAMENTE el generador de la tabla por vértice que necesita S1, pero solo para asignaciones binarias M/V (sin el tercer estado «no plegado») y devuelve el conteo, no la lista |
| Orden de capas | `engine/src/layer_order.rs`: `exact_layer_order` :407, `count_valid_layer_orders` :438, `enumerate_valid_layer_orders` :467, `induced_assignment` :510 | Backtracking sobre no-cruce (Justin / flat-folder), certificado, y puente orden → asignación M/V | **`MAX_FACES_EXACT = 10`** (:110). Un backtracking sobre permutaciones de caras. NO escala a ~300 vértices / cientos de caras. Pide `FlatState` (`flat_state_check` :287), que a su vez exige que TODOS los vértices pasen `local_flat_foldability_check` |
| `CreaseAssignment::Flat` | `engine/src/cp.rs:23` | Arista auxiliar «no es un pliegue» | Ver 1.3: casi todo el motor ya la trata como no-pliegue |

Conclusiones sobre el motor:

- **No hay ningún asignador.** Todo lo que existe verifica o enumera por vértice. La búsqueda global (el CSP) es código nuevo.
- **La confirmación con el orden de capas que «ya existe» NO escala**: topa en 10 caras (`layer_order.rs:110`), declarado en el tipo de error (`TooManyFaces`, :160). El dragón tiene cientos de caras. Para S1 la confirmación global solo es viable (a) en patrones pequeños, o (b) escribiendo un propagador de restricciones de capas tipo flat-folder (Ku), que es una pieza grande y NO está en el alcance aprobado tal cual. La cabecera de `flat_fold.rs:1-18` y `layer_order.rs:41-44` ya advierten que decidir plano-plegabilidad global es NP-hard (Bern & Hayes 1996); lo que S1 resuelve es el problema LOCAL (todos los vértices a la vez), que es lo que el CSP midió.
- **La memoria apunta a un segundo defecto en Hu Tao** (orden de capas `Unsatisfiable` TacoTortilla en la columna izquierda, abanico de 3 M en un vértice de BORDE). Un asignador local NO lo detectaría: los vértices de borde se ignoran SIEMPRE en Kawasaki/Maekawa/flat_fold (`flat_fold.rs:275`, `kawasaki.rs:21`, `cp.rs:225` `interior_vertices`). Es un hueco del modelo local, no del solver. Hay que decidir si S1 debe cubrir vértices de borde (ver §6).

### 1.2 Cómo llega hoy un documento del editor al 3D

1. `editor_core::document::EditorDocument::to_crease_pattern` (`editor-core/src/document.rs:1452`) → `engine::planar::planarize*`. El documento SOLO conoce `SegmentAssignment::{Mountain, Valley, Cut}` (`engine/src/planar.rs:138`). **No existe `Flat` en el documento**; `planarize` deriva `target_fold_angle` de la asignación (`planar.rs:865`, ±`DEFAULT_TARGET_MAGNITUDE`).
2. `client/src/build_task.rs:104` `compute_build(cp, request)`: `validate_and_solve` (`engine/src/validate.rs:143`) → camino rígido (`FoldModel::from_trajectory`) o física (`PhysicsSession::folded_from_pattern_with`, `build_task.rs:152-168`). Kawasaki, Maekawa y flat-fold local son AVISOS, no vetos (ADR-0001, ADR-0009; `validate.rs:100+`).
3. Importadores: `formats` (PDF/PNG/SVG/FOLD/.cp) → `editor_core::import::document_from_crease_pattern_with` (`editor-core/src/import.rs`). Esa conversión DESCARTA `target_fold_angle` (`import.rs:21-26`) y convierte `Flat` en línea de REFERENCIA (no entra a `planarize`).

### 1.3 ¿La física ya trata `Flat`? (clave para S4)

Sí, a nivel de CP, en TODAS las capas del motor, porque se filtra por `is_fold()`:

- `physics.rs:411-466`: `Flat` → `HingeKind::Bending` (bisagra de flexión con reposo 0), `Cut` → sin bisagra.
- `bar_hinge.rs:217, 640, 725` y `projection.rs:131` filtran `assignment.is_fold()`: una `Flat` no es grado de libertad ni restricción de pliegue.
- `kawasaki.rs`/`flat_fold.rs` usan `fold_sector_angles` que excluye `Flat` (`cp.rs:260`).
- `fold_state.rs:59,122`: la crease `Flat` hereda el mapa sin reflejar.
- `client/src/fold_model.rs:349`: `crease_base_color(Flat) = None` (no se pinta); `fold_model.rs:282` y `fold_diagnosis.rs:101,163` la excluyen de las interactivas.

Por tanto S4 NO necesita tocar el solver: basta construir el CP con las creases imposibles marcadas `Flat` ANTES de `compute_build`. Lo que falta es (a) que ese CP exista, porque el documento no puede representar `Flat` (§3) y (b) que el aviso diga cuáles se dejaron planas.

Riesgo NO medido que conviene verificar al diseñar: en `bar_hinge` una `Flat` deja de ser bisagra; dos caras unidas solo por una `Flat` podrían quedar sin conexión rígida entre sí. En física no (la bisagra `Bending` las une). Hay que medir con un caso pequeño antes de prometer S4 por el camino rígido.

### 1.4 Dónde funde vértices hoy el importador PDF (S3)

- `formats/src/pdf_import.rs:1092` `TOLERANCIA_VERTICES = 5e-4` (relativa a `escala`; el comentario justifica el valor midiendo qué bloqueantes se llevan y que lo mayor ya es «rasgo y no ruido»).
- `pdf_import.rs:1099` `curar_vertices_cercanos(segments, tau, paso)`: FUSIÓN (representante = vértice de mayor grado, agrupa contra representante, no en cadena) + PARTIDO (vértice a ≤ tau del interior de un trazo no tocado). Notas `PdfNote::MergedNearbyVertices` (:86, emitida :919) y `SplitAtNearbyVertex` (:89, :922); texto al usuario en `client/src/file_io.rs:1218-1221`.
- Previos: recorte de rabillos (`TrimmedOvershoot`) y soldadura de extremos libres (`WeldedTJunction`), mismo estilo, con tope `largo*0.2`.
- El orquestador midió que el CSP necesita fundir hasta ≤ 1,2 u (0,3 % del papel) para bajar de 34 a 24 vértices rotos; el importador hoy llega a 0,065 (≈ 0,03 %). Son ~10x más que `TOLERANCIA_VERTICES`.

## 2. Resolvedor para S1/S2

El problema: variables por tramo planar en {no plegado, M, V}; restricciones por vértice (tabla de tuplas permitidas) + Kawasaki/BLB/crimp con tolerancia, grado 2 ⇒ colineal y misma asignación. S2 = minimizar vértices cuya tabla se relaja.

### 2.1 Comparativa

| Opción | Pros | Contras | Esfuerzo |
|---|---|---|---|
| (a) Backtracking propio con propagación sobre tablas por vértice | Cero dependencias; wasm trivial; control total de tolerancias y del estilo «certificado»; la tabla por vértice reutiliza `flat_fold` (crimp) como oráculo; determinista | Hay que escribir propagación (arc-consistency sobre tablas) y heurística de orden; sin aprendizaje de cláusulas el «efecto dominó» de rectas largas puede explotar; S2 (mínimo) con backtracking es optimización exponencial: habría que hacer branch&bound a mano | Medio-Alto |
| (b) SAT puro en Rust: BatSat | MiniSat portado a Rust 100 %, MIT; la doc de `rustsat` lo cita como la elección para WebAssembly; API de bajo nivel pequeña | Estado de mantenimiento incierto (releases «breaking» 0.x; el wrapper `rustsat-batsat` figura actualizado hace ~9 meses según crates.io, dato NO verificado contra el repo); sin cardinalidad/MaxSAT nativos (hay que codificarlos) | Medio |
| (b) Varisat | Rust puro, CDCL moderno, MIT/Apache, produce pruebas | Desarrollo parado desde ~2020 (no verificado el último commit); wasm32 no confirmado en la documentación | Medio |
| (b) Splr | Muy rápido, Rust puro | Licencia MPL-2.0 (copyleft de archivo; revisar con el proyecto); wasm32 no confirmado; algunas features pensadas para nativo | Medio |
| (c) MaxSAT/optimización: `rustsat` (encodings totalizer/cardinalidad) sobre BatSat | Da exactamente «minimizar vértices rotos» con cota inferior por búsqueda lineal/binaria sobre un contador | Capa más de dependencias; hay que validar que `rustsat` compila a wasm con solo el backend batsat | Medio |
| (c') Minimización propia sobre SAT: contador secuencial (Sinz) + búsqueda de cota con llamadas incrementales | Una sola dependencia (el SAT); el contador son ~50 líneas; encaja con «medido, con cifras» | Hay que probar la incrementalidad en BatSat; sin cota inferior más fina que la búsqueda | Medio |

NOTA de verificación: la búsqueda web confirmó que BatSat es Rust 100 % y que `rustsat` lo recomienda para WASM (fuente: docs.rs/rustsat, lib.rs/crates/batsat), pero NO confirmó compilación a `wasm32-unknown-unknown` de Varisat ni Splr, ni fechas de último commit. Antes de comprometerse hay que hacer un spike: `cargo check --target wasm32-unknown-unknown` en un crate mínimo con la dependencia candidata (el repo ya compila `formats`/`editor-core` a wasm).

### 2.2 Modelo y tamaño

- Codificación SAT natural: por tramo, 2 booleanas (plegado, es-valle). Por vértice, una cláusula por TUPLA PROHIBIDA, o la tabla permitida por Tseitin. Con grado ≤ 8 hay ≤ 3^8 = 6 561 tuplas por vértice; con el dragón (grados 4 y 6 mayoritarios, 274 vértices) cabe de sobra. Los vértices de grado alto (> `MAX_COUNT_DEGREE` = 16) se tratarían como no restringidos o se rechazan con aviso (mismo patrón que `DegreeTooLarge`).
- La tabla por vértice puede construirse con el MISMO oráculo del motor: para cada subconjunto de tramos plegados (par) y cada asignación, `vertex_flat_foldable`. Es 2^d·(subconjuntos): hay que generarla por sectores sobre el cono reducido, no sobre el `CreasePattern` completo.
- El CSP de OR-Tools ya demostró que es tratable a esta escala (resolvió el dragón completo en el script del orquestador); un CDCL propio de Rust sin Python debería estar en el mismo orden. NO medido en Rust.

### 2.3 Recomendación de resolvedor

1. **S1**: tablas por vértice (reutilizando `flat_fold`) + SAT puro (BatSat, previo spike wasm). Backtracking propio solo como respaldo si el spike de wasm falla.
2. **S2**: minimización de vértices rotos con contador de cardinalidad sobre el mismo SAT (c' o `rustsat`), con TOPE de tiempo/conflictos y resultado honesto «cota alcanzada / mejor encontrado» (doctrina `MAX_*` del repo: el límite se declara en el tipo, no se cuelga).
3. Mantener el motor puro: el resolvedor va en `engine` (módulo nuevo), porque es geometría de plegado; `formats`/`editor-core`/`client` solo lo invocan. Esto fuerza que la dependencia SAT sea Rust puro y compile a wasm (regla del `openspec/config.yaml`).

## 3. Dónde encaja cada pieza (capas)

| Pieza | Crate | Razón / notas |
|---|---|---|
| Tabla por vértice + CSP + asignador (S1) | `engine` (módulo nuevo, p. ej. `assignment.rs`) | «engine es dueño de la geometría de plegado»; reutiliza `cp.rs`, `flat_fold.rs`. Entrada: `CreasePattern` planarizado. Salida: `Vec<CreaseAssignment>` posicional con `cp.creases` (mismo contrato que `induced_assignment`, `layer_order.rs:510`) |
| Informe de reparación mínima (S2) | `engine` (datos: vértices rotos + tramos implicados + motivo) + `client` (presentación) | El dato sale del solver; localizarlo en el lienzo es presentación: `RejectionInfo` (`client/src/editor_ui.rs:398`) |
| Fusión a escala (S3) | Ver §4 | |
| Plegado parcial (S4) | `engine` (qué tramos pasan a `Flat`), `client` (`build_task`: aplicar y avisar) | La física ya trata `Flat` (§1.3) |
| Aplicar la asignación al documento (elegir «asignar automáticamente») | `editor-core` | Operación sobre `EditorDocument` con undo, igual que `set_assignment_bulk` (`document.rs:1215`); mapea por geometría los tramos planares a los elementos del documento |
| Confirmación con capas | `engine` | Solo ≤ 10 caras hoy (`layer_order.rs:110`). Para el resto, SOLO la condición local; declarar el límite |

Hallazgo de capas que condiciona todo el diseño: **el documento no puede representar `Flat`** (`SegmentAssignment` = M/V/Cut, `planar.rs:138`) y los tramos del CP planarizado NO coinciden uno a uno con los elementos del documento (un elemento largo se parte en varios tramos, `planarize` crea los cruces). Dos caminos:

- **Camino A (transitorio, recomendado para S4)**: el 3D se construye de un CP derivado en `compute_build`; los tramos imposibles se marcan `Flat` solo en ese CP, sin cambiar el documento ni el formato `.origami`. Cero migración de formato.
- **Camino B (persistente)**: añadir una asignación «auxiliar/no plegar» a `SegmentAssignment` y al formato (`formats/src/project.rs`, `.origami`, UI). Cambia el esquema persistido (hace falta versionado/compatibilidad), `assignment_rank` (`planar.rs:1108`), exportadores FOLD/.cp/SVG/PNG/PDF y el atajo de teclado `C` (`toggle_assignment_near`, `document.rs:1012`). Mucho más superficie; solo si se quiere que el usuario VEA y edite los tramos «no plegados».

## 4. Fusión de vértices (S3): ¿importador o editor-core?

- El importador PDF funde con una tolerancia FIJA y ciega (`TOLERANCIA_VERTICES=5e-4`, relativa), pensada para ruido de dibujo. Su filosofía es «curar sin inventar»: valor elegido porque lo que queda por encima es «rasgo» (comentario de :1092).
- «Solo si arregla un defecto» necesita saber si hay defecto: es decir, necesita el CSP de S1/S2. En `pdf_import` (capa `formats`) NO existe ese conocimiento y `formats` solo depende de `engine`/`editor-core` en sentido de datos; llamar a un solver SAT desde el importador acopla la lectura de ficheros a la búsqueda y la hace pagar siempre su coste.
- Encaje recomendado: **la fusión adaptativa vive en `engine` (o `editor-core`) como una operación sobre el CP/documento ya importado**, invocada tras el diagnóstico de S2: propone candidatos (vértices a ≤ tope relativo; el orquestador midió 1,2 u ≈ 0,3 %), los aplica en el CP y repite el solve; solo acepta la fusión si el número de vértices rotos BAJA. Reutiliza la lógica de `curar_vertices_cercanos` (representante = mayor grado; sin cadenas) extraída a una función compartida.
  - `editor-core` si la operación debe tocar `EditorDocument` (es una edición con deshacer, y el usuario debe verla); `engine` si opera solo sobre `CreasePattern`.
  - El importador PDF conserva su paso conservador y, a lo sumo, devuelve la nota (ya existe `MergedNearbyVertices`).
- Tope y aviso, en el estilo del «tope del 20 %» (`pdf_import.rs`: `rabillo > largo * 0.2`, y el «tope del 20 %» que impide que «plegar» se logre borrando dibujo): máximo desplazamiento absoluto relativo al papel + máximo número/proporción de vértices tocados + nota localizable con la lista de fusiones.

## 5. Cómo se marcan posiciones localizables (S2 en el lienzo)

- `RejectionInfo { warning, summary, items: Vec<(String, Option<(f64,f64)>)> }` (`client/src/editor_ui.rs:398`). Cada ítem es descripción + posición de PAPEL; clic en el diálogo → `EditorFocusRes` (crosshair, :407).
- Productores existentes para copiar el patrón: `rejection_from_report` (`editor_ui.rs:2352`, un ítem por vértice con `Some(pos(vertex))`), `faltan_pliegues` (`client/src/file_io.rs:1099`, AVISO `warning: true`, texto de barra de estado con las seis primeras posiciones vía `lista_de_posiciones`, `POSICIONES_EN_EL_AVISO=6`), `avisos_de_asignacion` (`file_io.rs:1055`, con `mv_assignment_diagnosis`, `formats/src/raster_import.rs:383`, que ya devuelve `odd_vertices: Vec<(f64,f64)>`).
- Conclusión: S2 no necesita infraestructura nueva de UI. El informe del motor debe devolver, por vértice roto, `(VertexId, posición, motivo)`; el cliente lo convierte a `RejectionInfo` con `warning: true`. Limitación: `RejectionInfo` solo localiza PUNTOS. Un «tramo» (S4) se localizaría por su punto medio, o hay que extender `items` a un segmento; decidirlo en el diseño.
- `mv_assignment_diagnosis` (commit f1ed49e) sigue siendo el detector barato previo («¿parece que los colores no son M/V?»); S1 es lo que se ofrece cuando ese aviso salta.

## 6. Enfoques y recomendación global

| Enfoque | Descripción | Pros | Contras | Esfuerzo |
|---|---|---|---|---|
| E1 Todo en `engine`: asignador SAT + informe mínimo + `repair`; client/editor-core delgados | Un módulo nuevo en `engine` con `assign_mv(cp, opts) -> Report` | Respeta capas; testeable sin Bevy; reutilizable por `formats`/web | Hace crecer `engine` (ya pesado); dependencia SAT dentro del motor | Alto |
| E2 Crate nuevo `assignment` (depende de `engine`) | Aísla SAT del núcleo; lo usan `editor-core` y `client` | `engine` sigue sin dependencias nuevas; compilación aislada | Una crate más en el workspace (CI, wasm); «el motor es dueño de la geometría» se diluye | Alto |
| E3 Backtracking propio sin dependencias | Todo propio | Sin riesgo de licencia/wasm | Riesgo de explosión (rectas largas) y de re-implementar CDCL | Alto, riesgoso |

Recomendación: **E1 con SAT puro de wasm verificado por spike** (o E2 si se quiere mantener `engine` sin dependencias externas de búsqueda). Orden de entrega sugerido, de menor a mayor riesgo y cada uno útil por sí solo:

1. **Spike previo**: BatSat compila a `wasm32-unknown-unknown` y resuelve el CSP del dragón en un tiempo razonable (comparar con el Python de OR-Tools: 120 s de tope; objetivo: segundos).
2. **S1 solo-lectura**: `assign` devuelve asignación o `Infeasible` (sin tocar documentos).
3. **S2**: minimización de vértices rotos + informe localizable (el valor al usuario aparece aquí aunque S1 falle).
4. **S4 (camino A)**: marcar `Flat` en el CP de `compute_build`; verifica con tests de física/`bar_hinge` un caso pequeño.
5. **S3**: fusión adaptativa con el criterio «solo si baja la cuenta de rotos»; la última porque depende de S2 para decidir.

## 7. Riesgos y preguntas abiertas para el usuario

Riesgos:

- **R1 Escala de la confirmación con capas**: no hay confirmación global posible con el motor actual (`MAX_FACES_EXACT=10`). S1 certifica lo LOCAL; si el usuario espera «y además comprobamos que pliega plano», falta un propagador de capas (alcance mayor, no pedido).
- **R2 Vértices de borde**: el modelo local los ignora siempre (`flat_fold.rs:275`). El defecto de Hu Tao en la columna izquierda (3 M en un vértice de borde, TacoTortilla) sobrevivirá a un asignador local. Hay que decidir si se modelan (en el borde basta Maekawa «sin condición» pero sí Big-Little-Big y crimp con el borde como cierre).
- **R3 Wasm del SAT**: no verificado para ninguno de los tres crates. Si falla, vuelta al backtracking propio (E3) o a limitar S1 a escritorio (rompería «escritorio y web» del ADR-0010).
- **R4 Tiempo en el cliente web**: el AsyncComputeTaskPool corre en el hilo principal entre fotogramas en wasm (`build_task.rs`, cabecera): un CSP de segundos congelaría la ventana. Hace falta tope de conflictos/tiempo y estado de «calculando».
- **R5 `Flat` en `bar_hinge`** (§1.3): posible desconexión de caras; medir.
- **R6 Tolerancia**: Kawasaki a 0,1° y BLB con tolerancia las fijó el orquestador por medición; la igualdad con tolerancia NO es transitiva (`flat_fold.rs:150`). La tabla por vértice debe construirse con la misma tolerancia que usa el validador, o el asignador dará «OK» que el validador luego rechaza.
- **R7 Coste del oráculo de tablas**: 2^d por vértice con `d` hasta 16 es 65 536 evaluaciones de crimp; cachear por «huella angular» del vértice (muchos vértices de un CP regular comparten sectores).
- **R8 Honestidad del resultado**: el dragón completo es INFEASIBLE; el producto debe decirlo y ofrecer la reparación, no inventar asignación (misma doctrina que «no inventar dibujo» del import PDF).
- **R9 Persistencia/formato (camino B)**: cambiar `SegmentAssignment` toca `.origami` y todos los exportadores.

Preguntas para el usuario (cada una cambia el diseño):

1. ¿S4 solo transitorio (camino A: el 3D deja planos los tramos imposibles, el documento no cambia) o también persistente (camino B: una asignación «auxiliar» editable y guardada en `.origami`)?
2. ¿S1 debe CAMBIAR el documento (con deshacer) o solo PROPONER y mostrar la asignación para que el usuario la acepte?
3. ¿Cobertura de vértices de borde en S1/S2 (R2)? ¿Se acepta que el defecto de Hu Tao de la columna izquierda quede fuera de esta entrega?
4. ¿Dónde se acepta la dependencia SAT: dentro de `engine` (E1) o en una crate nueva (E2)? ¿Licencia MPL-2.0 (Splr) aceptable, o solo MIT/Apache?
5. Topes de S3: ¿máximo desplazamiento relativo (0,3 % del papel, midió el orquestador) y máximo de vértices o proporción tocada? ¿La fusión se aplica sola con aviso, o pide confirmación?
6. ¿Presupuesto de tiempo del solver en escritorio y en web (segundos)? ¿Qué se muestra si se agota (mejor parcial)?
7. ¿«Mínimo» en S2 = mínimo de VÉRTICES rotos (lo medido: 34 → 24) o mínimo de TRAMOS a dejar sin plegar? Cambian la función objetivo y el mensaje.
8. ¿Hace falta el aviso/UI que localice tramos (segmentos) además de puntos? Hoy `RejectionInfo` solo da puntos.

## 8. Listo para propuesta

Sí. Recomendación al orquestador: pedir al usuario las preguntas 1, 2, 4 y 7 antes de `sdd-propose` (las demás pueden decidirse en diseño), y hacer del spike wasm del SAT la primera tarea del cambio.

## Skill resolution
`injected`
