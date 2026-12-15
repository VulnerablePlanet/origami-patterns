//! Medición `#[ignore]` del coste de CONSTRUIR el 3D (lo que `compute_build` del cliente hace
//! en una sola ejecución ininterrumpible) sobre un patrón complejo.
//!
//! Vive en `figure-protocol` y no en `engine` porque necesita `formats` (importar FOLD) y
//! `formats` no es dependencia de desarrollo de `engine`.
//!
//! Uso: `ORIGAMI_BENCH_FILE=<ruta.fold> cargo test -p figure-protocol --profile ci
//! --test build_cost_bench_test -- --ignored --nocapture`. La ruta sale del entorno: ningún
//! patrón ajeno vive en el repo. `ORIGAMI_BENCH_ONLY_STEPS=1` salta la resolución y la validación
//! (minutos con Hu Tao) y monta la sesión con la pista `SolveFailed`, que es lo que ya midieron
//! para los patrones donde el rígido no resuelve: sirve para medir solo el coste de los PASOS. Cada fase imprime SU línea al acabar, así que si el proceso
//! se mata por tiempo quedan las fases ya medidas.

use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
use engine::physics::{Material, PhysicsParams, PhysicsSession, RigidHint};
use engine::validate::{validate_and_solve, ValidationConfig};
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

#[test]
#[ignore = "medición: lee un FOLD de ORIGAMI_BENCH_FILE"]
fn coste_de_construir_el_3d() {
    let Some(path) = std::env::var_os("ORIGAMI_BENCH_FILE") else {
        eprintln!("OMITIDO: falta ORIGAMI_BENCH_FILE");
        return;
    };
    let text = std::fs::read_to_string(&path).expect("FOLD legible");
    let t = Instant::now();
    let mut cp = formats::fold::from_fold(&text).expect("FOLD válido").cp;
    // El editor construye con los objetivos de `planar` (montaña −0,99·π, valle +0,99·π); un
    // FOLD importado trae otros, y entonces la pista `SolveFailed` no se aplica y la sesión
    // repite `bar_hinge_solve`. Se normalizan para medir lo MISMO que `compute_build`.
    for c in cp.creases.iter_mut() {
        match c.assignment {
            engine::cp::CreaseAssignment::Mountain => {
                c.target_fold_angle = -0.99 * std::f64::consts::PI
            }
            engine::cp::CreaseAssignment::Valley => {
                c.target_fold_angle = 0.99 * std::f64::consts::PI
            }
            _ => {}
        }
    }
    let interior = cp.interior_vertices().count();
    eprintln!(
        "BENCH {:?}: creases={} vertices={} interiores={} caras={} (import {:.1} ms)",
        std::path::Path::new(&path).file_name().unwrap(),
        cp.creases.len(),
        cp.vertices.len(),
        interior,
        cp.faces.len(),
        ms(t)
    );

    let only_steps = std::env::var_os("ORIGAMI_BENCH_ONLY_STEPS").is_some();
    // 1. bar_hinge_solve SOLO (SVD del Gram + Newton): es la parte cara de la validación.
    // `ORIGAMI_BENCH_SKIP_SOLVE`: no repetir la resolución aparte (en un patrón enorme dura
    // minutos y `validate_and_solve` ya la incluye); el reparto sale de una medición previa.
    let (solve_ms, solved_note) =
        if only_steps || std::env::var_os("ORIGAMI_BENCH_SKIP_SOLVE").is_some() {
            (0.0, "omitida".to_string())
        } else {
            let t = Instant::now();
            let solved = bar_hinge_solve(&cp, &BarHingeConfig::default());
            let solve_ms = ms(t);
            let note = match &solved {
                Ok(t) => format!("Ok dof={} frames={}", t.dof, t.frames.len()),
                Err(e) => format!("Err {e:?}"),
            };
            (solve_ms, note)
        };
    eprintln!("BENCH fase bar_hinge_solve (SVD+Newton): {solve_ms:.1} ms -> {solved_note}");

    // 2. validación completa (Kawasaki, Maekawa, local, bar_hinge, Möller si hay trayectoria).
    let (val_ms, hint) = if only_steps {
        (0.0, RigidHint::SolveFailed)
    } else {
        let t = Instant::now();
        let v = validate_and_solve(&cp, &ValidationConfig::default());
        let val_ms = ms(t);
        eprintln!(
            "BENCH fase validate_and_solve total: {val_ms:.1} ms; resto sin bar_hinge (Kawasaki+Maekawa+local+Möller): {:.1} ms (Möller corre solo con dof=1: rigid_dof={:?}, valida={})",
            val_ms - solve_ms,
            v.report.rigid_dof,
            v.report.is_valid
        );
        let hint = match &v.rigid {
            Some(Err(_)) => RigidHint::SolveFailed,
            _ => RigidHint::Unknown,
        };
        (val_ms, hint)
    };

    // 3. montaje de la sesión de física (con la pista del rígido, como compute_build).
    let t = Instant::now();
    let session = PhysicsSession::folded_from_pattern_with(
        &cp,
        &PhysicsParams::default(),
        Material::default(),
        hint,
    );
    let sess_ms = ms(t);
    let Ok(mut session) = session else {
        eprintln!("BENCH fase sesion: {sess_ms:.1} ms -> ERROR");
        return;
    };
    eprintln!(
        "BENCH fase sesion folded_from_pattern_with({hint:?}): {sess_ms:.1} ms (trayectoria lista: {})",
        session.trajectory_is_ready()
    );

    // 4. una muestra y 5. el recorrido entero (si no vino ya del solver rígido).
    if session.trajectory_is_ready() {
        eprintln!("BENCH trayectoria rígida: nada que simular");
        return;
    }
    // Cada paso se mide POR SEPARADO: un paso es UNA integración y lo que importa es si cabe en
    // el presupuesto de un fotograma (12 ms), no el total.
    let mut pasos: Vec<f64> = Vec::new();
    let t = Instant::now();
    while session.is_building_trajectory() {
        let p = Instant::now();
        let _ = session.step();
        pasos.push(ms(p));
    }
    let rest_ms = ms(t);
    let one_ms = pasos.first().copied().unwrap_or(0.0);
    let mut orden = pasos.clone();
    orden.sort_by(|a, b| a.total_cmp(b));
    let q = |f: f64| orden[((orden.len() - 1) as f64 * f).round() as usize];
    eprintln!(
        "BENCH fase un PASO (step): n={} media={:.2} ms mediana={:.2} p95={:.2} máx={:.2} (1.º {:.2})",
        pasos.len(),
        pasos.iter().sum::<f64>() / pasos.len().max(1) as f64,
        q(0.5),
        q(0.95),
        q(1.0),
        one_ms
    );
    eprintln!(
        "BENCH fase recorrido entero: {rest_ms:.1} ms en {} pasos de una integración",
        pasos.len()
    );
    eprintln!("BENCH TOTAL validación+sesión+recorrido: {:.1} ms", val_ms + sess_ms + rest_ms);
}

/// Vuelca a texto EXACTO (los `f64` como bits en hexadecimal) el corpus con que
/// `engine/src/bar_hinge_cost_bench.rs` reparte el coste del solver rígido: los patrones de los
/// generadores y los FOLD que diga el entorno.
///
/// El banco vive en `engine` porque necesita funciones privadas de `bar_hinge`, y `engine` no
/// puede importar FOLD ni usar los generadores (dependen de él). El JSON no sirve de puente: sin
/// `float_roundtrip` no devuelve los mismos bits.
///
/// `ORIGAMI_BENCH_DUMP=<carpeta fuera del repo>` y, opcional, `ORIGAMI_BENCH_FILES=<a.fold;b.fold>`.
#[test]
#[ignore = "medición: escribe el corpus en ORIGAMI_BENCH_DUMP"]
fn vuelca_el_corpus_del_rigido() {
    use editor_core::generators as gen;
    use engine::cp::{CreaseAssignment, CreasePattern};
    use std::fmt::Write;
    let Some(dir) = std::env::var_os("ORIGAMI_BENCH_DUMP").map(std::path::PathBuf::from) else {
        eprintln!("OMITIDO: falta ORIGAMI_BENCH_DUMP");
        return;
    };
    std::fs::create_dir_all(&dir).expect("carpeta de volcado");
    let mut corpus: Vec<(String, CreasePattern)> = Vec::new();
    let mut add = |n: String, d: Result<editor_core::document::EditorDocument, _>| {
        let cp =
            d.ok().and_then(|d: editor_core::document::EditorDocument| d.to_crease_pattern().ok());
        match cp {
            Some(cp) => corpus.push((n, cp)),
            None => eprintln!("sin patrón: {n}"),
        }
    };
    for cols in 2..=4 {
        for rows in 2..=4 {
            for beta in [0.5, 0.7, 1.2] {
                add(
                    format!("gen_miura_{cols}x{rows}_b{beta}"),
                    gen::miura(cols, rows, beta, 0.5, 0.3),
                );
            }
        }
    }
    for n in 1..=6 {
        add(format!("gen_waterbomb_{n}"), gen::waterbomb(n, 1.0 / n as f64));
    }
    for n in [3, 8, 30] {
        add(format!("gen_acordeon_{n}"), gen::accordion(n, 2, 8, 0.1));
    }
    for n in 3..=8 {
        add(format!("gen_estrella_{n}"), gen::tree_star(n, 0.4));
    }
    for (c, r) in
        [(2, 2), (4, 2), (3, 3), (4, 4), (6, 6), (8, 8), (12, 12), (16, 16), (14, 14), (20, 20)]
    {
        corpus.push((format!("libro_miura_{c}x{r}"), miura_de_libro(c, r)));
    }
    let files = std::env::var("ORIGAMI_BENCH_FILES").unwrap_or_default();
    for f in files.split(';').filter(|f| !f.is_empty()) {
        let text = std::fs::read_to_string(f).expect("FOLD legible");
        let mut cp = match formats::fold::from_fold(&text) {
            Ok(i) => i.cp,
            Err(e) => {
                eprintln!("no importa: {f}: {e:?}");
                continue;
            }
        };
        for c in cp.creases.iter_mut() {
            match c.assignment {
                CreaseAssignment::Mountain => c.target_fold_angle = -0.99 * std::f64::consts::PI,
                CreaseAssignment::Valley => c.target_fold_angle = 0.99 * std::f64::consts::PI,
                _ => {}
            }
        }
        let n = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().to_string();
        corpus.push((format!("fold_{n}"), cp));
    }
    for (n, cp) in &corpus {
        let mut s = String::new();
        for v in &cp.vertices {
            let (x, y) = (v.position.x.to_bits(), v.position.y.to_bits());
            writeln!(s, "v {x:x} {y:x} {}", v.is_boundary as u8).unwrap();
        }
        for c in &cp.creases {
            let t = c.target_fold_angle.to_bits();
            writeln!(s, "c {} {} {:?} {t:x}", c.v0, c.v1, c.assignment).unwrap();
        }
        for f in &cp.faces {
            let v: Vec<String> = f.vertices.iter().map(|v| v.to_string()).collect();
            writeln!(s, "f {}", v.join(" ")).unwrap();
        }
        std::fs::write(dir.join(format!("{n}.cp")), s).expect("volcado");
    }
    eprintln!("volcados {} patrones en {}", corpus.len(), dir.display());
}

/// Miura-ori de LIBRO de cualquier tamaño (los del generador acaban en 4×4): filas rectas,
/// columnas en zigzag. Son los patrones GRANDES que sí pliegan con un grado de libertad. Misma
/// construcción que `editor-core/tests/fold_distortion_test.rs`.
fn miura_de_libro(cols: usize, rows: usize) -> engine::cp::CreasePattern {
    use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
    let objetivo = 0.99 * std::f64::consts::PI;
    let idx = |i: usize, j: usize| i * (cols + 1) + j;
    let vertices = (0..=rows)
        .flat_map(|i| {
            (0..=cols).map(move |j| Vertex {
                position: nalgebra::Point2::new(j as f64 + (i % 2) as f64 * 0.35, i as f64 * 0.8),
                is_boundary: i == 0 || j == 0 || i == rows || j == cols,
            })
        })
        .collect();
    let arista = |v0, v1, assignment| {
        let target_fold_angle = match assignment {
            CreaseAssignment::Mountain => -objetivo,
            CreaseAssignment::Valley => objetivo,
            _ => 0.0,
        };
        Crease { v0, v1, assignment, target_fold_angle }
    };
    let mut creases = Vec::new();
    for i in 0..=rows {
        for j in 0..cols {
            let borde = i == 0 || i == rows;
            let a = if borde { CreaseAssignment::Border } else { CreaseAssignment::Mountain };
            creases.push(arista(idx(i, j), idx(i, j + 1), a));
        }
    }
    for i in 0..rows {
        for j in 0..=cols {
            let a = match (j == 0 || j == cols, i % 2) {
                (true, _) => CreaseAssignment::Border,
                (_, 0) => CreaseAssignment::Mountain,
                _ => CreaseAssignment::Valley,
            };
            creases.push(arista(idx(i, j), idx(i + 1, j), a));
        }
    }
    let faces = (0..rows)
        .flat_map(|i| {
            (0..cols).map(move |j| Face {
                vertices: vec![idx(i, j), idx(i, j + 1), idx(i + 1, j + 1), idx(i + 1, j)],
            })
        })
        .collect();
    CreasePattern { vertices, creases, faces }
}

/// Retraso REAL de «Cancelar» en el escritorio: `run_build` entero (validación, solver,
/// continuación, sesión) en un hilo, con la bandera que pone `BuildTask::cancel` levantada desde
/// OTRO hilo a los `ORIGAMI_BENCH_CANCEL_MS` (lista separada por comas). Mide desde que se levanta
/// la bandera hasta que `run_build` devuelve, y el mayor intervalo entre dos consultas de
/// `keep_going` en una pasada sin cancelar (incluidos el arranque y la cola).
///
/// `ORIGAMI_BENCH_FILE=<ruta.fold>` o `ORIGAMI_BENCH_MIURA=16` (Miura de libro 16×16).
#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_FILE u ORIGAMI_BENCH_MIURA"]
fn retraso_de_cancelar_run_build() {
    use figure_protocol::{run_build, BuildKind};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    let cp = if let Some(n) = std::env::var("ORIGAMI_BENCH_MIURA").ok().and_then(|s| s.parse().ok())
    {
        miura_de_libro(n, n)
    } else if let Some(path) = std::env::var_os("ORIGAMI_BENCH_FILE") {
        let text = std::fs::read_to_string(&path).expect("FOLD legible");
        let mut cp = formats::fold::from_fold(&text).expect("FOLD válido").cp;
        for c in cp.creases.iter_mut() {
            match c.assignment {
                engine::cp::CreaseAssignment::Mountain => {
                    c.target_fold_angle = -0.99 * std::f64::consts::PI
                }
                engine::cp::CreaseAssignment::Valley => {
                    c.target_fold_angle = 0.99 * std::f64::consts::PI
                }
                _ => {}
            }
        }
        cp
    } else {
        eprintln!("OMITIDO: falta ORIGAMI_BENCH_FILE u ORIGAMI_BENCH_MIURA");
        return;
    };
    // 1. Sin cancelar: mayor intervalo entre consultas (el primero cuenta desde el arranque).
    let last = Mutex::new(Instant::now());
    let worst = Mutex::new((0.0_f64, 0usize));
    let polls = Mutex::new(0usize);
    let t = Instant::now();
    let out = run_build(cp.clone(), BuildKind::Rigid, &|| {
        let now = Instant::now();
        let mut l = last.lock().unwrap();
        let gap = (now - *l).as_secs_f64() * 1e3;
        let mut n = polls.lock().unwrap();
        let mut w = worst.lock().unwrap();
        if gap > w.0 {
            *w = (gap, *n);
        }
        if gap > 200.0 {
            eprintln!("HUECO {gap:.0} ms antes de la consulta {n}");
        }
        *n += 1;
        *l = now;
        true
    });
    let tail = last.lock().unwrap().elapsed().as_secs_f64() * 1e3;
    let (gap, at) = *worst.lock().unwrap();
    eprintln!(
        "CANCEL sin cancelar: total {:.0} ms, {} consultas, mayor intervalo {gap:.1} ms (consulta {at}), cola {tail:.1} ms, {}",
        ms(t),
        polls.lock().unwrap(),
        match &out {
            Some(figure_protocol::BuildOutcome::Ready { .. }) => "Ready",
            Some(figure_protocol::BuildOutcome::Physics { .. }) => "Physics",
            Some(figure_protocol::BuildOutcome::Invalid { .. }) => "Invalid",
            Some(figure_protocol::BuildOutcome::Failed(_)) => "Failed",
            None => "None",
        }
    );
    // 2. Cancelando a los N ms desde otro hilo.
    let total = t.elapsed();
    let at_list = std::env::var("ORIGAMI_BENCH_CANCEL_MS").unwrap_or_else(|_| {
        let f = total.as_millis() as u64;
        format!("{},{},{},{}", f / 10, f / 3, f / 2, f * 9 / 10)
    });
    for at in at_list.split(',').filter_map(|s| s.trim().parse::<u64>().ok()) {
        let flag = Arc::new(AtomicBool::new(false));
        let raised = Arc::new(Mutex::new(None::<Instant>));
        let (f2, r2) = (Arc::clone(&flag), Arc::clone(&raised));
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(at));
            *r2.lock().unwrap() = Some(Instant::now());
            f2.store(true, Ordering::Relaxed);
        });
        let cp = cp.clone();
        let t = Instant::now();
        let out = run_build(cp, BuildKind::Rigid, &|| !flag.load(Ordering::Relaxed));
        let end = Instant::now();
        canceller.join().unwrap();
        let lag =
            raised.lock().unwrap().map(|r| (end.saturating_duration_since(r)).as_secs_f64() * 1e3);
        eprintln!(
            "CANCEL a los {at} ms: devuelve a los {:.0} ms, retraso {}, resultado {}",
            (end - t).as_secs_f64() * 1e3,
            lag.map_or("(acabó antes)".to_string(), |l| format!("{l:.1} ms")),
            if out.is_some() { "Some" } else { "None" }
        );
    }
}

/// Retraso de «Cancelar» del PLEGADO COMPLETO en el escritorio (figura y pista, el bucle que corre
/// `final_figure::backend` en el pool): el mayor intervalo entre dos consultas de `keep_going`, con
/// la fase en curso, sobre el FOLD de `ORIGAMI_BENCH_FILE`.
#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_FILE"]
fn intervalo_de_cancelar_el_plegado_completo() {
    use figure_protocol::{run_job_and_track_staged, FigureRequest, RunProgress, TrackRequest};
    use std::cell::{Cell, RefCell};
    let Some(path) = std::env::var_os("ORIGAMI_BENCH_FILE") else {
        eprintln!("OMITIDO: falta ORIGAMI_BENCH_FILE");
        return;
    };
    let text = std::fs::read_to_string(&path).expect("FOLD legible");
    let cp = formats::fold::from_fold(&text).expect("FOLD válido").cp;
    let req = TrackRequest {
        figure: FigureRequest {
            protocol: figure_protocol::PROTOCOL,
            job: 1,
            cp,
            work_cap: None,
            thickness: None,
        },
        track: engine::fold_track::FoldTrackParams::default(),
    };
    let last = Cell::new(Instant::now());
    let phase = RefCell::new(String::from("arranque"));
    let worst = RefCell::new((0.0_f64, String::new()));
    let polls = Cell::new(0usize);
    let t = Instant::now();
    let out = run_job_and_track_staged(
        &req,
        |_| {},
        |p| {
            *phase.borrow_mut() = match p {
                RunProgress::Figure { phase, .. } => format!("figura {phase:?}"),
                RunProgress::Track { phase, .. } => format!("pista {phase:?}"),
            }
        },
        |_, _| {},
        || {
            let now = Instant::now();
            let gap = (now - last.get()).as_secs_f64() * 1e3;
            if gap > worst.borrow().0 {
                *worst.borrow_mut() = (gap, phase.borrow().clone());
            }
            if gap > 200.0 {
                eprintln!("HUECO {gap:.0} ms tras «{}»", phase.borrow());
            }
            polls.set(polls.get() + 1);
            last.set(now);
            true
        },
    );
    let (gap, at) = worst.borrow().clone();
    eprintln!(
        "PLEGADO {:?}: total {:.0} ms, {} consultas, mayor intervalo {gap:.1} ms (tras «{at}»), cola {:.1} ms, pista {}",
        std::path::Path::new(&path).file_name().unwrap(),
        ms(t),
        polls.get(),
        last.get().elapsed().as_secs_f64() * 1e3,
        out.as_ref().is_some_and(|o| o.track.is_some())
    );
}
