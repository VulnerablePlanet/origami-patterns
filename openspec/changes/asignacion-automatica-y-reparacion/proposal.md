# Proposal: Asignación M/V automática y reparación mínima

## Intent

El motor solo VERIFICA M/V (Kawasaki, Maekawa, `flat_fold`); nadie ASIGNA. Medido: el dragón es INFEASIBLE (mínimo 34/286 vértices rotos; 24 fundiendo a ≤ 1,2 u); Hu Tao se resuelve reasignando. Hay que asignar cuando se puede y, si no, DECIRLO y ofrecer reparación.

## Scope

### In Scope
1. Spike: BatSat en `engine` + `cargo check --target wasm32-unknown-unknown -p client`.
2. S1: asignador local (tablas por vértice + SAT); primero solo lectura, luego aplica como UNA acción con Ctrl+Z.
3. S2: minimizar VÉRTICES imposibles; informe localizable (`RejectionInfo`, `warning: true`).
4. S4: 3D parcial TRANSITORIO en `compute_build`: tramos imposibles → `Flat`.
5. S3: fusión ≤ ~0,3 % del papel post-diagnóstico, solo si BAJA la cuenta de rotos, con tope y aviso.

### Out of Scope
- Defecto de BORDE de Hu Tao (TacoTortilla): el modelo local ignora vértices de borde.
- Confirmación global de capas (`MAX_FACES_EXACT = 10`).
- `Flat` persistente: no cambia `.origami` ni exportadores.
- Importador PDF más agresivo.

## Capabilities

### New Capabilities
- `mv-auto-assignment`: asignación local o `Infeasible` honesto; aplicación con deshacer.
- `fold-repair-report`: mínimo de vértices imposibles, localizable, con tope declarado.
- `partial-fold-preview`: 3D con tramos imposibles planos y aviso.
- `adaptive-vertex-merge`: fusión acotada condicionada a eliminar defectos.

### Modified Capabilities
None — `pattern-import` conserva su tolerancia; extraer `curar_vertices_cercanos` es refactor.

## Approach

Módulo nuevo en `engine`: tabla por vértice con el oráculo `flat_fold` (MISMAS tolerancias que el validador, caché por huella angular) → SAT; S2 = contador de cardinalidad incremental con tope de conflictos y resultado «óptimo / mejor encontrado». `editor-core` mapea tramos planares → elementos y aplica con undo. `client` solo presenta y arma el CP transitorio. La fusión se extrae de `formats` a `engine`.

## Affected Areas

| Área | Impacto | Descripción |
|------|---------|-------------|
| `engine/Cargo.toml`, `engine/src/assignment*.rs` | Nuevo | BatSat, tablas, SAT, minimización, fusión |
| `formats/src/pdf_import.rs` | Modificado | Llama a la fusión extraída (mismo comportamiento) |
| `editor-core/src/document.rs` | Modificado | Aplicar asignación con undo |
| `client/src/build_task.rs` | Modificado | CP con `Flat` + aviso |
| `client/src/editor_ui.rs`, `file_io.rs` | Modificado | Acción, informe, estado «calculando» |

## Risks

| Riesgo | Prob. | Mitigación |
|--------|-------|------------|
| BatSat no compila a wasm | Media | Spike primero; plan B |
| SAT congela la web (corre entre fotogramas) | Alta | Tope tiempo/conflictos; «calculando» |
| `Flat` desconecta caras en `bar_hinge` (sin medir) | Media | Test pequeño antes de S4 |
| Tolerancias ≠ validador | Media | Tabla con las constantes del validador; test cruzado |
| Coste 2^d por vértice | Media | Caché por huella; tope `MAX_COUNT_DEGREE` |

## Rollback Plan

- Spike falla → plan B: backtracking propio con propagación (arc-consistency); sin dependencia.
- S1–S4 son aditivos: revertir sus commits deja el flujo actual.
- S3: rotos que no bajan → no se aplica.

## Dependencies

- `batsat` (Rust puro, MIT), sujeto al spike.

## Success Criteria

- [ ] Spike: `cargo check` wasm del cliente verde con BatSat.
- [ ] Dragón: `Infeasible` + mínimo 34 vértices localizables; tras S3, 24.
- [ ] Hu Tao: 1432/1432 tramos plegables; el vértice de 4 valles reasignado; deshacer restaura.
- [ ] Regresión sin cambios: Bookman, GenericMan16, `fold/*.fold`.
- [ ] 3D parcial avisando qué tramos quedaron planos.
- [ ] `cargo fmt --check` y `cargo clippy -D warnings` verdes.
