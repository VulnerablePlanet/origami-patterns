//! Integración XDG de Linux (change `instalador-escritorio`, lote 3): cuando la
//! aplicación corre como AppImage registra su `.desktop` y sus tipos MIME en
//! `~/.local/share`, para que «Abrir con» y el doble clic en `.origami` funcionen.
//!
//! La lógica (citar `Exec`, generar el `.desktop`, decidir qué escribir) es PURA y se
//! prueba en cualquier plataforma; la E/S real vive en [`register_appimage_from_env`],
//! solo Linux, y NUNCA hace fallar el arranque.
//!
//! Reglas de diseño: solo `.origami` es tipo propio de la aplicación; `.cp`/`.fold`/
//! `.svg`/`.pdf` figuran en `MimeType` como candidatos de «Abrir con», jamás como
//! predeterminados: este módulo no toca la configuración de aplicaciones por defecto
//! del usuario ni invoca herramientas que la cambien.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Definición de los tipos MIME propios. Fuente ÚNICA: el mismo archivo lo instala el
/// `.deb` (`deb.files`).
pub const MIME_XML: &str = include_str!("../../packaging/linux/origami-patterns.xml");

/// Tipos que declara el `.desktop` (los tres primeros los define [`MIME_XML`]; PDF y SVG
/// existen ya en el sistema). Debe coincidir con `packaging/linux/origami-patterns.desktop`.
pub const MIME_TYPES: &[&str] = &[
    "application/x-origami",
    "application/x-origami-cp",
    "application/x-fold",
    "image/svg+xml",
    "application/pdf",
];

/// El icono (PNG 256x256) que el AppImage instala en el tema `hicolor` del usuario.
pub const ICON_PNG: &[u8] = include_bytes!("../../packaging/icons/icon.png");

/// Nombre del icono en el tema `hicolor` (sin extension): el mismo que cita `Icon=`.
const ICON_NAME: &str = "origami-patterns";
const ICON_FILE: &str = "icons/hicolor/256x256/apps/origami-patterns.png";
const DESKTOP_FILE: &str = "applications/origami-patterns.desktop";
const XML_FILE: &str = "mime/packages/origami-patterns.xml";

/// Un archivo que hay que escribir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileWrite {
    pub path: PathBuf,
    /// Bytes: el `.desktop` y el XML son texto, el icono es un PNG.
    pub contents: Vec<u8>,
}

/// Caracteres que obligan a citar un argumento de `Exec` (Desktop Entry Specification,
/// «The Exec key»).
const EXEC_RESERVED: &[char] = &[
    ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')',
    '`',
];

/// Cita un argumento para el valor de `Exec` de un `.desktop`.
///
/// Spec: un argumento con caracteres reservados se encierra entre comillas dobles y,
/// dentro, `"`, `` ` ``, `$` y `\` llevan una barra delante. Como el valor es además una
/// cadena `string`, cuyo escape se aplica ANTES, cada barra se duplica (una barra literal
/// ocupa cuatro en el archivo, `$` se escribe `\\$`). Un `%` literal es `%%`.
pub fn quote_exec_arg(arg: &str) -> String {
    let percent_escaped = arg.replace('%', "%%");
    if !arg.chars().any(|c| EXEC_RESERVED.contains(&c)) {
        return percent_escaped;
    }
    let mut out = String::with_capacity(percent_escaped.len() + 2);
    out.push('"');
    for c in percent_escaped.chars() {
        match c {
            '"' | '`' | '$' => {
                // Citado (`\c`) y, encima, el escape de cadenas duplica esa barra.
                out.push_str("\\\\");
                out.push(c);
            }
            // La barra citada (`\`) duplicada por el escape de cadenas: cuatro.
            '\\' => out.push_str(r"\\\\"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// El contenido del `.desktop` para un `Exec` YA citado.
pub fn desktop_entry(exec_quoted: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Origami Patterns\n\
         Comment=Editor de patrones de origami\n\
         Exec={exec_quoted} %F\n\
         Icon={ICON_NAME}\n\
         Terminal=false\n\
         Categories=Graphics;\n\
         MimeType={};\n",
        MIME_TYPES.join(";")
    )
}

/// La ruta del AppImage según `$APPIMAGE`: ausente o vacía = no es un AppImage.
pub fn appimage_from_env(var: Option<OsString>) -> Option<PathBuf> {
    var.filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Qué escribir para dejar registrado el AppImage. Vacío si no hay AppImage, si su ruta
/// no sirve para un `.desktop` (no UTF-8, saltos de línea) o si todo está ya al día
/// (idempotente). `existing` lee el contenido actual de un archivo, si lo hay.
pub fn plan_registration(
    appimage: Option<&Path>,
    data_home: &Path,
    existing: &dyn Fn(&Path) -> Option<Vec<u8>>,
) -> Vec<FileWrite> {
    let Some(appimage) = appimage.filter(|p| !p.as_os_str().is_empty()) else {
        return Vec::new();
    };
    let Some(text) = appimage.to_str() else { return Vec::new() };
    if text.chars().any(char::is_control) {
        return Vec::new();
    }
    let wanted = [
        (data_home.join(DESKTOP_FILE), desktop_entry(&quote_exec_arg(text)).into_bytes()),
        (data_home.join(XML_FILE), MIME_XML.as_bytes().to_vec()),
        (data_home.join(ICON_FILE), ICON_PNG.to_vec()),
    ];
    wanted
        .into_iter()
        .filter(|(path, contents)| existing(path).as_deref() != Some(contents.as_slice()))
        .map(|(path, contents)| FileWrite { path, contents })
        .collect()
}

/// Escribe el plan de registro de `appimage` bajo `data_home`. Portable (solo `std::fs`) para
/// poder probarla con un directorio temporal; no refresca cachés. Devuelve cuántos archivos
/// escribió.
pub fn register_appimage(appimage: Option<&Path>, data_home: &Path) -> Result<usize, String> {
    let plan = plan_registration(appimage, data_home, &|p| std::fs::read(p).ok());
    for write in &plan {
        write_atomic(write).map_err(|e| format!("{}: {e}", write.path.display()))?;
    }
    Ok(plan.len())
}

/// Qué herramientas de refresco de cachés del escritorio lanzar y sobre qué directorio.
pub fn refresh_commands(data_home: &Path) -> Vec<(&'static str, PathBuf)> {
    vec![
        ("update-mime-database", data_home.join("mime")),
        ("update-desktop-database", data_home.join("applications")),
    ]
}

/// Registra el AppImage actual (si `$APPIMAGE` lo indica) en `~/.local/share`. Devuelve
/// el motivo del fallo para que quien llama lo registre: NUNCA debe impedir el arranque.
#[cfg(target_os = "linux")]
pub fn register_appimage_from_env() -> Result<usize, String> {
    let appimage = appimage_from_env(std::env::var_os("APPIMAGE"));
    let Some(data_home) = dirs::data_dir() else {
        return Err("no se pudo resolver la carpeta de datos del usuario".to_string());
    };
    let written = register_appimage(appimage.as_deref(), &data_home)?;
    if written > 0 {
        spawn_refresh(&data_home);
    }
    Ok(written)
}

/// Lanza el refresco de cachés en su propio hilo: `update-*-database` puede tardar y no debe
/// retrasar la ventana. Si las herramientas no existen o fallan, no importa (el siguiente
/// inicio de sesión o el propio escritorio lo resolverá); si ni el hilo se puede crear,
/// tampoco: se ignora.
#[cfg(target_os = "linux")]
fn spawn_refresh(data_home: &Path) {
    let commands = refresh_commands(data_home);
    let _ = std::thread::Builder::new().name("xdg-refresh".into()).spawn(move || {
        for (tool, dir) in commands {
            refresh_database(tool, &dir);
        }
    });
}

/// Escribe en un archivo temporal del mismo directorio y lo renombra encima.
fn write_atomic(write: &FileWrite) -> std::io::Result<()> {
    let parent = write.path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut tmp = write.path.clone().into_os_string();
    tmp.push(format!(".tmp-{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, &write.contents)?;
    std::fs::rename(&tmp, &write.path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(target_os = "linux")]
fn refresh_database(tool: &str, dir: &Path) {
    use std::process::{Command, Stdio};
    let _ = Command::new(tool)
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// Decodifica un valor de `Exec` ENTRECOMILLADO como lo haria un lector de la spec
    /// Desktop Entry: primero el escape de cadenas (`\\` -> `\`), despues el citado
    /// (`\"`, `` \` ``, `\$`, `\\` dentro de comillas) y `%%` -> `%`. Devuelve los
    /// argumentos separados por espacios fuera de comillas.
    fn decode_exec(value: &str) -> Vec<String> {
        let mut unescaped = String::new();
        let mut it = value.chars().peekable();
        while let Some(c) = it.next() {
            if c == '\\' && it.peek() == Some(&'\\') {
                it.next();
            }
            unescaped.push(c);
        }
        let (mut args, mut cur, mut in_q, mut started) = (Vec::new(), String::new(), false, false);
        let mut it = unescaped.chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '"' => {
                    in_q = !in_q;
                    started = true;
                }
                '\\' if in_q => {
                    let n = it.next().expect("barra final");
                    assert!("\"`$\\".contains(n), "escape no permitido: \\{n}");
                    cur.push(n);
                }
                '%' if it.peek() == Some(&'%') => {
                    it.next();
                    cur.push('%');
                    started = true;
                }
                ' ' if !in_q => {
                    if started {
                        args.push(std::mem::take(&mut cur));
                        started = false;
                    }
                }
                _ => {
                    cur.push(c);
                    started = true;
                }
            }
        }
        assert!(!in_q, "comillas sin cerrar");
        if started {
            args.push(cur);
        }
        args
    }

    #[test]
    fn una_ruta_sin_caracteres_reservados_no_se_cita() {
        assert_eq!(quote_exec_arg("/home/u/o.AppImage"), "/home/u/o.AppImage");
    }

    #[test]
    fn una_ruta_con_espacios_es_un_unico_argumento() {
        let q = quote_exec_arg("/home/u/My Apps/o.AppImage");
        assert_eq!(q, "\"/home/u/My Apps/o.AppImage\"");
        assert_eq!(decode_exec(&q), vec!["/home/u/My Apps/o.AppImage"]);
    }

    #[test]
    fn comilla_acento_grave_dolar_y_barra_se_escapan_dos_veces() {
        // Spec: el citado antepone `\` y el escape de cadenas lo duplica antes.
        assert_eq!(quote_exec_arg("a\"b"), "\"a\\\\\"b\"");
        assert_eq!(quote_exec_arg("a`b"), "\"a\\\\`b\"");
        assert_eq!(quote_exec_arg("a$b"), "\"a\\\\$b\"");
        // Una barra literal exige CUATRO barras en el archivo (texto literal de la spec).
        assert_eq!(quote_exec_arg("a\\b"), "\"a\\\\\\\\b\"");
    }

    #[test]
    fn el_porcentaje_sale_como_doble_porcentaje() {
        assert_eq!(quote_exec_arg("50%"), "50%%");
        let q = quote_exec_arg("/h/100% listo/o.AppImage");
        assert_eq!(q, "\"/h/100%% listo/o.AppImage\"");
        assert_eq!(decode_exec(&q), vec!["/h/100% listo/o.AppImage"]);
    }

    #[test]
    fn el_citado_se_deshace_en_un_unico_argumento_para_rutas_dificiles() {
        for ruta in [
            "/a b/c",
            "/a\"b",
            "/a`b`c",
            "/a$HOME/b",
            "/a\\b c",
            "/tmp/'x'&(y);z|w#~*?<>",
            "/\\\"$`% todo junto",
            "/a\tb",
        ] {
            let q = quote_exec_arg(ruta);
            assert_eq!(decode_exec(&q), vec![ruta.to_string()], "ruta {ruta:?} -> {q}");
        }
    }

    fn appimage() -> PathBuf {
        PathBuf::from("/home/u/Apps/Origami Patterns.AppImage")
    }

    fn data_home() -> PathBuf {
        PathBuf::from("/home/u/.local/share")
    }

    fn sin_nada(_: &Path) -> Option<Vec<u8>> {
        None
    }

    /// El contenido de un archivo del plan, como texto.
    fn texto(w: &FileWrite) -> String {
        String::from_utf8(w.contents.clone()).expect("texto UTF-8")
    }

    #[test]
    fn primera_ejecucion_escribe_desktop_y_xml() {
        let plan = plan_registration(Some(&appimage()), &data_home(), &sin_nada);
        assert_eq!(plan.len(), 3, "desktop, xml e icono: {plan:?}");
        let desktop = plan.iter().find(|w| w.path.ends_with("origami-patterns.desktop")).unwrap();
        let xml = plan.iter().find(|w| w.path.ends_with("origami-patterns.xml")).unwrap();
        assert_eq!(desktop.path, data_home().join("applications/origami-patterns.desktop"));
        assert_eq!(xml.path, data_home().join("mime/packages/origami-patterns.xml"));
        assert_eq!(xml.contents, MIME_XML.as_bytes());
        assert!(
            texto(desktop).contains("Exec=\"/home/u/Apps/Origami Patterns.AppImage\" %F"),
            "{}",
            texto(desktop)
        );
    }

    fn lo_ya_escrito(plan: &[FileWrite]) -> impl Fn(&Path) -> Option<Vec<u8>> + '_ {
        move |p| plan.iter().find(|w| w.path == p).map(|w| w.contents.clone())
    }

    #[test]
    fn con_todo_al_dia_el_plan_esta_vacio() {
        let primero = plan_registration(Some(&appimage()), &data_home(), &sin_nada);
        let otra_vez = plan_registration(Some(&appimage()), &data_home(), &lo_ya_escrito(&primero));
        assert!(otra_vez.is_empty(), "no es idempotente: {otra_vez:?}");
    }

    #[test]
    fn un_appimage_movido_reescribe_solo_el_desktop() {
        let primero = plan_registration(Some(&appimage()), &data_home(), &sin_nada);
        let nueva = PathBuf::from("/opt/otra/Origami.AppImage");
        let plan = plan_registration(Some(&nueva), &data_home(), &lo_ya_escrito(&primero));
        assert_eq!(plan.len(), 1, "{plan:?}");
        assert!(plan[0].path.ends_with("origami-patterns.desktop"));
        assert!(texto(&plan[0]).contains("Exec=/opt/otra/Origami.AppImage %F"));
    }

    #[test]
    fn un_xml_desactualizado_se_reescribe_solo_el_xml() {
        let primero = plan_registration(Some(&appimage()), &data_home(), &sin_nada);
        let existente = |p: &Path| {
            if p.ends_with("origami-patterns.xml") {
                Some(b"viejo".to_vec())
            } else {
                lo_ya_escrito(&primero)(p)
            }
        };
        let plan = plan_registration(Some(&appimage()), &data_home(), &existente);
        assert_eq!(plan.len(), 1, "{plan:?}");
        assert!(plan[0].path.ends_with("origami-patterns.xml"));
    }

    #[test]
    fn sin_appimage_o_con_ruta_inutilizable_no_se_registra_nada() {
        assert!(plan_registration(None, &data_home(), &sin_nada).is_empty());
        assert!(plan_registration(Some(Path::new("")), &data_home(), &sin_nada).is_empty());
        let con_salto = Path::new("/home/u/a\nb.AppImage");
        assert!(plan_registration(Some(con_salto), &data_home(), &sin_nada).is_empty());
    }

    #[test]
    fn appimage_del_entorno_vacio_o_ausente_es_none() {
        use std::ffi::OsString;
        assert_eq!(appimage_from_env(None), None);
        assert_eq!(appimage_from_env(Some(OsString::new())), None);
        assert_eq!(
            appimage_from_env(Some(OsString::from("/x/o.AppImage"))),
            Some(PathBuf::from("/x/o.AppImage"))
        );
    }

    // --- Icono del .desktop del AppImage ---------------------------------------------

    #[test]
    fn el_desktop_del_appimage_declara_un_icono_que_el_plan_instala() {
        let plan = plan_registration(Some(&appimage()), &data_home(), &sin_nada);
        let desktop = plan.iter().find(|w| w.path.ends_with("origami-patterns.desktop")).unwrap();
        assert!(texto(desktop).contains("\nIcon=origami-patterns\n"), "{}", texto(desktop));
        let icono = plan
            .iter()
            .find(|w| w.path == data_home().join("icons/hicolor/256x256/apps/origami-patterns.png"))
            .expect("el plan escribe el PNG en hicolor/256x256/apps");
        assert_eq!(&icono.contents[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(icono.contents, ICON_PNG);
    }

    #[test]
    fn el_icono_instalado_es_el_de_packaging() {
        let en_disco = std::fs::read(repo_root().join("packaging/icons/icon.png")).unwrap();
        assert_eq!(ICON_PNG, en_disco.as_slice());
    }

    // --- E/S real del adaptador (directorio temporal, sin tocar el entorno) -----------

    #[test]
    fn registrar_escribe_los_archivos_y_la_segunda_vez_no_hace_nada() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("Mis Apps").join("Origami.AppImage");
        let home = tmp.path().join("share");
        let escritos = register_appimage(Some(&app), &home).unwrap();
        assert_eq!(escritos, 3);
        let desktop = std::fs::read_to_string(home.join("applications/origami-patterns.desktop"))
            .expect("desktop escrito");
        assert!(desktop.contains("Exec=\""), "ruta con espacio entrecomillada: {desktop}");
        assert_eq!(
            std::fs::read_to_string(home.join("mime/packages/origami-patterns.xml")).unwrap(),
            MIME_XML
        );
        assert_eq!(
            std::fs::read(home.join("icons/hicolor/256x256/apps/origami-patterns.png")).unwrap(),
            ICON_PNG
        );
        // Escritura atomica: no queda ningun temporal.
        let mut todos = Vec::new();
        archivos(&home, &mut todos);
        assert!(todos.iter().all(|p| !p.to_string_lossy().contains(".tmp-")), "{todos:?}");
        // Idempotente.
        assert_eq!(register_appimage(Some(&app), &home).unwrap(), 0);
    }

    #[test]
    fn registrar_con_el_appimage_movido_reescribe_solo_el_desktop() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("share");
        register_appimage(Some(Path::new("/a/o.AppImage")), &home).unwrap();
        let n = register_appimage(Some(Path::new("/b/o.AppImage")), &home).unwrap();
        assert_eq!(n, 1);
        let desktop = std::fs::read_to_string(home.join("applications/origami-patterns.desktop"));
        assert!(desktop.unwrap().contains("Exec=/b/o.AppImage %F"));
    }

    #[test]
    fn registrar_sin_appimage_no_crea_nada() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("share");
        assert_eq!(register_appimage(None, &home).unwrap(), 0);
        assert!(!home.exists());
    }

    #[test]
    fn registrar_en_un_destino_imposible_devuelve_error_y_no_panica() {
        let tmp = tempfile::tempdir().unwrap();
        // `share` es un ARCHIVO: no se puede crear `share/applications`.
        let home = tmp.path().join("share");
        std::fs::write(&home, b"no soy una carpeta").unwrap();
        let r = register_appimage(Some(Path::new("/a/o.AppImage")), &home);
        assert!(r.is_err(), "{r:?}");
    }

    fn archivos(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                archivos(&p, out);
            } else {
                out.push(p);
            }
        }
    }

    // --- Refresco de cachés fuera del hilo principal -----------------------------------

    #[test]
    fn el_refresco_de_caches_son_las_dos_herramientas_sobre_sus_carpetas() {
        assert_eq!(
            refresh_commands(&data_home()),
            vec![
                ("update-mime-database", data_home().join("mime")),
                ("update-desktop-database", data_home().join("applications")),
            ]
        );
    }

    #[test]
    fn el_refresco_de_caches_se_lanza_en_un_hilo() {
        // Guarda sobre el texto: `update-*-database` puede tardar y NO debe bloquear el arranque.
        let fuente = include_str!("linux_integration.rs");
        let produccion = fuente.split("#[cfg(test)]").next().unwrap();
        assert!(produccion.contains("thread::Builder"), "el refresco corre en su propio hilo");
        assert!(produccion.contains("fn spawn_refresh"), "la decision y el hilo van separados");
    }

    // --- Guardas [G] -------------------------------------------------------------------

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
    }

    fn xml_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            let name = e.file_name();
            if p.is_dir() && name != "target" && name != ".git" && name != "node_modules" {
                xml_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "xml") {
                out.push(p);
            }
        }
    }

    #[test]
    fn hay_un_unico_xml_mime_y_es_el_que_incluye_el_cliente() {
        let mut xmls = Vec::new();
        xml_files(&repo_root(), &mut xmls);
        let mime: Vec<_> = xmls
            .iter()
            .filter(|p| std::fs::read_to_string(p).is_ok_and(|s| s.contains("<mime-info")))
            .collect();
        assert_eq!(mime.len(), 1, "debe haber UNA definicion MIME: {mime:?}");
        assert!(mime[0].ends_with("packaging/linux/origami-patterns.xml"), "{mime:?}");
        let en_disco = std::fs::read_to_string(mime[0]).unwrap().replace("\r\n", "\n");
        assert_eq!(MIME_XML.replace("\r\n", "\n"), en_disco);
        for glob in ["*.origami", "*.cp", "*.fold"] {
            assert!(MIME_XML.contains(&format!("<glob pattern=\"{glob}\"/>")), "falta {glob}");
        }
    }

    fn mime_line(text: &str) -> Vec<String> {
        let line = text.lines().find(|l| l.starts_with("MimeType=")).expect("MimeType=");
        line["MimeType=".len()..].split(';').filter(|s| !s.is_empty()).map(str::to_string).collect()
    }

    #[test]
    fn el_desktop_del_deb_y_el_del_appimage_listan_los_mismos_tipos() {
        let plantilla =
            std::fs::read_to_string(repo_root().join("packaging/linux/origami-patterns.desktop"))
                .unwrap();
        let esperados: Vec<String> = MIME_TYPES.iter().map(|s| s.to_string()).collect();
        assert_eq!(mime_line(&plantilla), esperados, "plantilla del .deb");
        assert_eq!(mime_line(&desktop_entry("/x/o.AppImage")), esperados, "desktop_entry");
        assert!(MIME_TYPES.contains(&"application/x-origami"));
    }

    #[test]
    fn nunca_se_escribe_en_mimeapps_list() {
        let fuente = include_str!("linux_integration.rs");
        let produccion = fuente.split("#[cfg(test)]").next().unwrap();
        for prohibido in ["mimeapps", "xdg-mime"] {
            assert!(!produccion.contains(prohibido), "el codigo de produccion toca {prohibido}");
        }
        let plan = plan_registration(Some(&appimage()), &data_home(), &sin_nada);
        assert!(plan.iter().all(|w| !w.path.to_string_lossy().contains("mimeapps")));
    }
}
