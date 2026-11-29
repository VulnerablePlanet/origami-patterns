//! `serve_request`: lo que hace el worker con cada mensaje, probado en nativo (W.4).
//!
//! El binario `figure-worker` solo pega esto a `onmessage`/`postMessage`; toda la logica (decodificar,
//! comprobar el protocolo, correr el job, ritmo del progreso, empaquetar `Done`/`Crashed`) vive
//! aqui y se prueba sin navegador.

use editor_core::generators;
use figure_protocol::{
    decode, encode, fingerprint, serve_request, FigureRequest, FigureVerdict, WorkerMsg, PROTOCOL,
};

fn request(job: u64, protocol: u32) -> FigureRequest {
    let cp = generators::waterbomb(5, 1.0).unwrap().to_crease_pattern().unwrap();
    FigureRequest { protocol, job, cp, work_cap: None, thickness: None }
}

fn serve(bytes: &[u8], mut clock: impl FnMut() -> f64) -> Vec<WorkerMsg> {
    let mut out = Vec::new();
    serve_request(bytes, &mut clock, |b| {
        out.push(decode::<WorkerMsg>(&b).expect("mensaje valido"))
    });
    out
}

#[test]
fn un_mensaje_valido_acaba_en_done_con_la_huella_dorada() {
    let msgs = serve(&encode(&request(9, PROTOCOL)), || 0.0);
    let Some(WorkerMsg::Done { job, report }) = msgs.last() else { panic!("{msgs:?}") };
    assert_eq!(*job, 9);
    assert_eq!(report.job, 9);
    let FigureVerdict::Figure(m) = &report.verdict else { panic!("{:?}", report.verdict) };
    assert_eq!(fingerprint(m), 0xd62da0bc3628f8de);
    assert_eq!(msgs.iter().filter(|m| matches!(m, WorkerMsg::Done { .. })).count(), 1);
}

#[test]
fn el_progreso_respeta_el_ritmo_del_reloj_y_nunca_cambia_el_resultado() {
    let bytes = encode(&request(1, PROTOCOL));
    // Reloj parado: ningun Progress (todos caen dentro de la misma ventana de 50 ms).
    let quieto = serve(&bytes, || 1000.0);
    assert!(quieto.iter().all(|m| !matches!(m, WorkerMsg::Progress { .. })), "{quieto:?}");
    // Reloj que avanza 60 ms por consulta: hay Progress, monotono, de este job.
    let mut t = 0.0;
    let rapido = serve(&bytes, || {
        t += 60.0;
        t
    });
    let mut last = (None, 0u64);
    let mut n = 0;
    for m in &rapido {
        if let WorkerMsg::Progress { job, phase, units } = m {
            assert_eq!(*job, 1);
            assert!(Some(*phase) >= last.0 && *units >= last.1, "no monotono: {rapido:?}");
            last = (Some(*phase), *units);
            n += 1;
        }
    }
    assert!(n >= 1, "con 60 ms por consulta debe haber progreso");
    // El ritmo no toca la logica: mismo Done.
    assert_eq!(quieto.last(), rapido.last());
}

#[test]
fn un_protocolo_distinto_es_crashed_con_el_job_y_sin_calcular() {
    let msgs = serve(&encode(&request(4, PROTOCOL + 1)), || 0.0);
    assert_eq!(msgs.len(), 1);
    let WorkerMsg::Crashed { job, message } = &msgs[0] else { panic!("{msgs:?}") };
    assert_eq!(*job, Some(4));
    assert!(message.contains("protocolo"), "{message}");
}

#[test]
fn bytes_ilegibles_son_crashed_sin_job_y_nunca_panico() {
    for bytes in [vec![], vec![0xff; 7], encode(&request(1, PROTOCOL))[..10].to_vec()] {
        let msgs = serve(&bytes, || 0.0);
        assert_eq!(msgs.len(), 1, "{msgs:?}");
        assert!(matches!(&msgs[0], WorkerMsg::Crashed { job: None, .. }), "{msgs:?}");
    }
}
