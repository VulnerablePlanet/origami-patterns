<p align="center">
  <img src="packaging/icons/logo.png" alt="Origami Patterns" width="160" />
</p>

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
   matemática, no con "compila y se ve bien". El CI
   (`.github/workflows/ci.yml`) es la puerta de verificación.

## Estructura del repositorio

| Crate / dir     | Qué es |
|-----------------|--------|
| `engine/`       | Motor Rust: geometría, barra-bisagra, Kawasaki/Maekawa, Möller, cierre de lazos, straight skeleton, tree theory de Lang, empaquetado, **molécula universal**, orden de capas, box pleating, **cortes kirigami**, **simulación física del papel** (`physics`: XPBD, desarrollabilidad; `ccd`: colisión continua). Sin dependencias de física externas. |
| `editor-core/`  | Núcleo PURO del editor CAD (Fase 6): documento con capas/grupos/guías/referencias, selección 2D, snapping, importador CP→documento, **axiomas de Huzita-Justin**, **restricciones paramétricas** y **generadores** (Miura/acordeón/TreeMaker/waterbomb). Sin Bevy — testeable headless. |
| `formats/`      | I/O del editor (Fase 6.5): FOLD 1.2, SVG y proyecto `.origami` como string ↔ tipos, puro. |
| `client/`       | Visor 3D interactivo + **editor profesional 2D** (Bevy 0.18 + bevy_egui) → compila también a WASM. La validación física corre localmente vía `engine`. Ver [`client/README.md`](client/README.md). |
| `agent-tools/`  | Contrato para **agentes externos**: operaciones, esquemas JSON y consultas sobre el documento. Puro. |
| `mcp-server/`   | Servidor MCP local (`rmcp`, `127.0.0.1` + token) que expone `agent-tools`. Solo escritorio. |
| `agent-chat/`   | Chat integrado: bucle de agente con el modelo y la clave del usuario (los de un catálogo, compatibles con OpenAI o Anthropic, o locales). Solo escritorio. |
| `ai-service/`   | VAE en Candle (CPU): entrenamiento offline + endpoint HTTP de inferencia (`serve`). |
| `data/`         | Gramática generativa Miura-ori 1-GDL + generador de dataset sintético validado contra `engine`. |
| `persistence/`  | Persistencia PostgreSQL best-effort de las sesiones de generación del VAE. |
| `db/`           | Esquema PostgreSQL (migraciones + seed). Ver [`db/README.md`](db/README.md). |
| `docs/`         | Plan de implementación, formato de CP, gramática, ADRs. |

## Requisitos

- **Rust 1.97.1**, fijado en `rust-toolchain.toml` — la misma versión que usa
  el CI. El cliente usa Bevy 0.18.1 + bevy_egui 0.39.1 (resueltos en
  `Cargo.lock`).

  Instálalo con **rustup** desde <https://rustup.rs>. La recomendación no es
  cosmética: `rust-toolchain.toml` es una función de rustup, y solo con rustup
  la toolchain se selecciona sola al entrar al repo. Si instalas Rust con el
  instalador MSI independiente de Windows, ese archivo queda **inerte** y
  compilarás con la versión que tengas puesta a mano — que puede no ser esta.
  Comprueba cuál usas con `rustc --version`; si `rustup --version` falla, estás
  en el caso del MSI.
- **Opcional — visor web (WASM):** [Trunk](https://trunkrs.dev/). El target
  `wasm32-unknown-unknown` ya viene declarado en `rust-toolchain.toml`, así que
  rustup lo instala solo (sin rustup, no hay forma de añadirlo).
- **Opcional — persistencia:** PostgreSQL 16+, o **Docker** y usar el
  `docker-compose.yml` de la raíz (levanta Postgres con el esquema ya
  aplicado). Docker cubre solo las dependencias de servicio: el cliente se
  compila y ejecuta siempre nativo.
- En **Linux**, el build nativo del cliente necesita `libwayland-dev` (lo exige
  el enlazado, vía `rfd`); la ventana sale por X11 sin tocar features (en una
  sesión Wayland, vía XWayland). Ver el comentario de `client/Cargo.toml`. En
  Windows/macOS funciona tal cual.

## Arranque rápido

```sh
git clone <url-del-repo> origami-patterns
cd origami-patterns

# Compilar y correr toda la batería de tests (la puerta de verificación).
cargo test --workspace

# Solo el motor matemático (el grueso de la suite):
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
seleccionan domo/puente; `G` pide candidatos a la IA; `?` (tecla o botón)
abre el overlay con el mapa completo de atajos, y `Ctrl+,` los ajustes (tema, tamaño, carpeta
de proyectos y agentes). Hay también un panel de botones
on-screen para todo lo anterior. El mapa de teclas completo está en
[`client/README.md`](client/README.md).

> El visor funciona **sin** el `ai-service`: los presets domo/puente y la
> edición manual no dependen de la red. Solo la tecla `G` (generar candidatos)
> llama al servicio de inferencia.

## Editor profesional de crease patterns (Fases 6–7)

`E` entra al editor 2D tipo CAD, con un flujo cercano a **ORIPA**. Además del
dibujo con snapping, el editor ofrece:

- **Papel configurable** (Fase 7): en *Papel y vista*, forma **cuadrada**,
  **rectangular** (ancho y alto por separado) o **redonda**; redimensionar recorta
  la geometría al nuevo borde sin borrarla.
- **Papel redondo**: en *Papel y vista*. Trae su **rejilla radial** (sectores y
  anillos) y **simetría alrededor del centro** (lo que se dibuja, borra o cambia
  con `C` se repite en todas las copias, también en espejo). Por dentro es un
  polígono de 96 lados: valida, pliega y se exporta como cualquiera.
- **Pliegues curvos** en cualquier papel, con la herramienta **Curva** (`O`): un
  clic por punto, y después se retocan arrastrando sus puntos cuando se quiera.
  Una curva puede repetirse alrededor del centro y en espejo (al mover un punto se
  mueven todas sus copias), repetirse a escala hacia dentro con monte y valle
  alternos, llevar radios que cambian en cada cruce y ser el **borde del papel**.
  Una curva no pliega plana, así que no se marca como error: el 3D cierra sus pliegues
  curvando el papel, sin estirarlo ni atravesarlo, hasta donde da, y dice a qué ángulo
  llega y por qué se para. Un anillo de tramos rectos con un vértice en cada
  radio, en cambio, sí pliega plano.
- **Formas** (`U`): **cuadrado**, **círculo** o **polígono** arrastrando desde el
  centro, con imán a la rejilla. Después se estiran por una esquina, se mueven por el
  centro y se les pone medida, copias hacia dentro con monte y valle alternos, y
  pliegues del centro a las esquinas (o radios). Con la pluma de corte recortan la
  hoja, y con la simetría radial salen todas las copias de una vez.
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
  (estrella), waterbomb y, en papel redondo, estrella radial y giro, insertados como geometría **editable**.
- **Reconstruir desde una imagen** (PNG, JPG, WebP o PDF con una imagen): si no se
  puede leer tal cual, la app ofrece un **borrador** para revisar. Lee pliegues en
  cualquier ángulo, discontinuos y curvos, en papel cuadrado, rectangular, redondo
  o de otra forma. No lee fotos en perspectiva. Medidas y límites en
  [`docs/plan-importar-imagen.md`](docs/plan-importar-imagen.md). Para probarlo a mano:
  [`docs/qa-importacion.md`](docs/qa-importacion.md).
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

Cubierto por `engine/tests/physics_test.rs` y `ccd_test.rs`. Límites v1 declarados
en el ADR: contacto sin fricción. El backend web es **WebGPU** (los gizmos del
editor 2D no se renderizan bajo WebGL2).

## Instalar el editor de escritorio

Cada etiqueta `vX.Y.Z` publica en la página de Releases del proyecto un instalador
de Windows (`.exe`), un `.deb` y un AppImage de Linux, cada uno con su `.sha256`
(más un `SHA256SUMS`). Las decisiones y sus alternativas están en el
[ADR-0014](docs/adr/0014-distribucion-de-escritorio.md). El binario se llama
`origami-patterns` (`cargo run -p client` lo sigue eligiendo solo).

### Windows

- Ejecuta el instalador: es **por usuario**, no pide administrador y deja el
  programa en `%LOCALAPPDATA%\Programs\Origami Patterns`.
- **No está firmado** (sin firma de código por ahora): Windows SmartScreen mostrará
  «Windows protegió su PC». Pulsa **Más información** y luego **Ejecutar de todas
  formas**. Si quieres comprobar la descarga, compara su SHA-256 con el del
  archivo `.sha256` (`Get-FileHash <archivo>`).
- Asocia los archivos `.origami` (doble clic abre el proyecto). Para `.cp`, `.fold`,
  `.svg` y `.pdf` solo aparece «Origami Patterns» en **Abrir con**: el instalador
  NO cambia el programa predeterminado de esas extensiones.

### Linux

- **AppImage:** `chmod +x Origami*.AppImage` y ejecútalo. Al arrancar se registra
  solo (XDG) para los archivos `.origami`, `.cp` y `.fold`, y en «Abrir con» para SVG
  y PDF; si lo mueves, se reescribe la entrada en el siguiente arranque. Si tu
  sistema no tiene FUSE, lánzalo con `APPIMAGE_EXTRACT_AND_RUN=1`.
- **`.deb`:** `sudo apt install ./origami-patterns_<versión>_amd64.deb` (con el
  `./`, para que apt resuelva las dependencias). Requiere glibc 2.35 o superior:
  Ubuntu 22.04+, Debian 12+, Fedora 36+ (el AppImage también).
- La ventana usa X11; en una sesión Wayland corre vía XWayland.

### Datos, registros y desinstalación

- **Registros** (un archivo por arranque, se conservan los últimos 10; ahí queda
  también la traza de un pánico): `%LOCALAPPDATA%\Origami Patterns\logs` en Windows
  y `~/.local/state/Origami Patterns/logs` en Linux (`$XDG_STATE_HOME`; si no existe
  cae a `~/.local/share`). En release de Windows no se abre ninguna consola.
- **Proyectos y configuración:** ver el [ADR-0013](docs/adr/0013-almacen-local-de-proyectos.md)
  (por defecto `%APPDATA%\Origami Patterns\proyectos`; `config.json` en el
  directorio de configuración del sistema).
- **Desinstalar NO borra proyectos, `config.json`, caché ni registros**: solo el
  programa y sus claves de registro.

### Abrir archivos desde el sistema

`origami-patterns <archivo>` (o doble clic / «Abrir con») acepta `.origami`, `.cp`,
`.fold`, `.svg` y `.pdf`. Un `.origami` que sea
`<carpeta de proyectos>/<uuid>/project.origami` se abre como proyecto (en solo
lectura si otra instancia lo tiene abierto). Cualquier otro archivo se **importa**
como una copia, igual que arrastrarlo; si es uno solo y crea un proyecto, se abre
y se avisa de que es una copia. Con varios archivos no se abre ninguno: salen
destacados en la lista.

### Aviso de versión nueva

Al arrancar, el editor de escritorio consulta una vez a `api.github.com` cuál es la
última Release del repositorio; si es más nueva, la pantalla de proyectos muestra un aviso
con «Ver la versión» y «No avisar de esta»; no caduca solo (si llega con el editor
abierto, espera a que vuelvas a la lista) y cerrarlo con la X solo lo oculta hasta el
próximo arranque. **En una primera ejecución, sin
configuración guardada, el aviso está activo** y hay esa petición. Para desactivarlo:
la casilla **«Avisar de versiones nuevas»** de Ajustes, «Proyectos», o
`ORIGAMI_NO_UPDATE_CHECK=1` (cualquier valor la apaga salvo vacío, `0` o `false`).
Si no hay red o la respuesta no es válida, no se avisa de nada. La web no lo
incluye. La descarga verificada y la autoactualización firmada (etapas 2 y 3) están
solo documentadas en el ADR-0014.

### Usar el editor desde Claude Code, Codex o Antigravity

El editor de escritorio puede ser un **servidor MCP** local: la herramienta que ya uses lee y
edita el proyecto abierto, y ves cada cambio en el lienzo (ADR-0017).

1. Abre un proyecto y ve a **Ajustes, «Agentes»** (el icono del robot en la barra). Marca «Permitir agentes en este equipo»
   (viene apagado).
2. Pulsa «Copiar» junto a tu herramienta y pega el texto donde indica. Solo hace falta una vez.
3. Pídele, por ejemplo: «diseña un ciervo con cuernos», «dibuja un Miura de 3×3 y compruébalo» o
   «calcula montes y valles». El esqueleto de la figura queda en la pestaña Árbol para retocarlo.

Cada llamada es UN Ctrl+Z. El agente puede leer (`get_document`), dibujar y editar
(`edit_document`), generar (`generate_pattern`, `design_from_tree`), dibujar solo el árbol
de una figura para revisarlo (`sketch_figure`), sacar el esqueleto de una imagen (`draw_tree`), asignar montes y valles
(`assign_folds`), comprobar (`validate`), deshacer (`history`) y simular (`simulate_3d`). No
puede abrir archivos ni otros proyectos.

El texto copiado lleva una clave: no lo compartas ni lo subas a un repositorio. «Cambiar la
clave» desconecta a todos. La configuración está en `agents.json`, junto a `config.json`.

### Chat dentro del editor

El botón del bocadillo, en la barra, abre un chat que dibuja y diseña en el proyecto abierto
(ADR-0018, 0019 y 0020). Solo escritorio. El modelo lo pones tú, en Ajustes, «Modelos», «Añadir proveedor»:

- **Proveedor conocido:** eliges uno de la lista (Anthropic, OpenAI, Google Gemini, DeepSeek,
  OpenRouter, Mistral, Groq, Ollama, LM Studio…) y pegas su clave. Los modelos se buscan solos. Se
  paga a cada proveedor según el uso; los que corren en tu equipo son gratis y no piden clave.
- **ChatGPT:** usa tu plan Plus o Pro, sin clave. Pulsa «Continuar con ChatGPT» y termina en el
  navegador. Cuenta para los límites de tu plan.
- **API personalizada:** cualquier dirección compatible con OpenAI o con Anthropic.

La suscripción de Claude no se puede usar en este chat: Anthropic no lo permite a otras aplicaciones.
Quien la tenga puede conectar su Claude Code (apartado anterior).

El modelo tiene que saber usar herramientas. Los locales, además, cargarse con 32 mil tokens de
contexto o más. Sin proveedor, modelo o clave el chat se abre igual y dice qué falta, pero no envía.

**De una imagen a un patrón.** En la pestaña Árbol, «Imagen de referencia», pon una foto o un dibujo
(PNG, JPG o WebP) y pulsa «Proponer el esqueleto»: el chat se abre con la imagen lista y no se manda
hasta que pulses Enviar. El modelo tiene que admitir imágenes. Corrige el esqueleto encima de la
imagen y pulsa «Generar patrón 2D». Sin chat, puedes calcarlo a mano. La imagen no se guarda con el
proyecto.

Pide lo que quieras: «diseña un zorro con la cola larga». Cada cambio es UN Ctrl+Z. Se cambia de
modelo en el propio chat sin perder la conversación. Con `/` salen los comandos (`/diseñar`,
`/comprobar`, `/corregir`, `/asignar`, `/explicar`, `/modelo`…). Para adjuntar imágenes o patrones,
usa el clip, suéltalos sobre la ventana o pégalos con Ctrl+V.

Las claves y la sesión de ChatGPT se guardan en el almacén de credenciales del sistema. Lo que escribas, lo que adjuntes y
el patrón abierto se envían al proveedor elegido. Las pruebas no usan la red.

### «Generar con IA» en el escritorio

Un build **release** de escritorio sin `ORIGAMI_INFERENCE_ENDPOINT` (variable de
tiempo de compilación) **oculta** la generación con IA: sin botón «Generar», sin
tecla `G` y sin ninguna petición de red. Los builds de debug conservan
`http://127.0.0.1:8080/infer`, y la web fija `/infer`. Los instaladores del CI no
definen la variable, así que no traen IA.

## Publicar un release (mantenedores)

1. Sube la versión en `[workspace.package].version` del `Cargo.toml` raíz.
2. Crea la etiqueta **`vX.Y.Z` igual a esa versión** y súbela. Solo `v` más tres
   números crea pipeline; el job `release:check-tag` falla ANTES de empaquetar si la
   etiqueta no coincide con la versión.
3. El workflow `.github/workflows/release.yml` se dispara SOLO con esa etiqueta y
   ejecuta `check-tag` (falla ANTES de empaquetar si la etiqueta no coincide con la
   versión), `licenses` (genera `THIRD_PARTY_LICENSES.html` con cargo-about contra la
   lista de licencias aceptadas de `packaging/about/about.toml`), `package-windows`,
   `package-linux` (en un contenedor `ubuntu:22.04`, para que el binario no pida una
   glibc más nueva que la 2.35) y `publish`, que crea la Release como borrador, sube
   los paquetes y las sumas (`.sha256` y `SHA256SUMS`) y SOLO entonces la publica. Si
   `publish` falla, la Release queda en borrador y `releases/latest` no cambia. No
   corren los jobs de prueba: eso es `ci.yml`.
4. No hace falta ningún token: `publish` usa el `GITHUB_TOKEN` del propio workflow, con
   `contents: write` solo en ese job.

**Antes de publicar:** la lista de pruebas está en [`docs/qa-version.md`](docs/qa-version.md).

**Ensayo sin publicar:** Actions → *release* → *Run workflow* sobre una rama (o
`gh workflow run release.yml --ref <rama>`). No tiene entradas y NUNCA publica:
`check-tag` y `publish` se omiten, y los `.exe`, `.deb`, AppImage y `.sha256` quedan
como artefactos de la ejecución (se borran a los 7 días).

**Dónde vive el código.** GitHub (`VulnerablePlanet/origami-patterns`) es la fuente de
verdad: ahí están los issues, los PR y el CI. GitLab queda como ESPEJO de solo
lectura (no archivado): no se empuja a él a mano.

## Licencia

Apache-2.0 (archivo [`LICENSE`](LICENSE)). Las licencias de las dependencias
llegan en `THIRD_PARTY_LICENSES.html`, que genera el CI de release (cargo-about)
y se instala junto al programa; no se versiona en el repositorio.

## Pila completa en local (visor + IA + base de datos)

Los tres componentes son independientes; levántalos solo si necesitas la
generación por IA con persistencia.

### 1. Base de datos (opcional)

Con Docker — arranca con el esquema y el seed ya aplicados:

```sh
docker compose up -d
export DATABASE_URL=postgres://origami:origami@localhost:5432/origami
```

`docker compose up -d` levanta **solo** PostgreSQL 16 (la misma versión que el
CI). Las migraciones de `db/migrations/` y el `seed.sql` se aplican solos en el
primer arranque vía `docker-entrypoint-initdb.d`.

> Esos scripts corren **únicamente con el volumen vacío**. Si cambias una
> migración, hace falta `docker compose down -v` para que se vuelvan a aplicar.
> Es la semántica de Postgres, no un fallo de la configuración.

Sin Docker, contra un PostgreSQL 16 propio:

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

En contenedor (levanta también la base de datos y las conecta entre sí):

```sh
docker compose --profile ai up -d --build
```

Espera un `./checkpoints` ya entrenado: se monta en solo-lectura, **nunca** se
hornea en la imagen — es un artefacto entrenado, no versionado.

> Si lo lanzas con `docker run` a mano, pasa **`--host 0.0.0.0`**. El default de
> `serve` es `127.0.0.1`, que dentro de un contenedor escucha solo en el
> loopback del propio contenedor: el puerto publicado no llega a nadie y el
> servicio parece caído sin estarlo. El `docker-compose.yml` ya lo hace por ti.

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

`cargo test --workspace` corre toda la matemática. El workflow
`.github/workflows/ci.yml` además:

- compila `client` a `wasm32-unknown-unknown` (puerta de compatibilidad web);
- corre los tests de integración de `persistence` contra un PostgreSQL real
  (con `DATABASE_URL`; sin ella esos tests se saltan solos);
- aplica migración + seed + migración inversa de `db/` contra un Postgres
  efímero.

## Documentación

- `docs/plan.md` — plan de implementación por fases (0-8 completadas, 9
  planificada) con la justificación de cada decisión.
- `docs/cp-format.md` — el formato JSON de un crease pattern.
- `docs/grammar-three-units.md` — la gramática generativa Miura-ori 1-GDL.
- `docs/analytic-degree4.md` — la relación analítica del vértice de grado 4.
- `docs/adr/0001-maekawa-scope.md` — alcance de la comprobación de Maekawa.
- `docs/adr/0017-agentes-externos-por-mcp.md` — agentes externos por MCP.
- `docs/adr/0018-chat-integrado.md` — chat integrado con la clave del usuario.
- `docs/adr/0019-proveedores-de-modelos.md` — cualquier modelo en el chat, adjuntos y comandos.
- `docs/adr/0020-continuar-con-chatgpt.md` — el plan de ChatGPT en el chat, sin clave.
- `docs/adr/0021-plegado-de-curvas.md` — el 3D de los pliegues curvos, sin estirar el papel.

## Estado

Fases **0 a 8 completadas** y verificadas por tests: motor de origami
computacional (Fase 5, incluida la molécula universal, el orden de capas y el
box pleating), editor profesional de crease patterns (Fases 6-7) y simulación
física del papel (Fase 8). La **Fase 9** (IA avanzada sobre el motor
geométrico) está planificada, no implementada.

El detalle fase por fase, con la justificación de cada decisión y los callejones
sin salida descartados por medición, está en [`docs/plan.md`](docs/plan.md).

> El número exacto de tests lo da `cargo test --workspace`. Este README no lo
> fija a propósito: las cifras que vivían aquí a mano (258 en `engine`, 46 en
> física) quedaron obsoletas sin que nadie lo notara.
