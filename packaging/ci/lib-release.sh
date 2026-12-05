#!/usr/bin/env bash
# Reglas comunes de la firma y del feed (change `actualizacion-automatica`). Se carga con `.` desde
# `sign.sh`, `check-release.sh` y `publish-feed.sh`, que corren en la RAIZ del repositorio.
#
# Son las MISMAS que aplica la app antes de instalar (`client/src/update_check/`), puestas aqui para
# que un fallo se vea en el CI y no en los equipos de las personas. No toca ningun secreto.

# Todo lo que se publica lleva este prefijo; los nombres no dependen del `product-name` (con espacio).
NOMBRE_BASE="origami-patterns"
# `PACKAGE_MAX_BYTES` y `FEED_MAX_BYTES` de `endpoints.rs` (una guarda compara los numeros).
# shellcheck disable=SC2034
TOPE_PAQUETE=134217728
TOPE_FEED=65536

error() {
  echo "error: $1" >&2
  exit 1
}

# `X.Y.Z` canonica: sin ceros a la izquierda y con numeros que caben de sobra en la aritmetica de
# bash. La version firmada se compara como TEXTO en la app: `0.2.00` no valdria.
es_version() {
  [[ "$1" =~ ^(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})$ ]]
}

# La version de `[workspace.package]` del `Cargo.toml` raiz (misma lectura que `upload.sh`).
version_del_workspace() {
  local v
  v="$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\(.*\)".*/\1/p}' Cargo.toml | head -n 1)"
  es_version "$v" || error "la version del workspace no es X.Y.Z: '$v'"
  printf '%s' "$v"
}

# exigir_etiqueta <tag>: la ejecucion es el PUSH de esa etiqueta. Las condiciones de `release.yml` ya
# lo exigen; esto es la segunda barrera, sobre las variables que pone GitHub y un workflow no puede
# cambiar. Un `workflow_dispatch` lanzado sobre la etiqueta no pasa.
exigir_etiqueta() {
  if [ "${GITHUB_EVENT_NAME-}" != push ] || [ "${GITHUB_REF-}" != "refs/tags/$1" ]; then
    error "solo con el push de la etiqueta $1 (evento '${GITHUB_EVENT_NAME-}', ref '${GITHUB_REF-}')"
  fi
}

# url_de_releases: `https://github.com/<owner>/<repo>/releases` de ESTE repositorio. Los segmentos
# son los que admite `is_allowed_notice_url`: con otros, la app no abriria la pagina de la version.
url_de_releases() {
  local repo="${GITHUB_REPOSITORY-}"
  if ! [[ "$repo" =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]] || [[ "/$repo/" == *..* ]] || [[ "/$repo/" == */./* ]]; then
    error "GITHUB_REPOSITORY no es <owner>/<repo>: '$repo'"
  fi
  printf 'https://github.com/%s/releases' "$repo"
}

# comprobar_manifiesto <archivo> <version>: es UN objeto JSON, cabe en el tope del feed y dice
# exactamente lo que la app espera de ESTA version: `version`, la `page` de la Release (el binario no
# lleva enlace de reserva) y las dos plataformas, cada una con su activo de esta etiqueta.
comprobar_manifiesto() {
  local archivo="$1" version="$2" base
  base="$(url_de_releases)"
  [ "$(wc -c < "$archivo")" -le "$TOPE_FEED" ] || error "$archivo pasa del tope del feed: la app no lo leeria"
  # Las variables de este programa son de jq.
  # shellcheck disable=SC2016
  jq -es --arg version "$version" --arg base "$base" --arg nombre "$NOMBRE_BASE" '
    def activo($final; $formato):
      (.url | type == "string" and startswith($base + "/download/v" + $version + "/" + $nombre + "_" + $version + "_")
        and endswith($final) and (ltrimstr($base + "/download/v" + $version + "/") | test("^[A-Za-z0-9._-]+\\z")))
      and .format == $formato
      and (.signature | type == "string" and test("^[A-Za-z0-9+/]+=*\\z"));
    length == 1 and (.[0]
      | .version == $version
      and .page == $base + "/tag/v" + $version
      and (.platforms | keys) == ["linux-x86_64", "windows-x86_64"]
      and (.platforms["windows-x86_64"] | activo("-setup.exe"; "nsis"))
      and (.platforms["linux-x86_64"] | activo(".AppImage"; "appimage")))
  ' "$archivo" > /dev/null || error "$archivo no es el manifiesto de la version $version de $base"
}

# verificar_firma <paquete> <nombre> <firma en base64> <clave.pub> <version>: lo que hara la app con
# el paquete descargado (`verify_package`), hecho con la CLI de referencia: firma con prehash, de ESA
# clave, sobre ESOS bytes, y comentario firmado `timestamp:N<TAB>file:NOMBRE<TAB>version:X.Y.Z`.
verificar_firma() {
  local paquete="$1" nombre="$2" firma="$3" publica="$4" version="$5" texto comentario numero tab=$'\t'
  texto="$(mktemp "${RUNNER_TEMP:?falta RUNNER_TEMP}/minisig.XXXXXXXX")"
  if ! printf '%s' "$firma" | base64 -d > "$texto" 2> /dev/null; then
    rm -f -- "$texto"
    error "$nombre: la firma no es base64"
  fi
  # `RU` es el base64 de `ED`: Ed25519 con prehash. La heredada (`Ed`) la app la rechaza.
  if [[ "$(sed -n 2p "$texto")" != RU* ]]; then
    rm -f -- "$texto"
    error "$nombre: firma sin prehash: la app no la acepta"
  fi
  if ! comentario="$(minisign -V -H -Q -p "$publica" -m "$paquete" -x "$texto")"; then
    rm -f -- "$texto"
    error "$nombre no verifica con $publica"
  fi
  rm -f -- "$texto"
  # `timestamp:N`, y TODO lo demas exacto: ni un campo de mas (`version` repetida es ambigua).
  numero="${comentario#timestamp:}"
  numero="${numero%%"$tab"*}"
  if ! [[ "$numero" =~ ^[0-9]+$ ]] ||
    [ "$comentario" != "timestamp:$numero${tab}file:$nombre${tab}version:$version" ]; then
    error "$nombre: el comentario firmado no es el de la version $version: '$comentario'"
  fi
}

# comparar_versiones <a> <b>: escribe `-1`, `0` o `1`. Numero a numero: `0.10.0` es MAYOR que `0.9.0`
# (como texto seria menor). Las dos deben haber pasado por `es_version`.
comparar_versiones() {
  local a b i
  IFS=. read -r -a a <<< "$1"
  IFS=. read -r -a b <<< "$2"
  for i in 0 1 2; do
    if [ "${a[i]}" -lt "${b[i]}" ]; then printf -- '-1'; return; fi
    if [ "${a[i]}" -gt "${b[i]}" ]; then printf '1'; return; fi
  done
  printf '0'
}
