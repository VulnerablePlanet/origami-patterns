//! «Cancelar» la pista DENTRO de sus pasos largos (`FoldTrackJob::with_keep_going` y
//! `run_job_and_track_cancellable`): la consulta de cancelación llega a las etapas de una ronda y
//! al tramo aproximado, no solo a la frontera entre llamadas a `step`. Y mientras no se cancela,
//! la pista es la misma bit a bit.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_figure::{
    FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
};
use engine::fold_track::{FoldTrack, FoldTrackJob, FoldTrackParams, StageMode, TrackStep};
use figure_protocol::{FigureRequest, TrackRequest, PROTOCOL};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn figure_of(cp: &CreasePattern) -> (CreasePattern, FinalFigure) {
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    let convex = job.convex_input().expect("convexificable").clone();
    match job.into_outcome().unwrap() {
        FinalFigureOutcome::Figure(f) => (convex, *f),
        _ => panic!("sin figura"),
    }
}

fn miura_4x4() -> CreasePattern {
    generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap()
}

/// El patrón del hito `k` de la cadena de `cp` (como en `staged_track_test`).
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

/// La Miura 4x4 plegada hasta su hito de 12 pliegues: tres etapas.
fn miura_tres_etapas() -> CreasePattern {
    let (cp, fig) = figure_of(&miura_4x4());
    pattern_of_milestone(&cp, &fig, 3)
}

fn always() -> FoldTrackParams {
    FoldTrackParams { staged: StageMode::Always, ..FoldTrackParams::default() }
}

/// Todas las etapas por el TRAMO APROXIMADO (el paso atómico largo) y por etapas.
fn job(convex: &CreasePattern, fig: &FinalFigure) -> FoldTrackJob {
    FoldTrackJob::with_layers(convex, fig, always()).with_test_fail_all_stages()
}

fn run(mut job: FoldTrackJob) -> (Option<FoldTrack>, bool, u64) {
    while let TrackStep::Running { .. } = job.step(64) {}
    let (interrupted, units) = (job.interrupted(), job.units_done());
    (job.into_outcome(), interrupted, units)
}

/// Una consulta que dice «sigue» las `k` primeras veces y «para» después, y cuenta las llamadas.
fn stop_after(k: usize) -> (Arc<AtomicUsize>, engine::fold_track::KeepGoing) {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    (calls, Arc::new(move || c.fetch_add(1, Ordering::SeqCst) < k))
}

/// GARANTIZA: con la consulta siempre cierta la pista es EXACTAMENTE la de siempre (solo se lee),
/// y se consulta muchas más veces que pasos de 64 unidades da el job (dentro de las rondas y de
/// cada fotograma del tramo aproximado).
#[test]
fn sin_cancelar_la_pista_es_la_misma_y_se_consulta_dentro_de_los_pasos() {
    let (convex, fig) = figure_of(&miura_tres_etapas());
    let (base, _, base_units) = run(job(&convex, &fig));
    let base = base.expect("pista");
    assert!(!base.metrics.approximate.is_empty(), "el caso pasa por el tramo aproximado");
    let (calls, go) = stop_after(usize::MAX);
    let mut j = job(&convex, &fig).with_keep_going(go);
    let mut steps = 0usize;
    while let TrackStep::Running { .. } = j.step(64) {
        steps += 1;
    }
    assert!(!j.interrupted());
    assert_eq!(j.units_done(), base_units);
    assert_eq!(j.into_outcome().expect("pista"), base, "la misma pista, bit a bit");
    let calls = calls.load(Ordering::SeqCst);
    assert!(calls > 4 * (steps + 1), "{calls} consultas en {} pasos de `step`", steps + 1);
}

/// Consultas que una etapa puede hacer DESPUÉS del primer «para», todas de salida y sin trabajo
/// entre ellas: el fotograma del tramo aproximado que lo recibe, la vuelta de la variante
/// (`pick_variant`), la del nivel de rigidez (`generate`), la de la etapa (`approximate`) y la
/// condición de su ronda (`StageJob::round`).
const SALIDA_POR_ETAPA: usize = 5;
/// Y las del job: al cerrar la ronda (`advance_stages`) y tras el paso (`step`).
const SALIDA_DEL_JOB: usize = 2;

/// GARANTIZA: cancelada en cualquier punto y con cualquier número de hilos, la pista para EN
/// SEGUIDA y sin resultado. Tras el primer «para» solo quedan las consultas de SALIDA de cada etapa
/// en curso y del job (una cota que sale de la estructura, no de la máquina): ninguna consulta de
/// un paso de trabajo nuevo, que harían falta para seguir calculando. Con un hilo, además, es
/// determinista.
#[test]
fn cancelada_a_mitad_para_en_seguida_y_sin_resultado() {
    let (convex, fig) = figure_of(&miura_tres_etapas());
    for threads in [1, 2, 8] {
        let job = || job(&convex, &fig).with_threads(threads);
        let (calls, go) = stop_after(usize::MAX);
        let (track, _, _) = run(job().with_keep_going(go));
        let stages = track.expect("pista").metrics.stages as usize;
        let total = calls.load(Ordering::SeqCst);
        let cota = SALIDA_POR_ETAPA * stages + SALIDA_DEL_JOB;
        for k in [0, 1, 2, 5, total / 4, total / 2, total.saturating_sub(2)] {
            let (calls, go) = stop_after(k);
            let (out, interrupted, _) = run(job().with_keep_going(go));
            assert!(interrupted, "{threads} hilos, k = {k}: cancelada");
            assert!(out.is_none(), "{threads} hilos, k = {k}: sin resultado");
            let after = calls.load(Ordering::SeqCst).saturating_sub(k);
            assert!(
                after <= cota,
                "{threads} hilos, k = {k}: {after} consultas tras el «para» (cota {cota})"
            );
            if threads == 1 {
                let (again, go) = stop_after(k);
                let _ = run(job().with_keep_going(go));
                assert_eq!(again.load(Ordering::SeqCst), k + after, "k = {k}: determinista");
            }
        }
    }
}

/// GARANTIZA: cancelada a mitad del RESCATE con caras rígidas (las tres etapas pasan por él), la
/// pista para EN SEGUIDA y sin resultado, con la misma cota de consultas de salida; sin cancelar,
/// es la misma pista bit a bit. El rescate avanza por pasos atómicos dentro de la ronda.
#[test]
fn cancelada_a_mitad_del_rescate_para_en_seguida_y_sin_resultado() {
    let (convex, fig) = figure_of(&miura_tres_etapas());
    let job = || {
        (0..3).fold(FoldTrackJob::with_layers(&convex, &fig, always()), |j, i| {
            j.with_test_rescue_stage(i)
        })
    };
    let (base, _, base_units) = run(job());
    let base = base.expect("pista");
    let (plain, _, _) = run(FoldTrackJob::with_layers(&convex, &fig, always()));
    assert_ne!(plain.expect("pista").frames, base.frames, "el caso pasa por el rescate");
    let (calls, go) = stop_after(usize::MAX);
    let (track, _, units) = run(job().with_keep_going(go));
    assert_eq!(units, base_units);
    assert_eq!(track.expect("pista"), base, "la misma pista, bit a bit");
    let total = calls.load(Ordering::SeqCst);
    let cota = SALIDA_POR_ETAPA * base.metrics.stages as usize + SALIDA_DEL_JOB;
    for k in [1, total / 4, total / 2, 3 * total / 4] {
        let (calls, go) = stop_after(k);
        let (out, interrupted, _) = run(job().with_keep_going(go));
        assert!(interrupted, "k = {k}: cancelada");
        assert!(out.is_none(), "k = {k}: sin resultado");
        let after = calls.load(Ordering::SeqCst).saturating_sub(k);
        assert!(after <= cota, "k = {k}: {after} consultas tras el «para» (cota {cota})");
    }
}

/// GARANTIZA: el camino de la app (`run_job_and_track_cancellable`) da lo mismo que el de siempre
/// sin cancelar, y `None` si se cancela con la pista a medias.
#[test]
fn el_camino_de_la_app_cancelable_da_lo_mismo_y_none_al_cancelar() {
    let req = TrackRequest {
        figure: FigureRequest {
            protocol: PROTOCOL,
            job: 1,
            cp: miura_tres_etapas(),
            work_cap: None,
            thickness: None,
        },
        track: always(),
    };
    let base = figure_protocol::run_job_and_track_staged(&req, |_| {}, |_| {}, |_, _| {}, || true)
        .expect("sin cancelar");
    let (_, go) = stop_after(usize::MAX);
    let out = figure_protocol::run_job_and_track_cancellable(&req, |_| {}, |_| {}, |_, _| {}, go)
        .expect("sin cancelar");
    assert_eq!(out.track, base.track);
    // cancelada en cuanto empieza la pista (la figura ya salió)
    let figure_done = Arc::new(AtomicUsize::new(0));
    let fd = Arc::clone(&figure_done);
    let go: engine::fold_track::KeepGoing = Arc::new(move || fd.load(Ordering::SeqCst) == 0);
    let out = figure_protocol::run_job_and_track_cancellable(
        &req,
        |_| {
            figure_done.store(1, Ordering::SeqCst);
        },
        |_| {},
        |_, _| {},
        go,
    );
    assert!(out.is_none(), "cancelada a mitad de la pista no da resultado");
}
