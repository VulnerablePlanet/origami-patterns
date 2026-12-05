#!/usr/bin/env bash
# Regenera TODOS los datos de prueba de la verificacion de firmas (change `actualizacion-automatica`).
#
# Uso (desde la raiz del repo; Docker, sin instalar nada en la maquina):
#   MSYS_NO_PATHCONV=1 docker run --rm -v "$PWD/client/src/update_check/testdata:/testdata" \
#     ubuntu:24.04 bash /testdata/generar.sh
# (en Git Bash de Windows, `$PWD` se escribe `C:/ruta/al/repo`).
#
# Porque asi: el formato del paquete firmado lo produce la CLI `minisign` 0.11 (la que usa el CI),
# no nuestro codigo; verificar contra su salida real es la prueba. Las claves privadas viven SOLO
# en un directorio temporal del contenedor y mueren con el: en el repo quedan las PUBLICAS y las
# firmas. Ninguna de estas claves es una de las reales (`packaging/keys/`); por eso cada ejecucion
# crea claves nuevas y hay que volver a confirmar todo el directorio.
#
# Cada `.sig` es el base64 (una linea) del texto minisign COMPLETO, como lo escribe cargo-packager y
# como llega en `signature` del manifiesto. El comentario de confianza lleva campos separados por
# TABULADOR: `timestamp:N<TAB>file:NOMBRE<TAB>version:X.Y.Z`.
set -euo pipefail

salida="$(cd "$(dirname "$0")" && pwd)"
trabajo="$(mktemp -d)"
trap 'rm -rf "$trabajo"' EXIT

if ! command -v minisign >/dev/null; then
  apt-get update -qq >/dev/null
  apt-get install -y -qq minisign >/dev/null
fi
echo "minisign: $(minisign -v 2>&1 | head -1)"

# Carga con bytes NO textuales (0x00, 0xFF, \r\n, \n): si un fin de linea la tradujera, la firma
# dejaria de verificar. Determinista: no cambia entre ejecuciones.
{
  printf 'paquete de prueba\r\nsegunda linea\n'
  printf '\x00\x01\x02\xfe\xff\r\n\x1a\x00'
  for i in $(seq 0 255); do printf "\x$(printf '%02x' "$i")"; done
} > "$trabajo/carga.bin"
cp "$trabajo/carga.bin" "$salida/carga.bin"

cd "$trabajo"
for nombre in prueba-principal prueba-reserva prueba-ajena; do
  minisign -G -W -p "$nombre.pub" -s "$nombre.key" >/dev/null
  cp "$nombre.pub" "$salida/$nombre.pub"
done

TAB=$'\t'
# firma <clave> <caso> <comentario de confianza> [opciones de minisign]
firma() {
  local clave="$1" caso="$2" comentario="$3"; shift 3
  rm -f carga.bin.minisig
  minisign -S -s "$clave.key" -m carga.bin -x carga.bin.minisig -t "$comentario" "$@" >/dev/null
  # Comprobacion de ida y vuelta con la propia CLI: lo que guardamos verifica de verdad.
  minisign -V -p "$clave.pub" -m carga.bin -x carga.bin.minisig >/dev/null
  base64 -w0 carga.bin.minisig > "$salida/$clave-$caso.sig"
}
campos() { printf 'timestamp:1764720000%sfile:carga.bin%s%s' "$TAB" "$TAB" "$1"; }

firma prueba-principal v0.2.0      "$(campos "version:0.2.0")"
firma prueba-principal v0.3.0      "$(campos "version:0.3.0")"
firma prueba-principal sin-version "$(printf 'timestamp:1764720000%sfile:carga.bin' "$TAB")"
# Un campo `version` repetido (aun con el mismo valor): ambiguo, se rechaza.
firma prueba-principal version-duplicada "$(campos "version:0.2.0${TAB}version:0.2.0")"
# `xversion:0.2.0` y `version:0.2.00` NO son el campo `version` con valor 0.2.0.
firma prueba-principal prefijo-x   "$(campos "xversion:0.2.0")"
firma prueba-principal cero-extra  "$(campos "version:0.2.00")"
# Prerelease y version que no es X.Y.Z.
firma prueba-principal prerelease  "$(campos "version:0.2.0-rc.1")"
# Firma heredada (sin prehash, `minisign -l`): la app NO la admite.
firma prueba-principal heredada    "$(campos "version:0.2.0")" -l
firma prueba-reserva   v0.2.0      "$(campos "version:0.2.0")"
firma prueba-ajena     v0.2.0      "$(campos "version:0.2.0")"

echo "hecho:"; ls -l "$salida"
