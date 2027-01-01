//! Mide, fase a fase, cuanto tarda un patron en llegar a la figura final y a su animacion 3D.
//!
//! `cargo run --release -p figure-protocol --example medir_3d -- <archivo | pliegues:CxF> [opciones]`
//!
//! * `<archivo>`: cualquier formato importable (`.fold`, `.cp`, `.svg`, `.png`, `.pdf`).
//! * `pliegues:46x12`: malla de 46 pliegues verticales cruzados por 12 horizontales, la base de
//!   una banda de escamas. Sirve para ver como crece el coste con el tamano.
//! * `--importar`: solo lee el archivo y dice como ha entrado; `--svg=RUTA` lo dibuja tal cual.
//! * `--pista`: calcula tambien la animacion.
//! * `--tope=SEGUNDOS`: corta la medicion (60 por defecto) y dice en que fase estaba.

use editor_core::import::{document_from_crease_pattern_with, ImportOptions, PaperFallback};
use engine::cp::CreasePattern;
use engine::curved_fold::curved_track;
use engine::flat_figure::{FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus};
use engine::fold_track::{default_threads, quick_track, FoldTrackJob, FoldTrackParams, TrackStep};
use engine::planar::{planarize_with_border, Segment};
use figure_protocol::{run_job, FigureRequest, FigureVerdict, PROTOCOL};
use formats::registry::{ImportOutcome, Scope, REGISTRY};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(source) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("falta el archivo o `pliegues:CxF`");
        std::process::exit(2);
    };
    let limit = args
        .iter()
        .find_map(|a| a.strip_prefix("--tope=")?.parse().ok())
        .map_or(Duration::from_secs(60), Duration::from_secs);
    let start = Instant::now();
    let svg = args.iter().find_map(|a| a.strip_prefix("--svg="));
    let cp = load(source, svg);
    println!(
        "{source}: {} pliegues, {} vertices, {} caras (importar {:.2?})",
        cp.creases.len(),
        cp.vertices.len(),
        cp.faces.len(),
        start.elapsed()
    );

    if args.iter().any(|a| a == "--importar") {
        let count = |k| cp.creases.iter().filter(|c| c.assignment == k).count();
        use engine::cp::CreaseAssignment::{Border, Flat, Mountain, Valley};
        println!(
            "  {} montes, {} valles, {} de borde, {} sin plegar",
            count(Mountain),
            count(Valley),
            count(Border),
            count(Flat)
        );
        return;
    }

    let start = Instant::now();
    let mut lap = Instant::now();
    let mut job = FinalFigureJob::new(&cp, FinalFigureParams::default());
    println!("  diagnostico plano: {:.2?}", lap.elapsed());
    lap = Instant::now();
    let mut phase = job.phase();
    while let FinalStatus::Running { .. } = job.step(64) {
        if job.phase() != phase {
            println!("  {phase:?}: {:.2?}", lap.elapsed());
            (phase, lap) = (job.phase(), Instant::now());
        }
        if start.elapsed() > limit {
            println!("  CORTADO en {phase:?} tras {:.2?}", start.elapsed());
            return;
        }
    }
    println!("  {phase:?}: {:.2?}", lap.elapsed());
    println!("FIGURA: {:.2?}", start.elapsed());
    let convex = job.convex_input().cloned();
    let (figure, convex) = match (job.into_outcome(), convex) {
        (Some(FinalFigureOutcome::Figure(f)), Some(c)) => (f, c),
        (other, _) => {
            let text = format!("{other:?}");
            println!("SIN FIGURA: {}", text.chars().take(300).collect::<String>());
            culprits(&cp);
            return;
        }
    };
    println!("  {:?}", figure.layers);
    println!("  capas en z: {:?}", figure.figure.stats);
    if args.iter().any(|a| a == "--rapida") {
        let start = Instant::now();
        let t = quick_track(&convex, &figure, default_threads(), &|| true).expect("sin cancelar");
        println!("PISTA RAPIDA: {:.2?}", start.elapsed());
        println!("  {:?}\n  {:?}", t.status, t.metrics);
    }
    if !args.iter().any(|a| a == "--pista") {
        return;
    }

    let start = Instant::now();
    let mut lap = Instant::now();
    let mut track = FoldTrackJob::with_layers(&convex, &figure, FoldTrackParams::default());
    let mut phase = track.phase();
    while let TrackStep::Running { units_done, fold_t, .. } = track.step(64) {
        if track.phase() != phase {
            println!("  {phase:?}: {:.2?}", lap.elapsed());
            (phase, lap) = (track.phase(), Instant::now());
        }
        if start.elapsed() > limit {
            println!(
                "  CORTADO en {phase:?} (etapa {:?}, {units_done} unidades, t={fold_t:.3}) tras {:.2?}",
                track.stage_progress(),
                start.elapsed()
            );
            return;
        }
    }
    println!("  {phase:?}: {:.2?}", lap.elapsed());
    println!("PISTA: {:.2?}", start.elapsed());
    if let Some(t) = track.outcome() {
        println!("  {:?}\n  {:?}", t.status, t.metrics);
    }
}

/// Donde esta el problema, en coordenadas del papel.
fn culprits(cp: &CreasePattern) {
    let cp = cp.clone();
    let req = FigureRequest { protocol: PROTOCOL, job: 0, cp, work_cap: None, thickness: None };
    let report = run_job(&req, |_, _| {}, || true).expect("sin cancelar");
    let forced = std::env::args().any(|a| a == "--curvo");
    if let FigureVerdict::NotFlat { culprits } = &report.verdict {
        let mut causes = std::collections::BTreeMap::new();
        for c in culprits {
            *causes.entry(format!("{:?}", c.cause)).or_insert(0) += 1;
        }
        println!("CAUSAS: {causes:?}");
    }
    if forced || report.verdict == FigureVerdict::Curved {
        let start = Instant::now();
        let t = curved_track(&req.cp, &|| true, |_| {}).expect("sin cancelar");
        println!("PLEGADO CURVO: {:.2?}", start.elapsed());
        println!("  {:?}\n  {:?}", t.status, t.metrics);
        return;
    }
    if let FigureVerdict::NotFlat { culprits }
    | FigureVerdict::Unsatisfiable { culprits, .. }
    | FigureVerdict::Pinch { culprits } = report.verdict
    {
        println!("CULPABLES: {}", culprits.len());
        for c in culprits.iter().take(12) {
            println!("  {:?} {:?}", c.cause, c.geom);
        }
    }
}

fn load(source: &str, svg: Option<&str>) -> CreasePattern {
    if let Some((cols, rows)) = source.strip_prefix("pliegues:").and_then(|s| s.split_once('x')) {
        let (cols, rows) = (cols.parse().expect("columnas"), rows.parse().expect("filas"));
        return crossed_pleats(cols, rows);
    }
    let bytes = std::fs::read(source).expect("archivo legible");
    match REGISTRY.import(&bytes, Some(source), Scope::Pattern) {
        Ok(ImportOutcome::Pattern(p)) => {
            for w in &p.warnings {
                println!("  aviso: {w}");
            }
            // como la aplicacion: el documento vuelve a cruzar los trazos y a sacar las caras
            let options = ImportOptions {
                grid_divisions: 1,
                paper_fallback: PaperFallback::BoundingBox,
                roles: p.roles.as_deref(),
            };
            let imported = document_from_crease_pattern_with(&p.cp, &options).expect("documento");
            if let Some(path) = svg {
                std::fs::write(path, formats::svg::to_svg(&imported.document)).expect("se escribe");
            }
            imported.document.to_crease_pattern().expect("patron plegable")
        }
        Ok(_) => panic!("es un proyecto, no un patron"),
        Err(e) => panic!("no se importa: {e:?}"),
    }
}

/// `cols` pliegues verticales (hondo 0,5 cada 1,5) plegados primero y `rows` horizontales a traves
/// de todo: las lineas horizontales cambian de monte a valle en las tiras vueltas.
fn crossed_pleats(cols: usize, rows: usize) -> CreasePattern {
    let cuts = |n: usize| {
        let mut at = vec![0.0];
        at.extend((0..n).flat_map(|k| [1.5 * k as f64 + 1.0, 1.5 * k as f64 + 1.5]));
        at.push(1.5 * n as f64 + 1.0);
        at
    };
    let (xs, ys) = (cuts(cols), cuts(rows));
    let (w, h) = (xs[xs.len() - 1], ys[ys.len() - 1]);
    let mut lines = Vec::new();
    for (i, &x) in xs.iter().enumerate().take(xs.len() - 1).skip(1) {
        for y in ys.windows(2) {
            let make = if i % 2 == 1 { Segment::mountain } else { Segment::valley };
            lines.push(make((x, y[0]), (x, y[1])));
        }
    }
    for (j, &y) in ys.iter().enumerate().take(ys.len() - 1).skip(1) {
        for (i, x) in xs.windows(2).enumerate() {
            let make = if (i + j) % 2 == 1 { Segment::mountain } else { Segment::valley };
            lines.push(make((x[0], y), (x[1], y)));
        }
    }
    planarize_with_border(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)], &lines).expect("plano")
}
