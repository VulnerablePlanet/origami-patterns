# Proposal: Instalador de escritorio (Windows y Linux)

## Intent

El editor solo se usa con `cargo run`: sin instalador, con consola, sin
asociaciones de archivo, sin licencia y con el repo privado. Un usuario final
no puede instalarlo, abrir un `.origami` con doble clic ni saber que hay una
versión nueva. Base: `exploration.md` (hallazgos H1–H10).

## Scope

### In Scope
- Escaneo de secretos de TODO el historial (gitleaks) e informe; Apache-2.0
  (`LICENSE`, `[workspace.package]`, `THIRD_PARTY_LICENSES` con cargo-about).
- Binario `origami-patterns`, sin consola en release, registros a archivo y
  hook de pánico.
- Argumentos de arranque (abrir/importar) con el arreglo previo de H9.
- Registro XDG idempotente en AppImage.
- cargo-packager 0.11.8: NSIS por usuario con plantilla propia, `.deb`,
  AppImage, icono provisional.
- «Generar con IA» oculto sin `ORIGAMI_INFERENCE_ENDPOINT`.
- CI de release por etiqueta `vX.Y.Z` y Release de GitLab con SHA-256.
- Aviso de actualización (etapa 1 de 3), desactivable.
- Documentación: README, comentario `x11`/`wayland`, ADR-0014.

### Out of Scope
- macOS, firma de código, Wayland nativo, instancia única.
- Etapas 2 y 3 de actualización (descarga verificada, autoactualización
  minisign): solo se DOCUMENTAN.
- El bundle web (debe quedar idéntico) y el cambio de visibilidad del repo (lo
  hace el usuario).

## Capabilities

### New Capabilities
- `desktop-packaging`: instaladores, asociaciones («Abrir con» sin robar el
  predeterminado), desinstalación que no toca datos, licencias en el paquete.
- `desktop-launch`: archivos por argumento → abrir o importar proyecto.
- `desktop-logging`: subsistema sin consola, registros rotados, pánicos.
- `linux-desktop-integration`: `.desktop` y MIME en `~/.local/share`.
- `update-notice`: consulta de Releases, silencio sin red, ajuste.
- `release-pipeline`: etiqueta = versión, paquetes, Release y sumas.
- `inference-availability`: la IA solo aparece con endpoint compilado.

### Modified Capabilities
None (`pattern-import` se reutiliza sin cambiar requisitos).

## Approach

Lotes pequeños, uno por commit o pocos, en orden de dependencias. Crates:
`client`, `project-store`; `Cargo.toml` de los 10 paquetes solo en el lote 0.
`engine` no se toca.

| Lote | Contenido | Depende de |
|------|-----------|-----------|
| 0 | gitleaks + informe; `LICENSE`, `[workspace.package]`, cargo-about | — |
| 1 | `[[bin]]` + `data-target-name="client"`; `windows_subsystem`; `logging.rs` (capa `fmt_layer` propia, rotación por arranque) + hook de pánico | 0 |
| 2 | H9 (comprobar cliente antes de drenar); `launch_args.rs` por la tubería del arrastre; `.origami` dentro de la carpeta → abrir, fuera → importar, abrir y avisar | 1 |
| 3 | `linux_integration.rs` + `packaging/linux/origami-patterns.xml` (fuente única) | 2 |
| 4 | IA oculta sin endpoint | — |
| 5 | `[package.metadata.packager]`, `packaging/nsis/` (OpenWithProgids, desinstalador que limpia sus claves), icono provisional | 0, 1, 3 |
| 6 | CI: regla de etiquetas, jobs existentes excluidos en etiqueta, `package:windows` (shell), `package:linux` (`ubuntu:22.04`), `release:publish` (glab), `tag_matches` | 5 |
| 7 | Aviso de actualización + `AppSettings.check_updates` (`#[serde(default)]`) | 0 |
| 8 | README, comentario de `client/Cargo.toml`, ADR-0014, pasos del runner | 6, 7 |

TDD estricto en lo puro (`files_from_args`, rotación, `quote_exec_arg`,
`plan_registration`, `is_newer`, `tag_matches`, guardas que leen la
configuración del repo). Puertas por lote: fmt, clippy `-D warnings`,
`check` wasm32 y los tests del lote. Push con `-o ci.skip`.

## Affected Areas

| Area | Impact | Description |
|------|--------|-------------|
| `Cargo.toml`, `*/Cargo.toml` | Modified | `[workspace.package]` |
| `client/Cargo.toml`, `client/index.html` | Modified | `[[bin]]`, packager, nombres web |
| `client/src/main.rs`, `file_drop.rs`, `app.rs` | Modified | Subsistema, H9, IA |
| `client/src/{logging,launch_args,linux_integration,update_check}.rs` | New | Lógica pura + adaptadores |
| `project-store/src/settings.rs`, `client/src/folder_settings/panel.rs` | Modified | Ajuste de aviso |
| `packaging/` | New | NSIS, XML, icono |
| `.gitlab-ci.yml` | Modified | Etiquetas y release |
| `LICENSE`, `THIRD_PARTY_*`, `README.md`, `docs/adr/0014-*` | New/Modified | Licencia y documentación |

## Risks

| Risk | Likelihood | Mitigation |
|------|------------|------------|
| Secreto en el historial al publicar | Med | Lote 0 primero; el usuario decide tras el informe |
| Ocultar la IA rompe el desarrollo (`cargo run --release`, `trunk serve --release`) | Med | Diseño decide la frontera (propuesta: `debug_assertions` conserva el fallback local) |
| Registros en `$INSTDIR` (`%LOCALAPPDATA%\Origami Patterns`, H7) | High | Diseño fija instalar en `$LOCALAPPDATA\Programs\…` o registros fuera |
| `[[bin]]` cambia el nombre del wasm | Med | `data-target-name`; confirmar en el spike |
| Runner shell ejecuta código en el PC | Med | Protected, `run_untagged=false`, solo etiquetas protegidas |
| Plantilla NSIS bifurcada y packager lento | Med | Versión base documentada; guarda de test |
| AppImage descarga herramientas sin hash | Low | Caché de `tools`; documentado |
| Sin firma: SmartScreen | High | Avisarlo en el README |

## Rollback Plan

Lotes aditivos: revertir el commit del lote. Lote 1: quitar `[[bin]]` y
`windows_subsystem` devuelve el binario `client` con consola. Lote 6: retirar
la regla de etiquetas apaga todo el release sin tocar los 9 jobs. Release
errónea: `glab release delete` y borrar la etiqueta. `AppSettings` solo añade
campos con `serde(default)`: un `config.json` nuevo sigue leyéndose con un
binario viejo. Desinstalar nunca toca los datos.

## Dependencies

- Spike de empaquetado en el PC (autorizado, fase de diseño).
- Runner `shell` de Windows registrado por el usuario.
- Repo público antes de verificar el aviso de actualización (H1).

## Success Criteria

- [ ] Informe gitleaks entregado antes de cualquier cambio de visibilidad.
- [ ] Una etiqueta `vX.Y.Z` produce `.exe`, `.deb` y AppImage con SHA-256 en
  una Release; si la etiqueta no coincide con la versión, el pipeline falla.
- [ ] El `.exe` instala sin administrador; desinstalar borra sus claves y deja
  los proyectos.
- [ ] Doble clic en `.origami` abre o importa según la carpeta; `.cp/.fold/.svg/.pdf` solo en «Abrir con».
- [ ] Release sin consola; un pánico queda en el registro.
- [ ] `cargo run -p client`, Trunk y los 9 jobs siguen igual; el `dist/` web no cambia.
- [ ] Sin red, el aviso no hace nada; con el ajuste apagado, no consulta.

## Open Questions (para el diseño)

1. Frontera desarrollo/release de la IA: `cfg(debug_assertions)` u opt-in explícito.
2. Windows: `INSTDIR` en `$LOCALAPPDATA\Programs\Origami Patterns` (recomendado) o registros en otra ruta.
3. «Dentro de la carpeta»: comparación canónica de `…/<proyecto>/project.origami` y qué hacer si está bloqueado (ADR-0013: solo lectura).
4. `THIRD_PARTY_LICENSES`: generado en CI o versionado con guarda.
