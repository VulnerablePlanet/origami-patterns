# ADR-0007 — Simulación física del papel: modelo Barra-Bisagra Compliant Proyectado

- **Estado:** aceptada (Fase 8, 2026-07-23). Implementación por hitos EN CURSO.
- **Contexto:** tras cerrar el editor (Fases 6–7), el siguiente frente geométrico
  es la simulación física del papel real — el territorio de Freeform Origami
  (Tachi) y del Origami Simulator (Ghassaei): desarrollabilidad, energía de
  flexión, elasticidad limitada y autocolisión CONTINUA. El motor ya tiene un
  solver rígido barra-bisagra 1-GDL (`bar_hinge_solve` con cierre de lazos), un
  proyector al espacio factible (`project_to_valid_configuration`) y detección de
  colisión triángulo-triángulo ESTÁTICA (Möller 1997). La decisión es qué modelo
  físico adoptar SIN tirar esa base y respetando el presupuesto de un navegador
  (`wasm32`, monohilo, sin GPU-compute libre). Investigación de respaldo:
  `research/Informe técnico Motor de simulación física de origami en Rust.md`.

## Decisiones

1. **Modelo = Barra-Bisagra Compliant Proyectado.** Se usa el modelo barra-bisagra
   (MERLIN, Filipov et al. 2017) como ESQUELETO — barras que acoplan masa y
   longitud (estiramiento/cortante), bisagras de panel (flexión intra-panel) y
   bisagras de pliegue (giro entre paneles) — porque es el único que reutiliza la
   cinemática y el jacobiano de `bar_hinge_solve` que ya existen. Se le añade
   energía de flexión diédrica discreta (Discrete Shells, Grinspun 2003) y
   compliance pequeña. Descartados como base: Discrete Shells puro (Newton global,
   pesado para WASM), Projective Dynamics (prefactor que no se amortiza con la
   topología cambiante del plegado) — ambos quedan como exploración futura, no
   como cimiento.
2. **Dos modos de integración.** Interactivo = **XPBD small-steps** (Macklin 2016
   + 2019): predicción explícita + n subpasos cortos con 1 iteración de
   constraints cada uno + proyección, sin solve global — estable en WASM y
   alineado con el solver de constraints existente. Certificado/cuasi-estático =
   implícito reutilizando el jacobiano bar-hinge para Newton. La compliance por
   constraint controla la rigidez sin reajustar el solver global.
3. **Desarrollabilidad por MÉTRICA, no por defecto angular.** La fuerza principal
   que mantiene la isometría (K=0) son las barras de panel casi inextensibles. El
   defecto angular `max|2π−Σα|` por vértice interior se usa SOLO como CERTIFICADO
   y criterio de convergencia. Motivo (Stein et al. 2018): minimizar únicamente el
   defecto angular produce superficies "aplanables pero arrugadas", no físicas.
4. **Colisión continua por inclusión.** Broad-phase = BVH de AABB BARRIDO (unión
   de la caja en t=0 y t=1, inflada por ε). Narrow-phase = **Tight-Inclusion**
   (Wang et al. 2021) para vértice-cara y arista-arista, con ACCD (Li et al. 2021)
   como avance conservativo rápido opcional. Se tolera algún falso positivo
   (resolución extra), NUNCA un falso negativo (penetración no detectada). El
   Möller estático se reutiliza como oráculo del estado final, no para detectar el
   impacto en movimiento.
5. **Nombres = contrato, límites en el tipo** (doctrina heredada de Fase 5). Al
   agotar el presupuesto de subdivisiones la CCD devuelve `CcdIndeterminate`,
   jamás `Safe` — igual que `local_flat_foldability_check` no es
   `flat_fold_check`. El arrastre NUNCA mueve un vértice libremente: se proyecta
   al espacio factible y se protege con CCD (principio 3, intacto).

## Justificación

- Reutilización sobre reinvención: la investigación estima 20–50 semanas-persona;
  reaprovechar topología, jacobiano, proyector y Möller (60–90% en las piezas
  geométricas) es lo que hace el programa viable. Lo genuinamente nuevo —energías
  y sus gradientes, integrador XPBD, BVH barrido, Tight-Inclusion— se ataca por
  HITOS con walking skeleton (Hito A = papel elástico sin colisión) para no morir
  en el monolito.
- Certificación en el estilo del proyecto: cada pieza tiene un oráculo
  INDEPENDIENTE — gradientes vs diferencias finitas, conservación de momento,
  límite rígido (compliance→0 converge a `bar_hinge_solve`), benchmark
  adversarial de CCD con 0 falsos negativos, y estado final sin penetración por
  Möller. Ningún integrador promete conservación perfecta de energía; se certifica
  lo que SÍ se sostiene (momento lineal, energía no creciente, convergencia).

## Consecuencias

- Módulo nuevo `engine::physics` (puro, Rust/nalgebra, `wasm32`), con adaptador
  fino en `client` (modo «Simular física» junto al «Simular en 3D» rígido).
- La CCD es la pieza más cara y riesgosa (Tight-Inclusion en Rust puro con
  aritmética robusta y determinista); va en el Hito C, deliberadamente después del
  papel elástico y la certificación rígida.
- Límites declarados de la v1: sin fricción en la respuesta de contacto; los modos
  interactivo y certificado disipan (no hay integrador simpléctico exacto); el
  presupuesto de navegador puede devolver estados «bounded» con aviso en el modo
  interactivo (el modo certificado itera hasta el final o reporta indeterminación).

## Hallazgos de implementación (Fase 8, cazados por los tests)

- **8.1 — el signo del gradiente diédrico.** El gradiente del ápice es NEGATIVO
  en nuestra convención de θ (mover el ápice a lo largo de +n̂ DISMINUYE el ángulo,
  verificado analíticamente con `atan2(1, δ)`). Lo cazaron las diferencias finitas:
  el gradiente combinado se desviaba justo el doble de la contribución de la
  bisagra. Sin el oráculo independiente, el signo invertido habría pasado
  desapercibido.
- **8.4 — la compliance NO cambia el equilibrio sin carga.** Con objetivos de
  pliegue rígidamente compatibles y sin fuerza externa, todas las constraints
  alcanzan `C=0` por igual: el equilibrio cuasi-estático es INDEPENDIENTE de la
  compliance, y el límite rígido reproduce `bar_hinge_solve` a cualquier rigidez.
  La compliance solo decide el compromiso bajo CARGA o con constraints
  incompatibles. El «compliance → 0 converge» del plan es, en este régimen, el
  caso general.
- **8.5 — el Zenón del avance conservativo.** El paso aditivo `(d−gap)/l` se hace
  infinitesimal cerca del contacto y agota el presupuesto (falso `Indeterminate`).
  La corrección (Li et al.) es el paso GEOMÉTRICO `(1−s)·d/l`: cierra una fracción
  fija por iteración, converge en pasos logarítmicos y conserva la garantía (la
  distancia se mantiene ≥ `s·d > 0` en cada tramo).
- **8.7 — la sesión es pura, Bevy solo adapta.** El bucle completo
  (`PhysicsSession`) vive en `engine::physics`, headless-testable; el cliente solo
  mantiene el recurso, avanza un `step` por frame y vuelca `positions()` en la
  malla reusando `build_mesh_buffers` y la triangulación de la malla de colisión.
- **Puerta wasm:** verificar la compilación a `wasm32` es un `cargo build`
  (fuera del `cargo test`); el código añadido es Rust puro sin dependencias de
  plataforma (nalgebra, ya en el árbol wasm del engine), así que el riesgo es
  bajo, pero la verificación queda para CI.
- **Rendimiento del broad-phase (8.8):** se reemplazó el todos-contra-todos O(n²)
  por un **BVH** de AABB barrido (median-split determinista; la query filtra cada
  hoja por su AABB individual). Certificado por EQUIVALENCIA: `broad_phase_candidates`
  devuelve EXACTAMENTE los mismos pares que la fuerza bruta (test-oráculo con el
  Miura barriendo de plano a plegado) — acelera O(n²)→~O(n log n) sin cambiar el
  resultado.
