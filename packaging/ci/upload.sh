#!/usr/bin/env bash
# Paquetes de LINUX del job `package:linux` (cambio `instalador-escritorio`, lote 6).
#
# 1. Copia el `.deb` y el AppImage de ESTA version a `dist-release/` (el artefacto del job: en el
#    ensayo `RELEASE_DRY_RUN=1` es lo unico que se obtiene).
# 2. Escribe `<paquete>.sha256` en formato `sha256sum` (`<hash>  <nombre>`).
# 3. SOLO con etiqueta (`CI_COMMIT_TAG`) sube cada paquete y su suma al Generic Package Registry
#    con `JOB-TOKEN`. Sin etiqueta (ensayo) no se sube nada.
#
# Se filtra por la version del workspace porque `target/` se conserva entre ejecuciones y puede
# traer paquetes de versiones anteriores.
set -euo pipefail

release_dir="${CARGO_TARGET_DIR:-target}/release"
out="dist-release"

if [ -n "${CI_COMMIT_TAG:-}" ]; then
  version="${CI_COMMIT_TAG#v}"
else
  # `version = "X.Y.Z"` de la seccion [workspace.package] del Cargo.toml raiz.
  version="$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml | head -n 1)"
fi
if [ -z "$version" ]; then
  echo "no se pudo determinar la version del workspace" >&2
  exit 1
fi

rm -rf "$out"
mkdir -p "$out"
shopt -s nullglob
files=("$release_dir"/origami-patterns_"${version}"_*.deb "$release_dir"/origami-patterns_"${version}"_*.AppImage)
if [ "${#files[@]}" -eq 0 ]; then
  echo "no hay .deb ni .AppImage de la version $version en $release_dir" >&2
  exit 1
fi

registry="${CI_API_V4_URL:-}/projects/${CI_PROJECT_ID:-}/packages/generic/origami-patterns/${version}"
for f in "${files[@]}"; do
  name="$(basename "$f")"
  cp "$f" "$out/$name"
  (cd "$out" && sha256sum "$name" > "$name.sha256")
  cat "$out/$name.sha256"
  if [ -n "${CI_COMMIT_TAG:-}" ]; then
    for upload in "$name" "$name.sha256"; do
      curl --fail --silent --show-error --header "JOB-TOKEN: ${CI_JOB_TOKEN}" \
        --upload-file "$out/$upload" "$registry/$upload"
    done
  fi
done
