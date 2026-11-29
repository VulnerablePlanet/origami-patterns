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
use std::collections::BTreeMap;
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
/// La cadena de hitos como conjuntos GEOMÉTRICOS: por hito, los pliegues plegados (sus extremos
/// en el papel) y el grupo que mueve la operación (los centroides de sus caras), a 1e-9.
fn geometric_chain(cp: &CreasePattern) -> Vec<(Vec<Seg>, Vec<Key>)> {
    let (conv, fig) = figure_of(cp);
    let chain = chain_of(&conv, &fig);
    let key = |p: nalgebra::Point2<f64>| ((p.x * 1e9).round() as i64, (p.y * 1e9).round() as i64);
    chain
        .milestones
        .iter()
        .map(|h| {
            let mut folded: Vec<Seg> = h
                .folded()
                .iter()
                .map(|&c| {
                    let cr = &conv.creases[c];
                    let (a, b) =
                        (key(conv.vertices[cr.v0].position), key(conv.vertices[cr.v1].position));
                    (a.min(b), a.max(b))
                })
                .collect();
            folded.sort_unstable();
            let mut group: Vec<Key> =
                h.op.iter()
                    .flat_map(|o| o.faces.iter())
                    .map(|&f| {
                        let vs = &conv.faces[f].vertices;
                        let n = vs.len() as f64;
                        let (x, y) = vs.iter().fold((0.0, 0.0), |(x, y), &v| {
                            (x + conv.vertices[v].position.x, y + conv.vertices[v].position.y)
                        });
                        key(nalgebra::Point2::new(x / n, y / n))
                    })
                    .collect();
            group.sort_unstable();
            (folded, group)
        })
        .collect()
}

type Key = (i64, i64);
type Seg = (Key, Key);

/// Orden de capas de la figura como relación GEOMÉTRICA: por par de caras que se solapan (sus
/// centroides en el papel), ¿la de menor clave está encima?
fn geometric_order(cp: &CreasePattern) -> BTreeMap<(Key, Key), bool> {
    let (conv, fig) = figure_of(cp);
    let key = |p: nalgebra::Point2<f64>| ((p.x * 1e9).round() as i64, (p.y * 1e9).round() as i64);
    let fk: Vec<Key> = conv
        .faces
        .iter()
        .map(|f| {
            let n = f.vertices.len() as f64;
            let (x, y) = f.vertices.iter().fold((0.0, 0.0), |(x, y), &v| {
                (x + conv.vertices[v].position.x, y + conv.vertices[v].position.y)
            });
            key(nalgebra::Point2::new(x / n, y / n))
        })
        .collect();
    fig.state
        .edges()
        .into_iter()
        .map(|(a, b)| {
            let (ka, kb) = (fk[a as usize], fk[b as usize]);
            if ka < kb {
                ((ka, kb), true)
            } else {
                ((kb, ka), false)
            }
        })
        .collect()
}

/// Pares en que dos órdenes de capas discrepan (la figura entera dada la vuelta cuenta igual).
fn order_disagreement(a: &BTreeMap<(Key, Key), bool>, b: &BTreeMap<(Key, Key), bool>) -> usize {
    let differ = a.iter().filter(|(k, v)| b.get(*k).is_some_and(|w| w != *v)).count();
    let shared = a.keys().filter(|k| b.contains_key(*k)).count();
    differ.min(shared - differ) + a.len().abs_diff(shared) + b.len().abs_diff(shared)
}

/// GARANTIZA: la cadena de hitos es la misma (como conjuntos geométricos) con la numeración del
/// documento y con barajados. Antes, los empates de área entre grupos simétricos (las dos alas)
/// se rompían por el índice del pliegue: el FOLD daba hitos de
/// [0, 39, 45, 53, 61, 69, 79, 87, 94, 102] pliegues y el documento
/// [0, 39, 47, 57, 65, 71, 79, 87, 94, 102].
///
/// LÍMITE MEDIDO (no resuelto): el resolvedor de capas elige, entre los órdenes válidos, uno que
/// depende de la numeración (la raíz del desarrollo plano es la cara 0 y la búsqueda sigue el
/// orden de los pares de caras): documento 12 pares de 838 distintos, barajadas 2 y 3, 36. Con la
/// figura de la barajada 3 la cadena es otra ([.., 61, 71, 78, 86, 94, 102]), igual de válida;
/// por eso no está en la lista.
#[test]
fn la_cadena_de_hitos_no_depende_de_la_numeracion() {
    let direct = crane();
    let reference = geometric_chain(&direct);
    let reference_order = geometric_order(&direct);
    let mut cases = vec![("documento".to_string(), via_document(&direct))];
    for s in [1, 2, 4] {
        cases.push((format!("barajada {s}"), shuffled(&direct, s)));
    }
    for (name, cp) in cases {
        let disagree = order_disagreement(&geometric_order(&cp), &reference_order);
        let other = geometric_chain(&cp);
        let counts = |c: &[(Vec<Seg>, Vec<Key>)]| c.iter().map(|h| h.0.len()).collect::<Vec<_>>();
        eprintln!("{name}: figura con {disagree} pares distintos; hitos {:?}", counts(&other));
        assert_eq!(counts(&other), counts(&reference), "grulla {name}");
        assert!(other == reference, "grulla {name}: misma cuenta, otros pliegues o grupos");
    }
}

/// GARANTIZA: lo mismo en la Miura 4x4 y los waterbomb 3 y 5, con 4 barajados cada uno (antes el
/// waterbomb 3 llegaba al papel o se quedaba en un colapso de 8 pliegues según la numeración).
#[test]
fn la_cadena_de_la_miura_y_de_los_waterbomb_no_depende_de_la_numeracion() {
    for (name, cp) in [
        ("miura 4x4", generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap()),
        ("waterbomb 3", generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap()),
        ("waterbomb 5", generators::waterbomb(5, 1.0).unwrap().to_crease_pattern().unwrap()),
    ] {
        let reference = geometric_chain(&cp);
        for s in 1..=4 {
            assert!(geometric_chain(&shuffled(&cp, s)) == reference, "{name} barajado {s}");
        }
    }
}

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

// ------------------------------------------------------------ numeración canónica (protocolo)
//
// Por el protocolo (`run_job`, `run_job_and_track_staged`: el camino de la app) el trabajo se hace
// sobre una numeración CANÓNICA geométrica del patrón y los índices que salen se traducen al
// patrón de entrada. Así la figura, la cadena, el orden de capas y la pista son los MISMOS con
// cualquier numeración; solo cambian los índices de cara y de pliegue, que siguen apuntando al
// patrón que mandó el cliente. Aquí se comparan los resultados con esos índices pasados a
// GEOMETRÍA del patrón de cada entrada (centroide de cara, extremos de pliegue): si la traducción
// estuviera mal, las claves no casarían.

fn protocol_request(cp: &CreasePattern) -> figure_protocol::FigureRequest {
    figure_protocol::FigureRequest {
        protocol: figure_protocol::PROTOCOL,
        job: 1,
        cp: cp.clone(),
        work_cap: None,
        thickness: None,
    }
}

fn protocol_mesh(cp: &CreasePattern) -> figure_protocol::FigureMesh {
    let report = figure_protocol::run_job(&protocol_request(cp), |_, _| {}, || true).unwrap();
    match report.verdict {
        figure_protocol::FigureVerdict::Figure(m) => *m,
        other => panic!("sin figura: {other:?}"),
    }
}

fn protocol_track(cp: &CreasePattern, staged: engine::fold_track::StageMode) -> FoldTrack {
    let req = figure_protocol::TrackRequest {
        figure: protocol_request(cp),
        track: engine::fold_track::FoldTrackParams {
            staged,
            ..engine::fold_track::FoldTrackParams::default()
        },
    };
    let out = figure_protocol::run_job_and_track_staged(&req, |_| {}, |_| {}, |_, _| {}, || true)
        .expect("sin cancelar");
    out.track.expect("hay figura y pista")
}

fn geo_key(p: nalgebra::Point2<f64>) -> Key {
    ((p.x * 1e9).round() as i64, (p.y * 1e9).round() as i64)
}

/// Claves geométricas de las caras y de los pliegues del patrón CONVEXIFICADO de `cp` (con la
/// numeración de `cp`: la que prometen los índices del protocolo).
fn input_keys(cp: &CreasePattern) -> (Vec<Key>, Vec<Seg>) {
    let conv = engine::flat_diagnosis::convexify(cp, 1.94e-7).expect("convexificable");
    let faces = conv
        .faces
        .iter()
        .map(|f| {
            let n = f.vertices.len() as f64;
            let (x, y) = f.vertices.iter().fold((0.0, 0.0), |(x, y), &v| {
                (x + conv.vertices[v].position.x, y + conv.vertices[v].position.y)
            });
            geo_key(nalgebra::Point2::new(x / n, y / n))
        })
        .collect();
    let creases = conv
        .creases
        .iter()
        .map(|c| {
            let (a, b) =
                (geo_key(conv.vertices[c.v0].position), geo_key(conv.vertices[c.v1].position));
            (a.min(b), a.max(b))
        })
        .collect();
    (faces, creases)
}

/// La malla de la figura con sus índices de cara pasados a geometría del patrón de entrada.
type GeoMesh = (figure_protocol::FigureMesh, Vec<Key>, BTreeMap<Key, bool>);

fn geo_mesh(cp: &CreasePattern) -> GeoMesh {
    let (fk, _) = input_keys(cp);
    let mut m = protocol_mesh(cp);
    let faces: Vec<Key> = m.triangles.iter().map(|t| fk[t[0] as usize]).collect();
    let flipped: BTreeMap<Key, bool> =
        m.face_flipped.iter().enumerate().map(|(f, &b)| (fk[f], b)).collect();
    for t in &mut m.triangles {
        t[0] = 0;
    }
    m.face_flipped.clear();
    m.notes.clear();
    (m, faces, flipped)
}

/// La pista con sus índices de cara y de pliegue pasados a geometría del patrón de entrada.
#[derive(Debug, PartialEq)]
struct GeoTrack {
    track: FoldTrack,
    tri_face: Vec<Key>,
    milestones: Vec<(Vec<Seg>, Vec<Key>)>,
    failure: Option<(Vec<Seg>, Vec<Key>)>,
    stuck: Vec<Seg>,
}

fn geo_track(cp: &CreasePattern, track: FoldTrack) -> GeoTrack {
    use engine::fold_track::{TrackLimit, TrackStatus as S};
    let (fk, ck) = input_keys(cp);
    let mut track = track;
    let tri_face = track.tri_face.iter().map(|&f| fk[f as usize]).collect();
    track.tri_face.clear();
    let geo = |creases: &mut Vec<u32>, faces: &mut Vec<u32>| {
        let out = (
            creases.iter().map(|&c| ck[c as usize]).collect::<Vec<_>>(),
            faces.iter().map(|&f| fk[f as usize]).collect::<Vec<_>>(),
        );
        creases.clear();
        faces.clear();
        out
    };
    let milestones =
        track.metrics.milestones.iter_mut().map(|m| geo(&mut m.creases, &mut m.faces)).collect();
    let failure = track.metrics.failure.as_mut().map(|f| geo(&mut f.creases, &mut f.faces));
    let stuck = match &mut track.status {
        S::Partial { reason: TrackLimit::Blocked { stuck_creases, .. } }
        | S::Unavailable { reason: TrackLimit::Blocked { stuck_creases, .. } } => {
            let s = stuck_creases.iter().map(|&c| ck[c as usize]).collect();
            stuck_creases.clear();
            s
        }
        _ => Vec::new(),
    };
    GeoTrack { track, tri_face, milestones, failure, stuck }
}

/// La Miura 4x4 plegada solo hasta su hito de 12 pliegues (la asignación de ese hito): una pista
/// por etapas COMPLETA de 3 etapas simples en ~0,1 s.
fn miura_12() -> CreasePattern {
    let miura = generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap();
    let (conv, fig) = figure_of(&miura);
    let chain = chain_of(&conv, &fig);
    let mut out = conv.clone();
    for (c, a) in out.creases.iter_mut().zip(&chain.milestones[3].assignment) {
        c.assignment = *a;
        c.target_fold_angle = match a {
            engine::cp::CreaseAssignment::Mountain => -std::f64::consts::PI,
            engine::cp::CreaseAssignment::Valley => std::f64::consts::PI,
            _ => 0.0,
        };
    }
    out
}

/// Numeraciones de prueba: el patrón tal cual, por el documento y `shuffles` barajados.
fn numberings(cp: &CreasePattern, shuffles: u64) -> Vec<(String, CreasePattern)> {
    let mut out = vec![("documento".to_string(), via_document(cp))];
    for s in 1..=shuffles {
        out.push((format!("barajada {s}"), shuffled(cp, s)));
    }
    out
}

/// GARANTIZA: por el protocolo, la figura de la grulla (FOLD directo, documento y 6 barajados) y
/// la de la Miura 4x4 y los waterbomb 3 y 5 (documento y 5 barajados) es la MISMA: mismos nodos
/// (alturas = orden de capas), triángulos y volteos; los barajados, además, bit a bit (puntos y
/// estirado). Solo cambian los índices de cara, que apuntan al patrón de cada entrada. Antes la
/// grulla por el documento daba otro orden de capas (12 de 838 pares) y el desarrollo plano partía
/// de otra cara.
#[test]
fn la_figura_por_el_protocolo_no_depende_de_la_numeracion() {
    let crane = crane();
    let cases = [
        ("grulla", crane, 6),
        (
            "miura 4x4",
            generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap(),
            5,
        ),
        ("waterbomb 3", generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap(), 5),
        ("waterbomb 5", generators::waterbomb(5, 1.0).unwrap().to_crease_pattern().unwrap(), 5),
    ];
    for (name, cp, shuffles) in cases {
        let reference = geo_mesh(&cp);
        for (how, other) in numberings(&cp, shuffles) {
            let got = geo_mesh(&other);
            assert!(got.1 == reference.1, "{name} {how}: otras caras por triangulo");
            assert!(got.2 == reference.2, "{name} {how}: otros volteos");
            assert_eq!(got.0.nodes, reference.0.nodes, "{name} {how}: otros nodos o capas");
            assert_eq!(got.0.triangles, reference.0.triangles, "{name} {how}: otros triangulos");
            let worst = got
                .0
                .points
                .iter()
                .zip(&reference.0.points)
                .map(|(p, q)| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()))
                .fold(0.0, f64::max);
            if !same_bits(&other, &cp) {
                // El documento deja vértices a un ulp de los de la entrada: la misma figura
                // (nodos, alturas, triángulos, volteos idénticos), con puntos que difieren en el
                // redondeo de los cruces del overlay. MEDIDO en la grulla: 2,0e-12 (papel de lado
                // 1); el tope deja 50 veces de margen, muy por debajo de la tolerancia plana.
                eprintln!("{name} {how}: puntos a {worst:.1e} como mucho");
                assert!(worst < 1e-10, "{name} {how}: puntos a {worst:e}");
                continue;
            }
            assert!(got.0 == reference.0, "{name} {how}: otra malla (puntos a {worst:e})");
        }
    }
}

/// ¿Tienen `a` y `b` los mismos vértices, bit a bit, como conjunto?
fn same_bits(a: &CreasePattern, b: &CreasePattern) -> bool {
    let set = |cp: &CreasePattern| {
        let mut v: Vec<(u64, u64)> =
            cp.vertices.iter().map(|v| (v.position.x.to_bits(), v.position.y.to_bits())).collect();
        v.sort_unstable();
        v
    };
    set(a) == set(b)
}

/// GARANTIZA: por el protocolo, la pista POR ETAPAS de la Miura (la de 12 pliegues, completa en 3
/// etapas, y la 4x4 entera, que se bloquea) y de los waterbomb 3 (parcial, 12 hitos) y 5 (se
/// bloquea) con el documento y barajados es
/// la MISMA bit a bit (fotogramas, malla, métricas, hitos, fallo) salvo la traducción de índices:
/// cada pliegue y cada cara de los hitos, del fallo y de `tri_face` es, en el patrón de su
/// entrada, el mismo pliegue y la misma cara geométricos.
#[test]
fn la_pista_por_etapas_por_el_protocolo_no_depende_de_la_numeracion() {
    use engine::fold_track::StageMode;
    // La Miura de 12 pliegues NO pasa por el documento: el editor quita sus 12 pliegues `Flat` (los
    // que el hito deja sin plegar) y queda otro patrón (19 vértices, 22 pliegues, 4 caras). El
    // waterbomb 5 cuesta ~20 s por pista: documento y un barajado.
    for (name, cp, document, shuffles) in [
        ("miura 12 pliegues", miura_12(), false, 5),
        (
            "miura 4x4",
            generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap(),
            true,
            5,
        ),
        (
            "waterbomb 3",
            generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap(),
            true,
            5,
        ),
        (
            "waterbomb 5",
            generators::waterbomb(5, 1.0).unwrap().to_crease_pattern().unwrap(),
            true,
            1,
        ),
    ] {
        let t0 = Instant::now();
        let reference = geo_track(&cp, protocol_track(&cp, StageMode::Always));
        eprintln!(
            "{name}: {:?}, {} hitos, {:.1} s",
            reference.track.status,
            reference.milestones.len(),
            t0.elapsed().as_secs_f64()
        );
        for (how, other) in numberings(&cp, shuffles).into_iter().skip(usize::from(!document)) {
            let got = geo_track(&other, protocol_track(&other, StageMode::Always));
            assert!(got.milestones == reference.milestones, "{name} {how}: otra cadena");
            assert!(got.failure == reference.failure, "{name} {how}: otro fallo");
            assert!(got.stuck == reference.stuck, "{name} {how}: otros atascados");
            assert!(got.tri_face == reference.tri_face, "{name} {how}: otras caras");
            assert!(got.track == reference.track, "{name} {how}: otra pista");
        }
    }
}

/// GARANTIZA (ida y vuelta de la traducción): los índices que recibe el cliente se refieren al
/// patrón de ENTRADA. En una Miura barajada, cada triángulo de la pista cae dentro de la cara que
/// dice su `tri_face` (en el papel) y los pliegues de cada hito son pliegues M/V del patrón de
/// entrada.
#[test]
fn los_indices_del_protocolo_se_refieren_al_patron_de_entrada() {
    use engine::fold_track::StageMode;
    let cp = shuffled(&miura_12(), 3);
    let track = protocol_track(&cp, StageMode::Always);
    assert_eq!(track.status, TrackStatus::Complete);
    assert_eq!(track.tri_face.len(), track.triangles.len());
    for (t, &f) in track.triangles.iter().zip(&track.tri_face) {
        let c = t.iter().fold((0.0, 0.0), |(x, y), &n| {
            let p = track.paper[n as usize];
            (x + f64::from(p[0]) / 3.0, y + f64::from(p[1]) / 3.0)
        });
        let vs = &cp.faces[f as usize].vertices;
        let area2 = |a: nalgebra::Point2<f64>, b: nalgebra::Point2<f64>| {
            (b.x - a.x) * (c.1 - a.y) - (b.y - a.y) * (c.0 - a.x)
        };
        let signs: Vec<f64> = (0..vs.len())
            .map(|k| {
                area2(cp.vertices[vs[k]].position, cp.vertices[vs[(k + 1) % vs.len()]].position)
            })
            .collect();
        let inside = signs.iter().all(|&s| s >= -1e-6) || signs.iter().all(|&s| s <= 1e-6);
        assert!(inside, "triangulo fuera de su cara {f}");
    }
    assert!(track.metrics.milestones.len() >= 3);
    for m in &track.metrics.milestones {
        for &c in &m.creases {
            assert!(cp.creases[c as usize].assignment.is_fold(), "pliegue {c} no es M/V");
        }
        for &f in &m.faces {
            assert!((f as usize) < cp.faces.len());
        }
    }
}

/// MEDIDA y GARANTÍA (lenta, ~4 min): la grulla COMPLETA por el protocolo con el FOLD directo y
/// 5 barajados da la misma pista bit a bit (salvo la traducción de índices): `Complete`, 10
/// hitos. Por el documento (vértices a un ulp), la misma cadena y la misma malla, `Complete`.
#[test]
#[ignore = "lenta (~4 min): siete pistas completas de la grulla"]
fn la_pista_de_la_grulla_por_el_protocolo_no_depende_de_la_numeracion() {
    use engine::fold_track::StageMode;
    let crane = crane();
    let t0 = Instant::now();
    let reference = geo_track(&crane, protocol_track(&crane, StageMode::Auto));
    let m = &reference.track.metrics;
    eprintln!(
        "directa: {:.1} s; {:?}; {} hitos; {} fotogramas; marcados {}; final {}; empalme {:.3e}; \
         estirado p99 {:.3e}; salto {:.3e}",
        t0.elapsed().as_secs_f64(),
        reference.track.status,
        m.milestones.len(),
        m.frames,
        m.pen_frames,
        m.pen_end,
        m.seam_max,
        m.strain_motion_p99_max,
        m.disp_max
    );
    eprintln!("fallo: {:?}; unidades por etapa {:?}", m.failure, m.stage_units);
    assert_eq!(reference.track.status, TrackStatus::Complete);
    assert_eq!(m.milestones.len(), 10);
    for (how, other) in numberings(&crane, 5) {
        let t0 = Instant::now();
        let got = geo_track(&other, protocol_track(&other, StageMode::Auto));
        let g = &got.track.metrics;
        eprintln!(
            "{how}: {:.1} s; {:?}; {} fotogramas; marcados {}; final {}; empalme {:.3e}; \
             estirado p99 {:.3e}; salto {:.3e}",
            t0.elapsed().as_secs_f64(),
            got.track.status,
            g.frames,
            g.pen_frames,
            g.pen_end,
            g.seam_max,
            g.strain_motion_p99_max,
            g.disp_max
        );
        assert!(got.milestones == reference.milestones, "{how}: otra cadena");
        assert!(got.tri_face == reference.tri_face, "{how}: otras caras");
        assert_eq!(got.track.triangles, reference.track.triangles, "{how}: otra malla");
        if same_bits(&other, &crane) {
            assert!(got.track == reference.track, "{how}: otra pista");
        } else {
            // el documento: los mismos hitos y la misma malla; la pista, la de unas coordenadas
            // a un ulp, calculada aparte (no bit a bit)
            assert_eq!(got.track.status, TrackStatus::Complete, "{how}");
            assert_eq!(g.pen_end, 0, "{how}");
        }
    }
}

/// GARANTIZA: la etapa de la cabeza (del hito de 102 pliegues al de 94, INVERTIDA, la primera
/// que se calcula) llega con la barajada 5. MEDIDO: el afinado acababa a 1,4e-2·D del hito, por
/// encima del tope de distancia que tenía el acercamiento (1e-2·D), y la pista entera salía
/// `Unavailable`. El tope era una distancia; ahora el criterio es FÍSICO: el acercamiento vale si
/// el papel se mueve casi sin estirarse (aquí, p99 1,2e-3). ~45 s.
#[test]
fn la_etapa_de_la_cabeza_de_la_grulla_llega_con_la_barajada_5() {
    let tr = crane_stage(&shuffled(&crane(), 5), 94);
    let m = &tr.metrics;
    assert_eq!(tr.status, TrackStatus::Complete, "{:?}", m.failure);
    assert!(m.disp_max <= CONTINUITY_MAX, "salto {}", m.disp_max);
    assert!(m.strain_motion_p99_max < 5e-3, "estirado {}", m.strain_motion_p99_max);
}
