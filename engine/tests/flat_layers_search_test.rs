//! Tests de la búsqueda, el estado y el job de `engine::flat_layers` (lote F1-D, tareas
//! 1D.1-1D.5): `guess_vars`/`solve` como máquina de estados con tope determinista,
//! pilas por celda, `solve_flat_layers` y `FlatLayerJob::step`.
//!
//! Los fixtures son pequeños y a mano (libro, cuadrado en cuatro, tiras plegadas); los
//! patrones generados (waterbomb, Miura) y el contraste con el JS de Flat-Folder viven en
//! `formats/tests/flat_layers_job_test.rs`.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_diagnosis::flat_frame;
use engine::flat_layers::constraints::{for_each_transitivity, ConstraintType, Constraints};
use engine::flat_layers::job::{
    solve_flat_layers, FlatLayerJob, FlatLayers, JobStatus, LayerError, LayerParams, LayerPhase,
    Unsatisfiability,
};
use engine::flat_layers::solver::{
    marks_of_cp, prepare, seed_assignment, solve, EdgeMark, GuessStatus, GuessVars, Inference,
    LayerProblem, LayerSearch, Propagator, PropagatorMemory,
};
use engine::flat_layers::state::{LayerState, StateError};
use engine::flat_layers::{build_overlay, FlatInput, OverlayGraph};
use engine::fold_state::{FoldFrame, FoldState};
use engine::layer_order::{count_valid_layer_orders, exact_layer_order, flat_state_check};
use nalgebra::{Point2, Point3};
use std::f64::consts::PI;

use CreaseAssignment::{Border, Mountain, Valley};

fn vertex(x: f64, y: f64, boundary: bool) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: boundary }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease { v0, v1, assignment, target_fold_angle: 0.0 }
}

// ----------------------------------------------------------------------------- fixtures

/// Cuadrado 2x2 con rectas x=1 e y=1; `center` = (izquierda, derecha, abajo, arriba).
fn quarter(center: [CreaseAssignment; 4]) -> CreasePattern {
    let mut vertices = Vec::new();
    for j in 0..3 {
        for i in 0..3 {
            let boundary = i == 0 || i == 2 || j == 0 || j == 2;
            vertices.push(vertex(i as f64, j as f64, boundary));
        }
    }
    let id = |i: usize, j: usize| 3 * j + i;
    let mut creases = Vec::new();
    for j in 0..3 {
        for i in 0..2 {
            let a = if j != 1 {
                Border
            } else if i == 0 {
                center[0]
            } else {
                center[1]
            };
            creases.push(crease(id(i, j), id(i + 1, j), a));
        }
    }
    for i in 0..3 {
        for j in 0..2 {
            let a = if i != 1 {
                Border
            } else if j == 0 {
                center[2]
            } else {
                center[3]
            };
            creases.push(crease(id(i, j), id(i, j + 1), a));
        }
    }
    let faces = vec![
        Face { vertices: vec![id(0, 0), id(1, 0), id(1, 1), id(0, 1)] },
        Face { vertices: vec![id(1, 0), id(2, 0), id(2, 1), id(1, 1)] },
        Face { vertices: vec![id(1, 1), id(2, 1), id(2, 2), id(1, 2)] },
        Face { vertices: vec![id(0, 1), id(1, 1), id(1, 2), id(0, 2)] },
    ];
    CreasePattern { vertices, creases, faces }
}

/// 3 montañas y 1 valle: plegable plano, todo se asigna en la preparación.
fn quarter_fold() -> CreasePattern {
    quarter([Mountain, Valley, Mountain, Mountain])
}

/// Dos montañas y dos valles seguidos en el centro: insatisfacible (taco-taco).
fn quarter_two_two() -> CreasePattern {
    quarter([Valley, Valley, Mountain, Mountain])
}

/// Las cuatro montañas (el molinete): satisfacible, con una componente libre.
fn quarter_pinwheel() -> CreasePattern {
    quarter([Mountain, Mountain, Mountain, Mountain])
}

fn book() -> CreasePattern {
    let vertices = vec![
        vertex(0.0, 0.0, true),
        vertex(0.5, 0.0, true),
        vertex(1.0, 0.0, true),
        vertex(1.0, 1.0, true),
        vertex(0.5, 1.0, true),
        vertex(0.0, 1.0, true),
    ];
    let creases = vec![
        crease(0, 1, Border),
        crease(1, 2, Border),
        crease(2, 3, Border),
        crease(3, 4, Border),
        crease(4, 5, Border),
        crease(5, 0, Border),
        crease(1, 4, Valley),
    ];
    let faces = vec![Face { vertices: vec![0, 1, 4, 5] }, Face { vertices: vec![1, 2, 3, 4] }];
    CreasePattern { vertices, creases, faces }
}

/// Tira [0,length]x[0,1] con pliegues de `(x abajo, x arriba, asignación)`, de izquierda a
/// derecha y sin cruzarse. Las caras son los tramos entre pliegues.
fn strip(length: f64, folds: &[(f64, f64, CreaseAssignment)]) -> CreasePattern {
    let n = folds.len();
    let mut bottom = vec![0.0];
    let mut top = vec![0.0];
    for f in folds {
        bottom.push(f.0);
        top.push(f.1);
    }
    bottom.push(length);
    top.push(length);
    let mut vertices = Vec::new();
    for x in &bottom {
        vertices.push(vertex(*x, 0.0, true));
    }
    for x in &top {
        vertices.push(vertex(*x, 1.0, true));
    }
    let b = |i: usize| i;
    let t = |i: usize| n + 2 + i;
    let mut creases = Vec::new();
    for i in 0..=n {
        creases.push(crease(b(i), b(i + 1), Border));
        creases.push(crease(t(i), t(i + 1), Border));
    }
    creases.push(crease(b(0), t(0), Border));
    creases.push(crease(b(n + 1), t(n + 1), Border));
    for (i, f) in folds.iter().enumerate() {
        creases.push(crease(b(i + 1), t(i + 1), f.2));
    }
    let faces = (0..=n).map(|i| Face { vertices: vec![b(i), b(i + 1), t(i + 1), t(i)] }).collect();
    CreasePattern { vertices, creases, faces }
}

/// Z de tres paneles iguales: las tres caras en una sola celda.
fn z_fold() -> CreasePattern {
    strip(3.0, &[(1.0, 1.0, Valley), (2.0, 2.0, Mountain)])
}

/// La tira enrollada en espiral del test de `layer_order` (paneles de anchos 1, 0.5 y 1.5).
fn spiral() -> CreasePattern {
    strip(3.0, &[(1.0, 1.0, Valley), (1.5, 1.5, Mountain)])
}

/// Dos pliegues sin pasar por M/V: marcas «otra cosa», para dejar TODO por adivinar.
fn unseeded(cp: &CreasePattern) -> Vec<EdgeMark> {
    vec![EdgeMark::Other; cp.creases.len()]
}

// ----------------------------------------------------------------- utilidades de prueba

struct Pipeline {
    graph: OverlayGraph,
    problem: LayerProblem,
    input: FlatInput,
    flipped: Vec<bool>,
}

fn pipeline(cp: &CreasePattern) -> Pipeline {
    let frame = flat_frame(cp, 1e-7).unwrap_or_else(|d| panic!("sin frame: {:?}", d.issues));
    let input = FlatInput::from_cp(cp, &frame);
    let graph = build_overlay(&input).unwrap_or_else(|e| panic!("sin overlay: {e:?}"));
    let problem = LayerProblem::build(&graph).unwrap_or_else(|e| panic!("sin problema: {e:?}"));
    Pipeline { graph, problem, input, flipped: frame.face_flipped.clone() }
}

/// ¿La asignación completa `ba` cumple TODAS las restricciones (incluida la transitividad
/// sin reducir)? Independiente del solver: usa solo `infer` y las listas de restricciones.
fn satisfies(p: &Pipeline, ba: &[u8]) -> bool {
    let pr = Propagator::new(&p.graph, &p.problem);
    let c: &Constraints = &p.problem.constraints;
    let mut forced = Vec::new();
    for ty in
        [ConstraintType::TacoTaco, ConstraintType::TacoTortilla, ConstraintType::TortillaTortilla]
    {
        let n = match ty {
            ConstraintType::TacoTaco => c.taco_taco.len(),
            ConstraintType::TacoTortilla => c.taco_tortilla.len(),
            _ => c.tortilla_tortilla.len(),
        };
        for k in 0..n {
            match pr.infer(ty, c.faces(ty, k), ba, &mut forced) {
                Ok(Inference::Conflict) | Err(_) => return false,
                Ok(_) => {}
            }
        }
    }
    let mut ok = true;
    for_each_transitivity(&p.problem.bf, &p.graph, None, |a, b, c3| {
        if !matches!(
            pr.infer(ConstraintType::Transitivity, &[a, b, c3], ba, &mut forced),
            Ok(Inference::Dead | Inference::Alive | Inference::Forced)
        ) {
            ok = false;
        }
    });
    ok
}

/// Cuántas asignaciones de las variables libres (las de las componentes 1..) cumplen todo,
/// por fuerza bruta sobre `2^n` (n pequeño).
fn brute_force_count(p: &Pipeline, marks: &[EdgeMark]) -> usize {
    let ba0 = seed_assignment(&p.graph, &p.problem, marks, &p.flipped).expect("semilla");
    let prep = prepare(&p.graph, &p.problem, ba0).expect("preparación");
    let free: Vec<usize> = prep.components.iter().skip(1).flatten().copied().collect();
    assert!(free.len() <= 20, "demasiadas variables libres para fuerza bruta");
    let mut count = 0;
    for mask in 0u32..(1 << free.len()) {
        let mut ba = prep.assignment.clone();
        for (j, &v) in free.iter().enumerate() {
            ba[v] = 1 + ((mask >> j) & 1) as u8;
        }
        if satisfies(p, &ba) {
            count += 1;
        }
    }
    count
}

fn params(max_states: usize, work_cap: Option<u64>) -> LayerParams {
    LayerParams { max_states, work_cap, ..LayerParams::default() }
}

fn job_of(cp: &CreasePattern, marks: Vec<EdgeMark>, params: LayerParams) -> FlatLayerJob {
    let p = pipeline(cp);
    FlatLayerJob::from_input(p.input, marks, p.flipped, params)
}

fn run_to_end(mut job: FlatLayerJob, units: u64) -> Result<FlatLayers, LayerError> {
    let mut last = (LayerPhase::Overlay, 0u64);
    let mut guard = 0u64;
    loop {
        match job.step(units) {
            JobStatus::Done => break,
            JobStatus::Running { phase, units_done } => {
                assert!(phase >= last.0, "la fase retrocedió: {phase:?} tras {:?}", last.0);
                assert!(units_done >= last.1, "el progreso retrocedió");
                last = (phase, units_done);
            }
        }
        guard += 1;
        assert!(guard < 5_000_000, "el job no termina");
    }
    job.into_result().expect("terminado")
}

fn solved(r: Result<FlatLayers, LayerError>) -> Box<engine::flat_layers::job::SolvedLayers> {
    match r {
        Ok(FlatLayers::Solved(s)) => s,
        other => panic!("debía estar resuelto: {other:?}"),
    }
}

// ================================================================================ 1D.1

#[test]
fn el_molinete_tiene_componente_libre_y_con_tope_cero_es_too_hard_reproducible() {
    let cp = quarter_pinwheel();
    let marks = marks_of_cp(&cp);
    let a = run_to_end(job_of(&cp, marks.clone(), params(1, Some(0))), u64::MAX);
    let b = run_to_end(job_of(&cp, marks.clone(), params(1, Some(0))), 1);
    match (&a, &b) {
        (
            Ok(FlatLayers::TooHard { component: c1, size: s1, explored: e1, found: f1 }),
            Ok(FlatLayers::TooHard { component: c2, size: s2, explored: e2, found: f2 }),
        ) => {
            assert_eq!((c1, s1, e1, f1), (c2, s2, e2, f2), "TooHard no reproducible");
            assert_eq!(*c1, 1, "la primera componente libre");
            assert!(*s1 > 0);
            assert_eq!(*e1, 0, "tope 0: ni una propagación");
            assert_eq!(*f1, 0);
        }
        other => panic!("con tope 0 debía ser TooHard: {other:?}"),
    }
}

#[test]
fn con_cualquier_tope_el_resultado_es_too_hard_exacto_o_el_mismo_que_sin_tope() {
    // Barrido del tope: mientras no alcanza es TooHard con `explored == tope` (nunca un
    // orden parcial); a partir de cierto tope es SIEMPRE el mismo estado que sin tope.
    let cp = spiral();
    let marks = unseeded(&cp);
    let free = solved(run_to_end(job_of(&cp, marks.clone(), params(8, None)), u64::MAX));
    let mut first_ok = None;
    for cap in 0..40u64 {
        match run_to_end(job_of(&cp, marks.clone(), params(8, Some(cap))), u64::MAX) {
            Ok(FlatLayers::TooHard { explored, .. }) => {
                assert_eq!(explored, cap, "con tope {cap} se exploró otra cantidad");
                assert!(first_ok.is_none(), "TooHard tras haber resuelto con un tope menor");
            }
            Ok(FlatLayers::Solved(s)) => {
                first_ok.get_or_insert(cap);
                assert_eq!(*s, *free, "con tope {cap} otro resultado que sin tope");
            }
            other => panic!("tope {cap}: {other:?}"),
        }
    }
    assert!(first_ok.is_some(), "ningún tope < 40 basta para la espiral");
}

#[test]
fn el_troceo_de_la_busqueda_no_cambia_las_soluciones() {
    let cp = spiral();
    let p = pipeline(&cp);
    let marks = unseeded(&cp);
    let ba0 = seed_assignment(&p.graph, &p.problem, &marks, &p.flipped).unwrap();
    let prep = prepare(&p.graph, &p.problem, ba0).unwrap();
    let all = solve(&p.graph, &p.problem, &prep, 100, None).expect("resuelve");
    let mut mem = PropagatorMemory::new(&p.graph);
    for units in [1u64, 2, 3, 7] {
        let mut search =
            LayerSearch::new(prep.components.clone(), prep.assignment.clone(), 100, None);
        let mut steps = 0;
        loop {
            let mut pr = Propagator::resume(&p.graph, &p.problem, mem);
            let st = search.step(&mut pr, units).expect("sin error");
            mem = pr.suspend();
            steps += 1;
            assert!(steps < 100_000);
            if st == GuessStatus::Done {
                break;
            }
        }
        assert_eq!(search.into_solutions(), all, "troceo de {units} unidad(es)");
    }
}

#[test]
fn guess_vars_enumera_las_mismas_asignaciones_que_la_fuerza_bruta() {
    // Sin semillas, cada fixture deja TODO por adivinar: los estados que cuenta la búsqueda
    // deben ser exactamente las asignaciones que cumplen todas las restricciones.
    for (name, cp) in [
        ("libro", book()),
        ("molinete", quarter_pinwheel()),
        ("cuadrado", quarter_fold()),
        ("z", z_fold()),
        ("espiral", spiral()),
    ] {
        let p = pipeline(&cp);
        let marks = unseeded(&cp);
        let expected = brute_force_count(&p, &marks);
        let s = solved(run_to_end(job_of(&cp, marks, params(1_000_000, None)), u64::MAX));
        assert_eq!(s.states() as usize, expected, "{name}: estados vs fuerza bruta");
        assert!(expected >= 1, "{name}: debe tener algún estado");
    }
}

#[test]
fn guess_vars_nunca_entra_en_panico_con_entrada_incoherente() {
    let cp = book();
    let p = pipeline(&cp);
    let mut pr = Propagator::new(&p.graph, &p.problem);
    // Variable fuera de rango y asignación de longitud equivocada: error tipado.
    let mut g = GuessVars::new(vec![99], 1, None);
    let mut ba = vec![0u8; p.problem.bf.len()];
    assert!(g.step(&mut pr, &mut ba, u64::MAX).is_err());
    let mut g = GuessVars::new(vec![0], 1, None);
    let mut short: Vec<u8> = Vec::new();
    assert!(g.step(&mut pr, &mut short, u64::MAX).is_err());
}

#[test]
fn el_molinete_con_sus_montanas_es_insatisfacible_en_la_componente_no_en_la_asignacion() {
    // Cuatro montañas en un vértice no se pliegan planas. La asignación inicial no lo ve (las
    // restricciones solo se disparan con valores asignados); la BÚSQUEDA agota las dos
    // alternativas de la componente libre y lo declara con sus caras. Verificado por fuerza
    // bruta (independiente del solver): ninguna de las 2^n completaciones cumple todo.
    let cp = quarter_pinwheel();
    let p = pipeline(&cp);
    assert_eq!(brute_force_count(&p, &marks_of_cp(&cp)), 0);
    for units in [u64::MAX, 1] {
        match run_to_end(job_of(&cp, marks_of_cp(&cp), params(1, None)), units) {
            Ok(FlatLayers::Unsatisfiable(Unsatisfiability::Component { component, faces })) => {
                assert_eq!(component, 1);
                assert_eq!(faces, vec![0, 1, 2, 3]);
            }
            other => panic!("debía ser Unsatisfiable por componente: {other:?}"),
        }
    }
    // Sin las semillas (marcas «otra cosa») el mismo patrón SÍ tiene estados.
    assert!(brute_force_count(&p, &unseeded(&cp)) >= 1);
}

#[test]
fn el_2m2v_es_insatisfacible_ya_en_la_asignacion_inicial_con_caras_en_conflicto() {
    match solve_flat_layers(&quarter_two_two(), &LayerParams::default()) {
        Ok(FlatLayers::Unsatisfiable(Unsatisfiability::Constraint(u))) => {
            assert!(!u.conflict_faces.is_empty());
        }
        other => panic!("2M2V debía ser insatisfacible: {other:?}"),
    }
}

// ================================================================================ 1D.2

#[test]
fn las_pilas_del_z_son_un_orden_total_por_celda_y_coherente_con_los_pares() {
    let cp = z_fold();
    let s = solved(run_to_end(job_of(&cp, marks_of_cp(&cp), params(1, None)), u64::MAX));
    let g = s.graph();
    assert_eq!(s.state.stacks.len(), g.cells_faces.len());
    for (c, stack) in s.state.stacks.iter().enumerate() {
        let mut sorted: Vec<u32> = stack.clone();
        sorted.sort_unstable();
        let expected: Vec<u32> = g.cells_faces[c].iter().map(|&f| f as u32).collect();
        assert_eq!(sorted, expected, "la pila de la celda {c} no es una permutación de sus caras");
        for i in 0..stack.len() {
            for j in (i + 1)..stack.len() {
                // stack[j] está más arriba que stack[i].
                assert_eq!(
                    s.state.above(stack[j] as usize, stack[i] as usize),
                    Some(true),
                    "celda {c}: {} debería estar sobre {}",
                    stack[j],
                    stack[i]
                );
                assert_eq!(s.state.above(stack[i] as usize, stack[j] as usize), Some(false));
            }
        }
    }
    // El Z tiene las tres caras en una celda: una pila de 3.
    assert!(s.state.stacks.iter().any(|st| st.len() == 3));
    assert!(!s.state.has_global_cycle(cp.faces.len()));
}

#[test]
fn las_aristas_del_estado_son_una_por_variable_y_en_su_orden() {
    let cp = quarter_fold();
    let s = solved(run_to_end(job_of(&cp, marks_of_cp(&cp), params(1, None)), u64::MAX));
    let edges = s.state.edges();
    assert_eq!(edges.len(), 6);
    for (a, b) in edges {
        assert_eq!(s.state.above(a as usize, b as usize), Some(true));
    }
}

#[test]
fn un_ciclo_dentro_de_una_celda_o_una_variable_sin_asignar_no_dan_estado() {
    let cp = z_fold();
    let p = pipeline(&cp);
    let bf = &p.problem.bf;
    assert_eq!(bf.len(), 3, "tres caras apiladas: tres pares");
    // Pares en orden de clave: (0,1), (0,2), (1,2). 1 = el menor encima del mayor.
    // 0 sobre 1, 1 sobre 2 y 2 sobre 0 (o=2 en el par (0,2)): un ciclo.
    let cyc = [1u8, 2, 1];
    assert_eq!(
        LayerState::from_assignment(&p.graph, bf, &cyc),
        Err(StateError::NotTotalOrder { cell: cell_with_three(&p.graph) })
    );
    // Un orden total sí.
    let ok = [1u8, 1, 1];
    let st = LayerState::from_assignment(&p.graph, bf, &ok).expect("orden total");
    let c = cell_with_three(&p.graph);
    assert_eq!(st.stacks[c], vec![2, 1, 0], "0 sobre 1 sobre 2: la 2 abajo y la 0 arriba");
    // Una variable sin asignar.
    assert_eq!(
        LayerState::from_assignment(&p.graph, bf, &[1, 0, 1]),
        Err(StateError::Unassigned { variable: 1 })
    );
    // Longitud incoherente.
    assert_eq!(LayerState::from_assignment(&p.graph, bf, &[1, 1]), Err(StateError::BadInput));
}

fn cell_with_three(g: &OverlayGraph) -> usize {
    g.cells_faces.iter().position(|c| c.len() == 3).expect("una celda de tres capas")
}

// ================================================================================ 1D.3

#[test]
fn un_cp_no_isometrico_es_not_isometric_sin_panico_ni_nan() {
    // Dos triángulos que solo comparten el vértice 0 (pellizco) unidos por una cara puente.
    let vertices = vec![
        vertex(0.0, 0.0, true),
        vertex(2.0, 0.0, true),
        vertex(1.0, 1.0, true),
        vertex(-1.0, 1.0, true),
        vertex(-2.0, 0.0, true),
    ];
    let creases = vec![
        crease(1, 2, Valley),
        crease(3, 4, Valley),
        crease(0, 1, Border),
        crease(2, 0, Border),
        crease(0, 3, Border),
        crease(4, 0, Border),
        crease(2, 3, Border),
        crease(4, 1, Border),
    ];
    let faces = vec![
        Face { vertices: vec![2, 3, 4, 1] },
        Face { vertices: vec![0, 1, 2] },
        Face { vertices: vec![0, 3, 4] },
    ];
    let cp = CreasePattern { vertices, creases, faces };
    match solve_flat_layers(&cp, &LayerParams::default()) {
        Err(LayerError::NotIsometric { vertex, distance }) => {
            assert_eq!(vertex, 0);
            assert!(distance.is_finite() && distance > 0.0);
        }
        other => panic!("debía ser NotIsometric: {other:?}"),
    }
}

#[test]
fn una_cara_autointersecante_es_non_convex_face() {
    let pts = [(0.0, 0.0), (1.0, 1.0), (1.0, 0.0), (0.0, 1.0)];
    let vertices: Vec<Vertex> = pts.iter().map(|&(x, y)| vertex(x, y, true)).collect();
    let creases = (0..4).map(|i| crease(i, (i + 1) % 4, Border)).collect();
    let cp = CreasePattern { vertices, creases, faces: vec![Face { vertices: vec![0, 1, 2, 3] }] };
    assert!(matches!(
        solve_flat_layers(&cp, &LayerParams::default()),
        Err(LayerError::NonConvexFace { face: 0 })
    ));
}

#[test]
fn un_patron_con_holonomia_es_not_flat_con_el_diagnostico() {
    // Cuadrado en cuatro con el vértice central desplazado: no cierra el desarrollo.
    let mut cp = quarter_fold();
    cp.vertices[4].position = Point2::new(1.2, 1.15);
    match solve_flat_layers(&cp, &LayerParams::default()) {
        Err(LayerError::NotFlat(d)) => assert!(!d.issues.is_empty()),
        other => panic!("debía ser NotFlat: {other:?}"),
    }
}

#[test]
fn un_cp_vacio_o_de_una_cara_no_entra_en_panico() {
    let empty = CreasePattern { vertices: vec![], creases: vec![], faces: vec![] };
    let _ = solve_flat_layers(&empty, &LayerParams::default());
    let cp = strip(1.0, &[]);
    let r = solve_flat_layers(&cp, &LayerParams::default());
    assert!(r.is_ok(), "una sola cara es un estado trivial: {r:?}");
}

#[test]
fn el_cuadrado_en_cuatro_resuelve_de_una_vez_y_el_2m2v_es_insatisfacible() {
    let cp = quarter_fold();
    let s = solved(solve_flat_layers(&cp, &LayerParams::default()));
    assert_eq!(s.states(), 1);
    assert_eq!(s.stats.variables, 6);
    assert_eq!(s.stats.components, 1, "todo asignado: solo la componente 0");
    assert!(s.state.stacks.iter().all(|st| !st.is_empty()));
    assert!(matches!(
        solve_flat_layers(&quarter_two_two(), &LayerParams::default()),
        Ok(FlatLayers::Unsatisfiable(_))
    ));
}

// ================================================================================ 1D.4

#[test]
fn step_de_uno_en_uno_da_lo_mismo_que_step_infinito() {
    let fixtures: Vec<(&str, CreasePattern, Option<Vec<EdgeMark>>)> = vec![
        ("cuadrado", quarter_fold(), None),
        ("molinete", quarter_pinwheel(), None),
        ("libro", book(), None),
        ("z", z_fold(), None),
        ("espiral sin semilla", spiral(), Some(unseeded(&spiral()))),
        ("molinete sin semilla", quarter_pinwheel(), Some(unseeded(&quarter_pinwheel()))),
    ];
    for (name, cp, marks) in fixtures {
        for max_states in [1usize, 50] {
            let m = marks.clone().unwrap_or_else(|| marks_of_cp(&cp));
            let a = run_to_end(job_of(&cp, m.clone(), params(max_states, None)), u64::MAX);
            let b = run_to_end(job_of(&cp, m.clone(), params(max_states, None)), 1);
            let c = run_to_end(job_of(&cp, m, params(max_states, None)), 3);
            let show = |r: Result<FlatLayers, LayerError>| r.map_err(|e| format!("{e:?}"));
            let (a, b, c) = (show(a), show(b), show(c));
            assert_eq!(a, b, "{name}: step(1) != step(inf)");
            assert_eq!(a, c, "{name}: step(3) != step(inf)");
        }
    }
}

#[test]
fn el_job_atraviesa_las_fases_en_orden_y_el_progreso_es_monotono() {
    let cp = quarter_pinwheel();
    let mut job = job_of(&cp, marks_of_cp(&cp), params(1, None));
    assert_eq!(job.phase(), LayerPhase::Overlay);
    let mut seen = vec![LayerPhase::Overlay];
    let mut last_units = 0;
    loop {
        match job.step(1) {
            JobStatus::Done => break,
            JobStatus::Running { phase, units_done } => {
                assert!(units_done > last_units, "cada paso de 1 unidad debe avanzar");
                last_units = units_done;
                if *seen.last().unwrap() != phase {
                    seen.push(phase);
                }
            }
        }
    }
    let mut sorted = seen.clone();
    sorted.sort();
    assert_eq!(seen, sorted, "las fases no pueden volver atrás: {seen:?}");
    assert!(seen.len() >= 3, "pocas fases vistas: {seen:?}");
    assert!(job.result().is_some());
    // Llamar de nuevo tras terminar es inofensivo.
    assert_eq!(job.step(1), JobStatus::Done);
}

#[test]
fn un_fallo_en_una_fase_termina_el_job_con_ese_resultado_y_es_estable() {
    let cp = quarter_two_two();
    let mut job = job_of(&cp, marks_of_cp(&cp), params(1, None));
    while job.step(1) != JobStatus::Done {}
    let first = job.result().cloned().map(|r| r.map_err(|e| format!("{e:?}")));
    assert!(matches!(first, Some(Ok(FlatLayers::Unsatisfiable(_)))));
    assert_eq!(job.step(5), JobStatus::Done);
}

// ================================================================================ 1D.5

fn fold_frame_of(cp: &CreasePattern) -> FoldFrame {
    let frame = flat_frame(cp, 1e-7).expect("frame plano");
    FoldFrame {
        state: FoldState {
            fold_angles: cp
                .creases
                .iter()
                .map(|c| match c.assignment {
                    Valley => PI,
                    Mountain => -PI,
                    _ => 0.0,
                })
                .collect(),
        },
        positions: frame.positions.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect(),
    }
}

/// La asignación de pares que induce un orden total de capas (`layer_of_face`): `1` si la
/// cara menor queda encima.
fn assignment_of_layers(p: &Pipeline, layer_of_face: &[usize]) -> Vec<u8> {
    p.problem
        .bf
        .iter()
        .map(|&k| {
            let (a, b) = engine::flat_layers::math::unpair_key(k);
            if layer_of_face[a as usize] > layer_of_face[b as usize] {
                1
            } else {
                2
            }
        })
        .collect()
}

#[test]
fn puente_con_layer_order_si_hay_orden_exacto_flat_layers_resuelve_y_lo_acepta() {
    for (name, cp) in
        [("libro", book()), ("z", z_fold()), ("espiral", spiral()), ("cuadrado", quarter_fold())]
    {
        assert!(cp.faces.len() <= 10);
        let frame = fold_frame_of(&cp);
        let flat = flat_state_check(&cp, &frame, 1e-9).expect("estado plano");
        let cert = exact_layer_order(&cp, &flat).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        // Sin semillas: layer_order es ciego a M/V, y flat_layers debe admitir ese orden.
        let p = pipeline(&cp);
        let ba = assignment_of_layers(&p, &cert.layer_of_face);
        assert!(satisfies(&p, &ba), "{name}: el orden exacto viola una restricción de flat_layers");
        let s = solved(run_to_end(job_of(&cp, unseeded(&cp), params(1, None)), u64::MAX));
        assert!(s.states() >= 1, "{name}: flat_layers no halló estado y layer_order sí");
        // El estado de flat_layers satisface las restricciones también.
        let first = s.solution.assignment(&vec![0; s.solution.components.len()], ba.len());
        assert!(satisfies(&p, &first.expect("asignación")), "{name}");
    }
}

#[test]
fn la_tira_enrollada_tiene_dos_estados_como_los_dos_ordenes_de_layer_order() {
    let cp = spiral();
    let frame = fold_frame_of(&cp);
    let flat = flat_state_check(&cp, &frame, 1e-9).unwrap();
    let orders = count_valid_layer_orders(&cp, &flat).unwrap();
    assert_eq!(orders, 2);
    // Sin tope (todos los estados): exactamente 2.
    let s = solved(run_to_end(job_of(&cp, unseeded(&cp), params(100, Some(10_000))), u64::MAX));
    assert_eq!(s.states(), 2, "la espiral: el apilado y su volteo");
    // Con el límite de un estado por componente, el primero solo.
    let one = solved(run_to_end(job_of(&cp, unseeded(&cp), params(1, None)), u64::MAX));
    assert_eq!(one.states(), 1);
    // Con las marcas M/V del patrón el volteo desaparece: queda el que realiza M/V.
    let seeded = solved(run_to_end(job_of(&cp, marks_of_cp(&cp), params(100, None)), u64::MAX));
    assert_eq!(seeded.states(), 1, "M/V fija cuál de los dos es");
    // Los dos estados son uno el inverso del otro: cada pila es la contraria.
    let a = s.state_at(&[0, 0]).expect("estado 0");
    let b = s.state_at(&[0, 1]).expect("estado 1");
    for (sa, sb) in a.stacks.iter().zip(&b.stacks) {
        let rev: Vec<u32> = sb.iter().rev().copied().collect();
        assert_eq!(sa, &rev, "los dos estados deben ser el volteo uno del otro");
    }
    assert!(s.state_at(&[0, 2]).is_err(), "no hay tercer estado");
    assert!(s.state_at(&[0]).is_err());
}
