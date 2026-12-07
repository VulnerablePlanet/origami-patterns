//! `packaging/ci/nsis-tools.ps1`, EJECUTADO con el PowerShell de Windows (change
//! `actualizacion-automatica`, 5.11c). Solo Windows: es donde corre (`package-windows`).
//!
//! Sin red: `curl.exe` es una FUNCION de mentira (en PowerShell una funcion tapa al ejecutable del
//! mismo nombre) que sirve los archivos de `web/`, exige `https` y tiempos acotados y apunta lo que
//! le piden. Los zips y la DLL son inventados y corre una COPIA del script con sus sumas en lugar de
//! las de verdad; el resto es el script tal cual. La cache es siempre una carpeta temporal
//! (`-Cache`): la del equipo no se toca.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use super::super::appimage_tools::{tabla, Herramienta};
use super::super::read;
use super::{suma_del_arbol, NOMBRES, SCRIPT};

const NSIS_ZIP: usize = 0;
const APPID_ZIP: usize = 1;
const UTILS_DLL: usize = 2;

/// La carpeta de cache del packager dentro del banco.
const CACHE: [&str; 2] = ["cache", ".cargo-packager"];

/// Lo que se sirve en lugar de las tres herramientas y la carpeta `NSIS` que debe resultar.
struct Falsos {
    archivos: [Vec<u8>; 3],
    sumas: [String; 3],
    /// Ruta dentro de `NSIS` (con `/`) -> bytes.
    arbol: BTreeMap<String, Vec<u8>>,
    /// La suma del arbol, con el formato que documenta el script.
    resumen: String,
}

/// Bytes creibles: cabecera, ceros, saltos de linea y bytes altos.
fn binario(nombre: &str) -> Vec<u8> {
    let mut v = b"MZ\x90\x00\x03\x00\r\n".to_vec();
    v.extend(format!("contenido de {nombre}\n").into_bytes());
    v.extend((0..=255u8).chain([0, 10, 13]));
    v
}

/// Lo que hay dentro de los dos zips de mentira: ruta en el zip -> bytes.
fn dentro_del_zip(i: usize) -> BTreeMap<String, Vec<u8>> {
    let rutas: &[&str] = match i {
        NSIS_ZIP => &[
            "nsis-3.09/makensis.exe",
            "nsis-3.09/Bin/makensis.exe",
            "nsis-3.09/Stubs/lzma-x86-unicode",
            "nsis-3.09/Include/MUI2.nsh",
            "nsis-3.09/Plugins/x86-unicode/System.dll",
            "nsis-3.09/Docs/Con espacios/Leeme.txt",
        ],
        APPID_ZIP => &[
            "Debug/ApplicationID.dll",
            "Release/ApplicationID.dll",
            "ReleaseUnicode/ApplicationID.dll",
            "ReleaseUnicode/ApplicationID.pdb",
        ],
        _ => unreachable!(),
    };
    rutas.iter().map(|r| (r.to_string(), binario(r))).collect()
}

/// `Get-FileHash` de cada archivo: una implementacion que no es la del script.
fn sha256(archivos: &[PathBuf]) -> Vec<String> {
    let lista: Vec<String> = archivos.iter().map(|p| format!("'{}'", p.display())).collect();
    let orden = format!(
        "foreach ($p in @({})) {{ (Get-FileHash -Algorithm SHA256 -LiteralPath $p).Hash.ToLowerInvariant() }}",
        lista.join(",")
    );
    let out = powershell(&orden).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: Vec<String> = String::from_utf8(out.stdout).unwrap().lines().map(Into::into).collect();
    assert_eq!(v.len(), archivos.len());
    v
}

fn powershell(orden: &str) -> Command {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", orden]);
    c.stdin(Stdio::null());
    c
}

fn escribe(p: &Path, contenido: impl AsRef<[u8]>) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, contenido).unwrap();
}

fn falsos() -> &'static Falsos {
    static F: OnceLock<Falsos> = OnceLock::new();
    F.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        for i in [NSIS_ZIP, APPID_ZIP] {
            for (ruta, bytes) in dentro_del_zip(i) {
                escribe(&d.join(format!("fuente{i}")).join(ruta), bytes);
            }
        }
        let zips = format!(
            "Add-Type -AssemblyName System.IO.Compression.FileSystem; \
             [IO.Compression.ZipFile]::CreateFromDirectory('{0}\\fuente0', '{0}\\0.zip'); \
             [IO.Compression.ZipFile]::CreateFromDirectory('{0}\\fuente1', '{0}\\1.zip')",
            d.display()
        );
        let out = powershell(&zips).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let dll = binario("nsis_tauri_utils.dll");
        fs::write(d.join("2.dll"), &dll).unwrap();
        let archivos =
            [fs::read(d.join("0.zip")).unwrap(), fs::read(d.join("1.zip")).unwrap(), dll];

        // La carpeta que deja el packager (`get_and_extract_nsis`): el zip de NSIS sin su carpeta
        // raiz, el de ApplicationID dentro de `Plugins`, y las dos DLL en `Plugins/x86-unicode`.
        let mut arbol = BTreeMap::new();
        for (ruta, bytes) in dentro_del_zip(NSIS_ZIP) {
            arbol.insert(ruta["nsis-3.09/".len()..].to_string(), bytes);
        }
        let appid = dentro_del_zip(APPID_ZIP);
        for (ruta, bytes) in &appid {
            arbol.insert(format!("Plugins/{ruta}"), bytes.clone());
        }
        let unicode = appid["ReleaseUnicode/ApplicationID.dll"].clone();
        arbol.insert("Plugins/x86-unicode/ApplicationID.dll".into(), unicode);
        arbol
            .insert("Plugins/x86-unicode/nsis_tauri_utils.dll".into(), archivos[UTILS_DLL].clone());

        let mut rutas = vec![d.join("0.zip"), d.join("1.zip"), d.join("2.dll")];
        for (i, bytes) in arbol.values().enumerate() {
            let p = d.join(format!("arbol/{i}"));
            escribe(&p, bytes);
            rutas.push(p);
        }
        let todas = sha256(&rutas);
        // Una linea `<SHA-256> <ruta>` por archivo, ordenadas por la ruta (ordinal), con LF.
        let manifiesto: String =
            arbol.keys().zip(&todas[3..]).map(|(ruta, suma)| format!("{suma} {ruta}\n")).collect();
        fs::write(d.join("manifiesto"), manifiesto).unwrap();
        let resumen = sha256(&[d.join("manifiesto")]).remove(0);
        Falsos {
            archivos,
            sumas: [todas[0].clone(), todas[1].clone(), todas[2].clone()],
            arbol,
            resumen,
        }
    })
}

/// `curl.exe` de mentira: sirve `web/<url sin https://>` y, si no esta, falla como el de verdad con
/// `--fail` (22). `CURL_FALSO_CODIGO` hace que termine mal DESPUES de escribir el archivo entero.
const CURL_FALSO: &str = r#"
function curl.exe {
    $a = @($args)
    $todo = " " + ($a -join " ") + " "
    foreach ($exigido in "--fail", "--location", "--proto =https", "--proto-redir =https", "--retry ", "--retry-all-errors", "--max-time ", "--connect-timeout ") {
        if (-not $todo.Contains(" $exigido")) {
            [Console]::Error.WriteLine("curl sin $exigido")
            $global:LASTEXITCODE = 64
            return
        }
    }
    $destino = $a[[Array]::IndexOf($a, "--output") + 1]
    $url = $a[-1]
    Add-Content -LiteralPath (Join-Path $env:REGISTRO_FALSO "urls") -Value $url
    Add-Content -LiteralPath (Join-Path $env:REGISTRO_FALSO "destinos") -Value $destino
    if (-not $url.StartsWith("https://")) {
        [Console]::Error.WriteLine("curl: (1) Protocol not allowed")
        $global:LASTEXITCODE = 1
        return
    }
    $origen = Join-Path $env:WEB_FALSA $url.Substring(8)
    if (-not (Test-Path -LiteralPath $origen -PathType Leaf)) {
        [Console]::Error.WriteLine("curl: (22) The requested URL returned error: 404")
        $global:LASTEXITCODE = 22
        return
    }
    Copy-Item -LiteralPath $origen -Destination $destino
    $global:LASTEXITCODE = 0
    if ($env:CURL_FALSO_CODIGO) { $global:LASTEXITCODE = [int]$env:CURL_FALSO_CODIGO }
}
"#;

/// Lo que dejo una ejecucion.
struct Salida {
    codigo: Option<i32>,
    out: String,
    err: String,
}

impl Salida {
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

/// Una carpeta temporal con `web/` (lo que sirve el `curl` de mentira), `registro/` (lo que le
/// pidieron), `trabajo/` (la copia del script) y la cache en `cache/.cargo-packager`.
struct Banco {
    dir: tempfile::TempDir,
    curl_codigo: Option<i32>,
    env: Vec<(&'static str, &'static str)>,
}

impl Banco {
    fn ruta(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }
    fn cache(&self) -> PathBuf {
        self.ruta(CACHE[0]).join(CACHE[1])
    }
    fn registro(&self, nombre: &str) -> String {
        fs::read_to_string(self.ruta("registro").join(nombre)).unwrap_or_default()
    }
    fn sirve(&self, h: &Herramienta, contenido: &[u8]) {
        escribe(&self.ruta("web").join(&h.url["https://".len()..]), contenido);
    }
    fn no_sirve(&self, h: &Herramienta) {
        fs::remove_file(self.ruta("web").join(&h.url["https://".len()..])).unwrap();
    }
    /// `& tools.ps1 <args>` con el `curl.exe` de mentira ya definido. Si no lo estuviera, no corre
    /// (el de verdad saldria a la red).
    fn correr(&self, args: &str) -> Salida {
        let falsos = self.ruta("trabajo/falsos.ps1");
        let script = self.ruta("trabajo/tools.ps1");
        let orden = format!(
            "$ErrorActionPreference = 'Stop'; . '{}'; \
             if (-not (Get-Command curl.exe -CommandType Function -ErrorAction SilentlyContinue)) {{ exit 99 }}; \
             & '{}' {args}; exit $LASTEXITCODE",
            falsos.display(),
            script.display()
        );
        let mut c = powershell(&orden);
        c.current_dir(self.ruta("trabajo"))
            .env("WEB_FALSA", self.ruta("web"))
            .env("REGISTRO_FALSO", self.ruta("registro"))
            .env_remove("CURL_FALSO_CODIGO");
        if let Some(n) = self.curl_codigo {
            c.env("CURL_FALSO_CODIGO", n.to_string());
        }
        c.envs(self.env.iter().copied());
        let out = c.output().unwrap();
        Salida {
            codigo: out.status.code(),
            out: String::from_utf8_lossy(&out.stdout).into_owned(),
            err: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }
    fn preparar(&self) -> Salida {
        self.correr(&format!("prepare -Cache '{}'", self.cache().display()))
    }
    fn comprobar(&self) -> Salida {
        self.correr(&format!("check -Cache '{}'", self.cache().display()))
    }
}

/// La copia del script con las sumas de los archivos inventados, la tabla y la web que los sirve.
fn banco() -> (Banco, Vec<Herramienta>) {
    banco_con(|s| s)
}

/// Como `banco`, pero con la copia del script cambiada por `cambio` despues de poner las sumas.
fn banco_con(cambio: impl Fn(String) -> String) -> (Banco, Vec<Herramienta>) {
    let f = falsos();
    let b = Banco { dir: tempfile::tempdir().unwrap(), curl_codigo: None, env: Vec::new() };
    for sub in ["web", "registro", "trabajo", "cache"] {
        fs::create_dir_all(b.ruta(sub)).unwrap();
    }
    let mut script = read(SCRIPT);
    let tabla = tabla(&script);
    let nombres: Vec<&str> = tabla.iter().map(|h| h.nombre.as_str()).collect();
    assert_eq!(nombres, NOMBRES, "el script declara sus tres herramientas");
    for (i, h) in tabla.iter().enumerate() {
        b.sirve(h, &f.archivos[i]);
        assert_eq!(script.matches(&h.suma).count(), 1);
        script = script.replace(&h.suma, &f.sumas[i]);
    }
    let arbol = suma_del_arbol(&script).expect("el script declara la suma de la carpeta");
    assert_eq!(script.matches(&arbol).count(), 1);
    script = cambio(script.replace(&arbol, &f.resumen));
    escribe(&b.ruta("trabajo/tools.ps1"), script);
    escribe(&b.ruta("trabajo/falsos.ps1"), CURL_FALSO);
    (b, tabla)
}

/// Nombres de una carpeta, ordenados. Vacio si no existe.
fn nombres(dir: &Path) -> Vec<String> {
    let Ok(lista) = fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<String> =
        lista.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into()).collect();
    v.sort();
    v
}

/// Lo que hay en una carpeta: ruta (con `/`) -> bytes. Un enlace sale como `<enlace>`, sin seguirlo.
fn leer_arbol(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn recorre(raiz: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(raiz).unwrap().to_string_lossy().replace('\\', "/");
            let meta = fs::symlink_metadata(&p).unwrap();
            if meta.file_type().is_symlink() {
                out.insert(rel, b"<enlace>".to_vec());
            } else if meta.is_dir() {
                recorre(raiz, &p, out);
            } else {
                out.insert(rel, fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    recorre(dir, dir, &mut out);
    out
}

/// En la cache esta `NSIS` y nada mas, y es exactamente la carpeta fijada.
fn fijada_en(b: &Banco) {
    assert_eq!(nombres(&b.cache()), ["NSIS"], "en la cache solo queda NSIS");
    let meta = fs::symlink_metadata(b.cache().join("NSIS")).unwrap();
    assert!(meta.is_dir() && !meta.file_type().is_symlink(), "NSIS es una carpeta normal");
    let hay = leer_arbol(&b.cache().join("NSIS"));
    let esperado = &falsos().arbol;
    assert_eq!(hay.keys().collect::<Vec<_>>(), esperado.keys().collect::<Vec<_>>());
    assert!(hay == *esperado, "los bytes de la carpeta NSIS no son los fijados");
}

/// Fallo con `motivo`, nombrando `que`, y en la cache no quedo nada que el packager pudiera usar.
fn sin_rastro(b: &Banco, s: Salida, que: &str, motivo: &str) {
    let s = s.mal(motivo);
    assert!(s.err.contains(que), "dice cual es ({que}): {}", s.err);
    assert_eq!(nombres(&b.cache()), Vec::<String>::new(), "quedo algo en la cache");
}

/// Un enlace (union de NTFS, sin privilegios) en `enlace` que apunta a `destino`.
fn union(enlace: &Path, destino: &Path) {
    // `cmd` tomaria un `/` de la ruta por una opcion.
    let ruta = |p: &Path| p.display().to_string().replace('/', "\\");
    let out = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(ruta(enlace))
        .arg(ruta(destino))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "mklink /J: {}", String::from_utf8_lossy(&out.stderr));
}

/// Escribe en la cache la carpeta `NSIS` fijada, como si ya estuviera de antes.
fn ya_estaba(b: &Banco) {
    for (ruta, bytes) in &falsos().arbol {
        escribe(&b.cache().join("NSIS").join(ruta), bytes);
    }
}

// --- `prepare` ---------------------------------------------------------------------------------

#[test]
fn nsis_tools_deja_la_carpeta_nsis_fijada_y_nada_mas() {
    let (b, tabla) = banco();
    let s = b.preparar().bien();
    fijada_en(&b);
    let urls: Vec<String> = tabla.iter().map(|h| h.url.clone()).collect();
    assert_eq!(b.registro("urls").lines().collect::<Vec<_>>(), urls);
    // Nada se baja donde mira el packager: entra ya comprobado.
    let destinos = b.registro("destinos");
    assert_eq!(destinos.lines().count(), 3);
    assert!(!destinos.to_lowercase().contains("\\nsis\\"), "baja a su sitio: {destinos}");
    assert!(s.out.contains(&falsos().resumen), "dice que carpeta dejo: {}", s.out);
}

#[test]
fn nsis_tools_usa_la_misma_cache_que_el_packager() {
    // cargo-packager: `dirs::cache_dir()` + `.cargo-packager`; en Windows, la carpeta conocida
    // LocalAppData (`SHGetKnownFolderPath`), no una variable de entorno. `where` solo la escribe.
    let (mut b, _) = banco();
    let real = dirs::cache_dir().unwrap().join(".cargo-packager");
    let existia = real.exists();
    let s = b.correr("where").bien();
    assert_eq!(s.out.trim_end(), real.display().to_string());
    assert_eq!(real.exists(), existia, "`where` no crea nada");
    // Ni la variable de entorno la cambia.
    b.env = vec![("LOCALAPPDATA", "C:\\otra")];
    let s = b.correr("where").bien();
    assert_eq!(s.out.trim_end(), real.display().to_string());
    let s = b.correr(&format!("where -Cache '{}'", b.cache().display())).bien();
    assert_eq!(s.out.trim_end(), b.cache().display().to_string());
    assert!(!b.cache().exists(), "`where` no crea nada");
}

#[test]
fn nsis_tools_con_otra_suma_falla_y_no_deja_nada() {
    for i in [NSIS_ZIP, APPID_ZIP, UTILS_DLL] {
        let (b, tabla) = banco();
        let mut otros = falsos().archivos[i].clone();
        *otros.last_mut().unwrap() ^= 1;
        b.sirve(&tabla[i], &otros);
        sin_rastro(&b, b.preparar(), &tabla[i].nombre, "no es el fijado");
    }
}

#[test]
fn nsis_tools_sin_descarga_falla_y_no_deja_nada() {
    for i in [NSIS_ZIP, APPID_ZIP, UTILS_DLL] {
        let (b, tabla) = banco();
        b.no_sirve(&tabla[i]);
        sin_rastro(&b, b.preparar(), &tabla[i].nombre, "no se pudo bajar");
    }
    // Se corta despues de escribir TODOS los bytes buenos: aun asi, curl dijo que fallo.
    let (mut b, tabla) = banco();
    b.curl_codigo = Some(18);
    sin_rastro(&b, b.preparar(), &tabla[NSIS_ZIP].nombre, "no se pudo bajar");
}

#[test]
fn nsis_tools_si_la_carpeta_que_resulta_no_es_la_fijada_falla_y_no_deja_nada() {
    // Las tres sumas valen pero lo montado no es lo fijado (otro zip con las mismas sumas no puede
    // existir; esto prueba el control final): aqui, una suma de la carpeta que no es la suya.
    let (b, _) = banco_con(|s| {
        let arbol = suma_del_arbol(&s).unwrap();
        s.replace(&arbol, &"0".repeat(64))
    });
    sin_rastro(&b, b.preparar(), "NSIS", "no es la fijada");
}

/// Un cambio en la cache, con lo que describe.
type Cambio = (&'static str, fn(&Banco));

#[test]
fn nsis_tools_sustituye_una_carpeta_nsis_distinta() {
    let cambios: [Cambio; 5] = [
        ("un archivo cambiado", |b| {
            escribe(&b.cache().join("NSIS/Plugins/x86-unicode/ApplicationID.dll"), "otra");
        }),
        ("un archivo de mas", |b| escribe(&b.cache().join("NSIS/Plugins/x86-unicode/x.dll"), "x")),
        ("un archivo de menos", |b| {
            fs::remove_file(b.cache().join("NSIS/makensis.exe")).unwrap();
        }),
        ("uno de solo lectura y oculto", |b| {
            let p = b.cache().join("NSIS/Include/MUI2.nsh");
            escribe(&p, "otro");
            let orden =
                format!("(Get-Item -LiteralPath '{}').Attributes = 'ReadOnly,Hidden'", p.display());
            assert!(powershell(&orden).status().unwrap().success());
        }),
        ("un enlace a otra carpeta", |b| {
            escribe(&b.ruta("fuera/vale.txt"), "no se borra");
            union(&b.cache().join("NSIS/Plugins/enlace"), &b.ruta("fuera"));
        }),
    ];
    for (que, cambio) in cambios {
        let (b, _) = banco();
        ya_estaba(&b);
        cambio(&b);
        b.preparar().bien();
        fijada_en(&b);
        assert_eq!(b.registro("urls").lines().count(), 3, "{que}: se vuelve a bajar");
        if b.ruta("fuera").exists() {
            assert_eq!(fs::read_to_string(b.ruta("fuera/vale.txt")).unwrap(), "no se borra");
        }
        // Y si no hay con que sustituirla, no se queda: el packager usaria la que encontrase.
        let (b, tabla) = banco();
        ya_estaba(&b);
        cambio(&b);
        b.no_sirve(&tabla[APPID_ZIP]);
        sin_rastro(&b, b.preparar(), &tabla[APPID_ZIP].nombre, "no se pudo bajar");
    }
    // La carpeta entera es un enlace: se quita el enlace, no lo que hay al otro lado.
    let (b, _) = banco();
    escribe(&b.ruta("fuera/makensis.exe"), "no se borra");
    fs::create_dir_all(b.cache()).unwrap();
    union(&b.cache().join("NSIS"), &b.ruta("fuera"));
    b.preparar().bien();
    fijada_en(&b);
    assert_eq!(fs::read_to_string(b.ruta("fuera/makensis.exe")).unwrap(), "no se borra");
    // Un enlace a una carpeta con los bytes BUENOS tampoco vale: quien controle el destino los
    // cambia despues. Ni la carpeta entera ni una de dentro.
    for enlace in ["NSIS", "NSIS/Plugins/x86-unicode"] {
        let (b, _) = banco();
        ya_estaba(&b);
        let buena = b.cache().join(enlace);
        let detras = leer_arbol(&buena);
        fs::rename(&buena, b.ruta("fuera")).unwrap();
        union(&buena, &b.ruta("fuera"));
        b.comprobar().mal("no es la fijada");
        b.preparar().bien();
        fijada_en(&b);
        assert_eq!(b.registro("urls").lines().count(), 3, "{enlace}: se vuelve a bajar");
        assert!(leer_arbol(&b.ruta("fuera")) == detras, "{enlace}: lo de detras no se toca");
    }
}

#[test]
fn nsis_tools_no_vuelve_a_bajar_lo_que_ya_es_lo_fijado() {
    let (b, _) = banco();
    b.preparar().bien();
    let _ = fs::remove_file(b.ruta("registro/urls"));
    b.preparar().bien();
    fijada_en(&b);
    assert_eq!(b.registro("urls"), "", "la segunda vez no baja nada");
    // Tampoco si la dejo otro (el packager mismo, con estas versiones).
    let (b, _) = banco();
    ya_estaba(&b);
    b.preparar().bien();
    fijada_en(&b);
    assert_eq!(b.registro("urls"), "", "ya estaba la fijada");
}

// --- `check`, despues de empaquetar ------------------------------------------------------------

#[test]
fn nsis_tools_check_acepta_la_cache_preparada() {
    let (b, _) = banco();
    b.preparar().bien();
    let s = b.comprobar().bien();
    assert!(s.out.contains("herramientas fijadas"), "{}", s.out);
    fijada_en(&b);
}

#[test]
fn nsis_tools_check_rechaza_una_cache_que_no_es_la_que_se_preparo() {
    // El packager bajo algo por su cuenta: junto a `NSIS` (otra herramienta, la carpeta que extrae
    // antes de renombrarla, un oculto) o dentro, cambiando, quitando o anadiendo un archivo.
    for nombre in ["nsis-3.09", "AppImage", ".oculto", "descarga.123"] {
        let (b, _) = banco();
        b.preparar().bien();
        escribe(&b.cache().join(nombre).join("x"), "x");
        b.comprobar().mal(&format!("uso tambien {nombre},"));
    }
    let (b, _) = banco();
    b.preparar().bien();
    escribe(&b.cache().join("suelto.dll"), "x");
    b.comprobar().mal("uso tambien suelto.dll,");
    let dentro: [fn(&Banco); 4] = [
        |b| escribe(&b.cache().join("NSIS/Plugins/x86-unicode/ApplicationID.dll"), "otra"),
        |b| escribe(&b.cache().join("NSIS/Plugins/x86-unicode/otro.dll"), "x"),
        |b| fs::remove_file(b.cache().join("NSIS/Stubs/lzma-x86-unicode")).unwrap(),
        |b| {
            escribe(&b.ruta("fuera/x"), "x");
            union(&b.cache().join("NSIS/Plugins/enlace"), &b.ruta("fuera"));
        },
    ];
    for cambio in dentro {
        let (b, _) = banco();
        b.preparar().bien();
        cambio(&b);
        b.comprobar().mal("no es la fijada");
    }
    let (b, _) = banco();
    b.preparar().bien();
    fs::remove_dir_all(b.cache().join("NSIS")).unwrap();
    b.comprobar().mal("no es la fijada");
    let (b, _) = banco();
    fs::create_dir_all(b.cache()).unwrap();
    b.comprobar().mal("no es la fijada");
    fs::remove_dir_all(b.cache()).unwrap();
    b.comprobar().mal("no existe");
}

#[test]
fn nsis_tools_sin_una_orden_conocida_no_hace_nada() {
    let (b, _) = banco();
    let cache = b.cache().display().to_string();
    for args in [
        format!("-Cache '{cache}'"),
        format!("otra -Cache '{cache}'"),
        format!("prepare de-mas -Cache '{cache}'"),
        format!("check de-mas -Cache '{cache}'"),
    ] {
        b.correr(&args).mal("uso:");
    }
    assert!(!b.cache().exists(), "no se creo la cache");
    assert_eq!(b.registro("urls"), "");
}
