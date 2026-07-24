# origami-patterns

Plataforma de generación de **crease patterns rígidamente plegables** asistida
por IA. El alcance está deliberadamente acotado: aproximar UNA forma 3D simple
predefinida (un domo o un puente de baja complejidad poligonal). **No** es
diseño inverso genérico (forma arbitraria → crease pattern) — eso es
investigación abierta.

Todo se implementa en Rust, sin binarios externos: la validación física es
código propio. Un crease pattern generado por la IA **nunca** se muestra sin
antes pasar por las restricciones matemáticas duras del motor.

## Principios no negociables

1. **Validación primero.** Todo CP se valida contra Kawasaki, Maekawa
   (ver `docs/adr/0001-maekawa-scope.md`), rigid-foldability barra-bisagra con
   cierre de lazos e intersección de triángulos (Möller 1997) ANTES de
   mostrarse.
2. **Matemática propia.** La validación vive en `/engine` (Rust puro); las
   herramientas externas son solo referencia conceptual.
3. **Arrastre restringido.** El ratón nunca mueve un vértice libremente en 3D:
   todo movimiento se proyecta al subespacio de configuraciones válidas
   (`project_to_valid_configuration`).
4. **HECHO = tests.** Cada fase se cierra con tests que demuestran la garantía
   matemática, no con "compila y se ve bien". El CI (`.gitlab-ci.yml`) es la
   puerta de verificación.

## Estructura del repositorio

| Crate / dir     | Qué es |
|-----------------|--------|
| `engine/`       | Motor Rust: geometría, barra-bisagra, Kawasaki/Maekawa, Möller, cierre de lazos, straight skeleton, tree theory de Lang, empaquetado, **molécula universal**, orden de capas, box pleating, **cortes kirigami**, **simulación física del papel** (`physics`: XPBD, desarrollabilidad; `ccd`: colisión continua). Sin dependencias de física externas. |
| `editor-core/`  | Núcleo PURO del editor CAD (Fase 6): documento con capas/grupos/guías/referencias, selección 2D, snapping, importador CP→documento, **axiomas de Huzita-Justin**, **restricciones paramétricas** y **generadores** (Miura/acordeón/TreeMaker/waterbomb). Sin Bevy — testeable headless. |
| `formats/`      | I/O del editor (Fase 6.5): FOLD 1.2, SVG y proyecto `.origami` como string ↔ tipos, puro. |
| `client/`       | Visor 3D interactivo + **editor profesional 2D** (Bevy 0.18 + bevy_egui) → compila también a WASM. La validación física corre localmente vía `engine`. Ver [`client/README.md`](client/README.md). |
| `ai-service/`   | VAE en Candle (CPU): entrenamiento offline + endpoint HTTP de inferencia (`serve`). |
| `data/`         | Gramática generativa Miura-ori 1-GDL + generador de dataset sintético validado contra `engine`. |
| `persistence/`  | Persistencia PostgreSQL best-effort de las sesiones de generación del VAE. |
| `db/`           | Esquema PostgreSQL (migraciones + seed). Ver [`db/README.md`](db/README.md). |
| `docs/`         | Plan de implementación, formato de CP, gramática, ADRs. |

## Requisitos

- **Rust estable** (el proyecto se construye con la toolchain 1.94.x; el cliente
  usa Bevy 0.18, que es la última versión compatible con esa toolchain).
  Instálalo desde <https://rustup.rs>.
- **Opcional — visor web (WASM):** el target `wasm32-unknown-unknown` y
  [Trunk](https://trunkrs.dev/).
- **Opcional — persistencia:** PostgreSQL 16+.
- En **Linux**, el build nativo del cliente necesita añadir la feature de
  ventana de Bevy (`x11` o `wayland`) — en Windows/macOS funciona tal cual.

## Arranque rápido

```sh
git clone <url-del-repo> origami-patterns
cd origami-patterns

# Compilar y correr toda la batería de tests (la puerta de verificación).
cargo test --workspace

# Solo el motor matemático (258 tests):
cargo test -p engine
```

`cargo test --workspace` es lo que corre el CI; si pasa, el proyecto está sano.

## Ejecutar el visor 3D (para el usuario final)

El artefacto de cara al usuario es el visor de `client`. Dos formas de correrlo:

### Ventana nativa (recomendado para desarrollo)

```sh
cargo run -p client
```

### En el navegador (WASM)

```sh
# Una sola vez:
rustup target add wasm32-unknown-unknown
cargo install trunk

# Servir con recarga en caliente (desde el directorio client/):
cd client
trunk serve      # http://127.0.0.1:8081
```

**Controles principales:** orbitar con arrastre; `Espacio` pliega/despliega;
la rueda del ratón pliega paso a paso (`Ctrl`+rueda hace zoom); `1`/`2`
seleccionan domo/puente; `G` pide candidatos a la IA; `H` (o el botón `?`)
abre el overlay con el mapa completo de atajos. Hay también un panel de botones
on-screen para todo lo anterior. El mapa de teclas completo está en
[`client/README.md`](client/README.md).

> El visor funciona **sin** el `ai-service`: los presets domo/puente y la
> edición manual no dependen de la red. Solo la tecla `G` (generar candidatos)
> llama al servicio de inferencia.

## Editor profesional de crease patterns (Fases 6–7)

`E` entra al editor 2D tipo CAD, con un flujo cercano a **ORIPA**. Además del
dibujo con snapping, el editor ofrece:

- **Papel configurable** (Fase 7): cuadrado o rectángulo, tamaño ajustable;
  redimensionar recorta la geometría al nuevo borde sin borrarla.
- **Rejilla de construcción por familias** (Fase 7): H/V y **diagonales 45°**;
  cada cruce es un vértice virtual snapeable (nodos y centros de celda), con
  DivNum ×2/÷2. **Ctrl** snapea a cualquier punto de la línea más cercana (como
  ORIPA). El snap es analítico O(1) — no depende del nº de elementos.
- **Colores tipo ORIPA**: montaña rojo, valle azul, auxiliar gris, corte
  púrpura, selección verde, con leyenda en el panel.
- **Herramientas** (`D` dibujar · `S` seleccionar · `A` axiomas): selección
  multi-elemento, mover/transformar/reflejar, agrupar, copiar/pegar, inspector
  numérico, capas, guías y reglas, viewport con zoom-al-cursor y paleta de
  comandos (`Ctrl+K`).
- **Cortes kirigami** (pluma `X`): frontera libre por cirugía topológica.
- **Construcciones tipo ORIPA** (`A`): axiomas de Huzita-Justin (O1–O7),
  incentro de triángulo y entrada por valor (longitud+ángulo). Cada una genera
  una línea de **referencia** o directamente un **pliegue** montaña/valle.
- **UI enfocada en el papel** (Fase 7): barra compacta con lo esencial (2D/3D,
  herramienta, Simular en 3D) y el resto (IA, presets, generadores) en menús;
  sin panel lateral que reste espacio al lienzo.
- **Restricciones paramétricas**: paralela, perpendicular, ángulo, longitud,
  coincidencia y simetría, con solver de mínimos cuadrados amortiguados;
  arrastrar re-resuelve fijando lo movido.
- **Generadores** (menú *Insertar*): Miura, acordeón box-pleating, TreeMaker
  (estrella) y waterbomb, insertados como geometría **editable**.
- **Proyectos y I/O**: proyecto `.origami`, import/export FOLD 1.2, export SVG,
  autoguardado con recuperación (nativo: archivo; web: `localStorage`).
- **«Simular en 3D»** (`Enter`): valida el patrón (Kawasaki/Maekawa/rigidez),
  reporta las violaciones localizándolas en el lienzo, y abre la vista 3D
  manteniendo el documento intacto al volver.

Toda la lógica del editor vive en el crate PURO `editor-core` (testeable
headless); `client` solo la adapta a Bevy/egui. Decisiones de diseño en
`docs/adr/000{2,3,4,5,6}-*.md`.

## Simulación física del papel (Fase 8)

Además del plegado RÍGIDO 1-GDL (`bar_hinge`), el motor simula el papel como
superficie casi-desarrollable con elasticidad limitada — el territorio de
Freeform Origami. Vive en `engine::physics` (+ `engine::ccd`), PURO y
headless-testable; `client` solo lo adapta (modo «Simular física», tecla `F5`,
en el visor 3D). Modelo **barra-bisagra compliant proyectado** (ADR-0007):

- **Energías** de estiramiento (barras) y flexión diédrica (Discrete Shells),
  con gradiente analítico verificado contra diferencias finitas.
- **Integrador XPBD small-steps**: momento conservado, energía acotada, y un
  oscilador de una barra reproduce la frecuencia analítica √(k/m).
- **Desarrollabilidad** por métrica rígida; el defecto angular es el CERTIFICADO
  (isometría → defecto 0; detecta el estiramiento).
- **Límite rígido**: el modo cuasi-estático converge a `bar_hinge_solve`.
- **Colisión continua (CCD)** por avance conservativo (ACCD) + broad-phase por
  **BVH** de AABB barrido (equivalente a fuerza bruta, O(n²)→~O(n log n)): caza el
  *tunneling* que los chequeos estáticos pierden, sin falsos negativos; el arrastre
  se protege con CCD y nunca penetra.

46 tests (`engine/tests/physics_test.rs`, `ccd_test.rs`). Límites v1 declarados
en el ADR: contacto sin fricción. El backend web es **WebGPU** (los gizmos del
editor 2D no se renderizan bajo WebGL2).

## Pila completa en local (visor + IA + base de datos)

Los tres componentes son independientes; levántalos solo si necesitas la
generación por IA con persistencia.

### 1. Base de datos (opcional)

```sh
export DATABASE_URL=postgres://usuario:password@localhost:5432/origami
psql "$DATABASE_URL" -f db/migrations/0001_init.up.sql
psql "$DATABASE_URL" -f db/seed.sql
```

Detalles del esquema y las decisiones de diseño: [`db/README.md`](db/README.md).

### 2. Dataset + entrenamiento del VAE

```sh
# Genera un dataset sintético validado (una muestra JSONL por línea):
cargo run -p data --bin generate -- --seed 42 --count 1000 --out dataset.jsonl

# Entrena el VAE en CPU y guarda el mejor checkpoint:
cargo run -p ai-service --bin train -- --data dataset.jsonl --epochs 100 --out ./checkpoints

# (Opcional) muestrea vectores del prior y mide qué % pasa la validación:
cargo run -p ai-service --bin sample   -- --checkpoint ./checkpoints --count 200 --out samples.jsonl
cargo run -p data       --bin evaluate -- --in samples.jsonl
```

### 3. Servidor de inferencia

```sh
# Escucha en 127.0.0.1:8080; expone GET /health y POST /infer.
# Si DATABASE_URL está presente, registra cada corrida en PostgreSQL
# (best-effort; el endpoint funciona igual sin ella).
cargo run -p ai-service --bin serve -- --checkpoint ./checkpoints
```

El servicio es **untrusted por diseño**: el cliente SIEMPRE re-valida los
candidatos contra `engine` antes de usarlos.

### 4. Conectar el visor

En modo nativo o WASM, la tecla `G` llama al `/infer` del `ai-service`. El
visor WASM (`trunk serve`, puerto 8081) apunta por defecto al `ai-service` en
8080; el `fetch` cross-origin funciona gracias al CORS permisivo del endpoint.
Para fijar otra URL en un build de deploy:

```sh
cd client
ORIGAMI_INFERENCE_ENDPOINT=/infer trunk build --release
```

## Tests y CI

`cargo test --workspace` corre toda la matemática. El pipeline
(`.gitlab-ci.yml`) además:

- compila `client` a `wasm32-unknown-unknown` (puerta de compatibilidad web);
- corre los tests de integración de `persistence` contra un PostgreSQL real
  (con `DATABASE_URL`; sin ella esos tests se saltan solos);
- aplica migración + seed + migración inversa de `db/` contra un Postgres
  efímero.

## Documentación

- `docs/plan.md` — plan de implementación por fases (todas completadas) con la
  justificación de cada decisión.
- `docs/cp-format.md` — el formato JSON de un crease pattern.
- `docs/grammar-three-units.md` — la gramática generativa Miura-ori 1-GDL.
- `docs/analytic-degree4.md` — la relación analítica del vértice de grado 4.
- `docs/adr/0001-maekawa-scope.md` — alcance de la comprobación de Maekawa.

## Estado

Todas las fases del plan (0 a 5.8) están completadas y verificadas por tests.
