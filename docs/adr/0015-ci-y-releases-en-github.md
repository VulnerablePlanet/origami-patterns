# ADR-0015 — CI y releases en GitHub; GitLab como espejo de solo lectura

- **Estado:** aceptada (2026-11-25). Cambio SDD `migracion-github`. **SUPERA EN PARTE
  el [ADR-0014](0014-distribucion-de-escritorio.md)**: la decisión D12 (publicación en el
  Generic Package Registry de GitLab), la etapa 1 de la «Estrategia de actualización»
  (consulta a la API de GitLab), la mención de `.gitlab-ci.yml` en D10 y en la guarda de
  la plantilla NSIS, y la forma de D11 (ahora en contenedor). El resto del ADR-0014
  (D1-D9, D13, la plantilla NSIS, las etapas 2 y 3, la ausencia de firma) sigue vigente.
  **Superado en parte por [ADR-0016](0016-actualizacion-desde-la-app.md)** (los puntos 6 y 7,
  la consulta a `api.github.com` y `RELEASE_REPO` en el binario, y el recuento de cinco jobs del
  punto 3: `release.yml` pasa a ocho, con firma y feed).
  Es compatible con el ADR-0011 («Identidad en escritorio y web»): no añade cuentas,
  puertos ni protocolos.
- **Contexto:** el proyecto vivía en GitLab (`recyclators/origami-patterns`) con un
  runner propio en el PC del autor para empaquetar Windows. El destino es GitHub
  (`VulnerablePlanet/origami-patterns`): Actions ofrece runners de Windows y Linux
  hospedados, sin máquina propia que ejecute código de ramas. El historial viaja TAL
  CUAL (sin reescritura, SHAs intactos: el email de `authors` será público por decisión
  del usuario), así que la migración es una sincronización con un corte, no una
  reescritura. Las decisiones se apoyan en ensayos reales de Actions (lotes 1 y 2), no en
  suposiciones: `ci.yml` 9/9 en verde en frío y en tibio, `release.yml` en ensayo con
  `.exe`, `.deb` y AppImage, y `GLIBC_2.35` como máximo del binario de Linux.

## Decisión

1. **GitHub es la única fuente de verdad.** Ramas, PR, issues, CI y Releases viven allí.
   `main` y `staging` quedan protegidas por rulesets (CI en verde, sin force-push ni
   borrado, merge commit).
2. **CI en `.github/workflows/ci.yml`** con los 9 jobs de GitLab, con PARIDAD EXACTA de
   comandos (una guarda compara los `cargo`/`psql` de `.gitlab-ci.yml` hasta el corte).
   Runners `ubuntu-24.04` hospedados; la versión de Rust sale solo de
   `rust-toolchain.toml` (`rustup toolchain install`); cada `uses:` va fijado por SHA de
   40 caracteres; `permissions: contents: read`; `concurrency` con `cancel-in-progress`.
   `db-migrate` usa `container: postgres:16` con `services.postgres`.
3. **Releases en `.github/workflows/release.yml`**, disparado SOLO por una etiqueta
   `v[0-9]+.[0-9]+.[0-9]+` (y `workflow_dispatch` SIN entradas, que es el ensayo y NUNCA
   publica: `publish` exige `push` de etiqueta). Cinco jobs: `check-tag`, `licenses`,
   `package-windows` (`windows-2022`), `package-linux` y `publish`. `publish` es el único
   con `contents: write` y usa el `GITHUB_TOKEN` del workflow: no hay `RELEASE_TOKEN`.
   Publica de forma idempotente: `gh release create --draft --verify-tag`, `upload
   --clobber` de los paquetes, sus `.sha256` y un `SHA256SUMS` agregado, y SOLO entonces
   `edit --draft=false --latest`. `releases/latest` excluye borradores, de modo que un
   `publish` fallido deja un borrador y el aviso de la app nunca ve una Release a medias.
4. **D11 de ADR-0014, en contenedor.** `.deb` y AppImage se compilan en
   `container: ubuntu:22.04` sobre un runner `ubuntu-24.04`, no en un runner
   `ubuntu-22.04` (la imagen hospedada `ubuntu-22.04` se retira, en fuentes secundarias el 17-abr-2027) ni en una imagen `rust`
   con glibc 2.41. 22.04 sigue siendo el SUELO de glibc (2.35, medido en el ensayo).
   `actions/checkout` va DESPUÉS de instalar `git` en el contenedor.
5. **D12 de ADR-0014, sustituida.** Ya no hay Generic Package Registry ni `glab`: los
   paquetes son activos de la Release de GitHub. `packaging/ci/upload.{sh,ps1}` solo
   calculan las sumas SHA-256 y dejan todo en `dist-release/`; no suben nada.
6. **Etapa 1 de la actualización, sobre la API de GitHub.** El editor consulta UNA vez
   por arranque `GET https://api.github.com/repos/VulnerablePlanet/origami-patterns/
   releases/latest` con `Accept: application/vnd.github+json`,
   `X-GitHub-Api-Version: 2026-03-10` y un `User-Agent` genérico (`origami-patterns/<versión>`).
   Lee solo `tag_name`, `html_url`, `draft` y `prerelease`; un borrador o un
   prelanzamiento no avisa. Un 403 o un 429 (límite de 60 peticiones/hora anónimas) es
   silencio sin reintento. El enlace del aviso solo se abre, y el aviso solo se muestra,
   si `is_allowed_release_url` lo acepta: host EXACTO `github.com` (sin credenciales ni
   puerto) y ruta `/VulnerablePlanet/origami-patterns/releases/tag/{etiqueta}` con la
   etiqueta solo de `[A-Za-z0-9._+-]`, sin `.` ni `..` (el navegador normalizaría un `..`
   o un `%2e` hasta salir del repositorio).
7. **Repo y host en constantes únicas (decisión 0.8, opción A).** La app consulta
   DIRECTAMENTE `api.github.com`, SIN dominio propio por ahora. Para que cambiar eso sea
   tocar un solo sitio, el repositorio se nombra una vez (`RELEASE_REPO`) y de él se
   derivan `LATEST_RELEASE_URL` (un test lo fija), `RELEASE_HOST` y el prefijo de
   `is_allowed_release_url`; el `repository` de `Cargo.toml` y el `homepage` del
   packager también salen de ahí, vigilados por una guarda de `packaging_guards.rs`.
   **Plan de la opción B:** servir el feed desde un dominio propio (un proxy o un
   `latest.json` estático) en el cambio `actualizacion-automatica`, ANTES de `v0.1.0`; eso
   toca `RELEASE_HOST`, `LATEST_RELEASE_URL`, el formato que lee `feed.rs` y el prefijo
   permitido. **Riesgo asumido:** si `v0.1.0` sale antes de B, esas instalaciones quedan
   atadas a la URL de GitHub (y a su límite anónimo) hasta que la persona actualice a
   mano; por eso B se prevé antes de esa etiqueta.
8. **GitLab es un ESPEJO de solo lectura y NO se archiva.** Un proyecto archivado no
   acepta push; el espejo lo necesita. Lo alimenta `mirror-gitlab.yml` desde GitHub
   (solo eventos `push`, nunca `pull_request`; `permissions: contents: read`; refspecs
   explícitos `refs/heads/*` y `refs/tags/*`, jamás `refs/pull/*`; token de proyecto de
   GitLab con permisos mínimos como único secreto, `GITLAB_MIRROR_TOKEN`). En GitLab:
   CI/CD desactivado, ramas protegidas de modo que solo ese token pueda empujar,
   descripción y README que dicen que el desarrollo está en GitHub, y el runner de
   Windows dado de baja. Descartados: push dual desde local (no captura los merges
   hechos en la web de GitHub, GitLab divergiría) y el espejo nativo de GitLab (de pago
   o con retraso, y el token viviría en GitLab).
9. **Guarda de la plantilla NSIS.** La versión base de `packaging/nsis/installer.nsi`
   se compara ahora con la `--version` de cargo-packager de `release.yml`, no con
   `.gitlab-ci.yml`.

### Qué se queda igual

D10 (la etiqueta debe igualar la versión: `check-tag` compila `version.rs` suelto, ahora
con `CI_COMMIT_TAG` tomada de `github.ref_name`), D9 (compilar y empaquetar por separado),
D13 (sin `strip`), la ausencia de firma de código y las etapas 2 y 3 de la actualización
(solo documentadas).

## Alternativas descartadas

- **Actions en un repo de ensayo aparte:** se probó en el destino real, privado (vía C),
  con una rama por defecto temporal; un repo desechable no habría medido el coste ni la
  caché reales.
- **Reescribir el historial para retirar el email:** rompe los SHAs, la otra sesión de
  trabajo y los enlaces; el email es público por decisión del usuario.
- **Dominio propio ya (opción B):** retrasa la migración por una compra y un despliegue
  que no bloquean nada hoy; se mide el riesgo (punto 7) y se agenda antes de `v0.1.0`.
- **`dtolnay/rust-toolchain` u otras acciones de terceros para la toolchain:** duplican
  la versión que ya fija `rust-toolchain.toml` y añaden superficie de cadena de suministro.

## Consecuencias

- Un `git push` de una etiqueta `vX.Y.Z` produce `.exe`, `.deb` y `.AppImage` con sus
  sumas y una Release, sin máquina propia: el runner `57044373` desaparece y con él el
  riesgo de ejecutar código de ramas en el PC del autor.
- El ensayo es `workflow_dispatch` sobre una rama: empaqueta y deja artefactos (7 días),
  sin Release ni etiqueta. Coste medido: unos 0,58 USD por ensayo completo y 0,19-0,35 USD
  por ejecución de `ci.yml` en privado (ver `design.md` del cambio); hay una alerta de
  gasto al 90 % de los 12 USD mensuales.
- Mientras el repositorio sea privado el aviso de versión no ve nada (404 sin
  autenticar); funciona al hacerlo público (lote 4 del cambio).
- La app lleva grabado `api.github.com/repos/VulnerablePlanet/origami-patterns` (punto 7).
- Las guardas que describían mecanismos de GitLab (`stages`, `extends`, `glab`...) se
  eliminaron; las que protegen invariantes del producto sobreviven leyendo `release.yml`.
  Hasta el corte queda una guarda de paridad que lee `.gitlab-ci.yml`; se retira con él.
- El corte (rama por defecto, `origin` → GitHub, espejo, baja del runner, rulesets,
  gitleaks final y paso a público) es el lote 4 del cambio y NO forma parte de lo que
  este ADR da por hecho.
