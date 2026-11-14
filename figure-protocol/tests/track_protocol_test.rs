//! La pista de plegado por el protocolo: `TrackRequest` -> `serve_request` -> mensajes por
//! trozos -> `TrackAssembler`, y la cancelacion de `run_job_and_track`.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::fold_track::{FoldTrack, FoldTrackParams, StageMode, TrackLimit, TrackStatus};
use figure_protocol::{
    decode, encode, run_job_and_track, serve_request, FigureRequest, FigureVerdict, RunProgress,
    TrackAssembler, TrackOutcome, TrackRequest, WorkerMsg, PROTOCOL, TRACK_CHUNK_FLOATS,
};

fn miura() -> CreasePattern {
    generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap()
}

fn waterbomb3() -> CreasePattern {
    generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap()
}

fn crane() -> CreasePattern {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold"))
            .unwrap();
    formats::fold::from_fold(&text).unwrap().cp
}

fn request(cp: CreasePattern, job: u64) -> TrackRequest {
    TrackRequest {
        figure: FigureRequest { protocol: PROTOCOL, job, cp, work_cap: None, thickness: None },
        track: FoldTrackParams::default(),
    }
}

fn serve(bytes: &[u8]) -> Vec<WorkerMsg> {
    let mut out = Vec::new();
    let mut clock = 0.0;
    serve_request(
        bytes,
        || {
            clock += 100.0; // cada consulta avanza 100 ms: todos los progresos salen
            clock
        },
        |b| out.push(decode::<WorkerMsg>(&b).expect("mensaje legible")),
    );
    out
}

fn assemble(msgs: &[WorkerMsg]) -> Option<FoldTrack> {
    let mut a = TrackAssembler::new();
    msgs.iter().find_map(|m| a.push(m))
}

#[test]
fn la_peticion_de_pista_sale_en_orden_y_el_ensamblador_la_devuelve_bit_a_bit() {
    let req = request(miura(), 7);
    assert_eq!(decode::<TrackRequest>(&encode(&req)).unwrap(), req);
    let msgs = serve(&encode(&req));
    // orden: [Progress]*, Done(figura), [TrackProgress]*, TrackHeader, TrackChunk+, TrackDone
    let tag = |m: &WorkerMsg| match m {
        WorkerMsg::Progress { .. } => 0,
        WorkerMsg::Done { .. } => 1,
        WorkerMsg::TrackProgress { .. } => 2,
        WorkerMsg::TrackHeader { .. } => 3,
        WorkerMsg::TrackChunk { .. } => 4,
        WorkerMsg::TrackDone { .. } => 5,
        other => panic!("inesperado {other:?}"),
    };
    let tags: Vec<u8> = msgs.iter().map(tag).collect();
    assert!(tags.windows(2).all(|w| w[0] <= w[1]), "fuera de orden: {tags:?}");
    assert_eq!(tags.iter().filter(|&&t| t == 1).count(), 1, "un solo Done de la figura");
    assert_eq!(tags.iter().filter(|&&t| t == 3).count(), 1);
    assert_eq!(*tags.last().unwrap(), 5);
    assert!(tags.contains(&2), "debe haber avance de la pista");
    let WorkerMsg::Done { job, report } = msgs.iter().find(|m| tag(m) == 1).unwrap() else {
        unreachable!()
    };
    assert_eq!(*job, 7);
    assert!(matches!(report.verdict, FigureVerdict::Figure(_)));

    // lo mismo que sale de la funcion compartida, sin cable
    let out = run_job_and_track(&req, |_| {}, |_| {}, || true).unwrap();
    let direct = out.track.unwrap();
    let wired = assemble(&msgs).expect("pista completa");
    assert_eq!(wired, direct);
    assert_eq!(wired.status, TrackStatus::Complete);

    // y cada mensaje de pista viaja exacto
    for m in msgs.iter().filter(|m| tag(m) >= 3) {
        assert_eq!(&decode::<WorkerMsg>(&encode(m)).unwrap(), m);
    }
}

#[test]
fn una_pista_grande_sale_en_varios_trozos_acotados() {
    let msgs = serve(&encode(&request(waterbomb3(), 1)));
    let chunks: Vec<&WorkerMsg> =
        msgs.iter().filter(|m| matches!(m, WorkerMsg::TrackChunk { .. })).collect();
    assert!(chunks.len() >= 2, "{} trozos", chunks.len());
    let mut next = 0;
    for m in &chunks {
        let WorkerMsg::TrackChunk { chunk, .. } = m else { unreachable!() };
        assert_eq!(chunk.first as usize, next, "trozos contiguos");
        next += chunk.fold_t.len();
        assert!(chunk.positions.len() <= TRACK_CHUNK_FLOATS, "trozo de {}", chunk.positions.len());
        assert_eq!(chunk.fold_t.len(), chunk.arc.len());
        assert_eq!(chunk.pen_counts.len(), chunk.fold_t.len());
    }
    let track = assemble(&msgs).unwrap();
    assert_eq!(track.frame_count(), next);
    assert_eq!(track.status, TrackStatus::Complete);
    // el traspaso por fotograma sobrevive al cable
    assert!(track.metrics.pen_frames > 0);
    let counted = (0..track.frame_count()).filter(|&k| !track.penetrating(k).is_empty()).count();
    assert_eq!(counted as u32, track.metrics.pen_frames);
}

#[test]
fn la_grulla_sale_como_pista_no_disponible_sin_fotogramas() {
    // sin etapas: con ellas (por defecto) la grulla sale completa en minutos
    let mut req = request(crane(), 3);
    req.track.staged = StageMode::Off;
    let msgs = serve(&encode(&req));
    assert!(matches!(
        msgs.iter().find(|m| matches!(m, WorkerMsg::Done { .. })),
        Some(WorkerMsg::Done { report, .. }) if matches!(report.verdict, FigureVerdict::Figure(_))
    ));
    assert!(!msgs.iter().any(|m| matches!(m, WorkerMsg::TrackChunk { .. })));
    let track = assemble(&msgs).expect("el veredicto llega aunque no haya fotogramas");
    assert!(track.frames.is_empty());
    assert!(matches!(
        track.status,
        TrackStatus::Unavailable { reason: TrackLimit::TooExpensive { .. } }
    ));
}

#[test]
fn bytes_ilegibles_o_protocolo_distinto_son_crashed() {
    let good = encode(&request(miura(), 9));
    // (cortar justo los parametros de la pista deja una `FigureRequest` valida: ver el test siguiente)
    for cut in [0, 1, good.len() / 2, good.len() - 2] {
        let msgs = serve(&good[..cut]);
        assert!(matches!(msgs.as_slice(), [WorkerMsg::Crashed { job: None, .. }]), "corte {cut}");
    }
    let mut bad = request(miura(), 9);
    bad.figure.protocol = PROTOCOL + 1;
    let msgs = serve(&encode(&bad));
    assert!(matches!(msgs.as_slice(), [WorkerMsg::Crashed { job: Some(9), .. }]));
}

/// LIMITE DOCUMENTADO del cable: una `TrackRequest` es una `FigureRequest` mas sus parametros, asi que sin ellos se atiende como una peticion de figura sola (sin pista). postMessage entrega
/// el `Uint8Array` entero, asi que no hay truncado real; esto fija el comportamiento.
#[test]
fn una_peticion_de_pista_sin_sus_parametros_es_una_peticion_de_figura() {
    let good = encode(&request(miura(), 4));
    let params = encode(&FoldTrackParams::default()).len();
    let msgs = serve(&good[..good.len() - params]);
    assert!(msgs.iter().any(|m| matches!(m, WorkerMsg::Done { .. })));
    assert!(!msgs.iter().any(|m| matches!(m, WorkerMsg::TrackDone { .. })));
    // cortada a medias, ni una cosa ni la otra
    let msgs = serve(&good[..good.len() - 1]);
    assert!(matches!(msgs.as_slice(), [WorkerMsg::Crashed { job: None, .. }]));
}

/// La pista por etapas por el cable: los avisos `TrackStage` (1..n en el orden de calculo) salen
/// tras el `Done`, y las metricas con los hitos viajan en `TrackDone` y se reconstruyen igual.
#[test]
fn la_pista_por_etapas_avisa_de_cada_etapa_y_lleva_los_hitos() {
    let mut req = request(waterbomb3(), 6);
    req.track.staged = StageMode::Always;
    let msgs = serve(&encode(&req));
    let stages: Vec<(u32, u32)> = msgs
        .iter()
        .filter_map(|m| match m {
            WorkerMsg::TrackStage { job: 6, stage, stages } => Some((*stage, *stages)),
            _ => None,
        })
        .collect();
    assert!(!stages.is_empty(), "sin avisos de etapa");
    let n = stages[0].1;
    assert!(stages.iter().all(|s| s.1 == n && (1..=n).contains(&s.0)));
    assert!(stages.windows(2).all(|w| w[0].0 < w[1].0), "{stages:?}");
    let done = msgs.iter().position(|m| matches!(m, WorkerMsg::Done { .. })).unwrap();
    let first = msgs.iter().position(|m| matches!(m, WorkerMsg::TrackStage { .. })).unwrap();
    assert!(done < first);
    let track = assemble(&msgs).expect("pista");
    // cualquiera que sea el veredicto, las metricas llegan enteras
    let direct = msgs.iter().find_map(|m| match m {
        WorkerMsg::TrackDone { metrics, .. } => Some((**metrics).clone()),
        _ => None,
    });
    assert_eq!(Some(track.metrics.clone()), direct);
    assert!(track.metrics.stages > 0);
}

#[test]
fn el_ensamblador_ignora_lo_ajeno_y_descarta_un_hueco() {
    let msgs = serve(&encode(&request(waterbomb3(), 5)));
    // otro job: nada
    let mut a = TrackAssembler::new();
    for m in &msgs {
        if let WorkerMsg::TrackHeader { header, .. } = m {
            a.push(&WorkerMsg::TrackHeader { job: 99, header: header.clone() });
        }
        if let WorkerMsg::TrackChunk { chunk, .. } = m {
            assert!(a.push(&WorkerMsg::TrackChunk { job: 5, chunk: chunk.clone() }).is_none());
        }
        if matches!(m, WorkerMsg::TrackDone { .. }) {
            assert!(a.push(m).is_none(), "el job del cierre no es el de la cabecera");
        }
    }
    // un hueco: se salta el primer trozo
    let mut a = TrackAssembler::new();
    let mut skipped = false;
    let mut got = None;
    for m in &msgs {
        if matches!(m, WorkerMsg::TrackChunk { .. }) && !skipped {
            skipped = true;
            continue;
        }
        got = got.or(a.push(m));
    }
    assert!(got.is_none(), "una pista con hueco no se entrega");
}

#[test]
fn run_job_and_track_se_cancela_en_la_frontera_de_un_paso() {
    let req = request(waterbomb3(), 1);
    let mut asks = 0;
    let out = run_job_and_track(
        &req,
        |_| {},
        |_| {},
        || {
            asks += 1;
            asks < 30
        },
    );
    assert!(out.is_none());
    assert_eq!(asks, 30, "no pregunta mas despues de cancelar");
    // la figura ya estaba (en la fase de la pista), y el avance de la pista se informo
    let mut saw_track = false;
    let out = run_job_and_track(
        &request(miura(), 1),
        |_| {},
        |p| saw_track |= matches!(p, RunProgress::Track { .. }),
        || true,
    );
    assert!(saw_track);
    assert!(matches!(out, Some(TrackOutcome { track: Some(_), .. })));
}
