# Apply-progress: instalador-escritorio

Modo: Strict TDD. Artefactos: openspec.

## Lote 0 (completo salvo 0.2, del usuario)

- [x] 0.1 gitleaks v8.30.1 (Docker, `--redact`, `--log-opts=--all`) sobre un espejo con todas las referencias: 657 commits con diff, 0 hallazgos. Informe FUERA del repo (scratchpad de la sesión).
- [ ] 0.2 [USUARIO] pendiente.
- [x] 0.3 `LICENSE` (texto oficial Apache-2.0, 11358 bytes).
- [x] 0.4–0.5 `[workspace.package]` y herencia en los 10 manifiestos.
- [x] 0.6 `packaging/about/about.{toml,hbs}`; `/packaging/generated/` en `.gitignore`.
- [x] 0.7 guarda `third_party_licenses_no_se_versiona`.
- [x] 0.8 cierre de lote.

### TDD Cycle Evidence

| Tarea | Test | RED | GREEN | REFACTOR |
|-------|------|-----|-------|----------|
| 0.4/0.5 | los_10_manifiestos_heredan_version_y_licencia, el_raiz_fija_version_y_licencia_apache | falló (engine sin `version.workspace`) | pasa | fmt |
| 0.3 | license_es_el_texto_completo_de_apache_2 | falló (sin LICENSE) | pasa | - |
| 0.6 | about_toml_acepta_la_lista_del_diseno_y_los_dos_targets | falló (sin about.toml) | pasa | - |
| 0.7 | third_party_licenses_no_se_versiona | falló | pasa | guarda acepta `/` inicial |

Puertas: fmt OK, clippy `-D warnings` OK, `cargo check --target wasm32-unknown-unknown -p client` OK, `cargo test -p client --lib packaging_guards` 5/5.

Verificación de cargo-about: no instalado; su configuración se verifica en el job `release:licenses` (lote 6) y por la guarda de la lista aceptada.
