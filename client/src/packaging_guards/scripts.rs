//! Tests de los scripts de `packaging/ci/` que usa `release.yml` (change `actualizacion-automatica`,
//! lote 5).
//!
//! Se EJECUTAN con `bash` de verdad sobre carpetas temporales; lo que hablaria con el exterior
//! (`minisign`, `curl`, `ssh`, `gh`) se sustituye por un doble puesto el primero en el `PATH`. Solo
//! Unix: es donde corren (los runners de `ubuntu-24.04`) y lo que mira el job `client-test`. El
//! unico que necesita el `minisign` real va con `#[ignore]` y se lanza a mano en un contenedor.
//!
//! Ninguna clave real interviene: los «secretos» son textos inventados o claves desechables creadas
//! en el momento dentro de la carpeta temporal.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::repo_root;
use crate::update_check::endpoints::{is_allowed_notice_url, TransportRule, PACKAGE_MAX_BYTES};
use crate::update_check::feed::{parse_manifest, PackageFormat};
use crate::update_check::keys::embedded_keys;
use crate::update_check::signature::{verify_package, KeyUsed, SigError};
use crate::update_check::version::Version;

/// Las herramientas fijadas del AppImage.
mod appimage_tools;
/// El guion del job `publish`, extraido del workflow.
mod publish;

/// Lo que dejo una ejecucion.
struct Salida {
    codigo: Option<i32>,
    out: String,
    err: String,
}

impl Salida {
    /// Termino bien; si no, falla enseñando todo lo que dijo.
    fn bien(self) -> Salida {
        assert_eq!(self.codigo, Some(0), "stdout:\n{}\nstderr:\n{}", self.out, self.err);
        self
    }
    /// Termino mal Y lo explico con `motivo`: un script que falla por otra cosa no prueba nada.
    fn mal(self, motivo: &str) -> Salida {
        assert!(
            self.codigo != Some(0) && self.err.contains(motivo),
            "debia fallar con {motivo:?}; codigo {:?}\nstdout:\n{}\nstderr:\n{}",
            self.codigo,
            self.out,
            self.err
        );
        self
    }
}

/// Una carpeta temporal con `bin/` (dobles, primeros en el `PATH`), `tmp/` (`RUNNER_TEMP`) y
/// `trabajo/` (el directorio actual de los scripts).
struct Banco {
    dir: tempfile::TempDir,
    env: Vec<(String, String)>,
}

impl Banco {
    fn nuevo() -> Banco {
        let dir = tempfile::tempdir().unwrap();
        for sub in ["bin", "tmp", "trabajo", "registro"] {
            fs::create_dir(dir.path().join(sub)).unwrap();
        }
        Banco { dir, env: Vec::new() }
    }
    fn ruta(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }
    fn texto(&self, rel: &str) -> String {
        let p = self.ruta(rel);
        fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }
    /// Lo que apuntaron los dobles en `registro/`; vacio si ninguno llego a correr.
    fn registro(&self, nombre: &str) -> String {
        fs::read_to_string(self.ruta("registro").join(nombre)).unwrap_or_default()
    }
    fn escribe(&self, rel: &str, contenido: impl AsRef<[u8]>) {
        let p = self.ruta(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, contenido).unwrap();
    }
    fn pon(&mut self, clave: &str, valor: &str) -> &mut Banco {
        self.quita(clave);
        self.env.push((clave.to_string(), valor.to_string()));
        self
    }
    fn quita(&mut self, clave: &str) -> &mut Banco {
        self.env.retain(|(k, _)| k != clave);
        self
    }
    /// Pone un ejecutable en `bin/`. Lo escribe OTRO proceso (`install`): si lo abriera este, un
    /// `fork` de otro test en paralelo heredaria el descriptor de escritura y ejecutarlo daria
    /// «Text file busy» de vez en cuando.
    fn doble(&self, nombre: &str, cuerpo: &str) {
        let mut hijo = Command::new("install")
            .args(["-m", "755", "/dev/stdin"])
            .arg(self.ruta("bin").join(nombre))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        hijo.stdin.take().unwrap().write_all(cuerpo.as_bytes()).unwrap();
        assert!(hijo.wait().unwrap().success(), "no se pudo crear el doble de `{nombre}`");
    }
    /// `bash <args>` en `trabajo/`, con el entorno JUSTO (nada heredado salvo el `PATH`).
    fn bash(&self, args: &[&str]) -> Salida {
        let path = format!("{}:{}", self.ruta("bin").display(), std::env::var("PATH").unwrap());
        let out = Command::new("bash")
            .args(args)
            .current_dir(self.ruta("trabajo"))
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.dir.path())
            .env("RUNNER_TEMP", self.ruta("tmp"))
            .env("REGISTRO", self.ruta("registro"))
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        Salida {
            codigo: out.status.code(),
            out: String::from_utf8_lossy(&out.stdout).into_owned(),
            err: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }
    /// `bash <script del repo> <args>`.
    fn script(&self, rel: &str, args: &[&str]) -> Salida {
        let p = repo_root().join(rel);
        let mut todos = vec![p.to_str().unwrap()];
        todos.extend(args);
        self.bash(&todos)
    }
    /// Nada quedo en `RUNNER_TEMP` (ni claves ni restos).
    fn temporal_vacio(&self) {
        let restos: Vec<_> = nombres(&self.ruta("tmp"));
        assert!(restos.is_empty(), "quedaron restos en RUNNER_TEMP: {restos:?}");
    }
}

/// Nombres de los archivos de una carpeta, ordenados. Vacio si no existe.
fn nombres(dir: &Path) -> Vec<String> {
    let Ok(lista) = fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<String> =
        lista.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into()).collect();
    v.sort();
    v
}

// --- `lib-secreto.sh` (5.2) --------------------------------------------------------------------

/// Un secreto inventado con finales de linea de Windows, como los que deja minisign 0.12 alli.
const SECRETO_CRLF: &str = "comentario inventado\r\nCUERPO-SECRETO-INVENTADO\r\n";

/// Un guion que carga la biblioteca y ejecuta `cuerpo`.
fn con_lib(cuerpo: &str) -> String {
    let lib = repo_root().join("packaging/ci/lib-secreto.sh");
    format!("set -euo pipefail\n. '{}'\n{cuerpo}\n", lib.display())
}

/// Copia lo que se ve DURANTE la ejecucion (contenido, permisos y entorno de los hijos).
const VUELCA_Y_OBSERVA: &str = r#"
preparar_carpeta_secreta
volcar_secreto SECRETO "$SECRETO_DIR/clave"
cp "$SECRETO_DIR/clave" "$REGISTRO/contenido"
stat -c '%a' "$SECRETO_DIR/clave" > "$REGISTRO/modo"
stat -c '%a' "$SECRETO_DIR" > "$REGISTRO/modo-carpeta"
printf '%s' "$SECRETO_DIR" > "$REGISTRO/carpeta"
env > "$REGISTRO/entorno"
"#;

#[test]
fn un_secreto_crlf_se_vuelca_sin_retornos_de_carro_con_600_y_fuera_del_entorno() {
    let mut b = Banco::nuevo();
    b.pon("SECRETO", SECRETO_CRLF);
    b.bash(&["-c", &con_lib(VUELCA_Y_OBSERVA)]).bien();
    assert_eq!(b.texto("registro/contenido"), "comentario inventado\nCUERPO-SECRETO-INVENTADO\n");
    assert_eq!(b.texto("registro/modo").trim(), "600");
    assert_eq!(b.texto("registro/modo-carpeta").trim(), "700");
    let carpeta = PathBuf::from(b.texto("registro/carpeta"));
    assert!(carpeta.starts_with(b.ruta("tmp")), "va en RUNNER_TEMP: {}", carpeta.display());
    let entorno = b.texto("registro/entorno");
    assert!(!entorno.contains("SECRETO-INVENTADO"), "los hijos heredan el secreto:\n{entorno}");
    b.temporal_vacio();
}

#[test]
fn un_secreto_sin_salto_final_lo_gana_y_los_sobrantes_se_quitan() {
    // `ssh` rechaza una clave OpenSSH sin salto final; GitHub guarda el secreto tal cual se pego.
    for (valor, esperado) in [("a\nb", "a\nb\n"), ("a\r\nb\r\n\r\n\n", "a\nb\n")] {
        let mut b = Banco::nuevo();
        b.pon("SECRETO", valor);
        b.bash(&["-c", &con_lib(VUELCA_Y_OBSERVA)]).bien();
        assert_eq!(b.texto("registro/contenido"), esperado, "{valor:?}");
    }
}

#[test]
fn el_archivo_del_secreto_desaparece_tambien_si_el_script_falla_o_lo_matan() {
    for (final_, codigo) in [("exit 3", 3), ("false", 1), ("kill -TERM $$; sleep 5", 143)] {
        let mut b = Banco::nuevo();
        b.pon("SECRETO", SECRETO_CRLF);
        let s = b.bash(&["-c", &con_lib(&format!("{VUELCA_Y_OBSERVA}\n{final_}"))]);
        assert_eq!(s.codigo, Some(codigo), "{final_}: {}", s.err);
        // Llego a existir: si no, «no queda nada» no probaria nada.
        assert_eq!(b.texto("registro/modo").trim(), "600");
        b.temporal_vacio();
    }
}

#[test]
fn un_secreto_vacio_o_ausente_es_un_error_que_lo_nombra() {
    for valor in [None, Some(""), Some("\r\n \r\n")] {
        let mut b = Banco::nuevo();
        if let Some(v) = valor {
            b.pon("SECRETO", v);
        }
        b.bash(&["-c", &con_lib(VUELCA_Y_OBSERVA)]).mal("falta el secreto SECRETO");
        assert!(!b.ruta("registro/contenido").exists(), "no debe llegar a usarse");
        b.temporal_vacio();
    }
}

#[test]
fn un_set_x_heredado_no_imprime_el_secreto() {
    let mut b = Banco::nuevo();
    b.pon("SECRETO", SECRETO_CRLF).pon("CLAVE", "contrasena-inventada\r\n");
    let guion =
        con_lib(&format!("{VUELCA_Y_OBSERVA}\nleer_contrasena CLAVE\necho \"${{#CONTRASENA}}\""));
    let s = b.bash(&["-x", "-c", &guion]).bien();
    assert_eq!(s.out.trim(), "20", "la contrasena se leyo");
    for parte in ["SECRETO-INVENTADO", "contrasena-inventada"] {
        assert!(!s.err.contains(parte), "el rastro de `set -x` imprime {parte}:\n{}", s.err);
    }
}

#[test]
fn la_contrasena_se_queda_en_una_linea_sin_finales_de_linea() {
    let guion = con_lib(
        "leer_contrasena CLAVE\nprintf '[%s]' \"$CONTRASENA\"\nenv > \"$REGISTRO/entorno\"",
    );
    for (valor, esperado) in [
        ("clave con  espacios ", "[clave con  espacios ]"),
        ("clave\r\n", "[clave]"),
        ("clave\r", "[clave]"),
        ("clave\n\n", "[clave]"),
    ] {
        let mut b = Banco::nuevo();
        b.pon("CLAVE", valor);
        assert_eq!(b.bash(&["-c", &guion]).bien().out, esperado, "{valor:?}");
        assert!(!b.texto("registro/entorno").contains("CLAVE="), "los hijos la heredan");
    }
    // Dos lineas: no se sabe cual es la contrasena. Y sin valor no se firma con una vacia.
    let mut b = Banco::nuevo();
    b.pon("CLAVE", "una\ndos");
    b.bash(&["-c", &guion]).mal("CLAVE tiene mas de una linea");
    b.pon("CLAVE", "\r\n");
    b.bash(&["-c", &guion]).mal("falta el secreto CLAVE");
}

// --- `sign.sh` (5.3) ---------------------------------------------------------------------------

const REPO: &str = "owner/repo-de.prueba";
const VERSION: &str = "0.10.0";
const PAQUETES: [&str; 3] = [
    "origami-patterns_0.10.0_amd64.deb",
    "origami-patterns_0.10.0_x64-setup.exe",
    "origami-patterns_0.10.0_x86_64.AppImage",
];
const EXE: &str = PAQUETES[1];
const APPIMAGE: &str = PAQUETES[2];

/// Un `minisign` de mentira que se comporta como el 0.11 en lo que el script necesita: exige la
/// contraseña por la entrada, firma «de verdad» (el contenido y el comentario quedan ligados) y
/// verifica contra la publica. La pareja de `SECRETA-x` es `PUBLICA-x`. Apunta cada llamada.
const MINISIGN_FALSO: &str = r##"#!/usr/bin/env bash
set -euo pipefail
accion=""; sin_clave=0; prehash=0
while [ $# -gt 0 ]; do
  case "$1" in
    -G|-S|-V) accion="$1"; shift ;;
    -W) sin_clave=1; shift ;;
    -H) prehash=1; shift ;;
    -Q|-q|-f) shift ;;
    -s) clave="$2"; shift 2 ;;
    -p) publica="$2"; shift 2 ;;
    -m) paquete="$2"; shift 2 ;;
    -x) firma="$2"; shift 2 ;;
    -t) comentario="$2"; shift 2 ;;
    *) echo "opcion inesperada: $1" >&2; exit 64 ;;
  esac
done
echo "$accion ${paquete:-}" >> "$REGISTRO/llamadas"
resumen() { sha256sum < "$1" | cut -d' ' -f1; }
case "$accion" in
  -G)
    [ "$sin_clave" = 1 ] || exit 65
    printf 'untrusted comment: publica\n%s\n' "${EFIMERA_PUB:-PUBLICA-efimera}" > "$publica"
    printf 'untrusted comment: secreta\nSIN-CONTRASENA-SECRETA-%s\n' "${EFIMERA_ID:-efimera}" > "$clave"
    ;;
  -S)
    stat -c '%a' "$clave" > "$REGISTRO/modo-clave"
    cp "$clave" "$REGISTRO/clave"
    printf '%s' "$clave" > "$REGISTRO/ruta-clave"
    cuerpo="$(sed -n 2p "$clave")"
    case "$cuerpo" in
      SIN-CONTRASENA-*) ;;
      *) IFS= read -r pw || true
         [ "$pw" = "contrasena con espacio" ] || { echo "Wrong password for that key" >&2; exit 2; } ;;
    esac
    id="${cuerpo##*SECRETA-}"
    comentario="${COMENTARIO_FALSO:-$comentario}"
    printf 'untrusted comment: firma\n%s%s\ntrusted comment: %s\n%s\n' "${PREFIJO_FIRMA:-RUQ}" \
      "$id:$(resumen "$paquete")" "$comentario" "$(printf '%s' "$comentario" | sha256sum | cut -d' ' -f1)" > "$firma"
    ;;
  -V)
    [ "$prehash" = 1 ] || exit 66
    id="$(sed -n 2p "$publica")"; id="${id#PUBLICA-}"
    [ "$(sed -n 2p "$firma" | cut -c4-)" = "$id:$(resumen "$paquete")" ] || { echo "Signature verification failed" >&2; exit 1; }
    sed -n '3s/^trusted comment: //p' "$firma"
    ;;
esac
"##;

fn sha256(p: &Path) -> String {
    let out = Command::new("sha256sum").arg(p).output().unwrap();
    String::from_utf8(out.stdout).unwrap().split(' ').next().unwrap().to_string()
}

/// `trabajo/` como queda en el job de firma: un `Cargo.toml` raiz, las dos publicas «embebidas» y
/// los paquetes descargados con sus `.sha256`.
fn banco_de_firma() -> Banco {
    let mut b = Banco::nuevo();
    b.escribe(
        "trabajo/Cargo.toml",
        format!("[package]\nversion = \"9.9.9\"\n[workspace.package]\nversion = \"{VERSION}\"\n[workspace.dependencies]\nversion = \"8.8.8\"\n"),
    );
    b.escribe("trabajo/packaging/keys/principal.pub", "untrusted comment: a\nPUBLICA-principal\n");
    b.escribe("trabajo/packaging/keys/reserva.pub", "untrusted comment: b\nPUBLICA-reserva\n");
    for p in PAQUETES {
        b.escribe(&format!("trabajo/dist-release/{p}"), format!("bytes de {p}\r\n\0\u{ff}"));
        suma(&b, p);
    }
    b.doble("minisign", MINISIGN_FALSO);
    b.pon("GITHUB_REPOSITORY", REPO);
    b
}

/// Escribe `<paquete>.sha256` como lo hacen `upload.sh` y `upload.ps1`.
fn suma(b: &Banco, p: &str) {
    let h = sha256(&b.ruta(&format!("trabajo/dist-release/{p}")));
    b.escribe(&format!("trabajo/dist-release/{p}.sha256"), format!("{h}  {p}\n"));
}

fn como_etiqueta(b: &mut Banco, tag: &str) {
    b.pon("GITHUB_EVENT_NAME", "push").pon("GITHUB_REF", &format!("refs/tags/{tag}"));
}

/// Banco listo para `sign.sh release`: etiqueta correcta y los dos secretos, con los finales de
/// linea de Windows que traen los reales.
fn banco_de_release() -> Banco {
    let mut b = banco_de_firma();
    como_etiqueta(&mut b, "v0.10.0");
    b.pon("MINISIGN_SECRET_KEY", "untrusted comment: s\r\nSECRETA-principal\r\n")
        .pon("MINISIGN_PASSWORD", "contrasena con espacio\r\n");
    b
}

fn banco_de_ensayo() -> Banco {
    let mut b = banco_de_firma();
    b.pon("GITHUB_EVENT_NAME", "workflow_dispatch").pon("GITHUB_REF", "refs/heads/staging");
    b
}

fn firmar(b: &Banco, modo: &str) -> Salida {
    b.script("packaging/ci/sign.sh", &[modo])
}

/// Nunca se llego a firmar nada.
fn nada_firmado(b: &Banco) {
    let llamadas = b.registro("llamadas");
    assert!(!llamadas.contains("-S"), "se firmo algo:\n{llamadas}");
}

fn texto_de_firma(b: &Banco, paquete: &str) -> String {
    use base64::Engine as _;
    let sig = b.texto(&format!("trabajo/dist-signed/{paquete}.sig"));
    assert!(!sig.contains(char::is_whitespace), "el `.sig` es UNA linea de base64: {sig:?}");
    let bytes = base64::engine::general_purpose::STANDARD.decode(&sig).expect("base64");
    String::from_utf8(bytes).expect("texto minisign")
}

/// El manifiesto de `dist-signed/` es el que la app espera, leido con SU parser y SU regla.
fn manifiesto_ok(b: &Banco, version: &str) {
    let json = b.texto("trabajo/dist-signed/latest.json");
    let base = format!("https://github.com/{REPO}/releases");
    for (plataforma, paquete, formato) in [
        ("windows-x86_64", EXE, PackageFormat::Nsis),
        ("linux-x86_64", APPIMAGE, PackageFormat::AppImage),
    ] {
        let m = parse_manifest(&json, plataforma, TransportRule::Https).expect("se interpreta");
        assert_eq!(Some(m.version), Version::parse(version));
        let page = m.page.expect("lleva `page`");
        assert_eq!(page, format!("{base}/tag/v{version}"));
        assert!(is_allowed_notice_url(&page, version), "la app no abriria {page}");
        let p = m.platform.expect("paquete instalable");
        assert_eq!(p.url, format!("{base}/download/v{version}/{paquete}"));
        assert_eq!(p.signature, b.texto(&format!("trabajo/dist-signed/{paquete}.sig")));
        assert_eq!(p.format, formato);
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut claves: Vec<&String> = v["platforms"].as_object().unwrap().keys().collect();
    claves.sort(); // el orden no significa nada, y depende de como se compile `serde_json`
    assert_eq!(claves, ["linux-x86_64", "windows-x86_64"], "el .deb se firma pero no se anuncia");
    assert_eq!(v["version"], version);
    assert_eq!(v["notes"], format!("Origami Patterns v{version}"));
    let fecha = v["pub_date"].as_str().unwrap();
    assert!(fecha.len() == 20 && fecha.ends_with('Z') && &fecha[10..11] == "T", "{fecha}");
}

#[test]
fn sign_firma_cada_paquete_con_la_contrasena_por_la_entrada_y_genera_el_manifiesto() {
    let b = banco_de_release();
    let s = firmar(&b, "release").bien();
    let mut esperado: Vec<String> = PAQUETES.iter().map(|p| format!("{p}.sig")).collect();
    esperado.insert(0, "latest.json".into());
    assert_eq!(nombres(&b.ruta("trabajo/dist-signed")), esperado, "SOLO firmas y manifiesto");
    for p in PAQUETES {
        let texto = texto_de_firma(&b, p);
        let comentario = texto.lines().nth(2).unwrap().strip_prefix("trusted comment: ").unwrap();
        let campos: Vec<&str> = comentario.split('\t').collect();
        assert_eq!(campos.len(), 3, "{comentario:?}");
        let n = campos[0].strip_prefix("timestamp:").expect("timestamp");
        assert!(n.parse::<u64>().unwrap() > 1_700_000_000);
        assert_eq!(campos[1..], [format!("file:{p}"), format!("version:{VERSION}")]);
    }
    manifiesto_ok(&b, VERSION);
    // La clave que vio minisign: sin `\r`, 600 y dentro de RUNNER_TEMP. Y ya no existe.
    assert_eq!(b.texto("registro/clave"), "untrusted comment: s\nSECRETA-principal\n");
    assert_eq!(b.texto("registro/modo-clave").trim(), "600");
    assert!(b.texto("registro/ruta-clave").starts_with(b.ruta("tmp").to_str().unwrap()));
    b.temporal_vacio();
    for secreto in ["SECRETA-principal", "contrasena con"] {
        assert!(!s.out.contains(secreto) && !s.err.contains(secreto), "sale en el registro");
    }
}

#[test]
fn sign_release_solo_firma_con_el_push_de_la_etiqueta_de_esta_version() {
    for (evento, referencia) in [
        ("workflow_dispatch", "refs/tags/v0.10.0"),
        ("push", "refs/heads/main"),
        ("push", "refs/heads/v0.10.0"),
        ("push", "refs/tags/v0.1.0"),
        ("push", "refs/tags/v0.10.0-rc1"),
        ("", ""),
    ] {
        let mut b = banco_de_release();
        b.pon("GITHUB_EVENT_NAME", evento).pon("GITHUB_REF", referencia);
        firmar(&b, "release").mal("solo con el push de la etiqueta v0.10.0");
        nada_firmado(&b);
        b.temporal_vacio();
    }
}

#[test]
fn sign_falla_si_el_secreto_no_es_la_pareja_de_la_publica_embebida_o_la_contrasena_es_mala() {
    let mut b = banco_de_release();
    b.pon("MINISIGN_SECRET_KEY", "untrusted comment: s\nSECRETA-reserva\n");
    firmar(&b, "release").mal("no verifica con packaging/keys/principal.pub");
    b.temporal_vacio();
    let mut b = banco_de_release();
    b.pon("MINISIGN_PASSWORD", "otra");
    firmar(&b, "release").mal("Wrong password");
    b.temporal_vacio();
    for falta in ["MINISIGN_SECRET_KEY", "MINISIGN_PASSWORD"] {
        let mut b = banco_de_release();
        b.quita(falta);
        firmar(&b, "release").mal(&format!("falta el secreto {falta}"));
        nada_firmado(&b);
    }
}

#[test]
fn sign_rechaza_una_firma_que_la_app_no_aceptaria() {
    // Sin prehash (`Legacy` en la app), y con un comentario que no es el de ESTE paquete y version.
    let mut b = banco_de_release();
    b.pon("PREFIJO_FIRMA", "RWQ");
    firmar(&b, "release").mal("sin prehash");
    for falso in [
        "timestamp:1\tfile:otro.exe\tversion:0.10.0".to_string(),
        format!("timestamp:1\tfile:{}\tversion:0.1.0", PAQUETES[0]),
        format!("timestamp:1\tfile:{}\tversion:0.10.0\tversion:0.10.0", PAQUETES[0]),
        format!("timestamp:1 file:{} version:0.10.0", PAQUETES[0]),
    ] {
        let mut b = banco_de_release();
        b.pon("COMENTARIO_FALSO", &falso);
        firmar(&b, "release").mal("el comentario firmado");
    }
}

#[test]
fn sign_comprueba_las_sumas_de_lo_descargado_antes_de_firmar() {
    let b = banco_de_release();
    b.escribe(&format!("trabajo/dist-release/{EXE}"), "otros bytes");
    firmar(&b, "release").mal("no coincide con su .sha256");
    nada_firmado(&b);
    // Una suma buena pero de OTRO archivo no vale como prueba de este.
    let b = banco_de_release();
    let ajena = b.texto(&format!("trabajo/dist-release/{}.sha256", PAQUETES[0]));
    b.escribe(&format!("trabajo/dist-release/{EXE}.sha256"), ajena);
    firmar(&b, "release").mal("no coincide con su .sha256");
    nada_firmado(&b);
}

#[test]
fn sign_exige_los_tres_paquetes_de_esta_version_y_nada_mas() {
    let borra =
        |b: &Banco, n: &str| fs::remove_file(b.ruta(&format!("trabajo/dist-release/{n}"))).unwrap();
    // Falta un paquete, o su suma.
    for falta in [PAQUETES[0].to_string(), EXE.to_string(), format!("{APPIMAGE}.sha256")] {
        let b = banco_de_release();
        borra(&b, &falta);
        firmar(&b, "release").mal("dist-release");
        nada_firmado(&b);
    }
    // Sobra: otro instalador de esta version, uno de otra, o un archivo ajeno.
    for sobra in [
        "origami-patterns_0.10.0_arm64-setup.exe",
        "origami-patterns_0.1.0_x64-setup.exe",
        "LEEME.txt",
    ] {
        let b = banco_de_release();
        b.escribe(&format!("trabajo/dist-release/{sobra}"), "x");
        suma(&b, sobra);
        firmar(&b, "release").mal("dist-release");
        nada_firmado(&b);
    }
    // Un nombre que GitHub renombraria al subirlo: la `url` del manifiesto no existiria.
    let b = banco_de_release();
    let raro = "origami-patterns_0.10.0_x64 final-setup.exe";
    borra(&b, EXE);
    borra(&b, &format!("{EXE}.sha256"));
    b.escribe(&format!("trabajo/dist-release/{raro}"), "x");
    suma(&b, raro);
    firmar(&b, "release").mal("GitHub lo renombraria");
    nada_firmado(&b);
}

#[test]
fn sign_rechaza_un_paquete_mayor_que_el_tope_de_descarga_de_la_app() {
    let b = banco_de_release();
    let p = b.ruta(&format!("trabajo/dist-release/{APPIMAGE}"));
    fs::File::create(&p).unwrap().set_len(PACKAGE_MAX_BYTES + 1).unwrap();
    suma(&b, APPIMAGE);
    firmar(&b, "release").mal("la app no lo descargaria");
    nada_firmado(&b);
    // Justo en el tope, si.
    fs::File::create(&p).unwrap().set_len(PACKAGE_MAX_BYTES).unwrap();
    suma(&b, APPIMAGE);
    firmar(&b, "release").bien();
}

#[test]
fn sign_rechaza_un_repositorio_que_no_daria_un_enlace_que_la_app_abra() {
    for repo in ["", "solo-owner", "a/b/c", "a/..", "a/.", "./b", "a/b c", "a/b?x"] {
        let mut b = banco_de_release();
        b.pon("GITHUB_REPOSITORY", repo);
        firmar(&b, "release").mal("GITHUB_REPOSITORY");
        nada_firmado(&b);
    }
}

#[test]
fn sign_en_el_ensayo_usa_una_clave_efimera_sin_secretos_que_no_es_ninguna_embebida() {
    let b = banco_de_ensayo();
    firmar(&b, "rehearsal").bien();
    let mut esperado: Vec<String> = PAQUETES.iter().map(|p| format!("{p}.sig")).collect();
    esperado.insert(0, "efimera.pub".into());
    esperado.insert(1, "latest.json".into());
    assert_eq!(nombres(&b.ruta("trabajo/dist-signed")), esperado, "y la publica para verificarlas");
    assert!(b.texto("trabajo/dist-signed/efimera.pub").contains("PUBLICA-efimera"));
    assert!(b.texto("registro/clave").contains("SECRETA-efimera"));
    assert_eq!(b.texto("registro/modo-clave").trim(), "600");
    manifiesto_ok(&b, VERSION);
    b.temporal_vacio();

    for embebida in ["principal", "reserva"] {
        let mut b = banco_de_ensayo();
        b.pon("EFIMERA_PUB", &format!("PUBLICA-{embebida}")).pon("EFIMERA_ID", embebida);
        firmar(&b, "rehearsal").mal("es una de las embebidas");
        nada_firmado(&b);
    }
    for secreto in ["MINISIGN_SECRET_KEY", "MINISIGN_PASSWORD"] {
        let mut b = banco_de_ensayo();
        b.pon(secreto, "algo");
        firmar(&b, "rehearsal").mal("el ensayo no usa secretos");
        nada_firmado(&b);
    }
    for modo in ["", "otro"] {
        let b = banco_de_release();
        firmar(&b, modo).mal("uso: sign.sh");
        nada_firmado(&b);
    }
}

// --- Firma de extremo a extremo con `minisign` 0.11 de verdad ----------------------------------

/// Crea con `minisign` un par CON contraseña en `registro/` y devuelve la secreta.
fn par_real(b: &Banco, nombre: &str, contrasena: &str) -> String {
    let guion = format!(
        "printf '%s\\n%s\\n' '{contrasena}' '{contrasena}' | minisign -G -p \"$REGISTRO/{nombre}.pub\" -s \"$REGISTRO/{nombre}.key\""
    );
    b.bash(&["-c", &guion]).bien();
    b.texto(&format!("registro/{nombre}.key"))
}

fn publica(texto: &str) -> minisign_verify::PublicKey {
    minisign_verify::PublicKey::decode(texto).expect("publica de minisign")
}

/// Lo que firma `sign.sh` con el `minisign` REAL lo acepta el verificador de la app, con la firma
/// tomada del `latest.json` que produce; y nada distinto.
#[test]
#[ignore = "necesita el `minisign` real (0.11 de Ubuntu 24.04): se lanza a mano en un contenedor"]
fn la_salida_de_sign_con_minisign_real_pasa_las_reglas_de_la_app() {
    let b = {
        let mut b = banco_de_release();
        fs::remove_file(b.ruta("bin/minisign")).unwrap();
        let secreta = par_real(&b, "buena", "con espacio y ñ");
        let pub_ = b.texto("registro/buena.pub");
        b.escribe("trabajo/packaging/keys/principal.pub", pub_);
        // Como llega de verdad: subida desde Windows, con CRLF en la clave y en la contraseña.
        b.pon("MINISIGN_SECRET_KEY", &secreta.replace('\n', "\r\n"))
            .pon("MINISIGN_PASSWORD", "con espacio y ñ\r\n");
        b
    };
    firmar(&b, "release").bien();
    manifiesto_ok(&b, VERSION);
    b.temporal_vacio();
    let version = Version::parse(VERSION).unwrap();
    let keys = [publica(&b.texto("trabajo/packaging/keys/principal.pub"))];
    let json = b.texto("trabajo/dist-signed/latest.json");
    for (plataforma, paquete) in [("windows-x86_64", EXE), ("linux-x86_64", APPIMAGE)] {
        let m = parse_manifest(&json, plataforma, TransportRule::Https).unwrap();
        let firma = m.platform.unwrap().signature;
        let mut bytes = fs::read(b.ruta(&format!("trabajo/dist-release/{paquete}"))).unwrap();
        assert_eq!(verify_package(&bytes, &firma, &keys, version), Ok(KeyUsed(0)));
        let otra = Version::parse("0.10.1").unwrap();
        assert_eq!(verify_package(&bytes, &firma, &keys, otra), Err(SigError::VersionMismatch));
        bytes[0] ^= 1;
        assert_eq!(verify_package(&bytes, &firma, &keys, version), Err(SigError::Invalid));
    }
    let deb = fs::read(b.ruta(&format!("trabajo/dist-release/{}", PAQUETES[0]))).unwrap();
    let firma = b.texto(&format!("trabajo/dist-signed/{}.sig", PAQUETES[0]));
    assert_eq!(verify_package(&deb, &firma, &keys, version), Ok(KeyUsed(0)));

    // El secreto de OTRA pareja, y una contraseña mala: falla aqui y no en las apps.
    let mut b = b;
    let ajena = par_real(&b, "ajena", "x");
    b.pon("MINISIGN_SECRET_KEY", &ajena).pon("MINISIGN_PASSWORD", "x");
    firmar(&b, "release").mal("no verifica con packaging/keys/principal.pub");
    b.pon("MINISIGN_PASSWORD", "mala");
    assert_ne!(firmar(&b, "release").codigo, Some(0));
    b.temporal_vacio();
}

/// El ensayo con el `minisign` real: verifica con su publica efimera y NINGUNA app lo acepta.
#[test]
#[ignore = "necesita el `minisign` real (0.11 de Ubuntu 24.04): se lanza a mano en un contenedor"]
fn lo_firmado_en_el_ensayo_con_minisign_real_no_lo_acepta_ninguna_app() {
    let b = banco_de_ensayo();
    fs::remove_file(b.ruta("bin/minisign")).unwrap();
    for n in ["principal", "reserva"] {
        let real = fs::read(repo_root().join(format!("packaging/keys/{n}.pub"))).unwrap();
        b.escribe(&format!("trabajo/packaging/keys/{n}.pub"), real);
    }
    firmar(&b, "rehearsal").bien();
    manifiesto_ok(&b, VERSION);
    b.temporal_vacio();
    let version = Version::parse(VERSION).unwrap();
    let efimera = [publica(&b.texto("trabajo/dist-signed/efimera.pub"))];
    for p in PAQUETES {
        let bytes = fs::read(b.ruta(&format!("trabajo/dist-release/{p}"))).unwrap();
        let firma = b.texto(&format!("trabajo/dist-signed/{p}.sig"));
        assert_eq!(verify_package(&bytes, &firma, &efimera, version), Ok(KeyUsed(0)));
        assert_eq!(
            verify_package(&bytes, &firma, &embedded_keys(), version),
            Err(SigError::UnknownKey)
        );
    }
}

// --- `check-release.sh` y `publish-feed.sh` (5.4) ----------------------------------------------

/// Un `curl` de mentira: sirve los archivos de `registro/web/<url sin https://>` y, si no estan,
/// falla como el de verdad con `--fail` (22). Exige `https` tambien en las redirecciones y
/// reintentos acotados.
const CURL_FALSO: &str = r##"#!/usr/bin/env bash
set -euo pipefail
destino=""; url=""; todo=" $* "
for exigido in "--fail" "--location" "--proto =https" "--proto-redir =https" "--retry " "--retry-all-errors" "--max-time " "--connect-timeout "; do
  [[ "$todo" == *" $exigido"* ]] || { echo "curl sin $exigido" >&2; exit 64; }
done
while [ $# -gt 0 ]; do
  case "$1" in
    --output) destino="$2"; shift 2 ;;
    https://*) url="$1"; shift ;;
    *) shift ;;
  esac
done
echo "$url" >> "$REGISTRO/urls"
origen="$REGISTRO/web/${url#https://}"
[ -f "$origen" ] || { echo "curl: (22) The requested URL returned error: 404" >&2; exit 22; }
cp "$origen" "$destino"
"##;

fn en_la_web(b: &Banco, ruta: &str, contenido: impl AsRef<[u8]>) {
    b.escribe(&format!("registro/web/github.com/{REPO}/releases/{ruta}"), contenido);
}

/// El job `publish-feed` tras una Release bien publicada: el artefacto de `sign` en `dist-signed/` y
/// los activos (y la pagina) servidos por GitHub.
fn banco_publicado() -> Banco {
    let mut b = banco_de_release();
    firmar(&b, "release").bien();
    fs::remove_file(b.ruta("registro/llamadas")).unwrap();
    b.quita("MINISIGN_SECRET_KEY").quita("MINISIGN_PASSWORD");
    for p in PAQUETES {
        let bytes = fs::read(b.ruta(&format!("trabajo/dist-release/{p}"))).unwrap();
        en_la_web(&b, &format!("download/v{VERSION}/{p}"), bytes);
    }
    let json = b.texto("trabajo/dist-signed/latest.json");
    en_la_web(&b, &format!("download/v{VERSION}/latest.json"), json);
    en_la_web(&b, &format!("tag/v{VERSION}"), "<html>");
    fs::remove_dir_all(b.ruta("trabajo/dist-release")).unwrap();
    b.doble("curl", CURL_FALSO);
    b
}

fn comprobar(b: &Banco) -> Salida {
    b.script("packaging/ci/check-release.sh", &[])
}

#[test]
fn check_release_baja_lo_publicado_y_lo_verifica_como_la_app() {
    let b = banco_publicado();
    comprobar(&b).bien();
    let urls = b.registro("urls");
    let base = format!("https://github.com/{REPO}/releases");
    for ruta in [
        format!("tag/v{VERSION}"),
        format!("download/v{VERSION}/latest.json"),
        format!("download/v{VERSION}/{EXE}"),
        format!("download/v{VERSION}/{APPIMAGE}"),
    ] {
        assert!(urls.lines().any(|u| u == format!("{base}/{ruta}")), "no comprobo {ruta}:\n{urls}");
    }
    let llamadas = b.registro("llamadas");
    assert_eq!(llamadas.matches("-V ").count(), 2, "verifica los dos paquetes:\n{llamadas}");
    b.temporal_vacio();
}

#[test]
fn check_release_falla_si_algo_publicado_no_existe_o_no_es_lo_firmado() {
    let casos: [(&str, Option<&str>, &str); 6] = [
        (EXE, None, "no responde"),
        (APPIMAGE, None, "no responde"),
        ("latest.json", None, "no responde"),
        (EXE, Some("otros bytes"), "no verifica con packaging/keys/principal.pub"),
        (APPIMAGE, Some("otros bytes"), "no verifica con packaging/keys/principal.pub"),
        ("latest.json", Some("{}"), "no es el que se firmo"),
    ];
    for (activo, contenido, motivo) in casos {
        let b = banco_publicado();
        let ruta = format!("registro/web/github.com/{REPO}/releases/download/v{VERSION}/{activo}");
        match contenido {
            Some(c) => b.escribe(&ruta, c),
            None => fs::remove_file(b.ruta(&ruta)).unwrap(),
        }
        comprobar(&b).mal(motivo);
        b.temporal_vacio();
    }
    let b = banco_publicado();
    let pagina = format!("registro/web/github.com/{REPO}/releases/tag/v{VERSION}");
    fs::remove_file(b.ruta(&pagina)).unwrap();
    comprobar(&b).mal("no responde");
}

/// Reescribe el `latest.json` local con un cambio de `jq`.
fn cambia_manifiesto(b: &Banco, filtro: &str) {
    let guion = format!(
        "jq '{filtro}' dist-signed/latest.json > nuevo.json && mv nuevo.json dist-signed/latest.json"
    );
    b.bash(&["-c", &guion]).bien();
}

/// Manifiestos que NO son el de esta version o que la app no aceptaria.
const MANIFIESTOS_MALOS: [&str; 14] = [
    ".version = \"0.9.0\"",
    ".version = \"v0.10.0\"",
    "del(.page)",
    ".page |= sub(\"v0.10.0\"; \"v0.9.0\")",
    ".page |= sub(\"github.com\"; \"github.com.evil.example\")",
    ".page |= sub(\"/tag/v0.10.0\"; \"/tag/untagged-0123456789abcdef\")",
    "del(.platforms[\"linux-x86_64\"])",
    ".platforms[\"otra\"] = 1",
    ".platforms[\"windows-x86_64\"].url |= sub(\"v0.10.0/\"; \"v0.9.0/\")",
    ".platforms[\"windows-x86_64\"].url |= sub(\"/v0.10.0/\"; \"/untagged-0123456789abcdef/\")",
    ".platforms[\"windows-x86_64\"].url |= sub(\"_x64\"; \"_x64/../x\")",
    ".platforms[\"windows-x86_64\"].url |= sub(\"_x64\"; \" x64\")",
    ".platforms[\"linux-x86_64\"].signature = \"\"",
    ".platforms[\"linux-x86_64\"].format = \"deb\"",
];

#[test]
fn check_release_y_publish_feed_rechazan_un_manifiesto_que_no_es_el_de_la_version() {
    for filtro in MANIFIESTOS_MALOS {
        let b = banco_de_feed(None);
        cambia_manifiesto(&b, filtro);
        comprobar(&b).mal("no es el manifiesto de la version");
        publicar(&b).mal("no es el manifiesto de la version");
        assert_eq!(b.feed(), None, "{filtro}");
    }
}

#[test]
fn check_release_y_publish_feed_solo_corren_con_el_push_de_la_etiqueta() {
    for (evento, referencia) in
        [("workflow_dispatch", "refs/tags/v0.10.0"), ("push", "refs/tags/v0.9.0")]
    {
        let mut b = banco_de_feed(None);
        b.pon("GITHUB_EVENT_NAME", evento).pon("GITHUB_REF", referencia);
        comprobar(&b).mal("solo con el push de la etiqueta v0.10.0");
        publicar(&b).mal("solo con el push de la etiqueta v0.10.0");
        assert_eq!(b.commits(), 1);
    }
}

/// Un `ssh` de mentira: apunta con que opciones lo llama git (y como estan la clave y los hosts
/// conocidos) y ejecuta el comando «remoto» contra el repositorio local `registro/paginas.git`.
/// `ANTES_DE_EMPUJAR` es un guion que corre justo antes de cada recepcion: la carrera de otro push.
const SSH_FALSO: &str = r##"#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> "$REGISTRO/ssh"
anterior=""; clave=""; conocidos=""
for a in "$@"; do
  [ "$anterior" = -i ] && clave="$a"
  case "$a" in UserKnownHostsFile=*) conocidos="${a#*=}" ;; esac
  anterior="$a"
done
stat -c '%a' "$clave" > "$REGISTRO/modo-deploy"
cp "$clave" "$REGISTRO/deploy"
cp "$conocidos" "$REGISTRO/conocidos"
env > "$REGISTRO/entorno-ssh"
[[ " $* " == *" git@github.com "* ]] || { echo "host inesperado: $*" >&2; exit 255; }
comando="${anterior/\'VulnerablePlanet\/VulnerablePlanet.github.io.git\'/\'$REGISTRO/paginas.git\'}"
[ "$comando" != "$anterior" ] || { echo "repositorio inesperado: $anterior" >&2; exit 255; }
if [[ "$comando" == git-receive-pack* ]] && [ -n "${ANTES_DE_EMPUJAR-}" ]; then
  echo x >> "$REGISTRO/empujes"
  env -i PATH="$PATH" HOME="$HOME" REGISTRO="$REGISTRO" N="$(wc -l < "$REGISTRO/empujes")" bash -c "$ANTES_DE_EMPUJAR" >&2
fi
exec sh -c "$comando"
"##;

const RUTA_FEED: &str = "updates/origami-patterns/latest.json";
const DEPLOY_CRLF: &str =
    "-----BEGIN INVENTADA-----\r\nCUERPO-DEPLOY-INVENTADO\r\n-----END INVENTADA-----";

/// Prepara en `registro/` el repositorio de Pages como esta hoy: `main` y una rama `gh-pages` con
/// `README.md` y `.nojekyll`, mas el feed `previo` si lo hay.
fn banco_de_feed(previo: Option<&str>) -> Banco {
    let mut b = banco_publicado();
    b.doble("ssh", SSH_FALSO);
    b.doble("sleep", "#!/bin/sh\necho \"$1\" >> \"$REGISTRO/esperas\"\n");
    let guion = format!(
        r#"set -e
export GIT_AUTHOR_NAME=p GIT_AUTHOR_EMAIL=p@p GIT_COMMITTER_NAME=p GIT_COMMITTER_EMAIL=p@p
git init -q -b main "$REGISTRO/paginas-trabajo"; cd "$REGISTRO/paginas-trabajo"
echo principal > README.md; git add -A; git commit -qm main
git checkout -q --orphan gh-pages; git rm -rqf .
echo portada > README.md; touch .nojekyll
if [ -n "${{PREVIO-}}" ]; then mkdir -p "$(dirname {RUTA_FEED})"; printf '%s' "$PREVIO" > {RUTA_FEED}; fi
git add -A; git commit -qm paginas
git clone -q --bare . "$REGISTRO/paginas.git"
"#
    );
    if let Some(p) = previo {
        b.pon("PREVIO", p);
    }
    b.bash(&["-c", &guion]).bien();
    b.quita("PREVIO").pon("PAGES_DEPLOY_KEY", DEPLOY_CRLF);
    b
}

fn publicar(b: &Banco) -> Salida {
    b.script("packaging/ci/publish-feed.sh", &[])
}

impl Banco {
    /// `git <args>` sobre el repositorio de Pages.
    fn git(&self, args: &[&str]) -> Option<String> {
        let out = Command::new("git")
            .arg("--git-dir")
            .arg(self.ruta("registro/paginas.git"))
            .args(args)
            .output()
            .unwrap();
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }
    /// El feed publicado en `gh-pages`, si lo hay.
    fn feed(&self) -> Option<String> {
        self.git(&["show", &format!("gh-pages:{RUTA_FEED}")])
    }
    fn commits(&self) -> usize {
        self.git(&["rev-list", "gh-pages"]).unwrap().lines().count()
    }
}

/// Un feed previo creible de `version`.
fn feed_de(version: &str) -> String {
    format!("{{\"version\":\"{version}\",\"notes\":\"previo\"}}\n")
}

#[test]
fn publish_feed_crea_la_primera_publicacion_con_un_commit_y_conserva_lo_demas() {
    let b = banco_de_feed(None);
    let main = b.git(&["rev-parse", "main"]);
    let s = publicar(&b).bien();
    assert_eq!(b.feed(), Some(b.texto("trabajo/dist-signed/latest.json")), "byte a byte");
    assert_eq!(b.commits(), 2, "UN commit por version");
    assert_eq!(b.git(&["rev-parse", "main"]), main, "`main` no se toca");
    let cambiado = b.git(&["diff", "--name-status", "gh-pages~1", "gh-pages"]).unwrap();
    assert_eq!(cambiado.trim(), format!("A\t{RUTA_FEED}"), "solo cambia el feed");
    let archivos = b.git(&["ls-tree", "-r", "--name-only", "gh-pages"]).unwrap();
    assert_eq!(archivos.lines().collect::<Vec<_>>(), [".nojekyll", "README.md", RUTA_FEED]);
    let autor = b.git(&["log", "-1", "--format=%an <%ae> / %cn <%ce> / %s", "gh-pages"]).unwrap();
    let bot = "github-actions[bot] <41898282+github-actions[bot]@users.noreply.github.com>";
    assert_eq!(autor.trim(), format!("{bot} / {bot} / feed: origami-patterns {VERSION}"));
    b.temporal_vacio();
    assert!(!s.out.contains("DEPLOY-INVENTADO") && !s.err.contains("DEPLOY-INVENTADO"));
}

#[test]
fn publish_feed_usa_la_deploy_key_y_solo_los_hosts_conocidos_versionados() {
    let b = banco_de_feed(None);
    publicar(&b).bien();
    assert_eq!(b.registro("deploy"), DEPLOY_CRLF.replace('\r', "") + "\n");
    assert_eq!(b.texto("registro/modo-deploy").trim(), "600");
    assert_eq!(
        b.texto("registro/conocidos"),
        fs::read_to_string(repo_root().join("packaging/ci/github_known_hosts")).unwrap()
    );
    assert!(!b.texto("registro/entorno-ssh").contains("PAGES_DEPLOY_KEY"), "ssh hereda el secreto");
    let llamadas = b.texto("registro/ssh");
    assert!(llamadas.lines().count() >= 2, "clona y empuja:\n{llamadas}");
    for linea in llamadas.lines() {
        for opcion in [
            "-F /dev/null",
            "StrictHostKeyChecking=yes",
            "GlobalKnownHostsFile=/dev/null",
            "HostKeyAlgorithms=ssh-ed25519",
            "IdentitiesOnly=yes",
            "IdentityAgent=none",
            "BatchMode=yes",
        ] {
            assert!(linea.contains(opcion), "falta {opcion}: {linea}");
        }
    }
    let mut b = banco_de_feed(None);
    b.quita("PAGES_DEPLOY_KEY");
    publicar(&b).mal("falta el secreto PAGES_DEPLOY_KEY");
}

#[test]
fn publish_feed_compara_las_versiones_como_numeros_y_nunca_baja() {
    // `0.10.0` es MAYOR que `0.9.0` aunque como texto sea menor.
    for previa in ["0.9.0", "0.9.99", "0.2.11", "0.0.1"] {
        let b = banco_de_feed(Some(&feed_de(previa)));
        publicar(&b).bien();
        assert_eq!(b.feed(), Some(b.texto("trabajo/dist-signed/latest.json")), "{previa}");
        assert_eq!(b.commits(), 2);
    }
    for previa in ["0.10.1", "0.11.0", "1.0.0", "0.100.0"] {
        let b = banco_de_feed(Some(&feed_de(previa)));
        publicar(&b).mal("no se baja la version del feed");
        assert_eq!(b.feed(), Some(feed_de(previa)), "{previa}");
        assert_eq!(b.commits(), 1);
        b.temporal_vacio();
    }
}

#[test]
fn publish_feed_de_la_misma_version_no_repite_y_no_admite_otro_contenido() {
    let b = banco_de_feed(None);
    publicar(&b).bien();
    let punta = b.git(&["rev-parse", "gh-pages"]);
    publicar(&b).bien();
    assert_eq!(b.git(&["rev-parse", "gh-pages"]), punta, "re-ejecutar no hace nada");
    // Una version publicada es inmutable: otro contenido con el mismo numero no se pisa en silencio.
    let b = banco_de_feed(Some(&feed_de(VERSION)));
    publicar(&b).mal("ya publica la version 0.10.0 con OTRO contenido");
    assert_eq!(b.feed(), Some(feed_de(VERSION)));
}

#[test]
fn publish_feed_no_confunde_un_feed_previo_ilegible_con_la_primera_vez() {
    for roto in [" ", "\n", "no es json", "{}", "{\"version\":7}", "{\"version\":\"0.9\"}", "[]"] {
        let b = banco_de_feed(Some(roto));
        publicar(&b).mal("no se puede leer la version del feed publicado");
        assert_eq!(b.feed().as_deref(), Some(roto));
        assert_eq!(b.commits(), 1);
    }
    // En el sitio del feed hay una carpeta.
    let b = banco_de_feed(None);
    let carpeta = format!(
        "cd \"$REGISTRO/paginas-trabajo\" && mkdir -p {RUTA_FEED} && echo x > {RUTA_FEED}/x && git add -A && git -c user.name=p -c user.email=p@p commit -qm c && git push -q \"$REGISTRO/paginas.git\" gh-pages"
    );
    b.bash(&["-c", &carpeta]).bien();
    publicar(&b).mal("no es un archivo normal");
    // Y si no se puede leer el repositorio, tampoco es «la primera vez».
    let b = banco_de_feed(None);
    fs::remove_dir_all(b.ruta("registro/paginas.git")).unwrap();
    publicar(&b).mal("no se pudo leer la rama gh-pages");
    b.temporal_vacio();
}

/// Guion de otro push que se cuela: escribe `contenido` en `archivo` de `gh-pages`.
fn otro_push(archivo: &str, contenido: &str) -> String {
    format!(
        "rm -rf \"$REGISTRO/otro\"; git clone -q -b gh-pages \"$REGISTRO/paginas.git\" \"$REGISTRO/otro\" && cd \"$REGISTRO/otro\" && mkdir -p \"$(dirname {archivo})\" && printf '%s' '{contenido}' > {archivo} && git add -A && git -c user.name=o -c user.email=o@o commit -qm otro && git push -q origin gh-pages"
    )
}

#[test]
fn publish_feed_reintenta_si_otro_push_se_adelanta_y_vuelve_a_comparar() {
    // Otra cosa cambio en la rama: se reintenta encima, sin forzar y sin perderla.
    let mut b = banco_de_feed(Some(&feed_de("0.9.0")));
    b.pon(
        "ANTES_DE_EMPUJAR",
        &format!("[ \"$N\" = 1 ] || exit 0; {}", otro_push("otra.html", "hola")),
    );
    publicar(&b).bien();
    assert_eq!(b.feed(), Some(b.texto("trabajo/dist-signed/latest.json")));
    assert_eq!(b.git(&["show", "gh-pages:otra.html"]).as_deref(), Some("hola"));
    assert_eq!(b.commits(), 3);

    // Se adelanto una version MAYOR (dos etiquetas a la vez): el feed se queda en la mayor.
    let mut b = banco_de_feed(Some(&feed_de("0.9.0")));
    let mayor = feed_de("0.11.0").trim().to_string();
    b.pon(
        "ANTES_DE_EMPUJAR",
        &format!("[ \"$N\" = 1 ] || exit 0; {}", otro_push(RUTA_FEED, &mayor)),
    );
    publicar(&b).mal("no se baja la version del feed");
    assert_eq!(b.feed(), Some(mayor));

    // Y una MENOR: la nuestra acaba encima.
    let mut b = banco_de_feed(Some(&feed_de("0.9.0")));
    let menor = feed_de("0.9.5").trim().to_string();
    b.pon(
        "ANTES_DE_EMPUJAR",
        &format!("[ \"$N\" = 1 ] || exit 0; {}", otro_push(RUTA_FEED, &menor)),
    );
    publicar(&b).bien();
    assert_eq!(b.feed(), Some(b.texto("trabajo/dist-signed/latest.json")));
}

#[test]
fn publish_feed_se_rinde_con_un_mensaje_claro_tras_un_numero_acotado_de_intentos() {
    let mut b = banco_de_feed(Some(&feed_de("0.9.0")));
    b.pon("ANTES_DE_EMPUJAR", &otro_push("otra.html", "x").replace("'x'", "\"$N\""));
    publicar(&b).mal("no se pudo publicar el feed tras 5 intentos");
    assert_eq!(b.texto("registro/empujes").lines().count(), 5);
    assert_eq!(b.feed(), Some(feed_de("0.9.0")));
    b.temporal_vacio();
}

// --- `github_known_hosts` (5.5) ----------------------------------------------------------------

/// Huella ED25519 de GitHub: medida con `ssh-keyscan` (2026-11-29), la misma que publica GitHub en su
/// documentacion y en `gh api meta`.
const HUELLA_GITHUB: &str = "SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU";

#[test]
fn la_clave_de_host_versionada_es_la_ed25519_de_github() {
    let b = Banco::nuevo();
    let p = repo_root().join("packaging/ci/github_known_hosts");
    let s = b.bash(&["-c", "ssh-keygen -lf \"$0\"", p.to_str().unwrap()]).bien();
    let lineas: Vec<&str> = s.out.lines().collect();
    assert_eq!(lineas, [format!("256 {HUELLA_GITHUB} github.com (ED25519)")]);
}
