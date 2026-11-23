# ADR-0011 — Editor en escritorio y en web; identidad con Zitadel: RFC 8252 en nativo, BFF (RFC 10017) en el navegador

- **Estado:** aceptada (2026-10-07). **SUPERA los puntos 1 a 3 del
  [ADR-0010](0010-shell-web-separado-del-editor.md)** (un solo repositorio, el
  crate `api/` como autoridad de sesión, sesiones opacas propias con Argon2id) y
  **reformula su punto 4**: el origen único se conserva, pero ahora pertenece al
  repositorio de la web. El punto 6 (export en el editor) y el
  [ADR-0004](0004-persistencia-archivos.md) entero siguen vigentes.
- **Contexto:** el ADR-0010 resolvió el login suponiendo un solo repositorio y
  un editor que solo vivía en el navegador. Entre el 2026-10-06 y el 2026-10-07
  el usuario fijó otro producto:

  1. la web (dashboard, documentación, login y registro) vive en **otro
     repositorio**;
  2. el editor **convive en dos versiones**: un **instalador de escritorio** y
     la **versión web**;
  3. los usuarios quedan conectados entre todas ellas.

  Las dos versiones del editor no se distinguen por quién pone los recursos de
  cómputo. **Las dos corren en la máquina del usuario**: la web es un bundle
  WASM estático que ejecuta la física, la CCD y el render en el navegador, y el
  hosting solo entrega archivos. Los recursos del servidor los consumen los
  servicios de backend (`ai-service`, el IdP y lo que venga), y por igual desde
  las dos versiones. La diferencia real está en otra parte:

  | | Escritorio (nativo) | Web (WASM) |
  |---|---|---|
  | Hilos | Pool real (`multi_threaded`) | **Uno solo** (sin `multi_threaded`, ver `client/Cargo.toml`) |
  | Render | Backend nativo | **WebGL2** (WebGPU sin adaptador provoca un pánico al arrancar) |
  | Archivos | `rfd` + `std::fs` | Descarga, ventana de pegado y `localStorage` (ADR-0004) |
  | Distribución | Instalador | Una URL, siempre en la última versión |
  | Identidad | **RFC 8252** | **BFF, RFC 10017** |

  La última fila es la que decide este ADR: **una app nativa no es un
  navegador**, y un navegador no es un lugar seguro para guardar tokens. Cada
  versión necesita su propio flujo.

## Decisión

**1. Un IdP, Zitadel autoalojado (≥ 4.11.0), con DOS clientes registrados.**

| Cliente en Zitadel | Tipo | Quién lo usa |
|---|---|---|
| `origami-desktop` | Nativo, **público** (sin secret), PKCE | El editor de escritorio |
| `origami-web-bff` | Web, **confidencial** | El BFF, que da servicio a la web Y al editor web |

- Zitadel compara las URIs de loopback de las apps nativas **solo por ruta y
  query, ignorando el puerto** (RFC 8252 §7.3). Se registra
  `http://127.0.0.1/callback` y vale cualquier puerto efímero.
- **PostgreSQL 18 está soportado desde Zitadel v4.11.0.** De ahí el mínimo:
  conserva la alineación en 18 del punto 5 del ADR-0010.
- Usa una **base de datos y un rol propios**. Puede compartir servidor con la
  base `origami`, nunca su esquema.
- **Licencia AGPL-3.0 desde Zitadel v3.** Ejecutarlo sin modificar no genera
  obligaciones; **modificarlo y ofrecerlo como servicio** obliga a publicar los
  cambios.
- Su despliegue es infraestructura del producto, junto a la web. En este
  repositorio solo entra como servicio de **desarrollo** en
  `docker-compose.yml`.

**2. Editor de ESCRITORIO: RFC 8252 (OAuth 2.0 for Native Apps).**

```
Editor nativo                Navegador del sistema         Zitadel
  │ 1. genera code_verifier, code_challenge (S256) y state
  │ 2. escucha en 127.0.0.1:0 (el SO le da un puerto)
  │ 3. abre ─────────────────► /oauth/v2/authorize?...&redirect_uri=http://127.0.0.1:<puerto>/callback
  │                              │ 4. el usuario se autentica EN EL IdP
  │ 5. ◄── GET /callback?code=…&state=…
  │ 6. comprueba state y cierra el listener
  │ 7. POST /oauth/v2/token (code + code_verifier) ──────────► tokens
```

- **Navegador del sistema, nunca un formulario en egui.** El RFC 8252 (§4)
  prohíbe los *user-agents* embebidos y el RFC 9700 el *password grant*.
- **Redirect a la IP literal `127.0.0.1`**, no a `localhost`: el RFC 8252 §8.3
  desaconseja `localhost`, y Zitadel lo rechaza para apps nativas.
- **Cliente público, sin `client_secret`.** Cualquier secreto de un ejecutable
  se puede extraer; ese papel lo cumple PKCE.
- **Listener de un solo uso:** se enlaza solo a `127.0.0.1`, valida `state`,
  tiene un tiempo límite y se cierra tras el primer callback, válido o no.
- **Tokens:** el de acceso, de vida corta, solo en memoria. El de refresco va al
  **llavero del SO** (Windows Credential Manager, macOS Keychain, Secret
  Service). **Jamás** en un archivo plano, en un `.origami`, en el
  autoguardado ni en los logs. Sin llavero disponible no se persiste: el
  usuario vuelve a entrar en cada sesión.
- **Cerrar sesión** revoca el token en el IdP **y** lo borra del llavero. Si
  falta la red, el borrado local se hace igual.

**3. Editor WEB: BFF según el RFC 10017 (BCP 212, *OAuth 2.0 for Browser-Based
Applications*).**

El RFC 10017 presenta el BFF como el patrón más seguro para aplicaciones de
navegador. El editor WASM **nunca ve un token**. El BFF es el cliente OAuth,
guarda los tokens en el servidor y le da al navegador solo una cookie de sesión.

```
Editor WASM (/editor)          BFF (servidor de la web)            Zitadel / APIs
  │ GET /bff/session ─────────► ¿sesión? → 200 {usuario} | 401
  │ (401 y el usuario pulsa «Entrar»)
  │ navegación a /bff/login?return_to=/editor
  │                               │ Authorization Code + PKCE ──────► Zitadel
  │                               │ ◄── tokens (se quedan AQUÍ)
  │ ◄── Set-Cookie: __Host-…; HttpOnly; Secure; SameSite=Strict; Path=/
  │ GET /bff/api/... + cabecera propia ─► quita la cookie, pone el token ─► API
```

- **El BFF lo implementa el servidor de SvelteKit del repositorio de la web.**
  La web ya necesita sesión de servidor para su propio login. Un solo cliente
  confidencial da servicio a las páginas y al editor, sin un tercer proceso.
- **El editor web se sirve bajo `/editor` en el MISMO origen que el BFF.** Así
  la cookie es del propio host: sin atributo `Domain` y con el prefijo
  `__Host-`. Es la idea del punto 4 del ADR-0010, ahora del lado de la web.
- **Cookie** (RFC 10017 §6.1.3.2): `HttpOnly` y `Secure` (MUST),
  `SameSite=Strict` (SHOULD) y el prefijo `__Host-` (SHOULD).
- **CSRF** (§6.1.3.3): toda petición del editor al BFF lleva una **cabecera
  propia** (`X-Origami-Request: 1`). Eso fuerza un *preflight* de CORS, que un
  origen ajeno no supera.
- **El BFF es cliente confidencial** (§6.1.3.1, MUST) y hace de proxy hacia
  los servidores de recursos (§6.1.1): quita la cookie, pone el token y
  reenvía la petición.
- **Entrar es una navegación de página completa.** Al volver, el editor arranca
  de nuevo y el estado en memoria se pierde. Por eso **antes de redirigir se
  fuerza un autoguardado**, y al volver lo recupera el diálogo de recuperación
  del ADR-0004, como siempre de forma explícita y nunca en silencio.
- **`ai-service` no pasa por el BFF.** Su `/infer` sigue siendo anónimo por
  diseño (ADR-0010, punto 2), y meterlo en el proxy no protegería nada.

**4. En el editor, la identidad es un PUERTO con dos adaptadores.**

El resto del editor solo ve un estado `Identidad`, que es `Anónimo` o
`Autenticado { … }`, y dos órdenes: `entrar` y `salir`. Detrás hay dos
adaptadores elegidos por `cfg(target_arch)`:

- **nativo:** RFC 8252, el listener de loopback y el llavero;
- **wasm32:** las llamadas al BFF, sin tokens.

Ningún sistema de Bevy fuera del adaptador sabe qué flujo hay detrás. Es la
misma frontera que ya traza `file_io` entre `rfd` y la ventana de pegado.

**5. La cuenta sigue siendo OPCIONAL: el ADR-0004 no cambia.** Las dos
versiones funcionan **sin cuenta**, y la de escritorio además **sin conexión**.
Este ADR decide CÓMO se obtiene la identidad, no QUÉ desbloquea: cada función
que la necesite lo decidirá en su propio ADR. `Anónimo` es un estado normal,
no un error, y nada del editor se bloquea esperando al IdP o al BFF.

**6. Ninguna URL ni identificador se hardcodea.** En el escritorio, el *issuer*
y el `client_id` se fijan en build con `option_env!`, el patrón de
`ORIGAMI_INFERENCE_ENDPOINT` (`client/src/app.rs:83`). En la web, la base del
BFF (por defecto `/bff`) se fija igual. Sin variables, todo apunta al entorno de
desarrollo del `docker-compose.yml`.

**7. Contrato de publicación entre los dos repositorios.** El bundle del editor
web se compila AQUÍ y se sirve ALLÁ. El contrato es un **artefacto versionado**:

- el CI de este repositorio ejecuta `trunk build --release --public-url
  /editor/` y publica el resultado, con su suma de verificación, en el
  *Generic Package Registry* de GitLab, etiquetado con la versión;
- el repositorio de la web **fija** una versión concreta y la descarga en su
  pipeline. Actualizar el editor web es un commit explícito en la web, nunca
  un efecto lateral de un push aquí;
- nadie copia carpetas a mano entre repositorios.

**8. Lo que pasa a manos del IdP y del BFF.** El hash Argon2id, el rate-limit
del login, la rotación de sesión y el almacén de tokens dejan de ser código de
este repositorio. Si algún día existe un `api/` propio, será un **servidor de
recursos**: valida los *access tokens* contra las claves públicas (JWKS) del
IdP. No emite ni guarda sesiones.

## Alternativas descartadas

| Alternativa | Por qué no |
|---|---|
| **Tokens en el navegador** (el editor WASM como cliente público con PKCE) | El RFC 10017 lo deja por debajo del BFF en seguridad: cualquier JavaScript que se ejecute en el origen alcanza los tokens. El BFF los deja fuera de su alcance. |
| **BFF como servicio propio en Axum** | Válido, pero sería un tercer proceso que desplegar y una segunda sesión de servidor junto a la que la web ya necesita. Si la web dejase de tener servidor, este es el plan B. |
| **Keycloak** | Válido: desde 24.0.8 / 25.0.6 / 26.x compara el loopback sin puerto (arreglo del CVE-2024-8883). Se descarta por peso (Java/Quarkus). Es el plan B del IdP. |
| **Ory Hydra (+ Kratos)** | No se encontró confirmación de que acepte puertos de loopback variables, y la pantalla de login la construye uno mismo. |
| **IdP propio** | Escribir a mano la parte del sistema donde un error cuesta más. |
| **Device flow (RFC 8628)** | Peor experiencia de escritorio; queda para una posible CLI. |
| **Formulario de login en egui** | Prohibido por el RFC 8252 §4 y el RFC 9700. |
| **Solo escritorio** (la primera versión de este ADR) | El usuario prefirió conservar la puerta de entrada sin instalación. El coste de mantener las dos plataformas ya se paga hoy en `file_io`. |

## Consecuencias

- **El target WASM se QUEDA,** y con él el job `client:wasm-build` del CI.
  Cada función nueva del editor tiene que funcionar en las dos plataformas, o
  declarar que no lo hace.
- **CI gana un job de publicación** (`trunk build` + subida al registro). Hoy
  el CI compila a wasm32 pero no genera artefactos de despliegue.
- **El editor web rinde menos que el de escritorio:** un hilo y WebGL2. La web
  sirve para entrar sin instalar nada; el trabajo pesado (física de patrones
  grandes) es terreno del escritorio. Hay que decirlo en la documentación, no
  descubrirlo por quejas.
- **Dependencias nuevas en `client`**, solo en el adaptador nativo: cliente
  OAuth/OIDC con PKCE (`oauth2` u `openidconnect`), `keyring` y `webbrowser`.
  El adaptador web usa `ehttp`, que ya está. Las versiones se fijan y
  verifican al implementar.
- **El comentario de `INFERENCE_ENDPOINT` queda a medias de razón.** El valor
  del mismo origen (`/infer`) sigue valiendo para la web, pero el escritorio
  necesita una URL absoluta.
- **El IdP y el contrato del BFF son lo único que comparten los dos
  repositorios:** registro de clientes, *issuer*, rutas `/bff/*` y la cabecera
  CSRF. Es configuración y contrato HTTP, no código.
- **Superficie de seguridad nueva y real.** Cada punto lleva su test o su
  comprobación explícita al implementar:
  - el puerto de loopback es alcanzable por cualquier proceso local (lo mitigan
    PKCE, `state` y el cierre tras un solo callback);
  - el llavero depende de cada plataforma;
  - la revocación necesita red;
  - del lado del BFF, CSRF y la configuración de CORS. **Ojo con
    `SameSite=Strict`:** en una cadena de redirecciones que empezó en otro
    sitio (vuelta del IdP), el navegador puede no mandar la cookie en esa
    primera navegación. Hay que comprobar el retorno a `/editor` de extremo a
    extremo.
- **El entorno de desarrollo gana Zitadel** en `docker-compose.yml`, con su
  base de datos aparte. Para probar el editor web hace falta además un BFF
  local: el de la web o, mientras no exista, un sustituto mínimo de pruebas.
