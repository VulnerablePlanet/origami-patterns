//! Huellas doradas EXACTAS de la figura final y rendimiento del pipeline (cambio
//! `estado-plano-con-capas`, tareas 2C.2 y 2C.3).
//!
//! La cadena F0 -> F1 -> F2 usa solo `+ - * / sqrt` y orden determinista, y el informe de
//! portabilidad (`flat_portability_report_test.rs`) mostró que Windows y Linux (Docker
//! `rust:1.97.1`) dan los MISMOS BITS. Por eso las huellas son exactas, sin tolerancia: cualquier
//! cambio en un solo bit de un punto, una altura o un triángulo las rompe. Si una huella cambia a
//! propósito, se vuelve a correr el informe de portabilidad en Docker, se compara con `cmp` y solo
//! entonces se regraban.
//!
//! * CI: los patrones GENERADOS (acordeón, Miura feliz, tree_star 5, waterbomb 3 y 5).
//! * `#[ignore]`: Bookman y GenericMan16 (corpus del usuario, nunca en el repo) en
//!   `ORIGAMI_FOLD_DIR`.
//!
//! Rendimiento (umbral 9 de `sdd/estado-plano-con-capas/thresholds`): F0 + F1 + F2 + verificación
//! < 1 s en el patrón mayor del CI (waterbomb 5) y, con el corpus, en Bookman y GenericMan16.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_figure::{
    FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
};
use std::path::PathBuf;
use std::time::Instant;

/// FNV-1a de 64 bits sobre palabras de 64 bits (la misma del informe de portabilidad).
struct Fnv(u64);

impl Fnv {
    fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn mix(&mut self, x: u64) {
        for i in 0..8 {
            self.0 = (self.0 ^ ((x >> (8 * i)) & 0xff)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// Huella de la figura: grosor, puntos (x, y) como bits, nodos (punto, k) y triángulos.
fn fingerprint(f: &FinalFigure) -> u64 {
    let fig = &f.figure;
    let mut h = Fnv::new();
    h.mix(fig.thickness.to_bits());
    h.mix(fig.points.len() as u64);
    for p in &fig.points {
        h.mix(p[0].to_bits());
        h.mix(p[1].to_bits());
    }
    h.mix(fig.nodes.len() as u64);
    for n in &fig.nodes {
        h.mix(u64::from(n.point));
        h.mix(u64::from(n.k));
    }
    h.mix(fig.triangles.len() as u64);
    for t in &fig.triangles {
        h.mix(u64::from(t.face));
        for &n in &t.nodes {
            h.mix(u64::from(n));
        }
    }
    h.0
}

fn cp_of(
    doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
    what: &str,
) -> CreasePattern {
    doc.unwrap_or_else(|e| panic!("{what}: {e}"))
        .to_crease_pattern()
        .unwrap_or_else(|e| panic!("{what} no planariza: {e}"))
}

/// Corre el job entero y devuelve la figura certificada y los segundos que costó.
fn run(name: &str, cp: &CreasePattern) -> (FinalFigure, f64) {
    let t0 = Instant::now();
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    let secs = t0.elapsed().as_secs_f64();
    match job.into_outcome() {
        Some(FinalFigureOutcome::Figure(f)) => (*f, secs),
        other => panic!("{name}: debia dar figura y dio {other:?}"),
    }
}

/// Huellas doradas de los generados (grabadas tras comparar Windows y Docker `rust:1.97.1`).
/// La de la Miura 4x4 se regrabó (solo Windows) al dejar de descartar celdas finas como
/// astillas: antes le faltaba una celda (pila de 16 caras, el 0,45 % del área de cada cara) y
/// salían 80 triángulos en lugar de 96.
const GOLDEN_GENERATED: &[(&str, u64)] = &[
    ("acordeon", 0x9b60e23a99845dc6),
    ("miura_4x4", 0xc5f2604fa7ec2d52),
    ("tree_star_5", 0x02e969cf12695e38),
    ("waterbomb_3", 0x17601f13e136bcbc),
    ("waterbomb_5", 0xd62da0bc3628f8de),
];

fn generated() -> Vec<(&'static str, CreasePattern)> {
    vec![
        ("acordeon", cp_of(generators::accordion(4, 2, 3, 1.0), "acordeon")),
        ("miura_4x4", cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura")),
        ("tree_star_5", cp_of(generators::tree_star(5, 1.0), "tree_star")),
        ("waterbomb_3", cp_of(generators::waterbomb(3, 1.0), "waterbomb 3")),
        ("waterbomb_5", cp_of(generators::waterbomb(5, 1.0), "waterbomb 5")),
    ]
}

#[test]
fn las_huellas_doradas_de_la_figura_de_los_generados_son_exactas() {
    let mut actual: Vec<(&str, u64)> = Vec::new();
    for (name, cp) in generated() {
        let (fig, _) = run(name, &cp);
        actual.push((name, fingerprint(&fig)));
    }
    let table: String =
        actual.iter().map(|(n, h)| format!("    (\"{n}\", {h:#018x}),\n")).collect();
    assert_eq!(actual, GOLDEN_GENERATED, "huellas actuales:\n{table}");
}

#[test]
fn la_huella_depende_de_cada_bit_de_la_figura() {
    // Guardia de la propia huella: sin esto un `fingerprint` que ignorara un campo dejaria pasar
    // cualquier regresion en ese campo.
    let cp = cp_of(generators::waterbomb(3, 1.0), "waterbomb 3");
    let (fig, _) = run("waterbomb_3", &cp);
    let base = fingerprint(&fig);
    let mut a = fig.clone();
    a.figure.thickness = f64::from_bits(a.figure.thickness.to_bits() + 1);
    assert_ne!(fingerprint(&a), base, "el grosor no entra en la huella");
    let mut b = fig.clone();
    b.figure.points[0][0] = f64::from_bits(b.figure.points[0][0].to_bits() ^ 1);
    assert_ne!(fingerprint(&b), base, "un bit de un punto no entra en la huella");
    let mut c = fig.clone();
    c.figure.nodes[0].k += 1;
    assert_ne!(fingerprint(&c), base, "la altura no entra en la huella");
    let mut d = fig.clone();
    d.figure.triangles[0].nodes.swap(0, 1);
    assert_ne!(fingerprint(&d), base, "el orden de un triangulo no entra en la huella");
}

#[test]
fn el_pipeline_completo_del_patron_mayor_del_ci_cabe_en_el_objetivo() {
    // Umbral 9: F0 + F1 + F2 + verificacion < 1 s en el waterbomb 5 (100 caras), perfil ci.
    let cp = cp_of(generators::waterbomb(5, 1.0), "waterbomb 5");
    let (_, secs) = run("waterbomb_5", &cp);
    eprintln!("waterbomb 5: FinalFigureJob entero {secs:.3} s");
    assert!(secs < 1.0, "waterbomb 5 tardo {secs:.3} s (objetivo < 1 s)");
}

// ------------------------------------------------------------------ corpus local

/// Huellas doradas del corpus del usuario (FOLD de `fold-255c3e0`, import 255c3e0).
const GOLDEN_CORPUS: &[(&str, u64)] =
    &[("bookman", 0xffd5a5885e5ffca6), ("genericman16", 0x6c6181590ed8ffd7)];

#[test]
#[ignore = "corpus local: lee los FOLD exportados de ORIGAMI_FOLD_DIR"]
fn huellas_doradas_y_rendimiento_del_corpus() {
    let dir = std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0"));
    let mut actual: Vec<(&str, u64)> = Vec::new();
    for (name, _) in GOLDEN_CORPUS {
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.fold"))) else {
            eprintln!("SALTADO: no existe {name}.fold en {}", dir.display());
            return;
        };
        let cp = formats::fold::from_fold(&text).unwrap_or_else(|e| panic!("{name}: {e:?}")).cp;
        let (fig, secs) = run(name, &cp);
        eprintln!("{name}: FinalFigureJob entero {secs:.3} s");
        assert!(secs < 1.0, "{name} tardo {secs:.3} s (objetivo < 1 s)");
        actual.push((name, fingerprint(&fig)));
    }
    let table: String =
        actual.iter().map(|(n, h)| format!("    (\"{n}\", {h:#018x}),\n")).collect();
    assert_eq!(actual, GOLDEN_CORPUS, "huellas actuales:\n{table}");
}
