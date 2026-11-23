//! Pista de plegado (`engine::fold_track`) sobre patrones reales del repo: Miura 4x4 y
//! waterbomb 3 dan pista completa; la grulla se rinde dentro del presupuesto.
//!
//! Las cifras de los umbrales son MEDIDAS (ver el comentario de cada test); la fisica NO es
//! bit a bit portable entre Windows y Linux, asi que se comparan con tolerancia, nunca con
//! huellas exactas de la pista.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_figure::{
    FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
};
use engine::fold_track::{
    FoldTrack, FoldTrackJob, FoldTrackParams, TrackLimit, TrackStatus, TrackStep, CONTINUITY_MAX,
    FLAT_RMS_MAX,
};
use std::time::Instant;

pub fn miura_4x4() -> CreasePattern {
    generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap()
}

pub fn waterbomb(n: usize) -> CreasePattern {
    generators::waterbomb(n, 1.0).unwrap().to_crease_pattern().unwrap()
}

pub fn crane() -> CreasePattern {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold"))
            .unwrap();
    formats::fold::from_fold(&text).unwrap().cp
}

/// La figura certificada y el patron convexificado sobre el que se hizo.
pub fn figure_of(cp: &CreasePattern) -> (CreasePattern, FinalFigure) {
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

pub fn run_track(cp: &CreasePattern, fig: &FinalFigure, cap: Option<u64>) -> (FoldTrack, f64) {
    let t0 = Instant::now();
    let mut job =
        FoldTrackJob::new(cp, &fig.figure, FoldTrackParams { work_cap: cap, ..Default::default() });
    while let TrackStep::Running { .. } = job.step(64) {}
    let secs = t0.elapsed().as_secs_f64();
    (job.into_outcome().unwrap(), secs)
}

fn p(v: &[f32], i: usize) -> [f64; 3] {
    [f64::from(v[3 * i]), f64::from(v[3 * i + 1]), f64::from(v[3 * i + 2])]
}

/// Comprueba lo que toda pista COMPLETA promete.
fn assert_complete(name: &str, track: &FoldTrack, fig: &FinalFigure) {
    let m = &track.metrics;
    assert_eq!(track.status, TrackStatus::Complete, "{name}: {:?} {m:?}", track.status);
    assert!(m.pen_measured, "{name}");
    // t = 1 es la figura: mismos nodos, f32 de la posicion de la figura, 0 pares Moller
    assert_eq!(m.pen_end, 0, "{name}: la figura final se atraviesa");
    assert!(track.penetrating(track.frame_count() - 1).is_empty());
    let last = track.frame(track.frame_count() - 1);
    let d = track.diagonal;
    let pos = fig.figure.positions_3d();
    // cada nodo de la pista cae sobre un punto de la figura (la malla fina solo anade nodos
    // en los bordes de las celdas)
    let mut worst = 0.0f64;
    for i in 0..track.node_count() {
        let q = p(last, i);
        let best = pos
            .iter()
            .map(|c| ((c.x - q[0]).powi(2) + (c.y - q[1]).powi(2) + (c.z - q[2]).powi(2)).sqrt())
            .fold(f64::MAX, f64::min);
        worst = worst.max(best);
    }
    assert!(worst < 1e-6 * d, "{name}: t=1 se aleja {worst:e} de la figura");
    // t = 0 plano
    assert!(m.rms_flat <= FLAT_RMS_MAX / 10.0, "{name}: rms_flat {:e}", m.rms_flat);
    assert_eq!(track.fold_t[0], 0.0);
    assert_eq!(*track.fold_t.last().unwrap(), 1.0);
    // continuidad y estirado
    assert!(m.disp_max <= CONTINUITY_MAX, "{name}: salto {:e}", m.disp_max);
    assert!(m.strain_p99_max < 0.03, "{name}: estirado p99 {:e}", m.strain_p99_max);
    // arco: monotono de 0 a 1
    assert_eq!(track.arc[0], 0.0);
    assert!((track.arc.last().unwrap() - 1.0).abs() < 1e-6);
    assert!(track.arc.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(track.frames.len(), track.frame_count() * 3 * track.node_count());
}

#[test]
#[ignore = "medida"]
fn medida_pistas() {
    for (name, cp) in [
        ("miura_4x4", miura_4x4()),
        ("waterbomb_3", waterbomb(3)),
        ("waterbomb_5", waterbomb(5)),
        ("crane", crane()),
    ] {
        let t0 = Instant::now();
        let (convex, fig) = figure_of(&cp);
        let fig_s = t0.elapsed().as_secs_f64();
        let (track, secs) = run_track(&convex, &fig, None);
        println!(
            "== {name}: figura {fig_s:.2}s pista {secs:.2}s\n   {:?}\n   {:?}",
            track.status, track.metrics
        );
    }
}

#[test]
fn la_miura_4x4_da_pista_completa() {
    let (convex, fig) = figure_of(&miura_4x4());
    let (track, _) = run_track(&convex, &fig, None);
    assert_complete("miura_4x4", &track, &fig);
    // Miura: sin traspaso en ningun fotograma (medido: 0)
    assert_eq!(track.metrics.pen_frames, 0);
}

#[test]
fn el_waterbomb_3_da_pista_completa() {
    let (convex, fig) = figure_of(&waterbomb(3));
    let (track, _) = run_track(&convex, &fig, None);
    assert_complete("waterbomb_3", &track, &fig);
    // MEDIDO: el waterbomb 3 se atraviesa en 189 de 386 fotogramas (jamas en t = 1)
    assert!(track.metrics.pen_frames > 0, "el detector de traspaso no ve nada");
    assert!(track.metrics.jumps > 0 && track.metrics.snap_frames > 0);
}

// ------------------------------------------------------------------ grulla, presupuesto, cancelacion

/// MEDIDO (perfil de test, motor optimizado): la grulla sin tope tarda 160 s y 321.000 unidades y
/// acaba bloqueada a 0,205·D del plano. Con el presupuesto por defecto se rinde por proyeccion a
/// las ~5.000 unidades (unos 3 s) y NO entrega pista.
#[test]
fn la_grulla_se_rinde_dentro_del_presupuesto() {
    let (convex, fig) = figure_of(&crane());
    let t0 = Instant::now();
    let (track, _) = run_track(&convex, &fig, None);
    let secs = t0.elapsed().as_secs_f64();
    let m = &track.metrics;
    match &track.status {
        TrackStatus::Unavailable {
            reason: TrackLimit::TooExpensive { t_reached, projected_units },
        } => {
            assert!(*t_reached > 0.5, "se rindio con el desplegado en {t_reached}");
            assert!(*projected_units > 3 * m.work_cap, "proyeccion {projected_units}");
        }
        other => panic!("la grulla debia rendirse por coste: {other:?}"),
    }
    // trabajo: bastante menos que el tope (la proyeccion corta antes de agotarlo)
    assert!(m.work_units <= m.work_cap / 2, "gasto {} de {}", m.work_units, m.work_cap);
    assert!(track.frames.is_empty() && track.paper.is_empty(), "sin pista no hay malla");
    assert!(secs < 30.0, "tardo {secs} s en rendirse");
}

#[test]
fn un_tope_minimo_no_da_pista() {
    let (convex, fig) = figure_of(&miura_4x4());
    let (track, _) = run_track(&convex, &fig, Some(50));
    // con 50 unidades la proyeccion (la Miura cuesta ~1.400) ya la declara inabordable
    match &track.status {
        TrackStatus::Unavailable {
            reason:
                TrackLimit::BudgetExhausted { t_reached } | TrackLimit::TooExpensive { t_reached, .. },
        } => assert!(*t_reached > 0.5, "{t_reached}"),
        other => panic!("{other:?}"),
    }
    assert!(track.frames.is_empty());
    // el gasto se pasa del tope a lo sumo por un paso atomico
    assert!(track.metrics.work_units <= 50 + 8, "{}", track.metrics.work_units);
}

/// MEDIDO: la Miura 4x4 cuesta 1.400 unidades. Con 1.000 el desplegado va por t = 0,3: pista
/// PARCIAL (de ese t a 1), sin medida de traspaso, que acaba exactamente en la figura.
#[test]
fn un_tope_a_medias_da_una_pista_parcial_que_acaba_en_la_figura() {
    let (convex, fig) = figure_of(&miura_4x4());
    let (full, _) = run_track(&convex, &fig, None);
    let (track, _) = run_track(&convex, &fig, Some(1_000));
    let TrackStatus::Partial { reason: TrackLimit::BudgetExhausted { t_reached } } = &track.status
    else {
        panic!("{:?} {:?}", track.status, track.metrics);
    };
    assert!(*t_reached > 0.0 && f64::from(*t_reached) <= engine::fold_track::PARTIAL_MAX_T);
    assert_eq!(track.fold_t[0], *t_reached);
    assert_eq!(*track.fold_t.last().unwrap(), 1.0);
    assert!(!track.metrics.pen_measured && track.pen_offsets.is_empty());
    assert!(track.penetrating(0).is_empty());
    // los fotogramas que comparte con la pista completa son los mismos (misma marcha)
    let n = track.frame_count();
    let off = full.frame_count() - n;
    assert_eq!(track.frame(n - 1), full.frame(full.frame_count() - 1));
    assert_eq!(track.frame(0), full.frame(off));
    assert!(track.metrics.work_units <= 1_000 + 8);
}

#[test]
fn el_troceo_no_cambia_el_resultado_bit_a_bit() {
    let (convex, fig) = figure_of(&miura_4x4());
    let run = |chunk: u64| {
        let mut job = FoldTrackJob::new(&convex, &fig.figure, FoldTrackParams::default());
        while let TrackStep::Running { .. } = job.step(chunk) {}
        job.into_outcome().unwrap()
    };
    let (a, b, c) = (run(1), run(64), run(u64::MAX));
    assert_eq!(a, b);
    assert_eq!(b, c);
    // y repetir da lo mismo (determinista en una misma maquina; entre plataformas la fisica no
    // es bit a bit portable: ver `metrics` con tolerancia en los demas tests)
    assert_eq!(run(64), b);
}

#[test]
fn cancelar_es_soltar_el_job_y_cada_paso_es_acotado() {
    let (convex, fig) = figure_of(&waterbomb(3));
    let mut job = FoldTrackJob::new(&convex, &fig.figure, FoldTrackParams::default());
    let mut steps = 0;
    let mut last_units = 0;
    while steps < 40 {
        match job.step(1) {
            TrackStep::Running { units_done, fold_t, .. } => {
                assert!(units_done > last_units, "las unidades no avanzan");
                assert!((0.0..=1.0).contains(&fold_t));
                last_units = units_done;
            }
            TrackStep::Done => panic!("termino demasiado pronto"),
        }
        steps += 1;
    }
    assert!(job.outcome().is_none());
    drop(job); // cancelar: no queda nada que limpiar
}

#[test]
fn locate_reparte_la_barra_por_longitud_de_arco() {
    let (convex, fig) = figure_of(&waterbomb(3));
    let (track, _) = run_track(&convex, &fig, None);
    let n = track.frame_count();
    assert_eq!(track.locate(0.0), Some((0, 1, 0.0)));
    let (k0, k1, a) = track.locate(1.0).unwrap();
    assert_eq!((k0, k1), (n - 2, n - 1));
    assert!((a - 1.0).abs() < 1e-6);
    // monotono: u mayor => (k, a) mayor o igual
    let mut prev = (0usize, 0.0f32);
    for i in 0..=200 {
        let (k, _, a) = track.locate(i as f32 / 200.0).unwrap();
        assert!((k, a) >= prev, "{k} {a} tras {prev:?}");
        prev = (k, a);
    }
    // velocidad uniforme: el desplazamiento por tramo de u igual es casi constante
    let d = track.diagonal as f32;
    let at = |u: f32| {
        let (k, k1, a) = track.locate(u).unwrap();
        let (f0, f1) = (track.frame(k), track.frame(k1));
        f0.iter().zip(f1).map(|(x, y)| x + (y - x) * a).collect::<Vec<f32>>()
    };
    let step = |u0: f32, u1: f32| {
        let (p, q) = (at(u0), at(u1));
        (0..track.node_count())
            .map(|i| {
                ((p[3 * i] - q[3 * i]).powi(2)
                    + (p[3 * i + 1] - q[3 * i + 1]).powi(2)
                    + (p[3 * i + 2] - q[3 * i + 2]).powi(2))
                .sqrt()
            })
            .fold(0.0f32, f32::max)
            / d
    };
    let (mut lo, mut hi) = (f32::MAX, 0.0f32);
    for i in 0..50 {
        let s = step(i as f32 / 50.0, (i + 1) as f32 / 50.0);
        lo = lo.min(s);
        hi = hi.max(s);
    }
    assert!(hi < 2.5 * lo + 1e-4, "la barra no reparte por arco: {lo} .. {hi}");
}

#[test]
fn la_unica_conversion_lleva_t0_al_papel() {
    let (convex, fig) = figure_of(&miura_4x4());
    let (track, _) = run_track(&convex, &fig, None);
    let (r, t) = track.rigid_to_paper().unwrap();
    let f0 = track.frame(0);
    let mut worst = 0.0f64;
    let mut zmax = 0.0f64;
    for i in 0..track.node_count() {
        let q = p(f0, i);
        let w: Vec<f64> =
            (0..3).map(|a| r[a][0] * q[0] + r[a][1] * q[1] + r[a][2] * q[2] + t[a]).collect();
        let e = ((w[0] - f64::from(track.paper[i][0])).powi(2)
            + (w[1] - f64::from(track.paper[i][1])).powi(2))
        .sqrt();
        worst = worst.max(e);
        zmax = zmax.max(w[2].abs());
    }
    assert!(worst < 1e-4 * track.diagonal, "{worst}");
    assert!(zmax < 1e-4 * track.diagonal, "{zmax}");
    // el anverso queda hacia +z: determinante +1 (sin reflexion)
    let det = r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1])
        - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
        + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0]);
    assert!((det - 1.0).abs() < 1e-9);
}

/// MEDIDO (perfil de test, motor optimizado): waterbomb 5 = 21.986 unidades, 8,6-10,3 s,
/// pista completa con estirado p99 en vuelo de 2,57 % (el de la propia figura). Es lento para
/// el CI: se mide a mano.
#[test]
#[ignore = "lento (~10 s): waterbomb 5 completo"]
fn el_waterbomb_5_da_pista_completa() {
    let (convex, fig) = figure_of(&waterbomb(5));
    let (track, secs) = run_track(&convex, &fig, None);
    assert_complete("waterbomb_5", &track, &fig);
    assert!(track.metrics.work_units < engine::fold_track::DEFAULT_WORK_CAP, "{secs}");
}

/// Corpus local (no va al repo): GenericMan16 y Bookman se rinden como la grulla.
#[test]
#[ignore = "corpus local: lee los FOLD de ORIGAMI_FOLD_DIR"]
fn genericman16_y_bookman_se_rinden_dentro_del_presupuesto() {
    let dir = std::env::var("ORIGAMI_FOLD_DIR")
        .unwrap_or_else(|_| r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0".to_string());
    for name in ["genericman16", "bookman"] {
        let Ok(text) = std::fs::read_to_string(format!("{dir}/{name}.fold")) else {
            eprintln!("SALTADO: no existe {name}.fold en {dir}");
            continue;
        };
        let cp = formats::fold::from_fold(&text).unwrap().cp;
        let (convex, fig) = figure_of(&cp);
        let (track, secs) = run_track(&convex, &fig, None);
        println!("{name}: {secs:.1} s {:?} {:?}", track.status, track.metrics.work_units);
        assert!(matches!(track.status, TrackStatus::Unavailable { .. }), "{name}");
        assert!(track.metrics.work_units <= track.metrics.work_cap, "{name}");
    }
}
