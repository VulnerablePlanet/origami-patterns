# Propuesta: secuencia de plegado 3D para patrones complejos

## Intención

Con patrones complejos, el camino 3D falla en tres puntos (QA del 2026-12-10, engram #3106):
- El afinado NEB gasta minutos y nunca termina. Se congela cuando manda la pista.
- Hu Tao congela la pestaña web unos 200 s y no se puede cancelar.
- Las etapas aproximadas estiran entre el 30 y el 41 %. En Bookman son las 6 etapas; en el dragón, las 3. El usuario **no** acepta esto (#3093).

La prioridad son los patrones complejos de TODAS las familias, medidos sobre un corpus que irá creciendo.

## Alcance

### Dentro, por fases (cada fase se puede entregar sola)
- **Fase 1, entrega pequeña**:
  - (a) El afinado arranca **solo si aporta**: no arranca si la pista va a gobernar (`figure.drives`), ni si su estimación supera el tope (≈1–2 min); en ese caso se muestra un aviso. Si se pausa para siempre, libera su trabajo. Se conserva la ganancia del waterbomb (12,95 % → 0,00 %).
  - (b) El trabajo 3D pesado no congela la UI y se puede cancelar, también en la web.
  - (c) Los defectos de BORDE, abanicos y tiras, entran en el diagnóstico y entre los culpables.
- **Fase 2, banco de medición** (`#[ignore]`):
  - Corpus: dragón asignado, Hu Tao, GM16, Bookman y los checkerboards que aporte el usuario.
  - Métricas: % de la barra aproximado, estirado p99, fotogramas con traspaso y tiempo.
  - Los criterios se fijan y se commitean **ANTES** de medir.
- **Fase 3, reducir las etapas aproximadas**. El enfoque lo eligen los datos de la fase 2:
  - colapso con calendario por profundidad de capa (box pleating), y/o
  - maniobras ORIZU que faltan (squash, pétalo, oreja de conejo) en `flat_milestones`.

### Fuera
- Desacoplar el veto rígido (F1): no se observó (los 4 patrones abrieron el 3D). Queda como riesgo.
- Contacto real IPC (refutado 3 veces), exportar diagramas y el «Aceptar todo» de propuestas.

## Capacidades (contrato para sdd-spec)

### Nuevas
- `fold-refinement`: cuándo arranca, se avisa, se pausa y se libera el afinado NEB.
- `fold-3d-responsiveness`: trabajo 3D pesado sin congelar la UI y cancelable en escritorio y web.
- `fold-sequence-bench`: corpus, métricas y criterios previos del banco.
- `fold-sequence-stages`: umbral de etapas aproximadas y no regresión de la cobertura (26/28).

### Modificadas
- `mv-auto-assignment`: en «informe honesto y localizable», los defectos de borde (abanicos y tiras) se señalan.

## Enfoque

`engine` expone la estimación de coste y la liberación del afinado; `client` solo decide la política. El congelamiento web es, como hipótesis, `compute_build` en `AsyncComputeTaskPool`, que en wasm corre en el hilo principal (la figura ya va en un worker); se confirma en design. El cliente no reimplementa matemática de plegado.

## Áreas afectadas

| Crate | Impacto |
|---|---|
| `engine` | `physics.rs` (estimación y liberación del afinado), `flat_fold.rs:424` (borde); fase 3: `flat_milestones.rs`, `fold_track/{staged,approx}.rs` |
| `figure-protocol` | `run.rs` (culpables de borde), `tests/stage_coverage_test.rs` (banco) |
| `client` | `app.rs:1617/1677`, `ui.rs:242`, `build_task.rs`, `final_figure*.rs` |
| `editor-core`, `formats`, `data`, `persistence`, `ai-service` | Sin cambios |

## Riesgos

| Riesgo | Prob. | Mitigación |
|---|---|---|
| Estimación del afinado imprecisa | Media | Medirla contra el waterbomb y Hu Tao |
| Box pleating sin descomposición (GM16: 0 candidatos) | Alta | La fase 3 se gatea por el banco; el aproximado sigue de respaldo |
| XPBD no portable entre plataformas | Alta | Tolerancias medidas, no huellas |
| El traspaso oculto parece calidad | Media | El banco lo mide siempre |
| F1 reaparece en el corpus | Baja | El banco lo detecta y se reabre |

## Reversión

Un commit por tarea y un PR por fase:
- Fase 1: revertir sus commits devuelve el afinado de siempre y la ejecución actual.
- Fase 2: solo añade tests `#[ignore]`.
- Fase 3: es aditiva; el tramo aproximado sigue de respaldo, así que revertirla no deja la barra sin llegar al 100 %.

## Decisiones pendientes (valor recomendado)

1. Tiempo máximo para unos 500 pliegues: **≤2 min la primera vez**, inmediato con la caché de disco.
2. Nombres cruzados de proyectos: **fuera** (es de `project-store`).
3. Exportar diagramas paso a paso: **fuera**, pero los hitos se diseñan para poder exportarse.
4. ¿El veto rígido pasa a ser aviso cuando hay figura? **No por ahora**; se reabre si el banco lo encuentra.

## Criterios de éxito

- [ ] El afinado no arranca con la pista al mando ni por encima del tope (con aviso); al pausarse para siempre libera su memoria. El waterbomb sigue en 0,00 %.
- [ ] Con Hu Tao en la web, la UI responde y «Cancelar» funciona durante el cálculo.
- [ ] Las 4 tiras de borde rotas de Hu Tao aparecen entre los culpables. (Corregido en design: el v3 pliega; el defecto del borde son las tiras.)
- [ ] Hay un banco reproducible, con criterios commiteados antes de la primera medición.
- [ ] Baja el % aproximado y el estirado p99 del corpus, sin regresión en la cobertura 26/28.
