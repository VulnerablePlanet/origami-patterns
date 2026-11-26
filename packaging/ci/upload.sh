#!/usr/bin/env bash
# Paquetes de LINUX del job `package-linux` de `release.yml` (cambio `migracion-github`).
#
# 1. Copia el `.deb` y el AppImage de ESTA version a `dist-release/` (el artefacto del job).
# 2. Escribe `<paquete>.sha256` en formato `sha256sum` (`<hash>  <nombre>`).
#
# NO sube nada: la publicacion la hace el job `publish` (una Release en borrador que solo se
# publica con todos los assets). Asi el ensayo (`workflow_dispatch`) y la etiqueta empaquetan igual.
#
# La version sale del `Cargo.toml` raiz, y es la misma que la etiqueta porque `check-tag` la compara
# antes de empaquetar. Se filtra por ella para no recoger paquetes de otra version.
set -euo pipefail

release_dir="${CARGO_TARGET_DIR:-target}/release"
out="dist-release"

# `version = "X.Y.Z"` de la seccion [workspace.package] del Cargo.toml raiz.
version="$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml | head -n 1)"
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

for f in "${files[@]}"; do
  name="$(basename "$f")"
  cp "$f" "$out/$name"
  (cd "$out" && sha256sum "$name" > "$name.sha256")
  cat "$out/$name.sha256"
done
