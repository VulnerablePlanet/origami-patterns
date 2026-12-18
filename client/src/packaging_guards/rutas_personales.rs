//! Guarda: el repositorio es PUBLICO y ningun archivo de texto nombra la carpeta personal de
//! nadie (`C:\Users\<nombre>\...`). Los corpus locales se indican con variables de entorno
//! (`ORIGAMI_FOLD_DIR`, `ORIGAMI_IMG_DIR`, `ORIGAMI_OBJ_DIR`, `CRANE_FOLD`), sin valor por defecto
//! que apunte a un equipo.

use super::repo_root;
use std::fs;
use std::path::{Path, PathBuf};

/// Nombres de usuario inventados que usan los datos de prueba.
const INVENTADOS: [&str; 3] = ["a", "ana", "yo"];
const EXTENSIONES: [&str; 13] =
    ["rs", "md", "toml", "yml", "yaml", "json", "py", "sh", "ps1", "html", "js", "nsi", "txt"];
/// Carpetas generadas. Las que empiezan por punto tambien se saltan, salvo `.github`.
const GENERADAS: [&str; 3] = ["target", "node_modules", "dist"];

/// El usuario de la primera ruta `X:\Users\<usuario>` real de `line`, con `\`, `\\` o `/`.
fn usuario_en(line: &str) -> Option<String> {
    let es_barra = |c: char| c == '\\' || c == '/';
    for (i, _) in line.match_indices("Users") {
        let antes = line[..i].trim_end_matches(es_barra);
        let con_unidad = antes.len() < i && antes.ends_with(':');
        let resto = &line[i + "Users".len()..];
        let nombre = resto.trim_start_matches(es_barra);
        if !con_unidad || nombre.len() == resto.len() {
            continue;
        }
        let nombre: String = nombre
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .collect();
        let puntos = nombre.chars().all(|c| c == '.');
        if !puntos && !INVENTADOS.contains(&nombre.as_str()) {
            return Some(nombre);
        }
    }
    None
}

fn textos(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            let oculta = name.starts_with('.') && name != ".github";
            if !oculta && !GENERADAS.contains(&name.as_str()) {
                textos(&path, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| EXTENSIONES.contains(&e))
        {
            out.push(path);
        }
    }
}

#[test]
fn el_detector_distingue_rutas_reales_de_inventadas() {
    let unidad = "C:";
    for barra in ["\\", "\\\\", "/"] {
        let ruta = |quien: &str| format!("x {unidad}{barra}Users{barra}{quien}{barra}Documents");
        assert_eq!(usuario_en(&ruta("pepa")).as_deref(), Some("pepa"), "{barra}");
        assert_eq!(usuario_en(&ruta("ana")), None, "inventado, {barra}");
        assert_eq!(usuario_en(&ruta("...")), None, "elidido, {barra}");
        assert_eq!(usuario_en(&ruta("<usuario>")), None, "marcador, {barra}");
    }
    assert_eq!(usuario_en("https://example.org/Users/pepa"), None, "no es una ruta de Windows");
}

#[test]
fn ningun_archivo_nombra_una_carpeta_personal() {
    let root = repo_root();
    let mut files = Vec::new();
    textos(&root, &mut files);
    assert!(files.len() > 200, "el recorrido no ve el repositorio: {} archivos", files.len());
    let mut malos = Vec::new();
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else { continue };
        for (n, line) in text.lines().enumerate() {
            if usuario_en(line).is_some() {
                let rel = path.strip_prefix(&root).unwrap().display().to_string();
                malos.push(format!("{rel}:{}", n + 1));
            }
        }
    }
    assert!(malos.is_empty(), "rutas personales en:\n{}", malos.join("\n"));
}
