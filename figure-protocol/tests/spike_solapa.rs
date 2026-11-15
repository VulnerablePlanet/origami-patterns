//! SPIKE `solapa-desplegada` (medida, no producción): ¿partir la etapa de un pliegue INVERTIDO
//! en dos tramos por un hito intermedio NO plano (la solapa abierta) quita el traspaso?
//!
//! Variables: `SOLAPA_OPEN` (fracción de apertura del lomo, 1 = lomo a 0), `SOLAPA_SPINE`
//! (`flipped` | `next` | `chain`), `SOLAPA_MEASURED` (0/1: objetivos de `O` medidos),
//! `SOLAPA_DIRECT` (0/1: medir también el directo), `SOLAPA_STAGES` (índices `i` de la cadena,
//! separados por comas).

use engine::cp::CreasePattern;
use engine::flat_figure::{FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus};
use engine::flat_milestones::{MilestoneChain, MilestoneJob, MilestoneParams, MilestoneStep, OperationKind};
use engine::fold_track::spike_solapa::{
    describe_chain, probe_open_flap, track_penetration, OpenFlapOpts, SpineMode,
};
use engine::fold_track::{FoldTrackJob, TrackStep};
use std::time::Instant;

fn figure_of(cp: &CreasePattern) -> (CreasePattern, FinalFigure) {
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    let convex = job.convex_input().expect("convexificable").clone();
    match job.into_outcome().unwrap() {
        FinalFigureOutcome::Figure(f) => (convex, *f),
        other => {
            panic!("sin figura: {:?}", format!("{other:?}").chars().take(300).collect::<String>())
        }
    }
}

fn chain_of(cp: &CreasePattern, fig: &FinalFigure) -> MilestoneChain {
    let mut job = MilestoneJob::new(cp, fig, MilestoneParams::default()).expect("desarrollo plano");
    while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
    job.into_outcome().unwrap()
}

fn crane() -> CreasePattern {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold"))
            .unwrap();
    formats::fold::from_fold(&text).unwrap().cp
}

/// Una tira 4×2 doblada por la mitad (lomo y = 1, valle) con un pliegue invertido HACIA DENTRO de
/// la punta: rectas (3,1)-(4,0) y (3,1)-(4,2) valle, el lomo de la punta (3,1)-(4,1) montaña.
/// `tip` es la x del vértice del lomo (3 = punta corta).
fn strip(tip: f64, len: f64) -> CreasePattern {
    let json = format!(
        r#"{{"file_spec":1,"vertices_coords":[[0,0],[{len},0],[{len},1],[{len},2],[0,2],[0,1],[{tip},1]],
        "edges_vertices":[[0,1],[1,2],[2,3],[3,4],[4,5],[5,0],[5,6],[6,2],[6,1],[6,3]],
        "edges_assignment":["B","B","B","B","B","B","V","M","V","V"],
        "faces_vertices":[[0,1,6,5],[1,2,6],[6,2,3],[5,6,3,4]]}}"#
    );
    formats::fold::from_fold(&json).unwrap().cp
}

fn env_f(k: &str, d: f64) -> f64 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

fn opts() -> OpenFlapOpts {
    let spine = match std::env::var("SOLAPA_SPINE").as_deref() {
        Ok("flipped") => SpineMode::Flipped,
        Ok("chain") => SpineMode::FlippedAndChain,
        Ok("star") => SpineMode::LineStar,
        _ => SpineMode::FlippedAndNext,
    };
    OpenFlapOpts {
        open: env_f("SOLAPA_OPEN", 1.0),
        spine,
        measured_targets: env_f("SOLAPA_MEASURED", 1.0) != 0.0,
    }
}

fn run(name: &str, cp: &CreasePattern, default_stages: &[usize]) {
    let t0 = Instant::now();
    let (conv, fig) = figure_of(cp);
    let chain = chain_of(&conv, &fig);
    eprintln!("== {name}: figura + cadena en {:.1} s; {} hitos", t0.elapsed().as_secs_f64(), chain.milestones.len());
    eprint!("{}", describe_chain(&conv, &fig, &chain));
    let stages: Vec<usize> = match std::env::var("SOLAPA_STAGES") {
        Ok(s) => s.split(',').filter_map(|v| v.trim().parse().ok()).collect(),
        Err(_) => {
            if default_stages.is_empty() {
                (0..chain.milestones.len() - 1)
                    .filter(|&i| {
                        chain.milestones[i].op.as_ref().map(|o| o.kind) == Some(OperationKind::Inverted)
                    })
                    .collect()
            } else {
                default_stages.to_vec()
            }
        }
    };
    let o = opts();
    let direct = env_f("SOLAPA_DIRECT", 1.0) != 0.0;
    eprintln!("opciones {o:?}; directo {direct}; etapas {stages:?}");
    for i in stages {
        if std::env::var("SOLAPA_PROBE").as_deref() == Ok("1") {
            // el directo por la sonda de PRODUCCIÓN (comprueba que el arnés mide lo mismo)
            let t1 = Instant::now();
            let mut job = FoldTrackJob::probe_stage(&conv, &fig, chain.clone(), i);
            while let TrackStep::Running { .. } = job.step(u64::MAX) {}
            let tr = job.into_outcome().unwrap();
            let (n, peak, last) = track_penetration(&tr);
            eprintln!(
                "  [sonda producción] etapa i={i}: {:?}; {} fot, traspaso {n} ({:.1} %), pico {peak}, fin {last}; estir p99 {:.2e}; salto {:.2e}; {:.1} s",
                tr.status,
                tr.frame_count(),
                100.0 * n as f64 / tr.frame_count().max(1) as f64,
                tr.metrics.strain_motion_p99_max,
                tr.metrics.disp_max,
                t1.elapsed().as_secs_f64()
            );
        }
        let rep = probe_open_flap(&conv, &fig, &chain, i, o, direct);
        eprintln!("-- etapa i={i} (barra {}): lomo {:?}", i + 1, rep.spine_creases);
        let (n, alo, atg, ao) = rep.spine_angles;
        eprintln!(
            "   O: {n} bisagras de lomo, |θ| lo {alo:.3} -> objetivo {atg:.3} -> alcanzado {ao:.3}; traspaso en O {} (profundo {}); rms O-lo {:.3e}; τ {:.3e}",
            rep.o_pen, rep.o_deep, rep.o_rms_lo, rep.tau
        );
        for s in [&rep.direct, &rep.seg_b, &rep.seg_a, &rep.total].into_iter().flatten() {
            eprintln!("   {}", s.line());
        }
    }
}

#[test]
#[ignore = "spike de medida"]
fn solapa_tira_sintetica() {
    let tip = env_f("SOLAPA_TIP", 3.0);
    let len = env_f("SOLAPA_LEN", 4.0);
    run("tira", &strip(tip, len), &[]);
}

#[test]
#[ignore = "spike de medida (minutos)"]
fn solapa_grulla() {
    run("grulla", &crane(), &[]);
}
