#!/usr/bin/env bash
# Como se maneja un secreto en los scripts de `release.yml` (change `actualizacion-automatica`).
# Se carga con `.` desde `sign.sh` (clave de firma) y `publish-feed.sh` (deploy key).
#
# Reglas, todas en un solo sitio:
#  - El secreto llega por una variable de ENTORNO del paso que lo usa, nunca por argumentos (los
#    argumentos de un proceso los ve cualquiera con `ps`).
#  - Se vuelca a un archivo 600 dentro de una carpeta 700 de `RUNNER_TEMP` y la variable se BORRA:
#    los programas que se lancen despues no lo heredan.
#  - La carpeta desaparece al salir, acabe el script bien, mal o por una senal.
#  - Se quitan los `\r`: `minisign` en Windows escribe CRLF (medido) y el secreto se subio desde alli.

# Si alguien lanza el script con `bash -x`, el rastro imprimiria el secreto: se apaga aqui, en
# silencio, antes de leer nada.
{ set +x; } 2>/dev/null

SECRETO_DIR=""
# Lo lee el script que carga esta biblioteca.
# shellcheck disable=SC2034
CONTRASENA=""

borrar_carpeta_secreta() {
  if [ -n "$SECRETO_DIR" ]; then rm -rf -- "$SECRETO_DIR"; fi
}

# Crea `$SECRETO_DIR` (700) y garantiza que se borra al salir. Todo lo temporal del script va ahi.
preparar_carpeta_secreta() {
  SECRETO_DIR="$(mktemp -d "${RUNNER_TEMP:?falta RUNNER_TEMP}/secreto.XXXXXXXX")"
  trap borrar_carpeta_secreta EXIT
  # Una senal termina el script CON su codigo y pasando por el `EXIT` de arriba.
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
}

# valor_del_secreto <nombre de la variable>: deja en `VALOR` su contenido sin `\r` ni saltos finales.
# Un secreto ausente es un error que nombra la VARIABLE, jamas su valor: un entorno mal configurado
# no debe acabar en «firmado con una clave vacia».
valor_del_secreto() {
  local nombre="$1"
  VALOR="${!nombre-}"
  unset "$nombre"
  VALOR="${VALOR//$'\r'/}"
  while [[ "$VALOR" == *$'\n' ]]; do VALOR="${VALOR%$'\n'}"; done
  if [ -z "${VALOR//[[:space:]]/}" ]; then
    echo "falta el secreto $nombre (vacio o sin definir)" >&2
    return 1
  fi
}

# volcar_secreto <nombre de la variable> <archivo>: lo escribe con permisos 600 y UN salto final
# (sin el, `ssh` rechaza una clave OpenSSH). `noclobber`: si el archivo ya existiera tendria los
# permisos de otro.
volcar_secreto() {
  local VALOR
  valor_del_secreto "$1"
  (umask 077; set -o noclobber; printf '%s\n' "$VALOR" > "$2")
}

# leer_contrasena <nombre de la variable>: la deja en `CONTRASENA` (sin exportar). Es UNA linea: lo
# que `minisign` lee de su entrada.
leer_contrasena() {
  local VALOR
  valor_del_secreto "$1"
  if [[ "$VALOR" == *$'\n'* ]]; then
    echo "el secreto $1 tiene mas de una linea: no es una contrasena" >&2
    return 1
  fi
  # shellcheck disable=SC2034
  CONTRASENA="$VALOR"
}
