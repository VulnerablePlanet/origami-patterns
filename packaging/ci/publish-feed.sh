#!/usr/bin/env bash
# Empuja `latest.json` al repositorio de GitHub Pages que consultan las apps (change
# `actualizacion-automatica`). Es el ULTIMO paso de una release: hasta aqui nadie ve la version nueva.
#
# Reglas:
#  - UN commit por version en la rama `gh-pages`, que cambia solo el feed. Sin `--force`.
#  - El feed nunca BAJA de version (numero a numero: 0.10.0 > 0.9.0). Para retirar una version hay que
#    editarlo a mano en ese repositorio: el feed es el interruptor remoto.
#  - La misma version con el mismo contenido no hace nada (re-ejecutar el job es seguro). Con OTRO
#    contenido FALLA: una re-ejecucion legitima reutiliza el artefacto de `sign`, byte a byte, y una
#    version publicada es inmutable (`publish` tampoco deja cambiar sus activos). Si difiere, alguien
#    toco el feed o se volvio a firmar la version: lo decide una persona.
#  - Un feed previo que no se puede leer es un error, no «la primera vez».
#  - Dos etiquetas a la vez: sin candado entre ejecuciones (el `concurrency` de GitHub CANCELA la que
#    espera cuando llega otra, y podria cancelar la mayor). El push normal de git ya es atomico: si
#    otro se adelanto se rechaza, se vuelve a leer la rama y se vuelve a comparar.
#
# La deploy key (secreto `PAGES_DEPLOY_KEY`, entorno `pages-feed`) solo abre ESE repositorio. El host
# se comprueba contra `github_known_hosts`, versionado: nada de aceptar la clave que llegue.
set -euo pipefail

aqui="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=packaging/ci/lib-secreto.sh
. "$aqui/lib-secreto.sh"
# shellcheck source=packaging/ci/lib-release.sh
. "$aqui/lib-release.sh"

# Juntos son `UPDATE_FEED_URL` de la app (lo comprueba una guarda).
remoto="git@github.com:VulnerablePlanet/VulnerablePlanet.github.io.git"
rama="gh-pages"
ruta="updates/origami-patterns/latest.json"
intentos=5

manifiesto="$PWD/dist-signed/latest.json"
version="$(version_del_workspace)"
exigir_etiqueta "v$version"
comprobar_manifiesto "$manifiesto" "$version"

preparar_carpeta_secreta
volcar_secreto PAGES_DEPLOY_KEY "$SECRETO_DIR/deploy"

# Sin la configuracion del equipo (ni de git ni de ssh): lo que vale es lo que pone aqui.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null GIT_TERMINAL_PROMPT=0
printf -v GIT_SSH_COMMAND '%q ' ssh -F /dev/null -i "$SECRETO_DIR/deploy" \
  -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes -o ConnectTimeout=20 \
  -o StrictHostKeyChecking=yes -o "UserKnownHostsFile=$aqui/github_known_hosts" \
  -o GlobalKnownHostsFile=/dev/null -o HostKeyAlgorithms=ssh-ed25519
export GIT_SSH_COMMAND
# El commit lo firma el bot de Actions, no una persona.
export GIT_AUTHOR_NAME="github-actions[bot]" GIT_COMMITTER_NAME="github-actions[bot]"
export GIT_AUTHOR_EMAIL="41898282+github-actions[bot]@users.noreply.github.com"
export GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"

git init -q -b "$rama" "$SECRETO_DIR/paginas"
cd "$SECRETO_DIR/paginas"
git remote add origin "$remoto"

for intento in $(seq "$intentos"); do
  git fetch -q --depth 1 --no-tags origin "refs/heads/$rama" ||
    error "no se pudo leer la rama $rama de $remoto"
  git reset -q --hard FETCH_HEAD

  # Tres casos distintos: no hay feed (salida vacia), hay un archivo, o hay otra cosa.
  previo="$(git ls-tree HEAD -- "$ruta")"
  if [ -n "$previo" ]; then
    [[ "$previo" == "100644 blob "* ]] || error "$ruta de $rama no es un archivo normal: $previo"
    if ! publicada="$(git cat-file blob "HEAD:$ruta" | jq -ers 'if length == 1 then .[0].version else error("no es un objeto") end')" ||
      ! es_version "$publicada"; then
      error "no se puede leer la version del feed publicado: revisalo a mano en $rama"
    fi
    case "$(comparar_versiones "$version" "$publicada")" in
      -1) error "no se baja la version del feed: publica $publicada y esta es $version" ;;
      0)
        git cat-file blob "HEAD:$ruta" | cmp -s - "$manifiesto" ||
          error "el feed ya publica la version $version con OTRO contenido: revisalo a mano en $rama"
        echo "el feed ya publica $version: nada que hacer"
        exit 0
        ;;
    esac
  fi

  mkdir -p -- "$(dirname -- "$ruta")"
  cp -- "$manifiesto" "$ruta"
  git add -- "$ruta"
  git commit -q -m "feed: origami-patterns $version"
  # Lo que se empuja es, byte a byte, lo que se firmo (un `.gitattributes` podria traducirlo).
  git cat-file blob "HEAD:$ruta" | cmp -s - "$manifiesto" || error "git cambio el contenido del feed"
  if git push -q origin "HEAD:refs/heads/$rama"; then
    echo "feed publicado: ${publicada:-ninguna} -> $version"
    exit 0
  fi
  echo "push rechazado (intento $intento de $intentos): se vuelve a leer $rama" >&2
  sleep "$((intento * 3))"
done
error "no se pudo publicar el feed tras $intentos intentos: la Release esta publicada y el feed sigue como estaba; re-ejecuta solo este job"
