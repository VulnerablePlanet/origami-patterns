//! BANCO de la secuencia de plegado: criterios de aceptacion y su evaluacion pura.
//!
//! Los tests de este bloque NO estan ignorados: parsean `fixtures/sequence_criteria.json` y
//! evaluan filas a mano. El banco que mide patrones (`#[ignore]`) va debajo.

use engine::cp::{CreaseAssignment, CreasePattern};
use engine::fold_track::{FoldTrack, FoldTrackParams, StageMode, TrackStatus};
use figure_protocol::{
    run_build, run_job_and_track_staged, BuildKind, BuildOutcome, BuildReason, FigureRequest,
    FigureVerdict, TrackRequest, PROTOCOL,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::Write;
use std::time::Instant;

#[derive(Debug, Deserialize)]
struct Criteria {
    objetivos: Objetivos,
}

#[derive(Debug, Deserialize)]
struct Objetivos {
    aproximado_max_pct: f64,
    estirado_p99_max: f64,
    tiempo_total_max_s: f64,
    tiempo_referencia_pliegues: u32,
    traspaso_max_sobre_linea_base: f64,
    barra_final_pct: f64,
    tolerancia_repeticion_rel: f64,
}

/// Lo que el informe dice de un objetivo incumplido cuando nadie ha medido su causa. NUNCA se
/// sustituye por una causa supuesta: la causa sale de una medicion o no sale.
const CAUSA_SIN_IDENTIFICAR: &str = "causa sin identificar";

/// Una fila del banco: lo que se midio de un patron, en las unidades de los criterios.
#[derive(Debug, Clone)]
struct Row {
    name: String,
    creases: u32,
    /// ¿Hay pista de plegado? Sin ella solo se puede juzgar la barra.
    has_track: bool,
    /// Donde acaba la barra (`arc` del ultimo fotograma, en %).
    bar_end_pct: f64,
    /// % de la barra en tramos aproximados.
    approx_pct: f64,
    /// Mayor estirado p99 de los tramos aproximados (0 si no hay).
    strain_p99: f64,
    /// % de fotogramas con traspaso.
    pen_pct: f64,
    /// El mismo dato en la linea base; `None` mientras no se haya medido.
    pen_baseline_pct: Option<f64>,
    /// Segundos de build + figura + pista, la primera vez.
    total_secs: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    Aproximado,
    Estirado,
    Tiempo,
    Traspaso,
    Barra,
}

#[derive(Debug, Clone, PartialEq)]
enum Status {
    Met,
    Unmet,
    /// No se puede juzgar todavia (p. ej. aun no hay linea base); NO es un incumplimiento.
    Pending(String),
}

/// El juicio de un objetivo sobre una fila. Un incumplimiento lleva SIEMPRE una causa (la
/// medida, o [`CAUSA_SIN_IDENTIFICAR`]) y las soluciones evaluadas (vacias hasta que alguien las
/// evalue con su coste y su riesgo).
#[derive(Debug, Clone)]
struct Finding {
    goal: Goal,
    measured: f64,
    target: f64,
    status: Status,
    cause: String,
    solutions: Vec<String>,
}

impl Finding {
    fn judge(goal: Goal, measured: f64, target: f64, ok: bool) -> Self {
        let status = if ok { Status::Met } else { Status::Unmet };
        let cause = if ok { String::new() } else { CAUSA_SIN_IDENTIFICAR.to_string() };
        Finding { goal, measured, target, status, cause, solutions: Vec::new() }
    }
}

/// Objetivo de tiempo para un patron de `creases` pliegues. REGLA: es PLANO. Los 120 s se
/// aprobaron «para ~500 pliegues» (`tiempo_referencia_pliegues`) y valen para cualquier tamano:
/// un patron de 4 000 pliegues no recibe mas segundos (eso lo aflojaria y premiaria el coste
/// super-lineal del rigido, que es justo lo que se investiga), y uno pequeno tampoco recibe
/// menos (seria inventar un objetivo que nadie aprobo). Lo que si se informa, sin juzgar, es
/// el tiempo por cada 100 pliegues, para comparar patrones lejos de la referencia.
fn time_goal_s(o: &Objetivos, _creases: u32) -> f64 {
    o.tiempo_total_max_s
}

/// Funcion PURA: juzga una fila contra los objetivos. Sin pista solo se puede juzgar la barra.
fn evaluate(row: &Row, o: &Objetivos) -> Vec<Finding> {
    let bar = Finding::judge(
        Goal::Barra,
        row.bar_end_pct,
        o.barra_final_pct,
        row.has_track && row.bar_end_pct >= o.barra_final_pct,
    );
    if !row.has_track {
        return vec![bar];
    }
    let time_goal = time_goal_s(o, row.creases);
    let mut pen = match row.pen_baseline_pct {
        Some(base) => {
            let limit = base + o.traspaso_max_sobre_linea_base;
            Finding::judge(Goal::Traspaso, row.pen_pct, limit, row.pen_pct <= limit)
        }
        None => Finding::judge(Goal::Traspaso, row.pen_pct, f64::NAN, true),
    };
    if row.pen_baseline_pct.is_none() {
        pen.status = Status::Pending("sin linea base de traspaso".to_string());
    }
    vec![
        Finding::judge(
            Goal::Aproximado,
            row.approx_pct,
            o.aproximado_max_pct,
            row.approx_pct <= o.aproximado_max_pct,
        ),
        Finding::judge(
            Goal::Estirado,
            row.strain_p99,
            o.estirado_p99_max,
            row.strain_p99 <= o.estirado_p99_max,
        ),
        Finding::judge(Goal::Tiempo, row.total_secs, time_goal, row.total_secs <= time_goal),
        pen,
        bar,
    ]
}

fn criteria() -> Criteria {
    serde_json::from_str(include_str!("fixtures/sequence_criteria.json"))
        .expect("el JSON de criterios parsea")
}

fn good_row() -> Row {
    Row {
        name: "ok".into(),
        creases: 500,
        has_track: true,
        bar_end_pct: 100.0,
        approx_pct: 10.0,
        strain_p99: 0.05,
        pen_pct: 2.0,
        pen_baseline_pct: Some(2.0),
        total_secs: 60.0,
    }
}

fn find(fs: &[Finding], goal: Goal) -> &Finding {
    fs.iter().find(|f| f.goal == goal).expect("hay hallazgo para el objetivo")
}

#[test]
fn el_json_de_criterios_parsea_con_los_valores_aprobados() {
    let o = criteria().objetivos;
    assert_eq!(o.aproximado_max_pct, 25.0);
    assert_eq!(o.estirado_p99_max, 0.10);
    assert_eq!(o.tiempo_total_max_s, 120.0);
    assert_eq!(o.tiempo_referencia_pliegues, 500);
    assert_eq!(o.traspaso_max_sobre_linea_base, 0.0);
    assert_eq!(o.barra_final_pct, 100.0);
    assert_eq!(o.tolerancia_repeticion_rel, 0.05);
}

#[test]
fn una_fila_buena_cumple_todos_los_objetivos() {
    let fs = evaluate(&good_row(), &criteria().objetivos);
    assert_eq!(fs.len(), 5);
    assert!(fs.iter().all(|f| f.status == Status::Met), "{fs:?}");
}

#[test]
fn cada_objetivo_incumplido_exige_una_causa_y_nunca_la_inventa() {
    // Bookman, tal como se conoce de antemano: todo aproximado y estirado 0,35.
    let row = Row { approx_pct: 100.0, strain_p99: 0.35, ..good_row() };
    let fs = evaluate(&row, &criteria().objetivos);
    let unmet: Vec<_> = fs.iter().filter(|f| f.status == Status::Unmet).collect();
    assert_eq!(unmet.len(), 2, "{fs:?}");
    for f in &unmet {
        assert_eq!(f.cause, CAUSA_SIN_IDENTIFICAR, "{f:?}");
        assert!(f.solutions.is_empty(), "sin soluciones evaluadas todavia: {f:?}");
    }
    assert_eq!(find(&fs, Goal::Aproximado).measured, 100.0);
    assert_eq!(find(&fs, Goal::Estirado).measured, 0.35);
    // y los demas siguen cumplidos
    assert_eq!(find(&fs, Goal::Tiempo).status, Status::Met);
}

#[test]
fn el_objetivo_de_tiempo_no_se_afloja_con_el_tamano() {
    let o = criteria().objetivos;
    for creases in [10, 500, 1_481, 4_018] {
        assert_eq!(time_goal_s(&o, creases), 120.0, "{creases} pliegues");
    }
    let big = Row { creases: 4_018, total_secs: 130.0, ..good_row() };
    assert_eq!(find(&evaluate(&big, &o), Goal::Tiempo).status, Status::Unmet);
    let ok = Row { creases: 4_018, total_secs: 110.0, ..good_row() };
    assert_eq!(find(&evaluate(&ok, &o), Goal::Tiempo).status, Status::Met);
}

#[test]
fn el_traspaso_se_compara_con_la_linea_base_y_sin_ella_queda_pendiente() {
    let o = criteria().objetivos;
    let peor = Row { pen_pct: 3.5, pen_baseline_pct: Some(3.0), ..good_row() };
    assert_eq!(find(&evaluate(&peor, &o), Goal::Traspaso).status, Status::Unmet);
    let igual = Row { pen_pct: 3.0, pen_baseline_pct: Some(3.0), ..good_row() };
    assert_eq!(find(&evaluate(&igual, &o), Goal::Traspaso).status, Status::Met);
    let sin = Row { pen_pct: 3.0, pen_baseline_pct: None, ..good_row() };
    assert!(matches!(find(&evaluate(&sin, &o), Goal::Traspaso).status, Status::Pending(_)));
}

#[test]
fn la_barra_que_no_llega_al_cien_o_sin_pista_es_fallo() {
    let o = criteria().objetivos;
    let corta = Row { bar_end_pct: 99.0, ..good_row() };
    assert_eq!(find(&evaluate(&corta, &o), Goal::Barra).status, Status::Unmet);
    let sin_pista = Row { has_track: false, bar_end_pct: 0.0, ..good_row() };
    let fs = evaluate(&sin_pista, &o);
    assert_eq!(fs.len(), 1, "sin pista solo se puede juzgar la barra: {fs:?}");
    assert_eq!(find(&fs, Goal::Barra).status, Status::Unmet);
}

// ---------------------------------------------------------------- piezas puras (sin tests aun)

/// Hash FNV-1a de 64 bits en hexadecimal: identifica el archivo del corpus en el informe sin
/// copiarlo (los patrones son de terceros y no entran en el repo).
fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// % de la barra en tramos aproximados: Σ `arc[frame_last] − arc[frame_first]` (lo mismo que
/// pinta la barra).
fn approx_share_pct(arc: &[f32], segments: &[(u32, u32)]) -> f64 {
    let at = |k: u32| f64::from(arc.get(k as usize).copied().unwrap_or(0.0));
    segments.iter().fold(0.0, |acc, &(first, last)| acc + at(last) - at(first)) * 100.0
}

/// Los `.fold` del corpus, ordenados; `solo` (lista separada por comas de nombres sin
/// extension) filtra. Anadir un patron al directorio lo anade al banco sin tocar codigo.
fn select_fold_files(mut names: Vec<String>, solo: Option<&str>) -> Vec<String> {
    names.retain(|n| n.ends_with(".fold") && !n.ends_with(".meta.json"));
    if let Some(solo) = solo {
        let want: Vec<&str> = solo.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        names.retain(|n| want.contains(&n.trim_end_matches(".fold")));
    }
    names.sort();
    names
}

/// Una arista de la malla con su alargamiento respecto del papel y la cara que la contiene.
#[derive(Debug, Clone, PartialEq)]
struct EdgeStrain {
    a: u32,
    b: u32,
    face: u32,
    strain: f64,
}

/// Alargamiento relativo de CADA arista distinta de la malla en un fotograma: |largo 3D − largo
/// en el papel| / largo en el papel. (Es el respecto-del-papel, no el «estirado propio» del
/// motor, que descuenta el escalon de grosor: sirve para localizar DONDE se concentra.)
fn edge_strains(
    paper: &[[f32; 2]],
    frame: &[f32],
    tris: &[[u32; 3]],
    tri_face: &[u32],
) -> Vec<EdgeStrain> {
    let mut seen: BTreeMap<(u32, u32), EdgeStrain> = BTreeMap::new();
    for (t, tri) in tris.iter().enumerate() {
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let (a, b) = (tri[i].min(tri[j]), tri[i].max(tri[j]));
            seen.entry((a, b)).or_insert_with(|| {
                let (pa, pb) = (paper[a as usize], paper[b as usize]);
                let rest = f64::from(pa[0] - pb[0]).hypot(f64::from(pa[1] - pb[1]));
                let d = |k: usize| f64::from(frame[3 * b as usize + k] - frame[3 * a as usize + k]);
                let now = (d(0).powi(2) + d(1).powi(2) + d(2).powi(2)).sqrt();
                let strain = if rest > 0.0 { (now - rest).abs() / rest } else { 0.0 };
                EdgeStrain { a, b, face: tri_face.get(t).copied().unwrap_or(0), strain }
            });
        }
    }
    seen.into_values().collect()
}

/// Las `k` aristas que mas se alargan, de mayor a menor.
fn worst_edges(
    paper: &[[f32; 2]],
    frame: &[f32],
    tris: &[[u32; 3]],
    tri_face: &[u32],
    k: usize,
) -> Vec<EdgeStrain> {
    let mut all = edge_strains(paper, frame, tris, tri_face);
    all.sort_by(|x, y| y.strain.total_cmp(&x.strain));
    all.truncate(k);
    all
}

/// El motivo explicito de que una fase pare por tiempo.
fn limit_reason(phase: &str, secs: f64, limit_s: f64) -> String {
    format!("limite de {limit_s:.0} s superado en la fase {phase} ({secs:.1} s); no es un fallo del patron")
}

// ---------------------------------------------------------------- piezas puras del banco

#[test]
fn el_hash_del_archivo_es_fnv1a_64_conocido() {
    assert_eq!(fnv1a_hex(b""), "cbf29ce484222325");
    assert_eq!(fnv1a_hex(b"a"), "af63dc4c8601ec8c");
    assert_ne!(fnv1a_hex(b"ab"), fnv1a_hex(b"ba"));
}

#[test]
fn el_porcentaje_aproximado_suma_el_arco_de_cada_tramo() {
    let arc = [0.0f32, 0.25, 0.5, 0.75, 1.0];
    assert_eq!(approx_share_pct(&arc, &[]), 0.0);
    assert!((approx_share_pct(&arc, &[(1, 2)]) - 25.0).abs() < 1e-9);
    // dos tramos: 25 % + 50 %
    assert!((approx_share_pct(&arc, &[(1, 2), (2, 4)]) - 75.0).abs() < 1e-9);
    // un tramo que ocupa toda la barra (Bookman, todo aproximado)
    assert!((approx_share_pct(&arc, &[(0, 4)]) - 100.0).abs() < 1e-9);
}

#[test]
fn el_corpus_son_los_fold_ordenados_y_solo_filtra_por_nombre_sin_codigo_nuevo() {
    let names: Vec<String> =
        ["b.fold", "notas.txt", "a.fold", "c.fold", "x.meta.json"].map(String::from).to_vec();
    assert_eq!(select_fold_files(names.clone(), None), ["a.fold", "b.fold", "c.fold"]);
    assert_eq!(select_fold_files(names.clone(), Some("c,a")), ["a.fold", "c.fold"]);
    assert!(select_fold_files(names, Some("zzz")).is_empty());
}

#[test]
fn el_estirado_se_localiza_en_la_arista_y_la_cara_que_lo_causan() {
    // Triangulo del papel (0,0) (1,0) (0,1) con el nodo 1 llevado a x = 1,5: SOLO la arista
    // 0-1 se alarga (50 %), la 0-2 queda igual y la 1-2 cambia de largo de 1,414 a 1,118.
    let paper = [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]];
    let frame = [0.0f32, 0.0, 0.0, 1.5, 0.0, 0.0, 0.0, 1.0, 0.0];
    let top = worst_edges(&paper, &frame, &[[0, 1, 2]], &[7], 2);
    assert_eq!(top.len(), 2);
    assert_eq!((top[0].a, top[0].b, top[0].face), (0, 1, 7));
    assert!((top[0].strain - 0.5).abs() < 1e-6, "{top:?}");
    assert!(top[0].strain >= top[1].strain);
    // sin deformar: nada que localizar
    let rest = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    assert!(worst_edges(&paper, &rest, &[[0, 1, 2]], &[7], 3).iter().all(|e| e.strain < 1e-6));
    // una arista compartida por dos triangulos se cuenta UNA vez
    let two = worst_edges(
        &[[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
        &[0.0f32, 0.0, 0.0, 1.5, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0],
        &[[0, 1, 2], [1, 3, 2]],
        &[7, 8],
        10,
    );
    assert_eq!(two.len(), 5, "5 aristas distintas: {two:?}");
}

#[test]
fn el_limite_superado_dice_la_fase_los_segundos_y_el_tope() {
    let why = limit_reason("build", 61.7, 60.0);
    assert!(why.contains("build") && why.contains("61.7") && why.contains("60"), "{why}");
    assert!(why.contains("limite"), "debe decir que es un limite: {why}");
}

// ---------------------------------------------------------------- el banco (#[ignore])
//
// ```text
// ORIGAMI_FOLD_DIR=<carpeta con .fold> [SECUENCIA_SOLO=crane,hutao] [SECUENCIA_OUT=informe.jsonl] \
//   [SECUENCIA_LIMITE_S=900] [SECUENCIA_SIN_BUILD=1] [SECUENCIA_BASE=base.jsonl] \
//   cargo test -p figure-protocol --profile ci --test sequence_bench_test -- --ignored --nocapture
// ```
//
// Sin `ORIGAMI_FOLD_DIR` escribe «OMITIDO» y sale: NO hereda ninguna ruta personal. Cada patron
// se mide con `run_build` (¿lo veta el rigido?) y `run_job_and_track_staged` en modo `Auto`, como
// la app. `SECUENCIA_LIMITE_S` (900 por defecto) es el tope de CADA fase: si se supera, la fila
// lo dice con su motivo y NO se confunde con un fallo del patron (el Miura de libro y los 12x12
// pueden tardar minutos). Los tiempos no son bit a bit: se comparan dentro de
// `tolerancia_repeticion_rel` (informativo). `SECUENCIA_BASE` es un JSONL anterior del que sale
// la linea base de traspaso.

/// Fotogramas del tramo que se miden para localizar el estirado (tope de coste por tramo).
const CONCENTRATION_SAMPLES: usize = 48;
/// Alargamiento (respecto del papel) desde el que una arista cuenta como estirada al localizar.
const CONCENTRATION_THRESHOLD: f64 = 0.10;

/// Que se pudo medir de un patron.
enum Outcome {
    Measured(Box<Measured>),
    /// No hay fila de metricas, con su motivo explicito.
    Omitted {
        name: String,
        reason: String,
    },
}

struct Measured {
    row: Row,
    hash: String,
    build_status: String,
    vetoed: bool,
    build_secs: Option<f64>,
    figure_secs: f64,
    track_secs: f64,
    track_status: String,
    stages: u32,
    work_units: u64,
    strain_motion_p99_max: f64,
    pen_in_approx_pct: f64,
    pen_out_approx_pct: f64,
    approx: Vec<serde_json::Value>,
    notes: Vec<String>,
}

fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// Donde se concentra el estirado de un tramo aproximado: en el fotograma interior donde mas se
/// alarga una arista (de una muestra acotada), las aristas peores, que parte de la malla esta
/// por encima del umbral y cuantas caras distintas la forman.
fn concentration(track: &FoldTrack, first: u32, last: u32) -> serde_json::Value {
    let (first, last) = (first as usize + 1, (last as usize).saturating_sub(1));
    if first > last || last >= track.frame_count() {
        return serde_json::Value::Null;
    }
    let step = ((last - first + 1) / CONCENTRATION_SAMPLES).max(1);
    let mut best: Option<(usize, Vec<EdgeStrain>)> = None;
    for k in (first..=last).step_by(step) {
        let all = edge_strains(&track.paper, track.frame(k), &track.triangles, &track.tri_face);
        let max = all.iter().map(|e| e.strain).fold(0.0, f64::max);
        if best.as_ref().is_none_or(|(_, b)| max > b.iter().map(|e| e.strain).fold(0.0, f64::max)) {
            best = Some((k, all));
        }
    }
    let Some((k, all)) = best else { return serde_json::Value::Null };
    let over: Vec<&EdgeStrain> =
        all.iter().filter(|e| e.strain > CONCENTRATION_THRESHOLD).collect();
    let mut faces: Vec<u32> = over.iter().map(|e| e.face).collect();
    faces.sort_unstable();
    faces.dedup();
    let mut worst = all.clone();
    worst.sort_by(|a, b| b.strain.total_cmp(&a.strain));
    worst.truncate(3);
    serde_json::json!({
        "frame": k,
        "edges": all.len(),
        "edges_over_threshold": over.len(),
        "faces_over_threshold": faces.len(),
        "worst": worst.iter().map(|e| serde_json::json!({
            "a": e.a, "b": e.b, "face": e.face, "strain": e.strain
        })).collect::<Vec<_>>(),
    })
}

fn measure(
    name: &str,
    bytes: &[u8],
    limit_s: f64,
    skip_build: bool,
    baseline: &BTreeMap<String, f64>,
) -> Outcome {
    let text = String::from_utf8_lossy(bytes);
    let cp: CreasePattern = match formats::fold::from_fold(&text) {
        Ok(i) => i.cp,
        Err(e) => {
            return Outcome::Omitted { name: name.into(), reason: format!("no importa: {e:?}") }
        }
    };
    let mut notes = Vec::new();

    // 1. build: ¿lo veta el rigido?
    let (build_status, vetoed, build_secs) = if skip_build {
        ("omitido (SECUENCIA_SIN_BUILD)".to_string(), false, None)
    } else {
        // Mismo convenio de objetivos que `compute_build` (±0,99·π): sin el, la pista
        // `SolveFailed` no se aplica y la sesion repite el solver rigido.
        let mut b = cp.clone();
        for c in b.creases.iter_mut() {
            match c.assignment {
                CreaseAssignment::Mountain => c.target_fold_angle = -0.99 * std::f64::consts::PI,
                CreaseAssignment::Valley => c.target_fold_angle = 0.99 * std::f64::consts::PI,
                _ => {}
            }
        }
        let t = Instant::now();
        let out = run_build(b, BuildKind::Rigid, &|| t.elapsed().as_secs_f64() < limit_s);
        let secs = t.elapsed().as_secs_f64();
        match out {
            None => {
                let why = limit_reason("build", secs, limit_s);
                notes.push(why.clone());
                (why, false, Some(secs))
            }
            Some(BuildOutcome::Ready { .. }) => {
                ("rigido: pliega (1 GDL)".into(), false, Some(secs))
            }
            Some(BuildOutcome::Physics { reason: BuildReason::NotRigid, .. }) => {
                ("no rigido: se pliega por fisica".into(), false, Some(secs))
            }
            Some(BuildOutcome::Physics { .. }) => ("fisica".into(), false, Some(secs)),
            Some(BuildOutcome::Invalid { .. }) => (
                "VETADO por el rigido: reabre la decision del veto rigido".into(),
                true,
                Some(secs),
            ),
            Some(BuildOutcome::Failed(m)) => (format!("fallo: {m}"), false, Some(secs)),
        }
    };

    // 2. figura + pista por etapas, como la app.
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
    let mut figure_secs = 0.0;
    let out = run_job_and_track_staged(
        &req,
        |_| figure_secs = t0.elapsed().as_secs_f64(),
        |_| {},
        |_, _| {},
        || t0.elapsed().as_secs_f64() < limit_s,
    );
    let total_track = t0.elapsed().as_secs_f64();
    let Some(out) = out else {
        return Outcome::Omitted {
            name: name.into(),
            reason: limit_reason("figura+pista", total_track, limit_s),
        };
    };
    let figure = matches!(out.report.verdict, FigureVerdict::Figure(_));
    let track = out.track.as_ref();
    let mut row = Row {
        name: name.into(),
        creases: cp.creases.len() as u32,
        has_track: track.is_some(),
        bar_end_pct: 0.0,
        approx_pct: 0.0,
        strain_p99: 0.0,
        pen_pct: 0.0,
        pen_baseline_pct: baseline.get(name).copied(),
        total_secs: build_secs.unwrap_or(0.0) + total_track,
    };
    let mut m = Measured {
        row: row.clone(),
        hash: fnv1a_hex(bytes),
        build_status,
        vetoed,
        build_secs,
        figure_secs,
        track_secs: total_track - figure_secs,
        track_status: if figure {
            "sin pista".into()
        } else {
            "NO PLIEGA PLANO (sin figura)".into()
        },
        stages: 0,
        work_units: 0,
        strain_motion_p99_max: 0.0,
        pen_in_approx_pct: 0.0,
        pen_out_approx_pct: 0.0,
        approx: Vec::new(),
        notes,
    };
    if let Some(t) = track {
        let met = &t.metrics;
        m.track_status = match &t.status {
            TrackStatus::Complete => "completa".into(),
            s => format!("{s:?}"),
        };
        // La barra: en una pista completa es el `arc` del ultimo fotograma; en una parcial solo
        // cubre desde `t_reached`.
        row.bar_end_pct = match t.status {
            TrackStatus::Complete => t.arc.last().map_or(0.0, |a| f64::from(*a) * 100.0),
            _ => (1.0 - f64::from(met.t_reached)) * 100.0,
        };
        let segs: Vec<(u32, u32)> =
            met.approximate.iter().map(|a| (a.frame_first, a.frame_last)).collect();
        row.approx_pct = approx_share_pct(&t.arc, &segs);
        row.strain_p99 = met.approximate.iter().map(|a| a.strain_p99).fold(0.0, f64::max);
        let frames = t.frame_count().max(1);
        row.pen_pct = f64::from(met.pen_frames) / frames as f64 * 100.0;
        // traspaso dentro y fuera de los tramos aproximados
        let in_seg = |k: usize| segs.iter().any(|&(f, l)| (f as usize..=l as usize).contains(&k));
        let pen_at = |k: usize| t.pen_offsets.get(k + 1) > t.pen_offsets.get(k);
        let (mut pin, mut nin, mut pout, mut nout) = (0usize, 0usize, 0usize, 0usize);
        for k in 0..t.frame_count() {
            let inside = in_seg(k);
            let pen = !t.pen_offsets.is_empty() && pen_at(k);
            if inside {
                nin += 1;
                pin += usize::from(pen);
            } else {
                nout += 1;
                pout += usize::from(pen);
            }
        }
        let pct = |a: usize, b: usize| if b == 0 { 0.0 } else { a as f64 / b as f64 * 100.0 };
        m.pen_in_approx_pct = pct(pin, nin);
        m.pen_out_approx_pct = pct(pout, nout);
        if let Some(prefix) = std::env::var_os("SPIKE_VOLCADO") {
            spike_dump(t, &std::path::PathBuf::from(prefix));
        }
        m.stages = met.stages;
        m.work_units = met.work_units;
        m.strain_motion_p99_max = met.strain_motion_p99_max;
        for a in &met.approximate {
            m.approx.push(serde_json::json!({
                "stage": a.stage,
                "stages": a.stages,
                "op": format!("{:?}", a.op),
                "creases": a.creases.len(),
                "faces": a.faces.len(),
                "kind": format!("{:?}", a.kind),
                "by_face": a.by_face,
                "strain_p99": a.strain_p99,
                "disp_max": a.disp_max,
                "physical_units": a.physical_units,
                "bar_pct": approx_share_pct(&t.arc, &[(a.frame_first, a.frame_last)]),
                "where": concentration(t, a.frame_first, a.frame_last),
            }));
        }
    }
    m.row = row;
    Outcome::Measured(Box::new(m))
}

/// SPIKE (no se fusiona): vuelca la pista entera, `prefijo.json` (malla, hitos, tramos, barra,
/// traspaso marcado) y `prefijo.f32` (los fotogramas, f32 little-endian), para mirarla fuera.
fn spike_dump(t: &FoldTrack, prefix: &std::path::Path) {
    let met = &t.metrics;
    let meta = serde_json::json!({
        "diagonal": t.diagonal,
        "nodes": t.node_count(),
        "frames": t.frame_count(),
        "paper": t.paper,
        "triangles": t.triangles,
        "tri_face": t.tri_face,
        "fold_t": t.fold_t,
        "arc": t.arc,
        "pen_offsets": t.pen_offsets,
        "pen_tris": t.pen_tris,
        "milestones": met.milestones.iter().map(|m| serde_json::json!({
            "index": m.index, "frame": m.frame, "u": m.u, "t": m.t, "folded": m.folded,
            "op": format!("{:?}", m.op), "creases": m.creases.len(),
        })).collect::<Vec<_>>(),
        "approximate": met.approximate.iter().map(|a| serde_json::json!({
            "stage": a.stage, "frame_first": a.frame_first, "frame_last": a.frame_last,
            "op": format!("{:?}", a.op), "strain_p99": a.strain_p99,
        })).collect::<Vec<_>>(),
    });
    let mut p = prefix.as_os_str().to_owned();
    p.push(".json");
    std::fs::write(&p, meta.to_string()).expect("volcado json");
    let mut p = prefix.as_os_str().to_owned();
    p.push(".f32");
    let bytes: Vec<u8> = t.frames.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&p, bytes).expect("volcado f32");
}

fn baseline_from(path: Option<std::ffi::OsString>) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    let Some(path) = path else { return out };
    for line in std::fs::read_to_string(path).unwrap_or_default().lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        if let (Some(n), Some(p)) = (v["name"].as_str(), v["pen_pct"].as_f64()) {
            out.insert(n.to_string(), p);
        }
    }
    out
}

fn findings_text(fs: &[Finding]) -> String {
    let unmet: Vec<String> = fs
        .iter()
        .filter(|f| f.status == Status::Unmet)
        .map(|f| {
            let sol = if f.solutions.is_empty() {
                "soluciones sin evaluar".to_string()
            } else {
                f.solutions.join("; ")
            };
            format!("{:?} {:.3} vs {:.3} ({}; {sol})", f.goal, f.measured, f.target, f.cause)
        })
        .collect();
    if unmet.is_empty() {
        "ninguno".into()
    } else {
        unmet.join(" / ")
    }
}

const TABLE_HEADER: &str = "| patron | pliegues | hash | veto rigido | pista | barra % | aprox % (etapas) | estirado p99 | traspaso % (dentro/fuera aprox) | build s | figura s | pista s | total s | unidades | objetivos incumplidos |\n|---|---:|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|";

#[test]
#[ignore = "banco (minutos): mide el corpus de ORIGAMI_FOLD_DIR"]
fn banco_de_la_secuencia_de_plegado() {
    let Some(dir) = std::env::var_os("ORIGAMI_FOLD_DIR") else {
        eprintln!("OMITIDO: falta ORIGAMI_FOLD_DIR (el banco no hereda ninguna ruta personal)");
        return;
    };
    let objetivos = criteria().objetivos;
    let limit_s = env_f64("SECUENCIA_LIMITE_S", 900.0);
    let skip_build = std::env::var_os("SECUENCIA_SIN_BUILD").is_some();
    let baseline = baseline_from(std::env::var_os("SECUENCIA_BASE"));
    let solo = std::env::var("SECUENCIA_SOLO").ok();
    let names: Vec<String> = std::fs::read_dir(&dir)
        .expect("ORIGAMI_FOLD_DIR legible")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    let files = select_fold_files(names, solo.as_deref());
    let mut jsonl = std::env::var_os("SECUENCIA_OUT").map(|p| {
        std::fs::OpenOptions::new().create(true).append(true).open(p).expect("SECUENCIA_OUT")
    });

    println!("{TABLE_HEADER}");
    for file in &files {
        let name = file.trim_end_matches(".fold");
        let bytes = std::fs::read(std::path::Path::new(&dir).join(file)).expect("FOLD legible");
        let line = match measure(name, &bytes, limit_s, skip_build, &baseline) {
            Outcome::Omitted { name, reason } => {
                println!("| {name} | OMITIDO: {reason} |");
                serde_json::json!({ "name": name, "omitted": reason })
            }
            Outcome::Measured(m) => {
                let fs = evaluate(&m.row, &objetivos);
                let r = &m.row;
                println!(
                    "| {} | {} | {} | {} | {} | {:.1} | {:.1} ({}/{}) | {:.3} | {:.1} ({:.1}/{:.1}) | {} | {:.1} | {:.1} | {:.1} | {} | {} |",
                    r.name,
                    r.creases,
                    m.hash,
                    if m.vetoed { "VETADO" } else { "no" },
                    m.track_status,
                    r.bar_end_pct,
                    r.approx_pct,
                    m.approx.len(),
                    m.stages,
                    r.strain_p99,
                    r.pen_pct,
                    m.pen_in_approx_pct,
                    m.pen_out_approx_pct,
                    m.build_secs.map_or("-".to_string(), |s| format!("{s:.1}")),
                    m.figure_secs,
                    m.track_secs,
                    r.total_secs,
                    m.work_units,
                    findings_text(&fs),
                );
                println!("  build: {}", m.build_status);
                for n in &m.notes {
                    println!("  nota: {n}");
                }
                for a in &m.approx {
                    println!("  tramo aproximado: {a}");
                }
                serde_json::json!({
                    "name": r.name,
                    "hash": m.hash,
                    "creases": r.creases,
                    "rigid_veto": m.vetoed,
                    "build_status": m.build_status,
                    "track_status": m.track_status,
                    "bar_end_pct": r.bar_end_pct,
                    "approx_pct": r.approx_pct,
                    "stages": m.stages,
                    "approx_stages": m.approx.len(),
                    "strain_p99": r.strain_p99,
                    "strain_motion_p99_max": m.strain_motion_p99_max,
                    "pen_pct": r.pen_pct,
                    "pen_in_approx_pct": m.pen_in_approx_pct,
                    "pen_out_approx_pct": m.pen_out_approx_pct,
                    "build_secs": m.build_secs,
                    "figure_secs": m.figure_secs,
                    "track_secs": m.track_secs,
                    "total_secs": r.total_secs,
                    "work_units": m.work_units,
                    "approx": m.approx,
                    "findings": fs.iter().map(|f| serde_json::json!({
                        "goal": format!("{:?}", f.goal),
                        "measured": f.measured,
                        "target": f.target,
                        "status": format!("{:?}", f.status),
                        "cause": f.cause,
                        "solutions": f.solutions,
                    })).collect::<Vec<_>>(),
                })
            }
        };
        if let Some(out) = jsonl.as_mut() {
            writeln!(out, "{line}").expect("escribe el JSONL");
        }
    }
    if files.is_empty() {
        println!("| (sin filas) | OMITIDO: ningun .fold coincide en el directorio |");
    }
}
