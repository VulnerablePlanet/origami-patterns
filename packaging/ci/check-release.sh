#!/usr/bin/env bash
# Ultima comprobacion ANTES de mover el feed (change `actualizacion-automatica`): baja lo que las
# apps van a bajar, de donde lo van a bajar, y lo verifica como lo van a verificar.
#
# Por que aqui y no en `publish`: mientras la Release es un BORRADOR sus activos responden bajo una
# direccion provisional (`…/releases/download/untagged-<hex>/…`) y la pagina de la etiqueta no existe,
# asi que las URLs definitivas solo se pueden probar con la Release ya publicada. El feed se publica
# despues: si algo falla aqui, las apps siguen viendo la version anterior.
#
# Sin secretos y sin token: descarga anonima, como la de cualquiera. La deploy key solo existe en el
# paso siguiente (`publish-feed.sh`).
set -euo pipefail

aqui="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=packaging/ci/lib-release.sh
. "$aqui/lib-release.sh"

manifiesto="dist-signed/latest.json"
version="$(version_del_workspace)"
exigir_etiqueta "v$version"
comprobar_manifiesto "$manifiesto" "$version"
releases="$(url_de_releases)"

bajado="$(mktemp -d "${RUNNER_TEMP:?falta RUNNER_TEMP}/publicado.XXXXXXXX")"
trap 'rm -rf -- "$bajado"' EXIT

# descargar <url> <archivo>: 200 o error. Reintenta tambien los 404 (recien publicada, la direccion
# puede tardar unos segundos en existir), con un numero ACOTADO de intentos, y solo por `https`.
descargar() {
  echo "comprobando $1"
  curl --fail --silent --show-error --location --max-redirs 5 \
    --proto =https --proto-redir =https \
    --connect-timeout 10 --max-time 300 \
    --retry 6 --retry-delay 10 --retry-max-time 600 --retry-all-errors \
    --max-filesize "$TOPE_PAQUETE" \
    --output "$2" "$1" || error "$1 no responde: el feed no se publica"
}

descargar "$releases/tag/v$version" "$bajado/pagina"
descargar "$releases/download/v$version/latest.json" "$bajado/latest.json"
cmp -s -- "$bajado/latest.json" "$manifiesto" ||
  error "el latest.json de la Release no es el que se firmo en esta ejecucion"

for plataforma in windows-x86_64 linux-x86_64; do
  url="$(jq -er --arg p "$plataforma" '.platforms[$p].url' "$manifiesto")"
  firma="$(jq -er --arg p "$plataforma" '.platforms[$p].signature' "$manifiesto")"
  nombre="${url##*/}"
  descargar "$url" "$bajado/$nombre"
  verificar_firma "$bajado/$nombre" "$nombre" "$firma" packaging/keys/principal.pub "$version"
  echo "publicado y verificado: $nombre"
done
