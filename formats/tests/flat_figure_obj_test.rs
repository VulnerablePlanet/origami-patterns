//! Exporta la figura final a OBJ para VERLA en cualquier visor 3D (Blender, MeshLab, el
//! visor 3D de Windows): cambio `estado-plano-con-capas`, F2-B.
//!
//! Es un test `#[ignore]` de uso LOCAL: lee los FOLD del usuario de `ORIGAMI_FOLD_DIR` (por
//! defecto `...\Pictures\origami\fold-255c3e0`) y escribe en `ORIGAMI_OBJ_DIR` (por defecto
//! `...\Pictures\origami\figuras`), FUERA del repositorio. Los OBJ del usuario no entran al
//! repo (decisión #2347-1); el test se niega a escribir dentro del árbol del repositorio.
//!
//! # Qué archivos salen (por patrón: `bookman`, `genericman16`, `waterbomb5`)
//!
//! * `<patron>.obj`: las coordenadas TAL CUAL: `x, y` son las del estado plano plegado (el papel
//!   mide lo que mide el patrón) y `z = k · grosor` con el grosor REAL del contacto
//!   (`paper_thickness`: 1e-3 de la barra media). Es la figura verdadera; sobre un papel de
//!   ~484 de lado las capas están a décimas de unidad y a simple vista parece plana.
//! * `<patron>_z20.obj`: lo mismo con la `z` EXAGERADA ×20, solo para que las capas se vean a
//!   simple vista. NO es la figura: es la figura con el eje vertical estirado 20 veces.
//!
//! Formato: `v x y z` por nodo de la figura y `f a b c` (índices desde 1, antihorarios en el
//! plano, sin texturas ni normales) por triángulo; una línea `o` con el nombre. No lleva `.mtl`.
//!
//! Cómo ejecutarlo:
//! `cargo test -p formats --profile ci -j 2 --test flat_figure_obj_test -- --ignored --nocapture`

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_figure::{build_flat_figure, paper_thickness, FlatFigure};
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const DEFAULT_FOLD_DIR: &str = r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0";
const DEFAULT_OBJ_DIR: &str = r"C:\Users\sergi\OneDrive\Pictures\origami\figuras";
/// Exageración vertical de la variante `_z20`.
const Z_EXAGGERATION: f64 = 20.0;

/// El texto OBJ de la figura, con la `z` multiplicada por `z_scale`.
fn obj_text(name: &str, fig: &FlatFigure, z_scale: f64) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# figura final de {name}; z multiplicada por {z_scale}");
    let _ = writeln!(out, "o {name}");
    for p in fig.positions_3d() {
        let _ = writeln!(out, "v {} {} {}", p.x, p.y, p.z * z_scale);
    }
    for t in &fig.triangles {
        let _ = writeln!(out, "f {} {} {}", t.nodes[0] + 1, t.nodes[1] + 1, t.nodes[2] + 1);
    }
    out
}

fn figure(cp: &CreasePattern) -> Result<FlatFigure, String> {
    let solved = match solve_flat_layers(cp, &LayerParams::default()) {
        Ok(FlatLayers::Solved(s)) => s,
        Ok(other) => return Err(format!("sin capas: {other:?}").chars().take(100).collect()),
        Err(e) => return Err(format!("{e:?}").chars().take(100).collect()),
    };
    build_flat_figure(solved.input(), solved.graph(), &solved.state, paper_thickness(cp))
        .map_err(|e| format!("sin figura: {e:?}"))
}

/// Escribe las dos variantes y devuelve la línea del informe.
fn export(dir: &Path, name: &str, fig: &FlatFigure) -> String {
    let z_max = fig.positions_3d().iter().fold(0.0f64, |m, p| m.max(p.z));
    let mut report = format!(
        "{name}: {} vertices, {} caras (triangulos), grosor {:.6e}, z max {:.6e} (x20: {:.6e})",
        fig.nodes.len(),
        fig.triangles.len(),
        fig.thickness,
        z_max,
        z_max * Z_EXAGGERATION
    );
    for (suffix, scale) in [("", 1.0), ("_z20", Z_EXAGGERATION)] {
        let path = dir.join(format!("{name}{suffix}.obj"));
        std::fs::write(&path, obj_text(name, fig, scale))
            .unwrap_or_else(|e| panic!("no se pudo escribir {}: {e}", path.display()));
        let _ = write!(report, "\n    {}", path.display());
    }
    report
}

#[test]
fn el_texto_obj_lleva_un_v_por_nodo_y_un_f_por_triangulo_con_la_z_escalada() {
    let cp = generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap();
    let fig = figure(&cp).expect("waterbomb 3 da figura");
    let plain = obj_text("wb3", &fig, 1.0);
    let tall = obj_text("wb3", &fig, 20.0);
    assert_eq!(plain.lines().filter(|l| l.starts_with("v ")).count(), fig.nodes.len());
    assert_eq!(plain.lines().filter(|l| l.starts_with("f ")).count(), fig.triangles.len());
    // Mismo número de líneas y las `f` idénticas; solo cambian las `v` con z != 0.
    let f_of =
        |s: &str| s.lines().filter(|l| l.starts_with("f ")).map(String::from).collect::<Vec<_>>();
    assert_eq!(f_of(&plain), f_of(&tall));
    let z_of = |s: &str| {
        s.lines()
            .filter(|l| l.starts_with("v "))
            .map(|l| l.split(' ').nth(3).unwrap().parse::<f64>().unwrap())
            .fold(0.0f64, f64::max)
    };
    let (z1, z20) = (z_of(&plain), z_of(&tall));
    assert!(z1 > 0.0);
    assert!((z20 / z1 - 20.0).abs() < 1e-9, "{z20} / {z1}");
    // Los índices de cara están en rango (1-based).
    let n = fig.nodes.len();
    for l in f_of(&plain) {
        for i in l.split(' ').skip(1) {
            let i: usize = i.parse().unwrap();
            assert!((1..=n).contains(&i));
        }
    }
}

#[test]
#[ignore = "uso local: escribe OBJ FUERA del repo (ORIGAMI_OBJ_DIR) a partir de ORIGAMI_FOLD_DIR"]
fn exportar_figuras_finales_a_obj() {
    let fold_dir = std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_FOLD_DIR));
    let obj_dir = std::env::var_os("ORIGAMI_OBJ_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_OBJ_DIR));
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("raiz del repo");
    assert!(!obj_dir.starts_with(repo), "los OBJ del usuario no entran al repositorio");
    std::fs::create_dir_all(&obj_dir).expect("crear la carpeta de figuras");

    let mut cases: Vec<(String, CreasePattern)> = Vec::new();
    for name in ["bookman", "genericman16"] {
        match std::fs::read_to_string(fold_dir.join(format!("{name}.fold"))) {
            Ok(text) => match formats::fold::from_fold(&text) {
                Ok(imp) => cases.push((name.to_string(), imp.cp)),
                Err(e) => eprintln!("SALTADO {name}: el FOLD no se importa ({e:?})"),
            },
            Err(_) => eprintln!("SALTADO {name}: no existe {name}.fold en {}", fold_dir.display()),
        }
    }
    let wb = generators::waterbomb(5, 1.0).unwrap().to_crease_pattern().unwrap();
    cases.push(("waterbomb5".to_string(), wb));

    for (name, cp) in &cases {
        match figure(cp) {
            Ok(fig) => eprintln!("{}", export(&obj_dir, name, &fig)),
            Err(e) => eprintln!("{name}: sin figura ({e})"),
        }
    }
}
