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

// ------------------------------------------------------------ invertidas: lomo, mitades, costura

/// Ángulo (en el papel) de la dirección de `v` hacia `w`.
fn dir_angle(cp: &CreasePattern, v: usize, w: usize) -> f64 {
    let (p, q) = (cp.vertices[v].position, cp.vertices[w].position);
    (q.y - p.y).atan2(q.x - p.x)
}

fn other_end(cp: &CreasePattern, c: usize, v: usize) -> usize {
    let cr = &cp.creases[c];
    if cr.v0 == v {
        cr.v1
    } else {
        cr.v0
    }
}

/// ¿Son colineales en el papel dos pliegues que comparten el vértice `v` (y siguen recto)?
fn straight_through(cp: &CreasePattern, a: usize, b: usize, v: usize) -> bool {
    let da = dir_angle(cp, v, other_end(cp, a, v));
    let db = dir_angle(cp, v, other_end(cp, b, v));
    let d = (da - db).rem_euclid(std::f64::consts::TAU);
    (d - std::f64::consts::PI).abs() < 1e-6
}

/// Una fila del análisis estático de una invertida.
struct InvRow {
    stage: usize,
    from: usize,
    to: usize,
    flipped: usize,
    chains: usize,
    halves: Vec<String>,
    single_root: usize,
    total_halves: usize,
}

/// ANÁLISIS ESTÁTICO de la operación INVERTIDA de la etapa `i` (de `lo = i` a `hi = i + 1`), sobre
/// el hito MENOS plegado (la solapa sin invertir) y el patrón convexificado:
///
/// * LOMO: los pliegues de `X` que se voltean (`op.flipped`) y su continuación COLINEAL en el papel
///   fuera de `X`, mientras siga plegada en `lo` con la misma asignación (cadena; una por recta del
///   papel).
/// * MITADES de la solapa: a cada lado de la parte del lomo FUERA de `X`, las caras del resto
///   alcanzables desde las caras pegadas al lomo sin cruzar un pliegue plegado en `lo` (el sector
///   de papel de esa mitad).
/// * COSTURA de una mitad: los pliegues plegados en `lo` del borde de su sector que no son ni lomo
///   ni la recta del invertido. ¿Pasan todos por UN vértice (la raíz `A`)? ¿Están en una recta?
/// * CAPAS de una mitad: caras del resto apiladas (en `lo`) sobre el centro de la cara semilla, del
///   lado de la semilla respecto del pliegue del lomo (el orden de capas del hito).
/// * PLIEGUE TRANSITORIO: si la raíz tiene 3 pliegues plegados, la dirección única que la haría
///   plegable plano de grado 4 (Kawasaki) ¿cae dentro del sector de la mitad?
fn analyze_inverted(
    cp: &CreasePattern,
    chain: &engine::flat_milestones::MilestoneChain,
    i: usize,
) -> Option<InvRow> {
    use engine::flat_layers::math::unpair_key;
    let lo = &chain.milestones[i];
    let op = lo.op.as_ref()?;
    if op.kind != OperationKind::Inverted {
        return None;
    }
    let nv = cp.vertices.len();
    let nf = cp.faces.len();
    let fold = |c: usize| lo.assignment[c].is_fold();
    // incidencias
    let mut v_creases: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for (c, cr) in cp.creases.iter().enumerate() {
        v_creases[cr.v0].push(c);
        v_creases[cr.v1].push(c);
    }
    let key = |a: usize, b: usize| (a.min(b), a.max(b));
    let mut edge_crease: std::collections::HashMap<(usize, usize), usize> = Default::default();
    for (c, cr) in cp.creases.iter().enumerate() {
        edge_crease.insert(key(cr.v0, cr.v1), c);
    }
    let mut crease_faces: Vec<Vec<usize>> = vec![Vec::new(); cp.creases.len()];
    let mut face_creases: Vec<Vec<usize>> = vec![Vec::new(); nf];
    for (f, face) in cp.faces.iter().enumerate() {
        let k = face.vertices.len();
        for j in 0..k {
            let (a, b) = (face.vertices[j], face.vertices[(j + 1) % k]);
            if let Some(&c) = edge_crease.get(&key(a, b)) {
                crease_faces[c].push(f);
                face_creases[f].push(c);
            }
        }
    }
    let mut in_x = vec![false; nf];
    for &f in &op.faces {
        in_x[f] = true;
    }
    let line: std::collections::BTreeSet<usize> = op.creases.iter().copied().collect();
    // cadenas del lomo
    let mut spine_of: Vec<Option<usize>> = vec![None; cp.creases.len()];
    let mut chains: Vec<Vec<usize>> = Vec::new();
    for &c0 in &op.flipped {
        if spine_of[c0].is_some() {
            continue;
        }
        let id = chains.len();
        let mut chain_c = vec![c0];
        spine_of[c0] = Some(id);
        let mut k = 0;
        while k < chain_c.len() {
            let c = chain_c[k];
            k += 1;
            for v in [cp.creases[c].v0, cp.creases[c].v1] {
                for &c2 in &v_creases[v] {
                    if spine_of[c2].is_some() || !straight_through(cp, c, c2, v) {
                        continue;
                    }
                    let ok = if op.flipped.contains(&c2) {
                        true
                    } else {
                        fold(c2) && lo.assignment[c2] == lo.assignment[c0]
                    };
                    if ok {
                        spine_of[c2] = Some(id);
                        chain_c.push(c2);
                    }
                }
            }
        }
        chains.push(chain_c);
    }
    let center = |f: usize| {
        let vs = &cp.faces[f].vertices;
        let s =
            vs.iter().fold(nalgebra::Vector2::zeros(), |a, &v| a + cp.vertices[v].position.coords);
        nalgebra::Point2::from(s / vs.len() as f64)
    };
    let mut halves = Vec::new();
    let (mut single_root, mut total_halves) = (0, 0);
    for (id, cc) in chains.iter().enumerate() {
        // parte del lomo FUERA de X
        let out: Vec<usize> =
            cc.iter().copied().filter(|&c| crease_faces[c].iter().all(|&f| !in_x[f])).collect();
        if out.is_empty() {
            halves.push(format!("lomo {id}: sin parte fuera de X"));
            continue;
        }
        let c_ref = out[0];
        let (a, b) = (
            cp.vertices[cp.creases[c_ref].v0].position,
            cp.vertices[cp.creases[c_ref].v1].position,
        );
        let side = |f: usize| {
            let p = center(f);
            ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)).signum()
        };
        for sgn in [1.0, -1.0] {
            let seeds: Vec<usize> = out
                .iter()
                .flat_map(|&c| crease_faces[c].iter().copied())
                .filter(|&f| !in_x[f] && side(f) == sgn)
                .collect();
            if seeds.is_empty() {
                continue;
            }
            total_halves += 1;
            // el sector: sin cruzar pliegues plegados en `lo`
            let mut region = vec![false; nf];
            let mut stack = seeds.clone();
            for &f in &seeds {
                region[f] = true;
            }
            while let Some(f) = stack.pop() {
                for &c in &face_creases[f] {
                    if fold(c) {
                        continue;
                    }
                    for &g in &crease_faces[c] {
                        if !region[g] && !in_x[g] {
                            region[g] = true;
                            stack.push(g);
                        }
                    }
                }
            }
            let seam: Vec<usize> = (0..cp.creases.len())
                .filter(|&c| {
                    fold(c)
                        && spine_of[c].is_none()
                        && !line.contains(&c)
                        && crease_faces[c].iter().any(|&f| region[f])
                        && crease_faces[c].iter().any(|&f| !region[f])
                })
                .collect();
            // ¿un vértice común a toda la costura?
            let mut common: Option<std::collections::BTreeSet<usize>> = None;
            for &c in &seam {
                let s: std::collections::BTreeSet<usize> =
                    [cp.creases[c].v0, cp.creases[c].v1].into_iter().collect();
                common = Some(match common {
                    None => s,
                    Some(prev) => prev.intersection(&s).copied().collect(),
                });
            }
            // la raíz: un vértice común a toda la costura, mejor si está en el lomo
            let spine_v: std::collections::BTreeSet<usize> =
                cc.iter().flat_map(|&c| [cp.creases[c].v0, cp.creases[c].v1]).collect();
            let root: Option<usize> = common.and_then(|s| {
                s.iter().copied().find(|v| spine_v.contains(v)).or_else(|| s.into_iter().next())
            });
            // ¿en una recta?
            let collinear = seam.len() >= 2 && {
                let c0 = &cp.creases[seam[0]];
                let (p, q) = (cp.vertices[c0.v0].position, cp.vertices[c0.v1].position);
                seam.iter().all(|&c| {
                    let cr = &cp.creases[c];
                    [cr.v0, cr.v1].iter().all(|&v| {
                        let r = cp.vertices[v].position;
                        ((q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x)).abs()
                            < 1e-9 * (q - p).norm()
                    })
                })
            };
            let seam_vertices: std::collections::BTreeSet<usize> =
                seam.iter().flat_map(|&c| [cp.creases[c].v0, cp.creases[c].v1]).collect();
            // capas de la mitad: caras del resto sobre el centro de la semilla (en `lo`), del lado
            // de la semilla respecto de la otra mitad del lomo
            let seed = seeds[0];
            let p = lo.state.maps[seed].apply(center(seed));
            let inside = |f: usize| {
                let vs = &cp.faces[f].vertices;
                let pts: Vec<nalgebra::Point2<f64>> =
                    vs.iter().map(|&v| lo.state.maps[f].apply(cp.vertices[v].position)).collect();
                let k = pts.len();
                let mut sgn0 = 0.0;
                for j in 0..k {
                    let (u, w) = (pts[j], pts[(j + 1) % k]);
                    let cr = (w.x - u.x) * (p.y - u.y) - (w.y - u.y) * (p.x - u.x);
                    if cr.abs() < 1e-12 {
                        continue;
                    }
                    if sgn0 == 0.0 {
                        sgn0 = cr.signum();
                    } else if cr.signum() != sgn0 {
                        return false;
                    }
                }
                true
            };
            let stack_f: Vec<usize> = (0..nf).filter(|&f| !in_x[f] && inside(f)).collect();
            let mut above_of = std::collections::HashMap::<usize, usize>::new();
            for (k, &up) in &lo.state.order {
                let (x0, x1) = unpair_key(*k);
                let (x0, x1) = (x0 as usize, x1 as usize);
                if stack_f.contains(&x0) && stack_f.contains(&x1) {
                    let top = if up { x0 } else { x1 };
                    *above_of.entry(if up { x1 } else { x0 }).or_default() += 1;
                    above_of.entry(top).or_default();
                }
            }
            let rank = |f: usize| above_of.get(&f).copied().unwrap_or(0);
            // la cara del otro lado del lomo pegada a la semilla
            let partner = out
                .iter()
                .flat_map(|&c| crease_faces[c].iter().copied())
                .find(|&f| !in_x[f] && side(f) != sgn && stack_f.contains(&f));
            // capas de la solapa: las que el lomo envuelve (entre la semilla y su pareja,
            // inclusive); cada mitad, la mitad de ellas
            let layers = match partner {
                Some(o) => {
                    let (r0, r1) = (rank(seed).min(rank(o)), rank(seed).max(rank(o)));
                    stack_f.iter().filter(|&&f| (r0..=r1).contains(&rank(f))).count()
                }
                None => stack_f.len(),
            };
            // pliegue transitorio por la raíz
            let transient = match root {
                Some(r) => {
                    let folded: Vec<usize> =
                        v_creases[r].iter().copied().filter(|&c| fold(c)).collect();
                    if folded.len() == 3 {
                        let mut ang: Vec<f64> = folded
                            .iter()
                            .map(|&c| {
                                dir_angle(cp, r, other_end(cp, c, r))
                                    .rem_euclid(std::f64::consts::TAU)
                            })
                            .collect();
                        ang.sort_by(|a, b| a.total_cmp(b));
                        // sector de la mitad: el hueco entre dos pliegues consecutivos que contiene
                        // la dirección hacia el centro de la semilla
                        let ds = {
                            let q = center(seed);
                            let pr = cp.vertices[r].position;
                            (q.y - pr.y).atan2(q.x - pr.x).rem_euclid(std::f64::consts::TAU)
                        };
                        let gap = (0..3)
                            .find(|&j| {
                                let (s0, s1) = (ang[j], ang[(j + 1) % 3]);
                                let w = (s1 - s0).rem_euclid(std::f64::consts::TAU);
                                (ds - s0).rem_euclid(std::f64::consts::TAU) < w
                            })
                            .unwrap_or(0);
                        // Kawasaki con el nuevo pliegue q en ese hueco: sectores alternos suman π
                        let s0 = ang[gap];
                        let g1 = (ang[(gap + 1) % 3] - s0).rem_euclid(std::f64::consts::TAU);
                        let g2 = (ang[(gap + 2) % 3] - ang[(gap + 1) % 3])
                            .rem_euclid(std::f64::consts::TAU);
                        // sectores: x = q − s0, g1 − x, g2, g3; alternos: x + g2 = π
                        let x = std::f64::consts::PI - g2;
                        if x > 1e-6 && x < g1 - 1e-6 {
                            "sí (Kawasaki, dentro del sector)".to_string()
                        } else {
                            "no (Kawasaki fuera del sector)".to_string()
                        }
                    } else {
                        format!("no aplica (raíz de grado {})", folded.len())
                    }
                }
                None => "no aplica (sin raíz)".to_string(),
            };
            if root.is_some() {
                single_root += 1;
            }
            halves.push(format!(
                "lomo {id} lado {}: costura {} pliegues / {} vértices -> {}; solapa de {} capas \
                 (pila {}); transitorio: {}",
                if sgn > 0.0 { "+" } else { "-" },
                seam.len(),
                seam_vertices.len(),
                match (root, collinear) {
                    _ if seam.is_empty() => "sin costura".to_string(),
                    (Some(r), _) => format!(
                        "UN vértice ({r}{})",
                        if spine_v.contains(&r) { ", en el lomo" } else { "" }
                    ),
                    (None, true) => "una recta".to_string(),
                    (None, false) => "varios vértices".to_string(),
                },
                layers,
                stack_f.len(),
                transient
            ));
        }
    }
    Some(InvRow {
        stage: i + 1,
        from: lo.folded().len(),
        to: chain.milestones[i + 1].folded().len(),
        flipped: op.flipped.len(),
        chains: chains.len(),
        halves,
        single_root,
        total_halves,
    })
}

/// MEDIDA (línea L2, paso 1, de la investigación «plegado complejo»): análisis ESTÁTICO de cada
/// operación INVERTIDA de la grulla, Bookman, Miura 3x3/4x4 y waterbomb 3/5 (sus cadenas son las
/// de `StageMode::Always`). `COBERTURA_SOLO` elige patrones; `SONDA=1` además sonda cada invertida
/// (¿llega sola?).
#[test]
#[ignore = "medida: análisis estático de las invertidas"]
fn analisis_estatico_de_las_invertidas() {
    let solo: Option<Vec<String>> = std::env::var("COBERTURA_SOLO")
        .ok()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    let sonda = std::env::var_os("SONDA").is_some();
    let names = ["grulla", "bookman", "miura_3x3", "miura_4x4", "waterbomb_3", "waterbomb_5"];
    let (mut ok_halves, mut all_halves, mut ops_single, mut ops) = (0, 0, 0, 0);
    for (name, cp) in corpus() {
        if !names.contains(&name.as_str()) || solo.as_ref().is_some_and(|s| !s.contains(&name)) {
            continue;
        }
        let Some(cp) = cp else {
            println!("== {name}: no se pudo leer");
            continue;
        };
        let Some((convex, fig)) = certified(&cp) else { continue };
        let Ok(mut job) = MilestoneJob::new(&convex, &fig, MilestoneParams::default()) else {
            continue;
        };
        while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
        let chain = job.into_outcome().unwrap();
        println!("== {name}: {} etapas", chain.milestones.len() - 1);
        for i in 0..chain.milestones.len() - 1 {
            let Some(row) = analyze_inverted(&convex, &chain, i) else { continue };
            let reach = if sonda {
                format!(" sonda: {}", probe(&convex, &fig, chain.clone(), i))
            } else {
                String::new()
            };
            println!(
                "   etapa {} I {}->{}: {} volteados, {} lomos{reach}",
                row.stage, row.from, row.to, row.flipped, row.chains
            );
            for h in &row.halves {
                println!("      {h}");
            }
            ok_halves += row.single_root;
            all_halves += row.total_halves;
            ops += 1;
            if row.total_halves > 0 && row.single_root == row.total_halves {
                ops_single += 1;
            }
        }
    }
    println!(
        "TOTAL: {ops} invertidas; con TODAS sus mitades cosidas por un solo vértice: {ops_single}; \
         mitades con un solo vértice {ok_halves}/{all_halves}"
    );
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

// ------------------------------------------------------------ invertidos fusionados con estrechados

/// Ángulo entre las normales de los dos triángulos de la arista `(a, b)` en el fotograma `x`
/// (0 = plano, π = plegado del todo), con los triángulos antihorarios en el papel.
fn dihedral_between(x: &[f32], t0: [u32; 3], t1: [u32; 3]) -> f64 {
    let p = |i: u32| {
        let k = 3 * i as usize;
        [x[k] as f64, x[k + 1] as f64, x[k + 2] as f64]
    };
    let normal = |t: [u32; 3]| {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-300);
        [n[0] / l, n[1] / l, n[2] / l]
    };
    let (n0, n1) = (normal(t0), normal(t1));
    (n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2]).clamp(-1.0, 1.0).acos()
}

/// Para cada pliegue de `creases`, su serie de ángulos (por fotograma) en la pista: la arista de
/// malla más larga que cae sobre su segmento y separa dos caras distintas.
fn crease_series(cp: &CreasePattern, tr: &FoldTrack, creases: &[usize]) -> Vec<(usize, Vec<f64>)> {
    use std::collections::HashMap;
    let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (k, t) in tr.triangles.iter().enumerate() {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push(k);
        }
    }
    let pp = |i: u32| (tr.paper[i as usize][0] as f64, tr.paper[i as usize][1] as f64);
    let mut out = Vec::new();
    for &c in creases {
        let cr = &cp.creases[c];
        let (p, q) = (cp.vertices[cr.v0].position, cp.vertices[cr.v1].position);
        let (dx, dy) = (q.x - p.x, q.y - p.y);
        let len = (dx * dx + dy * dy).sqrt().max(1e-12);
        let on = |(x, y): (f64, f64)| {
            let s = ((x - p.x) * dx + (y - p.y) * dy) / len;
            let d = ((x - p.x) * dy - (y - p.y) * dx).abs() / len;
            d < 1e-4 * len.max(1.0) && s > -1e-4 && s < len + 1e-4
        };
        let mut best: Option<((u32, u32), usize, usize, f64)> = None;
        for (&(a, b), ts) in &edges {
            if ts.len() != 2 || tr.tri_face[ts[0]] == tr.tri_face[ts[1]] {
                continue;
            }
            if on(pp(a)) && on(pp(b)) {
                let (u, v) = (pp(a), pp(b));
                let l = ((u.0 - v.0).powi(2) + (u.1 - v.1).powi(2)).sqrt();
                if best.is_none_or(|bb| l > bb.3) {
                    best = Some(((a, b), ts[0], ts[1], l));
                }
            }
        }
        if let Some((_, t0, t1, _)) = best {
            let n = tr.frame_count();
            let series: Vec<f64> = (0..n)
                .map(|k| dihedral_between(tr.frame(k), tr.triangles[t0], tr.triangles[t1]))
                .collect();
            out.push((c, series));
        }
    }
    out
}

/// Una fila de la tabla de una sonda (con la pista ya calculada).
fn fusion_row(label: &str, secs: f64, tr: &FoldTrack) -> String {
    let m = &tr.metrics;
    let frames = tr.frame_count();
    let arrive = matches!(tr.status, TrackStatus::Complete);
    let pct = if m.pen_measured && frames > 0 {
        100.0 * m.pen_frames as f64 / frames as f64
    } else {
        f64::NAN
    };
    format!(
        "| {label} | {} | {:.1}s | {} | {} | {:.1} % ({} fot.) | {} | {:.1e} | {:.1e} | {} |",
        if arrive { "SI".to_string() } else { short_status(&tr.status) },
        secs,
        m.work_units,
        frames,
        pct,
        m.pen_frames,
        m.pen_peak,
        m.strain_motion_p99_max,
        m.disp_max,
        m.stage_units.iter().sum::<u64>()
    )
}

/// MEDIDA (spike `invertido-fusionado`): ¿baja el traspaso si cada invertido de la grulla se anima
/// JUNTO con los estrechados que lo cosen, de un tirón entre hitos? Casos A–E por sondas de
/// `FoldTrackJob::probe_stage` sobre `fused_chain`. `FUSION_CASOS=A,B,...` (letras) filtra;
/// `FUSION_OUT=ruta` añade las filas a ese archivo.
#[test]
#[ignore = "medida: invertidos de la grulla fusionados con los estrechados"]
fn fusion_invertidos_grulla() {
    let crane =
        fold_file(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold")))
            .expect("crane.fold");
    let (convex, fig) = certified(&crane).expect("figura de la grulla");
    let mut mj = MilestoneJob::new(&convex, &fig, MilestoneParams::default()).unwrap();
    while let MilestoneStep::Running { .. } = mj.step(u64::MAX) {}
    let chain = mj.into_outcome().unwrap();
    let folded: Vec<usize> = chain.milestones.iter().map(|m| m.folded().len()).collect();
    println!("cadena (nº de pliegues por hito): {folded:?}");
    // (grupo, nombre, lo, hi): el tramo va del hito `lo` al `hi`; hi == lo + 1 es la etapa sola
    let cases: &[(char, &str, usize, usize)] = &[
        ('A', "A cola 39->45", 1, 2),
        ('A', "A cola 45->53", 2, 3),
        ('A', "A cola INV 53->61", 3, 4),
        ('A', "A cuello 61->69", 4, 5),
        ('A', "A cuello 69->79", 5, 6),
        ('A', "A cuello INV 79->87", 6, 7),
        ('A', "A ala 87->94", 7, 8),
        ('A', "A cabeza INV 94->102", 8, 9),
        ('B', "B cuello fus 61->87", 4, 7),
        ('C', "C cola fus 39->61", 1, 4),
        ('D', "D cuello 69->87", 5, 7),
        ('D', "D cola 45->61", 2, 4),
        ('E', "E cabeza+ala 87->102", 7, 9),
        ('E', "E todo 39->102", 1, 9),
    ];
    let only: Option<String> = std::env::var("FUSION_CASOS").ok();
    let mut lines: Vec<String> = Vec::new();
    for &(g, name, lo, hi) in cases {
        if only.as_ref().is_some_and(|s| !s.contains(g)) {
            continue;
        }
        if let Ok(s) = std::env::var("FUSION_SOLO") {
            if !name.starts_with(&s) {
                continue;
            }
        }
        let ch = if hi == lo + 1 { chain.clone() } else { fused_chain(&chain, lo, hi) };
        let t0 = Instant::now();
        let mut job = engine::fold_track::FoldTrackJob::probe_stage(&convex, &fig, ch, lo);
        while let engine::fold_track::TrackStep::Running { .. } = job.step(u64::MAX) {}
        let tr = job.into_outcome().unwrap();
        let secs = t0.elapsed().as_secs_f64();
        let mut line = fusion_row(name, secs, &tr);
        // ángulo de los pliegues de cada subetapa a lo largo del tramo
        if matches!(tr.status, TrackStatus::Complete) && hi > lo + 1 {
            for j in lo..hi {
                let newly: Vec<usize> = chain.milestones[j + 1]
                    .folded()
                    .into_iter()
                    .filter(|&c| !chain.milestones[j].assignment[c].is_fold())
                    .collect();
                let flipped: Vec<usize> =
                    chain.operation(j).map(|o| o.flipped.clone()).unwrap_or_default();
                let kind = chain.operation(j).map(|o| op_letter(o.kind)).unwrap_or('-');
                for (what, set) in [("nuevos", &newly), ("volteados", &flipped)] {
                    let ser = crease_series(&convex, &tr, set);
                    if ser.is_empty() {
                        continue;
                    }
                    // la pista va del menos al más plegado: su orden de fotogramas es el de la serie
                    let mut worst_drop = 0.0f64;
                    let mut min_th = f64::INFINITY;
                    let mut reopened = 0;
                    for (_, s) in &ser {
                        let mut peak = 0.0f64;
                        let mut drop = 0.0f64;
                        for &th in s {
                            peak = peak.max(th);
                            drop = drop.max(peak - th);
                            min_th = min_th.min(th);
                        }
                        worst_drop = worst_drop.max(drop);
                        if drop.to_degrees() > 10.0 {
                            reopened += 1;
                        }
                    }
                    line.push_str(&format!(
                        "\n|   subetapa {}->{} ({kind}) {what}: {} pliegues medidos de {}; reapertura max {:.0} grados; {} reabiertos >10 grados; |theta| min {:.1} grados |",
                        chain.milestones[j].folded().len(),
                        chain.milestones[j + 1].folded().len(),
                        ser.len(),
                        set.len(),
                        worst_drop.to_degrees(),
                        reopened,
                        min_th.to_degrees()
                    ));
                }
            }
        }
        println!("{line}");
        lines.push(line);
        if let Ok(path) = std::env::var("FUSION_OUT") {
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "{}", lines.last().unwrap());
            }
        }
    }
}
