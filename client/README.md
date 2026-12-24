# client — visor 3D (Bevy)

Visor 3D interactivo de crease patterns rígidamente plegables (Bevy 0.18,
`default-features = false`). Arquitectura y módulos: ver el doc-comment de
[`src/lib.rs`](src/lib.rs).

La interfaz tiene tres pestañas (Árbol, Patrón 2D y Vista 3D), una barra de herramientas
flotante a la izquierda del lienzo y las propiedades a la derecha. `Ctrl+,` abre los ajustes
(tema, tamaño, carpeta de proyectos y agentes), `Ctrl+K` busca cualquier acción y `?` muestra
los atajos. Cada botón dispara EXACTAMENTE el mismo camino de código que su atajo (catálogo
puro en `src/ui_panel.rs`, adaptador Bevy en `src/ui.rs`). Los colores salen siempre del tema
(`src/theme.rs`; los propios, `src/theme/custom.rs`) y los iconos de `src/icons.rs`.

Para revisar el diseño sin abrir la aplicación, `cargo test -p client --test screens --
--ignored` deja capturas de cada pantalla en `target/screens/` (solo la interfaz: el papel y el
3D los pinta la GPU).

## Build nativo (desarrollo/tests)

```sh
cargo run -p client      # ventana nativa
cargo test -p client     # lógica pura, sin ventana (lo mismo que corre `client:test` en el CI)
```

## Binario e instaladores de escritorio

El binario de escritorio se llama **`origami-patterns`** (`[[bin]]` de
`Cargo.toml`; el paquete sigue siendo `client`, y `index.html` no declara
`data-target-name` porque rompe `trunk build`). Se empaqueta con
`cargo packager` 0.11.8 a partir de `[package.metadata.packager]` de este
`Cargo.toml` (NSIS por usuario con la plantilla `../packaging/nsis/installer.nsi`;
`.deb` con `../packaging/linux/origami-patterns.desktop`; AppImage). El empaquetado
solo corre en el CI al empujar una etiqueta `vX.Y.Z`: no se compila en release en
local. Instalación, registros, «Abrir con», el aviso de versión
(`ORIGAMI_NO_UPDATE_CHECK=1`) y cómo publicar un release: ver el
[README raíz](../README.md#instalar-el-editor-de-escritorio) y el
[ADR-0014](../docs/adr/0014-distribucion-de-escritorio.md).

Argumentos de arranque: `cargo run -p client -- <archivo>` acepta `.origami`,
`.cp`, `.fold`, `.svg` y `.pdf` (el mismo camino que el doble clic).

## Deploy web estático (WASM) — Fase 3.4

El crate compila a `wasm32-unknown-unknown` para desplegarse como sitio
estático (sin backend propio; el `ai-service` se consume aparte vía HTTP).
El bundling lo hace [Trunk](https://trunkrs.dev/), que compila el crate a
wasm, genera el glue de `wasm-bindgen` e inyecta ambos en `index.html`.

### Requisitos (una vez)

```sh
rustup target add wasm32-unknown-unknown   # si no está ya instalado
cargo install trunk
```

### Servir en local (con recarga en caliente)

Desde `client/` (donde viven `index.html` y `Trunk.toml`):

```sh
cd client
trunk serve
```

Sirve en `http://127.0.0.1:8081` y reconstruye al detectar cambios en
`src/` (8081 y no 8080 para no colisionar con el `ai-service`, que escucha
en 8080 — donde el `INFERENCE_ENDPOINT` por defecto busca `/infer`).

### Build de deploy

```sh
cd client
# La URL del endpoint /infer del ai-service se fija en tiempo de build.
# En un deploy mismo-origen (WASM y ai-service tras el mismo host/proxy):
ORIGAMI_INFERENCE_ENDPOINT=/infer trunk build --release
```

`ORIGAMI_INFERENCE_ENDPOINT` (Fase 3.5) configura a qué URL llama la tecla `G`
para pedir candidatos del VAE. Si se omite, un build de debug usa el default de
desarrollo (`http://127.0.0.1:8080/infer`) y un build web usa `/infer`
(mismo origen); un build **release de escritorio** sin la variable NO tiene IA
(sin botón «Generar», sin tecla `G`, sin peticiones). Se resuelve con
`option_env!` al compilar, así que omitirla nunca rompe el build. Para producción, apúntala a la URL real del
`ai-service` (típicamente `/infer` mismo-origen tras un reverse proxy, evitando
así incluso el preflight CORS).

Genera `client/dist/`: `index.html` + el `.wasm` optimizado + el JS de
`wasm-bindgen`. Ese directorio `dist/` es el artefacto a desplegar en
cualquier hosting estático (GitHub Pages, Netlify, S3+CloudFront, nginx
sirviendo un directorio, etc.) — no requiere servidor con estado ni
runtime de Node/Rust en producción.

Si la web vive en una SUBCARPETA del dominio hay que decirlo al compilar
(`trunk build --release --public-url /origami-patterns/`) o la página queda en blanco.

**Publicarla (beta):** `.github/workflows/web.yml`, solo a mano y solo desde `main`:
`gh workflow run web.yml --ref main`. No subas un `dist/` hecho en tu equipo: el `.wasm` lleva
dentro rutas con tu nombre de usuario.

### Notas de la portabilidad WASM (Fase 3.4)

- **Features de Bevy por target**: `client/Cargo.toml` bifurca las features
  de Bevy. La tabla `[dependencies.bevy]` (sin condición de target) trae el
  set común; `multi_threaded` se añade SOLO en nativo
  (`cfg(not(target_arch = "wasm32"))`, pools de hilos vía `std::thread` +
  atomics, no soportado en `wasm32-unknown-unknown` sin atomics) y
  `webgl2` SOLO en wasm (`cfg(target_arch = "wasm32")`, backend de render
  WebGL2 — imprescindible para pintar en el navegador).
  IMPORTANTE: la tabla base de `bevy` en `[dependencies]` no es cosmética —
  los derive macros de Bevy (`#[derive(Resource)]`, etc.) detectan la ruta
  del crate (`bevy::ecs` vs. `bevy_ecs` crudo) inspeccionando en tiempo de
  compilación únicamente las tablas `[dependencies]`/`[dev-dependencies]`
  del `Cargo.toml` (`BevyManifest` en `bevy_macro_utils`). Si `bevy`
  viviera solo en tablas `[target.'cfg(...)'.dependencies]`, esa detección
  falla y el build revienta con "unresolved module or unlinked crate
  `bevy_ecs`" en cualquier target, incluido el nativo.
- **`getrandom` en wasm**: `data` arrastra `rand 0.8` → `getrandom 0.2`, que
  en `wasm32-unknown-unknown` no compila sin un backend explícito. Se
  declara `getrandom = { version = "0.2", features = ["js"] }` solo para el
  target wasm (delega en `crypto.getRandomValues` del navegador).
- **Fixtures**: se embeben con `include_str!` — no hay lectura de
  filesystem en runtime, así que no necesitan tratamiento especial en wasm.
- **Entry point**: `client/src/main.rs` ya existía como binario nativo
  (`App::new().add_plugins(DefaultPlugins...).add_plugins(ClientPlugin).run()`);
  se reutiliza tal cual para wasm — Bevy (vía `bevy_winit` + `webgl2`)
  crea el `<canvas>` en el navegador y maneja el bucle de eventos sin
  necesidad de un `main` diferenciado por target.

## CI

El cliente tiene sus puertas en `.github/workflows/ci.yml` (la versión de Rust la
fija `rust-toolchain.toml`, que cada job instala con `rustup`; no hay `latest`):
`client-test` (`cargo test -p client`), `lint-clippy-client`
(`cargo clippy -p client --all-targets -- -D warnings`) y `client-wasm-build`, que
valida SOLO que el crate compila a wasm (no requiere `trunk` ni genera artefactos de
deploy — eso es un pipeline aparte):

```yaml
client-wasm-build:
  runs-on: ubuntu-24.04
  steps:
    - uses: actions/checkout@<sha>
    - run: rustup toolchain install   # instala lo que fija rust-toolchain.toml
    - run: cargo build --target wasm32-unknown-unknown -p client
```

(Extracto simplificado: la definición real, con su caché, está en `.github/workflows/ci.yml`.)
