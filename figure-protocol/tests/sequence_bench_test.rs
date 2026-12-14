//! BANCO de la secuencia de plegado: criterios de aceptacion y su evaluacion pura.
//!
//! Los tests de este bloque NO estan ignorados: parsean `fixtures/sequence_criteria.json` y
//! evaluan filas a mano. El banco que mide patrones (`#[ignore]`) va debajo.

use serde::Deserialize;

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
        let cause =
            if ok { String::new() } else { CAUSA_SIN_IDENTIFICAR.to_string() };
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
