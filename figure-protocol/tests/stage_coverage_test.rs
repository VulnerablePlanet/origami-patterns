//! COBERTURA de la pista por etapas (cambio `estado-plano-con-capas`, lote «etapas en cualquier
//! patrón»): un corpus de patrones —generados del repo, la grulla, el corpus local del usuario y
//! bases clásicas hechas a mano— por el camino del PROTOCOLO (`run_job_and_track_staged`, como la
//! app), con la política de producción (`StageMode::Auto`) y forzada a etapas (`Always`).
//!
//! Todo `#[ignore]` (minutos): es un ARNÉS de medida, no una garantía. Variables:
//!
//! * `COBERTURA_SOLO=grulla,miura_4x4`: solo esos patrones (por nombre);
//! * `COBERTURA_MODO=auto|always|both` (por defecto `both`);
//! * `COBERTURA_OUT=ruta`: además de imprimir, añade las filas a ese archivo.
//!
//! Por cada patrón y modo: veredicto, hitos y tipos de operación, etapa y motivo del fallo,
//! tiempo, fotogramas, fotogramas marcados y estirado propio p99.

use editor_core::document::EditorDocument;
use editor_core::generators;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_figure::{
    FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
};
use engine::flat_milestones::{ChainEnd, MilestoneJob, MilestoneParams, MilestoneStep};
use engine::fold_track::{FoldTrack, FoldTrackParams, OperationKind, StageMode, TrackStatus};
use engine::planar::SegmentAssignment;
use figure_protocol::{FigureRequest, TrackRequest, PROTOCOL};
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

// ------------------------------------------------------------------ patrones

fn doc_cp(doc: Result<EditorDocument, impl std::fmt::Debug>) -> Option<CreasePattern> {
    doc.ok()?.to_crease_pattern().ok()
}

fn fold_file(path: PathBuf) -> Option<CreasePattern> {
    let text = std::fs::read_to_string(&path).ok()?;
    formats::fold::from_fold(&text).ok().map(|o| o.cp)
}

fn corpus_dir() -> PathBuf {
    std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0"))
}

/// Un segmento del papel: sus dos extremos.
type Seg = ((f64, f64), (f64, f64));

/// Un patrón hecho a mano: segmentos en un cuadrado de lado 1 cuya asignación M/V se BUSCA (la
/// primera, en orden binario, que pasa Maekawa y da figura certificada). Así la base pliega plano
/// de verdad sin depender de una asignación escrita a mano.
fn handmade(segs: &[Seg]) -> Option<CreasePattern> {
    let k = segs.len();
    assert!(k <= 16, "demasiados segmentos para buscar la asignación");
    for mask in 0u32..(1 << k) {
        let mut doc = EditorDocument::new(1.0, 4).ok()?;
        for (i, (a, b)) in segs.iter().enumerate() {
            let asg = if (mask >> i) & 1 == 1 {
                SegmentAssignment::Mountain
            } else {
                SegmentAssignment::Valley
            };
            doc.add_crease(*a, *b, asg).ok()?;
        }
        let Ok(cp) = doc.to_crease_pattern() else { continue };
        if !maekawa(&cp) {
            continue;
        }
        if certified(&cp).is_some() {
            return Some(cp);
        }
    }
    None
}

fn maekawa(cp: &CreasePattern) -> bool {
    let n = cp.vertices.len();
    let (mut d, mut c, mut border) = (vec![0i32; n], vec![0i32; n], vec![false; n]);
    for cr in &cp.creases {
        for v in [cr.v0, cr.v1] {
            match cr.assignment {
                CreaseAssignment::Mountain => {
                    d[v] += 1;
                    c[v] += 1;
                }
                CreaseAssignment::Valley => {
                    d[v] -= 1;
                    c[v] += 1;
                }
                CreaseAssignment::Border | CreaseAssignment::Cut => border[v] = true,
                _ => {}
            }
        }
    }
    (0..n).all(|v| border[v] || c[v] == 0 || d[v].abs() == 2)
}

fn certified(cp: &CreasePattern) -> Option<(CreasePattern, FinalFigure)> {
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    let convex = job.convex_input()?.clone();
    match job.into_outcome()? {
        FinalFigureOutcome::Figure(f) => Some((convex, *f)),
        _ => None,
    }
}

/// tan(22,5°): las bisectrices de las bases de 22,5°.
const T: f64 = std::f64::consts::SQRT_2 - 1.0;

/// Las bases clásicas pequeñas, en el cuadrado unidad.
fn handmade_patterns() -> Vec<(&'static str, Option<CreasePattern>)> {
    let o = (0.5, 0.5);
    let (a, b, c, d) = ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0));
    // base pez: dos orejas de conejo sobre la diagonal AC; P y Q, incentros de ABC y ACD
    let r = 1.0 - std::f64::consts::FRAC_1_SQRT_2; // inradio de un triángulo rectángulo de cateto 1
    let p = (1.0 - r, r);
    let q = (r, 1.0 - r);
    // giro de un cuadrado (square twist): rombo central y pliegues paralelos a los lados
    let s = 0.2;
    let (tb, tr, tt, tl) = ((0.5, 0.5 - s), (0.5 + s, 0.5), (0.5, 0.5 + s), (0.5 - s, 0.5));
    vec![
        ("mano_un_pliegue", handmade(&[((0.5, 0.0), (0.5, 1.0))])),
        (
            "mano_cuartos",
            handmade(&[((0.5, 0.0), o), (o, (0.5, 1.0)), ((0.0, 0.5), o), (o, (1.0, 0.5))]),
        ),
        ("mano_escalon", handmade(&[((0.4, 0.0), (0.4, 1.0)), ((0.6, 0.0), (0.6, 1.0))])),
        (
            "mano_zigzag_5",
            handmade(&[
                ((1.0 / 6.0, 0.0), (1.0 / 6.0, 1.0)),
                ((2.0 / 6.0, 0.0), (2.0 / 6.0, 1.0)),
                ((3.0 / 6.0, 0.0), (3.0 / 6.0, 1.0)),
                ((4.0 / 6.0, 0.0), (4.0 / 6.0, 1.0)),
                ((5.0 / 6.0, 0.0), (5.0 / 6.0, 1.0)),
            ]),
        ),
        ("mano_base_cometa", handmade(&[(a, c), (a, (1.0, T)), (a, (T, 1.0))])),
        (
            "mano_base_preliminar",
            handmade(&[
                ((0.5, 0.0), o),
                (o, (0.5, 1.0)),
                ((0.0, 0.5), o),
                (o, (1.0, 0.5)),
                (a, o),
                (o, c),
            ]),
        ),
        (
            "mano_base_bomba",
            handmade(&[(a, o), (o, c), (b, o), (o, d), ((0.0, 0.5), o), (o, (1.0, 0.5))]),
        ),
        (
            "mano_base_pez",
            handmade(&[
                (a, o),
                (o, c),
                (a, p),
                (c, p),
                (b, p),
                (p, o),
                (a, q),
                (c, q),
                (d, q),
                (q, o),
            ]),
        ),
        (
            "mano_giro_cuadrado",
            handmade(&[
                (tb, tr),
                (tr, tt),
                (tt, tl),
                (tl, tb),
                (tb, (0.5, 0.0)),
                (tb, (1.0, 0.5 - s)),
                (tr, (1.0, 0.5)),
                (tr, (0.5 + s, 1.0)),
                (tt, (0.5, 1.0)),
                (tt, (0.0, 0.5 + s)),
                (tl, (0.0, 0.5)),
                (tl, (0.5 - s, 0.0)),
            ]),
        ),
    ]
}

/// La base pájaro: el hito 1 de la cadena de la grulla (su colapso), como patrón propio.
fn bird_base(crane: &CreasePattern) -> Option<CreasePattern> {
    let (cp, fig) = certified(crane)?;
    let mut job = MilestoneJob::new(&cp, &fig, MilestoneParams::default()).ok()?;
    while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
    let chain = job.into_outcome()?;
    let mut out = cp.clone();
    for (c, a) in out.creases.iter_mut().zip(&chain.milestones.get(1)?.assignment) {
        c.assignment = *a;
        c.target_fold_angle = match a {
            CreaseAssignment::Mountain => -std::f64::consts::PI,
            CreaseAssignment::Valley => std::f64::consts::PI,
            _ => 0.0,
        };
    }
    Some(out)
}

fn corpus() -> Vec<(String, Option<CreasePattern>)> {
    let mut out: Vec<(String, Option<CreasePattern>)> = Vec::new();
    for (c, r) in [(2, 2), (3, 3), (4, 4), (4, 2)] {
        out.push((format!("miura_{c}x{r}"), doc_cp(generators::miura(c, r, 0.9, 0.6, 0.5))));
    }
    for n in [1, 2, 3, 5] {
        out.push((format!("waterbomb_{n}"), doc_cp(generators::waterbomb(n, 1.0))));
    }
    out.push(("acordeon_4".into(), doc_cp(generators::accordion(4, 1, 4, 1.0))));
    out.push(("acordeon_8".into(), doc_cp(generators::accordion(8, 2, 6, 1.0))));
    for legs in [3, 4, 5, 6] {
        out.push((format!("tree_star_{legs}"), doc_cp(generators::tree_star(legs, 1.0))));
    }
    out.push(("tree_design_4".into(), doc_cp(generators::tree_design(4, 1.0, 4.0))));
    let crane =
        fold_file(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold")));
    out.push(("base_pajaro".into(), crane.as_ref().and_then(bird_base)));
    out.push(("grulla".into(), crane));
    for (name, cp) in handmade_patterns() {
        out.push((name.into(), cp));
    }
    for name in ["genericman16", "bookman", "hutao", "dragon_drop_cp"] {
        out.push((name.into(), fold_file(corpus_dir().join(format!("{name}.fold")))));
    }
    out
}

// ------------------------------------------------------------------ medida

fn op_letter(k: OperationKind) -> char {
    match k {
        OperationKind::Simple => 'S',
        OperationKind::Inverted => 'I',
        OperationKind::Collapse => 'C',
    }
}

fn short_status(s: &TrackStatus) -> String {
    let lim = |l: &engine::fold_track::TrackLimit| {
        let t = format!("{l:?}");
        let head: String = t.chars().take_while(|c| *c != ' ' && *c != '(').collect();
        match l {
            engine::fold_track::TrackLimit::Blocked { rms_to_plane, stuck_creases } => {
                format!("Blocked(rms {rms_to_plane:.2e}, {} atascados)", stuck_creases.len())
            }
            engine::fold_track::TrackLimit::BudgetExhausted { t_reached } => {
                format!("Budget(t {t_reached:.2})")
            }
            engine::fold_track::TrackLimit::TooExpensive { t_reached, .. } => {
                format!("TooExpensive(t {t_reached:.2})")
            }
            engine::fold_track::TrackLimit::Discontinuous { disp_max } => {
                format!("Discontinuous({disp_max:.2e})")
            }
            _ => head,
        }
    };
    match s {
        TrackStatus::Complete => "Complete".into(),
        TrackStatus::Partial { reason } => format!("Partial {}", lim(reason)),
        TrackStatus::Unavailable { reason } => format!("Unavailable {}", lim(reason)),
    }
}

/// La cadena de hitos (diagnóstico, sin el protocolo): pliegues por hito, operaciones y final.
fn chain_summary(cp: &CreasePattern) -> String {
    let Some((convex, fig)) = certified(cp) else { return "sin figura".into() };
    let t0 = Instant::now();
    let Ok(mut job) = MilestoneJob::new(&convex, &fig, MilestoneParams::default()) else {
        return "sin desarrollo plano".into();
    };
    while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
    let Some(chain) = job.into_outcome() else { return "sin cadena".into() };
    let folded: Vec<usize> = chain.milestones.iter().map(|m| m.folded().len()).collect();
    let ops: String =
        chain.milestones.iter().filter_map(|m| m.op.as_ref().map(|o| op_letter(o.kind))).collect();
    let end = match &chain.end {
        ChainEnd::Paper => "papel".to_string(),
        ChainEnd::Collapse { folded } => format!("colapso {}", folded.len()),
        ChainEnd::Stopped { folded, reason } => format!("parada {} ({reason:?})", folded.len()),
    };
    format!(
        "hitos {folded:?} ops {ops} fin {end}; {} realizaciones, {} u, {:.2} s",
        chain.realizations,
        chain.units,
        t0.elapsed().as_secs_f64()
    )
}

fn run_protocol(cp: &CreasePattern, staged: StageMode) -> (Option<FoldTrack>, bool, f64) {
    let req = TrackRequest {
        figure: FigureRequest {
            protocol: PROTOCOL,
            job: 1,
            cp: cp.clone(),
            work_cap: None,
            thickness: None,
        },
        track: FoldTrackParams { staged, ..FoldTrackParams::default() },
    };
    let t0 = Instant::now();
    let out = figure_protocol::run_job_and_track_staged(&req, |_| {}, |_| {}, |_, _| {}, || true)
        .expect("sin cancelar");
    let figure = matches!(out.report.verdict, figure_protocol::FigureVerdict::Figure(_));
    (out.track, figure, t0.elapsed().as_secs_f64())
}

fn row(name: &str, mode: &str, track: Option<&FoldTrack>, figure: bool, secs: f64) -> String {
    let Some(t) = track else {
        let why = if figure { "sin pista" } else { "NO PLIEGA PLANO (sin figura)" };
        return format!("| {name} | {mode} | {why} | | | | {secs:.1} | | | | |");
    };
    let m = &t.metrics;
    let ops: String = m.milestones.iter().filter_map(|h| h.op.map(op_letter)).collect();
    let folded: Vec<u32> = m.milestones.iter().map(|h| h.folded).collect();
    let fail = m.failure.as_ref().map_or(String::new(), |f| {
        format!(
            "etapa {}/{} {:?} {:?} ({} pliegues, {} caras)",
            f.stage,
            f.stages,
            f.kind,
            f.op,
            f.creases.len(),
            f.faces.len()
        )
    });
    format!(
        "| {name} | {mode} | {} | {} | {ops} {folded:?} | {fail} | {secs:.1} | {} | {} | {:.2e} | {} |",
        short_status(&t.status),
        m.stages,
        t.frame_count(),
        m.pen_frames,
        m.strain_motion_p99_max.max(if m.stages == 0 { m.strain_p99_max } else { 0.0 }),
        m.work_units,
    )
}

#[test]
#[ignore = "medida (minutos): cobertura de la pista por etapas en todo el corpus"]
fn cobertura_por_etapas() {
    let solo: Option<Vec<String>> = std::env::var("COBERTURA_SOLO")
        .ok()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    let modo = std::env::var("COBERTURA_MODO").unwrap_or_else(|_| "both".into());
    let modes: Vec<(&str, StageMode)> = match modo.as_str() {
        "auto" => vec![("Auto", StageMode::Auto)],
        "always" => vec![("Always", StageMode::Always)],
        _ => vec![("Auto", StageMode::Auto), ("Always", StageMode::Always)],
    };
    let mut out_file = std::env::var_os("COBERTURA_OUT").map(|p| {
        std::fs::OpenOptions::new().create(true).append(true).open(p).expect("archivo de salida")
    });
    let mut emit = |line: String| {
        println!("{line}");
        if let Some(f) = out_file.as_mut() {
            writeln!(f, "{line}").unwrap();
            f.flush().unwrap();
        }
    };
    emit(
        "| patron | modo | veredicto | etapas | ops [pliegues por hito] | fallo | s | fotogramas | marcados | estirado p99 | unidades |"
            .into(),
    );
    emit("|---|---|---|---|---|---|---|---|---|---|---|".into());
    for (name, cp) in corpus() {
        if solo.as_ref().is_some_and(|s| !s.contains(&name)) {
            continue;
        }
        let Some(cp) = cp else {
            emit(format!("| {name} | - | SALTADO (no se pudo construir o leer) | | | | | | | | |"));
            continue;
        };
        for (mname, mode) in &modes {
            let (track, figure, secs) = run_protocol(&cp, *mode);
            emit(row(&name, mname, track.as_ref(), figure, secs));
        }
        if figure_ok(&cp) {
            emit(format!("|   cadena {name} | | {} | | | | | | | | |", chain_summary(&cp)));
        }
    }
}

fn figure_ok(cp: &CreasePattern) -> bool {
    certified(cp).is_some()
}

/// La cadena con los hitos `lo + 1..=hi − 1` quitados: la etapa `lo` va de un tirón del hito `lo`
/// al `hi` (como un colapso).
fn fused_chain(
    chain: &engine::flat_milestones::MilestoneChain,
    lo: usize,
    hi: usize,
) -> engine::flat_milestones::MilestoneChain {
    let mut out = chain.clone();
    let creases: Vec<usize> = chain.milestones[hi]
        .folded()
        .into_iter()
        .filter(|&c| !chain.milestones[lo].assignment[c].is_fold())
        .collect();
    out.milestones.drain(lo + 1..hi);
    out.milestones[lo].op = Some(engine::flat_milestones::Operation {
        kind: OperationKind::Collapse,
        crease: creases.first().copied().unwrap_or(0),
        creases,
        faces: Vec::new(),
        flipped: Vec::new(),
        n: [0.0, 0.0],
        o: 0.0,
    });
    out
}

fn probe(
    convex: &CreasePattern,
    fig: &FinalFigure,
    chain: engine::flat_milestones::MilestoneChain,
    i: usize,
) -> String {
    let t0 = Instant::now();
    let mut job = engine::fold_track::FoldTrackJob::probe_stage(convex, fig, chain, i);
    while let engine::fold_track::TrackStep::Running { .. } = job.step(u64::MAX) {}
    let tr = job.into_outcome().unwrap();
    format!(
        "{} {:.1}s {}u estirado {:.1e}",
        short_status(&tr.status),
        t0.elapsed().as_secs_f64(),
        tr.metrics.work_units,
        tr.metrics.strain_motion_p99_max
    )
}

/// MEDIDA: cada etapa de la cadena sola (sonda) y, para cada una que no llega, la misma etapa
/// FUSIONADA con la siguiente menos plegada y fusionada hasta el papel.
#[test]
#[ignore = "medida: sondas por etapa del corpus"]
fn sondas_por_etapa() {
    let solo: Option<Vec<String>> = std::env::var("COBERTURA_SOLO")
        .ok()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    for (name, cp) in corpus() {
        if solo.as_ref().is_some_and(|s| !s.contains(&name)) {
            continue;
        }
        let Some(cp) = cp else { continue };
        let Some((convex, fig)) = certified(&cp) else { continue };
        let Ok(mut job) = MilestoneJob::new(&convex, &fig, MilestoneParams::default()) else {
            continue;
        };
        while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
        let chain = job.into_outcome().unwrap();
        let n = chain.milestones.len() - 1;
        println!("== {name}: {n} etapas");
        // `COBERTURA_ETAPA=6`: solo esa etapa (1 = la primera de la barra), sin fusiones
        let only: Option<usize> =
            std::env::var("COBERTURA_ETAPA").ok().and_then(|v| v.parse().ok());
        for i in (0..n).rev() {
            if let Some(e) = only {
                if e != i + 1 {
                    continue;
                }
                let r = probe(&convex, &fig, chain.clone(), i);
                println!("   etapa {}: {r}", i + 1);
                continue;
            }
            let kind = chain.operation(i).map(|o| op_letter(o.kind)).unwrap_or('-');
            let from = chain.milestones[i].folded().len();
            let to = chain.milestones[i + 1].folded().len();
            let r = probe(&convex, &fig, chain.clone(), i);
            println!("   etapa {} {kind} {from}->{to}: {r}", i + 1);
            if !r.starts_with("Complete") {
                if i > 0 {
                    let f = fused_chain(&chain, i - 1, i + 1);
                    println!("      fusion {}..{}: {}", i, i + 1, probe(&convex, &fig, f, i - 1));
                }
                if i > 1 {
                    let f = fused_chain(&chain, 0, i + 1);
                    println!("      fusion 0..{}: {}", i + 1, probe(&convex, &fig, f, 0));
                }
            }
        }
    }
}

/// MEDIDA: solo la cadena de hitos de cada patrón (rápida).
#[test]
#[ignore = "medida: cadenas de hitos del corpus"]
fn solo_cadenas() {
    let solo: Option<Vec<String>> = std::env::var("COBERTURA_SOLO")
        .ok()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    for (name, cp) in corpus() {
        if solo.as_ref().is_some_and(|s| !s.contains(&name)) {
            continue;
        }
        let Some(cp) = cp else { continue };
        println!("== {name}: {}", chain_summary(&cp));
    }
}

/// EXPERIMENTO: en el hito del COLAPSO de un patrón (el primero tras el papel), ¿cuántas rectas
/// del PAPEL (pliegues plegados colineales en el patrón, no en el estado plegado) se pueden
/// desplegar enteras dejando un estado plano certificado? Si hay muchas, el colapso se puede
/// partir en subcolapsos.
#[test]
#[ignore = "experimento: rectas del papel desplegables en el colapso"]
fn experimento_rectas_del_papel_en_el_colapso() {
    let solo: Option<Vec<String>> = std::env::var("COBERTURA_SOLO")
        .ok()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    for (name, cp) in corpus() {
        if solo.as_ref().is_some_and(|s| !s.contains(&name)) {
            continue;
        }
        let Some(cp) = cp else { continue };
        let Some((convex, fig)) = certified(&cp) else { continue };
        let Ok(mut job) = MilestoneJob::new(&convex, &fig, MilestoneParams::default()) else {
            continue;
        };
        while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
        let chain = job.into_outcome().unwrap();
        if chain.milestones.len() < 2 {
            continue;
        }
        let m1 = &chain.milestones[1];
        let d = convex
            .vertices
            .iter()
            .map(|v| v.position.coords.norm())
            .fold(0.0f64, f64::max)
            .max(1e-12);
        // rectas del papel: normal canónica y desplazamiento, cuantizados
        let mut lines: std::collections::BTreeMap<(i64, i64, i64), Vec<usize>> = Default::default();
        for c in m1.folded() {
            let cr = &convex.creases[c];
            let (p, q) = (convex.vertices[cr.v0].position, convex.vertices[cr.v1].position);
            let mut u = q - p;
            u /= u.norm();
            if u.x < -1e-12 || (u.x.abs() <= 1e-12 && u.y < 0.0) {
                u = -u;
            }
            let n = nalgebra::Vector2::new(-u.y, u.x);
            let o = n.dot(&p.coords) / d;
            let k =
                ((n.x * 1e6).round() as i64, (n.y * 1e6).round() as i64, (o * 1e6).round() as i64);
            lines.entry(k).or_default().push(c);
        }
        let t0 = Instant::now();
        let (mut maek, mut ok) = (0, 0);
        let mut sizes = Vec::new();
        for creases in lines.values() {
            let mut cp2 = convex.clone();
            for (c, a) in cp2.creases.iter_mut().zip(&m1.assignment) {
                c.assignment = *a;
                c.target_fold_angle = match a {
                    CreaseAssignment::Mountain => -std::f64::consts::PI,
                    CreaseAssignment::Valley => std::f64::consts::PI,
                    _ => 0.0,
                };
            }
            for &c in creases {
                cp2.creases[c].assignment = CreaseAssignment::Flat;
                cp2.creases[c].target_fold_angle = 0.0;
            }
            if !maekawa(&cp2) {
                continue;
            }
            maek += 1;
            if certified(&cp2).is_some() {
                ok += 1;
                sizes.push(creases.len());
            }
        }
        println!(
            "== {name}: colapso {} pliegues, {} rectas del papel, {maek} pasan Maekawa, {ok} \
             certificadas {sizes:?} ({:.1} s)",
            m1.folded().len(),
            lines.len(),
            t0.elapsed().as_secs_f64()
        );
    }
}
