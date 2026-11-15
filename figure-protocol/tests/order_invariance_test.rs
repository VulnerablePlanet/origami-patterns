//! La figura y la pista no dependen de la NUMERACIÓN del patrón: el mismo patrón geométrico con
//! otro orden de vértices, pliegues y caras (el que deja `planarize` al pasar por el documento
//! del editor, o uno barajado) da una figura que cubre el papel entero y la misma calidad de
//! resultado.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_figure::{
    FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus, FlatFigure,
};
use engine::flat_milestones::{MilestoneChain, MilestoneJob, MilestoneParams, MilestoneStep};
use engine::fold_track::{FoldTrack, FoldTrackJob, TrackStatus, TrackStep, CONTINUITY_MAX};
use std::time::Instant;

fn chain_of(cp: &CreasePattern, fig: &FinalFigure) -> MilestoneChain {
    let mut job = MilestoneJob::new(cp, fig, MilestoneParams::default()).expect("desarrollo plano");
    while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
    job.into_outcome().unwrap()
}

/// La etapa de la grulla cuyo hito menos plegado tiene `folded` pliegues, sola.
fn crane_stage(cp: &CreasePattern, folded: usize) -> FoldTrack {
    let (conv, fig) = figure_of(cp);
    let chain = chain_of(&conv, &fig);
    let counts: Vec<usize> = chain.milestones.iter().map(|h| h.folded().len()).collect();
    let i = counts.iter().position(|&c| c == folded).unwrap_or_else(|| panic!("{counts:?}"));
    let mut job = FoldTrackJob::probe_stage(&conv, &fig, chain, i);
    while let TrackStep::Running { .. } = job.step(u64::MAX) {}
    job.into_outcome().unwrap()
}

fn crane() -> CreasePattern {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold"))
            .unwrap();
    formats::fold::from_fold(&text).unwrap().cp
}

fn via_document(cp: &CreasePattern) -> CreasePattern {
    editor_core::import::document_from_crease_pattern(cp, 4).unwrap().to_crease_pattern().unwrap()
}

fn figure_of(cp: &CreasePattern) -> (CreasePattern, FinalFigure) {
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    let convex = job.convex_input().expect("convexificable").clone();
    match job.into_outcome().unwrap() {
        FinalFigureOutcome::Figure(f) => (convex, *f),
        other => {
            panic!("sin figura: {:?}", format!("{other:?}").chars().take(200).collect::<String>())
        }
    }
}

/// Generador pseudoaleatorio determinista (xorshift) para barajar sin dependencias.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn perm(&mut self, n: usize) -> Vec<usize> {
        let mut p: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = self.below(i + 1);
            p.swap(i, j);
        }
        p
    }
}

/// El MISMO patrón con otra numeración: vértices, pliegues y caras barajados, extremos de los
/// pliegues intercambiados y el ciclo de cada cara rotado (sin tocar una coordenada).
fn shuffled(cp: &CreasePattern, seed: u64) -> CreasePattern {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let pv = rng.perm(cp.vertices.len()); // nuevo índice -> viejo
    let mut inv = vec![0; pv.len()];
    for (new, &old) in pv.iter().enumerate() {
        inv[old] = new;
    }
    let mut out = cp.clone();
    out.vertices = pv.iter().map(|&o| cp.vertices[o].clone()).collect();
    let pc = rng.perm(cp.creases.len());
    out.creases = pc
        .iter()
        .map(|&o| {
            let mut c = cp.creases[o].clone();
            c.v0 = inv[c.v0];
            c.v1 = inv[c.v1];
            if rng.below(2) == 1 {
                std::mem::swap(&mut c.v0, &mut c.v1);
            }
            c
        })
        .collect();
    let pf = rng.perm(cp.faces.len());
    out.faces = pf
        .iter()
        .map(|&o| {
            let mut f = cp.faces[o].clone();
            for v in f.vertices.iter_mut() {
                *v = inv[*v];
            }
            let r = rng.below(f.vertices.len().max(1));
            f.vertices.rotate_left(r);
            f
        })
        .collect();
    out
}

/// Caras a las que les FALTA área: (cara, área cubierta por sus triángulos menos la suya,
/// relativa). En el plano plegado cada cara es una isometría del papel: el área se conserva.
fn missing_area(cp: &CreasePattern, fig: &FlatFigure) -> Vec<(usize, f64)> {
    let mut cover = vec![0.0f64; cp.faces.len()];
    for t in &fig.triangles {
        let p: Vec<[f64; 2]> =
            t.nodes.iter().map(|&n| fig.points[fig.nodes[n as usize].point as usize]).collect();
        let a2 =
            (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        cover[t.face as usize] += 0.5 * a2.abs();
    }
    let mut out = Vec::new();
    for (f, face) in cp.faces.iter().enumerate() {
        let vs = &face.vertices;
        let mut a = 0.0;
        for k in 0..vs.len() {
            let p = cp.vertices[vs[k]].position;
            let q = cp.vertices[vs[(k + 1) % vs.len()]].position;
            a += p.x * q.y - q.x * p.y;
        }
        let a = 0.5 * a.abs();
        let rel = (cover[f] - a) / a;
        if rel < -1e-9 {
            out.push((f, rel));
        }
    }
    out
}

/// GARANTIZA: la figura certificada no pierde papel (ninguna cara con menos área de la suya ni
/// celdas del overlay sin triángulos), con la numeración que sea. Antes, 3 de 4 barajados de la
/// grulla y el camino del documento perdían dos celdas finas (ancho medio 5,5e-4, pila de 18
/// caras): 31 caras con menos área y, en la malla de la pista, 36 triángulos y 10 bisagras de
/// pliegue menos. La Miura 4x4 perdía una celda en TODAS sus numeraciones (16 caras, -0,45 %).
#[test]
fn la_figura_no_pierde_papel_con_ninguna_numeracion() {
    let direct = crane();
    let mut cases = vec![("grulla documento".to_string(), via_document(&direct))];
    for s in 1..=4 {
        cases.push((format!("grulla barajada {s}"), shuffled(&direct, s)));
    }
    cases.push(("grulla directa".to_string(), direct));
    let miura = generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap();
    cases.push(("miura 4x4 barajada".to_string(), shuffled(&miura, 7)));
    cases.push(("miura 4x4".to_string(), miura));
    let wb3 = generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap();
    cases.push(("waterbomb 3 barajado".to_string(), shuffled(&wb3, 7)));
    cases.push(("waterbomb 3".to_string(), wb3));
    for (name, cp) in cases {
        let (conv, fig) = figure_of(&cp);
        let bad = missing_area(&conv, &fig.figure);
        assert!(bad.is_empty(), "{name}: caras a las que les falta area {bad:?}");
        assert_eq!(fig.figure.stats.empty_cells, 0, "{name}");
    }
}

/// GARANTIZA: la etapa del ala de la grulla (del hito de 94 pliegues al de 87, un pliegue
/// SIMPLE con la guía rígida) llega a su hito con cualquier numeración. Es la etapa que dejaba
/// la pista `Partial` por el camino de la app. MEDIDO en 6 numeraciones antes del arreglo:
/// llegaban 3. Las otras se quedaban a 1,2e-3–2,2e-3·D del hito al acabar la marcha y el afinado
/// las llevaba a otro sitio, por dos mecanismos:
///
/// * un MÍNIMO LOCAL de verdad (|g| 1e-11, E 4,5e-6 frente al 0 del hito): una bisagra de cara
///   con un ala de 8e-4·D (6 grosores; su ángulo objetivo, 0,77 rad, es un artefacto de los
///   escalones de grosor) queda 1,3 rad fuera. Documento y barajado 2. Lo arregla el
///   ACERCAMIENTO: un muelle hacia el hito conocido, de 1e-8 a 1e2, y luego se suelta;
/// * una VUELTA de 2π heredada de la marcha en 16 bisagras (barajado 5): el afinado arrastraba
///   la solapa 0,58·D alrededor. Lo arregla leer los ángulos en la rama del hito al afinar.
///
/// ~23 s por etapa (perfil de test, motor optimizado).
#[test]
fn la_etapa_del_ala_de_la_grulla_llega_con_cualquier_numeracion() {
    let direct = crane();
    for (name, cp) in [("documento", via_document(&direct)), ("barajada 5", shuffled(&direct, 5))] {
        let t0 = Instant::now();
        let tr = crane_stage(&cp, 87);
        let m = &tr.metrics;
        assert_eq!(tr.status, TrackStatus::Complete, "{name}: {:?}", m.failure);
        assert!(m.disp_max <= CONTINUITY_MAX, "{name}: salto {}", m.disp_max);
        assert!(m.strain_motion_p99_max < 5e-3, "{name}: estirado {}", m.strain_motion_p99_max);
        eprintln!(
            "{name}: {:.1} s, {} fotogramas, estirado propio p99 {:.2e}",
            t0.elapsed().as_secs_f64(),
            m.frames,
            m.strain_motion_p99_max
        );
    }
}
