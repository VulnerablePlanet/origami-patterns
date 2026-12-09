//! Guardia de los textos que ve el usuario: un literal con una racha de espacios en medio es un
//! salto de linea mal cortado (el `\` de continuacion se perdio y la sangria quedo DENTRO de la
//! frase: «hasta que              aceptes»). Se lee el codigo fuente del cliente.

use std::fs;
use std::path::{Path, PathBuf};

/// Los ficheros que alinean columnas A PROPOSITO (la ayuda en monoespaciada, los volcados de
/// medicion): sus rachas de espacios son tablas, no saltos de linea.
const COLUMNS_ON_PURPOSE: [&str; 3] = ["ui_panel.rs", "text_guards.rs", "packaging_guards"];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Las rachas de 2+ espacios entre dos caracteres que no son espacio DENTRO de un literal de una
/// sola linea. Una racha tras un `\n` o `\t` escrito en el literal es sangria buscada.
fn gaps(line: &str) -> Vec<String> {
    let line = line.replace("\\\"", "");
    if !line.matches('"').count().is_multiple_of(2) {
        return Vec::new(); // un literal que sigue en otra linea
    }
    line.split('"')
        .enumerate()
        .filter(|(i, _)| i % 2 == 1)
        .filter_map(|(_, lit)| {
            let chars: Vec<char> = lit.chars().collect();
            (1..chars.len().saturating_sub(1)).find_map(|i| {
                // Una racha SEGUIDA de texto: el relleno del final (un nombre con espacios, una
                // columna) no parte ninguna frase.
                let run = chars[i] == ' '
                    && chars[i + 1] == ' '
                    && chars[i - 1] != ' '
                    && chars[i..].iter().any(|c| *c != ' ')
                    && !(i >= 2 && chars[i - 2] == '\\' && matches!(chars[i - 1], 'n' | 't'));
                run.then(|| lit.to_string())
            })
        })
        .collect()
}

/// GARANTIZA: ningun literal del cliente lleva una racha de espacios en medio de una frase (los
/// de columnas alineadas y los volcados con `println!` quedan fuera).
#[test]
fn ningun_texto_del_cliente_tiene_un_hueco_de_espacios_por_un_salto_de_linea_mal_cortado() {
    let mut files = Vec::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let mut found = Vec::new();
    for file in files {
        let name = file.to_string_lossy().replace('\\', "/");
        if COLUMNS_ON_PURPOSE.iter().any(|c| name.contains(c)) {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        for (n, line) in text.lines().enumerate() {
            let dump = line.contains("println!")
                || line.contains("{:>")
                || line.contains("{:<")
                || line.contains("{:8");
            if dump {
                continue;
            }
            for lit in gaps(line) {
                found.push(format!("{name}:{}: {lit}", n + 1));
            }
        }
    }
    assert!(found.is_empty(), "huecos de espacios en textos:\n{}", found.join("\n"));
}

/// GARANTIZA que la deteccion distingue un hueco de una sangria buscada.
#[test]
fn la_deteccion_ve_el_hueco_y_respeta_la_sangria_buscada() {
    assert_eq!(gaps(r#"let a = "hasta que              aceptes";"#).len(), 1);
    assert!(gaps(r#"let a = "hasta que aceptes";"#).is_empty());
    assert!(gaps(r#"let a = "{}pub fn f() {{\n    Vec::new()\n}}";"#).is_empty());
    assert!(gaps(r#"let a = "  sangria al principio";"#).is_empty());
}
