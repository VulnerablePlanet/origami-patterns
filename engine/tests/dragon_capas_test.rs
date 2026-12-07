//! MEDICIONES del dragón de Lang (patrón de terceros, archivo LOCAL: no vive en el repo) con el
//! cálculo automático de montes y valles y con el oráculo de capas. Todo `#[ignore]`: si el
//! archivo no está, el test lo dice y no falla.
//!
//! ```text
//! CARGO_PROFILE_TEST_DEBUG=0 cargo test -p engine --profile ci -j 2 --test dragon_capas_test \
//!     -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Variables:
//! - `ORIGAMI_FOLD_DIR`: carpeta con `dragon_drop_cp.fold`, `hutao.fold`, `bookman.fold`, ...
//!   (defecto: la del corpus ya importado).
//! - `ORIGAMI_REPS`: repeticiones de cada medición de tiempo (defecto 7).
//! - `ORIGAMI_WORK_CAP`: `none` o un número, solo para `medir_dragon_global_sin_tope`.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_diagnosis::{convexify, flat_frame, HOLONOMY_REL_TOLERANCE};
use engine::flat_layers::job::{FlatLayers, LayerParams};
use engine::flat_layers::overlay::{lines_to_points_segments, PointsSegments};
use engine::flat_layers::{build_overlay, FlatInput};
use engine::mv_assign::{AssignOutcome, AssignParams, AssignStatus, MvAssignJob};
use engine::planar::{planarize, planarize_with_border, Segment, SegmentAssignment};
use nalgebra::Point2;
use serde_json::Value;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn fold_dir() -> PathBuf {
    std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0"))
}

/// El dragón a medir: el del proyecto si `ORIGAMI_DRAGON_PROJECT` está, si no el FOLD importado.
fn dragon() -> Option<CreasePattern> {
    load_dragon_project().or_else(|| load_fold("dragon_drop_cp"))
}

fn reps() -> usize {
    std::env::var("ORIGAMI_REPS").ok().and_then(|v| v.parse().ok()).unwrap_or(7)
}

/// FOLD mínimo (`vertices_coords`, `edges_vertices`, `edges_assignment`, `faces_vertices`): lo
/// que escribe el exportador del proyecto. Sin `formats` (que depende del motor).
fn load_fold(name: &str) -> Option<CreasePattern> {
    let path = fold_dir().join(format!("{name}.fold"));
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!("SALTADO: no existe {}", path.display());
        return None;
    };
    let v: Value = serde_json::from_str(&text).expect("FOLD válido");
    let mut vertices: Vec<Vertex> = v["vertices_coords"]
        .as_array()?
        .iter()
        .map(|p| Vertex {
            position: Point2::new(p[0].as_f64().unwrap(), p[1].as_f64().unwrap()),
            is_boundary: false,
        })
        .collect();
    let assignments = v["edges_assignment"].as_array()?;
    let creases: Vec<Crease> = v["edges_vertices"]
        .as_array()?
        .iter()
        .zip(assignments)
        .map(|(e, a)| Crease {
            v0: e[0].as_u64().unwrap() as usize,
            v1: e[1].as_u64().unwrap() as usize,
            assignment: match a.as_str().unwrap() {
                "M" => CreaseAssignment::Mountain,
                "V" => CreaseAssignment::Valley,
                "B" => CreaseAssignment::Border,
                "C" => CreaseAssignment::Cut,
                _ => CreaseAssignment::Flat,
            },
            target_fold_angle: 0.0,
        })
        .collect();
    for c in &creases {
        if matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Cut) {
            vertices[c.v0].is_boundary = true;
            vertices[c.v1].is_boundary = true;
        }
    }
    let faces = v["faces_vertices"]
        .as_array()?
        .iter()
        .map(|f| Face {
            vertices: f.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect(),
        })
        .collect();
    Some(CreasePattern { vertices, creases, faces })
}

/// El dragón del PROYECTO del usuario (`project.origami` de `ORIGAMI_DRAGON_PROJECT`, solo
/// lectura): la importación ya reparada en el editor (rejilla de 44 divisiones). Se planariza
/// como lo hace `to_crease_pattern`.
fn load_dragon_project() -> Option<CreasePattern> {
    let path = std::env::var_os("ORIGAMI_DRAGON_PROJECT")?;
    let text = std::fs::read_to_string(&path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let doc = &v["document"];
    let punto = |p: &Value| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
    // SONDA: `ORIGAMI_SNAP=<divisiones>` ajusta cada extremo a esa rejilla del papel.
    let snap: Option<f64> = std::env::var("ORIGAMI_SNAP").ok().and_then(|v| v.parse().ok());
    let outline: Vec<(f64, f64)> = doc["paper"]["Polygon"]["outline"]
        .as_array()
        .map(|o| o.iter().map(punto).collect())
        .unwrap_or_default();
    let (x0, y0) =
        outline.iter().fold((f64::MAX, f64::MAX), |(a, b), &(x, y)| (a.min(x), b.min(y)));
    let (x1, y1) =
        outline.iter().fold((f64::MIN, f64::MIN), |(a, b), &(x, y)| (a.max(x), b.max(y)));
    let step = snap.map(|n| ((x1 - x0) / n, (y1 - y0) / n));
    let punto = |p: &Value| {
        let (x, y) = punto(p);
        match step {
            Some((hx, hy)) => {
                (x0 + ((x - x0) / hx).round() * hx, y0 + ((y - y0) / hy).round() * hy)
            }
            None => (x, y),
        }
    };
    let segs: Vec<Segment> = doc["elements"]
        .as_array()?
        .iter()
        .filter_map(|e| {
            let c = e["kind"].get("Crease")?;
            let assignment = match c["assignment"].as_str()? {
                "Mountain" => SegmentAssignment::Mountain,
                "Valley" => SegmentAssignment::Valley,
                _ => return None,
            };
            let (p1, p2) = (punto(&c["p1"]), punto(&c["p2"]));
            // Un ajuste a la rejilla puede colapsar un trazo diminuto.
            (p1 != p2).then_some(Segment { p1, p2, assignment })
        })
        .collect();
    let paper = &doc["paper"];
    let cp = if let Some(s) = paper.get("Square") {
        planarize(s["size"].as_f64()?, &segs)
    } else {
        let border: Vec<(f64, f64)> =
            paper["Polygon"]["outline"].as_array()?.iter().map(punto).collect();
        planarize_with_border(&border, &segs)
    };
    Some(cp.unwrap_or_else(|e| panic!("el proyecto debe planarizar: {e:?}")))
}

/// Miura-ori `rows x cols` celdas (paralelogramos), todos los pliegues interiores en valle/monte
/// alternados: un patrón de REJILLA con muchísimas coincidencias al plegar (el peor caso del
/// overlay). `rows * cols` caras.
fn miura(rows: usize, cols: usize) -> CreasePattern {
    let (w, h, s) = (1.0_f64, 1.0_f64, 0.35_f64);
    let idx = |i: usize, j: usize| j * (cols + 1) + i;
    let mut vertices = Vec::new();
    for j in 0..=rows {
        for i in 0..=cols {
            // Las filas impares se desplazan `s` en zigzag: los pliegues «verticales» se quiebran.
            let dx = if j % 2 == 1 { s } else { 0.0 };
            let boundary = i == 0 || j == 0 || i == cols || j == rows;
            vertices.push(Vertex {
                position: Point2::new(i as f64 * w + dx, j as f64 * h),
                is_boundary: boundary,
            });
        }
    }
    let mut creases = Vec::new();
    let mut push = |a: usize, b: usize, asg: CreaseAssignment| {
        creases.push(Crease { v0: a, v1: b, assignment: asg, target_fold_angle: 0.0 })
    };
    for j in 0..=rows {
        for i in 0..cols {
            let on_border = j == 0 || j == rows;
            let asg = if on_border {
                CreaseAssignment::Border
            } else if j % 2 == 0 {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            };
            push(idx(i, j), idx(i + 1, j), asg);
        }
    }
    for j in 0..rows {
        for i in 0..=cols {
            let on_border = i == 0 || i == cols;
            let asg = if on_border {
                CreaseAssignment::Border
            } else if i % 2 == 0 {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            };
            push(idx(i, j), idx(i, j + 1), asg);
        }
    }
    let mut faces = Vec::new();
    for j in 0..rows {
        for i in 0..cols {
            faces.push(Face {
                vertices: vec![idx(i, j), idx(i + 1, j), idx(i + 1, j + 1), idx(i, j + 1)],
            });
        }
    }
    CreasePattern { vertices, creases, faces }
}

/// La entrada del overlay: el desarrollo plano del patrón convexificado.
fn flat_input(cp: &CreasePattern) -> Option<FlatInput> {
    let convex = convexify(cp, HOLONOMY_REL_TOLERANCE).ok()?;
    let frame = flat_frame(&convex, HOLONOMY_REL_TOLERANCE).ok()?;
    Some(FlatInput::from_cp(&convex, &frame))
}

/// El patrón SIN plegar como entrada del overlay (las posiciones del papel): para un dibujo que
/// no tiene desarrollo plano (el dragón sin reparar). NO es representativo del coste plegado.
fn unfolded_input(cp: &CreasePattern) -> FlatInput {
    FlatInput {
        positions: cp.vertices.iter().map(|v| [v.position.x, v.position.y]).collect(),
        edges: cp.creases.iter().map(|c| [c.v0, c.v1]).collect(),
        faces: cp.faces.iter().map(|f| f.vertices.clone()).collect(),
    }
}

fn median_min_max(mut xs: Vec<Duration>) -> (Duration, Duration, Duration) {
    xs.sort();
    (xs[xs.len() / 2], xs[0], xs[xs.len() - 1])
}

fn ms(d: Duration) -> String {
    format!("{:.2} ms", d.as_secs_f64() * 1e3)
}

// ---------------------------------------------------------------------------------------------
// 2.1: el dragón con el tope por defecto.
// ---------------------------------------------------------------------------------------------

/// Ejecuta el job hasta el final en pasos de `chunk` unidades.
fn run_assign(cp: &CreasePattern, params: AssignParams) -> (AssignOutcome, u64, Duration) {
    let free = vec![true; cp.creases.len()];
    let t = Instant::now();
    let mut job = MvAssignJob::new(cp, &free, params);
    while let AssignStatus::Running { .. } = job.step(100) {}
    let units = job.units_done();
    let elapsed = t.elapsed();
    (job.into_outcome().expect("terminado"), units, elapsed)
}

fn describe(o: &AssignOutcome) -> String {
    match o {
        AssignOutcome::Assigned(a) => format!(
            "Solved (Assigned): {} libres, {} montes, {} valles, soluciones distintas {}{}",
            a.free,
            a.mountains,
            a.valleys,
            a.solutions.distinct,
            if a.solutions.exact { " (todas)" } else { "+" }
        ),
        AssignOutcome::TooExpensive { component, size, explored } => format!(
            "TooExpensive{{ component: {component}, size: {size} variables, explored: {explored} }}"
        ),
        AssignOutcome::NotFlat(d) => {
            let mut kinds = std::collections::BTreeMap::<String, usize>::new();
            for i in &d.issues {
                let k = format!("{i:?}");
                let k = k.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string();
                *kinds.entry(k).or_default() += 1;
            }
            format!("NotFlat: {} hallazgos {kinds:?}", d.issues.len())
        }
        AssignOutcome::Unsatisfiable(u) => {
            format!("Unsatisfiable: {u:?}").chars().take(200).collect()
        }
        other => format!("{other:?}").chars().take(200).collect(),
    }
}

/// 2.1: `MvAssignJob` sobre el dragón con TODOS los pliegues libres (solo los contornos
/// fijados) y el `work_cap` POR DEFECTO.
#[test]
#[ignore = "medición: lee el dragón de ORIGAMI_FOLD_DIR"]
fn medir_dragon_global_con_tope_por_defecto() {
    let Some(cp) = dragon() else { return };
    let params = AssignParams::default();
    eprintln!(
        "dragón: {} vértices, {} pliegues, {} caras; work_cap = {:?}; todos los M/V libres",
        cp.vertices.len(),
        cp.creases.len(),
        cp.faces.len(),
        params.work_cap
    );
    let mut times = Vec::new();
    let mut first: Option<String> = None;
    for k in 0..reps() {
        let (outcome, units, elapsed) = run_assign(&cp, params);
        let line = format!("{} | unidades gastadas {units}", describe(&outcome));
        match &first {
            None => {
                eprintln!("  veredicto: {line}");
                first = Some(line);
            }
            Some(f) => assert_eq!(f, &line, "no reproducible en la repetición {k}"),
        }
        times.push(elapsed);
    }
    let (med, min, max) = median_min_max(times);
    eprintln!(
        "  tiempo de pared ({} reps): mediana {}, min {}, max {}",
        reps(),
        ms(med),
        ms(min),
        ms(max)
    );
}

/// Referencia: el dragón con el tope que diga `ORIGAMI_WORK_CAP` (`none` = sin tope; defecto
/// `none`), una sola vez (puede tardar).
#[test]
#[ignore = "medición: lee el dragón de ORIGAMI_FOLD_DIR"]
fn medir_dragon_global_sin_tope() {
    let Some(cp) = dragon() else { return };
    let cap = match std::env::var("ORIGAMI_WORK_CAP").ok().as_deref() {
        None | Some("none") => None,
        Some(n) => Some(n.parse::<u64>().expect("ORIGAMI_WORK_CAP")),
    };
    let params = AssignParams { work_cap: cap, ..AssignParams::default() };
    let (outcome, units, elapsed) = run_assign(&cp, params);
    eprintln!(
        "dragón work_cap {cap:?}: {} | unidades {units} | {}",
        describe(&outcome),
        ms(elapsed)
    );
}

// ---------------------------------------------------------------------------------------------
// Coste del overlay (arreglo de la 2.0). El mismo test corre en el código de ANTES y de DESPUÉS.
// ---------------------------------------------------------------------------------------------

fn graph_line(ps: &PointsSegments) -> String {
    format!(
        "eps_i {} · {} puntos · {} segmentos",
        ps.eps_i,
        ps.points.len(),
        ps.segments_points.len()
    )
}

fn measure_overlay(name: &str, input: &FlatInput) {
    let lines: Vec<[[f64; 2]; 2]> =
        input.edges.iter().map(|e| [input.positions[e[0]], input.positions[e[1]]]).collect();
    // Etapa de puntos y segmentos (la que cambió el arreglo).
    let mut t_ps = Vec::new();
    let mut graph = None;
    for _ in 0..reps() {
        let t = Instant::now();
        let ps = lines_to_points_segments(&lines).expect("overlay");
        t_ps.push(t.elapsed());
        graph = Some(ps);
    }
    // Overlay completo (puntos + celdas + caras por celda).
    let mut t_full = Vec::new();
    let mut cells = 0;
    for _ in 0..reps() {
        let t = Instant::now();
        let g = build_overlay(input).expect("overlay completo");
        t_full.push(t.elapsed());
        cells = g.cells_points.len();
    }
    let (m1, a1, b1) = median_min_max(t_ps);
    let (m2, a2, b2) = median_min_max(t_full);
    eprintln!(
        "{name}: {} caras, {} líneas | {} | {cells} celdas\n  puntos+segmentos: mediana {} (min {}, max {})\n  overlay completo: mediana {} (min {}, max {})",
        input.faces.len(),
        lines.len(),
        graph_line(&graph.unwrap()),
        ms(m1),
        ms(a1),
        ms(b1),
        ms(m2),
        ms(a2),
        ms(b2),
    );
}

/// Coste del overlay sobre: Miura 3x3 (pequeño), Bookman, GenericMan16, dragón, Hu Tao y una
/// Miura de 34x42 = 1428 caras (el tamaño del patrón mayor del corpus de Flat-Folder, que NO
/// está en el repo).
#[test]
#[ignore = "medición: lee el corpus de ORIGAMI_FOLD_DIR"]
fn medir_coste_del_overlay() {
    let mut cases: Vec<(String, CreasePattern)> = vec![
        ("miura 3x3 (sintético)".into(), miura(3, 3)),
        ("miura 12x12 (sintético)".into(), miura(12, 12)),
    ];
    for name in ["bookman", "genericman16", "hutao"] {
        if let Some(cp) = load_fold(name) {
            cases.push((name.into(), cp));
        }
    }
    if let Some(cp) = dragon() {
        cases.push(("dragon_drop_cp".into(), cp));
    }
    cases.push(("miura 34x42 = 1428 caras (sintético)".into(), miura(34, 42)));
    for (name, cp) in &cases {
        match flat_input(cp) {
            Some(input) => measure_overlay(name, &input),
            None => {
                eprintln!("{name}: SIN desarrollo plano; se mide el overlay del patrón SIN plegar");
                measure_overlay(&format!("{name} (SIN plegar)"), &unfolded_input(cp));
            }
        }
    }
}

/// El oráculo completo (overlay + restricciones + búsqueda) sobre el dragón con la asignación
/// que trae el archivo y un tope grande, para ver cuánto pesa el overlay en el total.
#[test]
#[ignore = "medición: lee el dragón de ORIGAMI_FOLD_DIR"]
fn medir_oraculo_completo_del_dragon() {
    let Some(cp) = dragon() else { return };
    let params = LayerParams { work_cap: Some(5_000), ..LayerParams::default() };
    let mut times = Vec::new();
    let mut summary = String::new();
    for _ in 0..reps() {
        let t = Instant::now();
        let r = engine::flat_layers::job::solve_flat_layers(&cp, &params);
        times.push(t.elapsed());
        summary = match &r {
            Ok(FlatLayers::Solved(s)) => format!("Solved, {} variables", s.stats.variables),
            Ok(FlatLayers::Unsatisfiable(_)) => "Unsatisfiable".into(),
            Ok(FlatLayers::TooHard { explored, .. }) => format!("TooHard ({explored})"),
            Err(e) => format!("Error: {e:?}").chars().take(120).collect(),
        };
    }
    let (m, a, b) = median_min_max(times);
    eprintln!("dragón (asignación del archivo), oráculo completo: {summary} | mediana {} (min {}, max {})", ms(m), ms(a), ms(b));
}

/// SONDA: el mismo dragón con una tolerancia relativa más holgada (`ORIGAMI_REL_TOL`, defecto
/// 1e-3, ~0,1°) y el tope por defecto, para ver qué impide plegarlo (sin cambiar nada del motor).
#[test]
#[ignore = "medición: lee el dragón de ORIGAMI_FOLD_DIR / ORIGAMI_DRAGON_PROJECT"]
fn medir_dragon_con_tolerancia_holgada() {
    let Some(cp) = dragon() else { return };
    let tol = std::env::var("ORIGAMI_REL_TOL").ok().and_then(|v| v.parse().ok()).unwrap_or(1e-3);
    let params = AssignParams { rel_tolerance: tol, ..AssignParams::default() };
    let (outcome, units, elapsed) = run_assign(&cp, params);
    eprintln!(
        "dragón rel_tolerance {tol:e}: {} | unidades {units} | {}",
        describe(&outcome),
        ms(elapsed)
    );
}

// ---------------------------------------------------------------------------------------------
// 2.1 con SUSTITUTOS que sí pliegan (decisión del usuario, 2026-12-07).
// ---------------------------------------------------------------------------------------------

/// Los FOLD de Bookman, GenericMan16 y Hu Tao NO traen roles (contorno/cresta/bisagra): se fija
/// su M/V REAL en una fracción de los pliegues (los de índice múltiplo de `1/fraction`, en
/// orden) y el resto queda libre. Como la asignación real es una solución, el veredicto
/// esperado es `Assigned`. `fixed_every = 0` = todos libres.
fn run_assign_pinned(
    cp: &CreasePattern,
    fixed_every: usize,
    params: AssignParams,
) -> (AssignOutcome, u64, Duration, usize) {
    let mut seen = 0usize;
    let free: Vec<bool> = cp
        .creases
        .iter()
        .map(|c| {
            if !c.assignment.is_fold() {
                return false;
            }
            seen += 1;
            fixed_every == 0 || !seen.is_multiple_of(fixed_every)
        })
        .collect();
    let pinned =
        cp.creases.iter().zip(&free).filter(|(c, &f)| c.assignment.is_fold() && !f).count();
    let t = Instant::now();
    let mut job = MvAssignJob::new(cp, &free, params);
    while let AssignStatus::Running { .. } = job.step(100) {}
    let units = job.units_done();
    let elapsed = t.elapsed();
    (job.into_outcome().expect("terminado"), units, elapsed, pinned)
}

/// 2.1 con sustitutos, `work_cap` por defecto (400). Fija 1 de cada 2 (50 %) y 1 de cada 10
/// (10 %) de los M/V reales, y también todo libre. Si la primera repetición tarda más de 3 s no
/// se repite (el tiempo de pared ya es la respuesta).
#[test]
#[ignore = "medición: lee el corpus de ORIGAMI_FOLD_DIR"]
fn medir_sustitutos_con_tope_por_defecto() {
    let params = AssignParams::default();
    for name in ["bookman", "genericman16", "hutao"] {
        let Some(cp) = load_fold(name) else { continue };
        let folds = cp.creases.iter().filter(|c| c.assignment.is_fold()).count();
        for (label, every) in [("50 % fijados", 2usize), ("10 % fijados", 10), ("todo libre", 0)] {
            let mut times = Vec::new();
            let mut first: Option<String> = None;
            let mut pinned = 0;
            for _ in 0..reps() {
                let (o, units, el, p) = run_assign_pinned(&cp, every, params);
                pinned = p;
                let line = format!("{} | unidades {units}", describe(&o));
                match &first {
                    None => first = Some(line),
                    Some(f) => assert_eq!(f, &line, "no reproducible"),
                }
                let slow = el > Duration::from_secs(3);
                times.push(el);
                if slow {
                    break;
                }
            }
            let n = times.len();
            let (med, min, max) = median_min_max(times);
            eprintln!(
                "{name} ({} caras, {folds} M/V, {pinned} fijados) [{label}]: {} | {n} reps: mediana {}, min {}, max {}",
                cp.faces.len(),
                first.unwrap(),
                ms(med),
                ms(min),
                ms(max)
            );
        }
    }
}
