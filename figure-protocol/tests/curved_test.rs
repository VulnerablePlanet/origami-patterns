//! Un patrón cuyo único impedimento son sus pliegues curvos: no hay figura, pero sí pista.

use editor_core::document::EditorDocument;
use engine::fold_track::{FoldTrack, FoldTrackParams, TrackStatus};
use engine::planar::SegmentAssignment::{Mountain, Valley};
use figure_protocol::{
    decode, encode, run_job_and_track, serve_request, FigureRequest, FigureVerdict, TrackAssembler,
    TrackRequest, WorkerMsg, PROTOCOL,
};

fn arc() -> EditorDocument {
    let mut doc = EditorDocument::new(4.0, 8).unwrap();
    let at = |i: i32| {
        let x = f64::from(i) / 4.0;
        (x, 2.0 + 0.5 * (1.0 - (x / 2.0 - 1.0).powi(2)))
    };
    for i in 0..16 {
        doc.add_crease(at(i), at(i + 1), Mountain).unwrap().unwrap();
    }
    doc
}

fn request(doc: &EditorDocument) -> TrackRequest {
    let cp = doc.to_crease_pattern().unwrap();
    let figure = FigureRequest { protocol: PROTOCOL, job: 3, cp, work_cap: None, thickness: None };
    TrackRequest { figure, track: FoldTrackParams { quick: true, ..Default::default() } }
}

/// GARANTIZA que por el cable del navegador llega el veredicto, el avance y la misma pista que en
/// escritorio.
#[test]
fn un_patron_curvo_da_pista_sin_figura() {
    let req = request(&arc());
    let (mut seen, mut steps) = (Vec::new(), 0);
    let out = run_job_and_track(
        &req,
        |r| seen.push(r.verdict.clone()),
        |p| steps += usize::from(matches!(p, figure_protocol::RunProgress::Track { .. })),
        || true,
    )
    .unwrap();
    assert_eq!(seen, [FigureVerdict::Curved]);
    assert!(steps > 10, "{steps}");
    let track = out.track.unwrap();
    assert_eq!(track.status, TrackStatus::Complete);
    assert!(track.metrics.curved.unwrap().degrees > 90.0);

    let (mut assembler, mut wired, mut verdicts) = (TrackAssembler::new(), None, Vec::new());
    serve_request(
        &encode(&req),
        || 0.0,
        |bytes| match decode::<WorkerMsg>(&bytes).unwrap() {
            WorkerMsg::Done { report, .. } => verdicts.push(report.verdict),
            WorkerMsg::Crashed { message, .. } => panic!("{message}"),
            msg => wired = assembler.push(&msg).or(wired.take()),
        },
    );
    assert_eq!(verdicts, [FigureVerdict::Curved]);
    let wired: FoldTrack = wired.unwrap();
    assert_eq!(wired, track);
}

/// GARANTIZA que con un error de verdad en el dibujo no se pliega nada, y que se puede cancelar.
#[test]
fn con_un_error_de_verdad_no_hay_pista_y_se_cancela() {
    let mut doc = arc();
    doc.add_crease((3.0, 0.0), (3.0, 1.0), Mountain).unwrap().unwrap();
    doc.add_crease((3.0, 1.0), (4.0, 1.0), Valley).unwrap().unwrap();
    let out = run_job_and_track(&request(&doc), |_| {}, |_| {}, || true).unwrap();
    assert!(matches!(out.report.verdict, FigureVerdict::NotFlat { .. }));
    assert!(out.track.is_none());

    let figure_done = std::cell::Cell::new(false);
    let out = run_job_and_track(
        &request(&arc()),
        |_| figure_done.set(true),
        |_| {},
        || !figure_done.get(),
    );
    assert!(out.is_none());
}

/// GARANTIZA que un patrón curvo se pliega aunque sus curvas acaben en otros pliegues con ángulos
/// que no cierran en plano, como en un cuenco: no está hecho para quedar plano.
#[test]
fn las_curvas_que_acaban_en_otro_pliegue_tambien_pliegan() {
    let mut doc = EditorDocument::new(4.0, 8).unwrap();
    doc.add_crease((0.0, 1.0), (4.0, 1.0), Mountain).unwrap().unwrap();
    let at = |i: i32| {
        let y = f64::from(i) / 12.0;
        (2.0 + y * y, 1.0 + 3.0 * y)
    };
    for i in 0..12 {
        doc.add_crease(at(i), at(i + 1), Valley).unwrap().unwrap();
    }
    // un pliegue con un pico: las caras de los lados se curvan en cono
    doc.add_crease((2.0, 1.0), (1.0, 2.0), Mountain).unwrap().unwrap();
    doc.add_crease((1.0, 2.0), (1.0, 4.0), Mountain).unwrap().unwrap();
    let out = run_job_and_track(&request(&doc), |_| {}, |_| {}, || true).unwrap();
    assert_eq!(out.report.verdict, FigureVerdict::Curved);
    let track = out.track.unwrap();
    assert_eq!(track.status, TrackStatus::Complete);
    let curved = track.metrics.curved.unwrap();
    assert!(curved.degrees > 20.0 && curved.stretch < 0.02, "{curved:?}");
}
