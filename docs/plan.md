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
   (`.gitlab-ci.yml`) es la puerta de verificación.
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

## Fase 1 — Gramática generativa + dataset sintético + VAE → issue #2
Gramática "principle of three units" documentada ANTES de generar; dataset de
CPs 1-GDL; VAE sobre el dataset; métrica: % de decodificaciones que pasan
Fase 0 sin post-procesado. Candidatos inválidos también se persisten (dataset
futuro). Inspiración de action-masking de RoriEnv reimplementada en Rust,
nunca como dependencia Python en el hot path.

## Fase 2 — Cliente Bevy/WASM + interacción 3D constraint-based → issue #3
Adenda de interacción mapeada como tareas 2.0–2.8 en el issue:
- 2.0 (PRECONDICIÓN) `project_to_valid_configuration` en `/engine`, validada
  con `engine/tests/projection_test.rs` ANTES de cualquier gizmo/UI.
- 2.1 Cámara estándar de industria: orbit (botón medio / Alt+izq), pan
  (Shift+medio), zoom-to-cursor, frame selection; presets Blender/Maya/CAD.
- 2.2 Picking con hover highlight; multiselección Shift+click.
- 2.3 Gizmo de rotación restringido al eje de la bisagra (nunca gizmo libre).
- 2.4 Drag por mínimos cuadrados sobre el Jacobiano + slider de % de plegado.
- 2.5 Feedback Möller en tiempo real: resaltado + frenado suave.
- 2.6 Vista dual 2D/3D con transición interpolada sin perder estado.
- 2.7 Undo/redo sobre `FoldState`, nunca sobre transforms de Bevy.
- 2.8 Integración con ai-service (validación local obligatoria).

## Fase 3 — MVP web deployable → issue #4
Selección de domo/puente predefinidos → CP validado + animación de plegado;
mesh custom después. Deploy: WASM estático + ai-service + PostgreSQL.
