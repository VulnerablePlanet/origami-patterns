#!/usr/bin/env bash
# Herramientas FIJADAS para crear el AppImage (change `actualizacion-automatica`, 5.11b). Uso:
#
#   appimage-tools.sh prepare            antes de `cargo packager`: las deja en su cache y escribe por
#                                        la salida estandar, SOLO, `LDAI_RUNTIME_FILE=<ruta>`
#   appimage-tools.sh check <AppImage>   despues: se usaron esas y el AppImage lleva ese runtime
#
# Por que existe. cargo-packager 0.11.8: `package/appimage/mod.rs` baja a su cache lo que no encuentre
# alli, sin comprobar nada y con modo 0764, y el plugin lo toma de `continuous`, una etiqueta que su
# autor mueve. Dentro del plugin va `appimagetool`, que a su vez baja el runtime de otro `continuous`,
# y ese runtime es el codigo que se ejecuta al abrir el AppImage que firmamos. El 2026-12-01 el plugin
# cambio y el empaquetado dejo de funcionar sin que cambiara nada aqui; tambien podria haber cambiado
# sin que nadie lo notara.
#
# Subir una version es un cambio de este archivo: direccion con etiqueta FIJA, suma (calculada sobre lo
# bajado y contrastada con el `digest` que da la API de GitHub) y una prueba en un contenedor. El plugin
# tiene que aceptar `LDAI_RUNTIME_FILE` (lo pasa como `--runtime-file`). Al subir cargo-packager hay que
# volver a leer que descarga: lo exige una guarda.
set -euo pipefail

# "<nombre en la cache> <SHA-256> <direccion>". Los tres primeros nombres son los que busca el
# packager. Las dos etiquetas de tauri-apps no llevan version: a esas las fija solo la suma.
HERRAMIENTAS=(
  "AppRun-x86_64 f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64"
  "linuxdeploy-x86_64.AppImage e762bea85c8eb0d4b3508d46e5c1f037f717d0f9303ae3b4aafc8b04991fa1ef https://github.com/tauri-apps/binary-releases/releases/download/linuxdeploy/linuxdeploy-x86_64.AppImage"
  "linuxdeploy-plugin-appimage.AppImage 992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3 https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/1-alpha-20250213-1/linuxdeploy-plugin-appimage-x86_64.AppImage"
  "runtime-x86_64 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
)

error() {
  echo "error: $1" >&2
  exit 1
}

# La cache del packager: `dirs::cache_dir()` es `$XDG_CACHE_HOME` si es ABSOLUTA y, si no,
# `$HOME/.cache`. (Sin HOME miraria en /etc/passwd: aqui es un error.)
carpeta_del_packager() {
  local base="${XDG_CACHE_HOME-}"
  if [[ "$base" != /* ]]; then
    [ -n "${HOME-}" ] || error "falta HOME: no se sabe donde esta la cache de cargo-packager"
    base="$HOME/.cache"
  fi
  printf '%s/.cargo-packager/AppImage' "$base"
}

# suma <nombre> <archivo>: su SHA-256. Antes de usar linuxdeploy, el packager le pone a cero los 3
# bytes de la marca de AppImage (`dd ... count=3 seek=8`): se suma con la marca en su sitio, y asi el
# archivo ya modificado es el mismo. Solo ese archivo y solo ese cambio.
suma() {
  local marca=""
  if [ "$1" = linuxdeploy-x86_64.AppImage ]; then
    marca="$(od -An -tx1 -j8 -N3 -- "$2" | tr -d ' \n')"
  fi
  if [ "$marca" = 000000 ]; then
    { head -c 8 -- "$2"; printf 'AI\002'; tail -c +12 -- "$2"; } | sha256sum | cut -d' ' -f1
  else
    sha256sum < "$2" | cut -d' ' -f1
  fi
}

# es_la_fijada <nombre> <suma> <archivo>: un archivo normal (no un enlace) con esos bytes.
es_la_fijada() {
  [ -f "$3" ] && [ ! -L "$3" ] && [ "$(suma "$1" "$3")" = "$2" ]
}

# poner <nombre> <suma> <direccion>: deja la herramienta fijada en su sitio o falla sin dejar ninguna:
# el packager usaria, sin mirarla, la que encontrase. Se baja aparte y entra ya comprobada.
poner() {
  local nombre="$1" esperada="$2" url="$3" destino="$carpeta/$1" hay
  if ! es_la_fijada "$nombre" "$esperada" "$destino"; then
    rm -f -- "$destino"
    echo "bajando $url" >&2
    curl --fail --silent --show-error --location --max-redirs 5 \
      --proto =https --proto-redir =https \
      --connect-timeout 10 --max-time 300 \
      --retry 4 --retry-delay 5 --retry-max-time 600 --retry-all-errors \
      --output "$bajado" "$url" >&2 || error "$nombre: no se pudo bajar de $url"
    hay="$(sha256sum < "$bajado" | cut -d' ' -f1)"
    [ "$hay" = "$esperada" ] ||
      error "$nombre no es el fijado: SHA-256 $hay, se esperaba $esperada ($url)"
    mv -- "$bajado" "$destino"
  fi
  # 0755 y no 0764: `AppRun` se copia tal cual al AppImage y tiene que poder ejecutarlo cualquiera.
  chmod 0755 -- "$destino"
  echo "fijada: $nombre ($esperada)" >&2
}

preparar() {
  local h nombre esperada url
  mkdir -p -- "$carpeta"
  # En la carpeta de al lado: mismo disco (el `mv` es de una vez) y fuera de donde mira el packager.
  bajado="$(mktemp "${carpeta%/*}/descarga.XXXXXXXX")"
  trap 'rm -f -- "$bajado"' EXIT
  for h in "${HERRAMIENTAS[@]}"; do
    read -r nombre esperada url <<< "$h"
    poner "$nombre" "$esperada" "$url"
  done
  printf 'LDAI_RUNTIME_FILE=%s/runtime-x86_64\n' "$carpeta"
}

comprobar() {
  local appimage="$1" runtime="$carpeta/runtime-x86_64" nombres="" h nombre esperada f desde fin total
  [ -f "$appimage" ] || error "$appimage no existe: no hay AppImage que comprobar"
  for h in "${HERRAMIENTAS[@]}"; do
    read -r nombre esperada _ <<< "$h"
    es_la_fijada "$nombre" "$esperada" "$carpeta/$nombre" ||
      error "$nombre no es el fijado despues de empaquetar"
    nombres+="/$nombre/"
  done
  # Otro archivo aqui es algo que el packager bajo por su cuenta.
  shopt -s nullglob dotglob
  for f in "$carpeta"/*; do
    [[ "$nombres" == *"/${f##*/}/"* ]] || error "el packager uso tambien ${f##*/}, que nadie ha fijado"
  done

  # El AppImage empieza por el runtime, byte a byte, salvo los 16 de `.digest_md5`, donde
  # `appimagetool` escribe el resumen del contenido (medido; las otras secciones reservadas son para la
  # firma GPG y la actualizacion propia de AppImage, que no se usan).
  desde="$(LC_ALL=C readelf -SW "$runtime" |
    sed -n 's/^.* \.digest_md5  *PROGBITS  *[0-9a-f]*  *\([0-9a-f]*\) 000010 .*$/\1/p')" || desde=""
  [[ "$desde" =~ ^[0-9a-f]+$ ]] || error "no se encuentra .digest_md5 (16 bytes) en $runtime"
  desde=$((16#$desde))
  fin=$((desde + 16))
  total="$(wc -c < "$runtime")"
  if ! cmp -n "$desde" -- "$runtime" "$appimage" >&2 ||
    ! cmp -i "$fin" -n "$((total - fin))" -- "$runtime" "$appimage" >&2; then
    error "$appimage no lleva el runtime fijado"
  fi
  echo "$appimage: lleva el runtime fijado ($total bytes) y se creo con las herramientas fijadas"
}

carpeta="$(carpeta_del_packager)"
case "$#:${1-}" in
  1:prepare) preparar ;;
  2:check) comprobar "$2" ;;
  *) error "uso: appimage-tools.sh prepare | appimage-tools.sh check <AppImage>" ;;
esac
