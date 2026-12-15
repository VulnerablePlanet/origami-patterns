# ADR-0010 — Un proyecto, dos artefactos: shell web (SvelteKit) y editor (Bevy/WASM)

- **Estado:** aceptada (2026-09-01; enmendada el 2026-09-05 — los puntos 1, 3
  y 4 pasan de «dos apps en subdominios» a «un proyecto servido desde un ORIGEN
  ÚNICO», tras verse que la separación de artefactos ya venía forzada por Bevy
  y que lo único elegible era el origen). Acota el alcance del [ADR-0002](0002-ui-stack-bevy-egui.md) y NO
  altera el [ADR-0004](0004-persistencia-archivos.md).
- **Contexto:** el producto necesita cuatro cosas que hoy no tiene: un
  **dashboard** de presentación, la **documentación completa** consultable, un
  **login/registro** de usuarios, y **export a PDF e imagen** del patrón. El
  único frontend existente es `client/` — Bevy 0.18 + bevy_egui 0.39, ~13.400
  líneas, que compila a `wasm32-unknown-unknown` y se sirve estático con Trunk.

  El research study del proyecto (`§9 UX`, `§10 Technology Stack`) **no dice
  nada** sobre capa web, dashboard ni autenticación: su stack es motor, GUI de
  herramienta y persistencia local. A diferencia del ADR-0002 —que tuvo que
  argumentar CONTRA su recomendación de wgpu crudo— aquí no hay recomendación
  previa que contradecir. La decisión se toma sobre terreno virgen.

> SUPERADO por el [ADR-0011](0011-identidad-escritorio-y-web.md) en los puntos
> 1 a 3: la web vive en otro repositorio, el editor convive en escritorio y en
> web, y la identidad la emite un IdP (Zitadel). El escritorio usa el flujo de
> apps nativas (RFC 8252); el editor web, un BFF (RFC 10017) en el servidor de
> la web. El punto 4 se REFORMULA: el origen único y el editor bajo `/editor` se
> conservan, pero en el despliegue de la web. El punto 6 (export en el editor)
> sigue vigente.

## Decisión

**1. UN proyecto, DOS artefactos de build.**

| App | Stack | Responsabilidad |
|---|---|---|
| `web/` (nuevo) | SvelteKit 3 + Svelte 5 | Dashboard, documentación, login/registro |
| `client/` (existe) | Bevy 0.18 + bevy_egui, WASM | El editor CAD. **Sin cambios de arquitectura** |

Un solo repositorio, un solo pipeline, una sola versión, y los tipos de Rust
compartidos entre `engine`, `formats` y el `api/`. **Un solo proyecto no
significa una sola aplicación**, y la distinción importa aquí porque la segunda
mitad no es negociable: Bevy **no puede ser un componente de Svelte**. Toma un
`<canvas>`, monta su propio bucle de render y su ECS, y se compila con Trunk a
`wasm + js + html`. El editor es un artefacto aparte con cualquier decisión que
se tome — lo único elegible es desde qué origen se sirve (punto 4).

**2. Crate `api/` NUEVO — Axum 0.8 — como autoridad de sesión.**

No se extiende `ai-service`. Su `/infer` es **anónimo por diseño** y lo declara
en su propio `Cargo.toml`: «endpoint sin autenticación ni datos sensibles»,
premisa sobre la que además monta `CorsLayer::permissive()`
(`ai-service/src/http.rs:183`). Colgarle sesiones cambiaría su modelo de
amenaza: un endpoint público sin estado y otro que porta la identidad del
usuario no deben compartir proceso ni política. Se mantiene intacto.

**3. Sesiones opacas en Redis/Valkey; contraseñas con Argon2id.**

- El identificador de sesión es un token **opaco** (no un JWT): revocable al
  instante, sin secreto de firma que rotar, y el servidor es la única
  autoridad. Vive en Redis/Valkey con TTL; PostgreSQL guarda el usuario.
- Cookie `HttpOnly`, `Secure`, `SameSite=Lax`, **sin atributo `Domain`** — al
  servirse todo desde un mismo origen (punto 4) la cookie es del propio host y
  no hace falta compartirla entre subdominios. **Nunca** `localStorage`: en
  WASM no se puede guardar un secreto en el cliente.
- Hash **Argon2id** (memory-hard). No bcrypt: su coste no escala en memoria.

**4. UN SOLO ORIGEN: el editor se sirve en `/editor`.**

SvelteKit sirve el dashboard, la documentación y el login; el bundle del editor
se publica como estático bajo la ruta `/editor`, y el `api/` queda detrás de
`/api`. Un dominio, un certificado, un despliegue.

Esto **elimina de raíz** la clase entera de problemas de integración entre las
dos aplicaciones: no hay CORS que configurar, la cookie no necesita `Domain`, y
«redirigir al editor tras el login» es navegación normal dentro del mismo sitio.

La alternativa evaluada era un subdominio (`editor.<raíz>`), que compra
despliegues independientes y un CDN propio para el bundle WASM a cambio de
allowlist de orígenes con credenciales, cookie con `Domain` y dos hosts. **Hoy
no se paga**: la cadencia de despliegue del editor no es un problema todavía.

**Y la puerta queda abierta**, con UNA disciplina: **ningún origen se
hardcodea**. El proyecto ya tiene ese precedente exacto —
`ORIGAMI_INFERENCE_ENDPOINT` es configurable en build vía `option_env!`
(Fase 3.6) — y el `api/` se direcciona igual. Con eso, mover el editor a un
subdominio el día que haga falta es configuración de despliegue, no una
reescritura.

**5. PostgreSQL 18 en todos lados, cerrando una desalineación previa.**

`docs/plan.md:169` documenta que los tests de integración se verificaron contra
**PostgreSQL 18.4** mientras el CI corre `postgres:16`. Esta decisión alinea
`.gitlab-ci.yml`, `docker-compose.yml` y `db/README.md` en 18. Migración `0002`
para `users`; `sqlx` sigue con queries en runtime (sin la feature `macros`), así
que el build sigue sin necesitar una BD.

**6. El export PDF/imagen se queda en el EDITOR.** *(Implementado y cerrado el
2026-09-05.)*

Es una operación sobre el documento abierto, no sobre un recurso del servidor:
sale del crate `formats`, puro y testeado, **sin viaje al servidor y sin
conexión**. Vive en `formats::{pdf, raster, svg}` sobre un módulo común de
estilos, `formats::style`, con dos perfiles —«color», que calca la leyenda de
ORIPA, y «impresión», todo negro con el valle discontinuo, que es lo único que
sobrevive a una láser en blanco y negro—. El PDF se escribe sin dependencias; el
PNG usa `tiny-skia` (Rust puro, compatible con WASM). Ver los commits `00c32c3`,
`d247299`, `82ddc03` y `b800b17`.

## Justificación

1. **El backend no es un coste de esta opción; es un coste del REQUERIMIENTO.**
   Un hash Argon2 y una sesión no pueden vivir en el cliente WASM. Hubiera un
   shell web o no, el login exige servidor. Eso desarma el único argumento a
   favor de «todo dentro de Bevy» —«un solo despliegue»—, que resultaba falso.
2. **La documentación es un problema de hipertexto.** egui es un toolkit
   *immediate-mode* para paneles de herramienta: sin anclas, sin `Ctrl+F`, sin
   URLs compartibles, sin impresión. Presentar ahí `docs/` es construir la
   biblioteca de la casa con el andamio de la obra.
3. **Primer pintado.** Un dashboard que presenta el producto no puede esperar a
   que se descargue el bundle WASM de Bevy. Separar las apps hace que la
   landing cargue en milisegundos y que el editor pague su peso solo cuando se
   entra a editar — que es cuando ese peso está justificado.
4. **Precedente en casa, no maquinaria nueva.** `ai-service` ya prueba Axum 0.8
   + tokio en este workspace; `persistence` ya tiene sqlx, migraciones y el job
   `db:migrate` en CI. El `api/` añade tablas y rutas sobre piezas validadas.
5. **El editor no sabe nada del shell.** Sigue siendo un bundle estático que se
   puede abrir suelto, sin cuenta y sin servidor (ADR-0004). Lo que el origen
   único SÍ introduce es un acoplamiento de *pipeline* —la salida de `trunk`
   se copia al estático de `web/`—, y eso está contado como consecuencia. No es
   acoplamiento de código: ni un crate de Rust ni un módulo de Svelte cruzan
   esa frontera.

## Consecuencias

- **CI gana etapa de Node.** SvelteKit 3 exige **Node ≥ 22.17**, TypeScript 6 y
  Vite 8 (documentación oficial de migración a SvelteKit 3). Job nuevo de
  lint/build para `web/`, independiente de los cuatro jobs Rust actuales.
- **`ai-service` no se toca.** Su `/infer` sigue anónimo y con CORS permisivo;
  es un servicio distinto del `api/` con auth. La ML permanece donde está.
- **El pipeline del editor pasa a alimentar al de la web:** `trunk build`
  produce el bundle y su salida se copia al directorio estático de `web/` bajo
  `/editor`. Es el precio del origen único, y hay que verlo: publicar un cambio
  del editor implica redesplegar la web.
- **Ningún origen se hardcodea, en ninguna de las dos apps.** Es la disciplina
  que mantiene reversible el punto 4; si se rompe, mover el editor a un
  subdominio deja de ser configuración y pasa a ser una reescritura.
- **El ADR-0002 queda ACOTADO, no revocado.** Gobierna la UI del EDITOR
  (paneles, inspector, viewports en egui). No gobierna la superficie web del
  producto, que no existía cuando se escribió.
- **El ADR-0004 no cambia.** Los proyectos siguen siendo archivos `.origami`;
  el editor sigue funcionando sin servidor y sin cuenta. El login da acceso al
  producto, **no** es requisito para que el editor funcione.
- **Dos lenguajes de UI** (egui y HTML/CSS) conviven. Hay que extraer los
  colores canónicos de `formats/src/svg.rs` a tokens compartidos para que no
  parezcan dos productos distintos.
- **Superficie de seguridad nueva y real:** CSRF en formularios, rate-limit en
  login/registro, rotación del identificador de sesión al autenticar, y flags
  de cookie correctos. Es trabajo explícito, no un efecto secundario gratis.
- **Puertos en local:** 8080 `ai-service`, 8081 editor (Trunk), y quedan por
  asignar `api/` y el dev server de SvelteKit. Ver `client/Trunk.toml`.
