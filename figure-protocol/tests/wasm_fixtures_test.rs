//! Fixtures para verificar el Web Worker en un NAVEGADOR (cambio `estado-plano-con-capas`, W.7).
//!
//! El CI no tiene navegador, asi que la verificacion wasm es LOCAL: la pagina
//! `figure-worker/verify/verify.html` manda al worker real (`figure-worker.wasm`, el que sale de
//! `trunk build`) las peticiones postcard que genera este test y compara, BYTE A BYTE, el `Done`
//! que devuelve con el `Done` que produjo `serve_request` en NATIVO. Igualdad de bytes implica
//! igualdad de huella dorada (y de todo lo demas del informe), sin que la pagina tenga que
//! decodificar postcard ni duplicar el protocolo en JavaScript.
//!
//! Es `#[ignore]` porque escribe ficheros y mide tiempos. Genera, en `WORKER_FIXTURES_OUT`:
//!
//! * `<nombre>.req.bin`  = `encode(FigureRequest { job: 1, .. })`;
//! * `<nombre>.done.bin` = el ULTIMO mensaje que `serve_request` publica (el `Done`, o el
//!   `Crashed`), ya codificado; el progreso no se compara (depende del reloj);
//! * `ready.bin`         = `encode(WorkerMsg::Ready { protocol: PROTOCOL })`, el primer mensaje del worker;
//! * `manifest.json`     = por patron: veredicto, huella dorada (si hay figura) y tiempos
//!   nativos en ms (primera ejecucion y mediana de las siguientes, ambos con el MISMO
//!   `serve_request` que corre el worker).
//!
//! Los patrones del corpus del usuario salen de `ORIGAMI_FOLD_DIR` y se saltan si no estan.
//!
//! ```text
//! WORKER_FIXTURES_OUT=<dir> CARGO_PROFILE_TEST_DEBUG=0 \
//!   cargo test -p figure-protocol --profile ci -j 2 --test wasm_fixtures_test -- --ignored --nocapture
//! ```

use editor_core::generators;
use engine::cp::CreasePattern;
use figure_protocol::{
    decode, encode, fingerprint, serve_request, FigureRequest, FigureVerdict, WorkerMsg, PROTOCOL,
};
use std::path::PathBuf;
use std::time::Instant;

/// Ejecuciones medidas tras la primera (la mediana es la cifra «estacionaria»).
const REPEATS: usize = 7;

fn generated() -> Vec<(String, CreasePattern)> {
    let cp = |doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>| {
        doc.expect("generador").to_crease_pattern().expect("planariza")
    };
    vec![
        ("acordeon".into(), cp(generators::accordion(4, 2, 3, 1.0))),
        ("miura_4x4".into(), cp(generators::miura(4, 4, 0.9, 0.6, 0.5))),
        ("tree_star_5".into(), cp(generators::tree_star(5, 1.0))),
        ("waterbomb_3".into(), cp(generators::waterbomb(3, 1.0))),
        ("waterbomb_5".into(), cp(generators::waterbomb(5, 1.0))),
    ]
}

fn corpus() -> Vec<(String, CreasePattern)> {
    let dir = std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("ORIGAMI_FOLD_DIR-sin-definir"));
    let mut out = Vec::new();
    for name in ["bookman", "genericman16", "hutao", "dragon_drop_cp"] {
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.fold"))) else {
            eprintln!("SALTADO: no existe {name}.fold en {}", dir.display());
            continue;
        };
        let cp = formats::fold::from_fold(&text).unwrap_or_else(|e| panic!("{name}: {e:?}")).cp;
        out.push((name.to_string(), cp));
    }
    out
}

/// Atiende la peticion como lo hace el worker y devuelve el ULTIMO mensaje publicado.
fn serve_last(req_bytes: &[u8]) -> (Vec<u8>, f64) {
    let t0 = Instant::now();
    let mut last = Vec::new();
    serve_request(req_bytes, || t0.elapsed().as_secs_f64() * 1000.0, |out| last = out);
    (last, t0.elapsed().as_secs_f64() * 1000.0)
}

#[test]
#[ignore = "escribe fixtures y mide tiempos: WORKER_FIXTURES_OUT"]
fn genera_las_fixtures_del_worker_y_los_tiempos_nativos() {
    let Some(out) = std::env::var_os("WORKER_FIXTURES_OUT").map(PathBuf::from) else {
        eprintln!("SALTADO: falta WORKER_FIXTURES_OUT");
        return;
    };
    std::fs::create_dir_all(&out).expect("crear el directorio de salida");

    std::fs::write(out.join("ready.bin"), encode(&WorkerMsg::Ready { protocol: PROTOCOL }))
        .unwrap();

    let mut rows = Vec::new();
    for (name, cp) in generated().into_iter().chain(corpus()) {
        let req = FigureRequest { protocol: PROTOCOL, job: 1, cp, work_cap: None, thickness: None };
        let req_bytes = encode(&req);

        let (done, first_ms) = serve_last(&req_bytes);
        let mut samples: Vec<f64> = (0..REPEATS).map(|_| serve_last(&req_bytes).1).collect();
        samples.sort_by(f64::total_cmp);
        let steady_ms = samples[REPEATS / 2];

        let msg: WorkerMsg = decode(&done).expect("el ultimo mensaje se decodifica");
        let (verdict, golden) = match &msg {
            WorkerMsg::Done { report, .. } => match &report.verdict {
                FigureVerdict::Figure(mesh) => ("Figure", format!("0x{:016x}", fingerprint(mesh))),
                FigureVerdict::Curved => ("Curved", String::new()),
                FigureVerdict::NotFlat { .. } => ("NotFlat", String::new()),
                FigureVerdict::Unsatisfiable { .. } => ("Unsatisfiable", String::new()),
                FigureVerdict::TooHard { .. } => ("TooHard", String::new()),
                FigureVerdict::Pinch { .. } => ("Pinch", String::new()),
                FigureVerdict::Failed { .. } => ("Failed", String::new()),
            },
            other => panic!("{name}: se esperaba Done, salio {other:?}"),
        };
        eprintln!(
            "{name}: {verdict} {golden} | nativo primera {first_ms:.1} ms, mediana {steady_ms:.1} ms | peticion {} B, Done {} B",
            req_bytes.len(),
            done.len()
        );
        std::fs::write(out.join(format!("{name}.req.bin")), &req_bytes).unwrap();
        std::fs::write(out.join(format!("{name}.done.bin")), &done).unwrap();
        rows.push(format!(
            "  {{\"name\":\"{name}\",\"verdict\":\"{verdict}\",\"golden\":\"{golden}\",\"native_first_ms\":{first_ms:.3},\"native_steady_ms\":{steady_ms:.3}}}"
        ));
    }
    std::fs::write(out.join("manifest.json"), format!("[\n{}\n]\n", rows.join(",\n"))).unwrap();
}
