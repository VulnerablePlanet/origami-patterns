#!/usr/bin/env bash
# Firma los paquetes y genera `latest.json` (change `actualizacion-automatica`). Lo comparten los dos
# jobs de firma de `release.yml`, para que el ensayo ejercite el mismo camino que la etiqueta:
#
#   sign.sh release     job `sign`: clave REAL, del entorno `release-signing`. Solo con el push de la
#                       etiqueta de esta version.
#   sign.sh rehearsal   job `sign-rehearsal`: clave EFIMERA, creada aqui y sin contrasena. Sin secretos.
#
# Entrada: `dist-release/` (los tres paquetes y sus `.sha256`, tal como los dejan `upload.*`).
# Salida:  `dist-signed/`: un `.sig` por paquete y `latest.json`; NADA mas (en el ensayo, ademas,
#          `efimera.pub`, la publica con la que se verifican).
#
# Cada `.sig` es el base64 del texto minisign completo (formato de cargo-packager) y su comentario
# FIRMADO declara la version: asi no se puede servir un paquete viejo con el numero de uno nuevo.
#
# Antes de terminar se verifica cada firma con la clave publica VERSIONADA (la que va dentro de la
# app). Si el secreto no fuera su pareja, se descubre aqui y no en los equipos de las personas.
#
# No compila nada: aqui vive la clave, y compilar ejecutaria codigo de terceros a su lado.
set -euo pipefail

aqui="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=packaging/ci/lib-secreto.sh
. "$aqui/lib-secreto.sh"
# shellcheck source=packaging/ci/lib-release.sh
. "$aqui/lib-release.sh"

modo="${1-}"
entrada="dist-release"
salida="dist-signed"

version="$(version_del_workspace)"
tag="v$version"
case "$modo" in
  release)
    exigir_etiqueta "$tag"
    ;;
  rehearsal)
    if [ -n "${MINISIGN_SECRET_KEY-}${MINISIGN_PASSWORD-}" ]; then
      error "el ensayo no usa secretos: quitalos del job"
    fi
    ;;
  *) error "uso: sign.sh release|rehearsal" ;;
esac
releases="$(url_de_releases)"

# --- Que se firma: UN paquete de cada, de esta version, con su suma buena, y nada mas ------------

shopt -s nullglob
# unico <sufijo>: deja en `UNICO` el nombre del paquete de esta version que acaba asi.
unico() {
  local hay=("$entrada/${NOMBRE_BASE}_${version}_"*"$1")
  [ "${#hay[@]}" -eq 1 ] || error "$entrada debe traer un paquete *$1 de la version $version y trae ${#hay[@]}"
  UNICO="$(basename -- "${hay[0]}")"
}
unico .deb && deb="$UNICO"
unico -setup.exe && exe="$UNICO"
unico .AppImage && appimage="$UNICO"
paquetes=("$deb" "$exe" "$appimage")

# `publish` sube la carpeta entera: un archivo de mas acabaria en la Release.
todo=("$entrada"/*)
[ "${#todo[@]}" -eq 6 ] || error "$entrada debe traer 3 paquetes y 3 .sha256 y trae: ${todo[*]}"

for n in "${paquetes[@]}"; do
  # GitHub cambia los espacios y los caracteres especiales al subir un activo: la `url` del
  # manifiesto y el `file:` firmado nombrarian algo que no existe.
  [[ "$n" =~ ^[A-Za-z0-9]([A-Za-z0-9._-]*[A-Za-z0-9])?$ ]] || error "'$n': GitHub lo renombraria al subirlo"
  # La suma es la de ESTE archivo (una linea con su nombre), no una cualquiera que cuadre.
  if [ "$(cat -- "$entrada/$n.sha256")" != "$(cd "$entrada" && sha256sum -- "$n")" ]; then
    error "$n no coincide con su .sha256: lo descargado no es lo que se empaqueto"
  fi
done
for n in "$exe" "$appimage"; do
  if [ "$(wc -c < "$entrada/$n")" -gt "$TOPE_PAQUETE" ]; then
    error "$n pasa de $TOPE_PAQUETE bytes: la app no lo descargaria"
  fi
done

# --- Con que clave -------------------------------------------------------------------------------

preparar_carpeta_secreta
clave="$SECRETO_DIR/firma.key"
rm -rf -- "$salida"
mkdir -p -- "$salida"
if [ "$modo" = release ]; then
  volcar_secreto MINISIGN_SECRET_KEY "$clave"
  leer_contrasena MINISIGN_PASSWORD
  publica="packaging/keys/principal.pub"
else
  publica="$salida/efimera.pub"
  (umask 077 && minisign -G -W -p "$publica" -s "$clave" < /dev/null > /dev/null)
  chmod 644 -- "$publica"
  # Nadie debe poder instalar lo firmado en un ensayo.
  embebidas=(packaging/keys/*.pub)
  [ "${#embebidas[@]}" -gt 0 ] || error "no hay claves publicas en packaging/keys"
  for e in "${embebidas[@]}"; do
    if [ "$(sed -n 2p "$e")" = "$(sed -n 2p "$publica")" ]; then
      error "la clave efimera es una de las embebidas ($e)"
    fi
  done
fi

# --- Firma y verificacion --------------------------------------------------------------------------

ahora="$(date -u +%s)"
# firmar <nombre>: la contrasena entra por la ENTRADA (`printf` es interno de bash: no sale en `ps`).
# Con la clave efimera no hay contrasena y minisign no lee nada.
firmar() {
  local n="$1" comentario
  comentario="timestamp:$ahora"$'\t'"file:$n"$'\t'"version:$version"
  printf '%s\n' "$CONTRASENA" |
    minisign -S -s "$clave" -m "$entrada/$n" -x "$SECRETO_DIR/$n.minisig" -t "$comentario" > /dev/null
  base64 -w0 -- "$SECRETO_DIR/$n.minisig" > "$salida/$n.sig"
  verificar_firma "$entrada/$n" "$n" "$(cat -- "$salida/$n.sig")" "$publica" "$version"
  echo "firmado y verificado: $n"
}
for n in "${paquetes[@]}"; do firmar "$n"; done

# --- El manifiesto -----------------------------------------------------------------------------------

# El `.deb` se firma, pero no se anuncia: lo actualiza el gestor de paquetes, no la app.
# shellcheck disable=SC2016
jq -n \
  --arg version "$version" \
  --arg fecha "$(date -u -d "@$ahora" +%Y-%m-%dT%H:%M:%SZ)" \
  --arg releases "$releases" \
  --arg exe "$exe" --arg firma_exe "$(cat -- "$salida/$exe.sig")" \
  --arg appimage "$appimage" --arg firma_appimage "$(cat -- "$salida/$appimage.sig")" '
  ($releases + "/download/v" + $version + "/") as $descarga
  | {
      version: $version,
      notes: ("Origami Patterns v" + $version),
      pub_date: $fecha,
      page: ($releases + "/tag/v" + $version),
      platforms: {
        "windows-x86_64": {url: ($descarga + $exe), signature: $firma_exe, format: "nsis"},
        "linux-x86_64": {url: ($descarga + $appimage), signature: $firma_appimage, format: "appimage"}
      }
    }' > "$salida/latest.json"
comprobar_manifiesto "$salida/latest.json" "$version"

# El job sube `dist-signed/` entera como artefacto (que cualquiera puede descargar): se comprueba que
# solo hay lo que debe haber.
esperado=("${paquetes[@]/%/.sig}" latest.json)
if [ "$modo" = rehearsal ]; then esperado+=(efimera.pub); fi
shopt -s dotglob
hay=("$salida"/*)
if [ "$(printf '%s\n' "${hay[@]##*/}" | sort)" != "$(printf '%s\n' "${esperado[@]}" | sort)" ]; then
  error "$salida trae algo que no son las firmas y el manifiesto: ${hay[*]}"
fi
echo "listo: $salida de la version $version ($modo)"
