//! Guardia de PORTABILIDAD de los módulos nuevos del cambio `estado-plano-con-capas`
//! (invariante I7 de la spec).
//!
//! `flat_diagnosis`, `flat_layers` y `flat_figure` producen resultados que deben ser
//! iguales bit a bit en la misma máquina y iguales hasta 1e-9 entre Windows, Linux y
//! wasm32. Las funciones trascendentes (`sin`, `cos`, `atan2`, `exp`, `powf`...) las
//! implementa la libm de cada plataforma y NO están garantizadas iguales; `powi` y
//! `mul_add` tampoco (el primero puede cambiar con el optimizador y el segundo con el
//! soporte de FMA). Iterar un `HashMap` da un orden distinto por ejecución. Este test
//! escanea los FUENTES y falla si aparece cualquiera de ellos.
//!
//! Los módulos que aún no existen (`flat_layers`, `flat_figure`) se saltan: la guardia
//! se amplía sola cuando los lotes siguientes los crean.

use std::path::{Path, PathBuf};

/// Funciones prohibidas (como llamada de método o de ruta).
const FORBIDDEN_CALLS: [&str; 13] = [
    "sin", "cos", "tan", "atan", "atan2", "acos", "asin", "exp", "ln", "powf", "powi", "hypot",
    "mul_add",
];

/// Tipos prohibidos: sin iterar un HashMap no hay nada que ordenar; se prohíben enteros.
const FORBIDDEN_TYPES: [&str; 2] = ["HashMap", "HashSet"];

/// Quita comentarios de línea y literales de cadena (los comentarios documentan justo
/// lo prohibido; no deben disparar la guardia).
fn code_only(src: &str) -> String {
    let mut out = String::new();
    for line in src.lines() {
        let mut cleaned = String::new();
        let mut in_str = false;
        let mut prev = '\0';
        for ch in line.chars() {
            if in_str {
                if ch == '"' && prev != '\\' {
                    in_str = false;
                }
            } else if ch == '"' {
                in_str = true;
            } else if ch == '/' && prev == '/' {
                cleaned.pop();
                break;
            } else {
                cleaned.push(ch);
            }
            prev = ch;
        }
        out.push_str(&cleaned);
        out.push('\n');
    }
    out
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Hallazgos prohibidos en un fuente: `.nombre(`, `::nombre(` y los tipos de hash.
fn forbidden_hits(src: &str) -> Vec<String> {
    let code = code_only(src);
    let mut hits = Vec::new();
    for name in FORBIDDEN_CALLS {
        for opener in [".", "::"] {
            let needle = format!("{opener}{name}(");
            if code.contains(&needle) {
                hits.push(needle);
            }
        }
    }
    for ty in FORBIDDEN_TYPES {
        let mut from = 0;
        while let Some(i) = code[from..].find(ty) {
            let start = from + i;
            let end = start + ty.len();
            let before = code[..start].chars().next_back().is_none_or(|c| !is_ident(c));
            let after = code[end..].chars().next().is_none_or(|c| !is_ident(c));
            if before && after {
                hits.push(ty.to_string());
                break;
            }
            from = end;
        }
    }
    hits
}

fn rust_files(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if path.extension().is_some_and(|e| e == "rs") {
            out.push(path.to_path_buf());
        }
    } else if let Ok(rd) = std::fs::read_dir(path) {
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for e in entries {
            rust_files(&e, out);
        }
    }
}

/// Fuentes de los módulos protegidos que existen hoy.
fn protected_sources() -> Vec<PathBuf> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    for module in ["flat_diagnosis", "flat_layers", "flat_figure"] {
        rust_files(&src.join(format!("{module}.rs")), &mut files);
        rust_files(&src.join(module), &mut files);
    }
    files
}

#[test]
fn el_escaner_detecta_lo_prohibido_y_deja_pasar_lo_permitido() {
    // Rojo por mutación: estas entradas DEBEN disparar la guardia...
    assert!(!forbidden_hits("let a = x.powi(2);").is_empty());
    assert!(!forbidden_hits("let a = f64::atan2(y, x);").is_empty());
    assert!(!forbidden_hits("let a = y.atan2(x);").is_empty());
    assert!(!forbidden_hits("let t = a.mul_add(b, c);").is_empty());
    assert!(!forbidden_hits("let t = (a * b).sin();").is_empty());
    assert!(!forbidden_hits("use std::collections::HashMap;").is_empty());
    assert!(!forbidden_hits("let s: HashSet<u32> = HashSet::new();").is_empty());
    // ...y estas NO: comentarios, cadenas y parientes inofensivos.
    assert!(forbidden_hits("// usa x.powi(2) y atan2 en el texto\nlet a = x * x;").is_empty());
    assert!(forbidden_hits("let m = \"HashMap y .exp(\";").is_empty());
    assert!(forbidden_hits("let r = x.sqrt() + y.abs() + z.min(1.0);").is_empty());
    assert!(forbidden_hits("let n = BTreeMap::new(); let c = cosine_like(1.0);").is_empty());
    assert!(forbidden_hits("let t = x.sinh_like();").is_empty());
}

#[test]
fn los_modulos_protegidos_no_usan_funciones_prohibidas() {
    let files = protected_sources();
    assert!(
        files.iter().any(|f| f.ends_with("flat_diagnosis.rs")),
        "la guardia debe cubrir flat_diagnosis.rs: {files:?}"
    );
    for name in ["zfield.rs", "triangulate.rs", "thickness.rs", "verify.rs", "job.rs"] {
        assert!(
            files.iter().any(|f| f.ends_with(name) && f.to_string_lossy().contains("flat_figure")),
            "la guardia debe cubrir flat_figure/{name}: {files:?}"
        );
    }
    let mut failures = Vec::new();
    for f in &files {
        let src = std::fs::read_to_string(f).expect("lee el fuente");
        let hits = forbidden_hits(&src);
        if !hits.is_empty() {
            failures.push(format!("{}: {hits:?}", f.display()));
        }
    }
    assert!(failures.is_empty(), "funciones prohibidas (I7):\n{}", failures.join("\n"));
}

// ---------------------------------------------------------------------------
// Atribución MIT del código portado de Flat-Folder (lote F1-A, tarea 1A.1).
// ---------------------------------------------------------------------------

/// Commit de Flat-Folder del que se porta (`THIRD_PARTY_NOTICES.md`).
const FLAT_FOLDER_COMMIT: &str = "d50004815fb738d009e5b87b2307fbaefa717ef0";

/// ¿Lleva el fuente la cabecera MIT completa de Flat-Folder? Exige el copyright, el
/// commit de origen y el texto de la licencia (no basta con nombrarla).
fn has_mit_header(src: &str) -> bool {
    let head: String = src.lines().take(45).collect::<Vec<_>>().join("\n");
    head.contains("Copyright (c) 2022 Jason S. Ku")
        && head.contains(FLAT_FOLDER_COMMIT)
        && head.contains("Permission is hereby granted, free of charge")
        && head.contains("THE SOFTWARE IS PROVIDED \"AS IS\"")
        && head.contains("THIRD_PARTY_NOTICES.md")
}

#[test]
fn el_detector_de_cabecera_mit_distingue_la_presente_de_la_ausente() {
    // Rojo por mutación: sin cabecera, con la cabecera recortada o sin el commit, NO pasa.
    assert!(!has_mit_header("//! solo un comentario\nfn main() {}"));
    assert!(!has_mit_header("// Copyright (c) 2022 Jason S. Ku\n// MIT\n"));
    let sin_commit = "// Copyright (c) 2022 Jason S. Ku\n// Permission is hereby granted, free of charge\n// THE SOFTWARE IS PROVIDED \"AS IS\"\n// THIRD_PARTY_NOTICES.md\n";
    assert!(!has_mit_header(sin_commit));
    let completa = format!("// Copyright (c) 2022 Jason S. Ku\n// commit {FLAT_FOLDER_COMMIT}\n// Permission is hereby granted, free of charge\n// THE SOFTWARE IS PROVIDED \"AS IS\"\n// THIRD_PARTY_NOTICES.md\n");
    assert!(has_mit_header(&completa));
}

#[test]
fn todo_archivo_de_flat_layers_lleva_la_cabecera_mit() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("flat_layers");
    let mut files = Vec::new();
    rust_files(&dir, &mut files);
    // El esqueleto de 1A.1: mod, math, overlay, sweep_status, variables, constraints,
    // solver, state.
    assert!(files.len() >= 8, "faltan archivos de flat_layers: {files:?}");
    let mut missing = Vec::new();
    for f in &files {
        let src = std::fs::read_to_string(f).expect("lee el fuente");
        if !has_mit_header(&src) {
            missing.push(f.display().to_string());
        }
    }
    assert!(missing.is_empty(), "sin cabecera MIT de Flat-Folder:\n{}", missing.join("\n"));
}

#[test]
fn los_avisos_de_terceros_citan_flat_folder() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("THIRD_PARTY_NOTICES.md");
    let text = std::fs::read_to_string(&root).expect("THIRD_PARTY_NOTICES.md en la raíz");
    assert!(text.contains("Flat-Folder"));
    assert!(text.contains("Copyright (c) 2022 Jason S. Ku"));
    assert!(text.contains(FLAT_FOLDER_COMMIT));
    assert!(text.contains("Permission is hereby granted, free of charge"));
}
