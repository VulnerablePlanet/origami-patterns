#!/usr/bin/env bash
# El ejecutable de release NO lleva el modo de prueba del actualizador (change
# `actualizacion-automatica`, D10). Lo llama `package-linux`; su gemelo `check-binary.ps1`, el de
# Windows. Uso, en la raiz del repositorio:
#
#   check-binary.sh target/release/origami-patterns
#
# `ORIGAMI_UPDATE_TEST_*` son las variables con las que una build de DEPURACION cambia el feed y la
# clave de confianza. Solo existen bajo `cfg(debug_assertions)`; si aparecieran en lo que se publica,
# cualquiera que controle el entorno de la app podria hacerle instalar lo que quisiera. Una guarda lo
# vigila en el codigo; esto lo comprueba en los BYTES, que es lo que se distribuye. Se mira el
# ejecutable COMPILADO, no el instalador: dentro de un `.deb` o un AppImage va comprimido.
set -euo pipefail

binario="${1:?uso: check-binary.sh <ejecutable>}"
prohibido="ORIGAMI_UPDATE_TEST_"

error() {
  echo "error: $1" >&2
  exit 1
}

[ -f "$binario" ] || error "$binario no existe: no hay nada que comprobar"

# contiene <opcion de grep: F o P> <patron>: 0 si esta, 1 si no. Cualquier otro codigo de grep (un
# archivo que no se puede leer) es un ERROR, no un «no esta».
contiene() {
  local rc=0
  LC_ALL=C grep -a -q "-$1" -e "$2" -- "$binario" || rc=$?
  [ "$rc" -le 1 ] || error "grep fallo ($rc) al leer $binario"
  return "$rc"
}

# Control positivo: las claves publicas embebidas SI tienen que estar. Si no se encuentran, no se esta
# mirando la app (o la busqueda no funciona) y «no aparece el literal» no significaria nada.
shopt -s nullglob
claves=(packaging/keys/*.pub)
[ "${#claves[@]}" -gt 0 ] || error "no hay claves publicas en packaging/keys con las que controlar la busqueda"
for c in "${claves[@]}"; do
  cuerpo="$(sed -n 2p "$c" | tr -d '\r')"
  [ -n "$cuerpo" ] || error "$c no tiene la linea de la clave"
  contiene F "$cuerpo" || error "$binario no lleva la clave de $c: no es la app que verificara las actualizaciones"
done

# Como texto de Rust (UTF-8, aqui ASCII) y como UTF-16LE (cadenas anchas de la API de Windows): en
# este, cada letra va seguida de un byte cero.
if contiene F "$prohibido"; then error "$binario contiene $prohibido en ASCII"; fi
ancho=""
for ((i = 0; i < ${#prohibido}; i++)); do ancho+="${prohibido:i:1}\x00"; done
if contiene P "$ancho"; then error "$binario contiene $prohibido en UTF-16LE"; fi
echo "$binario: lleva las ${#claves[@]} claves y va sin el literal de prueba ($(wc -c < "$binario") bytes)"
