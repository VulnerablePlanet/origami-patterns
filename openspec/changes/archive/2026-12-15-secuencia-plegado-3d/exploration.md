# Exploración: secuencia-plegado-3d

Fecha: 2026-12-10. Código leído: worktree `C:\Projects\origami-patterns-integracion`, rama `staging` @ c591930. Solo lectura: no se compiló ni se ejecutó nada. Las cifras citadas vienen de engram o de los informes de openspec, y se indica su origen. Lo que no está medido se dice.

---

## 0. El hallazgo que cambia el planteamiento

Las opciones A y B de #3082 **YA EXISTEN en staging**, y la C la rechazó el usuario:

- **B (desplegar desde el estado final)** es el modo de UNA etapa de la pista: `engine/src/fold_track/mod.rs:9-24`. La energía cuasiestática usa θ*(t)=t·θ_fig, se despliega de t=1 a t=0 y se reproduce al revés.
- **A (secuencia por etapas al estilo ORIZU)** existe en versión reducida: `engine/src/flat_milestones.rs:1-25`. Encadena hitos planos certificados HACIA ATRÁS reflejando un grupo de caras sobre una recta (`Simple` o `Inverted`) y, cuando ya no puede, hace un `Collapse` de una vez. Equivale a la «eliminación de un camino de reflexión completo» de ORIZU más UNA de sus maniobras (el invertido). Faltan el squash, el pétalo, la oreja de conejo y los hundidos.
- **Respaldo**: el tramo aproximado (`engine/src/fold_track/approx.rs:1-30`) es un movimiento geométrico entre dos hitos, marcado como aproximado. Garantiza que la barra llegue al 100 %.
- **C (solo la figura final)**: el usuario la RECHAZÓ el 2026-11-13. No quiere botón ni vista aparte: la figura es el final de la barra (memoria `plegado-3d-regla-del-traspaso`, engram #2655). Además el final de la barra ya ES la figura certificada.

**Conclusión**: el cambio no debe ser «elegir A, B o C», sino **cerrar los huecos del híbrido A+B+aproximado que ya hay**. El primero no es de física: es de FONTANERÍA (sección 1, F1).

---

## 1. Arquitectura actual del camino 3D

Hay **DOS sistemas en paralelo**.

### (I) El plegado «de siempre» (legado)
1. «Construir 3D» (`Enter`/F6) → `client/src/build_task.rs:120` `compute_build` → `engine::validate::validate_and_solve`.
2. Kawasaki, Maekawa y plano-plegabilidad local son AVISOS (ADR-0009). Después viene `bar_hinge_solve` con 1 GDL (`engine/src/validate.rs:~236-277`).
3. **Möller sobre CADA fotograma de la trayectoria rígida = veto duro** (`validate.rs:280-289`: `is_valid = collision_free == Passed`).
4. Si lo único que falla es la rigidez → `PhysicsSession` (XPBD, TODOS los pliegues a la vez con objetivo ±π·progreso) más el afinado NEB en segundo plano (`engine/src/physics.rs:2039`). El ancla del NEB es `reconstruct_positions` a ±π EXACTO, por BFS sobre el patrón, sin capas (`physics.rs:2056-2070`). Si esa reconstrucción estira más que `ANCHOR_TOLERANCE`, el afinado no corre.

### (II) Figura certificada y pista (el camino bueno)
1. Solo ARRANCA en la vista 3D: `client/src/final_figure.rs:1108-1140` (`drive_once`, `in_editor_2d` ⇒ no empieza).
2. `figure_protocol::run_job` (`figure-protocol/src/run.rs`) ejecuta `FinalFigureJob`: `flat_diagnosis` → `flat_layers` (SAT de orden de capas: **aquí se calcula el estado plano final con capas**) → `flat_figure` (malla z por capas).
3. Con figura, `FoldTrackJob` con `StageMode::Auto` (`fold_track/mod.rs:107-117`):
   - Primero intenta UNA etapa (B).
   - Si sale `Blocked`, `TooExpensive`, `BudgetExhausted` o `Discontinuous`, pasa a POR ETAPAS: cadena de hitos (`flat_milestones`; cada candidato se realiza con un `FlatLayerJob`, `REALIZE_UNITS`=20, `MAX_TRIES_PER_CANDIDATE`=256) y un cuasiestático por etapa (`staged.rs`, con guía rígida, atado de lo quieto y pliegue simple generado).
   - Una etapa que no llega se fusiona con las menos plegadas (rescue).
   - Si se pasa del tope (`DEFAULT_STAGED_CAP`=1,5 M unidades), la etapa queda APROXIMADA.
4. Cliente: la pista «gobierna» la malla del papel cuando es recorrible (`client/src/track_systems.rs:44` `drives_paper`). Mientras tanto manda el sistema (I) (`client/src/app.rs:1612-1619`). Las etiquetas «Etapa k de N: …» y los tramos aproximados están en `client/src/track_stages.rs`. Las pistas completas se cachean en disco (`track_disk_cache.rs`).

### Dónde fallan los patrones complejos

| # | Punto | Dónde | Efecto |
|---|---|---|---|
| **F1** | El camino (II) depende del (I) | `editor_ui.rs:2230-2237` (rechazo ⇒ «un rechazo no sale al visor», test `editor_ui.rs:3001-3004`); `validate.rs:280-289` | Una trayectoria rígida con traspaso en fotogramas INTERMEDIOS **veta** el 3D. Así nunca se calcula la figura ni la pista, que SÍ admite traspaso en vuelo (decisión del usuario del 2026-11-13). Además, `bar_hinge_solve` corre antes que nada: el comentario de `build_task.rs` habla de 105 s con 886 pliegues (medida antigua, no re-medida en staging). **Hipótesis principal** para el ítem «3D sin papel tras el fallo del rígido»: falta reproducirla. |
| **F2** | Sin figura final | `run.rs` `verdict_of` (`NotFlat`/`Unsatisfiable`/`TooHard`/`Pinch`) | Sin pista: la barra se queda con XPBD con todo a la vez, que choca, se atraviesa o se para. El NEB no puede ayudar: su ancla exige un estado plegado isométrico, y por definición no lo hay. |
| **F3** | La cadena acaba en COLAPSO | `flat_milestones.rs:1081-1104` | GenericMan16: colapso de 568 pliegues desde el papel; en ese hito ninguna recta separa el papel, 0 candidatos (box pleating, engram #2752). Bookman: los invertidos 4, 5 y 6 no llegan (#2750). |
| **F4** | Tramo aproximado | `approx.rs` | Estirado p99 de 0,30 (GM16) y 0,28 (Bookman) del largo de arista: un movimiento FALSO, aunque honesto (#2779). |
| **F5** | Invertidos multicapa | `stage.rs` / `staged.rs` | Traspaso en el 97-99,5 % de los fotogramas en el cuello, la cola y la cabeza de la grulla (#2727, #2767, #2726). El rojo está oculto por defecto (`f2f6c22`). |
| **F6** | Coste | `DEFAULT_STAGED_CAP` | Grulla por etapas: 30-240 s según la carga (medidas de noviembre). Bookman con aproximados: unos 15 s. Hu Tao y el dragón: **nunca medidos de punta a punta**. |

---

## 2. Inventario de fallos por clase (con evidencia)

| Clase | Ejemplos | ¿Asignación? | ¿Figura final? | ¿Camino/animación? |
|---|---|---|---|---|
| Rígidos de 1 GDL | Miura | ok | ok | Rígido certificado; pista B completa |
| Vértices de cruce de rectas | waterbomb n×n | ok | ok | B completa (wb3: traspaso en el 49,7 % de los fotogramas), o física con aviso de cruces (`bar_hinge::straight_cross_vertices`) |
| Bases tradicionales | grulla, bases a mano | ok | ok | Por etapas Complete, 10 hitos; invertidos con traspaso del 97-99 % (oculto) |
| Box pleating mediano | GenericMan16, Bookman | ok | ok | Colapso o invertidos aproximados, que estiran el 28-30 % |
| Importado con M/V del autor | Hu Tao | **mal**: v499 con 4 valles (error del autor) y un 2.º defecto en el vértice de BORDE v3 (#2781) | `Unsatisfiable` TacoTortilla (también con el 50 % de la M/V real fijada; apply-progress l.324). Todo libre: `TooExpensive`, 13,4 s | Física con todo a la vez (F2) |
| PDF con colores estructurales | dragón de Lang | En bruto, **mal**: `NotFlat`, Maekawa imposible en los cruces X. Tras aceptar el ajuste y los grises y asignar: `Assigned` y 0 vértices rotos (apply-progress 11.3) | Probable (`FlatLayerJob` SOLVED en 0,8 s con la receta de noviembre); **no re-medida en staging** | **Nunca medido** |

### Lo que falta y solo puede dar el USUARIO (inventario de errores)

Las preguntas concretas están al final (sección 6). Sin ellas no se sabe si el «40 %» es F1, F2, F4 o F5.

---

## 3. Opciones

| Opción | Qué es | Viabilidad con el motor actual | Reutiliza | Complejidad | Escala a cientos de pliegues | Riesgos | Prueba (Strict TDD) |
|---|---|---|---|---|---|---|---|
| **D. Desacoplar (II) de (I)** (NUEVA, recomendada primero) | El 3D entra SIEMPRE en el visor. La figura y la pista se calculan aunque la validación rígida falle o tenga traspaso intermedio; el veto Möller del rígido pasa a ser aviso cuando hay figura, o se salta `bar_hinge_solve` en patrones grandes | Alta: es cliente y política, sin física nueva | `final_figure`, `track_systems`, `build_task` | Baja-media | Sí (quita un coste O(minutos) del camino crítico) | Cambiar un contrato de validez (ADR-0001/0009), que hay que documentar. El modelo rígido se usa para la selección y el arrastre en 3D: decidir qué pasa sin él | Tests de cliente: `compute_build` con trayectoria rígida con traspaso ⇒ entra al visor y arranca `drive_once`. Mutación: restaurar el veto ⇒ rojo |
| **A+. Ampliar la cadena con maniobras ORIZU** | Añadir squash, pétalo y oreja de conejo (y quizá hundido abierto) como operaciones de `flat_milestones`, para trocear el `Collapse` | Media: el armazón (hitos certificados, `realize_milestone`, etapas, aproximado) ya está | `flat_milestones`, `staged`, el arnés `stage_coverage_test` | Alta | Parcial: ayuda a los modelos «de diagrama» (bases y flaps). En box pleating real el colapso ES simultáneo y no hay recta que separe (medido en GM16) | El problema general es NP-completo (simple folding; ver Lit.). Explosión de candidatos (256 intentos × un SAT por candidato) | Unit tests por maniobra con bases a mano (pez, pájaro, rana); el arnés de cobertura con criterio fijado («tamaño del colapso baja X % sin empeorar las 26/28») |
| **B. Desde el estado final** | Ya existe (una etapa) | Hecha | — | — | No: se bloquea en mínimos locales (grulla a 20,5 %·D, #2655) | — | — |
| **C. Solo la figura** | Ya rechazada (sin vista aparte). Su versión C' = tramo aproximado ya existe | Hecha | — | — | Sí | Movimiento falso | — |
| **E. Colapso con calendario por PROFUNDIDAD DE CAPA** (L3 de #2754) | Para box pleating: plegar antes los pliegues de las capas exteriores, imitando «premarcar y colapsar», que es lo que hace quien pliega | Media; nunca medido. El calendario escalonado por invertidos falló 0/4, pero es otro criterio | `staged` (calendario por pliegue), `FinalFigure` (profundidad z por cara) | Media | Probablemente sí (no añade búsqueda) | Puede seguir bloqueado; respaldo NEB | Sonda gateada sobre GM16 con criterio previo: llega sin aproximado con estirado p99 ≤ 5e-3 |
| **F. Jerarquía por árbol/flaps** | Ordenar las etapas por la jerarquía del árbol (Lang) | Solo para patrones DISEÑADOS en la app (`engine::tree`/`design`); los importados no traen árbol | `tree`, `design`, `molecule` | Media-alta | Sí | No sirve para Hu Tao, el dragón importado, GM16 ni Bookman | — |
| **G. Contacto real (IPC/OGC)** | Resolver los invertidos multicapa sin traspaso | Baja: tres spikes refutados (barrera limitada, solapa abierta, contacto en la bisagra: #2683, #2726, #2765) | — | Muy alta | Dudosa (coste) | Alto | — |
| **Origami rígido (Tachi)** | Mecanismo de caras rígidas | Ya está (`bar_hinge`) y solo vale para patrones rígido-plegables. La grulla tiene 0 GDL rígidos sin el ala (#2655) | — | — | No es general | — | — |

### Literatura (verificada en esta sesión salvo indicación)

- **ORIZU** (Akitaya, Mitani, Kanamori, Fukui, SIGGRAPH 2013 Posters, DOI 10.1145/2503385.2503407). Póster LEÍDO.
  - Ingeniería inversa: reescribe el CP para obtener el paso anterior, hasta llegar al papel.
  - «The rewriting must maintain the resultant crease pattern flat foldable».
  - Usa caminos de reflexión con los teoremas de Bern y Hayes 1996: un camino «completo» (lazo o de borde a borde) se elimina sin más.
  - Si no hay ninguno, usa «four recurrent types of origami steps … maneuvers».
  - Organiza las alternativas en un grafo de secuencias navegable.
  - La forma plegada se calcula con el método de Mitani 2007 (ORIPA).
  - El póster NO da tiempos ni lista las 4 maniobras. Los tiempos (grulla 41 nodos en 451 ms; base de la rana 22 665 nodos en 1 781 s) y las maniobras (invertido interior/exterior, squash, pétalo, más la oreja de conejo) vienen de Akitaya 2012/2013, leído en la sesión a824bb85 (#2754). NO re-verificado hoy.
  - La página de investigación de Akitaya dice que en ese momento el sistema «only recognizes simple mountain/valley folds».
  - Fuentes: https://history.siggraph.org/wp-content/uploads/2023/01/2013-Poster-47-Akitaya_Generating-Folding-Sequences-from-Crease-Patterns-of-Flat-Foldable-Origami.pdf · https://cgg.cs.tsukuba.ac.jp/projects/2013/generation_diagrams/index.html · https://www.cgg.cs.tsukuba.ac.jp/~akitaya/research.html
- **Origami Simulator** (Ghassaei, Demaine, Gershenfeld, Origami⁷/OSME 2018, vol. 4 pp. 1151-1166). El README dice que «attempts to fold every crease simultaneously» en lugar de «in a set of sequential steps». Ni el README ni la página mencionan colisiones ni autointersección: que NO las trata es una inferencia por omisión, NO verificada. https://github.com/amandaghassaei/OrigamiSimulator · https://erikdemaine.org/papers/OrigamiSimulator_Origami7/
- **Simple Folding is Really Hard** (Akitaya, Demaine, Ku, JIP 25:580-589, 2017). Existe y su resumen habla de NP-dureza fuerte en modelos de pliegue simple. Que el caso concreto sea «patrones a 45°» viene de #2754 y no lo re-verifiqué. https://erikdemaine.org/papers/SimpleFolds_JIP/
- Demaine-Devadoss-Mitchell-O'Rourke 2004 (todo estado well-behaved es alcanzable sin cruce, enrollando el papel): leído en #2754, NO re-verificado hoy.

---

## 4. Estado de las 3 propuestas de #2781 y de lo diferido

| Ítem | Estado en staging | Evidencia |
|---|---|---|
| 1. `LocalFlatFold` entre los culpables de `Unsatisfiable` | **HECHO** | commit `4487835`; `figure-protocol/src/run.rs:211-228` (también para `Pinch`); `figure-protocol/tests/culpables_test.rs` |
| 2. Validar abanicos en vértices de BORDE | **A MEDIAS** | El predicado existe (`engine/src/flat_fold.rs:299` `border_assignment_foldable`, de `45ec952`), pero solo lo usa la asignación automática (`engine/src/assignment/table.rs:430`). El diagnóstico sigue saltándose el borde: `flat_fold.rs:424-427` («Los vértices de borde se ignoran SIEMPRE»). El v3 de Hu Tao sigue sin señalarse ni en el overlay ni entre los culpables |
| 3. Nombres cruzados de proyectos (hutao↔dragón) | **NO HECHO** | No hay ningún commit que lo toque; la causa sigue sin investigar |
| QA: etiqueta «etapa ›» de los tramos aproximados al 82 % | No investigado (UX) | `client/src/track_stages.rs` (`StageMark::label`, `approximate`) |
| QA: 3D sin papel tras fallar el rígido | Hipótesis F1 (veto Möller del rígido ⇒ rechazo y no se entra al visor) u otro `BuildComputation::Failed`. **Hay que reproducirlo** | `validate.rs:280-289`, `build_task.rs:136-167`, `editor_ui.rs:2230-2246` |
| QA: el afinado NEB no corre en el dragón | **Por diseño**: el ancla es la reconstrucción BFS a ±π del CP sin capas (`physics.rs:2056-2070`), que no es isométrica en un patrón sin figura. Con figura, la que gobierna es la pista, no el NEB. Lo útil no es «arreglar el afinado» sino que el dragón asignado tenga FIGURA y PISTA | — |
| W3: rebanadas del SAT de 31-97 ms | Es del SAT de ASIGNACIÓN M/V (fluidez de la UI), no del camino 3D. Solo pesaría aquí si la cadena de hitos llegara a la escala de Hu Tao (un `FlatLayerJob` por candidato, hasta 256 por grupo); está sin medir | `openspec/changes/interpretar-y-asignar-pliegues/verify-report.md:88` |

---

## 5. Recomendación y hoja de ruta

**Recomendación**: no reescribir el motor del camino 3D. Primero **D (desacoplar)** y una **medición de punta a punta** del corpus complejo. Después **A+** o **E** según lo que diga la medición y el inventario del usuario.

### Fase 0: inventario (sin código, depende del usuario)
Respuestas a la sección 6 y, por cada patrón, una captura o descripción de lo que se ve (la barra, el panel «Plegado», el aviso).

### Fase 1: primer cambio pequeño y valioso: «el 3D siempre llega al camino certificado» (D)
- El visor 3D se abre aunque la validación rígida vete por traspaso intermedio o falle. La figura y la pista arrancan siempre que el patrón planarice.
- `bar_hinge_solve` deja de bloquear el camino crítico en patrones grandes (por umbral de tamaño o en paralelo).
- Conectar `border_assignment_foldable` al diagnóstico (`vertex_flat_foldable_kind`), lo que cierra la propuesta 2 de #2781: los vértices de borde se señalan en el overlay y entre los culpables.
- TDD: RED en `client` (`compute_build` + `editor_build_finish`: trayectoria rígida con traspaso ⇒ visor + `drive_once` arranca) y en `engine` (abanico de borde sintético con 3 montañas ⇒ violación de borde; el v3 de Hu Tao como fixture local `#[ignore]`). Mutantes: restaurar el veto, saltarse el borde.

### Fase 2: línea base medida (arnés, `#[ignore]`)
`stage_coverage_test` ampliado con el dragón asignado (aceptar ajuste y grises, luego `InterpretJob`), Hu Tao (con v499 arreglado), GM16 y Bookman. Métricas:
- veredicto de la figura;
- hitos y tipos de operación;
- % de la barra aproximado;
- estirado p99;
- fotogramas con traspaso;
- coste.

Fijar los criterios antes de medir (preferencia del usuario).

### Fase 3: reducir el colapso (A+ o E, según la fase 2)
- Si dominan los modelos «de diagrama»: maniobras ORIZU (squash, pétalo, oreja de conejo) en `flat_milestones`.
- Si dominan los box pleating: el calendario por profundidad de capa (E).
- Criterio: menos % aproximado, sin empeorar las 26/28 de la cobertura.

### Largo plazo
- Invertidos multicapa con un pliegue transitorio en la raíz (L2 de #2754).
- Exportar los hitos como DIAGRAMAS paso a paso: subproducto natural de A+ y propuesta de valor de ORIZU.
- Contacto real solo si todo lo anterior se queda corto.

---

## 6. Preguntas para el usuario (decisiones e inventario)

1. **Inventario**: en el dragón, Hu Tao, GM16 y Bookman, ¿qué ves EXACTAMENTE?
   - (a) no se abre el 3D o sale sin papel;
   - (b) se abre pero el panel dice que no hay figura (y qué culpables);
   - (c) la barra se mueve pero el papel choca, se atraviesa o se para;
   - (d) la barra llega con un tramo marcado «aproximado» que se ve falso;
   - (e) tarda demasiado (¿cuánto?).
2. ¿Pruebas el dragón **después** de «Aceptar todo» + «Calcular» (asignación automática) o con la M/V del PDF? ¿Y Hu Tao con el v499 corregido?
3. **Contrato de validez (D)**: ¿aceptas que una trayectoria rígida con traspaso intermedio deje de vetar el 3D cuando existe figura certificada, coherente con tu regla del 2026-11-13? ¿O prefieres que el rígido siga vetando y solo se abra el visor para la pista?
4. **Movimiento falso**: un tramo aproximado que estira el 30 % ¿es aceptable si está marcado, o prefieres invertir en A+/E para reducirlo?
5. **Alcance**: ¿priorizas los modelos de diagrama (bases tradicionales, A+) o los box pleating (GM16, Bookman, Hu Tao: E)?
6. **Coste**: ¿cuál es el tiempo máximo aceptable para que la barra esté lista con un patrón de unos 500 pliegues (con caché de disco después)?
7. ¿Investigamos ya los nombres cruzados de proyectos (propuesta 3 de #2781), o va fuera de este cambio?
8. ¿Te interesa a medio plazo exportar diagramas paso a paso a partir de los hitos?

## Riesgos
- D toca el contrato de validez (ADR-0001/0009) y la interacción 3D que depende del modelo rígido (selección y arrastre).
- La cadena de hitos y sus candidatos (un SAT por candidato) puede no escalar a Hu Tao y el dragón: sin medir.
- A+ es caro y el problema general es NP-difícil. En box pleating real puede no haber descomposición, como ya se midió en GM16.
- La física XPBD no es portable entre plataformas: los tests deben usar tolerancias medidas, no huellas bit a bit.
- El traspaso oculto (sin rojo) puede dar una impresión falsa de calidad. Hay que medirlo siempre en los arneses.

## ¿Lista para la propuesta?
Sí, con condiciones: la propuesta debe limitarse a la Fase 1 (D + borde) más el arnés de la Fase 2, y el usuario debe responder antes las preguntas 1-3. Las fases 3 y siguientes, como cambios aparte, gateados por la medición.
