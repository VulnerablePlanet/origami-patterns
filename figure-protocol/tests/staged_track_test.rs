//! Pista por etapas (`FoldTrackJob::with_layers`): Miura y waterbomb siguen dando la pista de
//! UNA etapa; la grulla, que una etapa no puede, sale por etapas entre estados planos.
//!
//! La grulla completa tarda minutos: su prueba es `#[ignore]` con la medida documentada. El CI
//! cubre el modo por etapas con Miura y waterbomb 3 forzados (`StageMode::Always`, ~1 s) y la
//! política de la grulla con un tope pequeño.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_figure::{
    FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
};
use engine::fold_track::{
    FoldTrack, FoldTrackJob, FoldTrackParams, OperationKind, StageFailKind, StageMode, TrackLimit,
    TrackStatus, TrackStep, CONTINUITY_MAX, FLAT_RMS_MAX,
};
use std::time::Instant;

fn miura_4x4() -> CreasePattern {
    generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap()
}

fn waterbomb(n: usize) -> CreasePattern {
    generators::waterbomb(n, 1.0).unwrap().to_crease_pattern().unwrap()
}

fn crane() -> CreasePattern {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold"))
            .unwrap();
    formats::fold::from_fold(&text).unwrap().cp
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

fn run_with(
    cp: &CreasePattern,
    fig: &FinalFigure,
    params: FoldTrackParams,
    chunk: u64,
) -> (FoldTrack, f64) {
    let t0 = Instant::now();
    let mut job = FoldTrackJob::with_layers(cp, fig, params);
    while let TrackStep::Running { .. } = job.step(chunk) {}
    (job.into_outcome().unwrap(), t0.elapsed().as_secs_f64())
}

fn always() -> FoldTrackParams {
    FoldTrackParams { staged: StageMode::Always, ..FoldTrackParams::default() }
}

#[test]
#[ignore = "medida"]
fn medida_etapas() {
    for (name, cp) in
        [("miura_4x4", miura_4x4()), ("waterbomb_3", waterbomb(3)), ("crane", crane())]
    {
        let (convex, fig) = figure_of(&cp);
        let (track, secs) = run_with(&convex, &fig, FoldTrackParams::default(), 64);
        println!("== {name}: pista {secs:.2}s\n   {:?}\n   {:?}", track.status, track.metrics);
    }
}

/// Una huella barata de la pista para comparar antes y despues de un cambio: fotogramas, suma de
/// posiciones, triangulos marcados y fotogramas marcados.
fn track_digest(track: &FoldTrack) -> (usize, f64, usize, u32) {
    let s: f64 = track.frames.iter().map(|v| f64::from(*v)).sum();
    (track.frame_count(), s, track.pen_tris.len(), track.metrics.pen_frames)
}

/// El traspaso por TRAMO de una pista: fotogramas marcados y con traspaso estricto, unidades.
fn print_per_stage(name: &str, track: &FoldTrack, secs: f64) {
    let m = &track.metrics;
    println!(
        "== {name}: {:?} en {secs:.1} s, {} unidades; etapas {}; fotogramas {}; marcados {}; \
         huella {:?}; failure {:?}",
        track.status,
        m.work_units,
        m.stages,
        track.frame_count(),
        m.pen_frames,
        track_digest(track),
        m.failure
    );
    let ms = &m.milestones;
    for j in 1..ms.len() {
        let (a, b) = (ms[j - 1].frame as usize, ms[j].frame as usize);
        let from = if j == 1 { a } else { a + 1 };
        let ks: Vec<usize> = (from..=b).collect();
        let red = ks.iter().filter(|&&k| !track.penetrating(k).is_empty()).count();
        let raw = ks
            .iter()
            .filter(|&&k| !engine::fold_track::strict_penetrating(track, k).is_empty())
            .count();
        let pct = |c: usize| 100.0 * c as f64 / ks.len().max(1) as f64;
        println!(
            "   tramo {j}: {:?} {} fotogramas, marcados {:.1} %, estricto {:.1} %, {} unidades",
            ms[j].op,
            ks.len(),
            pct(red),
            pct(raw),
            m.stage_units.get(j - 1).copied().unwrap_or(0)
        );
    }
}

/// MEDIDA (a mano): Miura y waterbomb 3 por la politica por defecto (una etapa) y forzados a
/// etapas; el traspaso por tramo y una huella para comparar antes y despues.
#[test]
#[ignore = "medida"]
fn medida_traspaso_por_tramo() {
    for (name, cp) in [("miura_4x4", miura_4x4()), ("waterbomb_3", waterbomb(3))] {
        let (convex, fig) = figure_of(&cp);
        let (auto, secs) = run_with(&convex, &fig, FoldTrackParams::default(), 64);
        print_per_stage(&format!("{name} auto"), &auto, secs);
        let (forced, secs) = run_with(&convex, &fig, always(), 64);
        print_per_stage(&format!("{name} etapas"), &forced, secs);
    }
}

/// GARANTIZA: los cuatro ESTRECHADOS de la grulla (pliegues simples: 39→45, 45→53, 61→69 y
/// 69→79) llegan a su hito sin ningun fotograma con traspaso MARCADO. MEDIDO antes: el 98–100 %
/// de sus fotogramas se atravesaban; la causa era el solver, que no sujetaba lo que no se mueve
/// (se desviaba decenas de grosores de la interpolacion entre los dos hitos).
#[test]
fn los_estrechados_de_la_grulla_no_marcan_traspaso() {
    use engine::flat_milestones::{MilestoneJob, MilestoneParams, MilestoneStep};
    let (cp, fig) = figure_of(&crane());
    let mut job = MilestoneJob::new(&cp, &fig, MilestoneParams::default()).unwrap();
    while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
    let chain = job.into_outcome().unwrap();
    let counts: Vec<usize> = chain.milestones.iter().map(|h| h.folded().len()).collect();
    for from in [39, 45, 61, 69] {
        let i = counts.iter().position(|&c| c == from).unwrap_or_else(|| panic!("{counts:?}"));
        assert_eq!(chain.operation(i).unwrap().kind, OperationKind::Simple, "{from}");
        let t0 = Instant::now();
        let mut probe = FoldTrackJob::probe_stage(&cp, &fig, chain.clone(), i);
        while let TrackStep::Running { .. } = probe.step(u64::MAX) {}
        let tr = probe.into_outcome().unwrap();
        let m = &tr.metrics;
        println!(
            "estrechado {from}: {:?} {:.1} s, {} unidades, {} fotogramas, marcados {}, \
             estirado {:.2e}",
            tr.status,
            t0.elapsed().as_secs_f64(),
            m.work_units,
            m.frames,
            m.pen_frames,
            m.strain_motion_p99_max
        );
        assert_eq!(tr.status, TrackStatus::Complete, "{from}: {:?}", m.failure);
        assert!(m.pen_measured && m.pen_end == 0, "{from}");
        assert_eq!(m.pen_frames, 0, "{from}: fotogramas marcados");
        assert!(m.strain_motion_p99_max < 5e-3, "{from}: estirado {}", m.strain_motion_p99_max);
    }
}

/// La etapa SOLA (sonda) cuyo hito menos plegado tiene `from` pliegues: pista, segundos.
fn probe_from(cp: &CreasePattern, from: usize) -> (FoldTrack, f64) {
    use engine::flat_milestones::{MilestoneJob, MilestoneParams, MilestoneStep};
    let (cp, fig) = figure_of(cp);
    let mut job = MilestoneJob::new(&cp, &fig, MilestoneParams::default()).unwrap();
    while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
    let chain = job.into_outcome().unwrap();
    let counts: Vec<usize> = chain.milestones.iter().map(|h| h.folded().len()).collect();
    let i = counts.iter().position(|&c| c == from).unwrap_or_else(|| panic!("{counts:?}"));
    assert_eq!(chain.operation(i).unwrap().kind, OperationKind::Simple, "{from}");
    let t0 = Instant::now();
    let mut probe = FoldTrackJob::probe_stage(&cp, &fig, chain, i);
    while let TrackStep::Running { .. } = probe.step(u64::MAX) {}
    (probe.into_outcome().unwrap(), t0.elapsed().as_secs_f64())
}

/// GARANTIZA: un pliegue SIMPLE se GENERA (el grupo gira rígido alrededor de su recta, lo quieto
/// sigue la interpolación entre los dos hitos y solo la franja de la bisagra se relaja en local)
/// en vez de resolverse con Gauss-Newton sobre toda la malla. MEDIDO con el resolvedor: los
/// estrechados de la grulla 3.181, 2.925, 13.691 y 17.558 unidades (sin marcados); el waterbomb 3,
/// etapa 8→14, 1.134 unidades y el 62,1 % de sus fotogramas marcados. Generados: 199–298 unidades
/// y 0 %.
#[test]
fn las_etapas_simples_se_generan_sin_el_resolvedor_global() {
    for (name, cp, from, max_units) in [
        ("grulla", crane(), 39, 600),
        ("grulla", crane(), 45, 600),
        ("grulla", crane(), 61, 600),
        ("grulla", crane(), 69, 600),
        ("waterbomb_3", waterbomb(3), 8, 800),
    ] {
        let (tr, secs) = probe_from(&cp, from);
        let m = &tr.metrics;
        let marked = f64::from(m.pen_frames) / f64::from(m.frames.max(1));
        println!(
            "{name} {from}: {:?} {secs:.2} s, {:?} unidades, {} fotogramas, marcados {:.1} %, \
             estirado {:.2e}",
            tr.status,
            m.stage_units,
            m.frames,
            100.0 * marked,
            m.strain_motion_p99_max
        );
        assert_eq!(tr.status, TrackStatus::Complete, "{name} {from}: {:?}", m.failure);
        assert!(m.pen_measured && m.pen_end == 0, "{name} {from}");
        assert!(m.disp_max <= CONTINUITY_MAX, "{name} {from}: salto {}", m.disp_max);
        assert!(
            m.strain_motion_p99_max < 5e-3,
            "{name} {from}: estirado {}",
            m.strain_motion_p99_max
        );
        assert!(marked <= 0.05, "{name} {from}: {:.1} % de fotogramas marcados", 100.0 * marked);
        assert!(m.stage_units[0] <= max_units, "{name} {from}: {} unidades", m.stage_units[0]);
    }
}

/// MEDIDA (a mano): las etapas SIMPLES de la grulla solas (sonda), con su traspaso marcado,
/// estirado propio y unidades. `FROM=87` elige una (por los pliegues de su hito menos plegado).
#[test]
#[ignore = "medida"]
fn medida_etapas_simples_de_la_grulla() {
    use engine::flat_milestones::{MilestoneJob, MilestoneParams, MilestoneStep};
    let only: Option<usize> = std::env::var("FROM").ok().and_then(|v| v.parse().ok());
    let (cp, fig) = figure_of(&crane());
    let mut job = MilestoneJob::new(&cp, &fig, MilestoneParams::default()).unwrap();
    while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
    let chain = job.into_outcome().unwrap();
    for i in 0..chain.milestones.len() - 1 {
        let from = chain.milestones[i].folded().len();
        if chain.operation(i).unwrap().kind != OperationKind::Simple
            || only.is_some_and(|o| o != from)
        {
            continue;
        }
        let t0 = Instant::now();
        let mut probe = FoldTrackJob::probe_stage(&cp, &fig, chain.clone(), i);
        while let TrackStep::Running { .. } = probe.step(u64::MAX) {}
        let tr = probe.into_outcome().unwrap();
        let m = &tr.metrics;
        let raw = (0..tr.frame_count())
            .filter(|&k| !engine::fold_track::strict_penetrating(&tr, k).is_empty())
            .count();
        println!(
            "simple {from}: {:?} {:.1} s, {} unidades, {} fotogramas, marcados {} ({:.1} %), \
             estricto {raw}, estirado p99 {:.2e}",
            tr.status,
            t0.elapsed().as_secs_f64(),
            m.work_units,
            m.frames,
            m.pen_frames,
            100.0 * f64::from(m.pen_frames) / f64::from(m.frames.max(1)),
            m.strain_motion_p99_max
        );
    }
}

/// MEDIDA (a mano): cada etapa SIMPLE de la grulla, la Miura 3x3 y 4x4 y los waterbomb 3 y 5 (las
/// cadenas que usa `StageMode::Always`), sola (sonda): veredicto, fotogramas marcados, estirado
/// propio p99, salto y unidades de la etapa. `SOLO=grulla,waterbomb_5` elige patrones.
#[test]
#[ignore = "medida"]
fn medida_etapas_simples_del_corpus() {
    use engine::flat_milestones::{MilestoneJob, MilestoneParams, MilestoneStep};
    let solo: Option<Vec<String>> =
        std::env::var("SOLO").ok().map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    let miura = |c, r| generators::miura(c, r, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap();
    for (name, cp) in [
        ("grulla", crane()),
        ("miura_3x3", miura(3, 3)),
        ("miura_4x4", miura(4, 4)),
        ("waterbomb_3", waterbomb(3)),
        ("waterbomb_5", waterbomb(5)),
    ] {
        if solo.as_ref().is_some_and(|s| !s.iter().any(|x| x == name)) {
            continue;
        }
        let (cp, fig) = figure_of(&cp);
        let mut job = MilestoneJob::new(&cp, &fig, MilestoneParams::default()).unwrap();
        while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
        let chain = job.into_outcome().unwrap();
        for i in 0..chain.milestones.len() - 1 {
            if chain.operation(i).unwrap().kind != OperationKind::Simple {
                continue;
            }
            let (from, to) =
                (chain.milestones[i].folded().len(), chain.milestones[i + 1].folded().len());
            let t0 = Instant::now();
            let mut probe = FoldTrackJob::probe_stage(&cp, &fig, chain.clone(), i);
            while let TrackStep::Running { .. } = probe.step(u64::MAX) {}
            let tr = probe.into_outcome().unwrap();
            let m = &tr.metrics;
            println!(
                "| {name} | {} {from}->{to} | {} | {:.1} % | {:.2e} | {:.2e} | {:?} | {:.2} s |",
                i + 1,
                if tr.status == TrackStatus::Complete { "llega" } else { "NO llega" },
                100.0 * f64::from(m.pen_frames) / f64::from(m.frames.max(1)),
                m.strain_motion_p99_max,
                m.disp_max,
                m.stage_units,
                t0.elapsed().as_secs_f64()
            );
        }
    }
}

/// Lo que toda pista por etapas COMPLETA promete.
fn assert_staged_complete(name: &str, track: &FoldTrack, fig: &FinalFigure) {
    let m = &track.metrics;
    assert_eq!(track.status, TrackStatus::Complete, "{name}: {:?} {m:?}", track.status);
    assert!(m.stages >= 1 && m.milestones.len() == m.stages as usize + 1, "{name}: {m:?}");
    assert!(m.pen_measured && m.pen_end == 0, "{name}");
    assert!(m.rms_flat <= FLAT_RMS_MAX / 2.0, "{name}: rms_flat {:e}", m.rms_flat);
    assert!(m.disp_max <= CONTINUITY_MAX, "{name}: salto {:e}", m.disp_max);
    // empalmes entre etapas y estirado propio del movimiento
    assert!(m.seam_max < 2e-3, "{name}: empalme {:e}", m.seam_max);
    assert!(
        m.strain_motion_p99_max < 5e-3,
        "{name}: estirado propio {:e}",
        m.strain_motion_p99_max
    );
    assert!(m.failure.is_none());
    // arco monotono de 0 a 1 y t de 0 a 1
    assert_eq!(track.arc[0], 0.0);
    assert!((track.arc.last().unwrap() - 1.0).abs() < 1e-6);
    assert!(track.arc.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(track.fold_t[0], 0.0);
    assert_eq!(*track.fold_t.last().unwrap(), 1.0);
    assert!(track.fold_t.windows(2).all(|w| w[0] <= w[1]), "{name}: t no monotono");
    assert_eq!(track.frames.len(), track.frame_count() * 3 * track.node_count());
    // el ultimo fotograma es la figura certificada: cada nodo cae sobre un punto de la figura
    let last = track.frame(track.frame_count() - 1);
    let pos = fig.figure.positions_3d();
    let d = track.diagonal;
    let mut worst = 0.0f64;
    for i in 0..track.node_count() {
        let q = [f64::from(last[3 * i]), f64::from(last[3 * i + 1]), f64::from(last[3 * i + 2])];
        let best = pos
            .iter()
            .map(|c| ((c.x - q[0]).powi(2) + (c.y - q[1]).powi(2) + (c.z - q[2]).powi(2)).sqrt())
            .fold(f64::MAX, f64::min);
        worst = worst.max(best);
    }
    assert!(worst < 1e-6 * d, "{name}: la figura se aleja {worst:e}");
    // hitos: fotograma y posicion de la barra crecientes, el primero el papel y el ultimo la figura
    let ms = &m.milestones;
    assert_eq!((ms[0].frame, ms[0].u, ms[0].folded, ms[0].op), (0, 0.0, 0, None), "{name}");
    let l = ms.last().unwrap();
    assert_eq!((l.frame as usize, l.u), (track.frame_count() - 1, 1.0), "{name}");
    assert!(ms.windows(2).all(|w| w[0].frame < w[1].frame && w[0].u < w[1].u), "{name}: {ms:?}");
    assert!(ms.windows(2).all(|w| w[0].folded < w[1].folded), "{name}");
    assert!(ms[1..].iter().all(|h| h.op.is_some() && !h.creases.is_empty()), "{name}");
    assert_eq!(m.stage_units.len(), m.stages as usize);
}

/// Sin regresion: con las etapas ACTIVADAS (la politica por defecto) Miura y waterbomb 3 salen en
/// UNA etapa, con la MISMA pista que sin capas (bit a bit) y sin hitos.
#[test]
fn miura_y_waterbomb_siguen_dando_la_pista_de_una_etapa() {
    for (name, cp) in [("miura_4x4", miura_4x4()), ("waterbomb_3", waterbomb(3))] {
        let (convex, fig) = figure_of(&cp);
        let (auto, _) = run_with(&convex, &fig, FoldTrackParams::default(), 64);
        let (off, _) = run_with(
            &convex,
            &fig,
            FoldTrackParams { staged: StageMode::Off, ..FoldTrackParams::default() },
            64,
        );
        assert_eq!(auto, off, "{name}");
        assert_eq!(auto.status, TrackStatus::Complete, "{name}");
        assert_eq!(auto.metrics.stages, 0);
        assert!(auto.metrics.milestones.is_empty());
        let mut plain = FoldTrackJob::new(&convex, &fig.figure, FoldTrackParams::default());
        while let TrackStep::Running { .. } = plain.step(64) {}
        assert_eq!(auto, plain.into_outcome().unwrap(), "{name}: ni los bytes cambian");
    }
}

#[test]
fn la_pista_por_etapas_no_depende_del_troceo_y_los_pasos_son_acotados() {
    let (convex, fig) = miura_tres_etapas();
    let (a, b, c) = (
        run_with(&convex, &fig, always(), 1).0,
        run_with(&convex, &fig, always(), 64).0,
        run_with(&convex, &fig, always(), u64::MAX).0,
    );
    assert_eq!(a, b);
    assert_eq!(b, c);
    // cada paso avanza y cancelar es soltar el job
    let mut job = FoldTrackJob::with_layers(&convex, &fig, always());
    let mut last = 0;
    let mut seen_stage = false;
    for _ in 0..60 {
        match job.step(1) {
            TrackStep::Running { units_done, fold_t, .. } => {
                assert!(units_done > last);
                assert!((0.0..=1.0).contains(&fold_t));
                last = units_done;
                seen_stage |= job.stage_progress().is_some();
            }
            TrackStep::Done => break,
        }
    }
    assert!(seen_stage, "nunca informo de la etapa");
    drop(job);
}

/// GARANTIZA: cada etapa se calcula en el marco propio de su hito (la pose del empalme se compone
/// al armar la pista), así que las etapas son independientes y el resultado es el MISMO bit a bit
/// con un hilo o con varios, y con cualquier troceo. Con una que llega (Miura de 3 etapas) y con
/// una cadena en la que una etapa no llega y se RESCATA fusionándola (waterbomb 3 forzado a etapas).
#[test]
fn la_pista_por_etapas_es_la_misma_con_hilos_y_sin_ellos() {
    let (miura, miura_fig) = miura_tres_etapas();
    let (wb, wb_fig) = figure_of(&waterbomb(3));
    for (name, convex, fig) in [("miura_12", &miura, &miura_fig), ("waterbomb_3", &wb, &wb_fig)] {
        let run = |threads: usize, chunk: u64| {
            let mut job = FoldTrackJob::with_layers(convex, fig, always()).with_threads(threads);
            while let TrackStep::Running { .. } = job.step(chunk) {}
            job.into_outcome().unwrap()
        };
        let seq = run(1, 64);
        assert!(seq.metrics.stages > 0, "{name}: {:?}", seq.status);
        assert_eq!(run(4, 64), seq, "{name}: 4 hilos");
        assert_eq!(run(4, 1), seq, "{name}: 4 hilos, troceo 1");
        assert_eq!(run(16, u64::MAX), seq, "{name}: 16 hilos, sin trocear");
    }
}

/// Un tope pequeño para los HITOS: sin cadena no hay etapas, y el aviso dice que pliegues quedaron
/// sin explicar (indices del patron convexificado).
#[test]
fn una_cadena_que_no_llega_al_papel_localiza_los_pliegues_sin_explicar() {
    let (convex, fig) = figure_of(&waterbomb(3));
    // la cadena del waterbomb 3 cuesta ~840 unidades
    let params = FoldTrackParams { staged_cap: Some(100), ..always() };
    let (track, _) = run_with(&convex, &fig, params, 4);
    let f = track.metrics.failure.as_ref().unwrap_or_else(|| panic!("{:?}", track.status));
    assert_eq!(f.kind, StageFailKind::NoMilestones);
    assert!(!f.creases.is_empty());
    let folded: Vec<u32> = convex
        .creases
        .iter()
        .enumerate()
        .filter(|(_, c)| c.assignment.is_fold())
        .map(|(i, _)| i as u32)
        .collect();
    assert!(f.creases.iter().all(|c| folded.contains(c)));
    match &track.status {
        TrackStatus::Unavailable { reason: TrackLimit::Blocked { stuck_creases, .. } } => {
            assert_eq!(*stuck_creases, f.creases);
        }
        other => panic!("{other:?}"),
    }
    assert!(track.frames.is_empty());
}

/// Un tope de trabajo que corta a media pista: la etapa que no salio se muestra APROXIMADA, con su
/// operacion, pliegues y caras y el motivo (el tope) en `metrics.approximate`; la pista es completa.
#[test]
fn una_etapa_que_no_sale_por_el_tope_se_muestra_aproximada_y_se_localiza() {
    let (convex, fig) = miura_tres_etapas();
    let (full, _) = run_with(&convex, &fig, always(), 64);
    let stages = full.metrics.stages;
    // el tope deja pasar la cadena y las dos primeras etapas calculadas, pero no la tercera
    // (la primera de la barra: `stage_units[0]`). Las etapas avanzan A LA VEZ (rondas con el mismo
    // presupuesto para cada una) y la primera de la barra es la más cara: es la última en acabar,
    // y un tope un poco por debajo del gasto de la pista entera la deja a medias
    // (la cadena de hitos y el arranque de las etapas caben; las etapas, que cuestan en conjunto
    // `stage_units`, no)
    let cap = full.metrics.work_units - full.metrics.stage_units.iter().sum::<u64>() + 3;
    let (track, _) =
        run_with(&convex, &fig, FoldTrackParams { staged_cap: Some(cap), ..always() }, 8);
    // con el TRAMO APROXIMADO el tope ya no deja la pista a medias: la etapa que no llegó se
    // muestra aproximada (y se dice por qué) y la pista va de punta a punta
    assert_eq!(track.status, TrackStatus::Complete, "{:?} {:?}", track.status, track.metrics);
    let m = &track.metrics;
    assert!(m.failure.is_none());
    assert_eq!(m.approximate.len(), 1, "{:?}", m.approximate);
    let a = &m.approximate[0];
    assert_eq!(a.kind, StageFailKind::Budget);
    assert!(matches!(a.limit, TrackLimit::BudgetExhausted { .. }), "{:?}", a.limit);
    assert_eq!((a.stage, a.stages), (1, stages), "etapa {}/{}", a.stage, a.stages);
    assert!(a.op.is_some() && !a.creases.is_empty(), "{a:?}");
    assert_eq!((track.fold_t[0], *track.fold_t.last().unwrap()), (0.0, 1.0));
    assert_eq!(track.frame(track.frame_count() - 1), full.frame(full.frame_count() - 1));
    let ms = &m.milestones;
    assert_eq!(ms.len(), stages as usize + 1, "{ms:?}");
    assert_eq!((ms[0].frame, a.frame_first), (0, 0));
    assert_eq!(a.frame_last, ms[1].frame);
    assert!(ms.windows(2).all(|w| w[0].frame < w[1].frame));
    assert!(m.pen_measured && m.pen_end == 0);
    assert!(m.disp_max <= CONTINUITY_MAX, "salto {:e}", m.disp_max);
}

/// MEDIDO (perfil de test, motor optimizado): con el presupuesto por defecto la grulla se rinde a
/// una etapa por coste (~5.000 unidades, 2,5 s) y pasa a etapas: con un tope de 12.000 no llega a
/// acabar la primera etapa (la cabeza cuesta ~116.000) y lo dice, con la operacion y sus pliegues.
#[test]
fn la_grulla_pasa_a_etapas_y_un_tope_corto_localiza_la_primera_etapa() {
    let (convex, fig) = figure_of(&crane());
    let params = FoldTrackParams { staged_cap: Some(12_000), ..FoldTrackParams::default() };
    let t0 = Instant::now();
    let (track, secs) = run_with(&convex, &fig, params, 64);
    // con el TRAMO APROXIMADO el tope corto da pista completa: las etapas que no llegaron se
    // muestran aproximadas y dicen por qué (tope), con su operación y sus pliegues
    assert_eq!(track.status, TrackStatus::Complete, "{:?}", track.status);
    let m = &track.metrics;
    assert!(m.failure.is_none() && !m.approximate.is_empty(), "{:?}", m.approximate);
    // la cadena de la grulla son 9 etapas y la cabeza (la ULTIMA de la barra, una invertida) cuesta
    // ~108.000 unidades: con 12.000 no llega
    let head = m.approximate.iter().find(|a| a.stage == 9).expect("la cabeza es aproximada");
    assert_eq!((head.stage, head.stages), (9, 9), "{head:?}");
    assert_eq!((head.kind, head.op), (StageFailKind::Budget, Some(OperationKind::Inverted)));
    assert!(!head.creases.is_empty() && !head.faces.is_empty());
    assert!(m.approximate.iter().all(|a| a.disp_max <= CONTINUITY_MAX && a.strain_p99 < 0.5));
    assert!(m.pen_measured && m.pen_end == 0);
    // los tramos aproximados son baratos: pasan poco del tope
    assert!(m.work_units <= 12_000 + 20_000, "{}", m.work_units);
    assert!(secs < 120.0 && t0.elapsed().as_secs_f64() < 120.0, "tardo {secs} s");
}

/// MEDIDO (perfil de test, motor optimizado, otro agente compilando a la vez): la grulla por etapas
/// da pista COMPLETA en 9 etapas con 534.000 unidades, ~280 s; empalmes <= 0,08 %·D, estirado
/// propio p99 <= 0,09 %, rms al papel 3e-5·D, 0 pares Moller en la figura. Lenta: se mide a mano.
#[test]
#[ignore = "lenta (~5 min): la grulla completa por etapas"]
fn la_grulla_da_pista_completa_por_etapas() {
    let (convex, fig) = figure_of(&crane());
    let (track, secs) = run_with(&convex, &fig, FoldTrackParams::default(), 64);
    assert_staged_complete("grulla", &track, &fig);
    let m = &track.metrics;
    assert_eq!(m.stages, 9);
    let kinds: Vec<_> = m.milestones.iter().skip(1).map(|h| h.op.unwrap()).collect();
    assert_eq!(kinds[0], OperationKind::Collapse);
    assert!(m.work_units < 1_000_000, "{} unidades", m.work_units);
    assert!(m.milestones.iter().map(|h| h.folded).eq([0, 39, 45, 53, 61, 69, 79, 87, 94, 102]));
    assert!(secs < 900.0, "{secs} s");
}

/// El patron con la asignacion de un hito de la cadena (para probar etapas SIMPLES y rapidas).
fn pattern_of_milestone(cp: &CreasePattern, fig: &FinalFigure, k: usize) -> CreasePattern {
    use engine::flat_milestones::{MilestoneJob, MilestoneParams, MilestoneStep};
    let mut job = MilestoneJob::new(cp, fig, MilestoneParams::default()).unwrap();
    while let MilestoneStep::Running { .. } = job.step(u64::MAX) {}
    let chain = job.into_outcome().unwrap();
    let mut out = cp.clone();
    for (c, a) in out.creases.iter_mut().zip(&chain.milestones[k].assignment) {
        c.assignment = *a;
        c.target_fold_angle = match a {
            engine::cp::CreaseAssignment::Mountain => -std::f64::consts::PI,
            engine::cp::CreaseAssignment::Valley => std::f64::consts::PI,
            _ => 0.0,
        };
    }
    out
}

/// La Miura 4x4 plegada solo hasta su hito de 12 pliegues: 3 etapas SIMPLES (con guia rigida, y
/// reintento sin ella si la guia no sirve). MEDIDO: 0,1 s.
fn miura_tres_etapas() -> (CreasePattern, FinalFigure) {
    let (cp, fig) = figure_of(&miura_4x4());
    figure_of(&pattern_of_milestone(&cp, &fig, 3))
}

#[test]
fn tres_etapas_simples_dan_pista_completa_con_hitos_empalmes_y_estirado_acotados() {
    let (convex, fig) = miura_tres_etapas();
    let (track, _) = run_with(&convex, &fig, always(), 64);
    assert_staged_complete("miura_12", &track, &fig);
    assert_eq!(track.metrics.stages, 3);
    assert!(track.metrics.milestones[1..].iter().all(|h| h.op == Some(OperationKind::Simple)));
    assert_eq!(
        track.metrics.milestones.iter().map(|h| h.folded).collect::<Vec<_>>(),
        vec![0, 4, 8, 12]
    );
}

/// El colapso final (la base pajaro de la grulla: 39 pliegues, una sola etapa sin guia) sale
/// entero en ~2,5 s.
#[test]
fn la_base_pajaro_se_despliega_al_papel_como_un_colapso() {
    let (cp, fig) = figure_of(&crane());
    let base = pattern_of_milestone(&cp, &fig, 1);
    let (convex, fig) = figure_of(&base);
    let (track, _) = run_with(&convex, &fig, always(), 64);
    assert_staged_complete("base_pajaro", &track, &fig);
    assert_eq!(track.metrics.stages, 1);
    assert_eq!(track.metrics.milestones[1].op, Some(OperationKind::Collapse));
    assert_eq!(track.metrics.milestones[1].folded, 39);
}

/// GARANTIZA: sin guía ni atado, cada equilibrio de una etapa arranca EXTRAPOLADO de los dos
/// anteriores (salvo tras un salto). La marcha converge LINEALMENTE (Gauss-Newton sin la
/// curvatura de las bisagras), así que los pasos dependen del error de partida. MEDIDO: 1.413
/// pasos partiendo del equilibrio anterior, 215 extrapolando (y en la etapa invertida 79→87 de
/// la grulla, 4.819 → 2.851).
#[test]
fn el_colapso_de_la_base_pajaro_arranca_cada_equilibrio_extrapolado() {
    let (cp, fig) = figure_of(&crane());
    let base = pattern_of_milestone(&cp, &fig, 1);
    let (convex, fig) = figure_of(&base);
    let (track, _) = run_with(&convex, &fig, always(), 64);
    assert_staged_complete("base_pajaro", &track, &fig);
    assert!(track.metrics.lm_steps <= 500, "{} pasos de Gauss-Newton", track.metrics.lm_steps);
}

/// GARANTIZA: una etapa que no llega a su hito se FUSIONA con la siguiente menos plegada (las dos
/// de un tirón, como un colapso) y, si tampoco llega, con todas hasta el papel. MEDIDO con sondas
/// (arnés `stage_coverage_test::sondas_por_etapa`): en Miura 3x3 y 4x4 y waterbomb 3 y 5 forzados a
/// etapas no llegaban 9 etapas (7 invertidas, 2 simples); fusionadas con la siguiente llegan 5 y
/// fusionadas hasta el papel, las 9.
#[test]
fn una_etapa_que_no_llega_se_fusiona_con_las_menos_plegadas() {
    for (name, cp) in [("miura_4x4", miura_4x4()), ("waterbomb_3", waterbomb(3))] {
        let (convex, fig) = figure_of(&cp);
        let (track, _) = run_with(&convex, &fig, always(), 64);
        assert_staged_complete(name, &track, &fig);
        let ms = &track.metrics.milestones;
        assert!(
            ms[1..].iter().any(|h| h.op == Some(OperationKind::Collapse) && h.creases.len() > 4),
            "{name}: sin etapa fusionada: {ms:?}"
        );
    }
}

/// MEDIDO (~25 s): el waterbomb 5 forzado a etapas (30 etapas, 5 no llegan solas) sale COMPLETO con
/// varias fusiones encadenadas. Antes de arrastrar el arranque de la etapa engullida, la pista
/// quedaba con un hueco entre dos hitos (salto de 0,2·D, `Discontinuous`).
#[test]
#[ignore = "lenta (~25 s): el waterbomb 5 forzado a etapas"]
fn el_waterbomb_5_forzado_a_etapas_sale_completo_con_fusiones() {
    let (convex, fig) = figure_of(&waterbomb(5));
    let (track, secs) = run_with(&convex, &fig, always(), 64);
    println!("waterbomb 5: {secs:.1} s, {:?}", track.metrics.milestones.len());
    assert_staged_complete("waterbomb_5", &track, &fig);
}

/// MEDIDO: la etapa más plegada de la Miura 4x4 (una INVERTIDA, 4 pliegues voltean) no llega SOLA a
/// su hito (RMS 13,6 %·D); en la pista se rescata fusionándola (ver arriba), pero la SONDA de la
/// etapa sola (sin rescate) dice qué etapa y qué pliegues. La pista no promete más de lo que tiene.
#[test]
fn una_etapa_invertida_que_no_llega_se_localiza() {
    use engine::flat_milestones::{MilestoneJob, MilestoneParams, MilestoneStep};
    let (convex, fig) = figure_of(&miura_4x4());
    let mut mj = MilestoneJob::new(&convex, &fig, MilestoneParams::default()).unwrap();
    while let MilestoneStep::Running { .. } = mj.step(u64::MAX) {}
    let chain = mj.into_outcome().unwrap();
    let top = chain.milestones.len() - 2;
    let mut probe = FoldTrackJob::probe_stage(&convex, &fig, chain, top);
    while let TrackStep::Running { .. } = probe.step(64) {}
    let track = probe.into_outcome().unwrap();
    match &track.metrics.failure {
        None => panic!("la etapa sola llega: {:?}", track.status),
        Some(f) => {
            assert_eq!(f.kind, StageFailKind::Blocked, "{f:?}");
            assert_eq!(f.op, Some(OperationKind::Inverted));
            assert!(!f.creases.is_empty() && !f.faces.is_empty());
            match &track.status {
                TrackStatus::Unavailable { reason: TrackLimit::Blocked { stuck_creases, .. } }
                | TrackStatus::Partial { reason: TrackLimit::Blocked { stuck_creases, .. } } => {
                    assert_eq!(*stuck_creases, f.creases);
                }
                other => panic!("{other:?}"),
            }
        }
    }
}

// ----------------------------------------------------------------- tramo aproximado

/// Distancias entre una muestra fija de pares de nodos del fotograma `k`: no cambian con un
/// movimiento rígido, así que comparan dos fotogramas del MISMO estado plano en marcos distintos.
fn pair_distances(track: &FoldTrack, k: usize) -> Vec<f64> {
    let f = track.frame(k);
    let n = track.node_count();
    let p = |i: usize| [f64::from(f[3 * i]), f64::from(f[3 * i + 1]), f64::from(f[3 * i + 2])];
    (0..n.min(40))
        .flat_map(|a| (a + 1..n.min(40)).map(move |b| (a * n / 40, b * n / 40)))
        .map(|(a, b)| {
            let (u, v) = (p(a), p(b));
            ((u[0] - v[0]).powi(2) + (u[1] - v[1]).powi(2) + (u[2] - v[2]).powi(2)).sqrt()
        })
        .collect()
}

fn same_state(a: &FoldTrack, ka: usize, b: &FoldTrack, kb: usize) -> f64 {
    pair_distances(a, ka)
        .iter()
        .zip(pair_distances(b, kb))
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max)
        / a.diagonal
}

/// GARANTIZA: cuando el resolvedor físico no consigue un tramo, la pista sale COMPLETA de punta a
/// punta con ese tramo sustituido por un TRAMO APROXIMADO marcado como tal; su primer y su último
/// fotograma son los dos hitos y la figura final es la certificada.
#[test]
fn una_etapa_que_el_resolvedor_no_consigue_sale_como_tramo_aproximado() {
    let (convex, fig) = miura_tres_etapas();
    let (full, _) = run_with(&convex, &fig, always(), 64);
    assert!(full.metrics.approximate.is_empty());
    let mut job = FoldTrackJob::with_layers(&convex, &fig, always()).with_test_fail_stage(1);
    while let TrackStep::Running { .. } = job.step(64) {}
    let track = job.into_outcome().unwrap();
    let m = &track.metrics;
    assert_eq!(track.status, TrackStatus::Complete, "{:?} {m:?}", track.status);
    assert_eq!(m.stages, 3);
    assert_eq!(m.approximate.len(), 1, "{:?}", m.approximate);
    let seg = &m.approximate[0];
    assert_eq!((seg.stage, seg.stages), (2, 3));
    assert_eq!(seg.op, Some(OperationKind::Simple));
    assert!(!seg.creases.is_empty() && !seg.faces.is_empty());
    assert_eq!(seg.kind, StageFailKind::Blocked);
    // el tramo va del hito 1 al hito 2 de la pista: sus extremos son EXACTAMENTE esos estados
    let (ms, fms) = (&m.milestones, &full.metrics.milestones);
    assert_eq!(ms.len(), 4);
    assert_eq!(seg.frame_first, ms[1].frame);
    assert_eq!(seg.frame_last, ms[2].frame);
    for j in 0..4 {
        let d = same_state(&track, ms[j].frame as usize, &full, fms[j].frame as usize);
        assert!(d < 1e-5, "hito {j}: {d:e}");
    }
    // la barra llega al 100 % con el estado final certificado y sin traspaso
    assert_eq!((track.arc[0], *track.arc.last().unwrap()), (0.0, 1.0));
    assert_eq!(*track.fold_t.last().unwrap(), 1.0);
    assert!(m.pen_measured && m.pen_end == 0);
    assert!(m.failure.is_none());
    assert_eq!(track.frame(track.frame_count() - 1), full.frame(full.frame_count() - 1));
    // estirado y salto del tramo aproximado, medidos (umbrales: ver el barrido de corpus)
    assert!(m.disp_max <= CONTINUITY_MAX, "salto {:e}", m.disp_max);
    assert!(seg.disp_max <= CONTINUITY_MAX && seg.strain_p99 < APPROX_STRAIN_MAX, "{seg:?}");
    // lo demas (las etapas fisicas) no se toca
    assert!(m.strain_motion_p99_max < 5e-3, "{:e}", m.strain_motion_p99_max);
}

/// GARANTIZA: una COSTURA entre etapas mayor que [`CONTINUITY_MAX`] ya no tumba la pista entera
/// (antes: `Unavailable { Discontinuous }`). MEDIDO en un 5×5 de la comunidad: 8 costuras de
/// 0,031·D. Aquí se provocan desplazando la etapa central de la Miura de 3 etapas 0,05·D: la
/// pista sale COMPLETA hasta el 100 %, cada costura queda cubierta por un PUENTE aproximado
/// marcado con su causa (el salto y su tamaño), ningún paso de la barra supera el umbral, y la
/// figura final sigue siendo la certificada.
#[test]
fn una_costura_grande_no_tumba_la_pista_y_se_cubre_con_puentes_marcados() {
    let (convex, fig) = miura_tres_etapas();
    let (full, _) = run_with(&convex, &fig, always(), 64);
    let offset = 0.05;
    let mut job = FoldTrackJob::with_layers(&convex, &fig, always()).with_test_seam(1, offset);
    while let TrackStep::Running { .. } = job.step(64) {}
    let track = job.into_outcome().unwrap();
    let m = &track.metrics;
    assert_eq!(track.status, TrackStatus::Complete, "{:?} {m:?}", track.status);
    assert!(m.failure.is_none());
    assert!((m.seam_max - offset).abs() < 1e-3, "la costura se mide: {:e}", m.seam_max);
    assert!(m.disp_max <= CONTINUITY_MAX, "salto {:e}", m.disp_max);
    assert_eq!((track.arc[0], *track.arc.last().unwrap()), (0.0, 1.0));
    assert_eq!(*track.fold_t.last().unwrap(), 1.0);
    assert!(m.pen_measured && m.pen_end == 0);
    assert_eq!(track.frame(track.frame_count() - 1), full.frame(full.frame_count() - 1));
    // las dos costuras (entrada y salida de la etapa 2 de la barra), cada una con su puente
    let stages: Vec<u32> = m.approximate.iter().map(|a| a.stage).collect();
    assert_eq!(stages, vec![2, 3], "{:?}", m.approximate);
    for a in &m.approximate {
        assert!(a.is_seam_bridge(), "{a:?}");
        assert_eq!(a.kind, StageFailKind::Discontinuous);
        match a.limit {
            TrackLimit::Discontinuous { disp_max } => {
                assert!((disp_max - offset).abs() < 1e-3, "{a:?}")
            }
            ref other => panic!("{other:?}"),
        }
        assert!(a.frame_first < a.frame_last && a.disp_max <= CONTINUITY_MAX, "{a:?}");
    }
    // los puentes se suman a los fotogramas: los hitos se renumeran y siguen crecientes
    assert!(track.frame_count() > full.frame_count());
    assert!(m.milestones.windows(2).all(|w| w[0].frame < w[1].frame));
}

/// Umbral del estirado propio p99 de un tramo aproximado (ver el barrido de corpus).
const APPROX_STRAIN_MAX: f64 = 0.25;

/// GARANTIZA: la lista de tramos aproximados viaja por el protocolo (mensajes codificados y
/// ensamblados) y la pista que se reconstruye es idéntica, con la lista incluida.
#[test]
fn los_tramos_aproximados_viajan_por_el_protocolo() {
    use figure_protocol::{decode, encode, track_messages, TrackAssembler, WorkerMsg};
    let (convex, fig) = miura_tres_etapas();
    let mut job = FoldTrackJob::with_layers(&convex, &fig, always()).with_test_fail_stage(0);
    while let TrackStep::Running { .. } = job.step(64) {}
    let track = job.into_outcome().unwrap();
    assert_eq!(track.metrics.approximate.len(), 1, "{:?}", track.metrics.approximate);
    let mut asm = TrackAssembler::new();
    let mut got = None;
    for msg in track_messages(5, &track) {
        let wired: WorkerMsg = decode(&encode(&msg)).expect("legible");
        assert_eq!(wired, msg);
        got = got.or(asm.push(&wired));
    }
    let wired = got.expect("pista ensamblada");
    assert_eq!(wired, track);
    assert_eq!(wired.metrics.approximate, track.metrics.approximate);
    assert_eq!(wired.status, TrackStatus::Complete);
}

/// Peor fotograma INTERMEDIO de los tramos aproximados de `track` (sin los hitos ni los
/// fotogramas iguales a un hito): fracción de las aristas que no son pliegue con diedro > 5° y
/// mayor flecha (fracción de la diagonal), ver `engine::fold_track::facets`.
fn approx_facets(track: &FoldTrack, cp: &CreasePattern) -> (f64, f64) {
    use engine::fold_track::facets::{fold_edge_set, FlatEdges};
    let flat = FlatEdges::new(track, &fold_edge_set(track, cp));
    let hitos: Vec<&[f32]> =
        track.metrics.milestones.iter().map(|h| track.frame(h.frame as usize)).collect();
    let (mut over_5, mut sag) = (0.0f64, 0.0f64);
    for a in &track.metrics.approximate {
        for k in a.frame_first as usize..=a.frame_last as usize {
            if hitos.contains(&track.frame(k)) {
                continue;
            }
            let s = flat.stats(track, k);
            over_5 = over_5.max(s.fractions()[1]);
            sag = sag.max(s.sag_max);
        }
    }
    (over_5, sag)
}

/// GARANTIZA: un tramo aproximado no dobla el papel por aristas que no son pliegue («pliegues
/// fantasma»): cada pieza que no se pliega en el tramo se mueve como una placa rígida. MEDIDO en
/// la miura de tres etapas, todas aproximadas.
#[test]
fn un_tramo_aproximado_no_dobla_las_caras_por_lineas_que_no_son_pliegue() {
    let (convex, fig) = miura_tres_etapas();
    let mut job = FoldTrackJob::with_layers(&convex, &fig, always()).with_test_fail_all_stages();
    while let TrackStep::Running { .. } = job.step(64) {}
    let track = job.into_outcome().unwrap();
    assert_eq!(track.status, TrackStatus::Complete, "{:?}", track.status);
    assert_eq!(track.metrics.approximate.len(), 3, "{:?}", track.metrics.approximate);
    // MEDIDO: flecha máxima 1,0e-2 de la diagonal antes del arreglo (una cara por movimiento),
    // 3,1e-4 después (paneles rígidos)
    let (over_5, sag) = approx_facets(&track, &convex);
    assert!(sag < 2e-3, "flecha {sag:e} (aristas > 5°: {:.1} %)", 100.0 * over_5);
    assert!(over_5 < 0.05, "aristas > 5°: {:.1} %", 100.0 * over_5);
}

/// La pista por etapas (`always`) de `convex` con `f` aplicado al job antes de empezar.
fn staged_with(
    convex: &CreasePattern,
    fig: &FinalFigure,
    f: impl FnOnce(FoldTrackJob) -> FoldTrackJob,
) -> FoldTrack {
    let mut job = f(FoldTrackJob::with_layers(convex, fig, always()));
    while let TrackStep::Running { .. } = job.step(64) {}
    job.into_outcome().unwrap()
}

/// GARANTIZA (rescate con caras rígidas, `menos-etapas-aproximadas`): una etapa que pasa por el
/// rescate da la MISMA pista con uno o con varios hilos, y las mismas unidades; el rescate se
/// corre de verdad (la pista no es la de la etapa anulada sin rescate) y la barra llega al 100 %
/// con los hitos exactos.
#[test]
fn el_rescate_es_determinista_con_cualquier_numero_de_hilos() {
    let (convex, fig) = miura_tres_etapas();
    let one = staged_with(&convex, &fig, |j| j.with_test_rescue_stage(1).with_threads(1));
    let four = staged_with(&convex, &fig, |j| j.with_test_rescue_stage(1).with_threads(4));
    assert_eq!(one, four);
    assert_eq!(one.metrics.work_units, four.metrics.work_units);
    let interp = staged_with(&convex, &fig, |j| j.with_test_fail_stage(1));
    assert_ne!(one.frames, interp.frames, "el rescate no se corrió");
    assert!(one.metrics.work_units > interp.metrics.work_units);
    assert_eq!(one.status, TrackStatus::Complete, "{:?}", one.status);
    assert_eq!((one.arc[0], *one.arc.last().unwrap()), (0.0, 1.0));
    let (full, _) = run_with(&convex, &fig, always(), 64);
    let (ms, fms) = (&one.metrics.milestones, &full.metrics.milestones);
    assert_eq!(ms.len(), fms.len());
    for j in 0..ms.len() {
        let d = same_state(&one, ms[j].frame as usize, &full, fms[j].frame as usize);
        assert!(d < 1e-5, "hito {j}: {d:e}");
    }
}

/// GARANTIZA: la marcha normal no cambia. Las pistas que no pasan por el rescate (Miura de 3
/// etapas, que llega, y waterbomb 3 forzado a etapas, cuya etapa que no llega se rescata
/// FUSIONÁNDOLA, que va antes que el rescate) salen iguales bit a bit con el rescate y sin él, con
/// las mismas unidades.
#[test]
fn la_marcha_normal_sale_igual_con_el_rescate_y_sin_el() {
    let (miura, miura_fig) = miura_tres_etapas();
    let (wb, wb_fig) = figure_of(&waterbomb(3));
    for (name, convex, fig) in [("miura_12", &miura, &miura_fig), ("waterbomb_3", &wb, &wb_fig)] {
        let on = staged_with(convex, fig, |j| j);
        let off = staged_with(convex, fig, FoldTrackJob::with_test_without_rescue);
        assert_eq!(on, off, "{name}");
        assert_eq!(on.metrics.work_units, off.metrics.work_units, "{name}");
    }
}

/// GARANTIZA: un rescate que no certifica COMPITE con la interpolación y se queda el que menos
/// estira; si gana la interpolación, el tramo es EXACTAMENTE el de hoy (respaldo). Las dos ramas
/// salen en estos patrones pequeños: en Miura la interpolación casi no estira, y en el waterbomb 3
/// estira más que el rescate.
#[test]
fn el_rescate_que_no_certifica_compite_con_la_interpolacion() {
    let (miura, miura_fig) = miura_tres_etapas();
    let (wb, wb_fig) = figure_of(&waterbomb(3));
    let (mut kept_interp, mut kept_rescue) = (0, 0);
    for (name, convex, fig, stage) in
        [("miura_12", &miura, &miura_fig, 1), ("waterbomb_3", &wb, &wb_fig, 0)]
    {
        let r = staged_with(convex, fig, |j| j.with_test_rescue_compete(stage));
        let i = staged_with(convex, fig, |j| j.with_test_fail_stage(stage));
        let (ra, ia) = (&r.metrics.approximate, &i.metrics.approximate);
        assert_eq!((ra.len(), ia.len()), (1, 1), "{name}: {ra:?} {ia:?}");
        assert_eq!(r.status, TrackStatus::Complete, "{name}");
        assert_eq!((r.arc[0], *r.arc.last().unwrap()), (0.0, 1.0), "{name}");
        // la causa es la del fallo físico, no la del rescate
        assert_eq!(ra[0].kind, ia[0].kind, "{name}");
        assert!(ra[0].strain_p99 <= ia[0].strain_p99, "{name}: {ra:?} {ia:?}");
        if r.frames == i.frames {
            assert_eq!(ra[0].strain_p99, ia[0].strain_p99, "{name}");
            assert_eq!(ra[0].by_face, ia[0].by_face, "{name}");
            kept_interp += 1;
        } else {
            assert!(ra[0].strain_p99 < ia[0].strain_p99, "{name}: {ra:?} {ia:?}");
            assert!(!ra[0].by_face, "{name}");
            kept_rescue += 1;
        }
    }
    assert_eq!((kept_interp, kept_rescue), (1, 1));
}
