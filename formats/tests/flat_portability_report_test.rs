//! Informe de portabilidad Windows <-> Linux de la cadena F0 -> F1 -> F2 (cambio
//! `estado-plano-con-capas`, tarea 2A.0).
//!
//! El test `#[ignore]` `flat_portability_report` escribe, para cada patron, una linea por
//! magnitud con los f64 como BITS (hexadecimal) y las huellas FNV de los resultados. Se corre
//! una vez en Windows y otra en Linux (Docker `rust:1.97.1`) y se comparan los dos ficheros
//! (`FLAT_REPORT_OUT`; sin la variable, a stderr). Nada se graba como valor dorado antes de que
//! esta comparacion dijera que la cadena es portable.
//!
//! Patrones: los generados (siempre) y, si `ORIGAMI_FOLD_DIR` existe, los FOLD del corpus local
//! (bookman, genericman16, hutao, dragon_drop_cp), que nunca estan en el repositorio.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_diagnosis::{diagnose_flat, DiagnoseConfig};
use engine::flat_figure::build_flat_figure;
use engine::flat_layers::job::{FlatLayers, LayerParams};
use engine::flat_layers::{build_overlay, FlatInput};
use std::fmt::Write as _;
use std::path::PathBuf;

#[path = "../../editor-core/tests/support/miura_mal_asignado.rs"]
mod miura_support;
use miura_support::miura_mal_asignado;

/// FNV-1a de 64 bits sobre palabras de 64 bits.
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

fn cp_of(
    doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
    what: &str,
) -> CreasePattern {
    doc.unwrap_or_else(|e| panic!("{what}: {e}"))
        .to_crease_pattern()
        .unwrap_or_else(|e| panic!("{what} no planariza: {e}"))
}

fn generated() -> Vec<(String, CreasePattern)> {
    vec![
        ("acordeon".into(), cp_of(generators::accordion(4, 2, 3, 1.0), "acordeon")),
        ("miura_4x4".into(), cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura")),
        (
            "miura_4x4_beta12".into(),
            miura_mal_asignado(cp_of(generators::miura(4, 4, 1.2, 0.8, 1.0), "miura12"), 1.0),
        ),
        ("tree_star_5".into(), cp_of(generators::tree_star(5, 1.0), "tree_star")),
        ("waterbomb_3".into(), cp_of(generators::waterbomb(3, 1.0), "waterbomb 3")),
        ("waterbomb_5".into(), cp_of(generators::waterbomb(5, 1.0), "waterbomb 5")),
    ]
}

fn corpus() -> Vec<(String, CreasePattern)> {
    let dir = std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0"));
    let mut out = Vec::new();
    for name in ["bookman", "genericman16", "hutao", "dragon_drop_cp"] {
        if let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.fold"))) {
            if let Ok(o) = formats::fold::from_fold(&text) {
                out.push((name.to_string(), o.cp));
            }
        }
    }
    out
}

/// Las lineas del informe de un patron.
fn report_of(name: &str, cp: &CreasePattern, out: &mut String) {
    let diag = diagnose_flat(cp, &DiagnoseConfig::default());
    let _ = writeln!(
        out,
        "diag {name} verdict={:?} issues={} scale={:016x} tol={:016x}",
        diag.verdict,
        diag.issues.len(),
        diag.scale.to_bits(),
        diag.frame_tolerance.to_bits()
    );
    for (i, issue) in diag.issues.iter().enumerate() {
        let _ = writeln!(out, "issue {name} {i} {issue:?}");
    }
    let Some(frame) = diag.frame.as_ref() else {
        let _ = writeln!(out, "frame {name} none");
        return;
    };
    for (i, p) in frame.positions.iter().enumerate() {
        let _ = writeln!(out, "pos {name} {i} {:016x} {:016x}", p.x.to_bits(), p.y.to_bits());
    }
    let flips: String = frame.face_flipped.iter().map(|&b| if b { '1' } else { '0' }).collect();
    let _ = writeln!(out, "flipped {name} {flips}");

    let input = FlatInput::from_cp(cp, frame);
    match build_overlay(&input) {
        Ok(g) => {
            let mut h = Fnv::new();
            for p in &g.points {
                h.mix(p[0].to_bits());
                h.mix(p[1].to_bits());
            }
            let _ = writeln!(
                out,
                "overlay {name} eps_i={} points={} segments={} cells={} pointsdigest={:016x}",
                g.eps_i,
                g.points.len(),
                g.segments_points.len(),
                g.cells_points.len(),
                h.0
            );
            for (i, p) in g.points.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "opoint {name} {i} {:016x} {:016x}",
                    p[0].to_bits(),
                    p[1].to_bits()
                );
            }
        }
        Err(e) => {
            let _ = writeln!(out, "overlay {name} error {e:?}");
        }
    }

    match engine::flat_layers::job::solve_flat_layers(cp, &LayerParams::default()) {
        Ok(FlatLayers::Solved(s)) => {
            let mut h = Fnv::new();
            for stack in &s.state.stacks {
                h.mix(stack.len() as u64);
                for &f in stack {
                    h.mix(u64::from(f));
                }
            }
            let mut h2 = Fnv::new();
            for (a, b) in s.state.edges() {
                h2.mix(u64::from(a));
                h2.mix(u64::from(b));
            }
            let _ = writeln!(
                out,
                "layers {name} solved variables={} components={} states={} stacks={:016x} \
                 pairs={:016x}",
                s.stats.variables,
                s.stats.components,
                s.states(),
                h.0,
                h2.0
            );
            report_figure(name, cp, &s, out);
        }
        Ok(other) => {
            let text: String = format!("{other:?}").chars().take(200).collect();
            let _ = writeln!(out, "layers {name} {text}");
        }
        Err(e) => {
            let text: String = format!("{e:?}").chars().take(200).collect();
            let _ = writeln!(out, "layers {name} error {text}");
        }
    }
}

#[test]
#[ignore = "informe de portabilidad: ejecutar con --nocapture o FLAT_REPORT_OUT, en Windows y en Linux"]
fn flat_portability_report() {
    let mut out = String::new();
    for (name, cp) in generated().into_iter().chain(corpus()) {
        report_of(&name, &cp, &mut out);
    }
    match std::env::var_os("FLAT_REPORT_OUT") {
        Some(path) => std::fs::write(path, out).expect("no se pudo escribir el informe"),
        None => eprintln!("{out}"),
    }
}

/// La figura final (F2): alturas enteras, posiciones y triángulos, como bits.
fn report_figure(
    name: &str,
    cp: &CreasePattern,
    s: &engine::flat_layers::job::SolvedLayers,
    out: &mut String,
) {
    // El grosor es el de la barra media del modelo de la fisica (2B.2), no el lado del papel.
    let thickness = engine::flat_figure::paper_thickness(cp);
    match build_flat_figure(s.input(), s.graph(), &s.state, thickness) {
        Ok(f) => {
            let mut h = Fnv::new();
            for n in &f.nodes {
                h.mix(u64::from(n.point));
                h.mix(u64::from(n.k));
            }
            let mut ht = Fnv::new();
            for t in &f.triangles {
                ht.mix(u64::from(t.face));
                for &n in &t.nodes {
                    ht.mix(u64::from(n));
                }
            }
            let _ = writeln!(
                out,
                "figure {name} nodes={} tris={} steiner={} pinch={} maxk={} thickness={:016x}                  nodesdigest={:016x} trisdigest={:016x}",
                f.nodes.len(),
                f.triangles.len(),
                f.stats.steiner,
                f.stats.pinch_points,
                f.stats.max_k,
                f.thickness.to_bits(),
                h.0,
                ht.0
            );
            let verdict = engine::flat_figure::certify_figure(&f, &s.state);
            let _ = writeln!(out, "certify {name} {verdict:?}");
            for (i, p) in f.points.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "fpoint {name} {i} {:016x} {:016x}",
                    p[0].to_bits(),
                    p[1].to_bits()
                );
            }
            for (i, z) in f.positions_3d().iter().enumerate() {
                let _ = writeln!(out, "fz {name} {i} {:016x}", z.z.to_bits());
            }
        }
        Err(e) => {
            let _ = writeln!(out, "figure {name} error {e:?}");
        }
    }
}
