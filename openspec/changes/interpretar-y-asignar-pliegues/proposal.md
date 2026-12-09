# Proposal: Interpretar el patrón y asignar montes y valles (sin reparar a escondidas)

> Cambio `interpretar-y-asignar-pliegues` (antes `asignacion-automatica-y-reparacion`).
> Reescrita el 2026-11-18. Sustituye a «Asignación M/V automática y reparación mínima»
> (ver la última sección). Evidencia: `scratchpad/investigacion-dragon/{interpretacion,visual}/RESULTADO.md`
> y las salidas reales del motor `h4_*.out`.

## Intent

Muchos patrones publicados traen la ESTRUCTURA de pliegues, no su M/V (Lang colorea crestas,
bisagras y contornos). Hoy el import lee esos colores como M/V, tira la línea gris y el patrón
«no pliega». La propuesta anterior concluyó que el dragón era INFEASIBLE (34 vértices rotos) y
quería repararlo fundiendo y rompiendo vértices. MEDIDO: el dragón pliega plano con **0 vértices
rotos** si se INTERPRETA bien. El fallo era de lectura, no del dibujo.

Objetivo: leer el ROL de cada trazo, PROPONER (nunca aplicar solo) lo que falta, y RESOLVER con
el oráculo global de capas guiado por esos roles. Si no hay solución, decirlo y señalar dónde.

## Scope

### In Scope
1. **Interpretar**: el import conserva la geometría tal cual y guarda el ROL de cada trazo según la
   convención detectada: borde, cresta, bisagra, contorno (con su paridad), referencia gris, o M/V
   real. Sin inventar M/V cuando el archivo no la trae.
2. **Proponer**: ajuste a la rejilla detectada, completaciones mínimas (prolongar rectas por
   direcciones de la rejilla), promover la referencia gris a pliegue. Cada propuesta visible,
   aceptable por separado, UNA acción con Ctrl+Z.
3. **Resolver** (un solo camino): dominio por rol → SAT local (BatSat, también vértices de BORDE)
   decide qué se pliega → `engine::mv_assign` (resolvedor de capas) decide M/V con los contornos
   fijados → si contradice, sus caras vuelven al SAT como restricción (nogood) y se itera.
4. **«Sin plegar» PERSISTENTE** en el documento, `.origami` y exportadores (FOLD `F`).
5. **Informe honesto** si no hay solución: vértices/caras localizables y motivo.

### Out of Scope
- Reparar rompiendo, fundiendo o moviendo vértices (S3 y S2 «minimizar rotos» se retiran).
- Reconstruir el árbol y la ROG de Lang & Demaine (alternativa D).
- Detectar convenciones distintas de M/V y «estructural de Lang» (se diseña extensible).
- Elegir disposición de solapas cuando hay varios estados (se toma uno; enumerar después).

## Regla de oro

Nunca mover, fundir, romper ni borrar geometría del autor, ni cambiar una M/V REAL del archivo,
sin que el usuario lo pida. (La curación de ruido actual del import —soldar, recortar rabillos,
fundir a `TOLERANCIA_VERTICES`— se mantiene; es el estándar de la comunidad, p. ej. Flat-Folder
funde a L/300.)

## Capabilities

### New Capabilities
- `crease-roles`: rol por trazo y detección de la convención (M/V vs estructural).
- `fold-proposals`: ajuste a rejilla, completaciones, promover referencia; propuestas aceptables con deshacer.
- `unfolded-crease`: estado «sin plegar» persistente, editable y exportable.
- `mv-auto-assignment`: asignación por roles, local + global con nogoods; informe localizable si no hay solución (absorbe el antiguo `fold-repair-report`).

### Modified Capabilities
- `pattern-import`: guarda roles; la referencia gris deja de ser «auxiliar ignorada»; un único aviso de «colores no M/V».

(Se retiran las specs del cambio `adaptive-vertex-merge`, `partial-fold-preview`, `fold-repair-report`.)

## Approach

| Paso | Dónde | Qué |
|---|---|---|
| Roles | `formats` (clasifica), `editor-core` (guarda) | Lang: verde/marrón = contorno (paridad), rojo = cresta, azul = bisagra, gris = referencia, negro = borde |
| Propuestas | `engine` (cálculo), `editor-core` (aplicar/deshacer), `client` (capa visible) | Rejilla: solo si el movimiento ≪ celda y baja Kawasaki. Completación: mínima que cierra impares |
| Dominio | `engine::assignment` | contorno {M,V} atado por paridad (una elección global); cresta {M,V}; bisagra {M,V,sin plegar}; referencia fuera del cálculo hasta que el usuario acepta su promoción (luego {M,V,sin plegar}); M/V real fija |
| Local | `engine::assignment` (`sat.rs` del lote 0) | Tablas por vértice con el oráculo `flat_fold`, interiores y de BORDE |
| Global | `engine::mv_assign` (`free` = no fijados por rol) | Si `Unsatisfiable{conflict_faces}` → nogood al SAT y otra vuelta |
| Aplicar | `editor_core::assign_apply` | Una mutación, un Ctrl+Z; marca «calculada, no del autor» |

Ninguna capa fuera de `engine` reimplementa matemática de plegado.

## Evidencia (MEDIDA, no se re-mide)

| Hecho | Cifra |
|---|---|
| Import geométricamente FIEL | 10 impares del dibujo coinciden con el PDF crudo |
| Contornos verde/marrón: regla de paridad constante | 265 tramos, **0 excepciones** (óptimo probado, ambas polaridades) |
| Crestas/bisagras: NO hay regla constante | «todas las crestas V» falla en 8; bisagras: 52 deben plegarse |
| Bisagras sin plegar son SOLUCIÓN | 42 tramos azules (Lang & Demaine 2006 p.195) |
| Faltan tramos | gris (2) + 3 tramos (4 celdas); Lang: sus CP «rarely show every crease» |
| Ajuste a rejilla 22 con medios | máx. 0,894 pt; Kawasaki > 1e-9: ~250 → 4 (exactos, los cierra el paso anterior) |
| Global con SOLO contornos fijados | **SOLVED 0,8 s, 1 estado** (`h4_contornos.out`) |
| Global todo libre | **TooHard 218 s** (`h4_libre.out`) |
| Asignación local vértice a vértice | Unsatisfiable `TacoTortilla` en la franja del BORDE (`h4_asignado.out`) |
| Otro conjunto de bisagras, contornos fijados | Unsatisfiable (`h4_controles.out`): el bucle con nogoods hace falta |
| Estado del arte | Flat-Folder, Rabbit Ear, Origami Simulator: marcan y buscan estados; ninguna repara fundiendo/rompiendo |

## Alternativas

| | A favor | En contra |
|---|---|---|
| **B. Recomendada** (esta) | correcta (oráculo global ya portado); respeta al autor; el rol hace tratable lo `TooHard` | detectar convenciones; «sin plegar» toca formato; UI de propuestas; medida en UN CP |
| A. SDD anterior (SAT local + fundir + `Flat` transitorio) | genérica; spike verde | optimiza el objetivo equivocado (34 rotos donde hay 0); no ve el borde; deforma un diseño correcto |
| C. Asignación manual + verificador | trivial | 600+ tramos: impracticable |
| D. Reconstruir árbol + ROG | asignación «de libro» | investigación grande; el PDF no trae árbol; sin demostración publicada (p.204) |
| E. B sin propuestas geométricas | cero cambios de geometría | el dragón no cierra (10 impares); vale como PRIMER lote |

## Affected Areas

| Área | Impacto | Descripción |
|---|---|---|
| `formats/src/pdf_import.rs`, `raster_import.rs`, `fold`/`.cp`/SVG export | Modificado | roles; gris = referencia con rol; exportar «sin plegar» |
| `formats/src/project.rs` (`.origami`) | Modificado | rol y «sin plegar»; versión con compatibilidad hacia atrás |
| `engine/src/planar.rs` (`SegmentAssignment`) | Modificado | variante «sin plegar» → `CreaseAssignment::Flat` |
| `engine/src/assignment/` | Nuevo/Modificado | dominio por rol, tablas interiores+borde, nogoods; conserva `sat.rs` |
| `engine/src/mv_assign.rs`, `flat_layers` | Modificado (de `estado-plano`) | entrada con marcas por rol; devuelve caras en conflicto |
| `engine/src/proposals.rs` | Nuevo | ajuste a rejilla y completación mínima |
| `editor-core/src/document.rs`, `assign_apply.rs` | Modificado | roles, «sin plegar», aplicar propuestas con deshacer |
| `client/src/mv_assign_ui.rs`, `file_io.rs`, `editor_ui.rs` | Modificado | una sola acción, propuestas visibles, un solo aviso |

## Risks

| Riesgo | Prob. | Mitigación |
|---|---|---|
| Medido en UN CP de Lang; generalización sin probar | Alta | Corpus de CP estructurales antes de cerrar; si no hay convención clara, el rol cae a «libre» |
| No verificado que esta base sea la de Lang, ni que los 3 tramos sean los suyos | Media | Son PROPUESTAS; el usuario decide |
| Qué color es N par/impar: inferencia (la paridad sí medida) | Media | La polaridad global la elige el usuario (o se ofrecen ambas) |
| `estado-plano` no está en `main` ni en `staging` | Alta | Ver Dependencias |
| «Sin plegar» persistente rompe `.origami` antiguo/exportadores | Media | Versionado; tests de ida y vuelta |
| El bucle de nogoods no converge / caro | Media | Tope declarado en el tipo (`TooExpensive`), informe honesto |
| Hu Tao: todo libre se rinde (52 524 variables, 2,3 s con tope 100) | Media | Modo «conservar compatible» de `mv_assign` + tablas de borde; medir |
| 117 vértices del dragón con residuo en (1e-9, 0,1°]: el validador en vivo avisaría | Media | El ajuste a rejilla (propuesto) los cierra; si no se acepta, el informe lo explica |

## Rollback Plan

- Todo es aditivo y por lotes: revertir cada lote deja el flujo de `estado-plano`.
- Roles: si la detección falla, todo es «libre» = comportamiento actual de «Calcular montes y valles».
- «Sin plegar»: un documento sin trazos «sin plegar» se sigue escribiendo en versión 1, idéntico a hoy; con alguno pasa a versión 2 y un lector antiguo avisa en vez de plegar en silencio. Si se revierte, los tramos se exportan como hoy.
- Propuestas: nunca se aplican solas; deshacer las retira.

## Dependencies

- `feat/estado-plano-con-capas` (119 commits sobre `main`; NO en `staging`): `engine::flat_layers`,
  `flat_diagnosis`, `mv_assign`, `editor_core::assign_apply`, `figure-protocol` (PROTOCOL 6),
  `client/src/mv_assign_ui.rs`. **Recomendado**: rebasar esta rama sobre ella ya (no hay otra base
  para el paso global) y que su MR a `staging` entre ANTES que este. Alternativas en Preguntas 2.
- `batsat 0.6` (MIT; spike del lote 0 verde en wasm).

## Success Criteria

- [ ] Dragón: con la referencia gris promovida, las 3 completaciones PROPUESTAS por el motor y aceptadas, y el ajuste a rejilla aceptado → `mv_assign` Solved, 0 vértices rotos, geometría del autor intacta salvo lo aceptado.
- [ ] Dragón sin aceptar nada: informe que localiza los impares y los Kawasaki, sin tocar nada.
- [ ] Contornos del dragón asignados por la regla de paridad: 265/265.
- [ ] Hu Tao: Solved, o veredicto localizado (`Unsatisfiable` con caras / `TooExpensive`); sin cambiar su M/V real salvo petición.
- [ ] Sin regresión: grulla, Bookman, GenericMan16, Miura, waterbomb → misma asignación y el mismo 3D dentro de una tolerancia medida (la física no es portable entre plataformas: no bit a bit); rol = M/V real, cero propuestas.
- [ ] «Sin plegar» sobrevive guardar/abrir `.origami` y exportar FOLD.
- [ ] `cargo fmt --check`, `clippy -D warnings`, `cargo check --target wasm32-unknown-unknown -p client` verdes.

## Decisiones del usuario (2026-11-18)

1. **Nombre**: el cambio pasa a llamarse `interpretar-y-asignar-pliegues` (carpeta renombrada; la
   rama git se mantiene).
2. **Orden con `estado-plano`**: (a) la rama se REBASA sobre `feat/estado-plano-con-capas`; esta
   entra primero a `staging` (con la integración de `file_io.rs`/`importers.rs` ya analizada) y
   este cambio después.
3. **Unificar asignadores**: SÍ. «Calcular montes y valles» es la ÚNICA acción de asignar; roles,
   SAT local y bucle global con nogoods van por dentro. No se crea una segunda acción.
4. **Aviso duplicado**: queda SOLO el genérico `avisos_de_asignacion` (`client/src/file_io.rs`), con
   el texto apuntando a la acción única. La nota PDF `AssignmentNotMountainValley` deja de ser
   mensaje y alimenta la clasificación de roles.

Por defecto (el usuario no los cambió; se revisan en spec/design si hace falta):

5. **Lote 0**: se conserva `batsat`, `engine/src/assignment/sat.rs` y la construcción de tablas a
   trozos; los tests `#[ignore]` de `spike.rs` que miden «34 rotos» se REORIENTAN al nuevo objetivo.
6. **Polaridad global**: se toma una y se ofrece «invertir todo».
7. **Ajuste a rejilla**: el umbral de propuesta se CALIBRA con más CP antes de fijarlo (dragón: máx.
   0,05 celdas).
8. **Rol en el documento**: visible en el editor; editable en una fase posterior.

Decisiones posteriores del usuario (2026-11-18):

9. **Referencia**: una línea de referencia (gris del PDF) solo entra en el cálculo de asignación DESPUÉS de que el usuario acepte su propuesta de pasarla a pliegue.
10. **`.origami`**: `PROJECT_VERSION` sube a 2 SOLO si hay algún trazo «sin plegar»; sin ninguno, versión 1 como hoy. Un lector antiguo ante la 2 avisa en vez de plegar en silencio.
11. **Reintento**: con trazos `MvReal` no hay reintento automático «desde cero»; botón explícito «Recalcular ignorando la asignación del archivo» (cambia `estado-plano`).
12. **Exportar «sin plegar»**: FOLD `F`; `.cp` auxiliar; SVG/PDF trazo gris. Al reimportar vuelve como referencia (la identidad solo vive en `.origami`).
13. **Aceptados por defecto**: `Unassigned` conserva el M/V del color como marcador; ajuste a rejilla = UNA propuesta, completaciones mínimas en nº de tramos; `.cp` código 4 → `Referencia`; edición manual de «sin plegar» fuera de alcance; el 3D se compara con tolerancia.

## Qué cambia respecto a la propuesta anterior y por qué

| Antes | Ahora | Por qué (evidencia) |
|---|---|---|
| Dragón INFEASIBLE, mín. 34 rotos | Dragón Solved, 0 rotos | El 34 sale de exigir plegar TODO lo dibujado y nada más; leyendo roles, gris y bisagras sin plegar: `diagnose_flat` → Flat, 0 hallazgos; `mv_assign` → SOLVED 0,8 s |
| S3 fusión adaptativa | Retirada | En el caso medido deformaría un diseño correcto; ninguna herramienta verificada lo hace |
| S2 minimizar vértices rotos | Minimizar PROPUESTAS de completación | Optimizaba el objetivo equivocado |
| S4 `Flat` transitorio | «Sin plegar» persistente decidido por el resolvedor | Dejar bisagras sin plegar es parte de la solución (Lang & Demaine p.195), no un parche |
| Confirmación global fuera de alcance | Oráculo global obligatorio | Las asignaciones locales fallan en el BORDE (`TacoTortilla`) |
| Vértices de borde ignorados | Tablas también en el borde | Mismo fallo en Hu Tao y en el dragón |
| Asignador nuevo e independiente | Un solo camino sobre `mv_assign` | `estado-plano` ya trae el global; dos asignadores divergirían |
| Se conserva | spike BatSat (wasm verde), tablas con el oráculo `flat_fold`, aplicar con deshacer, informe localizable | Siguen siendo correctos |
