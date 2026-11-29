# Plan de implementación — origami-patterns

Plataforma de generación de crease patterns rígidamente plegables asistida por
IA, con alcance estrictamente acotado: aproximar UNA forma 3D simple
predefinida (domo o puente de baja complejidad poligonal). NO es diseño
inverso genérico (forma arbitraria → CP): eso es investigación abierta.

## Principios no negociables
1. Todo CP generado se valida contra restricciones matemáticas duras
   (Kawasaki, Maekawa según ADR-0001, rigid-foldability barra-bisagra con
   cierre de lazos, Möller 1997) ANTES de mostrarse al usuario.
2. La validación es código propio en Rust (`/engine`); sin binarios externos
   (Freeform Origami / Rigid Origami Simulator solo como referencia conceptual).
3. El arrastre de mouse NUNCA mueve un vértice libremente en 3D: todo
   movimiento se proyecta al subespacio de configuraciones válidas
   (constraint-based dragging, `project_to_valid_configuration`).
4. Definición de HECHO por fase: tests automatizados que demuestren las
   garantías matemáticas, no solo que "compila y se ve bien". El CI
   (`.github/workflows/ci.yml`) es la puerta de verificación.
5. Solo origami de panel delgado (dominio público); evitar mecanismos de
   plegado grueso tipo Hoberman (US4,981,732).

## Estructura del repo
- `/engine` — crate Rust: geometría, barra-bisagra, Kawasaki/Maekawa, Möller,
  cierre de lazos, proyección constraint-based.
- `/client` — crate Rust/Bevy → WASM (wgpu): visualización, edición, simulación
  visual. La validación física se ejecuta localmente vía `/engine`.
- `/ai-service` — generación (Candle si es viable; si no, Python/FastAPI +
  PyTorch), entrenamiento offline + endpoint de inferencia HTTP.
- `/data` — generador de dataset sintético (grammar-based) + scripts VAE.
- `/db` — esquema PostgreSQL (shapes, crease_patterns, generation_sessions).
- `/docs` — formato de CP (cp-format.md), ADRs, este plan.

## Fase 0 — Fundaciones (COMPLETADA) → issue #1
- [x] 0.1 Esqueleto del workspace, tipos núcleo (`cp.rs`), firmas stub de los
      validadores, fixtures (Miura 3x3, vértice único, negativos) y contrato
      de tests `#[ignore]`.
- [x] 0.2 `kawasaki_check` — [x] 0.3 `maekawa_check` — [x] 0.4 `moller_intersect`
- [x] 0.5 `bar_hinge_solve` — [x] 0.6 refinar fixture Miura con relación analítica
      (derivación en `docs/analytic-degree4.md`)
- [x] 0.7 `validate_crease_pattern` — [x] 0.8 property tests (proptest)

DoD CUMPLIDO: 45 tests de `engine/tests/` en verde sin `#[ignore]` de Fase 0
(los 5 `#[ignore]` de `projection_test.rs` pertenecen a la precondición 2.0);
job `engine:contrato-pendiente` eliminado del CI. Incluye dos defectos reales
cazados por los propios tests: signo del diédrico por lado de cara en la
reconstrucción BFS, y BUG-001 (selección de rama con kernel contaminado,
corregido proyectando la semilla a la variedad de restricciones).

## Fase 1 — Gramática generativa + dataset sintético + VAE (COMPLETADA) → issue #2
Gramática "principle of three units" documentada ANTES de generar; dataset de
CPs 1-GDL; VAE sobre el dataset; métrica: % de decodificaciones que pasan
Fase 0 sin post-procesado. Candidatos inválidos también se persisten (dataset
futuro). Inspiración de action-masking de RoriEnv reimplementada en Rust,
nunca como dependencia Python en el hot path.

- [x] 1.1 Gramática documentada (`docs/grammar-three-units.md`): vector de
      parámetros de dimensión FIJA 8 normalizado a `[0,1]`, decodificación
      total (todo punto del cubo unidad produce un CP bien formado).
- [x] 1.2 Crate `/data`: `expand` determinista params→CP, generador CLI,
      fixture `dataset_seed42_n200.jsonl` (86.5 % válidas; piso DoD 70 %).
- [x] 1.3 Crate `/ai-service`: VAE MLP en Candle 0.9.2 (CPU Windows, sin
      fallback Python), entrenamiento + muestreo + safetensors.
- [x] 1.4 Métrica end-to-end (`data --bin evaluate`): con dataset seed 42
      n=1000 (85.5 % válidas) y β=0.01, **200/200 = 100 %** de las
      decodificaciones del prior pasan Fase 0 sin post-procesado, con
      diversidad real (5 grillas, sd(rho_drive)=0.19, signo 50/50). Con
      β=0.05 la métrica cae al 65 % (colapso posterior cerca de β≈0.1).

DoD CUMPLIDO: pipeline reproducible documentado en `data/README.md`;
hallazgo clave: `bar_hinge_solve` solo certifica 1-GDL en tiras (fila o
columna interior única) — las mallas densas son el residuo inválido del
dataset y el VAE aprende a evitarlas (ver `docs/grammar-three-units.md` §6.3).

## Fase 2 — Cliente Bevy/WASM + interacción 3D constraint-based (COMPLETADA) → issue #3
Adenda de interacción mapeada como tareas 2.0–2.8 en el issue:
- [x] 2.0 (PRECONDICIÓN) `project_to_valid_configuration` en `/engine`, validada
      con `engine/tests/projection_test.rs` ANTES de cualquier gizmo/UI.
      Gauge de Kabsch + marcha predictor-corrector (holonomía π espuria).
- [x] 2.1 Cámara estándar de industria: orbit (botón medio / Alt+izq), pan
      (Shift+medio), zoom-to-cursor, frame selection; presets Blender/Maya/CAD.
- [x] 2.2 Picking con hover highlight; multiselección Shift+click.
- [x] 2.3 Gizmo de rotación restringido al eje de la bisagra (nunca gizmo
      libre): lookup inverso sobre la trayectoria 1-GDL de `bar_hinge_solve`.
- [x] 2.4 Drag por mínimos cuadrados sobre el Jacobiano + slider de % de
      plegado; posición fraccional con procedencia y snap al gate 1e-9.
- [x] 2.5 Feedback Möller en tiempo real: resaltado + frenado suave.
- [x] 2.6 Vista dual 2D/3D con transición interpolada sin perder estado (la
      transición solo produce posiciones de render; `FoldState` no participa).
- [x] 2.7 Undo/redo sobre `FoldState`, nunca sobre transforms de Bevy
      (snapshots con procedencia, granularidad de gesto, límite 100).
- [x] 2.8 Integración con ai-service (validación local obligatoria): fixture
      de 24 candidatos del VAE (pipeline reproducible de Fase 1.4) re-validados
      TODOS localmente con `validate_crease_pattern` en el arranque — el flag
      `valid` del archivo se ignora; ciclado PageUp/PageDown = documento nuevo.
      Endpoint HTTP de inferencia diferido a Fase 3.

DoD CUMPLIDO: 136 tests del workspace en verde (`cargo test --workspace`),
clippy `-D warnings` limpio. Cliente con módulos puros headless-testables
(sistemas Bevy como adaptadores delgados); el estado de verdad es
`FoldState` + posición fraccional de la trayectoria, nunca transforms.
Pendiente conocido para Fase 3: exponer `engine::loop_residual(cp, state)`
para asserts directos de clientes (hoy se certifica indirectamente vía el
gate de `project_to_valid_configuration`).

## Fase 3 — MVP web deployable (COMPLETADA) → issue #4
Selección de domo/puente predefinidos → CP validado + animación de plegado;
mesh custom después. Deploy: WASM estático + ai-service + PostgreSQL.
- [x] 3.0 (REFACTOR) `engine::loop_residual(cp, state) -> f64` público: extrae el
      residuo de cierre de lazos que ya usaba `project_to_valid_configuration`
      para que los clientes CERTIFIQUEN un `FoldState` directamente (pendiente
      conocido de Fase 2). Invariante testeado: coincide con el gate
      `InvalidStartState` del proyector.
- [x] 3.1 Esquema PostgreSQL en `/db` (shapes, crease_patterns,
      generation_sessions): migraciones up/down + seed idempotente. CHECK de
      dominio (`session_requires_vae`, params JSONB longitud 8, cp con
      vertices/creases/faces). Verificado contra PostgreSQL 18 real.
- [x] 3.2 Endpoint HTTP de inferencia en `/ai-service` (axum): `GET /health`,
      `POST /infer` → vectores de params del VAE. UNTRUSTED por diseño: devuelve
      SOLO params, NO expande ni valida (sin dependencia de `engine`/`data`); la
      frontera de confianza vive en el cliente. Trait `ParamSampler` inyectable
      → tests headless con `tower::oneshot`.
- [x] 3.3 Selección domo/puente en `/client`: vectores de la gramática CURADOS
      y DERIVADOS empíricamente (huella plegada medida — puente alargado x/y≈2.9,
      domo compacto x/y≈1.1, ambos validados y con `loop_residual ≤ 1e-9`) +
      animación de plegado (`fold_animation.rs`, máquina pura estilo 2.6, produce
      solo la fracción; extremos bit-exactos). HONESTO: formas Miura curadas, no
      aproximación de superficie (diseño inverso genérico fuera de alcance).
- [x] 3.4 Empaquetado WASM del cliente: `client` compila a
      `wasm32-unknown-unknown` (features de Bevy por target — `webgl2` en wasm
      sin `multi_threaded`; `getrandom` js) sin regresión nativa; `index.html` +
      `Trunk.toml` para deploy estático.

DoD CUMPLIDO: `cargo test --workspace` en verde (~156 tests), clippy
`-D warnings` limpio, y `cargo build --target wasm32-unknown-unknown -p client`
compila. CI ampliado con `client:wasm-build` (puerta de compatibilidad WASM) y
`db:migrate` (migraciones contra `postgres:16`). Descubrimiento reafirmado en
código real: las mallas 2-D densas (≥3×3 interiores) fallan `rigid_foldability`
sistemáticamente; por eso ambos presets son tiras o la grilla mínima 2×2.
Pendiente (no bloqueante) para deploy real: validar el bundle de `trunk`
end-to-end (la compilación WASM sí está verificada; `trunk` no está en el
entorno de desarrollo).

- [x] 3.5 Integración EN VIVO cliente WASM ↔ ai-service: el cliente llama
      `POST /infer` (tecla `G`), re-valida LOCALMENTE cada candidato del VAE
      contra el engine (misma frontera de confianza que 2.8, ahora sobre red:
      un params que expande a un CP inválido se descarta aunque venga del
      endpoint) y muestra el resultado reutilizando el camino de documento-nuevo.
      Fetch cross-platform con `ehttp` (nativo + WASM); resultado async→ECS vía
      canal `mpsc` (único system consumidor). CORS permisivo (`tower-http`) en el
      `/infer` para el fetch cross-origin del navegador. Cierra el lazo del MVP
      (IA genera → validación dura local → visualización). 88 tests de `client`
      + 7 de `ai-service` en verde; `cargo build --target wasm32 -p client`
      compila con `ehttp`. `INFERENCE_ENDPOINT` es constante fija (deploy real:
      mismo-origen o URL inyectada). PostgreSQL sigue sin conectarse (persistir
      sesiones/candidatos queda como siguiente eje de integración).

- [x] 3.6 Persistencia PostgreSQL conectada (crate `/persistence`): tras cada
      `POST /infer`, el servidor registra la corrida (`generation_sessions`) y
      TODOS sus candidatos expandidos+validados (`crease_patterns`, válidos e
      inválidos — dataset futuro, Fase 1) como efecto secundario best-effort
      (`tokio::spawn`): un fallo de BD NUNCA bloquea ni altera la respuesta de
      `/infer`, cuyo contrato de red no cambia (solo params crudos; el cliente
      sigue re-validando localmente). Trait `CandidateRecorder` inyectable:
      `NoopRecorder` en tests y sin `DATABASE_URL`; `PgRecorder` (sqlx, queries
      en runtime — el build no necesita BD) si `DATABASE_URL`/`--database-url`.
      3 tests de integración contra PostgreSQL real (BD efímera + migración de
      producción; saltan en verde sin `DATABASE_URL`), verificados contra
      PostgreSQL 18.4; job `persistence:test` en CI (service `postgres:16`).
      Cierres menores de 3.4/3.5: `ORIGAMI_INFERENCE_ENDPOINT` configurable en
      build (`option_env!`) y bundle de `trunk build` validado end-to-end
      (genera `dist/` con wasm + glue de wasm-bindgen; `/client/dist/` al
      .gitignore).

## Fase 5 — Motor de origami computacional (COMPLETADA)
Petición del usuario: un motor de origami computacional "de nivel de
investigación" con las capacidades de TreeMaker, Origamizer, ORIPA y Freeform
Origami — tree theory, circle packing, universal molecule, box pleating,
straight skeleton, mesh parameterization, optimización no lineal,
flat-foldability, layer ordering, rigid origami, simulación física,
colisiones, diseño inverso, IA (GNN/RL/transformers/diffusion) — con la IA
COMPLEMENTANDO los algoritmos geométricos, nunca sustituyéndolos.

### Triaje honesto (leer antes de tocar nada)
Esa lista no es un backlog: es el temario de un campo entero. TreeMaker le
costó a Robert Lang más de una década; Origamizer es la tesis de Tomohiro
Tachi y su universalidad no se demostró (con Demaine) hasta 2017. Prometer
"todo implementado" sería mentir. Lo que SÍ es serio es esto: la lista tiene
un ORDEN DE DEPENDENCIAS, y este repo ya tiene construida más base de la que
parece. El plan de abajo respeta ese orden y etiqueta cada pieza con su coste
real.

**Lo que la petición ya daba por hacer (y está hecho):**
- *"La IA complementa, nunca sustituye"* — es el PRINCIPIO 1 de este plan
  desde la Fase 0, y ya es código: el ai-service propone vectores, el engine
  valida, y nada llega a pantalla sin veredicto (`validate_crease_pattern`).
- *"Papel como grafo geométrico: vértices = intersecciones, aristas =
  pliegues, caras = regiones, atributos = tipo/ángulo/estado"* — es `cp.rs`
  (`Vertex`/`Crease`/`Face`, `CreaseAssignment`, `target_fold_angle` con
  signo) desde la Fase 0, y `engine::planar` (4.0) ya construye ese grafo
  desde trazos crudos (partición en intersecciones, caras por semiaristas).
- *"Separa geometría / física / optimización / IA / renderizado / editor con
  APIs independientes"* — es la estructura de crates del workspace
  (`/engine`, `/ai-service`, `/data`, `/client`, `/persistence`), y dentro de
  `/client` la regla módulo-puro + adaptador-Bevy fino.
- Colisiones (Möller 1997), rigid origami 1-GDL (barra-bisagra con cierre de
  lazos), Kawasaki/Maekawa por vértice, y arrastre proyectado al subespacio
  válido: Fases 0–2.

**Los muros teóricos (no son pereza, son teoremas):**
- Decidir flat-foldability GLOBAL de un crease pattern es NP-hard, y asignar
  montaña/valle para que sea plano-plegable también (Bern & Hayes, SODA'96 —
  el mismo trabajo refutó la conjetura de Hull de que bastaba Kawasaki +
  bipartición). Layer ordering hereda esa dureza.
- Decidir rigid foldability es NP-hard (Akitaya, Demaine, Horiyama, Hull, Ku,
  Tachi, JoCG 2020), incluso partiendo de plano y sin autointersección.
- Consecuencia de diseño, NO negociable: cualquier módulo que "resuelva" algo
  de esto es **exacto en instancias pequeñas o heurístico con el límite
  declarado en el tipo**. Nada se llamará `is_valid` si solo es
  `local_checks_pass` (la lección de 4.2). Un motor que promete certificar lo
  incertificable es peor que no tenerlo.

**Por qué la geometría va ANTES que la IA (y la habilita):**
La recompensa multiobjetivo del RL que pide el usuario —plegabilidad,
colisiones, tensión, simetría, eficiencia del papel— ES un conjunto de
funciones del engine. Sin ellas no hay reward, ni dataset, ni validador: el
VAE de la Fase 1 se entrena hoy con 1000 muestras de una gramática sintética
porque no hay nada mejor que generar. Construir el motor geométrico no retrasa
la IA: es literalmente construir su función de recompensa y su generador de
datos. Y el camino imagen → CP correcto es el de TreeMaker: imagen → árbol
(stick figure) → empaquetado → molécula → CP. El único eslabón donde la IA
aporta de verdad hoy es inferir el ÁRBOL (percepción); del árbol al CP es
matemática determinista y verificable. Por eso 5.3–5.5 van antes que la IA
avanzada: primero el camino determinista, después la IA que propone su
entrada.

- [x] 5.0 Herramienta MANO: el arrastre con botón izquierdo mueve el modelo 3D
      en todas las direcciones (tecla `P` o botón "Mano: mover"), con cursor
      en manita abierta/cerrada. Existe porque el pan de los tres presets
      exige botón central (o Alt+Shift+LMB): en un trackpad era inalcanzable.
      HECHO (117 tests de client, 3 nuevos): contrato en `input_map` con UNA
      definición — la mano NUNCA pisa un gesto del preset (solo reclama el
      arrastre izquierdo que el preset deja libre) y la selección cede el
      botón mientras está activa (un gesto, una acción). Dos de los tests
      barren las 64 combinaciones de puntero × 3 presets. Reutiliza
      `OrbitState::pan`: cero geometría nueva.
- [x] 5.1 `engine::flat_fold` — teoría local COMPLETA de un vértice:
      Big-Little-Big (Hull) + algoritmo de crimp recursivo para decidir y
      CONTAR las asignaciones M/V plano-plegables de un vértice.
      HECHO (99 tests en engine, 25 nuevos; +2 en client al enchufarlo).
      El check por CP se llama `local_flat_foldability_check`, NO
      `flat_fold_check`: su `Ok(())` certifica que cada vértice pliega plano
      POR SEPARADO, que es estrictamente más débil que "el patrón pliega
      plano" (NP-hard, Bern & Hayes). El nombre es load-bearing.
      `count_flat_foldable_assignments` devuelve `Result` con tope de grado
      (enumera 2^d: sin tope, un grado grande CUELGA el proceso, y colgarse
      no es "nunca panic"). Hallazgo que cambió el diseño: el vértice Miura
      `[β, β, π−β, π−β]` NO tiene ningún mínimo estricto → el BLB clásico es
      VACÍO en el vértice canónico del proyecto; el caso de ángulos iguales
      no es un borde, es EL caso, y exige mínimos no estrictos + BLB
      generalizado. Dos expectativas tumbadas por los tests: el Miura tiene 6
      asignaciones plano-plegables (no 4; progresión genérico 4 → Miura 6 →
      equiángulo 8: más simetría = menos mínimos estrictos = menos ataduras
      del BLB), y los dos sectores `π−β` no son bit-idénticos (~1e-16), así
      que la igualdad de ángulos solo tiene sentido CON tolerancia. Los
      oráculos de las proptests son teoremas INDEPENDIENTES (Kawasaki ⟺
      count > 0, Maekawa y BLB necesarias), no el propio algoritmo.
      ENCHUFADO en el editor (4.2): `VertexMarker::flat_fold_ok` — el verde
      significa ya "este vértice PLIEGA PLANO", no "pasó dos condiciones
      necesarias", y el ámbar cubre Maekawa O Big-Little-Big (misma noticia,
      mismo Warning del ADR-0001). Test del salto: una estrella con sectores
      atan(3/4), 90°−atan(3/4), 180°−atan(3/4), 90°+atan(3/4) cumple Kawasaki
      EXACTO (los atan se cancelan), cumple Maekawa (3M+1V) y NO pliega plano;
      sus cuatro extremos caen en la rejilla de 0.25, así que es alcanzable
      DIBUJANDO.
- [x] 5.1b `local_flat_foldability_check` enganchado en
      `validate_crease_pattern` como quinta etapa, detrás del flag
      `strict_flat_foldability` que YA existía (ADR-0001, default `false`), en
      la misma posición que Maekawa → `Warning` por defecto. Motivo de no
      meterlo como fallo duro: los CPs de este proyecto son rígidamente
      plegables, no necesariamente plano-plegados; hacerlo duro invalidaría CPs
      válidos del MVP. El ADR-0001 existe exactamente para esta tensión.
      HECHO. La etapa se llama `local_flat_foldability` en el informe, no
      `flat_foldability`, por la misma razón que el check: certifica VÉRTICES,
      no PATRONES. Se reporta por separado de Maekawa aunque lo subsume, porque
      "falla la cuenta M/V" y "pasa la cuenta pero no pliega plano" son señales
      DISTINTAS para el pipeline generativo, y el informe se persiste como
      dataset. Alcance real del enganche: el informe (`engine`), el JSON de
      `crease_patterns.stages` (`persistence`), el JSONL del dataset y los
      contadores de `generate`/`evaluate` (`data`). En el JSONL el campo es
      `Option` con `#[serde(default)]`: `None` significa "muestra anterior a la
      etapa", que NO es lo mismo que `"Skipped"` — los datasets ya generados se
      releen sin mentir sobre ellos.
- [x] 5.1c Consolidación: bug REAL de determinismo en `engine::planar`, cazado
      por el proptest `deterministic_under_permutation` al consolidar. No lo
      introdujo la Fase 5: llevaba dormido porque proptest es aleatorio, y solo
      ahora salió el caso que lo despierta. Ya no puede volver a dormirse: el
      caso está versionado en `planar_test.proptest-regressions`.
      QUÉ ERA: el punto de cruce se calculaba como `p + r·t` DESDE el primer
      segmento del par, y "el primero" lo decidía la posición en el vector de
      entrada. Al permutar la entrada (o al invertir los extremos de un trazo)
      el mismo cruce se calculaba desde el otro lado: mismo punto matemático,
      distinto por UN ULP. Con la rejilla de cuantización de paso 1e-12, un
      valor en la FRONTERA de una celda caía entonces a un lado o al otro, y el
      CP salía distinto.
      LA LECCIÓN: el código ya tenía un comentario afirmando que compartir el
      punto entre ambos segmentos "elimina de raíz las asimetrías". Era cierto
      DENTRO de una corrida e insuficiente entre permutaciones. Un comentario
      que afirma una garantía que no se sostiene es tan peligroso como un
      `is_valid` mentiroso: el siguiente lector deja de mirar ahí. Ordenar la
      SALIDA no basta para prometer determinismo; hay que canonicalizar también
      la ARITMÉTICA que la produce.
      ARREGLO: cada `RawSeg` se orienta canónicamente al construirlo y cada par
      se evalúa siempre en su orden geométrico canónico, así que los puntos de
      corte son función SOLO del conjunto geométrico. Sin tocar el test (el
      test tenía razón; el código estaba mal) y sin relajar tolerancias.
      LÍMITES DECLARADOS: la garantía cubre el `CreasePattern` de una
      planarización con ÉXITO. Los errores identifican el trazo culpable por su
      índice de entrada, que la permutación cambia por definición.
- [x] 5.2 `engine::skeleton` — straight skeleton de un polígono simple
      (Aichholzer–Aurenhammer): el andamio de la universal molecule de Lang y
      de la reducción de Origamizer.
      HECHO (120 tests en engine, 21 nuevos). Split events COMPLETOS. El
      punto que casi todo el mundo confunde y que aquí está bien: el
      wavefront avanza a velocidad unidad pero los VÉRTICES no — cada vértice
      viaja por su bisectriz a la velocidad que mantiene distancia `t` a AMBAS
      rectas soporte (`b·n_prev = 1`, `b·n_next = 1`, resuelto exacto por
      Cramer, NO normalizado); en un reflejo esa velocidad es > 1, y
      normalizar la bisectriz es el error clásico que parece correcto hasta
      que aparece el primer reflejo. `SkeletonNode` lleva `time` y
      `generating_edges`: sin las segundas el invariante definitorio solo se
      testea por aproximación ("distancia al borde más cercano"), que es FALSA
      en polígonos reflejos. `offset_at` vive aquí y no en 5.5: el wavefront
      no es un subproducto del esqueleto, es su DEFINICIÓN. Oráculo global
      (teorema de Aichholzer et al.): el esqueleto de un polígono simple es un
      ÁRBOL cuyas hojas son EXACTAMENTE los vértices — casi imposible de
      aprobar por accidente (un split que falta deja un ciclo; uno que sobra
      desconecta el grafo); verificado sobre peines de 12 reflejos, ranuras
      0.1×9.9, escaleras, estrellas y 4400 polígonos aleatorios. Dos epsilon
      SEPARADOS a propósito (`planar::RELATIVE_EPSILON` 1e-12 para
      degeneración; `EVENT_RELATIVE_EPSILON` 1e-9 solo para simultaneidad de
      eventos, que salen de cadenas de resoluciones 2×2): un `const assert!`
      falla en compilación si alguien los "unifica". Los eventos simultáneos
      son el caso NORMAL (todo polígono regular). O(n³) por recálculo total de
      eventos en vez de cola con invalidación perezosa: mismo intercambio que
      `planar`, elimina de raíz la clase de bug de eventos obsoletos.
      LÍMITES: sin agujeros (con agujeros el esqueleto NO es un árbol — si 5.4
      empaqueta ríos que los produzcan, es trabajo real, no un ajuste); vertex
      events resueltos conservadoramente, sin demostración general.
- [x] 5.3 `engine::tree` — tree theory (Lang): árbol con longitudes y condición
      de árbol (para todo par de hojas, distancia en el papel ≥ escala ×
      longitud del camino). Es la ENTRADA del diseño inverso.
      CORRECCIÓN al enunciado original de esta tarea, que decía "y base
      uniaxial": construir una base uniaxial NO es 5.3 y no puede serlo. Hace
      falta la molécula (5.5); el árbol solo da la PROYECCIÓN de la base. El
      enunciado prometía de más y por eso está corregido aquí.
      HECHO (159 tests en engine, 32 nuevos). Fuente primaria: Robert J. Lang,
      "A Computational Algorithm for Origami Design", SoCG '96, pp. 98-105.
      EL MATIZ QUE DECIDE EL NOMBRE DE LA API: la condición es NECESARIA y eso
      está demostrado (Teorema 2). Sobre la suficiencia hay que tener cuidado:
      Lang AFIRMA en §3.2 que "the tree conditions are by themselves sufficient",
      pero lo que DEMUESTRA (Teorema 4) es más estrecho — "any ACTIVE POLYGON
      that satisfies the tree conditions... can be folded into a uniaxial base".
      La hipótesis es polígono activo, y satisfacer las desigualdades no te la
      da: con escala pequeña no hay NINGÚN camino activo, luego no hay polígonos
      activos (el propio Lang lo asume como premisa en §6.1). Y la molécula
      universal necesita CONVEXIDAD (Bowers & Streinu, Annals of Math. and AI
      74(3), 2015); si el polígono activo no es convexo, Lang lo FRACTURA (§5.2),
      que es otro algoritmo. Por eso `tree_condition_check` se llama así y NO
      `is_packable`: su `Ok(())` certifica DESIGUALDADES, no plegabilidad.
      EL ORÁCULO: la distancia de camino es una MÉTRICA DE ÁRBOL, caracterizada
      por la condición de los cuatro puntos (Buneman 1971): para cualesquiera
      cuatro nodos, de las tres sumas de distancias emparejadas, LAS DOS MAYORES
      SON IGUALES. El enunciado no menciona aristas ni caminos ni recorridos —
      es una relación entre seis distancias — así que caza cualquier métrica
      falsa sin reimplementar nada. Se comprueba sobre TODOS los nodos, no solo
      las hojas: es estrictamente más fuerte, y además un árbol aleatorio
      pequeño a menudo tiene menos de 4 hojas (un camino tiene 2), con lo que
      filtrar agotaría el presupuesto de rechazos de proptest.
      DETERMINISMO (lección de 5.1c aplicada por adelantado): aquí el punto de
      fuga no es el orden de salida sino la SUMA — `a+b+c` no es asociativo en
      f64. `path_length` ordena las longitudes por `total_cmp` ANTES de sumar,
      así que el resultado es función solo del MULTICONJUNTO de longitudes:
      invariante bit a bit bajo permutación de aristas, intercambio de extremos
      Y reetiquetado de nodos. Canonicalizar por `(min, max)` habría dado lo
      primero pero no lo último.
      LÍMITES DECLARADOS para 5.4: no hay ríos (aristas con anchura); no se
      comprueba que las hojas caigan dentro del papel (5.4 conoce el dominio,
      este módulo no); la convexidad de los polígonos activos NO se verifica.
      `max_scale` es la función objetivo de 5.4; `leaf_path_lengths` son sus
      constantes; `active_paths` son sus restricciones activas.
- [x] 5.4 `engine::packing` — empaquetado de Lang como optimización no lineal
      sobre las condiciones de árbol. `packing_search` devuelve un
      `FeasiblePacking` cuyo `best_found_scale` es una COTA INFERIOR del óptimo,
      NUNCA el óptimo: el problema es NP-hard (Demaine, Fekete y Lang, "Circle
      Packing for Origami Design Is Hard", *Origami⁵*, 2011, pp. 609–626,
      arXiv:1008.1224, literal: "The general tree method optimization problem is
      NP-hard"; la prueba reduce 3-Partition). El nombre ES el contrato:
      `packing_search` y no `optimal_packing`, `FeasiblePacking` y no
      `OptimalPacking`. El programa es NO CONVEXO y no hay atajo: la restricción
      `|p_u − p_v| ≥ c` es el COMPLEMENTO de un disco, así que la región factible
      es una intersección de complementos de discos, llena de agujeros.
      MÉTODO: ascenso de subgradiente proyectado sobre `f(P) = tree::max_scale`,
      MONÓTONO (un paso solo se acepta si `f` mejora ESTRICTAMENTE → el resultado
      nunca es peor que el arranque, y no hace falta ninguna tolerancia para
      decidir si un paso va bien). Softmin con RECOCIDO de temperatura: ningún τ
      fijo ganaba en todos los casos (medido — frío es preciso pero zigzaguea,
      caliente fluye pero sesga), así que se resuelve el problema suave y se
      enfría. Multiarranque con semilla EXPLÍCITA; el arranque 0 es una rejilla
      determinista (para 4 hojas, las 4 esquinas). PRNG SplitMix64 propio y
      congelado: `rand` no promete estabilidad de valores entre versiones, y
      apoyarse en él haría que un `cargo update` rompiera en silencio la promesa
      de reproducibilidad.
      DOS ORÁCULOS INDEPENDIENTES: (1) la 5.3 tiene la última palabra — todo lo
      que sale se certifica con `tree_condition_check` a tolerancia CERO, no del
      código que lo produjo; (2) la LITERATURA — sobre árboles estrella el
      problema colapsa EXACTAMENTE en *spreading points* (óptimos demostrados
      desde Schaer y Meir, *Canad. Math. Bull.* 8, 1965): `d₂=√2`, `d₃=√6−√2`,
      `d₄=1`, `d₅=√2/2`, `d₆=√13/6`. Superarlos sería imposible; el test lo fija.
      LÍMITES DECLARADOS: no hay ríos (para árboles con espina esto es una
      RELAJACIÓN del TreeMaker completo y su escala puede ser optimista); solo
      papel cuadrado; `MAX_LEAVES = 64` en el tipo (sin tope no da error, se
      CUELGA — doctrina de `flat_fold::DegreeTooLarge`); determinismo bit a bit
      bajo permutación de aristas e intercambio de extremos, NO bajo reetiquetado
      de nodos (el estado ES el vector de posiciones, no hay multiconjunto que
      canonicalizar como en `tree`); y `n=3` es el ÚNICO caso conocido que no
      alcanza el óptimo demostrado (0.99957, y NO es cuestión de presupuesto:
      medido con 200 arranques × 50000 iteraciones, todos se estancan en un
      máximo muy plano). Declarado, no escondido bajo una tolerancia generosa.
- [x] 5.5 `engine::molecule` — la molécula, con la asignación M/V ACOTADA donde
      toca. Entrega DOS cosas separadas a propósito: `active_polygon_check`
      certifica la HIPÓTESIS del Teorema 4 de Lang para CUALQUIER número de
      lados, y `rabbit_ear_molecule` entrega la CONCLUSIÓN (el CP) SOLO para el
      TRIÁNGULO. Por eso NO se llama `universal_molecule`.
      POR QUÉ SE PARA AHÍ, y es la parte que importa: la barrera es de la
      LITERATURA, no de las ganas. La geometría de orden superior es accesible;
      lo que no existe es la ASIGNACIÓN M/V. Lang, §5.3, literal: "a complete
      algorithm for crease assignment is still not yet known. As a practical
      matter, I find that once I know the location of all of the creases, I can
      find a valid crease assignment by empirical means." Detrás está Bern y
      Hayes (SODA '96): decidir si un CP admite asignación plano-plegable es
      NP-completo — el mismo teorema por el que `flat_fold` lleva `local`. El
      triángulo se libra porque su asignación es clásica y cerrada (Lang §5.1).
      HALLAZGO REAL: de las TRES perpendiculares que describe Lang solo UNA se
      pliega. Las tres darían grado 6 con 3M/3V, y `|3 − 3| = 0 ≠ 2` incumple
      MAEKAWA. No es errata suya: es su propio "most of these creases are in fact
      uncreased" (§5.3). Cuál de ellas es la libertad de orientación de las
      solapas, y va EXPLÍCITA en `ear_edge` en vez de elegirse en silencio.
      ORÁCULO: el CP se valida con `kawasaki_check`, `maekawa_check` y
      `local_flat_foldability_check` — otras fases, que no saben nada de
      moléculas. No hay nada reimplementado contra lo que compararse.
- [x] 5.5b Molécula universal para polígonos de orden superior — CERRADA,
      DESBLOQUEADA (2026-07-19) por la investigación (research/) más la
      verificación de fuentes primarias, y por las herramientas que 5.6/5.7b
      construyeron después de escribir el bloqueo. LO VERIFICADO: (1) Lang '96
      §5.3 SÍ da la asignación del esqueleto de la molécula — "the angle
      bisectors that cross the ring become mountain folds", "active reduced
      paths that cross the core become valley folds", y las perpendiculares
      "may be mountain, valley, or flat, depending on the desired orientation
      of the flaps" (la misma libertad que `ear_edge` hace explícita en el
      triángulo); lo que no existe es el algoritmo COMPLETO (perpendiculares
      + interacción entre moléculas), NP-completo por Bern–Hayes. OJO: el
      resumen de la investigación traía la nomenclatura invertida
      (ridge=valley, gusset=mountain) — contrastado contra el PDF, es al
      revés: bisectrices/ridges = MOUNTAIN, caminos reducidos activos
      (gussets) = VALLEY. (2) Bowers & Streinu (AMAI 74:371–400, 2015; PDF
      recuperado de Wayback) DEMUESTRAN el Main Theorem: la superficie de
      Lang construida sobre T e isométrica al polígono existe Y ES ÚNICA syss
      el polígono es de Lang — corrección formal del algoritmo, O(n³) directo
      y O(n²·log n) en SYNASC'13; y en ADG'12 demuestran que el plegado
      RÍGIDO continuo puede no existir (hay moléculas cuyo estado plano es
      completamente rígido). El plegado plano CONTINUO queda abierto — la
      certificación nuestra es del ESTADO, como siempre, así que no nos
      bloquea. PLAN: (a) `reflected_fold_frame` ✔; (b) el sweep de la
      molécula ✔ (sin gusset — ver PENDIENTE); (c) certificación con los
      validadores de las otras fases + el frame derivado + certificado de
      capas ✔ — la búsqueda "by empirical means" de Lang hecha exacta y con
      certificado vía el puente de 5.6. Límites declarados: solo polígonos
      CONVEXOS (la
      fractura de §5.2 es otro algoritmo; en Bowers–Streinu la no-convexidad
      sigue ABIERTA como problema), y capas solo hasta `MAX_FACES_EXACT`.
      HECHO (a): `fold_state::reflected_fold_frame(cp, tolerance)` — el
      estado plano que una ASIGNACIÓN implica, desarrollando caras por
      reflexiones (cara 0 = identidad, BFS determinista). La molécula no
      trae frame a mano como los gadgets de 5.7b, y sin frame no hay
      `flat_state_check` ni capas. Garantiza CIERRE (la relación de plegado
      verificada como MAPAS en todas las creases compartidas —
      `FoldMismatch` con crease y desviación), NO plegabilidad (el frame
      puede autointersecar; lo juzgan los validadores). HALLAZGO de su
      test: verificar solo VÉRTICES deja pasar cierres falsos — en el
      waterbomb con un pliegue quitado, las dos mitades de cada diagonal
      comparten recta y existe un desarrollo cuyos vértices cierran todos
      (el pliegue simple por la diagonal entera) con la crease discrepante
      sin plegar; la verificación por mapas lo caza. ORÁCULO: el catálogo
      entero de 5.7b — el desarrollo reproduce el frame físico de los 4
      gadgets salvo isometría global (matriz completa de distancias por
      pares) y sus conteos certificados (2, 8, 4, 8) con el frame derivado.
      HECHO (b)+(c): `molecule::universal_molecule(polygon, tree, nodes,
      scale, tolerance)` — el barrido de Lang §5.1 con la asignación
      canónica del esqueleto y un GATE a la salida. La cinemática evita
      normalizar sumas casi nulas: con las normales interiores unitarias,
      `1 + n_izq·n_der = 2·sin²(α/2)` y `vel = (n_izq+n_der)/eso` da la
      bisectriz con módulo `1/sin(α/2)` exacto; la reducción del árbol es la
      ec. (3) (`l' = l − h·(cot+cot)`) sobre una matriz por pares. Eventos:
      contracción (fusión de esquinas en el incentro del triángulo virtual
      → hereda la Kawasaki de la rabbit ear; `j+1` ridges M + `j` perps V,
      `|M−V|=2` ✓), terminal de PUNTO (k ridges M + k−2 perps V, elección
      canónica = saltar los dos lados de índice más bajo — en el triángulo
      reproduce `rabbit_ear(ear_edge=2)`, y el test lo exige) y terminal de
      SEGMENTO (la espina M, que es un camino reducido activo — el tronco
      del árbol). El gusset NO se construye: activación estricta antes de
      toda contracción → error tipado `ReducedPathActive{corner, other,
      height}`. DOBLES DERIVACIONES en runtime: cada lado del frente sigue
      activo (geometría vs árbol), los constituyentes de una fusión
      coinciden en sus longitudes reducidas (media canónica ordenada →
      determinismo bit a bit, testeado rotando la entrada), terminal de
      punto exige árbol exhausto y el de segmento exige espina = camino
      reducido. GATE: como Kawasaki en terminales de grado alto no tiene
      teorema aquí, la salida pasa por `local_flat_foldability_check` o se
      devuelve `CanonicalAssignmentDoesNotFold` — nunca un CP inválido en
      silencio. FIXTURES a mano: Husimi (cuadrado 2 + estrella: centro
      (1,1), 4M/2V/6B, sectores 45×4+90×2, Kawasaki 0 ✓), Maekawa
      (rectángulo 4×2 + árbol en H: espina (1,1)–(3,1) = tronco 4–5,
      5M/2V, la diagonal se activa EXACTAMENTE en h=1 — tangencia,
      discriminante 0, no gusset), y el trapecio tangencial w=1+√5 cuyo
      gusset dispara a h = (3+√5)/20 EXACTO (raíz verificada sustituyendo
      en la cuadrática a mano). Cada CP certificado con la cadena completa:
      validadores + `reflected_fold_frame` + `flat_state_check` +
      `exact_layer_order`. HECHO el GUSSET QUAD: el barrido pasó a ser
      RECURSIVO (`sweep_front` + `split_and_recurse` + `build_subfront`).
      En una partición se avanza al instante del gusset, se dibuja el
      segmento de partición como VALLE, las DOS esquinas del corte emiten
      su ridge acumulado y resetean su origen para seguir barriendo en cada
      mitad (su ángulo lo divide el gusset), y se recurre en las dos
      submoléculas (de Lang por el Main Theorem, Lemma 5). Todo se emite al
      conjunto COMPARTIDO y `planar` pega las mitades. Las esquinas de corte
      salen vértices de grado 4 con 3M+1V (ridge entrante + un ridge por
      submolécula + la valle del gusset). El trapecio da el gusset quad:
      10 vértices, 8 caras, 8M/3V/6B, dos rabbit ears pegadas por la
      diagonal, CERTIFICADO por la cadena completa. HALLAZGO del test de
      determinismo: la elección de oreja "índice de lado más bajo" NO es
      invariante por rotación (los índices de lado rotan con la entrada);
      se cambió a un criterio GEOMÉTRICO (la dirección de la normal
      interior del lado), que para el 3-4-5 sigue dando el lado 2 y para
      Husimi mueve las orejas a los lados 0 y 3. `ReducedPathActive`
      ELIMINADO: ya no hay frontera de gusset, las particiones se procesan.
      Único límite que queda con tipo: `CanonicalAssignmentDoesNotFold`
      (las perpendiculares sobre un gusset se dejan sin plegar; si un
      terminal lo necesitara, el gate lo rechaza en vez de mentir).
      (258 tests.) 5.5b CERRADA.
### Lección de 5.5: no le preguntes a la coma flotante lo que ya sabes

La proptest de la molécula cazó un CP rechazado por "pliegue colgante" en un
triángulo astilla (lados 0.759, 5.496, 6.116). El pie `P` de la perpendicular
está sobre el lado por CONSTRUCCIÓN —distancia exactamente 0—, pero se pasaba a
`planar` el triángulo pelado, obligándole a REDESCUBRIR `P` intersectando el
valle `I→P` con el lado. Esa intersección tiene tolerancia `te = eps/|I→P|`, y
el valle mide el INRADIO: diminuto frente al lado, así que la palanca amplifica
el error. Cuantizar los cuatro puntos desplazaba la intersección algo más de un
paso de rejilla, el parámetro se salía de `[0, 1+te]` y `planar` concluía
—correctamente, según su propia aritmética— que no había corte. El lado no se
partía, `P` quedaba de grado 1 y el CP se rechazaba.

El arreglo NO fue aflojar la tolerancia de `planar`: fue pasar `P` como esquina
EXPLÍCITA del borde. Los lados `C→P` y `P→A` pasan a existir por construcción y
`P` tiene grado 3 SIEMPRE, sin tolerancia de por medio.

La lección, que es más grande que el bug: cuando un módulo YA SABE un hecho
exacto, hacer que otro lo deduzca por geometría numérica no es reutilizar código,
es convertir una certeza en una pregunta con tolerancia. Y toda tolerancia tiene
un caso que la rompe — aquí, la astilla. Hermana de la lección de 5.1c: allí un
comentario prometía una garantía que no se sostenía; aquí la garantía estaba
disponible gratis y se estaba tirando a la basura.
- [x] 5.6 `engine::layer_order` — orden de capas de un estado plano-plegado:
      aproximado SIEMPRE, exacto SOLO en instancias pequeñas y con
      certificado (NP-hard, ver arriba). Tres piezas con contratos DISTINTOS
      y los nombres son el contrato: `approximate_layer_order` (orden del
      pintor por profundidad media — funciona con CUALQUIER frame, no
      certifica NADA, para render/picking); `flat_state_check` (puerta de
      PRECONDICIÓN: coplanaridad + condiciones locales; produce el token
      `FlatState` y es su ÚNICO constructor — se llama `flat_state_check` y
      NO `flat_foldability_check` porque no decide plano-plegabilidad
      global); y `exact_layer_order` (backtracking sobre las condiciones de
      no-cruce, SOLO acepta `FlatState`: el contrato "nunca un frame
      arbitrario al solver exacto" no es un check en runtime, es el SISTEMA
      DE TIPOS). `MAX_FACES_EXACT = 10` declarado en el tipo de error
      (doctrina `MAX_COUNT_DEGREE`/`MAX_LEAVES`: colgarse no es "nunca
      panic"). HECHO (211 tests en engine, 14 nuevos).
      LAS CONDICIONES, verificadas contra la literatura: formalización λ de
      Justin (1997); exposición en Hull & Zakharevich, "Flat origami is
      Turing complete" (arXiv:2309.07932) y Demaine & O'Rourke cap. 11.
      Sobre un orden TOTAL de caras, consistencia por par y transitividad
      salen gratis POR REPRESENTACIÓN; lo que se comprueba es "nadie
      atraviesa una crease" (cubre taco-tortilla y los cruces transversales)
      más las tres reglas COLINEALES (taco-taco anidados-o-disjuntos,
      taco-tortilla, tortilla-tortilla). DECISIÓN que evita el error fácil:
      plegada/no-plegada se decide por GEOMETRÍA del estado (mismo lado /
      lados opuestos de la recta de la crease), NO por asignación M/V — una
      M/V a ángulo 0 es tortilla en ESE estado.
      ORÁCULO EXTERNO: los conteos del solver flat-folder de Jason Ku
      (github.com/origamimagiro/flat-folder) — taco-taco 16/64,
      taco-tortilla 4/8, tortilla-tortilla 2/4 — reproducidos EXACTOS por
      enumeración en los tests unitarios (16 de 24 órdenes, 4 de 6, 12 de
      24); y el fixture físico: una tira enrollada con paneles de anchos
      DISTINTOS (con anchos iguales nada se solapa estrictamente y ninguna
      condición dispara) tiene EXACTAMENTE 2 órdenes válidos — el apilado
      del enrollado y su volteo — y `count_valid_layer_orders` da 2.
      SIN SAT/ILP a propósito: una dependencia de solver hoy repetiría el
      riesgo de determinismo por el que `packing` congeló su propio PRNG;
      queda como extensión futura EXPLÍCITA si algún caso real supera el
      tope. LÍMITES DECLARADOS: certificado solo hasta `MAX_FACES_EXACT`;
      los disparadores geométricos comparten el epsilon de la coplanaridad
      (compromiso heredado de `collision`, declarado en la cabecera).
      CORRECCIÓN DE SOLIDEZ (destapada por el gadget split de 5.7b):
      `segment_overlaps_face` testeaba punto-medio-en-triángulo + cruce
      propio y tenía DOS puntos ciegos — (1) crease colineal con la
      costura del abanico (dentro del polígono, interior de ningún
      triángulo) y (2) extremo plegado estrictamente dentro de una cara
      saliendo por un vértice (sin cruce propio, punto medio fuera). Le
      faltaban 5 instancias `not_between` en el split y aceptaba 2 órdenes
      con papel atravesando papel (6 en vez de 4). Arreglo: algoritmo por
      CORTES (parámetros de intersección + punto medio de cada subtramo
      contra el POLÍGONO). Doble derivación como oráculo: restricciones
      físicas a mano + fuerza bruta = 4 = engine corregido. La espiral (2)
      y el crossover (8) sobreviven intactos — sus geometrías (rectángulos
      + creases axiales) no podían pisar los puntos ciegos. Regresión
      directa en los tests unitarios del módulo.
- [x] 5.7 `engine::box_pleating` — certificador de CLASE box pleating:
      vértices en rejilla de paso `pitch` y creases a 0°/45°/90°. El
      enunciado original ("caso particular de 5.3–5.5 sobre rejilla")
      prometía GENERACIÓN; eso es 5.7b y está separado a propósito, porque
      la mitad certificable HOY es la pertenencia a la clase — un predicado
      SINTÁCTICO, barato, sin teoría — y la mitad generativa arrastra la
      dureza de siempre. La advertencia es de la LITERATURA: "Box Pleating
      is Hard" (Akitaya, Cheung, Demaine, Horiyama, Hull, Ku, Tachi,
      Uehara — JCDCGG 2015): restringir a rejilla y 45° NO hace tratable la
      plano-plegabilidad global. Por eso NO existe `box_pleating_foldable`:
      la plegabilidad se pregunta donde siempre (locales, pipeline,
      `layer_order` acotado). HECHO (218 tests en engine, 7 nuevos).
      Violaciones con datos (la convención del engine): `VertexOffGrid`
      lleva el punto de rejilla MÁS CERCANO (el editor puede ofrecer el
      snap), `CreaseOffAxes` lleva el ángulo en grados ("esta línea va a
      26.6°"). NaN explícito, nunca aprobación silenciosa (lección 5.4:
      `NaN > tol` es `false`). El caso que motiva el check direccional:
      extremos EN rejilla con pendiente 1/2 — el snap del editor no lo
      detecta, este check sí. NEGATIVO de referencia: el fixture Miura 3×3
      del proyecto (CP válido del MVP cuyas diagonales no van a 45°) NO
      pertenece a la clase y el test exige que falle por DIRECCIÓN.
- [x] 5.7b Diseño generativo sobre rejilla — catálogo de gadgets
      COMPLETO con composición acotada. La investigación (research/) desbloqueó el
      camino y una verificación directa del PDF de Lang & Demaine (OSME
      2006) lo AJUSTÓ: su algoritmo de facet ordering para bases uniaxiales
      está testeado pero NO demostrado ("we have not proven that the ROG
      satisfies the Justin conditions", Discussion) — así que ningún gadget
      hereda garantías de la literatura. Contrato del catálogo, fijado por
      el Gadget 1 (`accordion_strip`): el constructor devuelve
      `(CreasePattern, FoldFrame)` con anchuras en UNIDADES DE REJILLA
      (clase por construcción, no por redondeo), y los tests certifican la
      salida con los validadores de las OTRAS fases — `box_pleating_check`
      (invariante de clase), `local_flat_foldability_check`, y
      `flat_state_check` + `exact_layer_order` (certificado de capas REAL;
      su oráculo físico es la espiral de 5.6, cuya geometría el acordeón
      [2,1,3] reproduce exactamente). FRONTERA DECLARADA: más de
      `MAX_FACES_EXACT` caras construyen y pertenecen a la clase, pero sin
      certificado de capas (`TooManyFaces`, no promesa rota). Gadget 2
      (`pleat_crossover`): cruce de dos pliegues, el PRIMERO con vértices
      interiores — `local_flat_foldability_check` deja de pasar gratis. El
      teorema del cruce de Akitaya et al. (señal conservada ⟺ pliega
      plano) se OBSERVA, no se cita: romper la conservación deja 4 creases
      iguales en un cruce de 4×90° y Maekawa falla en el vértice exacto.
      Asignación canónica derivada del plegado físico (verticales
      uniformes, horizontales con centro INVERTIDO — la inversión central
      ES la conservación de la señal). Conteo con justificación física: 8
      = 2 (eje que agrupa) × 2 × 2 (volteos); el 9º candidato viola el
      taco-taco colineal a mano. DECLARADO: el certificado de capas es
      CIEGO a M/V (`layer_order` solo filtra `Border`); la asignación la
      certifica el check local — dos certificados parciales, nunca sumados
      en uno total que nadie emite. Gadget 3 (`pleat_split`): bifurcación
      de un pliegue horizontal en dos diagonales (Fig. 4 del paper,
      transcrita del PDF y verificada re-derivando el mapa de plegado
      completo: los ciclos alrededor de U y M cierran, y el desplazamiento
      vertical 2w del entrante se reparte en dos diagonales w·(∓1,1)).
      PRIMER gadget con diagonales (el brazo de 45° del check de clase
      trabaja) y con sectores mixtos 135/90/45/90 donde BLB dispara: la
      vertical del triángulo y el chevrón DEBEN ser opuestos. El teorema
      all-equal (Lemma 4, verificado en el PDF) se OBSERVA: invertir UNA
      variable rompe Maekawa en exactamente sus dos cruces (entrante →
      {L,U}, NE → {U,M}, SE → {L,M}); invertir las tres es el segundo
      estado. `half_width` en el tipo: la anchura del pliegue es 2s porque
      el cruce de chevrones M=(3s,3s) exige anchura PAR para caer en
      rejilla. 7 caras: siempre certificable. Conteo 4 con doble
      derivación (mano + engine corregido — fue este gadget el que destapó
      el bug de 5.6, ver arriba). Gadget 4 (`pleat_clause`): la cláusula
      NAE — tres pliegues (diagonal por la esquina, horizontal, vertical)
      unidos en el núcleo L-X-M; pliega ⟺ NO todas las variables iguales
      (Lemma 5, verificado en el PDF; 6 de 8 estados — la negación exacta
      del split). HALLAZGO CENTRAL del gadget: ese teorema es INVISIBLE
      para el check local — el estado all-equal admite una asignación del
      núcleo que pasa el crimp COMPLETO en L, X y M (derivado a mano por
      crimping, confirmado por el engine): la contradicción del paper es
      λ cíclica entre las tres caras grandes, global por naturaleza. Eso
      motivó el PUENTE de 5.6 que faltaba entre los dos certificados
      parciales: `enumerate_valid_layer_orders` (la enumeración ES el
      conteo) + `induced_assignment` (la asignación M/V que cada orden
      REALIZA: una crease plegada es valle si su cara boca arriba queda
      debajo — solo la pareja {asignación, negación} es intrínseca, como
      en el papel real). Con el puente, el teorema se OBSERVA: 8 órdenes
      → 8 asignaciones distintas cerradas bajo negación = 6 estados NAE
      (exactamente todos menos los 2 all-equal; la Fig. 4 canónica es uno
      de los inducidos) + 2 plegados WRAP (diagonal y horizontal en
      espiral: legítimos del CP suelto, fuera de la codificación de
      variables del paper). Cada asignación inducida pasa el check local:
      los certificados parciales son coherentes. La variable diagonal mide
      √2·w — el factor √2 del Teorema 2 del paper, visible como
      conservación del desplazamiento. CIERRE: composición acotada
      (`glue_gadgets(a, b, side, tolerance)`): pega B al este/norte de A
      por una costura de eje completo. Garantiza ESTRUCTURA con errores
      tipados (bordes que calcan vértice a vértice y tramo a tramo, o
      `SeamVertexMismatch`/`SeamSegmentMismatch`/`EmptySeam` con la
      posición exacta; tramos de costura → creases `Flat`, papel continuo;
      frame de B CONJUGADO con la isometría que continúa el plegado de A a
      través del primer tramo — G = iso_A ∘ T ∘ iso_B⁻¹ reconstruida de
      las caras adyacentes — y verificado vértice a vértice, o
      `SeamFoldMismatch`). NO garantiza plegabilidad: la CONTINUIDAD DE
      SEÑAL — el contrato de conexión de la reducción de Akitaya et al. —
      la observa `local_flat_foldability_check` sobre el compuesto (M
      continuando como V rompe el crimp d=2 exactamente en sus vértices de
      costura, {5,7} en el test), y la clase la conserva la traslación.
      La dureza queda DONDE EL PAPER LA PONE: componer SUMA caras — clause
      + tira de variable de 3 paneles = 10 = `MAX_FACES_EXACT`, el mayor
      compuesto certificable, con 960 órdenes (= 8 del clause × C(10,3)
      intercalados; el orden relativo de la tira lo fuerzan las
      tortilla-tortilla de la costura) y la señal observada en TODOS: la
      asignación inducida de cada pliegue de la tira coincide con la del
      pliegue del clause que continúa. Dos clauses espejados = 14 caras →
      `TooManyFaces`: la NP-hardness hecha frontera de tipo — los gadgets
      sueltos se certifican exactos, la composición es donde la dureza
      empieza. LIMITACIÓN DECLARADA: los pliegues diagonales no continúan
      rectos entre gadgets apilados (la diagonal del split sale a +1 y
      entra a −1: refleja) — la conjugación lo detecta como
      `SeamFoldMismatch`; encaminar diagonales exige gadgets de
      giro/espejo, trabajo futuro no prometido. El espejo en el plano
      (x → w−x con etiquetas conservadas y winding revertido) SÍ es un
      plegado válido y el test del tope lo usa. (247 tests: 23 de
      gadgets y composición, 3 del puente.)
- [x] 5.8 Interacción 3D directa: el arrastre izquierdo orbita SIN modo
      previo; click selecciona al soltar (≤5px), Shift+arrastre panea,
      multiselección pasa a Ctrl+click. El modo mano (tecla P, 5.0) se
      ELIMINA: era un modo innecesario que además hacía pan en vez de orbit.
      (Commit 7ea9f17; esta entrada existe porque un commit que dice "Fase
      5.8" sin entrada en el plan es un plan que miente por omisión.)

Este esbozo QUEDÓ COMPROMETIDO como fases con plan propio, respaldadas por
investigación (`research/`): la simulación física del papel (desarrollabilidad,
flexión, elasticidad limitada, autocolisión continua) → Freeform Origami es la
**Fase 8** (ADR-0007); la IA avanzada (percepción imagen→árbol, GNN sobre el
grafo del CP, RL con la recompensa multiobjetivo que 5.1–5.6 hacen computable,
difusión) con entrenamiento OFFLINE y despliegue solo tras superar métricas
—nunca modificando el modelo en producción en vivo— es la **Fase 9**
(ADR-0008). La "estructura 4D" sigue descartada por lo dicho en la Fase 4.

## Fase 4 — Editor manual de crease patterns 2D → 3D (COMPLETADA)
Replanteamiento de producto (decisión del usuario tras el E2E local): la
herramienta creativa fundamental es el EDITOR MANUAL — dibujar el diagrama
sobre un papel cuadrado con líneas rojas (montaña, pliegue hacia arriba) y
azules (valle, hacia abajo) — y la IA pasa a ser asistencia opcional
relegada a botones/atajos. El principio 1 no cambia: NADA se muestra plegado
en 3D sin validar contra el motor; el editor convierte esa validación en
feedback en vivo mientras se dibuja (dibujar líneas arbitrarias casi nunca
cumple Kawasaki/Maekawa — el editor debe ENSEÑAR qué vértice viola qué).

Evaluado y DESCARTADO: "estructura 4D" para patrones complejos. El papel
físico es 3D; lo genuinamente multidimensional es el espacio de
configuraciones (ángulos de pliegue), que el motor YA modela (bar-hinge +
trayectoria 1-GDL). Plegado grueso queda excluido por el principio 5.

- [x] 4.0 `engine::planar` — del trazado del editor al `CreasePattern`:
      planarización del arreglo de segmentos (dedupe de vértices con
      tolerancia, partición en TODAS las intersecciones), borde del papel
      como creases Border, extracción de caras por recorrido de semiaristas
      (orden angular, cara exterior descartada), salida determinista y
      `Result` estructural (nunca panic). Tests: roundtrip Miura 3x3 desde
      sus segmentos, propiedad de Euler V−E+F=2, proptest sin panics.
      HECHO (20 tests nuevos, 74 en engine). Núcleo real:
      `planarize_with_border(polígono simple)` — el fixture Miura NO es un
      papel cuadrado (contorno hexagonal cóncavo) — con `planarize(lado)`
      como caso cuadrado del editor. Epsilon 1e-12 relativo (3 órdenes bajo
      las tolerancias de validación aguas abajo); colineales solapados con
      asignaciones distintas → `ConflictingOverlap` explícito; colgantes,
      islas y caras no simples → error explicable (precondición de la
      triangulación en abanico). Límites honestos: O(n²) por pares (escala
      de editor), polígono de borde debe ser simple.
- [x] 4.1 Editor 2D en `/client`: modo edición sobre la vista 2D (papel
      cuadrado con medidas y rejilla de snap configurables), dibujar/borrar
      segmentos, asignar montaña (rojo)/valle (azul), undo/redo integrado en
      el historial existente. Estado puro headless-testable; Bevy solo adapta.
      HECHO (103 tests de client, 10 nuevos): `editor.rs` puro
      (`EditorSketch`: snap al añadir = recorte + cuantización a rejilla n×n,
      IDs estables, borrar/reasignar por proximidad, `to_crease_pattern`
      delega ÍNTEGRO en `engine::planar`) + adaptador `editor_ui.rs` (tecla
      `E`, arrastre LMB dibuja, RMB borra, plumas M/V, C reasigna, Enter
      construye con `validate_crease_pattern` OBLIGATORIO por el camino de
      documento-nuevo; rechazo deja el sketch intacto y el motivo consultable
      en `BuildFeedback`). Historial del sketch SEPARADO del de plegado
      (decisión documentada en `editor.rs`). Medidas/config finas de papel → 4.2.
- [x] 4.2 Validación en vivo: overlay por vértice (Kawasaki/Maekawa) durante
      el dibujo + veredicto completo (`validate_crease_pattern`) al pasar a
      3D. No bloquea el dibujo; explica. HONESTO con el límite conocido: el
      detector 1-GDL solo certifica tiras — un patrón plano-plegable denso
      puede no tener trayectoria rígida y el editor debe decirlo claro.
      HECHO (114 tests de client, 7 nuevos): `editor_validation.rs` puro —
      SIN API nueva en el engine (`kawasaki_check`/`maekawa_check` ya
      devuelven violaciones por vértice; el client solo cruza conjuntos,
      cero matemática reimplementada). Marcadores en modo editor: verde =
      checks locales OK, rojo = viola Kawasaki (Warning desde el
      ADR-0009: no aplana, pero pliega), naranja = viola Maekawa (Warning,
      ADR-0001); borde ámbar si no planariza (un
      dibujo a medias está colgante casi siempre — no bloquea). Recalcula
      SOLO al cambiar el sketch (cache por igualdad). El tipo se llama
      `LiveValidation::local_checks_pass`, nunca "is_valid" — mismo
      tolerance que el veredicto de Enter; el límite 1-GDL está en la ayuda.
- [x] 4.3 Generar 3D + plegado con scroll: patrón válido → trayectoria
      1-GDL (`bar_hinge_solve`) → la RUEDA pliega/despliega según las líneas
      rojas/azules (zoom pasa a Ctrl+scroll — tradeoff aceptado: el plegado
      es la interacción primaria pedida); mouse orbita como hoy.
      HECHO (97 tests de client, 4 nuevos): decisión rueda→acción con UNA
      definición pura (`input_map::scroll_action`, común a los 3 presets);
      una línea de rueda = un frame (misma unidad y mismo camino que ←/→:
      `FoldModel::step`, mismo clamp y re-alineación con la rejilla);
      fracciones de trackpad acumuladas como residuo firmado sin pérdida
      (`fold_scroll_steps`); un tick de rueda PAUSA la animación en curso
      (`FoldAnimation::interrupt_for_manual_control` — el manual manda).
- [x] 4.4 IA relegada a UI explícita: botones on-screen (generar candidatos,
      ciclar, presets domo/puente, plegar) + overlay de ayuda con el mapa de
      teclas; mismos caminos de código que los atajos (un solo `input_map`).
      HECHO (93 tests de client, 5 nuevos): catálogo puro `ui_panel.rs` +
      adaptador `ui.rs`; los systems funden tecla O botón sobre el mismo
      predicado (botón Generar deshabilitado con petición en vuelo, mismo
      `generate_requested`). Features Bevy en tabla BASE: `bevy_ui_render`
      (desde 0.17 `bevy_ui` no pinta) y `default_font` (ASCII puro).

## Fase 6 — Editor profesional de crease patterns (COMPLETADA)

Plataforma de diseño tipo CAD según la especificación de
`research/Next-Generation Computational Origami Platform – Research Study.md`.
Decisiones fundacionales del usuario (2026-07-21): stack UI = Bevy 0.18 +
bevy_egui 0.39 (ADR-0002); persistencia = archivos de proyecto + FOLD (no
SQLite: rusqlite no compila a wasm32 y el flujo diario es el navegador);
alcance completo (cortes kirigami, axiomas Huzita, constraints paramétricas,
generadores). Subfases: 6.0 fundación egui → 6.1 crate `editor-core`
(documento/selección/snapping/importador CP→doc) → 6.2 cortes en engine →
6.3 herramientas+inspector+«Simular en 3D» → 6.4 viewport pro → 6.5 crate
`formats` (FOLD/SVG/proyecto/autosave) → 6.6 axiomas → 6.7 constraints →
6.8 generadores → 6.9 cierre (sincronización/rendimiento/docs).

- [x] 6.0 Fundación UI: bevy_egui 0.39 integrado (plugin + schedule
      `EguiPrimaryContextPass`); workspace inicial en egui — barra de menú
      (solo menús con contenido real: Vista y Ayuda), panel lateral de
      acciones, barra de estado (modo, pluma, estado IA, motivo del último
      rechazo de build — antes solo en el log) y ventana de ayuda. El panel
      `bevy_ui` de 4.4 se retiró junto con las features `bevy_ui_render` y
      `default_font`. Contrato de 4.4 INTACTO: catálogo puro `ui_panel.rs`
      sin cambios (sus 5 tests siguen en verde tal cual), botones → mismo
      `UiActionMsg` → mismos systems consumidores. `pointer_over_ui`
      (consulta de nodos bevy_ui) sustituido por el recurso `UiHoverRes`
      publicado por el pass de egui. HECHO (124 tests de client en verde,
      wasm32 compila; ADR-0002).

- [x] 6.1 Documento del editor v2 (crate `editor-core`, Rust puro sin Bevy):
      `EditorDocument` generaliza el `EditorSketch` de 4.1 — capas
      (visibilidad=vista, bloqueo=edición), grupos planos, guías, líneas de
      referencia (no entran a planarize) y PAPEL cuadrado O POLIGONAL
      (`planarize_with_border`; imprescindible: el contorno de los Miura de
      la gramática es un zigzag, no un rectángulo). Decisión arquitectónica:
      el snap salió del documento y es de la HERRAMIENTA
      (`editor_core::snapping`: rejilla incondicional + extremos/medios/
      intersecciones/guías por radio con prioridad CAD + ángulos de 22.5°;
      un documento que cuantizara destruiría geometría importada). Selección
      2D multi-elemento con semántica DCC (`Selection2D`, rubber-band; la UI
      de herramientas llega en 6.3). IMPORTADOR `CreasePattern →
      EditorDocument` (la dirección que no existía): reconstruye el lazo
      Border (un solo lazo o error tipado — agujeros/kirigami aún no),
      simplifica colineales, detecta cuadrado vs polígono, Flat→referencia,
      target_fold_angle descartado y re-derivado por planarize (límite
      documentado). El client migró a adaptador (draw tool con snapping
      completo + indicador visual del snap capturado; contorno/rejilla/cámara
      sobre el contorno real). HECHO: 28 tests editor-core (round-trip
      doc→CP→doc→CP canónicamente idéntico, cuadrado y cóncavo) + 117 de
      client, incluido el de la promesa: ambos PRESETS importan como
      documento poligonal editable y su reconstrucción VALIDA.

- [x] 6.2 Motor: cortes kirigami (ADR-0003). `CreaseAssignment::Cut` +
      `SegmentAssignment::Cut` + CIRUGÍA topológica en `planar::apply_cuts`:
      duplicación de vértices por componentes de caras (la boca de una
      ranura sobre el borde se abre en dos copias; la punta interior se
      comparte — el papel sigue unido alrededor), cada corte emitido como
      DOS labios con una sola cara. El solver no necesitó NI UN caso
      especial: vértices de corte = frontera (sin cierre de lazos), labio de
      una cara = el BFS no cruza. Fronteras de tipo con test:
      `CutDisconnectsPaper` (borde-a-borde), `CutTooShort` (bisagra libre
      encubierta), colgantes rechazados como siempre; defensas en bar_hinge
      para CPs externos (`CutAtInteriorVertex`, `DisconnectedFaces`).
      Física honesta certificada: libro+ranura = `NotSingleDof{2}` y el
      pipeline lo reporta (Kawasaki Passed, rigid Failed, is_valid false).
      Importador: labios→un elemento, lazo de borde por POSICIONES.
      HECHO: 9 tests nuevos de cortes en engine + round-trip en editor-core
      (29) + client con color de corte; workspace completo en verde.

- [x] 6.3 Herramientas de edicion + inspector + "Simular en 3D" formalizado.
      editor-core: operaciones puras nuevas con test cada una — mover
      extremos validado (InvalidGeometry/LayerLocked, elemento intacto tras
      rechazo), trasladar/rotar/reflejar (recortan al papel y JAMAS
      destruyen: imagen degenerada se salta), portapapeles absoluto
      (copiar/pegar/duplicar con IDs nuevos), borrado y asignacion en masa.
      client: herramienta SELECCIONAR (S) junto a DIBUJAR (D) — click/Ctrl/
      rubber-band (ventana; minusculo degrada a click), arrastre de handles
      de extremo (snap completo con ancla en el otro extremo: angulos de
      22.5 al reposicionar) y de la seleccion entera (el punto de agarre se
      re-snapea y se aplica el delta incremental), Supr borra, Ctrl+C/V/D;
      pluma de CORTE (X); panel izquierdo egui (herramienta/pluma/CAPAS con
      visibilidad+bloqueo+activa/INSPECTOR con edicion numerica de extremos
      = edicion parametrica basica, asignacion, transformaciones); menu
      contextual (RMB en Seleccionar); "Construir 3D" renombrado a
      "Simular en 3D" con DIALOGO estructurado de violaciones (una entrada
      por violacion por vertice con click-para-localizar en el lienzo via
      crosshair). Contrato un-camino-por-accion extendido (ToolSelect/
      ToolDraw via UiActionMsg). HECHO: 32 tests editor-core + 117 client,
      workspace en verde.

- [x] 6.4 Viewport profesional. Decision documentada: SIN segunda camara
      ortografica — la cenital existente se parametriza con un estado de
      vista PURO (`client/src/editor_view.rs`: rectangulo centro+semilado
      con invariantes de clamp), de modo que zoom y paneo heredan gratis la
      transicion continua 2D<->3D y su blend. Zoom AL CURSOR con la rueda
      (invariante certificado por test: el punto bajo el cursor queda
      exactamente quieto, tambien cuando el clamp frena el factor), paneo
      con BCen re-anclando el punto agarrado (convergente, sin conversion
      de pixeles), `F` reencuadra. GUIAS arrastrables desde la banda de
      regla (crear/mover/soltar-fuera-elimina; el gesto de guia RECLAMA el
      LMB antes que las herramientas), ya snapeables desde 6.1;
      `set_guide_position`/`set_grid_divisions` nuevos en editor-core con
      test. Ticks de regla en los bordes (menor por paso de rejilla, mayor
      cada 5) + lectura EN VIVO de coordenadas del cursor en la barra de
      estado. Rejilla configurable desde el panel (1..=64 divisiones).
      COMMAND PALETTE (Ctrl+K): otra cara del mismo catalogo de acciones
      (`ui_panel::palette_matches`, con test) — cada entrada emite el mismo
      UiActionMsg que su boton/tecla. Nota tecnica: el limite de 16
      parametros por system de Bevy obligo a agrupar el estado de la
      herramienta Seleccionar en un `SystemParam` derivado. HECHO: 121
      tests client + 32 editor-core, workspace en verde, wasm compila.

- [x] 6.5 Proyectos, autosave e I/O estandar (crate `formats` + adaptador de
      plataforma en client). ADR-0004. Parte 1 (formats puro, 8 tests):
      FOLD 1.2 export bien formado (C=corte, foldAngle en grados) + import
      TOLERANTE (coords 3D, minusculas, U->Flat, sin caras) con errores
      tipados; SVG de las capas visibles con colores canonicos; proyecto
      `.origami` JSON versionado + ViewPrefs; `load_project` re-valida con
      `EditorDocument::check_integrity` NUEVO (serde no garantiza
      invariantes; vista corrupta se descarta sin tumbar la carga). Parte 2
      (client, `file_io.rs`): menu Archivo (Nuevo/Abrir/Guardar/Importar
      FOLD/Exportar FOLD/Exportar SVG); bifurcacion por plataforma sobre el
      mismo `formats` — NATIVO usa `rfd` bloqueante + std::fs, WASM usa
      descarga por Blob+anchor y ventana de PEGADO (decision: cero glue
      async fragil); autoguardado cada 20s si el documento cambio
      (localStorage en wasm / archivo en nativo) y RECUPERACION explicita al
      arrancar (nunca en silencio); cargar resetea historial + aplica
      ViewPrefs. Serde en editor-core y engine::planar::SegmentAssignment.
      HECHO: 8 tests formats + 121 client, workspace verde, wasm compila.
- [x] 6.6 Axiomas de Huzita-Justin (O1–O7). Parte 1 (módulo puro
      `editor-core::axioms`, 15 tests): los 7 axiomas como resolvedores
      geométricos cerrados sobre rectas en forma implícita normalizada
      (`a·x+b·y+c=0`, `a²+b²=1` → distancia con signo, reflexión y bisección
      triviales). O1/O2/O4/O7 únicos (`Option`); O3 hasta 2 bisectrices (las
      combinaciones `l1±l2` cubren cruce Y paralelas, la degenerada se
      descarta sola); O5 hasta 2 (intersección círculo-recta: el pliegue por
      el pivote conserva la distancia); O6 hasta 3 (tangente común a dos
      parábolas — la CÚBICA). Decisión O6: en vez de la cúbica simbólica en
      `tan(θ/2)` (frágil), se plantea la ecuación de eliminación `F(θ)=0` SIN
      divisiones (se elimina `k` cruzando las dos condiciones de reflexión),
      se muestrea `θ∈[0,π)`, se acotan cambios de signo, se refina con Newton
      + bisección de respaldo, y CADA candidata se VALIDA reflejando de
      verdad `p1→l1` y `p2→l2` (una raíz espuria se filtra por geometría, no
      por fe en un coeficiente). `clip_to_paper` recorta la recta infinita al
      contorno para producir el segmento de REFERENCIA. Tests O6 por
      construcción (pliegue conocido recuperado) y régimen de trisección (3
      raíces reales). Parte 2 (herramienta UI, `editor_core::axiom_tool` puro
      con 5 tests + adaptador client): `AxiomTool` es una máquina de estados
      que cada axioma dirige por su FIRMA (secuencia de punto/recta); el
      client (`EditorTool::Axiom`, tecla `A`/`UiAction::ToolAxiom`) traduce
      cada clic a `push_point` (cursor snapeado con el motor completo) o
      `push_line` (`line_under_cursor`: trazo/guía/BORDE del papel más cercano
      — plegar por el borde es EL gesto común del origami), y al completar el
      axioma resuelve, RECORTA cada solución al papel y la inserta como línea
      de REFERENCIA (nunca pliegue — decisión nº3 del documento), reiniciando
      para repetir; `Esc` deshace el último clic. Panel egui O1–O7 con prompt
      del siguiente clic y estado; overlay magenta de los picks en curso.
      HECHO: 20 tests editor-core nuevos + client verde, workspace y wasm OK.
- [x] 6.7 Restricciones paramétricas. Parte 1 (módulo puro
      `editor-core::constraints`, 8 tests): lista CERRADA v1 —
      Coincident/Parallel/Perpendicular/Angle/Length/Symmetric — sobre los
      extremos de los elementos (4 variables por elemento). Solver de mínimos
      cuadrados AMORTIGUADOS (Gauss-Newton + Levenberg-Marquardt, Jacobiano
      numérico por diferencias centrales, sistema normal `(JᵀJ+λI)δ=−Jᵀr` vía
      nalgebra) — el análogo 2D de `engine::projection` pero sobre el BOCETO,
      no el plegado (por eso vive en editor-core, no contamina engine).
      Arrastre = PROYECCIÓN al espacio factible: los extremos `pinned` se
      mantienen fijos y el solver ajusta el resto (mismo patrón que
      `project_to_valid_configuration`). Estado por restricción vía RANGO del
      Jacobiano (SVD): Satisfied / Redundant (satisfecha pero linealmente
      dependiente, no añade rango) / Violated (incompatible o impedida por el
      arrastre) — nunca se fuerza un sistema sobre-determinado, se informa.
      nalgebra entra en editor-core (álgebra lineal del solver, no geometría
      del plegado). Parte 2 (integración documento + client): `constraints:
      Vec<Constraint>` en `EditorDocument` con `#[serde(default)]` (proyectos
      v1 previos cargan con lista vacía) + `add/remove/prune_constraints`; el
      PRUNE se dispara en todos los borrados (elemento, cercano, en masa,
      capa) y en `formats::load_project` — nunca queda una restricción sobre
      geometría muerta. Client: panel «Restricciones» (herramienta
      Seleccionar) con lista+estado (● verde/amarillo/rojo satisfecha/
      redundante/violada) y borrado, alta desde la selección (1 elem →
      longitud actual; 2 → paralela/perpendicular/ángulo°/coincidencia/
      simetría V-H sobre los extremos MÁS CERCANOS) y «Resolver» (solve
      global); arrastrar en Seleccionar RE-RESUELVE fijando los extremos
      movidos (`pinned_for_gesture`). HECHO: 21 tests editor-core nuevos +
      formats/client verde, workspace y wasm OK.
- [x] 6.8 Generadores. Parte 1 (módulo puro `editor-core::generators`, 8
      tests): el engine ya tiene la matemática; este módulo la ENVUELVE con
      validación de rangos y entrega un `EditorDocument` EDITABLE (no caja
      negra) — (a) Miura m×n vía `data::grammar::expand` (cols/filas 2..=4);
      (b) acordeón box-pleating vía `engine::box_pleating::accordion_strip`;
      (c) TreeMaker ESTRELLA simétrica (polígono regular lado=2·radio + árbol
      de radios iguales → `engine::molecule::universal_molecule`, N∈3..=8 todos
      válidos); (d) waterbomb n×n nuevo (diagonales+media por celda, rejilla
      interna, directo sobre papel cuadrado). Los tres primeros pasan por el
      importador de 6.1; los límites del engine se propagan como
      `GeneratorError` para el diálogo (nunca panic). Decisión v1: cada
      generador ADOPTA un documento nuevo (cada patrón define su papel); la
      fusión sobre lienzo existente y el editor de árbol libre + packing_search
      quedan para después. `data` entra como dep de editor-core. Parte 2
      (client, `generators_ui.rs`): menú «Insertar» en `ui::menu_bar` con los
      cuatro generadores; cada entrada abre una ventana egui con sus
      parámetros (DragValue con rangos = los límites del generador) y «Generar»
      deja la petición pendiente; `handle_generator` (Update) la ejecuta y
      ADOPTA el documento resultante reusando `file_io::adopt_document` (mismo
      camino que abrir un proyecto: resetea historial/selección/vista). El
      error del generador se muestra en la propia ventana (nunca panic).
      HECHO: 8 tests editor-core nuevos + client/formats verde, workspace y
      wasm OK.
- [x] 6.9 Cierre: sincronización, rendimiento y documentación. (1) CACHE de la
      validación en vivo por HUELLA (`EditorDocument::validation_hash`, u64 de
      papel + creases): el `editor_live_validation` compara un u64 por frame en
      vez del documento entero y SIN clon almacenado, y NO re-planariza cuando
      se edita algo que no afecta al CP (una guía, una referencia, una capa,
      una restricción) — más barato y más preciso. (2) FIX del generador
      waterbomb (bug de 6.8 que la puerta final destapó): la variante con AMBAS
      diagonales + línea media degeneraba en «cara acotada con área nula» para
      muchos tamaños (n=3,6,7,9,11..); la teselación clásica de UNA diagonal
      ALTERNADA en damero + línea media planariza para TODO tamaño (test que
      barre n=2..13). (3) Puerta final: `cargo test --workspace` + build wasm.
      (4) Docs: README (sección del editor profesional + crates editor-core/
      formats), ADR-0005 (undo por snapshots vs Command pattern). El ciclo
      editar→Simular 3D→volver mantiene el documento intacto POR DISEÑO (es la
      fuente de verdad; el build lo lee, no lo consume). HECHO: 3 tests
      editor-core nuevos (huella + waterbomb-todo-tamaño + documento grande
      >500 creases), workspace verde, wasm OK. **FASE 6 COMPLETA.**

## Fase 7 — Editor CP: flujo y usabilidad tipo ORIPA (COMPLETADA)

Acercar el editor 2D al flujo de ORIPA (manual en `context/oripa-UserManual.pdf`)
innovando en usabilidad y priorizando rendimiento/escalabilidad. Decisiones del
usuario: papel cuadrado + rectángulo; layout de barra compacta + menús (sin
panel derecho); rejilla configurable por familia (H/V, diagonales 45°/22.5°) con
cada cruce como vértice virtual snapeable. Subfases: 7.0 papel → 7.1 rejilla/
diagonales/snap → 7.2 colores ORIPA → 7.3 UI enfocada → 7.4 herramientas de
construcción → 7.5 cierre.

- [x] 7.0 Papel configurable (cuadrado y rectángulo). `Paper::Rect{width,height}`
      en `editor-core::document` (junto a Square/Polygon; el cuadrado conserva su
      ruta rápida `planarize(size)`, el rect planariza vía
      `planarize_with_border` con sus 4 esquinas). `with_rect_paper` y
      `set_paper` (recorta geometría y guías al nuevo bbox POR EJE, nunca borra;
      un elemento que degenere se conserva). Auditoría de usos escalares que
      asumían cuadrado: solo `snapping::{sanitize, angle_snap}` clampaban al lado
      mayor → ahora recortan por eje con `paper_extent()`; `paper_size()` ya
      devolvía `max(w,h)` y `grid_step()` da celdas cuadradas uniformes. Arm
      `Rect` en `validation_hash`. Client: panel «Papel» (radio cuadrado/rect +
      campos de tamaño; poligonal importado de solo lectura). HECHO: 2 tests
      editor-core (rect planariza, set_paper recorta), workspace verde.
- [x] 7.1 Rejilla configurable con diagonales + snap a vértices virtuales.
      Parte 1 (editor-core, 3 tests): `GridFamilies { hv, diag45, diag225 }` en
      el documento (serde default = solo H/V; viaja con el proyecto) +
      accesores; `snapping::grid_or_raw` reescrito para capturar el vértice
      virtual MÁS CERCANO entre familias activas ANALÍTICAMENTE O(1) — `hv`→
      nodos `round(v/s)·s`; `diag45`→centros de celda `(round(v/s−0.5)+0.5)·s`
      (donde se cruzan las diagonales). Modificador `any_point_on_line` (Ctrl):
      proyección al elemento visible más cercano = «cualquier punto sobre
      línea» de ORIPA (nuevo `SnapKind::OnLine`), con máxima prioridad. NOTA
      matemática: NO existe rejilla limpia a 22.5° (las líneas a 22.5° por los
      nodos son infinitas, pendiente irracional respecto al retículo) → el
      22.5° se cubre con el angle-snap al dibujar; las familias son H/V + 45°.
      Parte 2 (client): `grid_diagonals_layout_extent` (diagonales ±1 recortadas
      al papel), render por familias + `EditorGridViewRes` mostrar/ocultar;
      `draw_snap_config(doc, ctrl)` cablea Ctrl en dibujo/axiomas; panel de
      rejilla con DivNum x2/÷2, checkboxes H/V y 45°, y «Ver». HECHO: 3 tests
      editor-core + 1 client (diagonales recortadas 45°), workspace verde.
- [x] 7.2 Colores tipo ORIPA + claridad. Paleta alineada a la convención de
      ORIPA sobre el lienzo oscuro (constantes en `editor_ui.rs`): montaña ROJO
      y valle AZUL se conservan (ya coincidían con el 3D `fold_model`);
      referencia/auxiliar → GRIS neutro; corte kirigami → PÚRPURA (cross-line
      de ORIPA, antes ámbar); selección → VERDE (antes amarillo) con hover
      verde claro; borde del papel a alto contraste (equivalente del "negro
      sobre blanco"). Leyenda de colores compacta en el panel (usabilidad).
      HECHO: solo visual, client verde.
- [x] 7.3 UI enfocada en el papel (barra compacta + menús). Se retira el
      `actions_panel` derecho → máxima área de papel. Barra COMPACTA superior
      (`top_bar`) en una fila: menús Archivo/Insertar/IA/Ayuda + separador +
      controles esenciales (`toolbar`): 2D/3D `E`, herramientas D/S/A (solo en
      editor, resaltando la activa), «Simular en 3D» (rojo si rechazado, solo
      en editor), Plegar/Pausar (solo en 3D). IA (Generar/Candidato‹›/presets
      Domo/Puente) a un menú «IA» (cede pantalla al papel; «Generar»
      deshabilitado por el mismo predicado que la tecla `G`). Catálogo
      `ui_panel` reestructurado: `ButtonSpec` gana `surface: Surface`
      (Toolbar/Ia/Ayuda), `PANEL_BUTTONS`→`ACTION_CATALOG`, helper
      `actions_in(surface)`; el contrato del test pasa de "un botón por acción"
      a "una superficie primaria por acción" (`every_action_has_exactly_one_
      surface`). Command palette (Ctrl+K) sigue siendo la cara completa del
      catálogo. Color de corte en la barra de estado → púrpura (7.2). HECHO:
      client verde (contrato + palette actualizados).
- [x] 7.4 Herramientas de construcción tipo ORIPA. Parte 1 (editor-core, 5
      tests): `axioms::incenter(a,b,c)` (media ponderada por lados opuestos;
      None si degenerado) y `axioms::segment_by_value(origin,len,ángulo)`;
      `axiom_tool` generalizado — nuevo enum `Construction { Line | Segment }`
      (las rectas O1–O7 se recortan al papel, los segmentos incentro/valor no),
      `Axiom::Incenter` [P,P,P]→3 segmentos vértice→incentro y `Axiom::ByValue`
      [P] con longitud/ángulo en el propio `AxiomTool` (`set_value`);
      `solve()`→`Vec<Construction>`; `ALL` pasa a 9. Parte 2 (client): modo de
      SALIDA `AxiomOutput{Reference,Mountain,Valley}` en `EditorAxiomToolRes` +
      radio en el panel → `editor_axiom_input` inserta referencia o crease M/V
      (los modos de línea de ORIPA producen pliegues, no solo construcción);
      panel con las 9 construcciones y campos long/ángulo para «Val». Nota:
      «Línea a través del papel» = O1 + recorte con salida crease. HECHO: 5
      tests editor-core + client verde.
- [x] 7.5 Cierre. (1) RENDIMIENTO: el snap de rejilla es O(1) analítico
      (independiente del nº de elementos) y el render de rejilla es O(nº de
      divisiones), no de elementos; validación cacheada por huella (6.9). Test
      de escala (`snapping_scales_to_a_large_document`, ~600 creases: snap de
      rejilla, objeto y Ctrl completan y devuelven punto finito en papel).
      Límite conocido documentado (ADR-0006): validación en vivo durante un
      arrastre en documentos de MILES de elementos recomputa planarize (coste
      pre-existente; incremental = futuro). (2) Puerta final: `cargo test
      --workspace` + build wasm. (3) Docs: README (sección editor Fases 6–7 con
      papel/rejilla/colores/UI/construcciones ORIPA), ADR-0006 (papel
      rectángulo, rejilla por familias + snap analítico + no-22.5°, colores,
      layout barra compacta, herramientas de construcción). **FASE 7
      COMPLETA.**

## Fase 8 — Simulación física del papel (COMPLETADA)

El siguiente frente GEOMÉTRICO tras el editor: dotar al motor de simulación
física del papel real — el territorio de Freeform Origami (Tachi) y del Origami
Simulator (Ghassaei) — desarrollabilidad, energía de flexión, elasticidad
limitada y autocolisión CONTINUA. Investigación de respaldo en
`research/Informe técnico Motor de simulación física de origami en Rust.md`.
Decisión fundacional (ADR-0007): modelo **Barra-Bisagra Compliant Proyectado**
— se REUTILIZA el solver `bar_hinge_solve` y su jacobiano como esqueleto
(MERLIN, Filipov et al. 2017) en vez de sustituirlos, se añade energía de
flexión discreta (Discrete Shells, Grinspun 2003) y compliance ligera, con dos
modos: **XPBD small-steps** (Macklin, interactivo/WASM) y cuasi-estático
implícito (certificación). Coste honesto declarado por la investigación:
20–30 semanas-persona un MVP, 30–50 endurecido — es un PROGRAMA, no una subfase
de una tarde; por eso se ataca por HITOS con walking skeleton.

Los principios NO cambian: (1) toda garantía se demuestra con tests que
codifican invariantes/teoremas; (2) código propio en Rust (`nalgebra`), sin
binarios externos, corriendo en `wasm32`; (3) el arrastre NUNCA mueve un
vértice libremente — se proyecta al espacio factible; (5) solo panel delgado;
y la doctrina de nombres-contrato y límites en el tipo (`CcdIndeterminate` no
es `Safe`, igual que `local_flat_foldability_check` no es `flat_fold_check`).

**Hito A — papel elástico interactivo (8.0→8.3), SIN colisión.** Es el walking
skeleton: el mínimo demostrable y las subfases de menor riesgo.

- [x] 8.0 Estado dinámico. `engine::physics::PhysicsState` (posiciones,
      velocidades, masas por nodo) construido SOBRE la topología barra-bisagra
      que el solver ya deriva del `CreasePattern` — sin geometría nueva, solo
      metadata física (masa, longitud de referencia por barra). DoD: la masa
      total se conserva y reparte por área dual; construcción determinista desde
      un CP; el estado de reposo coincide bit a bit con el plano.
- [x] 8.1 Energías discretas + gradientes (el corazón PURO, sin integración).
      Energía métrica (stretch) por barra, flexión diédrica por arista interior
      (Discrete Shells), torsión por crease. Cada energía con su GRADIENTE
      analítico. DoD (oráculo independiente): gradiente verificado contra
      diferencias finitas centrales; fuerza interna neta = 0 en el estado
      natural; invariancia SE(3) exacta (trasladar/rotar el estado no cambia la
      energía). Sin este cimiento certificado no hay dinámica fiable.
- [x] 8.2 Integrador XPBD small-steps (modo interactivo). Predicción explícita +
      n subpasos cortos con 1 iteración de constraints cada uno (Macklin, "Small
      Steps") + proyección final; reutiliza `project_to_valid_configuration`.
      Compliance por constraint (XPBD) para controlar rigidez sin solve global.
      DoD: sin fuerzas externas ni damping, el momento lineal total se conserva;
      la energía no CRECE; un oscilador de una bisagra con masa coincide con la
      frecuencia del modelo lineal analítico. Ningún integrador promete
      conservación perfecta — se certifica lo que SÍ se sostiene.
- [x] 8.3 Desarrollabilidad (K=0). La métrica rígida (barras de panel casi
      inextensibles) es la fuerza PRINCIPAL que mantiene la isometría; el defecto
      angular `max|2π−Σα|` por vértice interior se usa SOLO como CERTIFICADO y
      criterio de convergencia, NUNCA como fuerza principal (Stein et al. 2018:
      minimizar solo el defecto produce papel arrugado no físico). DoD: fixtures
      (abanico plano, pliegue de un vértice, Miura, waterbomb) → defecto angular
      ≤ ε_K; el defecto se mantiene invariante bajo movimiento rígido; al refinar
      la malla el error no crece arbitrariamente.

**Hito B — certificación rígida (8.4).**

- [x] 8.4 Modo cuasi-estático certificado. Integrador implícito reutilizando el
      jacobiano bar-hinge para Newton con masas. DoD (el LÍMITE RÍGIDO como
      oráculo): al llevar la compliance → 0 el resultado CONVERGE a la
      configuración de `bar_hinge_solve` — un Miura plegado paso a paso sin
      elasticidad reproduce la trayectoria 1-GDL única del solver rígido, en
      posiciones y ángulos de pliegue. El puente exacto entre la física nueva y
      el motor rígido que ya existe.

**Hito C — colisión continua (8.5→8.6), la pieza más CARA y riesgosa.**

- [x] 8.5 CCD (autocolisión continua). Broad-phase = BVH de AABB BARRIDO (unión
      de la caja en t=0 y t=1, inflada por ε); narrow-phase = **Tight-Inclusion**
      (Wang et al. 2021) para vértice-cara y arista-arista, con avance
      conservativo (ACCD, Li et al. 2021) como opción rápida. NOMBRE-CONTRATO: al
      agotar el presupuesto de subdivisiones se devuelve `CcdIndeterminate`,
      JAMÁS `Safe`. DoD: sobre el benchmark adversarial de Wang et al. (grazing,
      coplanaridad, raíz doble) **CERO falsos negativos**; el estado final
      aceptado no presenta penetración (verificado por el Möller ESTÁTICO que ya
      existe — se reutiliza como oráculo, no para detectar el impacto en
      movimiento); resultado determinista (mismo build, orden fijo).
- [x] 8.6 Respuesta de contacto + arrastre protegido. Impulso normal sin fricción
      (v1); el arrastre del usuario se traduce a constraint proyectado y se
      PROTEGE con CCD antes de aceptar el paso. DoD: un arrastre nunca produce
      penetración; si el objetivo no es factible en el presupuesto, la geometría
      queda INTACTA (mismo contrato que el editor hoy); el certificado del paso
      reporta el residual respecto al objetivo del arrastre.

**Hito D — cliente y cierre (8.7→8.8).**

- [x] 8.7 Adaptador client (Bevy 0.18 / wasm32). Render del `PhysicsState`; modo
      «Simular física» junto al «Simular en 3D» rígido existente; bucle
      interactivo ajustado al presupuesto de navegador (subpasos acotados por
      frame). El módulo puro headless-testable; Bevy solo adapta. DoD: test
      headless del bucle; wasm compila; sin regresión nativa.
- [x] 8.8 Cierre: rendimiento WASM, README (sección de física) y **ADR-0007**
      (modelo compliant proyectado: barra-bisagra + flexión discreta + XPBD /
      cuasi-estático, desarrollabilidad por métrica, CCD por Tight-Inclusion, y
      todos los invariantes de certificación). DoD: `cargo test --workspace` +
      build wasm en verde.

### Fase 8.9–8.10 — el nivel POR ENCIMA del pliegue (COMPLETADA)

Motivadas por un tropiezo REAL del usuario: dibujó ocho radios en una hoja y
recibió «4M/4V, Maekawa exige diferencia 2». No era un fallo de la herramienta —
ese patrón no pliega plano y ninguna herramienta lo arregla, porque el teorema no
se negocia. Pero deja al descubierto el techo del editor: trabajar al nivel del
PLIEGUE obliga a acertar a mano con Kawasaki y Maekawa, y para un modelo complejo
(un gecko, un escarabajo) eso no es difícil: es inviable.

- [x] 8.9 Plegado por FÍSICA de patrones sin trayectoria rígida 1-GDL (`F6`), que
      es la inmensa mayoría del origami complejo. Aproximado por definición: relaja
      hacia los ángulos objetivo, no certifica nada, y lo dice.
- [x] 8.10 **Hito A — `engine::design`**: cierra el eslabón que faltaba del camino
      de Lang. `design_from_tree`: árbol → `packing_search` → polígonos activos
      (por `planar::planarize` sobre el grafo de caminos activos) → molécula
      universal → CP. Antes el empaquetado y la molécula existían pero NO estaban
      conectados; el generador «TreeMaker (estrella)» escribía el polígono activo
      a mano.
- [x] 8.10 **Hito B — editor de árbol**: `editor_core::tree_sketch` (puro) + la
      herramienta `T` del editor. Se dibuja el MUÑECO DE PALOS de la forma y el
      motor DERIVA un patrón que pliega POR CONSTRUCCIÓN. El dibujo ES el modelo:
      las longitudes se derivan de la geometría, así que el número y el dibujo no
      pueden contradecirse.

CRASH corregido en la prueba real (8.10): pulsar «Simular en 3D» sobre una HOJA
EN BLANCO tumbaba la aplicación entera. Sin creases plegables el Gram del
Jacobiano es una matriz 0×0 y nalgebra hace panic («Cannot compute the SVD of an
empty matrix»); en wasm un panic ABORTA el módulo, así que la página se quedaba
muerta. La entrada más inocente que existe era la más letal. Guarda tipada
(`RigidFoldError::NoFoldCreases`) más blindaje de los dos helpers de mínimos
cuadrados que compartían el riesgo, y un mensaje en el cliente que nombra la
causa real («no hay nada que plegar») en vez de culpar a la geometría.

COBERTURA REAL DEL DISEÑO AUTOMÁTICO, MEDIDA (`engine/tests/design_coverage_test.rs`):

| Caso | Hoy |
|------|-----|
| Estrella 4 puntas, papel cuadrado | funciona |
| Estrella 3, 5, 6, 7, 8 | FALLA |
| Árbol con ESPINA (la forma de cualquier animal) | FALLA |

El hueco es `design::active_polygons`: exige que TODA esquina de cara sea una
hoja. En un empaquetado real las caras también tienen esquinas en las ESQUINAS
DEL PAPEL sin hoja y en los CRUCES de caminos activos. La estrella de 4 sale
adelante porque pone una punta en cada esquina del cuadrado y no deja ninguna
huérfana — coincidencia de la geometría, no propiedad del algoritmo. Tratar esos
dos casos es el método de Lang §5 de verdad, y es EL trabajo que desbloquea a la
vez 3..8 puntas y el gecko.

DOS CORRECCIONES a afirmaciones anteriores de este plan y del código:

1. Se anunció que el diseño por empaquetado funcionaba «con 3..8 puntas». Falso:
   solo la de 4. El test que lo respaldaba probaba exactamente ese caso.
2. Se declaró un «hito D — ríos» sobre la premisa de que sin ríos la escala sale
   OPTIMISTA en árboles con espina. Falso, y lo desmiente la cita de Lang §6.1
   que el propio `packing.rs` tiene: la restricción es
   `|p_u − p_v| ≥ scale · pathLength(u, v)` para todo par de HOJAS, y
   `pathLength` ya recorre las aristas interiores — la anchura de la espina está
   contada. El río es una forma de DIBUJARLA, no una restricción que falte.
   Los hitos C y D, tal como se nombraron, NO son la descomposición correcta.

LÍMITES DECLARADOS (no son deuda escondida, son la frontera honesta):

- La escala del empaquetado es **cota inferior** del óptimo — el empaquetado
  óptimo es NP-duro (Demaine–Fekete–Lang).
- Sin **ríos**: para árboles con espina (cuerpo, cuello, cola — lo que hace falta
  para un gecko) la escala sale optimista. Hito D.
- Los polígonos activos deben ser **convexos**: la molécula universal lo exige
  (Bowers & Streinu). La fractura de Lang §5.2 para los no convexos es el hito C.

## Fase 9 — IA avanzada sobre el motor geométrico (PLANIFICADA)

IA generativa que COMPLEMENTA el motor, nunca lo sustituye: la IA propone, el
engine certifica con matemática dura, y nada llega a pantalla sin veredicto
(principio 1, intacto desde la Fase 0). Investigación de respaldo en
`research/Priorización de frentes.md`. El camino de mayor valor es el de
TreeMaker — imagen → árbol → empaquetado → molécula → CP — donde el ÚNICO
eslabón que la IA aporta de verdad es inferir el ÁRBOL (percepción); del árbol
al CP ya es matemática determinista implementada (`engine::tree`, `packing`,
`molecule`). Orden de inversión por valor/esfuerzo: P1 percepción → P2 GNN →
P3 búsqueda/RL → P4 difusión.

FRONTERA ARQUITECTÓNICA NUEVA que exige decisión explícita (ADR-0008): el
proyecto eligió Candle (Fase 1.3) EXACTAMENTE para no tener Python en el hot
path. La Fase 9 mantiene ese principio en INFERENCIA (Candle 0.9, CPU/WASM,
pesos en safetensors) pero admite ENTRENAMIENTO OFFLINE en Python (PyTorch +
PyG + TorchRL): Candle no entrena RL ni difusión a escala. La regla es:
arquitectura definida en PyTorch, pesos exportados a safetensors, réplica exacta
en Candle verificada con pruebas doradas (top-k, máscaras) antes del despliegue.
Entrenamiento offline SIEMPRE; el modelo NUNCA se modifica en producción en
vivo; despliegue solo tras superar métricas.

- [ ] 9.0 Infraestructura de datos + **ADR-0008** (entrenamiento offline). El
      engine ES el generador y validador de datos: dataset sintético árbol → CP
      aprovechando el pipeline determinista (topologías variadas, longitudes,
      validar con el motor, etiquetar válido/inválido con CAUSA). Captura de
      trazas con `engine_version` (las tolerancias cambian entre versiones).
      Separación de splits por topología (evita leakage). DoD: dataset
      reproducible con seed; ADR aprobado; datos versionados.
- [ ] 9.1 Percepción imagen → top-K árbol (P1, el valor real). Modelo
      image-to-graph (CNN ligera + cabezal tipo DETR con proyección MST en el
      loop, estilo TreeFormer/RelationFormer) entrenado offline, exportado a
      safetensors, inferido en `ai-service`/Candle. Genera K hipótesis con
      incertidumbre (una silueta admite varios árboles). DoD (métrica que
      importa): **DownstreamSuccess@K** — % de imágenes donde ≥1 de los top-K
      árboles genera un CP VÁLIDO al pasar por el pipeline determinista real, NO
      un F1 arbitrario. La certificación final siempre la da el motor exacto.
- [ ] 9.2 GNN sobre el grafo del CP (P2). MPNN (o graph transformer si hay
      dependencias de largo alcance) sobre el grafo vértice-crease-cara. Tareas:
      puntuar viabilidad para RANKEAR candidatos, y sugerir asignación M/V como
      HEURÍSTICO que ORDENA las variables del solver exacto — nunca lo reemplaza.
      DoD: recall de válidos en el top-k del ranking ≥95%; reducción medible de
      llamadas al engine; CERO CPs mostrados sin pasar por el validador.
- [ ] 9.3 Búsqueda / RL multiobjetivo (P3). MDP con `candidate_actions(state)`
      del engine y action-masking DURO (las inválidas a −∞ antes del softmax);
      recompensa VECTORIAL (plegabilidad, colisión, simetría, eficiencia) desde
      funciones del engine. Baselines primero (MCTS, evolución, beam — Geiger et
      al. muestran que a menudo superan a PPO), luego policy/value o GFlowNet
      para diversidad. Entrenamiento offline (envs Rust por FFI/IPC), política
      exportada a Candle. DoD: 0 acciones ilegales; supera baselines a igual
      presupuesto de llamadas (con intervalos); 0 reward-hacking (cualquier
      exploit obliga a actualizar tests); las restricciones DURAS van como
      máscaras, nunca como recompensa blanda.
- [ ] 9.4 Difusión de grafos (P4, CONDICIONAL). Solo inpainting local de un
      subgrafo (creases/M-V faltantes sobre un árbol+packing dado), guiado por
      gradiente de un surrogate GNN o por rechazo/proyección — y SOLO si
      demuestra ventaja (validez o diversidad) sobre 9.2+9.3. DoD: validez bruta
      ≥50% sin corrección; distancia de proyección pequeña (mediana <2% de
      elementos); o se DESCARTA con datos, sin vergüenza.
- [ ] 9.5 Cierre: métricas de despliegue por frente (gates offline), monitoreo
      de colapso posterior (el VAE previo dio 100% de validez con β=0.01
      OCULTANDO colapso — exigir validez ALTA *y* diversidad suficiente),
      README + ADR de resultados.
