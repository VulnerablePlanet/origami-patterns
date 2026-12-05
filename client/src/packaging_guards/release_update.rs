//! Guardas de la firma y del feed en `release.yml` y `packaging/ci/` (change
//! `actualizacion-automatica`, lote 5, tareas 5.5 y 5.7 a 5.10).
//!
//! Vigilan lo que haria dano en silencio: que un secreto salga de su paso, que se firme o publique
//! sin el push de una etiqueta, que se compile junto a la clave, o que el feed se mueva antes de que
//! la Release exista. Leen la ESTRUCTURA del workflow (jobs, pasos, `env` y `run` de cada paso), no
//! solo el texto. Cada regla se prueba contra el archivo real y, por MUTACION, contra copias
//! estropeadas que debe rechazar.

use super::*;

/// Donde puede aparecer cada secreto: (job, nombre, orden exacta del UNICO paso que lo recibe).
const SECRETOS: [(&str, &str, &str); 3] = [
    ("sign", "MINISIGN_SECRET_KEY", "bash packaging/ci/sign.sh release"),
    ("sign", "MINISIGN_PASSWORD", "bash packaging/ci/sign.sh release"),
    ("publish-feed", "PAGES_DEPLOY_KEY", "bash packaging/ci/publish-feed.sh"),
];

/// Los jobs que solo existen con el push de una etiqueta, y su entorno (el que lo tiene).
const SOLO_ETIQUETA: [(&str, Option<&str>); 4] = [
    ("check-tag", None),
    ("sign", Some("release-signing")),
    ("publish", None),
    ("publish-feed", Some("pages-feed")),
];

const SI_ENSAYO: &str = "${{ !cancelled() && github.event_name == 'workflow_dispatch' && needs.package-windows.result == 'success' && needs.package-linux.result == 'success' }}";

// --- Lectura de la estructura ------------------------------------------------------------------

/// Pasos de un job: cada uno empieza en `      - ` (seis espacios) y llega hasta el siguiente.
pub(super) fn pasos(job: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in job.lines() {
        if l.starts_with("      - ") {
            out.push(String::new());
        }
        if let Some(p) = out.last_mut() {
            p.push_str(l);
            p.push('\n');
        }
    }
    out
}

/// El guion de un paso: `run: orden` o el bloque `run: |` sin su sangria. Vacio si no lleva `run`.
pub(super) fn guion(paso: &str) -> String {
    let mut lineas = paso.lines();
    for l in lineas.by_ref() {
        let t = l.trim_start();
        let t = t.strip_prefix("- ").unwrap_or(t);
        let Some(resto) = t.strip_prefix("run:") else { continue };
        if resto.trim() != "|" {
            return resto.trim().to_string();
        }
        // El bloque son las lineas con mas sangria que la clave `run` (8 espacios).
        return lineas
            .take_while(|l| l.starts_with("          "))
            .map(|l| format!("{}\n", &l[10..]))
            .collect();
    }
    String::new()
}

/// Las parejas del `env:` de un paso (claves con 10 espacios bajo `        env:`).
fn env_del_paso(paso: &str) -> Vec<(String, String)> {
    paso.lines()
        .skip_while(|l| *l != "        env:")
        .skip(1)
        .take_while(|l| l.starts_with("          "))
        .filter_map(|l| l.trim().split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

/// Valor de una clave DEL JOB (cuatro espacios), no de un paso que tambien la tenga.
fn clave_del_job(job: &str, clave: &str) -> Option<String> {
    job.lines()
        .find_map(|l| l.strip_prefix("    ")?.strip_prefix(clave)?.strip_prefix(':'))
        .map(|v| v.trim().to_string())
}

/// `needs` como conjunto ordenado.
fn needs(job: &str) -> Vec<String> {
    let v = clave_del_job(job, "needs").unwrap_or_default();
    let mut v: Vec<String> = v
        .trim_matches(['[', ']'])
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    v.sort();
    v
}

/// Posicion del UNICO paso cuyo guion es exactamente `orden`.
pub(super) fn paso_con_orden(job: &str, nombre: &str, orden: &str) -> Result<usize, String> {
    let pasos = pasos(job);
    let hay: Vec<usize> = (0..pasos.len()).filter(|&i| guion(&pasos[i]).trim() == orden).collect();
    match hay[..] {
        [i] => Ok(i),
        _ => Err(format!("`{nombre}` debe tener UN paso `{orden}` y tiene {}", hay.len())),
    }
}

fn tiene_linea(paso: &str, linea: &str) -> bool {
    paso.lines().any(|l| l.trim() == linea)
}

// --- Reglas ------------------------------------------------------------------------------------

/// 5.7: cada secreto, SOLO en el `env` del paso que lo usa. Nada de `env` del job, `with`, `run`,
/// `toJSON(secrets)` ni `secrets: inherit`: toda linea que nombre `secrets` tiene que ser una de
/// las tres permitidas.
pub(super) fn secretos(wf: &str) -> Result<(), String> {
    let mut vistos = 0;
    for (job, body) in wf_jobs(wf) {
        for (dueno, nombre, _) in SECRETOS {
            if job != dueno && body.contains(nombre) {
                return Err(format!("`{job}` nombra `{nombre}`, que es solo de `{dueno}`"));
            }
        }
        for paso in pasos(&body) {
            for (k, v) in env_del_paso(&paso) {
                let Some((_, nombre, orden)) =
                    SECRETOS.iter().find(|(j, n, _)| *j == job && *n == k)
                else {
                    continue;
                };
                if v != format!("${{{{ secrets.{nombre} }}}}") {
                    return Err(format!("`{nombre}` debe salir de su secreto, es `{v}`"));
                }
                if guion(&paso).trim() != *orden || paso.contains("uses:") {
                    return Err(format!("el paso con `{nombre}` solo puede ejecutar `{orden}`"));
                }
                vistos += 1;
            }
        }
    }
    let lineas = wf_lines(wf).iter().filter(|l| l.to_lowercase().contains("secrets")).count();
    if vistos != SECRETOS.len() || lineas != SECRETOS.len() {
        return Err(format!(
            "los secretos son {} y van cada uno en el `env` de su paso; hay {vistos} en su sitio y \
             {lineas} lineas que nombran `secrets`",
            SECRETOS.len()
        ));
    }
    Ok(())
}

/// 5.8: quien corre y cuando. La condicion se compara ENTERA: `... || true` contendria lo mismo.
pub(super) fn condiciones(wf: &str) -> Result<(), String> {
    let solo_etiqueta = WF_SOLO_ETIQUETA.join(" && ");
    for (job, entorno) in SOLO_ETIQUETA {
        let body = wf_job(wf, job)?;
        let si = clave_del_job(&body, "if").unwrap_or_default();
        if si != solo_etiqueta {
            return Err(format!("`{job}` corre solo con `if: {solo_etiqueta}`, tiene `{si}`"));
        }
        let tiene = clave_del_job(&body, "environment");
        if tiene.as_deref() != entorno {
            return Err(format!("`{job}`: `environment` debe ser {entorno:?}, es {tiene:?}"));
        }
    }
    let ensayo = wf_job(wf, "sign-rehearsal")?;
    let si = clave_del_job(&ensayo, "if").unwrap_or_default();
    if si != SI_ENSAYO {
        return Err(format!("`sign-rehearsal` corre solo en el ensayo: `{SI_ENSAYO}`, es `{si}`"));
    }
    // Ningun otro job puede pedir un entorno (es lo que da acceso a los secretos).
    let total = wf_lines(wf).iter().filter(|l| l.trim().starts_with("environment")).count();
    if total != 2 {
        return Err(format!("solo `sign` y `publish-feed` tienen `environment`, hay {total}"));
    }
    Ok(())
}

/// 5.8: los jobs que firman (y los que publican) no compilan ni instalan nada de Rust, y los dos de
/// firma comparten `sign.sh`, cada uno con su modo y su artefacto.
pub(super) fn firma_sin_compilar(wf: &str) -> Result<(), String> {
    for job in ["sign", "sign-rehearsal", "publish", "publish-feed"] {
        let body = wf_job(wf, job)?;
        for p in ["cargo", "rustc", "rustup", "npm ", "pip ", "make "] {
            if body.contains(p) {
                return Err(format!("`{job}` no compila ni instala codigo: nombra `{p}`"));
            }
        }
    }
    for (job, modo, artefacto) in
        [("sign", "release", "signatures"), ("sign-rehearsal", "rehearsal", "signatures-rehearsal")]
    {
        let body = wf_job(wf, job)?;
        let firma = paso_con_orden(&body, job, &format!("bash packaging/ci/sign.sh {modo}"))?;
        let pasos = pasos(&body);
        let sube: Vec<usize> =
            (0..pasos.len()).filter(|&i| pasos[i].contains("actions/upload-artifact@")).collect();
        let [i] = sube[..] else {
            return Err(format!("`{job}` sube UN artefacto, sube {}", sube.len()));
        };
        if i < firma
            || !tiene_linea(&pasos[i], &format!("name: {artefacto}"))
            || !tiene_linea(&pasos[i], "path: dist-signed/")
        {
            return Err(format!("`{job}` sube SOLO `dist-signed/` como `{artefacto}` tras firmar"));
        }
        if !tiene_linea(&body, "pattern: dist-*") {
            return Err(format!("`{job}` firma los paquetes ya hechos (`dist-*`)"));
        }
    }
    Ok(())
}

/// 5.9: la cadena. `publish` no mira los paquetes sino la firma; el feed va detras de la Release.
pub(super) fn cadena(wf: &str) -> Result<(), String> {
    for (job, esperado) in [
        ("sign", &["check-tag", "package-linux", "package-windows"][..]),
        ("sign-rehearsal", &["package-linux", "package-windows"][..]),
        ("publish", &["sign"][..]),
        ("publish-feed", &["publish"][..]),
    ] {
        let hay = needs(&wf_job(wf, job)?);
        if hay != esperado {
            return Err(format!("`{job}` debe depender de {esperado:?}, depende de {hay:?}"));
        }
    }
    Ok(())
}

/// 5.9: el orden dentro de `publish`: borrador, subida, comparacion de lo subido, manifiesto y, lo
/// ULTIMO, hacerla publica. Y lo que sube: paquetes, sumas, firmas y manifiesto.
pub(super) fn orden_de_publish(wf: &str) -> Result<(), String> {
    let body = wf_job(wf, "publish")?;
    let pasos = pasos(&body);
    for (que, linea) in [("los paquetes", "pattern: dist-*"), ("las firmas", "name: signatures")] {
        let ok = pasos.iter().any(|p| {
            p.contains("actions/download-artifact@")
                && tiene_linea(p, linea)
                && tiene_linea(p, "path: dist-release")
        });
        if !ok {
            return Err(format!("`publish` debe bajar {que} a `dist-release`"));
        }
    }
    let g = pasos.last().map(|p| guion(p)).unwrap_or_default();
    let mut antes = 0;
    for hito in [
        "gh release create \"$TAG\" --draft --verify-tag",
        "gh release upload \"$TAG\" dist-release/* --clobber",
        "select(.state == \"uploaded\") | .name",
        "gh release download \"$TAG\"",
        "diff -r dist-release ",
        "= \"$base/tag/$TAG\" ]",
        "[ \"$url\" = \"$base/download/$TAG/$nombre\" ]",
        "grep -qxF -- \"$nombre\"",
        "gh release edit \"$TAG\" --draft=false --latest",
    ] {
        let i = rel_posicion(&g, hito)?;
        if i < antes {
            return Err(format!("en `publish`, `{hito}` va antes de lo que debe"));
        }
        antes = i;
    }
    // Nada que pueda fallar DESPUES de hacerla publica, y una sola vez.
    if g.matches("--draft=false").count() != 1 || !g[antes..].trim_end().ends_with("--latest\nfi") {
        return Err("`publish` hace publica la Release una vez y es lo ultimo que hace".into());
    }
    if g.contains("browser_download_url") || g.contains("html_url") {
        return Err("en un borrador esas direcciones son `untagged-`: se compara por nombre".into());
    }
    let sumas = pasos.iter().map(|p| guion(p)).find(|g| g.contains("SHA256SUMS"));
    let sumas = sumas.unwrap_or_default();
    for need in ["sha256sum -- *.sig latest.json >> SHA256SUMS", "sha256sum --check --strict"] {
        if !sumas.contains(need) {
            return Err(format!("las sumas cubren tambien firmas y manifiesto: falta `{need}`"));
        }
    }
    Ok(())
}

/// 5.9: `publish-feed` comprueba lo publicado ANTES de que exista la deploy key en un paso.
pub(super) fn orden_de_publish_feed(wf: &str) -> Result<(), String> {
    let body = wf_job(wf, "publish-feed")?;
    let comprueba = paso_con_orden(&body, "publish-feed", "bash packaging/ci/check-release.sh")?;
    let empuja = paso_con_orden(&body, "publish-feed", "bash packaging/ci/publish-feed.sh")?;
    let pasos = pasos(&body);
    if comprueba > empuja || empuja + 1 != pasos.len() {
        return Err("`publish-feed` comprueba lo publicado y, lo ultimo, empuja el feed".into());
    }
    let baja = pasos.iter().any(|p| {
        p.contains("actions/download-artifact@")
            && tiene_linea(p, "name: signatures")
            && tiene_linea(p, "path: dist-signed")
    });
    if !baja {
        return Err("`publish-feed` publica el `latest.json` que firmo `sign`".into());
    }
    Ok(())
}

/// 5.10: permisos y credenciales.
pub(super) fn permisos_y_credenciales(wf: &str) -> Result<(), String> {
    for job in ["sign", "sign-rehearsal", "publish-feed"] {
        let body = wf_job(wf, job)?;
        if !body.contains("\n    permissions:\n      contents: read\n    steps:\n") {
            return Err(format!("`{job}` debe declarar SOLO `contents: read`"));
        }
        for p in ["github.token", "GITHUB_TOKEN", "GH_TOKEN"] {
            if body.contains(p) {
                return Err(format!("`{job}` no usa el token de GitHub: nombra `{p}`"));
            }
        }
        let checkouts: Vec<String> =
            pasos(&body).into_iter().filter(|p| p.contains("actions/checkout@")).collect();
        if checkouts.len() != 1 || !tiene_linea(&checkouts[0], "persist-credentials: false") {
            return Err(format!("`{job}`: un checkout, con `persist-credentials: false`"));
        }
    }
    // `publish` tiene permiso de escritura: no ejecuta NADA del repositorio, y el token vive solo en
    // el paso que publica.
    let publish = wf_job(wf, "publish")?;
    if publish.contains("actions/checkout@") || publish.contains("packaging/") {
        return Err("`publish` no ejecuta codigo del repositorio: puede escribir".into());
    }
    let con_token = pasos(&publish)
        .iter()
        .filter(|p| env_del_paso(p).iter().any(|(k, _)| k == "GH_TOKEN"))
        .count();
    if con_token != 1 || publish.matches("github.token").count() != 1 {
        return Err("el token va solo en el `env` del paso que publica".into());
    }
    Ok(())
}

/// 5.10: ninguna expresion `${{ }}` dentro de un guion: GitHub la sustituye ANTES de que bash lo
/// lea, asi que un nombre de rama o etiqueta preparado se ejecutaria. Los datos entran por `env`.
pub(super) fn sin_interpolacion_en_run(wf: &str) -> Result<(), String> {
    let mut guiones = 0;
    for (job, body) in wf_jobs(wf) {
        for paso in pasos(&body) {
            let g = guion(&paso);
            guiones += usize::from(!g.is_empty());
            if g.contains("${{") {
                return Err(format!("`{job}` interpola una expresion en un `run`: usa `env`"));
            }
        }
    }
    if guiones == 0 {
        return Err("no se leyo ningun `run`: la guarda no vigila nada".into());
    }
    Ok(())
}

/// Orden del paso que mira el ejecutable y orden que empaqueta, por job.
const BINARIO: [(&str, &str, &str); 2] = [
    (
        "package-windows",
        "powershell -NoProfile -ExecutionPolicy Bypass -File packaging/ci/check-binary.ps1 target/release/origami-patterns.exe",
        "cargo packager --release --formats nsis -p client",
    ),
    (
        "package-linux",
        "bash packaging/ci/check-binary.sh target/release/origami-patterns",
        "cargo packager --release --formats deb,appimage -p client",
    ),
];

/// 5.10: los dos `package-*` miran el ejecutable compilado, despues de compilar y antes de
/// empaquetar (un paquete con el literal no debe ni existir como artefacto).
pub(super) fn paso_del_binario(wf: &str) -> Result<(), String> {
    for (job, orden, empaqueta) in BINARIO {
        let body = wf_job(wf, job)?;
        let mira = paso_con_orden(&body, job, orden)?;
        let pasos = pasos(&body);
        let donde = |s: &str| {
            pasos
                .iter()
                .position(|p| guion(p).lines().any(|l| l.trim() == s))
                .ok_or_else(|| format!("`{job}` no ejecuta `{s}`"))
        };
        let compila = donde("cargo build --release -p client --locked")?;
        if !(compila < mira && mira < donde(empaqueta)?) {
            return Err(format!("`{job}` mira el binario tras compilar y antes de empaquetar"));
        }
        if pasos[mira].contains("if:") || pasos[mira].contains("continue-on-error") {
            return Err(format!("`{job}`: el paso que mira el binario no es opcional"));
        }
    }
    Ok(())
}

/// Todas las reglas de este archivo sobre `release.yml`.
pub(super) fn todo(wf: &str) -> Result<(), String> {
    secretos(wf)?;
    condiciones(wf)?;
    firma_sin_compilar(wf)?;
    cadena(wf)?;
    orden_de_publish(wf)?;
    orden_de_publish_feed(wf)?;
    permisos_y_credenciales(wf)?;
    sin_interpolacion_en_run(wf)?;
    paso_del_binario(wf)
}

// --- Los scripts -------------------------------------------------------------------------------

const PUBLISH_FEED_SH: &str = "packaging/ci/publish-feed.sh";
const LIB_RELEASE_SH: &str = "packaging/ci/lib-release.sh";
const KNOWN_HOSTS: &str = "packaging/ci/github_known_hosts";
/// La clave ED25519 de GitHub (`gh api meta`); su huella la comprueba un test de `scripts.rs`.
const HOST_GITHUB: &str =
    "github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n";

/// Lineas de un script que no son comentario.
pub(super) fn codigo_sh(texto: &str) -> Vec<&str> {
    texto.lines().filter(|l| !l.trim_start().starts_with('#')).collect()
}

/// `clave="valor"` o `clave=valor` al principio de una linea.
fn asignacion(texto: &str, clave: &str) -> Option<String> {
    codigo_sh(texto)
        .iter()
        .find_map(|l| l.strip_prefix(clave)?.strip_prefix('='))
        .map(|v| v.trim_matches('"').to_string())
}

/// El repositorio y la ruta a los que empuja el script son los que consulta la app.
fn feed_es_el_de_la_app(script: &str, url: &str) -> Result<(), String> {
    let remoto = asignacion(script, "remoto").ok_or("falta `remoto`")?;
    let ruta = asignacion(script, "ruta").ok_or("falta `ruta`")?;
    if asignacion(script, "rama").as_deref() != Some("gh-pages") {
        return Err("el feed va a la rama `gh-pages`".into());
    }
    // `<dueno>/<dueno>.github.io` se sirve en `https://<dueno>.github.io/`.
    let repo = remoto
        .strip_prefix("git@github.com:")
        .and_then(|r| r.strip_suffix(".git"))
        .and_then(|r| r.split_once('/'))
        .filter(|(dueno, repo)| *repo == format!("{dueno}.github.io"))
        .map(|(_, repo)| repo.to_lowercase())
        .ok_or_else(|| format!("`{remoto}` no es un repositorio de Pages de usuario por SSH"))?;
    let publica = format!("https://{repo}/{ruta}");
    if publica != url {
        return Err(format!("el script publica en {publica} y la app consulta {url}"));
    }
    Ok(())
}

/// Lo que ningun script de firma o publicacion puede contener.
const IMPRUDENCIAS: [&str; 8] = [
    "--force",
    "push -f",
    "\"+",
    "set -x",
    "StrictHostKeyChecking=no",
    "accept-new",
    "cargo ",
    "--insecure",
];

/// Ningun push forzado, ni `set -x`, ni verificacion de host apagada, y UN solo `git push` en total.
fn script_prudente(nombre: &str, texto: &str) -> Result<(), String> {
    let mut pushes = 0;
    for l in codigo_sh(texto) {
        if let Some(p) = IMPRUDENCIAS.iter().find(|p| l.contains(**p)) {
            return Err(format!("{nombre}: `{p}` no: `{}`", l.trim()));
        }
        pushes += l.matches("git push").count();
    }
    if pushes != usize::from(nombre == PUBLISH_FEED_SH) {
        return Err(format!(
            "{nombre}: {pushes} `git push`; solo empuja {PUBLISH_FEED_SH}, y una vez"
        ));
    }
    Ok(())
}

/// Los topes del script son los de la app: con otros, se publicaria algo que nadie puede descargar.
fn topes_de_la_app(lib: &str) -> Result<(), String> {
    use crate::update_check::endpoints::{FEED_MAX_BYTES, PACKAGE_MAX_BYTES};
    for (clave, valor) in [("TOPE_PAQUETE", PACKAGE_MAX_BYTES), ("TOPE_FEED", FEED_MAX_BYTES)] {
        let hay = asignacion(lib, clave).and_then(|v| v.parse::<u64>().ok());
        if hay != Some(valor) {
            return Err(format!("{clave} es {hay:?} y la app usa {valor}"));
        }
    }
    Ok(())
}

/// Los `.sh` y `github_known_hosts` van en LF: con CRLF, `bash` falla y `ssh` no casa la clave.
fn scripts_en_lf(gitattributes: &str) -> Result<(), String> {
    for patron in ["packaging/ci/*.sh", KNOWN_HOSTS] {
        let regla = gitattributes
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>())
            .find(|c| c.first() == Some(&patron));
        if !regla.is_some_and(|c| c.contains(&"text") && c.contains(&"eol=lf")) {
            return Err(format!(".gitattributes: `{patron}` necesita `text eol=lf`"));
        }
    }
    Ok(())
}

// --- Contra los archivos reales ----------------------------------------------------------------

#[test]
fn release_cada_secreto_va_solo_en_el_env_del_paso_que_lo_usa() {
    ok_en_rel(secretos(&read(WF_REL)));
}

#[test]
fn release_firma_y_publica_solo_con_el_push_de_una_etiqueta_y_el_ensayo_solo_a_mano() {
    ok_en_rel(condiciones(&read(WF_REL)));
}

#[test]
fn release_los_jobs_de_firma_no_compilan_y_comparten_sign_sh() {
    ok_en_rel(firma_sin_compilar(&read(WF_REL)));
}

#[test]
fn release_la_cadena_es_paquetes_firma_release_feed() {
    ok_en_rel(cadena(&read(WF_REL)));
}

#[test]
fn release_publish_compara_lo_subido_y_el_manifiesto_antes_de_hacer_publica_la_release() {
    ok_en_rel(orden_de_publish(&read(WF_REL)));
}

#[test]
fn release_publish_feed_comprueba_lo_publicado_antes_de_tocar_el_feed() {
    ok_en_rel(orden_de_publish_feed(&read(WF_REL)));
}

#[test]
fn release_los_jobs_nuevos_solo_leen_y_no_dejan_credenciales() {
    ok_en_rel(permisos_y_credenciales(&read(WF_REL)));
}

#[test]
fn release_ningun_run_interpola_expresiones() {
    ok_en_rel(sin_interpolacion_en_run(&read(WF_REL)));
}

#[test]
fn release_los_dos_paquetes_comprueban_que_el_binario_no_lleva_el_literal_de_prueba() {
    ok_en_rel(paso_del_binario(&read(WF_REL)));
}

#[test]
fn publish_feed_empuja_a_donde_consulta_la_app() {
    let url = crate::update_check::endpoints::UPDATE_FEED_URL;
    ok_o_panico(feed_es_el_de_la_app(&read(PUBLISH_FEED_SH), url));
}

#[test]
fn los_scripts_de_firma_y_feed_no_fuerzan_ni_imprimen_ni_compilan() {
    for s in [
        "lib-release",
        "lib-secreto",
        "sign",
        "check-release",
        "publish-feed",
        "check-binary",
        "appimage-tools",
    ] {
        let ruta = format!("packaging/ci/{s}.sh");
        ok_o_panico(script_prudente(&ruta, &read(&ruta)));
    }
}

#[test]
fn los_topes_de_los_scripts_son_los_de_la_app() {
    ok_o_panico(topes_de_la_app(&read(LIB_RELEASE_SH)));
}

#[test]
fn los_scripts_y_la_clave_de_host_van_en_lf() {
    ok_o_panico(scripts_en_lf(&read(".gitattributes")));
}

#[test]
fn github_known_hosts_es_solo_la_clave_ed25519_de_github() {
    assert_eq!(lf(&read(KNOWN_HOSTS)), HOST_GITHUB);
}

#[test]
fn el_lector_de_pasos_separa_guiones_y_env() {
    let job = "  x:\n    env:\n      A: job\n    steps:\n      - uses: a@b # v1\n        with:\n          name: z\n      - name: dos\n        env:\n          B: ${{ c }}\n        run: |\n          uno\n            dos\n      - run: tres\n";
    let p = pasos(job);
    assert_eq!(p.len(), 3);
    assert_eq!([guion(&p[0]), guion(&p[1]), guion(&p[2])], ["", "uno\n  dos\n", "tres"]);
    assert_eq!(env_del_paso(&p[1]), [("B".to_string(), "${{ c }}".to_string())]);
    assert!(env_del_paso(&p[0]).is_empty() && env_del_paso(&p[2]).is_empty());
    let con_dos = "  x:\n    if: a\n    steps:\n      - if: b\n";
    assert_eq!(clave_del_job(con_dos, "if").as_deref(), Some("a"));
    assert_eq!(clave_del_job("  x:\n    steps:\n      - run: x\n        if: b\n", "if"), None);
}

// --- Mutaciones --------------------------------------------------------------------------------

/// Cada mutacion parte de un archivo que la regla ACEPTA y lo estropea: la regla debe rechazarlo.
/// `(job, texto, sustituto)`: se cambia la primera aparicion dentro de ese job.
pub(super) fn debe_cazar(regla: fn(&str) -> Result<(), String>, casos: &[(&str, &str, &str)]) {
    let wf = read(WF_REL);
    ok_en_rel(regla(&wf));
    for (job, de, a) in casos {
        let m = muta_desde(&wf, &format!("  {job}:"), de, a);
        // La mutacion cayo en SU job: si `de` solo estuviera mas abajo, se probaria otra cosa.
        assert_ne!(wf_job(&m, job), wf_job(&wf, job), "`{de}` no esta en `{job}`");
        assert!(regla(&m).is_err(), "no detecta, en `{job}`: `{de}` -> `{a}`");
    }
}

const FIRMA_ENV: &str = "MINISIGN_SECRET_KEY: ${{ secrets.MINISIGN_SECRET_KEY }}";
const FEED_ENV: &str = "PAGES_DEPLOY_KEY: ${{ secrets.PAGES_DEPLOY_KEY }}";

#[test]
fn mutacion_un_secreto_fuera_de_su_paso_rompe_la_guarda() {
    let en_paso = |resto: &str, e: &str| format!("env:\n          {e}\n        {resto}");
    let al_windows = en_paso("shell: powershell", FIRMA_ENV);
    let al_linux = format!("env:\n      {FIRMA_ENV}");
    let al_publish = format!("env:\n          {FEED_ENV}");
    let al_ensayo = en_paso("run: bash", "MINISIGN_PASSWORD: x");
    let al_job = format!("timeout-minutes: 30\n    env:\n      {FIRMA_ENV}");
    let todos = format!("{FIRMA_ENV}\n          TODO: ${{{{ toJSON(secrets) }}}}");
    let firma = "bash packaging/ci/sign.sh release";
    let en_argumentos = format!("{firma} ${{{{ secrets.MINISIGN_PASSWORD }}}}");
    let con_env = format!("env && {firma}");
    debe_cazar(
        secretos,
        &[
            // A un job que compila, al de la Release y al ensayo.
            ("package-windows", "shell: powershell", &al_windows),
            ("package-linux", "env:", &al_linux),
            ("publish", "env:", &al_publish),
            ("sign-rehearsal", "run: bash", &al_ensayo),
            // Del `env` del paso al del job entero: lo veria cada paso, tambien las acciones.
            ("sign", "timeout-minutes: 30", &al_job),
            // A los argumentos, o a un paso que hace algo mas que firmar.
            ("sign", firma, &en_argumentos),
            ("sign", firma, &con_env),
            // Otro secreto, todos a la vez, o con otras mayusculas (GitHub no las distingue).
            ("sign", "secrets.MINISIGN_PASSWORD", "secrets.OTRO"),
            ("sign", FIRMA_ENV, &todos),
            (
                "licenses",
                "timeout-minutes: 60",
                "timeout-minutes: 60\n    env:\n      A: ${{ Secrets.X }}",
            ),
            // El secreto deja de llegar.
            ("publish-feed", FEED_ENV, "X: y"),
        ],
    );
}

#[test]
fn mutacion_una_condicion_mas_laxa_o_un_entorno_de_menos_rompen_la_guarda() {
    let si = WF_SOLO_ETIQUETA.join(" && ");
    let o_a_mano = format!("{si} || github.event_name == 'workflow_dispatch'");
    let siempre = format!("always() && {si}");
    let mut casos: Vec<(&str, &str, &str)> = Vec::new();
    for job in ["check-tag", "sign", "publish", "publish-feed"] {
        casos.extend([
            (job, si.as_str(), WF_SOLO_ETIQUETA[0]),
            // Un dispatch lanzado SOBRE una etiqueta cumple esta mitad de la condicion.
            (job, si.as_str(), WF_SOLO_ETIQUETA[1]),
            (job, si.as_str(), o_a_mano.as_str()),
            (job, si.as_str(), siempre.as_str()),
        ]);
    }
    casos.extend([
        ("sign", "environment: release-signing", "environment: otro"),
        ("sign", "    environment: release-signing", ""),
        ("publish-feed", "environment: pages-feed", "environment: release-signing"),
        ("sign-rehearsal", "'workflow_dispatch'", "'push'"),
        // Sin `!cancelled()`, `check-tag` omitido en el ensayo omitiria tambien este job.
        ("sign-rehearsal", "!cancelled() && ", ""),
        ("sign-rehearsal", " && needs.package-linux.result == 'success'", ""),
        (
            "sign-rehearsal",
            "timeout-minutes: 30",
            "timeout-minutes: 30\n    environment: release-signing",
        ),
    ]);
    debe_cazar(condiciones, &casos);
}

#[test]
fn mutacion_compilar_junto_a_la_clave_rompe_la_guarda() {
    let mut casos: Vec<(&str, &str, &str)> = Vec::new();
    for job in ["sign", "sign-rehearsal", "publish", "publish-feed"] {
        casos.extend([
            (job, "steps:", "steps:\n      - run: cargo build"),
            (job, "steps:", "steps:\n      - run: cargo run -p x"),
            (job, "steps:", "steps:\n      - run: cargo install x"),
            (job, "steps:", "steps:\n      - run: cargo test"),
            (job, "steps:", "steps:\n      - run: rustc x.rs"),
        ]);
    }
    casos.extend([
        ("sign-rehearsal", "sign.sh rehearsal", "otro.sh"),
        ("sign-rehearsal", "sign.sh rehearsal", "sign.sh release"),
        // El artefacto: con la carpeta de trabajo entera se iria todo lo que hubiera en ella.
        ("sign", "path: dist-signed/", "path: ."),
        ("sign-rehearsal", "name: signatures-rehearsal", "name: signatures"),
        ("sign", "pattern: dist-*", "pattern: otro-*"),
    ]);
    debe_cazar(firma_sin_compilar, &casos);
}

#[test]
fn mutacion_un_eslabon_de_menos_en_la_cadena_rompe_la_guarda() {
    let todos = "needs: [check-tag, package-windows, package-linux]";
    debe_cazar(
        cadena,
        &[
            ("sign", todos, "needs: [check-tag, package-windows]"),
            ("sign", todos, "needs: [package-windows, package-linux]"),
            ("sign-rehearsal", "needs: [package-windows, package-linux]", "needs: [package-linux]"),
            ("publish", "needs: [sign]", "needs: [package-windows, package-linux]"),
            ("publish", "needs: [sign]", "needs: [sign-rehearsal]"),
            ("publish-feed", "needs: [publish]", "needs: [sign]"),
        ],
    );
}

#[test]
fn mutacion_publicar_antes_de_comprobar_rompe_la_guarda() {
    let edita = "gh release edit \"$TAG\" --draft=false --latest";
    let baja = "gh release download \"$TAG\"";
    let antes_de_bajar = format!("{edita}\n          {baja}");
    let antes_del_manifiesto = format!("{edita}\n          base=\"");
    let algo_despues = format!("{edita}\n            gh release view \"$TAG\"");
    debe_cazar(
        orden_de_publish,
        &[
            // El orden invertido: publica antes de bajar y comparar.
            ("publish", baja, &antes_de_bajar),
            ("publish", "base=\"", &antes_del_manifiesto),
            // Algo detras de hacerla publica.
            ("publish", edita, &algo_despues),
            // Una comprobacion de menos.
            ("publish", "diff -r dist-release ", "true "),
            ("publish", "[ \"$url\" = \"$base/download/$TAG/$nombre\" ]", "true"),
            ("publish", "= \"$base/tag/$TAG\" ]", "!= \"\" ]"),
            ("publish", "grep -qxF -- \"$nombre\"", "true \"$nombre\""),
            ("publish", "select(.state == \"uploaded\") | .name", ".name"),
            ("publish", "gh release create \"$TAG\" --draft", "gh release create \"$TAG\""),
            // Lo que se sube.
            ("publish", "name: signatures", "name: otro"),
            ("publish", "pattern: dist-*", "pattern: otro-*"),
            ("publish", "*.sig latest.json >> SHA256SUMS", "*.sig >> SHA256SUMS"),
            ("publish", "sha256sum --check --strict", "true"),
            // Las direcciones de un borrador son provisionales.
            ("publish", "| .name'", "| .name, .browser_download_url'"),
        ],
    );
}

#[test]
fn mutacion_mover_el_feed_sin_comprobar_la_release_rompe_la_guarda() {
    let comprueba = "run: bash packaging/ci/check-release.sh";
    debe_cazar(
        orden_de_publish_feed,
        &[
            ("publish-feed", comprueba, "run: true"),
            ("publish-feed", comprueba, "run: bash packaging/ci/publish-feed.sh"),
            ("publish-feed", comprueba, "run: bash packaging/ci/check-release.sh || true"),
            ("publish-feed", "name: signatures", "name: signatures-rehearsal"),
        ],
    );
}

#[test]
fn mutacion_permisos_tokens_o_credenciales_de_mas_rompen_la_guarda() {
    let mut casos: Vec<(&str, &str, &str)> = Vec::new();
    for job in ["sign", "sign-rehearsal", "publish-feed"] {
        casos.extend([
            (job, "contents: read", "contents: write"),
            (job, "contents: read", "contents: read\n      packages: write"),
            (job, "    permissions:", "    otra:"),
            (job, "persist-credentials: false", "persist-credentials: true"),
            (job, "persist-credentials: false", "fetch-depth: 1"),
            (job, "run: bash", "env:\n          GH_TOKEN: ${{ github.token }}\n        run: bash"),
        ]);
    }
    casos.extend([
        ("publish", "steps:", "steps:\n      - uses: actions/checkout@x"),
        ("publish", "steps:", "steps:\n      - run: bash packaging/ci/sign.sh release"),
        (
            "publish",
            "timeout-minutes: 30",
            "timeout-minutes: 30\n    env:\n      GH_TOKEN: ${{ github.token }}",
        ),
    ]);
    debe_cazar(permisos_y_credenciales, &casos);
}

#[test]
fn mutacion_interpolar_en_un_run_rompe_la_guarda() {
    debe_cazar(
        sin_interpolacion_en_run,
        &[
            (
                "publish",
                "gh release download \"$TAG\"",
                "gh release download \"${{ github.ref_name }}\"",
            ),
            ("sign", "sign.sh release", "sign.sh ${{ github.ref_name }}"),
            (
                "check-tag",
                "\"$RUNNER_TEMP/version-tests\"",
                "echo ${{ github.event.head_commit.message }}",
            ),
        ],
    );
}

#[test]
fn mutacion_quitar_o_descolocar_el_paso_del_binario_rompe_la_guarda() {
    let [(_, win, _), (_, lin, _)] = BINARIO;
    let optativo = format!("continue-on-error: true\n        run: {lin}");
    let traga_el_error = format!("{win}; exit 0");
    debe_cazar(
        paso_del_binario,
        &[
            ("package-linux", lin, "true"),
            ("package-windows", win, "true"),
            ("package-linux", "target/release/origami", "target/debug/origami"),
            ("package-windows", "release/origami-patterns.exe", "release/otro.exe"),
            ("package-windows", win, &traga_el_error),
            ("package-linux", &format!("run: {lin}"), &optativo),
            ("package-linux", "cargo build --release -p client --locked", "true"),
            // Compilar otra vez DESPUES de mirar: se empaqueta algo que nadie miro.
            ("package-linux", "cargo build --release -p client --locked", lin),
        ],
    );
}

#[test]
fn mutacion_de_los_scripts_rompe_sus_guardas() {
    let url = crate::update_check::endpoints::UPDATE_FEED_URL;
    let feed = lf(&read(PUBLISH_FEED_SH));
    ok_o_panico(feed_es_el_de_la_app(&feed, url));
    let pages = "VulnerablePlanet/VulnerablePlanet.github.io";
    for (de, a) in [
        ("rama=\"gh-pages\"", "rama=\"main\""),
        (pages, "otro/otro.github.io"),
        (pages, "VulnerablePlanet/origami-patterns"),
        ("ruta=\"updates/", "ruta=\"feed/"),
        ("git@github.com:", "https://github.com/"),
    ] {
        assert!(feed_es_el_de_la_app(&muta(&feed, de, a), url).is_err(), "{de} -> {a}");
    }
    ok_o_panico(script_prudente(PUBLISH_FEED_SH, &feed));
    for (de, a) in [
        ("git push -q origin", "git push -q --force origin"),
        ("git push -q origin \"", "git push -q origin \"+"),
        ("git push -q origin", "git push -f origin"),
        ("StrictHostKeyChecking=yes", "StrictHostKeyChecking=accept-new"),
        ("preparar_carpeta_secreta", "set -x"),
        ("preparar_carpeta_secreta", "git push origin x"),
    ] {
        assert!(script_prudente(PUBLISH_FEED_SH, &muta(&feed, de, a)).is_err(), "{de} -> {a}");
    }
    assert!(script_prudente("packaging/ci/sign.sh", "git push\n").is_err());
    assert!(script_prudente("packaging/ci/sign.sh", "cargo build\n").is_err());
    let lib = lf(&read(LIB_RELEASE_SH));
    ok_o_panico(topes_de_la_app(&lib));
    for (de, a) in
        [("TOPE_PAQUETE=134217728", "TOPE_PAQUETE=134217729"), ("TOPE_FEED=65536", "TOPE_FEED=x")]
    {
        assert!(topes_de_la_app(&muta(&lib, de, a)).is_err(), "{de} -> {a}");
    }
    let attrs = read(".gitattributes");
    ok_o_panico(scripts_en_lf(&attrs));
    for (de, a) in [
        ("packaging/ci/*.sh text eol=lf", "packaging/ci/*.sh text"),
        ("packaging/ci/*.sh text eol=lf", "# packaging/ci/*.sh text eol=lf"),
        ("packaging/ci/github_known_hosts text", "packaging/ci/otro text"),
    ] {
        assert!(scripts_en_lf(&muta(&attrs, de, a)).is_err(), "{de} -> {a}");
    }
}
