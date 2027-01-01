//! Los patrones curvos publicados, tal como los escriben los programas de dibujo: rayas sueltas
//! en vez de una línea discontinua, paletas propias y papel sin dibujar. Los dibujos de aquí son
//! nuestros; imitan lo que traen los ficheros reales.

use std::f64::consts::TAU;
use std::fmt::Write;

use editor_core::document::EditorDocument;
use editor_core::import::{document_from_crease_pattern_with, ImportOptions, PaperFallback};
use engine::cp::{CreaseAssignment, CreasePattern};
use formats::pdf_import::{parse_pdf, PdfNote, PdfOutcome};

type P = (f64, f64);

const RED: &str = "0.929 0.11 0.141 RG\n";
const NAVY: &str = "0.18 0.192 0.573 RG\n";
const BLACK: &str = "0 0 0 RG\n";

fn read(drawing: &str) -> PdfOutcome {
    let pdf = format!(
        "%PDF-1.4\n1 0 obj\n<< /Length {} >>\nstream\n{drawing}\nendstream\nendobj\n",
        drawing.len()
    );
    parse_pdf(pdf.as_bytes()).expect("se lee")
}

fn open(cp: &CreasePattern) -> (EditorDocument, CreasePattern) {
    let options = ImportOptions {
        grid_divisions: 8,
        paper_fallback: PaperFallback::BoundingBox,
        roles: None,
    };
    let doc = document_from_crease_pattern_with(cp, &options).expect("se abre").document;
    let cp = doc.to_crease_pattern().expect("el motor lo acepta");
    (doc, cp)
}

fn length(cp: &CreasePattern, kind: CreaseAssignment) -> f64 {
    (cp.creases.iter().filter(|c| c.assignment == kind))
        .map(|c| (cp.vertices[c.v0].position - cp.vertices[c.v1].position).norm())
        .sum()
}

fn at(center: f64, r: f64, turn: f64) -> P {
    (center + r * (turn * TAU).cos(), center + r * (turn * TAU).sin())
}

fn line(points: &[P]) -> String {
    let mut out = String::new();
    for (i, p) in points.iter().enumerate() {
        write!(out, "{:.3} {:.3} {} ", p.0, p.1, if i == 0 { "m" } else { "l" }).unwrap();
    }
    out
}

fn measure(points: &[P]) -> f64 {
    points.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()
}

/// La línea a rayas de `on` y huecos de `off`, cada raya como un trozo aparte.
fn exploded(points: &[P], on: f64, off: f64) -> Vec<Vec<P>> {
    let mut dashes = Vec::new();
    let (mut left, mut inked) = (on, true);
    let mut dash = vec![points[0]];
    for w in points.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        loop {
            let l = (b.0 - a.0).hypot(b.1 - a.1);
            if l <= left {
                left -= l;
                if inked {
                    dash.push(b);
                }
                break;
            }
            a = (a.0 + (b.0 - a.0) * left / l, a.1 + (b.1 - a.1) * left / l);
            if inked {
                dash.push(a);
                dashes.push(std::mem::take(&mut dash));
            } else {
                dash = vec![a];
            }
            (inked, left) = (!inked, if inked { off } else { on });
        }
    }
    if inked && dash.len() > 1 {
        dashes.push(dash);
    }
    dashes
}

/// Un cuenco: papel de ocho lados, un octógono en el centro, ocho radios y ocho pliegues curvos.
fn bowl(mut crease: impl FnMut(&str, &[P]) -> String) -> String {
    let c = 300.0;
    let ring = |r: f64| -> Vec<P> { (0..=8).map(|k| at(c, r, k as f64 / 8.0)).collect() };
    let mut out = format!("{BLACK}{} S\n", line(&ring(280.0)));
    for w in ring(60.0).windows(2) {
        out += &crease(RED, w);
    }
    for k in 0..8 {
        let t = k as f64 / 8.0;
        out += &crease(NAVY, &[at(c, 60.0, t), at(c, 280.0, t)]);
        // del mismo vértice de dentro a la mitad del lado de fuera
        let out_r = 280.0 * (TAU / 16.0).cos();
        let curve: Vec<P> = (0..=24)
            .map(|i| i as f64 / 24.0)
            .map(|s| at(c, 60.0 + (out_r - 60.0) * s, t + s * s / 16.0))
            .collect();
        out += &crease(RED, &curve);
    }
    out
}

/// GARANTIZA que una línea discontinua que llega en rayas sueltas vuelve a ser una línea, recta o
/// curva, vengan las rayas en un trazo o cada una en el suyo.
#[test]
fn las_rayas_sueltas_vuelven_a_ser_lineas() {
    let whole = open(&read(&bowl(|color, p| format!("{color}{} S\n", line(p)))).cp).1;
    assert_eq!(whole.faces.len(), 17, "el centro y dos caras por gajo");
    for one_stroke in [true, false] {
        let out = read(&bowl(|color, p| {
            let end = if one_stroke { "" } else { "S\n" };
            let dashes: Vec<String> =
                exploded(p, 1.76, 0.88).iter().map(|d| line(d) + end).collect();
            format!("{color}{} S\n", dashes.concat())
        }));
        assert!(out.notes.contains(&PdfNote::JoinedDashes { count: 24 }), "{:?}", out.notes);
        let (_, cp) = open(&out.cp);
        assert_eq!(cp.faces.len(), 17);
        for kind in [CreaseAssignment::Mountain, CreaseAssignment::Valley] {
            let (a, b) = (length(&whole, kind), length(&cp, kind));
            assert!((a - b).abs() < 1e-3 * a, "{kind:?}: {a} y {b}");
        }
        assert!(cp.vertices.len() < 2 * whole.vertices.len(), "{}", cp.vertices.len());
    }
}

/// GARANTIZA que unos pliegues cortos en fila, con otros en los huecos, no se toman por rayas.
#[test]
fn los_pliegues_alternos_en_fila_no_son_rayas() {
    let mut drawing = format!("{BLACK}0 0 m 400 0 l 400 400 l 0 400 l h S\n");
    for row in 1..20 {
        let y = 20.0 * row as f64;
        for k in 0..20 {
            let color = if (row + k) % 2 == 0 { RED } else { NAVY };
            // tramos desiguales: el hueco es más corto que el pliegue
            let x = |k: usize| 20.0 * k as f64 + if k % 2 == row % 2 { 0.0 } else { 6.0 };
            let (a, b) = (x(k).min(400.0), x(k + 1).min(400.0));
            let a = if k == 0 { 0.0 } else { a };
            let b = if k == 19 { 400.0 } else { b };
            drawing += &format!("{color}{} S\n", line(&[(a, y), (b, y)]));
        }
    }
    let out = read(&drawing);
    assert!(!out.notes.iter().any(|n| matches!(n, PdfNote::JoinedDashes { .. })));
    let (m, v) =
        (length(&out.cp, CreaseAssignment::Mountain), length(&out.cp, CreaseAssignment::Valley));
    assert!((m + v - 19.0 * 400.0).abs() < 1e-6, "{m} + {v}");
}

fn square_with(creases: &str) -> String {
    format!("0.14 0.12 0.13 RG 0 0 m 100 0 l 100 100 l 0 100 l h S\n{creases}")
}

/// GARANTIZA que un azul marino apagado es un pliegue y no una línea gris de construcción.
#[test]
fn un_azul_apagado_no_es_gris() {
    let out = read(&square_with(
        "0.18 0.192 0.38 RG [] 0 d 0 40 m 100 40 l S\n\
         0.85 0.49 0.71 RG [2 2] 0 d 0 60 m 100 60 l S\n",
    ));
    assert_eq!(length(&out.cp, CreaseAssignment::Mountain), 100.0, "{:?}", out.notes);
    assert_eq!(length(&out.cp, CreaseAssignment::Valley), 100.0);
    assert_eq!(length(&out.cp, CreaseAssignment::Flat), 0.0);
}

/// GARANTIZA que, si lo discontinuo es valle, lo continuo no lo es también por ser azul.
#[test]
fn el_guion_manda_sobre_el_azul() {
    let out = read(&square_with(
        "0.16 0.31 0.64 RG [] 0 d 0 40 m 100 40 l S\n\
         0.94 0.29 0.23 RG [3 3] 0 d 0 60 m 100 60 l S\n",
    ));
    assert_eq!(length(&out.cp, CreaseAssignment::Mountain), 100.0);
    assert_eq!(length(&out.cp, CreaseAssignment::Valley), 100.0);
    assert!(out.notes.contains(&PdfNote::SolidAsMountain { count: 1 }), "{:?}", out.notes);
}

/// GARANTIZA que un trazo blanco, que no se ve, no es un pliegue ni agranda el papel.
#[test]
fn un_trazo_blanco_no_cuenta() {
    let out = read(&format!(
        "1 1 1 RG -20 -20 m 120 -20 l 120 120 l -20 120 l h S\n{}",
        square_with("1 0 0 RG 0 40 m 100 40 l S\n")
    ));
    let (doc, cp) = open(&out.cp);
    assert_eq!(doc.paper_outline().len(), 4);
    assert_eq!(length(&cp, CreaseAssignment::Border), 400.0);
    assert_eq!(length(&cp, CreaseAssignment::Mountain), 100.0);
}

/// Un molinete de ocho brazos en negro continuo y `valley`, sin papel dibujado: el borde son los
/// lados de fuera, unos de cada clase.
fn twist(valley: &str) -> String {
    let inner: Vec<P> = (0..8).map(|k| at(200.0, 50.0, k as f64 / 8.0)).collect();
    let (left, right): (Vec<P>, Vec<P>) = (0..8)
        .map(|k| k as f64 / 8.0)
        .map(|t| (at(200.0, 180.0, t + 0.03), at(200.0, 170.0, t + 0.09)))
        .unzip();
    let mut black = String::from("0 0 0 RG [] 0 d ");
    let mut other = String::from(valley);
    for k in 0..8 {
        black += &line(&[inner[k], inner[(k + 1) % 8]]);
        black += &line(&[inner[k], left[k]]);
        black += &line(&[left[k], right[k]]);
        other += &line(&[inner[(k + 1) % 8], right[k]]);
        other += &line(&[right[k], left[(k + 1) % 8]]);
    }
    format!("{black} S\n{other} S\n")
}

/// GARANTIZA que un dibujo sin papel, cerrado por sus propias líneas, tiene por papel su
/// silueta, y que el negro continuo de dentro es monte.
#[test]
fn sin_papel_dibujado_el_papel_es_la_silueta() {
    for (name, valley) in
        [("a rayas", "1 0 1 RG [5 3] 0 d "), ("en gris", "0.63 0.62 0.62 RG [] 0 d ")]
    {
        let out = read(&twist(valley));
        assert!(out.notes.contains(&PdfNote::PaperFromSilhouette), "{name}: {:?}", out.notes);
        let (doc, cp) = open(&out.cp);
        assert_eq!(doc.paper_outline().len(), 16, "{name}");
        assert_eq!(cp.faces.len(), 17, "{name}");
        let count = |k| cp.creases.iter().filter(|c| c.assignment == k).count();
        assert_eq!(count(CreaseAssignment::Mountain), 16, "{name}: el centro y ocho brazos");
        assert_eq!(count(CreaseAssignment::Valley), 8, "{name}");
    }
}

/// GARANTIZA que con el papel en negro y los montes también en negro, aunque el papel no sea
/// cuadrado, cada uno es lo suyo.
#[test]
fn papel_y_montes_negros_en_un_papel_de_ocho_lados() {
    let ring = |r: f64| -> Vec<P> { (0..=8).map(|k| at(200.0, r, k as f64 / 8.0)).collect() };
    let mut drawing = format!("0 0 0 RG [] 0 d {} S {} S\n", line(&ring(190.0)), line(&ring(90.0)));
    for k in 0..8 {
        let t = k as f64 / 8.0;
        let radius = line(&[at(200.0, 90.0, t), at(200.0, 190.0, t)]);
        drawing += &format!("0.89 0.67 0.35 RG [2 2] 0 d {radius} S\n");
    }
    let (doc, cp) = open(&read(&drawing).cp);
    assert_eq!(doc.paper_outline().len(), 8);
    assert_eq!(cp.faces.len(), 9);
    let mountains = length(&cp, CreaseAssignment::Mountain);
    assert!((mountains - measure(&ring(90.0))).abs() < 0.01, "{mountains}");
}

/// GARANTIZA que un papel que no cierra por un pelo sigue siendo el papel.
#[test]
fn un_papel_que_no_cierra_por_un_pelo_es_el_papel() {
    let (doc, cp) = open(
        &read(
            "0.14 0.12 0.13 RG 50 0 m 150 0.01 l S 150 0 m 200 80 l S 200 80.01 m 100 190 l S \
             100 190 m 0.01 80 l S 0 80 m 50 0.01 l S\n1 0 0 RG 0 80 m 200 80 l S\n",
        )
        .cp,
    );
    assert_eq!(doc.paper_outline().len(), 5);
    assert_eq!(cp.faces.len(), 2);
}

/// GARANTIZA que los pliegues que el autor acaba justo antes del borde llegan a él.
#[test]
fn los_pliegues_que_se_quedan_cortos_llegan_al_borde() {
    let out = read(
        "0 0 0 RG 0 0 m 400 0 l 400 400 l 0 400 l h S\n\
         1 0 0 RG 200 200 m 397 200 l S 200 200 m 3 200 l S\n\
         0 0 1 RG 200 200 m 397 397 l S 200 200 m 3 3 l S\n",
    );
    assert!(out.notes.contains(&PdfNote::ReachedEdge { count: 4 }), "{:?}", out.notes);
    let (doc, cp) = open(&out.cp);
    assert_eq!((doc.paper_outline().len(), cp.faces.len()), (4, 4));
}

/// GARANTIZA que una página partida en varios bloques se lee seguida: el color, el guion y hasta
/// la línea a medias de un bloque siguen en el siguiente, en el orden que dice la página.
#[test]
fn una_pagina_en_varios_bloques_se_lee_seguida() {
    let blocks = [
        "0 0 0 RG 0 0 m 100 0 l 100 100 l 0 100 l h S\n1 0 0 RG 0 40 m",
        "100 40 l S 0 60 m 100 60 l S 0 0 1 RG [3 3] 0 d",
        "0 80 m 100 80 l S",
    ];
    // en el fichero van en otro orden que en la página
    let mut pdf =
        String::from("%PDF-1.4\n1 0 obj\n<</Type/Page/Contents[11 0 R 12 0 R 13 0 R]>>\nendobj\n");
    for i in [2, 0, 1] {
        let b = blocks[i];
        pdf +=
            &format!("{} 0 obj\n<</Length {}>>stream\n{b}\nendstream\nendobj\n", 11 + i, b.len());
    }
    let out = parse_pdf(pdf.as_bytes()).expect("se lee");
    assert_eq!(length(&out.cp, CreaseAssignment::Border), 400.0);
    assert_eq!(length(&out.cp, CreaseAssignment::Mountain), 200.0);
    assert_eq!(length(&out.cp, CreaseAssignment::Valley), 100.0);
}

/// Un papel de ocho lados con ocho pliegues del centro a la mitad de cada lado, que acaban a
/// `past` del borde: más allá si es positivo.
fn star(past: f64) -> String {
    let c = 300.0;
    let sheet: Vec<P> = (0..=8).map(|k| at(c, 280.0, (k as f64 + 0.3) / 8.0)).collect();
    let mut out = format!("{BLACK}{} S\n", line(&sheet));
    for k in 0..8 {
        let color = if k % 2 == 0 { RED } else { NAVY };
        let end = at(c, 280.0 * (TAU / 16.0).cos() + past, (k as f64 + 0.8) / 8.0);
        out += &format!("{color}{} S\n", line(&[(c, c), end]));
    }
    out
}

/// GARANTIZA que los pliegues dibujados un poco más allá del papel se cortan en el borde.
#[test]
fn los_pliegues_que_se_pasan_del_papel_se_cortan() {
    let out = read(&star(3.0));
    assert!(out.notes.contains(&PdfNote::TrimmedAtEdge { count: 8 }), "{:?}", out.notes);
    let (doc, cp) = open(&out.cp);
    assert_eq!(doc.paper_outline().len(), 8);
    assert_eq!(cp.faces.len(), 8);
    let inside = 8.0 * 280.0 * (TAU / 16.0).cos();
    let folded = length(&cp, CreaseAssignment::Mountain) + length(&cp, CreaseAssignment::Valley);
    assert!((folded - inside).abs() < 0.05, "{folded} y {inside}");
}

/// GARANTIZA que un pliegue que acaba a un pelo del borde llega a él sin doblar el papel, y que
/// las esquinas dibujadas no se mueven.
#[test]
fn un_pliegue_a_un_pelo_no_dobla_el_papel() {
    for past in [-0.12, 0.12] {
        let out = read(&star(past));
        let (doc, cp) = open(&out.cp);
        assert_eq!(doc.paper_outline().len(), 8, "{past}");
        assert_eq!(cp.faces.len(), 8, "{past}");
    }
}

/// GARANTIZA que un pliegue repasado encima del contorno no le quita el sitio al papel.
#[test]
fn un_pliegue_encima_del_borde_no_cuenta() {
    let c = 300.0;
    let side: Vec<P> = [0.3, 1.3].map(|k| at(c, 280.0, k / 8.0)).into();
    // uno entero y otro a medias, en el lado siguiente
    let (a, b) = (at(c, 280.0, 1.3 / 8.0), at(c, 280.0, 2.3 / 8.0));
    let part = [a, (a.0 + 0.2 * (b.0 - a.0), a.1 + 0.2 * (b.1 - a.1))];
    let traced = format!("{NAVY}{} S\n{RED}{} S\n{}", line(&side), line(&part), star(0.0));
    let out = read(&traced);
    assert!(!out.notes.contains(&PdfNote::PaperFromSilhouette), "{:?}", out.notes);
    let (doc, cp) = open(&out.cp);
    assert_eq!((doc.paper_outline().len(), cp.faces.len()), (8, 8));
    assert!((length(&cp, CreaseAssignment::Border) - 8.0 * measure(&side)).abs() < 0.05);
}

/// GARANTIZA que un vértice que el autor dibujó tres veces, a un pelo unas de otras, es uno solo:
/// si quedan dos, entre ellos hay un monte y un valle en el mismo sitio.
#[test]
fn un_vertice_dibujado_tres_veces_es_uno() {
    let (w, c): (f64, P) = (560.0, (280.0, 300.0));
    let sheet = [(0.0, 0.0), (w, 0.0), (w, w), (0.0, w), (0.0, 0.0)];
    let mut out = format!("{BLACK}{} S\n", line(&sheet));
    for (color, from, way) in [
        (RED, (0.0, 0.0), (-25.83, 5.9)),
        (RED, (0.0, 0.0), (20.71, 16.52)),
        (NAVY, (0.123, -0.032), (1.02, -9.9)),
        (RED, (0.123, -0.032), (1.68, -10.05)),
        (NAVY, (-0.093, 0.252), (3.38, -9.36)),
        (RED, (-0.093, 0.252), (2.86, -9.78)),
    ] {
        let p = (c.0 + from.0, c.1 + from.1);
        let side = if way.0 < 0.0 { p.0 / -way.0 } else { (w - p.0) / way.0 };
        let far = if way.1 < 0.0 { side.min(p.1 / -way.1) } else { side.min((w - p.1) / way.1) };
        // los primeros pasos van cortos, como los de una curva
        let points = [0.0, 1.58, far].map(|d| (p.0 + d * way.0, p.1 + d * way.1));
        out += &format!("{color}{} S\n", line(&points));
    }
    let (_, cp) = open(&read(&out).cp);
    assert_eq!(cp.faces.len(), 6);
}

/// GARANTIZA que el negro escrito como un gris de un solo número (lo que hace macOS) es negro, y
/// no el color del trazo anterior.
#[test]
fn el_negro_de_un_solo_numero_es_negro() {
    let drawing = star(0.0).replace(BLACK, "/Cs2 CS 0 SC\n");
    let out = read(&format!("{RED}{drawing}"));
    assert!(
        (length(&out.cp, CreaseAssignment::Border)
            - length(&read(&star(0.0)).cp, CreaseAssignment::Border))
        .abs()
            < 1e-6
    );
    assert!(!out.notes.contains(&PdfNote::PaperFromSilhouette), "{:?}", out.notes);
}
