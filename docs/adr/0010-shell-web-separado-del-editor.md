# ADR-0010 — Dos aplicaciones independientes: shell web (SvelteKit) y editor (Bevy/WASM)

- **Estado:** aceptada (2026-09-01, decisión del usuario tras plantear las tres
  opciones). Acota el alcance del [ADR-0002](0002-ui-stack-bevy-egui.md) y NO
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

## Decisión

**1. Dos aplicaciones independientes, con despliegues separados.**

| App | Stack | Responsabilidad |
|---|---|---|
| `web/` (nuevo) | SvelteKit 3 + Svelte 5 | Dashboard, documentación, login/registro |
| `client/` (existe) | Bevy 0.18 + bevy_egui, WASM | El editor CAD. **Sin cambios de arquitectura** |

No se envuelve el canvas del editor dentro del shell. Son dos apps que se
enlazan por URL: **tras autenticarse, el dashboard REDIRIGE al editor.**

**2. Crate `api/` NUEVO — Axum 0.8 — como autoridad de sesión.**

No se extiende `ai-service`. Su `/infer` monta `CorsLayer::permissive()`
(`ai-service/src/http.rs:183`) bajo una premisa escrita en su propio
`Cargo.toml`: «endpoint sin autenticación ni datos sensibles». Añadirle auth
rompería esa premisa, y además es **técnicamente imposible**: la especificación
CORS prohíbe `Allow-Origin: *` junto a `Allow-Credentials: true`. El `api/`
declara **allowlist explícita de orígenes** + `allow_credentials(true)`.

**3. Sesiones opacas en Redis/Valkey; contraseñas con Argon2id.**

- El identificador de sesión es un token **opaco** (no un JWT): revocable al
  instante, sin secreto de firma que rotar, y el servidor es la única
  autoridad. Vive en Redis/Valkey con TTL; PostgreSQL guarda el usuario.
- Cookie `HttpOnly`, `Secure`, `SameSite=Lax`, `Domain=.<dominio-raíz>` — el
  navegador la comparte entre el subdominio del dashboard y el del editor.
  **Nunca** `localStorage`: en WASM no se puede guardar un secreto en cliente.
- Hash **Argon2id** (memory-hard). No bcrypt: su coste no escala en memoria.

**4. Topología de dominio: subdominios de UNA misma raíz registrable.**

`origami.<raíz>` (dashboard) y `editor.origami.<raíz>` (editor). Es lo que hace
que la cookie de sesión viaje sola entre ambas apps. Con dominios raíz DISTINTOS
la cookie no viaja y haría falta un intercambio de código de un solo uso en el
redirect — más piezas, más superficie de ataque, sin ganancia.

**5. PostgreSQL 18 en todos lados, cerrando una desalineación previa.**

`docs/plan.md:169` documenta que los tests de integración se verificaron contra
**PostgreSQL 18.4** mientras el CI corre `postgres:16`. Esta decisión alinea
`.gitlab-ci.yml`, `docker-compose.yml` y `db/README.md` en 18. Migración `0002`
para `users`; `sqlx` sigue con queries en runtime (sin la feature `macros`), así
que el build sigue sin necesitar una BD.

**6. El export PDF/imagen se queda en el EDITOR.**

Es una operación sobre el documento abierto, no sobre un recurso del servidor.
Nace de `formats::svg::to_svg` (82 líneas, ya emite el convenio de color
canónico: montaña `#d94033`, valle `#3373e6`, corte `#cc8c26`). Sale en el
crate `formats`, puro y testeado — **sin viaje al servidor y sin conexión.**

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
5. **Independencia real.** El editor no sabe nada del shell: sigue siendo un
   despliegue estático que se puede abrir suelto. El acoplamiento es una cookie
   y una URL, no un build compartido.

## Consecuencias

- **CI gana etapa de Node.** SvelteKit 3 exige **Node ≥ 22.17**, TypeScript 6 y
  Vite 8 (documentación oficial de migración a SvelteKit 3). Job nuevo de
  lint/build para `web/`, independiente de los cuatro jobs Rust actuales.
- **`ai-service` no se toca.** Su `/infer` sigue anónimo y con CORS permisivo;
  es un servicio distinto del `api/` con auth. La ML permanece donde está.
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
