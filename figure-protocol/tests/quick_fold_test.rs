//! El orden en que la ventana recibe el plegado: la pista rápida primero y la física solo cuando
//! hace falta.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::fold_track::{FoldTrack, FoldTrackParams, TrackStatus, QUICK_GOOD_STRAIN};
use engine::planar::{planarize, Segment};
use figure_protocol::{
    encode, preview_messages, run_job_and_fold, serve_request, track_messages, FigureRequest,
    TrackAssembler, TrackOutcome, TrackRequest, WorkerMsg, PROTOCOL,
};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn request(cp: CreasePattern) -> TrackRequest {
    TrackRequest {
        figure: FigureRequest { protocol: PROTOCOL, job: 4, cp, work_cap: None, thickness: None },
        track: FoldTrackParams { quick: true, ..Default::default() },
    }
}

fn miura() -> CreasePattern {
    generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap()
}

/// El giro cuadrado clásico (el cuadrado del centro, todo valle): pliega plano, pero no con las
/// caras rígidas. Cada vértice del cuadrado lleva las dos líneas de sus tablas al borde. (Con un
/// giro de menos de 45° las cuatro solapas se taparían en ciclo sobre el centro.)
fn flexes() -> CreasePattern {
    let at = |i: usize| {
        let angle = (105.0 + 90.0 * i as f64).to_radians();
        (2.0 + 0.8 * angle.cos(), 2.0 + 0.8 * angle.sin())
    };
    let to_border = |(x, y): (f64, f64), i: usize| match i % 4 {
        0 => (4.0, y),
        1 => (x, 4.0),
        2 => (0.0, y),
        _ => (x, 0.0),
    };
    let mut lines = Vec::new();
    for i in 0..4 {
        lines.push(Segment::valley(at(i), at((i + 1) % 4)));
        lines.push(Segment::mountain(at(i), to_border(at(i), i)));
        lines.push(Segment::valley(at(i), to_border(at(i), i + 1)));
    }
    planarize(4.0, &lines).unwrap()
}

/// GARANTIZA: si la pista rápida no estira el papel es la definitiva, sin pasar por la física.
#[test]
fn un_patron_rigido_no_paga_la_fisica() {
    let (previews, stages, progress) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let out = run_job_and_fold(
        &request(miura()),
        |_| {},
        |_| previews.set(previews.get() + 1),
        |p| {
            if matches!(p, figure_protocol::RunProgress::Track { .. }) {
                progress.set(progress.get() + 1);
            }
        },
        |_, _| stages.set(stages.get() + 1),
        Arc::new(|| true),
    );
    let track = out.and_then(|o| o.track).expect("hay pista");
    assert_eq!(track.status, TrackStatus::Complete);
    assert!(track.metrics.quick && track.metrics.strain_motion_p99_max <= QUICK_GOOD_STRAIN);
    assert_eq!((previews.get(), stages.get(), progress.get()), (0, 0, 0));
}

/// GARANTIZA: si lo estira se entrega ya, recorrible de punta a punta, y la definitiva nunca es
/// peor.
#[test]
fn un_patron_que_flexiona_se_ve_ya_y_despues_se_afina() {
    let preview = RefCell::new(None::<FoldTrack>);
    let out = run_job_and_fold(
        &request(flexes()),
        |_| assert!(preview.borrow().is_none(), "la figura va delante"),
        |t| *preview.borrow_mut() = Some(t.clone()),
        |_| {},
        |_, _| {},
        Arc::new(|| true),
    );
    let last = out.and_then(|o| o.track).expect("hay pista");
    let preview = preview.into_inner().expect("la rápida se entregó");
    assert_eq!(preview.status, TrackStatus::Complete);
    assert_eq!((preview.fold_t[0], preview.fold_t[preview.frame_count() - 1]), (0.0, 1.0));
    assert!(preview.metrics.strain_motion_p99_max > QUICK_GOOD_STRAIN);
    assert_eq!(last.status, TrackStatus::Complete);
    assert!(last.metrics.strain_p99_max <= preview.metrics.strain_p99_max);
}

/// GARANTIZA: cancelar mientras se afina corta la física.
#[test]
fn cancelar_mientras_se_afina_no_deja_pista_definitiva() {
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&stop);
    let out: Option<TrackOutcome> = run_job_and_fold(
        &request(flexes()),
        |_| {},
        |_| stop.store(true, Ordering::Relaxed),
        |_| {},
        |_, _| {},
        Arc::new(move || !seen.load(Ordering::Relaxed)),
    );
    assert!(stop.load(Ordering::Relaxed), "llegó a enseñar la rápida");
    assert!(out.is_none());
}

/// GARANTIZA: por el cable salen las dos pistas del mismo trabajo, la provisional y la definitiva,
/// y se reconstruyen bit a bit.
#[test]
fn el_worker_manda_la_provisional_y_la_definitiva() {
    let messages = RefCell::new(Vec::new());
    serve_request(
        &encode(&request(flexes())),
        || 0.0,
        |bytes| messages.borrow_mut().push(figure_protocol::decode::<WorkerMsg>(&bytes).unwrap()),
    );
    let messages = messages.into_inner();
    let mut assembler = TrackAssembler::new();
    let tracks: Vec<FoldTrack> = messages.iter().filter_map(|m| assembler.push(m)).collect();
    assert_eq!(tracks.len(), 2);
    let at = |f: fn(&WorkerMsg) -> bool| messages.iter().position(f).unwrap();
    let done = at(|m| matches!(m, WorkerMsg::Done { .. }));
    let preview = at(|m| matches!(m, WorkerMsg::TrackPreview { .. }));
    assert!(done < preview && preview < messages.len() - 1);
    assert!(matches!(messages.last(), Some(WorkerMsg::TrackDone { .. })));
    let mut again = TrackAssembler::new();
    let copy: Vec<FoldTrack> = preview_messages(4, &tracks[0])
        .iter()
        .chain(&track_messages(4, &tracks[1]))
        .filter_map(|m| again.push(m))
        .collect();
    assert_eq!(copy, tracks);
}
