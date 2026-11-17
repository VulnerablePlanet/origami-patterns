//! DIAGNÓSTICO de los patrones que no dan figura plana (hutao, dragon): por el camino real de la app
//! (importar → documento → planarizar → `run_job`) y por el archivo FOLD tal cual.
//!
//! Todo `#[ignore]`: es un arnés de MEDIDA, no una garantía. No toca producción. Variables:
//!
//! * `ORIGAMI_FOLD_DIR`: carpeta con los `.fold` (como `stage_coverage_test`);
//! * `ORIGAMI_IMG_DIR`: carpeta con los originales (`hutao.png`, `hutao.svg`, `dragon_drop_cp.pdf`);
//! * `ORIGAMI_PROJ_DIR`: carpeta de proyectos guardados de la app (SOLO LECTURA);
//! * `SINFIGURA_SOLO=hutao,dragon`: restringe por nombre.

use editor_core::document::EditorDocument;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_diagnosis::{diagnose_flat, DiagnoseConfig, FlatIssue};
use engine::flat_fold::FlatFoldViolationKind;
use figure_protocol::{FigureRequest, FigureVerdict, PROTOCOL};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

fn dir(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(default))
}

fn fold_dir() -> PathBuf {
    dir("ORIGAMI_FOLD_DIR", r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0")
}

fn img_dir() -> PathBuf {
    dir("ORIGAMI_IMG_DIR", r"C:\Users\sergi\OneDrive\Pictures\origami")
}

fn proj_dir() -> PathBuf {
    dir("ORIGAMI_PROJ_DIR", r"C:\Users\sergi\AppData\Roaming\Origami Patterns\proyectos")
}

fn solo(name: &str) -> bool {
    match std::env::var("SINFIGURA_SOLO") {
        Ok(s) => s.split(',').any(|x| x.trim() == name),
        Err(_) => true,
    }
}

/// El camino de la app tras el parseo: documento por caja envolvente y planarizado.
fn via_documento(cp: &CreasePattern) -> Result<CreasePattern, String> {
    let imported = editor_core::import::document_from_crease_pattern_with(
        cp,
        &editor_core::import::ImportOptions {
            grid_divisions: 1,
            paper_fallback: editor_core::import::PaperFallback::BoundingBox,
        },
    )
    .map_err(|e| format!("import: {e:?}"))?;
    imported.document.to_crease_pattern().map_err(|e| format!("planarizar: {e}"))
}

fn histograma(valores: &[f64]) -> String {
    let cortes = [1e-9, 1e-6, 1e-4, 1e-3, 1e-2, 1e-1, f64::INFINITY];
    let mut cuenta = [0usize; 7];
    for &v in valores {
        let i = cortes.iter().position(|&c| v <= c).unwrap();
        cuenta[i] += 1;
    }
    format!(
        "<=1e-9:{} <=1e-6:{} <=1e-4:{} <=1e-3:{} <=1e-2:{} <=1e-1:{} >0.1:{}",
        cuenta[0], cuenta[1], cuenta[2], cuenta[3], cuenta[4], cuenta[5], cuenta[6]
    )
}

/// Datos del patrón: conteos y condiciones locales por vértice.
fn datos(nombre: &str, cp: &CreasePattern) {
    let mut por: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &cp.creases {
        let k = match c.assignment {
            CreaseAssignment::Mountain => "monte",
            CreaseAssignment::Valley => "valle",
            CreaseAssignment::Border => "borde",
            CreaseAssignment::Flat => "plano/sin-asignar",
            CreaseAssignment::Cut => "corte",
        };
        *por.entry(k).or_default() += 1;
    }
    println!(
        "[{nombre}] vertices={} pliegues={} caras={} asignacion={por:?}",
        cp.vertices.len(),
        cp.creases.len(),
        cp.faces.len()
    );
    let n = cp.vertices.len();
    let (mut m, mut v_, mut flat, mut deg) =
        (vec![0i32; n], vec![0i32; n], vec![0i32; n], vec![0i32; n]);
    let mut borde = vec![false; n];
    for c in &cp.creases {
        for x in [c.v0, c.v1] {
            match c.assignment {
                CreaseAssignment::Mountain => {
                    m[x] += 1;
                    deg[x] += 1;
                }
                CreaseAssignment::Valley => {
                    v_[x] += 1;
                    deg[x] += 1;
                }
                CreaseAssignment::Flat => flat[x] += 1,
                CreaseAssignment::Border | CreaseAssignment::Cut => borde[x] = true,
            }
        }
    }
    let interiores: Vec<usize> = (0..n)
        .filter(|&i| !borde[i] && !cp.vertices[i].is_boundary && deg[i] + flat[i] > 0)
        .collect();
    let impar = interiores.iter().filter(|&&i| deg[i] % 2 == 1).count();
    let maekawa_mal =
        interiores.iter().filter(|&&i| deg[i] > 0 && (m[i] - v_[i]).abs() != 2).count();
    let con_plano = interiores.iter().filter(|&&i| flat[i] > 0).count();
    println!(
        "[{nombre}] interiores={} grado-impar={impar} maekawa-mal={maekawa_mal} con-aristas-planas/sin-asignar={con_plano}",
        interiores.len()
    );
    let res: Vec<f64> = match engine::kawasaki::kawasaki_check(cp, 0.0) {
        Ok(()) => vec![],
        Err(vs) => vs.iter().map(|k| k.residual).collect(),
    };
    let tot = cp.interior_vertices().count();
    println!(
        "[{nombre}] Kawasaki (tol 0): vertices interiores={tot}, con residuo>0: {} ; residuo (rad): {}",
        res.len(),
        histograma(&res)
    );
    let mx = res.iter().cloned().fold(0.0, f64::max);
    println!("[{nombre}] residuo Kawasaki max = {mx:.3e}");
}

fn diagnostico(nombre: &str, cp: &CreasePattern, cfg: &DiagnoseConfig) {
    let t0 = Instant::now();
    let d = diagnose_flat(cp, cfg);
    let mut por: BTreeMap<String, usize> = BTreeMap::new();
    let mut kaw = Vec::new();
    for i in &d.issues {
        let k = match i {
            FlatIssue::LocalFlatFold { kind, .. } => match kind {
                FlatFoldViolationKind::Kawasaki { residual } => {
                    kaw.push(*residual);
                    "LocalFlatFold::Kawasaki".to_string()
                }
                FlatFoldViolationKind::DegreeNotFoldable { degree } => {
                    format!("LocalFlatFold::DegreeNotFoldable({degree})")
                }
                other => format!(
                    "LocalFlatFold::{}",
                    format!("{other:?}").split(['{', ' ', '(']).next().unwrap()
                ),
            },
            other => format!("{other:?}").split(['{', ' ', '(']).next().unwrap().to_string(),
        };
        *por.entry(k).or_default() += 1;
    }
    println!(
        "[{nombre}] diagnose_flat: veredicto={:?} frame={} issues={} ({:.2}s) tol_rel={:.2e} tol_ang={:.1e} escala={:.3}",
        d.verdict,
        d.frame.is_some(),
        d.issues.len(),
        t0.elapsed().as_secs_f64(),
        cfg.rel_tolerance,
        cfg.angle_tolerance,
        d.scale
    );
    println!("[{nombre}]   por clase: {por:?}");
    if !kaw.is_empty() {
        println!("[{nombre}]   residuos Kawasaki de los reportados: {}", histograma(&kaw));
    }
    for i in d.issues.iter().take(6) {
        println!("[{nombre}]   ej: {i:?}");
    }
}

fn figura(nombre: &str, cp: &CreasePattern, work_cap: Option<u64>) {
    let req =
        FigureRequest { protocol: PROTOCOL, job: 1, cp: cp.clone(), work_cap, thickness: None };
    let t0 = Instant::now();
    let rep = figure_protocol::run_job(&req, |_, _| {}, || true).expect("sin cancelar");
    let s = t0.elapsed().as_secs_f64();
    match &rep.verdict {
        FigureVerdict::Figure(m) => println!(
            "[{nombre}] run_job: FIGURA ({s:.1}s) vertices_malla={}",
            m.points.len()
        ),
        FigureVerdict::NotFlat { culprits } => {
            let mut por: BTreeMap<String, usize> = BTreeMap::new();
            for c in culprits {
                *por.entry(format!("{:?}", c.cause)).or_default() += 1;
            }
            println!("[{nombre}] run_job: NotFlat ({s:.1}s) culpables={} {por:?}", culprits.len());
            for c in culprits.iter().take(3) {
                println!("[{nombre}]   ej: {:?} {}", c.cause, c.text);
            }
        }
        FigureVerdict::Unsatisfiable { culprits, constraint } => {
            println!(
                "[{nombre}] run_job: Unsatisfiable ({s:.1}s) caras-culpables={} constraint={constraint}",
                culprits.len()
            );
        }
        FigureVerdict::Pinch { culprits } => {
            println!("[{nombre}] run_job: Pinch ({s:.1}s) culpables={}", culprits.len())
        }
        FigureVerdict::TooHard { component, size, explored, found } => println!(
            "[{nombre}] run_job: TooHard ({s:.1}s) componente={component} caras={size} explorado={explored} halladas={found}"
        ),
        FigureVerdict::Failed { message } => println!("[{nombre}] run_job: Failed ({s:.1}s) {message}"),
    }
}

fn informe(nombre: &str, cp: &CreasePattern) {
    datos(nombre, cp);
    diagnostico(nombre, cp, &DiagnoseConfig::default());
    figura(nombre, cp, None);
}

fn proyecto(nombre_app: &str) -> Option<EditorDocument> {
    for e in std::fs::read_dir(proj_dir()).ok()?.flatten() {
        let meta = std::fs::read_to_string(e.path().join("meta.json")).unwrap_or_default();
        if meta.contains(&format!("\"name\": \"{nombre_app}\""))
            && !meta.contains("\"trashed_at\": 1")
        {
            let text = std::fs::read_to_string(e.path().join("project.origami")).ok()?;
            return formats::project::load_project(&text).ok().map(|f| f.document);
        }
    }
    None
}

#[test]
#[ignore = "medida: por qué hutao y dragon no dan figura"]
fn datos_y_fase_de_hutao_y_dragon() {
    for (nombre, fold) in [("hutao", "hutao.fold"), ("dragon", "dragon_drop_cp.fold")] {
        if !solo(nombre) {
            continue;
        }
        println!("\n===== {nombre}: FOLD tal cual =====");
        let text = std::fs::read_to_string(fold_dir().join(fold)).expect("fold");
        let out = formats::fold::from_fold(&text).expect("from_fold");
        println!("[{nombre}] caras declaradas en el FOLD: {}", out.cp.faces.len());
        datos(&format!("{nombre}/fold-crudo"), &out.cp);
        println!("\n===== {nombre}: FOLD -> documento -> planarizar (camino de la app) =====");
        match via_documento(&out.cp) {
            Ok(cp) => informe(&format!("{nombre}/fold-doc"), &cp),
            Err(e) => println!("[{nombre}] fold->documento FALLA: {e}"),
        }
        println!("\n===== {nombre}: proyecto guardado en la app (solo lectura) =====");
        match proyecto(nombre) {
            Some(doc) => match doc.to_crease_pattern() {
                Ok(cp) => informe(&format!("{nombre}/proyecto"), &cp),
                Err(e) => println!("[{nombre}] proyecto planarizar FALLA: {e}"),
            },
            None => println!("[{nombre}] sin proyecto guardado"),
        }
    }
}

#[test]
#[ignore = "medida: el original (PNG/SVG/PDF) de hutao y dragon por el importador"]
fn originales_de_hutao_y_dragon() {
    if solo("hutao") {
        println!("\n===== hutao.png =====");
        let bytes =
            std::fs::read(img_dir().join("63f6f6353b61ea261d6bee40_hutao.png")).expect("png");
        match formats::raster_import::parse_png(&bytes) {
            Ok(o) => {
                println!("[hutao.png] notas: {:?}", o.notes);
                match via_documento(&o.cp) {
                    Ok(cp) => informe("hutao.png/doc", &cp),
                    Err(e) => println!("[hutao.png] FALLA: {e}"),
                }
            }
            Err(e) => println!("[hutao.png] parse FALLA: {e}"),
        }
        println!("\n===== hutao.svg =====");
        let text = std::fs::read_to_string(img_dir().join("63f6f6353b61ea261d6bee40_hutao.svg"))
            .expect("svg");
        match formats::svg_import::parse(&text) {
            Ok(o) => {
                println!("[hutao.svg] notas: {:?}", o.notes);
                match via_documento(&o.cp) {
                    Ok(cp) => informe("hutao.svg/doc", &cp),
                    Err(e) => println!("[hutao.svg] FALLA: {e}"),
                }
            }
            Err(e) => println!("[hutao.svg] parse FALLA: {e}"),
        }
    }
    if solo("dragon") {
        println!("\n===== dragon_drop_cp.pdf =====");
        let bytes = std::fs::read(img_dir().join("dragon_drop_cp.pdf")).expect("pdf");
        match formats::pdf_import::parse_pdf(&bytes) {
            Ok(o) => {
                println!("[dragon.pdf] notas: {:?}", o.notes);
                match via_documento(&o.cp) {
                    Ok(cp) => informe("dragon.pdf/doc", &cp),
                    Err(e) => println!("[dragon.pdf] FALLA: {e}"),
                }
            }
            Err(e) => println!("[dragon.pdf] parse FALLA: {e}"),
        }
    }
}

/// El patrón de hutao por el camino de la app (FOLD -> documento -> planarizar).
fn hutao_doc() -> CreasePattern {
    let text = std::fs::read_to_string(fold_dir().join("hutao.fold")).expect("fold");
    let out = formats::fold::from_fold(&text).expect("from_fold");
    via_documento(&out.cp).expect("documento")
}

/// La estrella de un vértice: cada pliegue incidente con su ángulo y asignación.
fn estrella(cp: &CreasePattern, v: usize) -> String {
    let p = cp.vertices[v].position;
    let mut s =
        format!("vertice {v} en ({:.4}, {:.4}) borde={}:", p.x, p.y, cp.vertices[v].is_boundary);
    for (i, c) in cp.creases.iter().enumerate() {
        if c.v0 == v || c.v1 == v {
            let o = if c.v0 == v { c.v1 } else { c.v0 };
            let q = cp.vertices[o].position;
            let ang = (q.y - p.y).atan2(q.x - p.x).to_degrees();
            s += &format!("\n   crease {i} -> v{o} ang={ang:.3}° {:?}", c.assignment);
        }
    }
    s
}

#[test]
#[ignore = "medida: el unico vertice malo de hutao"]
fn el_vertice_malo_de_hutao() {
    let cp = hutao_doc();
    println!("{}", estrella(&cp, 499));
    // el vertice con Maekawa mal
    let n = cp.vertices.len();
    let (mut m, mut v_, mut borde) = (vec![0i32; n], vec![0i32; n], vec![false; n]);
    for c in &cp.creases {
        for x in [c.v0, c.v1] {
            match c.assignment {
                CreaseAssignment::Mountain => m[x] += 1,
                CreaseAssignment::Valley => v_[x] += 1,
                CreaseAssignment::Border | CreaseAssignment::Cut => borde[x] = true,
                _ => {}
            }
        }
    }
    for i in 0..n {
        if !borde[i] && !cp.vertices[i].is_boundary && m[i] + v_[i] > 0 && (m[i] - v_[i]).abs() != 2
        {
            println!("Maekawa mal: M={} V={}", m[i], v_[i]);
            println!("{}", estrella(&cp, i));
        }
    }
    let req = FigureRequest {
        protocol: PROTOCOL,
        job: 1,
        cp: cp.clone(),
        work_cap: None,
        thickness: None,
    };
    let rep = figure_protocol::run_job(&req, |_, _| {}, || true).unwrap();
    if let FigureVerdict::Unsatisfiable { culprits, constraint } = rep.verdict {
        println!("constraint: {constraint}");
        for c in culprits {
            println!("culpable {:?}: {} geom={:?}", c.cause, c.text, c.geom);
        }
    }
}

fn pista(nombre: &str, cp: &CreasePattern) {
    use engine::fold_track::{FoldTrackParams, StageMode};
    use figure_protocol::TrackRequest;
    let req = TrackRequest {
        figure: FigureRequest {
            protocol: PROTOCOL,
            job: 1,
            cp: cp.clone(),
            work_cap: None,
            thickness: None,
        },
        track: FoldTrackParams { staged: StageMode::Auto, ..FoldTrackParams::default() },
    };
    let t0 = Instant::now();
    let out = figure_protocol::run_job_and_track_staged(&req, |_| {}, |_| {}, |_, _| {}, || true)
        .expect("sin cancelar");
    let s = t0.elapsed().as_secs_f64();
    let fig = matches!(out.report.verdict, FigureVerdict::Figure(_));
    match out.track {
        Some(t) => println!(
            "[{nombre}] figura={fig} pista: status={:?} hitos={} ({s:.1}s)",
            t.status,
            t.metrics.milestones.len()
        ),
        None => println!(
            "[{nombre}] figura={fig} sin pista ({s:.1}s) veredicto={}",
            match &out.report.verdict {
                FigureVerdict::Figure(_) => "Figure".to_string(),
                FigureVerdict::NotFlat { .. } => "NotFlat".to_string(),
                FigureVerdict::Unsatisfiable { constraint, .. } =>
                    format!("Unsatisfiable({constraint})"),
                o => format!("{o:?}").chars().take(80).collect(),
            }
        ),
    }
}

#[test]
#[ignore = "experimento: corregir el unico vertice malo de hutao (una montana en 499) da figura y pista?"]
fn hutao_corrigiendo_el_vertice_499() {
    let base = hutao_doc();
    for k in [657usize, 705, 706, 707] {
        let mut cp = base.clone();
        cp.creases[k].assignment = CreaseAssignment::Mountain;
        cp.creases[k].target_fold_angle = -std::f64::consts::PI;
        println!("\n--- crease {k} -> MONTE ---");
        diagnostico(&format!("hutao+m{k}"), &cp, &DiagnoseConfig::default());
        pista(&format!("hutao+m{k}"), &cp);
    }
}

fn violadores(cp: &CreasePattern) -> Vec<usize> {
    diagnose_flat(cp, &DiagnoseConfig::default())
        .issues
        .iter()
        .filter_map(|i| match i {
            FlatIssue::LocalFlatFold { vertex, .. } => Some(*vertex),
            FlatIssue::VertexHolonomy { vertex, .. } => Some(*vertex),
            _ => None,
        })
        .collect()
}

fn voltear(cp: &mut CreasePattern, k: usize) {
    let c = &mut cp.creases[k];
    let (a, t) = match c.assignment {
        CreaseAssignment::Mountain => (CreaseAssignment::Valley, std::f64::consts::PI),
        CreaseAssignment::Valley => (CreaseAssignment::Mountain, -std::f64::consts::PI),
        o => (o, c.target_fold_angle),
    };
    c.assignment = a;
    c.target_fold_angle = t;
}

/// BUSQUEDA en haz del conjunto MINIMO de pliegues a invertir (monte<->valle) para que ningun
/// vertice viole la condicion local. Solo mide: cuantas inversiones separan al patron de ser valido.
fn minimas_inversiones(
    base: &CreasePattern,
    profundidad: usize,
    haz: usize,
) -> Option<(Vec<usize>, CreasePattern)> {
    let mut frente: Vec<(Vec<usize>, CreasePattern)> = vec![(vec![], base.clone())];
    for d in 0..profundidad {
        let mut hijos: Vec<(usize, Vec<usize>, CreasePattern)> = Vec::new();
        for (flips, cp) in &frente {
            let malos = violadores(cp);
            let mut cand: Vec<usize> = Vec::new();
            for (i, c) in cp.creases.iter().enumerate() {
                if c.assignment.is_fold()
                    && (malos.contains(&c.v0) || malos.contains(&c.v1))
                    && !flips.contains(&i)
                {
                    cand.push(i);
                }
            }
            for k in cand {
                let mut n = cp.clone();
                voltear(&mut n, k);
                let mut f = flips.clone();
                f.push(k);
                let puntos = violadores(&n).len();
                if puntos == 0 {
                    return Some((f, n));
                }
                hijos.push((puntos, f, n));
            }
        }
        hijos.sort_by_key(|h| h.0);
        hijos.dedup_by(|a, b| {
            let (mut x, mut y) = (a.1.clone(), b.1.clone());
            x.sort();
            y.sort();
            x == y
        });
        hijos.truncate(haz);
        println!(
            "profundidad {}: mejor={} de {} hijos",
            d + 1,
            hijos.first().map_or(0, |h| h.0),
            hijos.len()
        );
        frente = hijos.into_iter().map(|(_, f, n)| (f, n)).collect();
        if frente.is_empty() {
            break;
        }
    }
    None
}

#[test]
#[ignore = "experimento: cuantos pliegues hay que invertir en hutao para que sea plano-plegable"]
fn hutao_inversiones_minimas() {
    let base = hutao_doc();
    match minimas_inversiones(&base, 14, 200) {
        Some((flips, cp)) => {
            println!("SOLUCION con {} inversiones: {flips:?}", flips.len());
            for &k in &flips {
                let c = &cp.creases[k];
                let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
                println!(
                    "  crease {k}: ({:.3},{:.3})-({:.3},{:.3}) ahora {:?}",
                    a.x, a.y, b.x, b.y, c.assignment
                );
            }
            diagnostico("hutao+flips", &cp, &DiagnoseConfig::default());
            pista("hutao+flips", &cp);
        }
        None => println!("sin solucion dentro de la profundidad/haz probados"),
    }
}

#[test]
#[ignore = "medida: las caras 0,1,2 de hutao (el conflicto de capas) y sus pliegues"]
fn las_caras_del_conflicto_de_hutao() {
    let cp = hutao_doc();
    // la numeracion del informe es la CANONICA (figure_protocol::canon); aqui se ve la del documento
    for (fi, f) in cp.faces.iter().enumerate().take(6) {
        let vs: Vec<String> = f
            .vertices
            .iter()
            .map(|&v| {
                format!("v{v}({:.1},{:.1})", cp.vertices[v].position.x, cp.vertices[v].position.y)
            })
            .collect();
        println!("cara {fi}: {}", vs.join(" "));
        for w in 0..f.vertices.len() {
            let (a, b) = (f.vertices[w], f.vertices[(w + 1) % f.vertices.len()]);
            for (ci, c) in cp.creases.iter().enumerate() {
                if (c.v0 == a && c.v1 == b) || (c.v0 == b && c.v1 == a) {
                    println!("    lado v{a}-v{b}: crease {ci} {:?}", c.assignment);
                }
            }
        }
    }
    let d = diagnose_flat(&cp, &DiagnoseConfig::default());
    let fr = d.frame.expect("frame");
    for fi in 0..4.min(cp.faces.len()) {
        println!("cara {fi} volteada={}", fr.face_flipped[fi]);
    }
}

fn dragon_doc() -> CreasePattern {
    let text = std::fs::read_to_string(fold_dir().join("dragon_drop_cp.fold")).expect("fold");
    let out = formats::fold::from_fold(&text).expect("from_fold");
    via_documento(&out.cp).expect("documento")
}

/// Un resumen de una linea de los hallazgos por clase.
fn resumen(cp: &CreasePattern, cfg: &DiagnoseConfig) -> String {
    let d = diagnose_flat(cp, cfg);
    let mut por: BTreeMap<String, usize> = BTreeMap::new();
    for i in &d.issues {
        let k = match i {
            FlatIssue::LocalFlatFold { kind, .. } => {
                format!("Local::{}", format!("{kind:?}").split(['{', ' ', '(']).next().unwrap())
            }
            o => format!("{o:?}").split(['{', ' ', '(']).next().unwrap().to_string(),
        };
        *por.entry(k).or_default() += 1;
    }
    format!("veredicto={:?} frame={} {por:?}", d.verdict, d.frame.is_some())
}

#[test]
#[ignore = "experimento: relajar las tolerancias (diagnostico y figura) en dragon y hutao"]
fn barrido_de_tolerancias() {
    use engine::flat_figure::{FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus};
    use engine::flat_layers::job::LayerParams;
    for (nombre, cp) in [("dragon", dragon_doc()), ("hutao", hutao_doc())] {
        println!("\n===== {nombre} =====");
        for rel in [1.94e-7, 1e-5, 1e-4, 3e-4, 1e-3, 3e-3, 1e-2] {
            for ang in [1e-6, 1e-4, 1e-3] {
                let cfg = DiagnoseConfig { rel_tolerance: rel, angle_tolerance: ang };
                println!("rel={rel:.2e} ang={ang:.0e}: {}", resumen(&cp, &cfg));
            }
            let layers = LayerParams { rel_tolerance: rel, ..LayerParams::default() };
            let mut job = FinalFigureJob::new(&cp, FinalFigureParams { layers, thickness: None });
            let t0 = Instant::now();
            while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
            let s = t0.elapsed().as_secs_f64();
            let r = match job.into_outcome() {
                Some(FinalFigureOutcome::Figure(_)) => "FIGURA".to_string(),
                Some(FinalFigureOutcome::NotFlat(d)) => {
                    format!("NotFlat issues={}", d.issues.len())
                }
                Some(FinalFigureOutcome::Unsatisfiable(u)) => {
                    format!("Unsatisfiable {u:?}").chars().take(160).collect()
                }
                Some(o) => format!("{o:?}").chars().take(160).collect(),
                None => "sin resultado".into(),
            };
            println!("   -> FinalFigureJob rel={rel:.2e}: {r} ({s:.1}s)");
        }
    }
}

#[test]
#[ignore = "medida: Maekawa por grado en dragon"]
fn maekawa_por_grado() {
    for (nombre, cp) in [("dragon", dragon_doc()), ("hutao", hutao_doc())] {
        let n = cp.vertices.len();
        let (mut m, mut v_, mut borde) = (vec![0i32; n], vec![0i32; n], vec![false; n]);
        for c in &cp.creases {
            for x in [c.v0, c.v1] {
                match c.assignment {
                    CreaseAssignment::Mountain => m[x] += 1,
                    CreaseAssignment::Valley => v_[x] += 1,
                    CreaseAssignment::Border | CreaseAssignment::Cut => borde[x] = true,
                    _ => {}
                }
            }
        }
        let mut t: BTreeMap<(i32, i32), usize> = BTreeMap::new();
        for i in 0..n {
            if !borde[i] && !cp.vertices[i].is_boundary && m[i] + v_[i] > 0 {
                *t.entry((m[i] + v_[i], (m[i] - v_[i]).abs())).or_default() += 1;
            }
        }
        println!("[{nombre}] (grado, |M-V|) -> vertices: {t:?}");
    }
}

fn veredicto_corto(cp: &CreasePattern) -> (bool, String) {
    use engine::flat_figure::{FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus};
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    match job.into_outcome() {
        Some(FinalFigureOutcome::Figure(_)) => (true, "FIGURA".into()),
        Some(FinalFigureOutcome::NotFlat(d)) => (false, format!("NotFlat({})", d.issues.len())),
        Some(FinalFigureOutcome::Unsatisfiable(u)) => {
            (false, format!("{u:?}").chars().take(120).collect())
        }
        Some(o) => (false, format!("{o:?}").chars().take(60).collect()),
        None => (false, "sin resultado".into()),
    }
}

#[test]
#[ignore = "experimento: con el oraculo de capas, que inversion de UN pliegue cambia el veredicto en hutao"]
fn hutao_una_inversion_cambia_el_veredicto() {
    let base = hutao_doc();
    let (_, v0) = veredicto_corto(&base);
    println!("base: {v0}");
    let mut por: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for k in 0..base.creases.len() {
        if !base.creases[k].assignment.is_fold() {
            continue;
        }
        let mut cp = base.clone();
        voltear(&mut cp, k);
        let (fig, v) = veredicto_corto(&cp);
        if fig {
            println!("FIGURA con solo invertir el pliegue {k}");
        }
        por.entry(v).or_default().push(k);
    }
    for (v, ks) in &por {
        println!("{} inversiones -> {v}", ks.len());
    }
}

#[test]
#[ignore = "medida: que pliegues del borde izquierdo mueven el conflicto de capas de hutao"]
fn hutao_pliegues_que_mueven_el_conflicto() {
    let base = hutao_doc();
    for k in 0..80 {
        if !base.creases[k].assignment.is_fold() {
            continue;
        }
        let mut cp = base.clone();
        voltear(&mut cp, k);
        let (fig, v) = veredicto_corto(&cp);
        if fig || !v.contains("faces: [0, 1, 2]") {
            let c = &base.creases[k];
            let (a, b) = (base.vertices[c.v0].position, base.vertices[c.v1].position);
            println!(
                "invertir {k} ({:.1},{:.1})-({:.1},{:.1}) era {:?}: {v}",
                a.x, a.y, b.x, b.y, c.assignment
            );
        }
    }
}

/// Una linea por archivo: V/C, hallazgos locales y veredicto de `run_job` (camino de la app).
fn linea(nombre: &str, cp: &CreasePattern) {
    println!("--- {nombre}");
    println!("    {}", resumen(cp, &DiagnoseConfig::default()));
    figura(nombre, cp, None);
}

#[test]
#[ignore = "medida (minutos): el resto de archivos de patron del usuario por el camino de la app"]
fn otros_patrones_del_usuario() {
    // FOLD sueltos
    let fold_files = [
        (r"C:\Users\sergi\Downloads\crane.fold", "Downloads/crane.fold"),
        (
            r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0\genericman16.fold",
            "fold-255c3e0/genericman16.fold",
        ),
        (
            r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0\bookman.fold",
            "fold-255c3e0/bookman.fold",
        ),
        (
            r"C:\Users\sergi\OneDrive\Pictures\origami\fold\genericman16.fold",
            "fold(viejo)/genericman16.fold",
        ),
        (r"C:\Users\sergi\OneDrive\Pictures\origami\fold\hutao.fold", "fold(viejo)/hutao.fold"),
    ];
    for (path, nombre) in fold_files {
        if !solo(nombre) && std::env::var("SINFIGURA_SOLO").is_ok() {
            continue;
        }
        let text = std::fs::read_to_string(path).expect("fold");
        match formats::fold::from_fold(&text) {
            Ok(o) => match via_documento(&o.cp) {
                Ok(cp) => {
                    println!(
                        "{nombre}: vertices={} pliegues={}",
                        cp.vertices.len(),
                        cp.creases.len()
                    );
                    linea(nombre, &cp)
                }
                Err(e) => println!("--- {nombre}: documento FALLA: {e}"),
            },
            Err(e) => println!("--- {nombre}: from_fold FALLA: {e}"),
        }
    }
    // PNG originales
    for (f, nombre) in [
        ("6393e21bde2f38ae8719da00_GenericMan16.png", "GenericMan16.png"),
        ("6a7217b012d08a4fd799b072_BookmanCreasePattern.png", "BookmanCreasePattern.png"),
    ] {
        let bytes = std::fs::read(img_dir().join(f)).expect("png");
        match formats::raster_import::parse_png(&bytes) {
            Ok(o) => match via_documento(&o.cp) {
                Ok(cp) => {
                    println!("{nombre}: notas={:?}", o.notes);
                    linea(nombre, &cp)
                }
                Err(e) => println!("--- {nombre}: documento FALLA: {e}"),
            },
            Err(e) => println!("--- {nombre}: parse FALLA: {e}"),
        }
    }
    // proyectos guardados de la app
    if let Ok(rd) = std::fs::read_dir(proj_dir()) {
        for e in rd.flatten() {
            let (meta, proj) = (e.path().join("meta.json"), e.path().join("project.origami"));
            let (Ok(m), Ok(t)) = (std::fs::read_to_string(meta), std::fs::read_to_string(proj))
            else {
                continue;
            };
            let nombre =
                m.lines().find(|l| l.contains("\"name\"")).unwrap_or("").trim().to_string();
            let papelera = !m.contains("\"trashed_at\": null");
            match formats::project::load_project(&t) {
                Ok(f) => match f.document.to_crease_pattern() {
                    Ok(cp) => {
                        println!(
                            "proyecto {nombre} (papelera={papelera}): vertices={} pliegues={}",
                            cp.vertices.len(),
                            cp.creases.len()
                        );
                        linea(&format!("proyecto{nombre}"), &cp)
                    }
                    Err(e) => println!("--- proyecto {nombre}: planarizar FALLA: {e}"),
                },
                Err(e) => println!("--- proyecto {nombre}: carga FALLA: {e}"),
            }
        }
    }
    // SVG de hutao: tal cual y sin la linea DOCTYPE (solo en memoria)
    let svg =
        std::fs::read_to_string(img_dir().join("63f6f6353b61ea261d6bee40_hutao.svg")).unwrap();
    println!(
        "hutao.svg tal cual: {:?}",
        formats::svg_import::parse(&svg)
            .map(|o| (o.cp.vertices.len(), o.cp.creases.len(), o.notes.len()))
            .map_err(|e| e.to_string())
    );
    let sin_dtd: String = svg
        .lines()
        .filter(|l| !l.starts_with("<!DOCTYPE") && !l.trim_start().starts_with("\"http"))
        .collect::<Vec<_>>()
        .join("\n");
    println!(
        "hutao.svg sin DOCTYPE (memoria): {:?}",
        formats::svg_import::parse(&sin_dtd)
            .map(|o| (o.cp.vertices.len(), o.cp.creases.len(), o.notes))
            .map_err(|e| e.to_string())
    );
}
