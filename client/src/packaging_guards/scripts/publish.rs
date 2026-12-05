//! El job `publish` de `release.yml`, EJECUTADO (change `actualizacion-automatica`, 5.6).
//!
//! Ese job tiene permiso de escritura y por eso no hace checkout: su guion vive dentro del YAML. Aqui
//! se extrae del workflow tal cual y corre con `bash -e` (como lo lanza GitHub) contra un `gh` de
//! mentira que guarda la Release en una carpeta, con las dos cosas del de verdad que importan: en un
//! BORRADOR las direcciones de los activos son provisionales (`untagged-...`) y GitHub puede cambiar
//! el nombre de un activo al subirlo.

use super::super::release_update::{guion, pasos};
use super::super::{read, wf_job, WF_REL};
use super::*;

/// `gh` de mentira. Estado en `registro/release/`: `estado` (`draft` o `published`) y `activos/`.
const GH_FALSO: &str = r##"#!/usr/bin/env bash
set -euo pipefail
[ "${GH_TOKEN-}" = token-inventado ] || { echo "sin token" >&2; exit 4; }
[ "${GH_REPO-}" = owner/repo-de.prueba ] || { echo "otro repositorio: ${GH_REPO-}" >&2; exit 4; }
R="$REGISTRO/release"
echo "$*" >> "$REGISTRO/gh"
con_jq() { # con_jq <json> <argumentos...>: aplica el `--jq` que venga
  local json="$1" f=.; shift
  while [ $# -gt 0 ]; do [ "$1" = --jq ] && f="$2"; shift; done
  jq -r "$f" <<< "$json"
}
borrador() { if [ "$(cat "$R/estado")" = draft ]; then echo true; else echo false; fi; }
activos() {
  local base=releases/download/v0.10.0 f estado
  [ "$(borrador)" = true ] && base=releases/download/untagged-0123456789abcdef
  for f in "$R/activos"/*; do
    [ -e "$f" ] || continue
    estado=uploaded; [ "$(basename "$f")" = "${GH_A_MEDIAS-}" ] && estado=starter
    jq -n --arg n "$(basename "$f")" --arg s "$estado" --arg u "https://github.com/$GH_REPO/$base/$(basename "$f")" \
      '{name: $n, state: $s, url: $u}'
  done | jq -s .
}
case "$1 ${2-}" in
  "api --paginate")
    [ -z "${GH_SIN_RED-}" ] || { echo "error connecting to api.github.com" >&2; exit 1; }
    [ "$3" = "repos/$GH_REPO/releases?per_page=100" ] || exit 64
    lista='[{"tag_name":"v0.9.0","draft":false}]'
    if [ -f "$R/estado" ]; then
      lista="$(jq --argjson d "$(borrador)" '. + [{tag_name: "v0.10.0", draft: $d}]' <<< "$lista")"
      [ -z "${GH_REPETIDA-}" ] || lista="$(jq '. + [{tag_name: "v0.10.0", draft: true}]' <<< "$lista")"
    fi
    con_jq "$lista" "$@" ;;
  "release create")
    [[ " $* " == *" --draft "* && " $* " == *" --verify-tag "* ]] || { echo "debe crear un borrador de una etiqueta que existe" >&2; exit 64; }
    [ ! -f "$R/estado" ] || { echo "ya hay una Release" >&2; exit 1; }
    mkdir -p "$R/activos"; echo draft > "$R/estado" ;;
  "release upload")
    [ "$(borrador)" = true ] || { echo "se toco una Release publicada" >&2; exit 64; }
    shift 3
    for f in "$@"; do
      [ "$f" = --clobber ] && continue
      n="$(basename "$f")"
      [ "$n" = "${GH_RENOMBRA-}" ] && n="${n/_/.}"
      cp "$f" "$R/activos/$n"
      [ "$n" = "${GH_CORROMPE-}" ] && echo basura >> "$R/activos/$n"
    done; true ;;
  "release view") con_jq "{\"assets\": $(activos)}" "$@" ;;
  "release download")
    while [ $# -gt 0 ]; do [ "$1" = --dir ] && destino="$2"; shift; done
    mkdir -p "$destino"; cp "$R/activos"/* "$destino/" ;;
  "release edit")
    [[ " $* " == *" --draft=false "* ]] || exit 64
    echo published > "$R/estado" ;;
  *) echo "gh inesperado: $*" >&2; exit 64 ;;
esac
"##;

/// El guion del paso `nombre` del job `publish`.
fn guion_de(nombre: &str) -> String {
    let job = wf_job(&read(WF_REL), "publish").unwrap();
    let titulo = format!("      - name: {nombre}");
    let paso = pasos(&job).into_iter().find(|p| p.lines().next() == Some(&titulo));
    guion(&paso.unwrap_or_default())
}

/// `dist-release/` como la deja la descarga de los artefactos: paquetes, sumas, firmas y manifiesto.
fn banco_de_publish() -> Banco {
    let mut b = banco_de_release();
    firmar(&b, "release").bien();
    b.quita("MINISIGN_SECRET_KEY").quita("MINISIGN_PASSWORD");
    for n in nombres(&b.ruta("trabajo/dist-signed")) {
        let de = b.ruta(&format!("trabajo/dist-signed/{n}"));
        fs::rename(de, b.ruta(&format!("trabajo/dist-release/{n}"))).unwrap();
    }
    b.doble("gh", GH_FALSO);
    b.pon("GH_TOKEN", "token-inventado").pon("GH_REPO", REPO).pon("TAG", "v0.10.0");
    b
}

/// Corre los dos guiones del job, en orden y parando en el primero que falle.
fn job_publish(b: &Banco) -> Salida {
    let sumas = b.bash(&["-e", "-c", &guion_de("Sumas de todo lo que se publica")]);
    if sumas.codigo != Some(0) {
        return sumas;
    }
    b.bash(&["-e", "-c", &guion_de("Publicar la Release")])
}

fn estado(b: &Banco) -> String {
    b.registro("release/estado").trim().to_string()
}

#[test]
fn publish_sube_todo_a_un_borrador_lo_compara_y_lo_ultimo_es_hacerlo_publico() {
    let b = banco_de_publish();
    job_publish(&b).bien();
    assert_eq!(estado(&b), "published");
    let mut esperado = vec!["SHA256SUMS".to_string(), "latest.json".to_string()];
    for p in PAQUETES {
        esperado.extend([p.to_string(), format!("{p}.sha256"), format!("{p}.sig")]);
    }
    esperado.sort();
    assert_eq!(nombres(&b.ruta("registro/release/activos")), esperado);
    let sumas = b.registro("release/activos/SHA256SUMS");
    let mut con_suma: Vec<&str> =
        sumas.lines().filter_map(|l| l.split_once("  ")).map(|(_, n)| n).collect();
    con_suma.sort_unstable();
    let mut debian: Vec<&String> =
        esperado.iter().filter(|n| *n != "SHA256SUMS" && !n.ends_with(".sha256")).collect();
    debian.sort_unstable();
    assert_eq!(con_suma, debian, "paquetes, firmas y manifiesto llevan suma");
    let gh = b.registro("gh");
    let ordenes: Vec<String> =
        gh.lines().map(|l| l.split(' ').take(2).collect::<Vec<_>>().join(" ")).collect();
    assert_eq!(
        ordenes,
        [
            "api --paginate",
            "release create",
            "release upload",
            "release view",
            "release download",
            "release edit"
        ]
    );
}

#[test]
fn publish_falla_en_borrador_si_lo_subido_no_es_lo_que_anuncia_el_manifiesto() {
    for (clave, valor, motivo) in [
        ("GH_RENOMBRA", EXE, "los activos de la Release no son los de esta ejecucion"),
        ("GH_A_MEDIAS", APPIMAGE, "los activos de la Release no son los de esta ejecucion"),
        ("GH_CORROMPE", EXE, "lo subido no es lo que se empaqueto y firmo"),
    ] {
        let mut b = banco_de_publish();
        b.pon(clave, valor);
        job_publish(&b).mal(motivo);
        assert_eq!(estado(&b), "draft", "{clave}: la Release sigue en borrador");
    }
}

#[test]
fn publish_falla_en_borrador_si_el_manifiesto_no_es_el_de_esta_release() {
    for (filtro, motivo) in [
        (".version = \"0.9.0\"", "`version` o `page`"),
        ("del(.page)", "`version` o `page`"),
        (".page |= sub(\"/tag/v0.10.0\"; \"/tag/v0.9.0\")", "`version` o `page`"),
        (
            ".page |= sub(\"/tag/v0.10.0\"; \"/tag/untagged-0123456789abcdef\")",
            "`version` o `page`",
        ),
        (".platforms[\"linux-x86_64\"].url |= sub(\"/v0.10.0/\"; \"/v0.9.0/\")", "no es un activo"),
        (".platforms[\"linux-x86_64\"].url |= sub(\"x86_64\"; \"aarch64\")", "no es un activo"),
        (
            ".platforms[\"windows-x86_64\"].url |= sub(\"github.com\"; \"evil.example\")",
            "no es un activo",
        ),
        (".platforms[\"windows-x86_64\"].signature = \"b3RyYQ==\"", "no es la de su .sig"),
    ] {
        let b = banco_de_publish();
        let guion = format!(
            "jq '{filtro}' dist-release/latest.json > n.json && mv n.json dist-release/latest.json"
        );
        b.bash(&["-c", &guion]).bien();
        job_publish(&b).mal(motivo);
        assert_eq!(estado(&b), "draft", "{filtro}");
    }
}

#[test]
fn publish_se_puede_repetir_y_una_version_publicada_no_se_toca() {
    // Un borrador a medias de un intento anterior: se completa, sin crear otro.
    let b = banco_de_publish();
    b.escribe("registro/release/estado", "draft\n");
    b.escribe(&format!("registro/release/activos/{EXE}"), "a medias");
    job_publish(&b).bien();
    assert_eq!(estado(&b), "published");
    assert!(!b.registro("gh").contains("release create"));

    // Ya publicada y es esta misma: no hace nada (ni sube ni edita) y termina bien.
    fs::remove_file(b.ruta("registro/gh")).unwrap();
    job_publish(&b).bien();
    let gh = b.registro("gh");
    assert!(!gh.contains("release upload") && !gh.contains("release edit"), "{gh}");

    // Ya publicada con OTROS bytes (se volvio a empaquetar todo): falla y no la toca. Pisar sus
    // activos dejaria el feed anunciando firmas que ya no verifican.
    let activo = format!("registro/release/activos/{EXE}");
    b.escribe(&activo, "los bytes que ya tiene la gente");
    job_publish(&b).mal("lo subido no es lo que se empaqueto y firmo");
    assert_eq!(b.texto(&activo), "los bytes que ya tiene la gente");
}

#[test]
fn publish_no_confunde_no_hay_release_con_no_se_pudo_preguntar() {
    let mut b = banco_de_publish();
    b.pon("GH_SIN_RED", "1");
    assert_ne!(job_publish(&b).codigo, Some(0));
    assert_eq!(estado(&b), "", "no crea nada");
    assert!(!b.registro("gh").contains("release create"));
    let mut b = banco_de_publish();
    b.escribe("registro/release/estado", "draft\n");
    b.pon("GH_REPETIDA", "1");
    job_publish(&b).mal("mas de una Release");
    assert_eq!(estado(&b), "draft");
    // Un activo de mas en el borrador (de otro intento) tampoco pasa.
    let b = banco_de_publish();
    b.escribe("registro/release/estado", "draft\n");
    b.escribe("registro/release/activos/sobra.txt", "x");
    job_publish(&b).mal("los activos de la Release no son los de esta ejecucion");
    assert_eq!(estado(&b), "draft");
}

#[test]
fn publish_vuelve_a_comprobar_las_sumas_de_los_paquetes() {
    let b = banco_de_publish();
    b.escribe(&format!("trabajo/dist-release/{EXE}"), "otros bytes");
    assert_ne!(job_publish(&b).codigo, Some(0));
    assert_eq!(b.registro("gh"), "", "ni llega a preguntar a GitHub");
}
