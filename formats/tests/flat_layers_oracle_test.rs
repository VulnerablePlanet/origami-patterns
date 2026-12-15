//! Oráculo parcial del port de Flat-Folder (cambio `estado-plano-con-capas`, lote F1-A,
//! tarea 1A.6): grafo de solapamiento de los patrones generados y de los ejemplos locales
//! de Flat-Folder.
//!
//! * Los patrones GENERADOS (waterbomb 3 y 5, Miura x2, acordeón, tree_star 5) corren
//!   siempre. Las cifras esperadas son las que da el JS de Flat-Folder (commit d500048,
//!   `V_FV_EV_EA_2_Vf_Ff` + `L_2_V_EV_EL` + celdas) sobre el MISMO CP exportado a FOLD: el
//!   desarrollo plano del JS y el de `flat_diagnosis` difieren en una isometría, y los
//!   conteos y la partición caras/celdas son invariantes a ella (las celdas se comparan
//!   como CONJUNTO de listas de caras, sin depender de su numeración).
//! * Los ejemplos de Flat-Folder NO están en el repositorio: el test `#[ignore]`
//!   `flat_layers_csv_oracle` los lee de `FF_EXAMPLES_DIR` (la carpeta `examples` de su
//!   repositorio) y salta con un mensaje si falta. Usa el desarrollo plano del PROPIO
//!   Flat-Folder (portado aquí, solo para el oráculo), porque el `eps` adaptativo depende del
//!   último bit de las posiciones.
//!
//!   MEDIDO (F1-A): el port da lo MISMO que el JS de Flat-Folder (commit d500048) en los 741
//!   ejemplos (eps_i, puntos, segmentos y celdas; `FF_OVERLAY_ORACLE` con el TSV de
//!   `engine/tests/oracle/ff_overlay_dump.mjs`). En cambio el CSV PUBLICADO no es un oráculo
//!   exacto del `eps`: ni el propio JS lo reproduce en ~150 filas (archivos con otros
//!   vértices/aristas que la fila, u otro `eps`: otra versión del algoritmo o del
//!   desarrollo). Por eso el CSV solo se exige como cordura (>= 70 % de filas idénticas) y el
//!   contraste exacto es contra el JS.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_diagnosis::flat_frame;
use engine::flat_layers::constraints::{
    build_constraints, count_transitivity, taco_tortilla_components, ConstraintCounts,
    ConstraintType,
};
use engine::flat_layers::job::{
    FlatLayerJob, FlatLayers, JobStatus, LayerParams, Unsatisfiability,
};
use engine::flat_layers::math::Pt;
use engine::flat_layers::solver::{
    marks_of_cp, prepare, seed_assignment, EdgeMark, LayerProblem, PrepareError,
};
use engine::flat_layers::state::LayerState;
use engine::flat_layers::variables::variables_of;
use engine::flat_layers::{build_overlay, FlatInput, OverlayGraph, OverlayStats};
use std::path::PathBuf;

#[path = "../../editor-core/tests/support/miura_mal_asignado.rs"]
mod miura_support;
use miura_support::miura_mal_asignado;

fn cp_of(
    doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
    what: &str,
) -> CreasePattern {
    doc.unwrap_or_else(|e| panic!("{what}: {e}"))
        .to_crease_pattern()
        .unwrap_or_else(|e| panic!("{what} no planariza: {e}"))
}

fn overlay_of(cp: &CreasePattern) -> (FlatInput, OverlayGraph) {
    let frame = flat_frame(cp, 1e-7).unwrap_or_else(|d| panic!("sin frame: {:?}", d.issues));
    let input = FlatInput::from_cp(cp, &frame);
    let graph = build_overlay(&input).unwrap_or_else(|e| panic!("sin overlay: {e:?}"));
    (input, graph)
}

/// Las listas de caras de las celdas, ordenadas (independiente de la numeración).
fn canonical_cells(g: &OverlayGraph) -> Vec<Vec<usize>> {
    let mut c = g.cells_faces.clone();
    c.sort();
    c
}

fn stats(
    vertices: usize,
    edges: usize,
    faces: usize,
    points: usize,
    segments: usize,
    cells: usize,
    eps_i: u32,
) -> OverlayStats {
    OverlayStats { vertices, edges, faces, points, segments, cells, eps_i }
}

fn range(n: usize) -> Vec<usize> {
    (0..n).collect()
}

#[test]
fn el_waterbomb_5_son_cien_caras_sobre_una_sola_celda() {
    // Flat-Folder: vertices 61, edges 160, faces 100, points 3, segments 3, cells 1, eps 3.
    let cp = cp_of(generators::waterbomb(5, 1.0), "waterbomb 5");
    let (input, g) = overlay_of(&cp);
    assert_eq!(g.stats(&input), stats(61, 160, 100, 3, 3, 1, 3));
    assert_eq!(canonical_cells(&g), vec![range(100)]);
}

#[test]
fn el_waterbomb_3_pliega_a_un_triangulo_de_36_capas() {
    let cp = cp_of(generators::waterbomb(3, 1.0), "waterbomb 3");
    let (input, g) = overlay_of(&cp);
    assert_eq!(g.stats(&input), stats(25, 60, 36, 3, 3, 1, 3));
    assert_eq!(canonical_cells(&g), vec![range(36)]);
}

#[test]
fn el_miura_4x4_da_ocho_celdas_como_flat_folder() {
    // Flat-Folder (miura(4,4,0.9,0.6,0.5)): points 11, segments 18, cells 8, eps 4.
    let cp = cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura 4x4");
    let (input, g) = overlay_of(&cp);
    assert_eq!(g.stats(&input), stats(25, 40, 16, 11, 18, 8, 4));
    let mut expected: Vec<Vec<usize>> = vec![
        vec![0, 1, 2, 3],
        range(8),
        range(12),
        range(16),
        (4..12).collect(),
        (4..16).collect(),
        (8..16).collect(),
        (12..16).collect(),
    ];
    expected.sort();
    assert_eq!(canonical_cells(&g), expected);
}

#[test]
fn el_miura_con_beta_12_tiene_la_misma_estructura_con_otro_eps() {
    // El fixture «mal asignado» de 1C.4 (viola BLB local) tiene la MISMA geometría de
    // celdas: el defecto está en la asignación, no en el solapamiento. Flat-Folder: eps 3.
    let cp =
        miura_mal_asignado(cp_of(generators::miura(4, 4, 1.2, 0.8, 1.0), "miura beta 1.2"), 1.0);
    let (input, g) = overlay_of(&cp);
    assert_eq!(g.stats(&input), stats(25, 40, 16, 11, 18, 8, 3));
}

#[test]
fn el_acordeon_y_el_tree_star_coinciden_con_flat_folder() {
    let acc = cp_of(generators::accordion(4, 2, 3, 1.0), "acordeon");
    let (input, g) = overlay_of(&acc);
    assert_eq!(g.stats(&input), stats(10, 13, 4, 4, 4, 1, 3));
    assert_eq!(canonical_cells(&g), vec![range(4)]);

    let star = cp_of(generators::tree_star(5, 1.0), "tree_star 5");
    let (input, g) = overlay_of(&star);
    assert_eq!(g.stats(&input), stats(9, 16, 8, 4, 5, 2, 3));
    assert_eq!(canonical_cells(&g), vec![vec![0, 1, 2, 3, 4, 5, 6, 7], vec![6, 7]]);
}

// ------------------------------------------- variables y restricciones (lote F1-B)

/// Cifras del solver del JS de Flat-Folder (commit d500048, `ff_constraints_dump.mjs`) sobre
/// el FOLD exportado del MISMO patrón: `[variables, taco-taco, taco-tortilla,
/// tortilla-tortilla, transitividad, reducida]`.
fn assert_solver_figures(what: &str, cp: &CreasePattern, expected: [u64; 6]) {
    let (_, g) = overlay_of(cp);
    assert_eq!(solver_figures(&g), Ok(expected), "{what}");
}

#[test]
fn el_waterbomb_5_tiene_4950_variables_3230_taco_taco_y_161700_transitividades() {
    // 100 caras sobre una sola celda: C(100,2) = 4950 pares y C(100,3) = 161700 ternas.
    let cp = cp_of(generators::waterbomb(5, 1.0), "waterbomb 5");
    assert_solver_figures("waterbomb 5", &cp, [4950, 3230, 0, 0, 161700, 161700]);
}

#[test]
fn los_demas_patrones_generados_coinciden_con_flat_folder() {
    assert_solver_figures(
        "waterbomb 3",
        &cp_of(generators::waterbomb(3, 1.0), "waterbomb 3"),
        [630, 372, 0, 0, 7140, 7140],
    );
    assert_solver_figures(
        "miura 4x4",
        &cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura 4x4"),
        [120, 38, 72, 0, 560, 488],
    );
    assert_solver_figures(
        "miura beta 1.2",
        &miura_mal_asignado(cp_of(generators::miura(4, 4, 1.2, 0.8, 1.0), "miura beta 1.2"), 1.0),
        [120, 38, 72, 0, 560, 488],
    );
    assert_solver_figures(
        "acordeón",
        &cp_of(generators::accordion(4, 2, 3, 1.0), "acordeón"),
        [6, 1, 0, 0, 4, 4],
    );
    assert_solver_figures(
        "tree_star 5",
        &cp_of(generators::tree_star(5, 1.0), "tree_star 5"),
        [28, 9, 6, 0, 56, 50],
    );
}

// ------------------------------------------------------------- preparación del solver (F1-C)

/// Las marcas M/V de las aristas de un FOLD crudo (`edges_assignment`).
fn raw_marks(raw: &RawFold) -> Vec<EdgeMark> {
    raw.ea
        .iter()
        .map(|a| match a.as_str() {
            "M" => EdgeMark::Mountain,
            "V" => EdgeMark::Valley,
            _ => EdgeMark::Other,
        })
        .collect()
}

fn constraint_name(ty: ConstraintType) -> &'static str {
    match ty {
        ConstraintType::TacoTaco => "taco-taco",
        ConstraintType::TacoTortilla => "taco-tortilla",
        ConstraintType::TortillaTortilla => "tortilla-tortilla",
        ConstraintType::Transitivity => "transitivity",
    }
}

fn join_u32(v: &[u32]) -> String {
    v.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

/// La línea (sin el nombre) que escribe `engine/tests/oracle/ff_prepare_dump.mjs` para el
/// resultado de `initial_assignment` + `get_components` del port:
///   `OK \t variables \t taco-taco \t taco-tortilla \t tortilla-tortilla \t transitividad \t
///   reducida \t componentes \t asignadas \t |tamaño|tamaño|...`
///   `UNSAT \t tipo \t caras-de-la-restricción \t caras-en-conflicto`
///   `ERR` si el port da un error de entrada (el JS lanza una excepción).
fn prepare_line(g: &OverlayGraph, marks: &[EdgeMark], flipped: &[bool]) -> String {
    let Ok(problem) = LayerProblem::build(g) else { return "ERR".to_string() };
    let Ok(ba0) = seed_assignment(g, &problem, marks, flipped) else {
        return "ERR".to_string();
    };
    match prepare(g, &problem, ba0) {
        Ok(p) => {
            let c = problem.constraints.counts();
            let assigned = p.assignment.iter().filter(|&&a| a != 0).count();
            let sizes: Vec<String> = p.components.iter().map(|c| c.len().to_string()).collect();
            format!(
                "OK\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t|{}|",
                problem.bf.len(),
                c.taco_taco,
                c.taco_tortilla,
                c.tortilla_tortilla,
                p.trans.triples(),
                p.trans.reduced_triples(),
                p.components.len(),
                assigned,
                sizes.join("|")
            )
        }
        Err(PrepareError::Unsatisfiable(u)) => format!(
            "UNSAT\t{}\t{}\t{}",
            constraint_name(u.constraint),
            join_u32(&u.faces),
            join_u32(&u.conflict_faces)
        ),
        Err(_) => "ERR".to_string(),
    }
}

/// Un patrón generado: grafo con el estado plano de `flat_diagnosis`, marcas del CP.
fn prepare_line_of_cp(cp: &CreasePattern) -> String {
    let frame = flat_frame(cp, 1e-7).unwrap_or_else(|d| panic!("sin frame: {:?}", d.issues));
    let input = FlatInput::from_cp(cp, &frame);
    let graph = build_overlay(&input).unwrap_or_else(|e| panic!("sin overlay: {e:?}"));
    prepare_line(&graph, &marks_of_cp(cp), &frame.face_flipped)
}

#[test]
fn la_preparacion_de_los_generados_coincide_con_flat_folder() {
    // Cifras del JS de Flat-Folder (commit d500048, `ff_prepare_dump.mjs`) sobre el FOLD
    // exportado del MISMO patrón. Miura con beta 1.2 es el fixture mal asignado: FF dice
    // «Unable to resolve taco-tortilla».
    let cases: [(&str, CreasePattern, &str); 6] = [
        (
            "acordeón",
            cp_of(generators::accordion(4, 2, 3, 1.0), "acordeón"),
            "OK\t6\t1\t0\t0\t4\t4\t1\t6\t|6|",
        ),
        (
            "miura 4x4",
            cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura 4x4"),
            "OK\t120\t38\t72\t0\t560\t488\t1\t120\t|120|",
        ),
        (
            "miura beta 1.2",
            miura_mal_asignado(
                cp_of(generators::miura(4, 4, 1.2, 0.8, 1.0), "miura beta 1.2"),
                1.0,
            ),
            // El JS da las caras en conflicto 0,1,4; el port, 0,1,4,5 (desviación nº 9 de
            // `engine::flat_layers`: `error_faces` sigue también las variables pendientes del
            // nivel). MEDIDO: 0,1,4 solas son satisfacibles y 0,1,4,5 no; la cara 5 es parte
            // de la explicación (ver
            // `la_explicacion_de_flat_folder_en_miura_beta_12_no_basta_y_la_cara_5_si`).
            "UNSAT\ttaco-tortilla\t0,1,4\t0,1,4,5",
        ),
        (
            "tree_star 5",
            cp_of(generators::tree_star(5, 1.0), "tree_star 5"),
            "OK\t28\t9\t6\t0\t56\t50\t1\t28\t|28|",
        ),
        (
            "waterbomb 3",
            cp_of(generators::waterbomb(3, 1.0), "waterbomb 3"),
            "OK\t630\t372\t0\t0\t7140\t7140\t2\t334\t|334|296|",
        ),
        (
            "waterbomb 5",
            cp_of(generators::waterbomb(5, 1.0), "waterbomb 5"),
            "OK\t4950\t3230\t0\t0\t161700\t161700\t2\t1734\t|1734|3216|",
        ),
    ];
    for (what, cp, expected) in cases {
        assert_eq!(prepare_line_of_cp(&cp), expected, "{what}");
    }
}

/// ¿Hay alguna asignación de las variables con AMBAS caras en `caras` que respete la semilla y
/// TODAS las restricciones (taco-taco, taco-tortilla, tortilla-tortilla y las transitividades
/// reales) cuyas caras estén todas en `caras`? Fuerza bruta: solo para conjuntos pequeños.
/// Un `false` dice que esas caras SOLAS bastan para el UNSAT (el resto de restricciones solo
/// puede añadir conflictos, nunca quitarlos).
fn satisfacible_con_solo(cp: &CreasePattern, caras: &[u32], reducida: bool) -> bool {
    use engine::flat_layers::constraints::{for_each_transitivity, table, Implied};
    use engine::flat_layers::math::unpair_key;
    use engine::flat_layers::variables::variable_index;
    let frame = flat_frame(cp, 1e-7).unwrap_or_else(|d| panic!("sin frame: {:?}", d.issues));
    let input = FlatInput::from_cp(cp, &frame);
    let g = build_overlay(&input).unwrap_or_else(|e| panic!("sin overlay: {e:?}"));
    let problem = LayerProblem::build(&g).unwrap_or_else(|e| panic!("sin problema: {e:?}"));
    let semilla = seed_assignment(&g, &problem, &marks_of_cp(cp), &frame.face_flipped)
        .unwrap_or_else(|e| panic!("sin semilla: {e:?}"));
    let dentro = |f: u32| caras.contains(&f);
    let vars: Vec<usize> = (0..problem.bf.len())
        .filter(|&i| {
            let (a, b) = unpair_key(problem.bf[i]);
            dentro(a) && dentro(b)
        })
        .collect();
    let mut filas: Vec<(ConstraintType, Vec<u32>)> = Vec::new();
    let c = &problem.constraints;
    for f in &c.taco_taco {
        filas.push((ConstraintType::TacoTaco, f.to_vec()));
    }
    for f in &c.taco_tortilla {
        filas.push((ConstraintType::TacoTortilla, f.to_vec()));
    }
    for f in &c.tortilla_tortilla {
        filas.push((ConstraintType::TortillaTortilla, f.to_vec()));
    }
    for_each_transitivity(&problem.bf, &g, reducida.then_some(&problem.cc), |a, b, x| {
        filas.push((ConstraintType::Transitivity, vec![a, b, x]));
    });
    filas.retain(|(_, f)| f.iter().all(|&x| dentro(x)));
    let pares = |ty: ConstraintType, f: &[u32]| -> Vec<(u32, u32)> {
        engine::flat_layers::constraints::constraint_pairs(ty, f)
    };
    let libres: Vec<usize> = vars.iter().copied().filter(|&i| semilla[i] == 0).collect();
    assert!(libres.len() <= 20, "{} variables libres: demasiadas", libres.len());
    'asignacion: for bits in 0u32..(1 << libres.len()) {
        let mut ba = semilla.clone();
        for (k, &i) in libres.iter().enumerate() {
            ba[i] = if bits >> k & 1 == 1 { 2 } else { 1 };
        }
        for (ty, f) in &filas {
            let tab = table(*ty);
            let digitos: Vec<u8> = pares(*ty, f)
                .iter()
                .map(|&(x, y)| {
                    let v = ba[variable_index(&problem.bf, x as usize, y as usize)
                        .expect("par de una restricción")];
                    if y < x {
                        3 - v
                    } else {
                        v
                    }
                })
                .collect();
            if *tab.implied(tab.code(&digitos)) != Implied::Dead {
                continue 'asignacion;
            }
        }
        return true;
    }
    false
}

#[test]
fn la_explicacion_de_flat_folder_en_miura_beta_12_no_basta_y_la_cara_5_si() {
    // Desviación nº 9 (`engine::flat_layers`): el port da las caras en conflicto 0,1,4,5 donde
    // el JS de Flat-Folder da 0,1,4. MEDIDO por fuerza bruta: con SOLO las caras 0,1,4 (sus
    // variables, la semilla y todas las restricciones entre ellas, con transitividad reducida
    // o completa) HAY asignación; con 0,1,4,5, NO. La cara 5 no sobra: la explicación de
    // Flat-Folder es incompleta (pierde la rama de una variable forzada dentro del nivel).
    let cp =
        miura_mal_asignado(cp_of(generators::miura(4, 4, 1.2, 0.8, 1.0), "miura beta 1.2"), 1.0);
    for reducida in [true, false] {
        assert!(satisfacible_con_solo(&cp, &[0, 1, 4], reducida), "0,1,4 reducida {reducida}");
        assert!(!satisfacible_con_solo(&cp, &[0, 1, 4, 5], reducida), "0,1,4,5 {reducida}");
    }
}

// ----------------------------------------------------------- búsqueda y estado (F1-D)

/// Estados por componente que se buscan como máximo: `FF_SOLVE_LIM` (20 por defecto, el mismo
/// que usa `ff_solve_dump.mjs`).
fn solve_lim() -> usize {
    std::env::var("FF_SOLVE_LIM").ok().and_then(|v| v.parse().ok()).unwrap_or(20)
}

fn params_for(max_states: usize) -> LayerParams {
    // Los oráculos comparan contra Flat-Folder, que no tiene tope: sin tope.
    LayerParams { max_states, ..LayerParams::default().without_cap() }
}

/// ¿La asignación de un estado resuelto cumple TODAS las restricciones (la transitividad sin
/// reducir incluida)? Comprobación independiente de la búsqueda: reconstruye el problema y
/// pregunta a `infer` por cada restricción.
fn state_satisfies_everything(s: &engine::flat_layers::job::SolvedLayers) -> bool {
    use engine::flat_layers::constraints::for_each_transitivity;
    use engine::flat_layers::solver::{Inference, Propagator};
    let g = s.graph();
    let Ok(problem) = LayerProblem::build(g) else { return false };
    let zeros = vec![0usize; s.solution.components.len()];
    let Some(ba) = s.solution.assignment(&zeros, problem.bf.len()) else { return false };
    let pr = Propagator::new(g, &problem);
    let c = &problem.constraints;
    let mut forced = Vec::new();
    let mut ok = true;
    let mut check = |ty: ConstraintType, faces: &[u32]| {
        if !matches!(pr.infer(ty, faces, &ba, &mut forced), Ok(i) if i != Inference::Conflict) {
            ok = false;
        }
    };
    for f in &c.taco_taco {
        check(ConstraintType::TacoTaco, f);
    }
    for f in &c.taco_tortilla {
        check(ConstraintType::TacoTortilla, f);
    }
    for f in &c.tortilla_tortilla {
        check(ConstraintType::TortillaTortilla, f);
    }
    for_each_transitivity(&problem.bf, g, None, |a, b, t| {
        check(ConstraintType::Transitivity, &[a, b, t]);
    });
    ok
}

/// FNV-1a de 32 bits sobre las pilas por celda, con las celdas ordenadas como listas (no
/// depende de la numeración): la misma huella que escribe `ff_solve_dump.mjs`.
fn state_digest(state: &LayerState) -> String {
    let mut cells: Vec<&Vec<u32>> = state.stacks.iter().collect();
    cells.sort();
    let mut h: u32 = 2166136261;
    let mut mix = |x: u32| h = (h ^ x).wrapping_mul(16777619);
    for stack in cells {
        mix(stack.len() as u32 + 0x10000);
        for &f in stack {
            mix(f + 1);
        }
    }
    format!("{h:08x}")
}

/// La línea (sin el nombre) que escribe `ff_solve_dump.mjs`:
///   `OK \t |n0|n1|...| \t huella` · `UNSAT` · `UNSATC \t componente` · `ERR`
fn solve_line(mut job: FlatLayerJob) -> String {
    while job.step(u64::MAX) != JobStatus::Done {}
    match job.into_result() {
        Some(Ok(FlatLayers::Solved(s))) => {
            let counts: Vec<String> = s.solution.counts().iter().map(usize::to_string).collect();
            format!("OK\t|{}|\t{}", counts.join("|"), state_digest(&s.state))
        }
        Some(Ok(FlatLayers::Unsatisfiable(Unsatisfiability::Constraint(_)))) => "UNSAT".to_string(),
        Some(Ok(FlatLayers::Unsatisfiable(Unsatisfiability::Component { component, .. }))) => {
            format!("UNSATC\t{component}")
        }
        Some(Ok(FlatLayers::TooHard { .. })) | Some(Err(_)) | None => "ERR".to_string(),
    }
}

fn solve_line_of_cp(cp: &CreasePattern, max_states: usize) -> String {
    let frame = flat_frame(cp, 1e-7).unwrap_or_else(|d| panic!("sin frame: {:?}", d.issues));
    let input = FlatInput::from_cp(cp, &frame);
    let job = FlatLayerJob::from_input(
        input.clone(),
        marks_of_cp(cp),
        frame.face_flipped.clone(),
        params_for(max_states),
    );
    solve_line(job)
}

#[test]
fn la_busqueda_y_el_primer_estado_de_los_generados_coinciden_con_flat_folder() {
    // Cifras del JS de Flat-Folder (commit d500048, `ff_solve_dump.mjs`, lim 20) sobre el FOLD
    // exportado del MISMO patrón: soluciones por componente y huella del primer estado
    // (independiente de la numeración de celdas y de la isometría del desarrollo).
    let cases: [(&str, CreasePattern, &str); 6] = [
        ("acordeón", cp_of(generators::accordion(4, 2, 3, 1.0), "acordeón"), "OK\t|1|\t73c96d53"),
        (
            "miura 4x4",
            cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura 4x4"),
            "OK\t|1|\t419397bd",
        ),
        (
            "miura beta 1.2",
            miura_mal_asignado(
                cp_of(generators::miura(4, 4, 1.2, 0.8, 1.0), "miura beta 1.2"),
                1.0,
            ),
            "UNSAT",
        ),
        ("tree_star 5", cp_of(generators::tree_star(5, 1.0), "tree_star 5"), "OK\t|1|\t4fb61eee"),
        (
            "waterbomb 3",
            cp_of(generators::waterbomb(3, 1.0), "waterbomb 3"),
            "OK\t|1|20|\t346f095d",
        ),
        (
            "waterbomb 5",
            cp_of(generators::waterbomb(5, 1.0), "waterbomb 5"),
            "OK\t|1|20|\t96092ca1",
        ),
    ];
    for (what, cp, expected) in cases {
        assert_eq!(solve_line_of_cp(&cp, 20), expected, "{what}");
    }
}

// ------------------------------------------------------------------ ejemplos locales

fn examples_dir() -> Option<PathBuf> {
    std::env::var_os("FF_EXAMPLES_DIR").map(PathBuf::from).filter(|p| p.is_dir())
}

/// Columnas del CSV de Flat-Folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CsvRow {
    vertices: usize,
    edges: usize,
    faces: usize,
    /// Valor del CSV: `2^eps_i`.
    eps: u64,
    /// `variables, taco-taco, taco-tortilla, tortilla-tortilla, transitivity, reduced_trans`.
    solver: [u64; 6],
}

/// Las columnas se cuentan DESDE LA DERECHA (autor y título pueden llevar comas):
/// `vertices, edges, faces, eps, variables, taco-taco, taco-tortilla, tortilla-tortilla,
/// transitivity, reduced_trans, components, limited, states, component_assignments,
/// setup_sec, solve_sec`.
fn parse_csv(text: &str) -> Vec<(String, CsvRow)> {
    let mut rows = Vec::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        let n = f.len();
        if n < 19 {
            continue;
        }
        let num = |i: usize| f[n - i].trim().parse::<u64>().ok();
        let (Some(vertices), Some(edges), Some(faces), Some(eps)) =
            (num(16), num(15), num(14), num(13))
        else {
            continue;
        };
        let solver =
            [num(12), num(11), num(10), num(9), num(8), num(7)].map(|x| x.unwrap_or(u64::MAX));
        rows.push((
            f[0].trim().to_string(),
            CsvRow {
                vertices: vertices as usize,
                edges: edges as usize,
                faces: faces as usize,
                eps,
                solver,
            },
        ));
    }
    rows
}

#[test]
fn el_csv_se_lee_desde_la_derecha() {
    let text = "number,author,title,vertices,edges,faces,eps,variables,taco-taco,taco-tortilla,\
tortilla-tortilla,transitivity,reduced_trans,components,limited,states,component_assignments,\
setup_sec,solve_sec\n\
001,Traditional,Sailboat,23,42,20,8,158,42,116,0,724,444,2,no limit,4,|1|4|,0.0151,0.0007\n\
002,Ku,J. A B,extra,19,36,18,8,117,21,88,0,420,214,3,no limit,9,|1|3|3|,0.0072,0.0004\n";
    let rows = parse_csv(text);
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0].1,
        CsvRow { vertices: 23, edges: 42, faces: 20, eps: 8, solver: [158, 42, 116, 0, 724, 444] }
    );
    assert_eq!(
        rows[1].1,
        CsvRow { vertices: 19, edges: 36, faces: 18, eps: 8, solver: [117, 21, 88, 0, 420, 214] }
    );
}

/// Las columnas finales del CSV que el lote F1-E contrasta con el port: `limited`, `states` y
/// `component_assignments` (se cuentan desde la derecha, igual que en `parse_csv`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct CsvStates {
    /// `no limit` o el tope por componente con el que se generó la fila.
    limited: String,
    /// Estados plegados (producto de las soluciones por componente), tal cual en el CSV.
    states: String,
    /// `|n0|n1|...|`: soluciones por componente.
    assignments: String,
}

fn parse_csv_states(text: &str) -> Vec<(String, CsvStates)> {
    let mut rows = Vec::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        let n = f.len();
        if n < 19 {
            continue;
        }
        rows.push((
            f[0].trim().to_string(),
            CsvStates {
                limited: f[n - 5].trim().to_string(),
                states: f[n - 4].trim().to_string(),
                assignments: f[n - 3].trim().to_string(),
            },
        ));
    }
    rows
}

#[test]
fn el_csv_publica_estados_y_soluciones_por_componente() {
    let text = "number,author,title,vertices,edges,faces,eps,variables,taco-taco,taco-tortilla,\
tortilla-tortilla,transitivity,reduced_trans,components,limited,states,component_assignments,\
setup_sec,solve_sec\n\
001,Traditional,Sailboat,23,42,20,8,158,42,116,0,724,444,2,no limit,4,|1|4|,0.0151,0.0007\n\
002,Ku,J. A B,extra,19,36,18,8,117,21,88,0,420,214,3,10000,10000,|1|10000|,0.0072,0.0004\n";
    let rows = parse_csv_states(text);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, "001");
    assert_eq!(
        rows[0].1,
        CsvStates { limited: "no limit".into(), states: "4".into(), assignments: "|1|4|".into() }
    );
    assert_eq!(rows[1].0, "002");
    assert_eq!(
        rows[1].1,
        CsvStates {
            limited: "10000".into(),
            states: "10000".into(),
            assignments: "|1|10000|".into()
        }
    );
}

/// Envuelve en comillas cada NÚMERO del JSON: `serde_json` sin `float_roundtrip` redondea
/// mal 1 ulp al leer decimales, y el `eps` adaptativo del barrido depende del último bit.
/// Los números se leen luego con `str::parse`, que sí redondea bien.
fn quote_numbers(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let (mut i, mut in_str) = (0usize, false);
    while i < b.len() {
        let c = b[i] as char;
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < b.len() {
                out.push(b[i + 1] as char);
                i += 1;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
        } else if c == '"' {
            in_str = true;
            out.push(c);
            i += 1;
        } else if c.is_ascii_digit() || c == '-' {
            let start = i;
            while i < b.len() && matches!(b[i] as char, '0'..='9' | '-' | '+' | '.' | 'e' | 'E') {
                i += 1;
            }
            out.push('"');
            out.push_str(&text[start..i]);
            out.push('"');
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// Un FOLD de Flat-Folder sin pasar por el import del editor: vértices, aristas,
/// asignaciones y caras tal cual vienen en el archivo.
struct RawFold {
    v: Vec<Pt>,
    ev: Vec<[usize; 2]>,
    ea: Vec<String>,
    fv: Vec<Vec<usize>>,
}

fn parse_raw_fold(text: &str) -> Option<RawFold> {
    let j: serde_json::Value = serde_json::from_str(&quote_numbers(text)).ok()?;
    let num = |v: &serde_json::Value| -> Option<f64> { v.as_str()?.parse().ok() };
    let idx = |v: &serde_json::Value| -> Option<usize> { v.as_str()?.parse().ok() };
    let v = j["vertices_coords"]
        .as_array()?
        .iter()
        .map(|p| Some([num(&p[0])?, num(&p[1])?]))
        .collect::<Option<Vec<_>>>()?;
    let ev = j["edges_vertices"]
        .as_array()?
        .iter()
        .map(|e| Some([idx(&e[0])?, idx(&e[1])?]))
        .collect::<Option<Vec<_>>>()?;
    let ea = j["edges_assignment"]
        .as_array()?
        .iter()
        .map(|a| a.as_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()?;
    let fv = j["faces_vertices"]
        .as_array()?
        .iter()
        .map(|f| f.as_array()?.iter().map(idx).collect::<Option<Vec<_>>>())
        .collect::<Option<Vec<_>>>()?;
    Some(RawFold { v, ev, ea, fv })
}

/// Port de `V_FV_EV_EA_2_Vf_Ff` de Flat-Folder: el desarrollo plano QUE USA EL ORÁCULO.
/// Solo vive en este test: en producción el estado plano lo da `flat_diagnosis`, que
/// difiere en una isometría y en el ruido del último bit; el `eps` adaptativo depende de
/// ese ruido, así que para reproducir el CSV hay que inyectar las posiciones de Flat-Folder.
fn ff_folded_positions(raw: &RawFold) -> Option<(Vec<Pt>, Vec<bool>)> {
    use engine::flat_layers::math::{add, distsq, dot, mul, perp, sub, unit};
    use std::collections::{BTreeMap, BTreeSet};
    let (v, fv) = (&raw.v, &raw.fv);
    let mut ea_map: BTreeMap<(usize, usize), &str> = BTreeMap::new();
    for (i, e) in raw.ev.iter().enumerate() {
        let key = if e[0] < e[1] { (e[0], e[1]) } else { (e[1], e[0]) };
        ea_map.insert(key, raw.ea.get(i)?.as_str());
    }
    let mut ef_map: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (i, f) in fv.iter().enumerate() {
        for (j, &v1) in f.iter().enumerate() {
            let v2 = f[(j + 1) % f.len()];
            ef_map.insert((v2, v1), i);
        }
    }
    let mut vf: Vec<Option<Pt>> = vec![None; v.len()];
    let mut ff: Vec<bool> = vec![false; fv.len()];
    let f0 = fv.first()?;
    let (v1, v2) = (*f0.first()?, *f0.get(1)?);
    vf[v1] = Some(v[v1]);
    vf[v2] = Some(v[v2]);
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    let mut q: Vec<(usize, usize, usize, f64, bool)> = vec![(0, v1, v2, f64::INFINITY, true)];
    let mut next = 0usize;
    while next < q.len() {
        let (fi, i1, i2, _, s) = q[next];
        next += 1;
        if !seen.insert(fi) {
            continue;
        }
        ff[fi] = !s;
        let f = &fv[fi];
        let x = unit(sub(v[i2], v[i1]));
        let y = perp(x);
        let xf = unit(sub(vf[i2]?, vf[i1]?));
        let yf = perp(xf);
        let mut vi = *f.last()?;
        for &vj in f {
            if vf[vj].is_none() {
                let w = sub(v[vj], v[i1]);
                let dx = mul(xf, dot(w, x));
                let dy = mul(yf, dot(w, y) * if s { 1.0 } else { -1.0 });
                vf[vj] = Some(add(add(dx, dy), vf[i1]?));
            }
            let len = distsq(v[vi], v[vj]);
            let other = ef_map.get(&(vi, vj)).copied();
            let key = if vi < vj { (vi, vj) } else { (vj, vi) };
            let a = ea_map.get(&key).copied().unwrap_or("");
            let new_s = if matches!(a, "M" | "V" | "U") { !s } else { s };
            if let Some(g) = other {
                if !seen.contains(&g) {
                    q.push((g, vi, vj, len, new_s));
                    let mut i = q.len() - 1;
                    while i > next {
                        if q[i - 1].3 < len {
                            q.swap(i, i - 1);
                        } else {
                            break;
                        }
                        i -= 1;
                    }
                }
            }
            vi = vj;
        }
    }
    Some((vf.into_iter().collect::<Option<Vec<_>>>()?, ff))
}

/// Resultado de recorrer un conjunto de ejemplos.
#[derive(Default)]
struct SetReport {
    /// Ejemplos con grafo de solapamiento calculado.
    compared: usize,
    /// Ejemplos saltados (con su causa).
    skipped: Vec<String>,
    /// El grafo no se pudo construir: un fallo del port (nunca debería haber).
    overlay_errors: Vec<String>,
    /// Filas del CSV que coinciden en vértices, aristas, caras Y `eps`.
    csv_full_match: usize,
    /// El archivo no tiene los mismos vértices/aristas/caras que la fila del CSV (el CSV
    /// publicado es de otra versión de los archivos).
    csv_stale_counts: usize,
    /// Mismos conteos pero otro `eps` (el CSV es de otra versión del algoritmo o del
    /// desarrollo plano).
    csv_other_eps: usize,
    /// Líneas `conjunto/archivo \t eps_i \t puntos \t segmentos \t celdas`.
    stats_lines: Vec<String>,
    /// Líneas `conjunto/archivo`, y las seis cifras (variables, taco-taco, taco-tortilla,
    /// tortilla-tortilla, transitividad, reducida) separadas por tabuladores
    /// (solo ejemplos con <= `max_faces()` caras).
    constraint_lines: Vec<String>,
    /// Filas del CSV con el MISMO archivo (vértices, aristas, caras y eps) cuyas cifras del
    /// solver se comprobaron, y las que no coinciden.
    csv_solver_checked: usize,
    csv_solver_bad: Vec<String>,
    /// Filas del mismo archivo cuya columna `reduced_trans` difiere (informativo).
    csv_reduced_differs: usize,
    /// Errores del port al construir variables o restricciones (nunca debería haber).
    constraint_errors: Vec<String>,
    /// Líneas `conjunto/archivo`, un tabulador y `OK|UNSAT|ERR ...` de la preparación del solver (F1-C).
    prepare_lines: Vec<String>,
    /// Líneas `conjunto/archivo \t OK|UNSAT|UNSATC|ERR ...` de la búsqueda y el estado (F1-D).
    solve_lines: Vec<String>,
}

/// Tope de caras para medir restricciones en el oráculo (la transitividad crece como F^3):
/// `FF_MAX_FACES`, 120 por defecto (el mismo que usa `ff_constraints_dump.mjs`).
fn max_faces() -> usize {
    std::env::var("FF_MAX_FACES").ok().and_then(|v| v.parse().ok()).unwrap_or(120)
}

/// Las cifras del solver del CSV con el port: `[variables, taco-taco, taco-tortilla,
/// tortilla-tortilla, transitividad, reducida]`.
fn solver_figures(graph: &OverlayGraph) -> Result<[u64; 6], String> {
    let bf = variables_of(graph);
    let c = build_constraints(graph, &bf).map_err(|e| format!("{e:?}"))?;
    let ConstraintCounts { taco_taco, taco_tortilla, tortilla_tortilla } = c.counts();
    let cc = taco_tortilla_components(&c, graph.faces_cells.len());
    let t = count_transitivity(&bf, graph, Some(&cc));
    Ok([
        bf.len() as u64,
        taco_taco as u64,
        taco_tortilla as u64,
        tortilla_tortilla as u64,
        t.triples(),
        t.reduced_triples(),
    ])
}

fn figures_line(name: &str, f: &[u64; 6]) -> String {
    format!("{name}\t{}\t{}\t{}\t{}\t{}\t{}", f[0], f[1], f[2], f[3], f[4], f[5])
}

/// Un directorio de ejemplos (`instagram`, `grids`) contra su CSV. El CSV publica `eps`
/// como `2^eps_i`.
fn run_set(root: &std::path::Path, set: &str) -> SetReport {
    let mut rep = SetReport::default();
    let csv_path = root.join(format!("{set}_data.csv"));
    let Ok(csv) = std::fs::read_to_string(&csv_path) else {
        rep.skipped.push(format!("{set}: sin {}", csv_path.display()));
        return rep;
    };
    let rows = parse_csv(&csv);
    let mut files: Vec<PathBuf> = std::fs::read_dir(root.join(set))
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    files.sort();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".fold") {
            continue;
        }
        let number = name.chars().take(3).collect::<String>();
        let Some((_, row)) = rows.iter().find(|(n, _)| *n == number) else {
            rep.skipped.push(format!("{name}: sin fila en el CSV"));
            continue;
        };
        let text = std::fs::read_to_string(&path).expect("lee el ejemplo");
        let Some(raw) = parse_raw_fold(&text) else {
            rep.skipped.push(format!("{name}: FOLD ilegible"));
            continue;
        };
        let Some((positions, ff_flipped)) = ff_folded_positions(&raw) else {
            rep.skipped
                .push(format!("{name}: el desarrollo de Flat-Folder no cubre todos los vértices"));
            continue;
        };
        let input = FlatInput { positions, edges: raw.ev.clone(), faces: raw.fv.clone() };
        let graph = match build_overlay(&input) {
            Ok(g) => g,
            Err(e) => {
                rep.overlay_errors.push(format!("{name}: {e:?}"));
                continue;
            }
        };
        rep.compared += 1;
        let st = graph.stats(&input);
        rep.stats_lines.push(format!(
            "{set}/{name}\t{}\t{}\t{}\t{}",
            st.eps_i, st.points, st.segments, st.cells
        ));
        if input.faces.len() <= max_faces() {
            match solver_figures(&graph) {
                Ok(f) => {
                    rep.constraint_lines.push(figures_line(&format!("{set}/{name}"), &f));
                    let same_file = (st.vertices, st.edges, st.faces)
                        == (row.vertices, row.edges, row.faces)
                        && (1u64 << st.eps_i) == row.eps;
                    if same_file {
                        rep.csv_solver_checked += 1;
                        // La columna `reduced_trans` del CSV publicado NO se reproduce ni con el
                        // JS de Flat-Folder d500048 (medido: difiere en ~90 % de las filas, con
                        // las otras cinco columnas idénticas): es de otra versión del algoritmo.
                        // Se cuenta aparte y se contrasta contra el JS.
                        if f[5] != row.solver[5] {
                            rep.csv_reduced_differs += 1;
                        }
                        if f[..5] != row.solver[..5] {
                            rep.csv_solver_bad
                                .push(format!("{set}/{name}: port {f:?} != CSV {:?}", row.solver));
                        }
                    }
                }
                Err(e) => {
                    // Flat-Folder revienta (TypeError) cuando un par de una restricción no es
                    // variable; el port da un error tipado. El oráculo JS marca esas filas `ERR`.
                    rep.constraint_lines.push(format!("{set}/{name}\tERR"));
                    rep.constraint_errors.push(format!("{set}/{name}: {e}"));
                }
            }
        }
        if input.faces.len() <= max_faces() {
            let line = prepare_line(&graph, &raw_marks(&raw), &ff_flipped);
            rep.prepare_lines.push(format!("{set}/{name}	{line}"));
            let line = solve_line(FlatLayerJob::from_input(
                input.clone(),
                raw_marks(&raw),
                ff_flipped.clone(),
                params_for(solve_lim()),
            ));
            rep.solve_lines.push(format!("{set}/{name}\t{line}"));
        }
        let counts_match =
            (st.vertices, st.edges, st.faces) == (row.vertices, row.edges, row.faces);
        if !counts_match {
            rep.csv_stale_counts += 1;
        } else if (1u64 << st.eps_i) != row.eps {
            rep.csv_other_eps += 1;
        } else {
            rep.csv_full_match += 1;
        }
    }
    rep
}

/// Compara las cifras del port con el oráculo `FF_OVERLAY_ORACLE`: un TSV generado por
/// `engine/tests/oracle/ff_overlay_dump.mjs` con el JS de Flat-Folder sobre los mismos
/// archivos. Devuelve las discrepancias.
/// Ejemplos en los que el port se aparta DELIBERADAMENTE del JS d500048 (ver `mod.rs`,
/// desviación 6): dos aristas colineales del mismo par de caras sumaban dos veces sus caras al
/// recorrer las celdas, y salían celdas con caras repetidas (786 variables donde el CSV
/// publicado, de una versión posterior de Flat-Folder, da 782, y 4826 donde da 4825). Con la
/// corrección el port da EXACTAMENTE las cifras del CSV publicado.
const DELIBERATE_JS_DEVIATIONS: [&str; 2] =
    ["instagram/282_kei_Circus.fold", "instagram/288_xiao_Skating_Girl.fold"];

fn compare_with_js(ours: &[String], oracle_path: &std::path::Path) -> Vec<String> {
    let text = std::fs::read_to_string(oracle_path).expect("lee FF_OVERLAY_ORACLE");
    let theirs: std::collections::BTreeMap<&str, &str> =
        text.lines().filter_map(|l| l.split_once('\t')).collect();
    let mut bad = Vec::new();
    for line in ours {
        let (key, val) = line.split_once('\t').unwrap();
        match theirs.get(key) {
            Some(&want) if want == val => {}
            // El JS revienta (TypeError) con aristas colineales del mismo par de caras; el port las
            // trata como un pliegue (ver `mod.rs`, desviación 6) y da resultado: no es discrepancia.
            Some(&"ERR") => {}
            Some(_) if DELIBERATE_JS_DEVIATIONS.contains(&key) => {}
            Some(&want) => bad.push(format!("{key}: port {val:?} != JS {want:?}")),
            None => bad.push(format!("{key}: sin línea en el oráculo JS")),
        }
    }
    bad
}

#[test]
#[ignore = "necesita FF_EXAMPLES_DIR (la carpeta examples de Flat-Folder)"]
fn flat_layers_csv_oracle() {
    let Some(root) = examples_dir() else {
        eprintln!("SALTADO: FF_EXAMPLES_DIR no apunta a la carpeta examples de Flat-Folder");
        return;
    };
    let mut total = SetReport::default();
    for set in ["instagram", "grids"] {
        let r = run_set(&root, set);
        eprintln!(
            "{set}: comparados {}, saltados {}, errores de overlay {}; CSV: coincide en todo {}, \
             archivo distinto del CSV {}, mismo archivo y otro eps {}",
            r.compared,
            r.skipped.len(),
            r.overlay_errors.len(),
            r.csv_full_match,
            r.csv_stale_counts,
            r.csv_other_eps
        );
        for s in r.skipped.iter().take(5) {
            eprintln!("  saltado: {s}");
        }
        total.compared += r.compared;
        total.overlay_errors.extend(r.overlay_errors);
        total.csv_full_match += r.csv_full_match;
        total.csv_stale_counts += r.csv_stale_counts;
        total.csv_other_eps += r.csv_other_eps;
        total.stats_lines.extend(r.stats_lines);
        total.constraint_lines.extend(r.constraint_lines);
        total.csv_solver_checked += r.csv_solver_checked;
        total.csv_solver_bad.extend(r.csv_solver_bad);
        total.csv_reduced_differs += r.csv_reduced_differs;
        total.constraint_errors.extend(r.constraint_errors);
        total.prepare_lines.extend(r.prepare_lines);
        total.solve_lines.extend(r.solve_lines);
    }
    assert!(
        total.compared >= 20,
        "se esperaban >= 20 ejemplos comparables, hubo {}",
        total.compared
    );
    assert!(total.overlay_errors.is_empty(), "el port falla: {:?}", total.overlay_errors);
    // El CSV publicado NO es un oráculo exacto del `eps` (ver la cabecera): se exige solo que
    // la mayoría coincida, como comprobación de cordura.
    assert!(
        total.csv_full_match * 10 >= total.compared * 7,
        "el CSV coincide en {} de {}",
        total.csv_full_match,
        total.compared
    );
    // El oráculo EXACTO es el JS de Flat-Folder sobre los mismos archivos.
    match std::env::var_os("FF_OVERLAY_ORACLE").map(PathBuf::from) {
        Some(p) if p.is_file() => {
            let bad = compare_with_js(&total.stats_lines, &p);
            for b in bad.iter().take(20) {
                eprintln!("  DISCREPANCIA CON EL JS: {b}");
            }
            assert!(bad.is_empty(), "{} discrepancias con el JS de Flat-Folder", bad.len());
            eprintln!(
                "JS de Flat-Folder: {} de {} ejemplos idénticos",
                total.compared, total.compared
            );
        }
        _ => eprintln!(
            "SALTADO el contraste exacto con el JS: FF_OVERLAY_ORACLE no apunta a un TSV \
             (genéralo con engine/tests/oracle/ff_overlay_dump.mjs)"
        ),
    }

    // Variables y restricciones (lote F1-B). El oráculo EXACTO es el JS de Flat-Folder
    // (`FF_CONSTRAINTS_ORACLE`, TSV de `engine/tests/oracle/ff_constraints_dump.mjs`); el CSV
    // publicado solo se exige en las cinco columnas que reproduce, en las filas del MISMO
    // archivo, y una fila que difiera debe coincidir con el JS (CSV de otra versión).
    eprintln!(
        "solver: {} ejemplos medidos (<= {} caras); CSV: {} filas del mismo archivo \
         comprobadas (variables, taco-taco, taco-tortilla, tortilla-tortilla, transitividad), \
         {} discrepancias; reduced_trans distinta en {} (el CSV no la reproduce ni con el JS)",
        total.constraint_lines.len(),
        max_faces(),
        total.csv_solver_checked,
        total.csv_solver_bad.len(),
        total.csv_reduced_differs
    );
    // Un par sin variable es un error tipado en el port y un TypeError en Flat-Folder: las
    // filas `ERR` se contrastan con el JS (medido: 1 en 611, `347_morisawa_Raccoon`).
    for e in &total.constraint_errors {
        eprintln!("  error de restricciones (¿también en el JS?): {e}");
    }
    assert!(
        total.constraint_errors.len() * 100 <= total.constraint_lines.len(),
        "demasiados errores al construir restricciones: {:?}",
        total.constraint_errors
    );
    assert!(
        total.constraint_lines.len() >= 20,
        "se esperaban >= 20 ejemplos con restricciones, hubo {}",
        total.constraint_lines.len()
    );
    let js_checked = match std::env::var_os("FF_CONSTRAINTS_ORACLE").map(PathBuf::from) {
        Some(p) if p.is_file() => {
            let bad = compare_with_js(&total.constraint_lines, &p);
            for b in bad.iter().take(20) {
                eprintln!("  DISCREPANCIA CON EL JS: {b}");
            }
            assert!(bad.is_empty(), "{} discrepancias con el JS de Flat-Folder", bad.len());
            eprintln!(
                "JS de Flat-Folder: {} de {} ejemplos con las mismas cifras del solver",
                total.constraint_lines.len(),
                total.constraint_lines.len()
            );
            true
        }
        _ => {
            eprintln!(
                "SALTADO el contraste exacto con el JS: FF_CONSTRAINTS_ORACLE no apunta a un TSV \
                 (genéralo con engine/tests/oracle/ff_constraints_dump.mjs)"
            );
            false
        }
    };
    for b in total.csv_solver_bad.iter().take(20) {
        eprintln!("  DISCREPANCIA CON EL CSV (fila de otra versión si el JS coincide): {b}");
    }
    // Sin JS no hay forma de explicar una fila distinta: se tolera <= 1 % (medido: 1 de 298,
    // `282_kei_Circus`, cuyo CSV da 782 variables y el JS de Flat-Folder, igual que el port, 786).
    let allowed =
        if js_checked { total.csv_solver_checked / 20 } else { total.csv_solver_checked / 100 };
    assert!(
        total.csv_solver_bad.len() <= allowed,
        "{} discrepancias con el CSV",
        total.csv_solver_bad.len()
    );
    // Preparación del solver (lote F1-C): `initial_assignment` + `get_components` contra el JS
    // (`FF_PREPARE_ORACLE`, TSV de `engine/tests/oracle/ff_prepare_dump.mjs`). Las seis cifras
    // del CSV, la reducida incluida (que el CSV publicado no reproduce, el JS sí), las
    // componentes y las caras en conflicto de los insatisfacibles.
    let unsat = total.prepare_lines.iter().filter(|l| l.contains("\tUNSAT\t")).count();
    eprintln!(
        "preparación: {} ejemplos (<= {} caras), {} insatisfacibles",
        total.prepare_lines.len(),
        max_faces(),
        unsat
    );
    match std::env::var_os("FF_PREPARE_ORACLE").map(PathBuf::from) {
        Some(p) if p.is_file() => {
            let bad = compare_with_js(&total.prepare_lines, &p);
            for b in bad.iter().take(20) {
                eprintln!("  DISCREPANCIA CON EL JS: {b}");
            }
            assert!(bad.is_empty(), "{} discrepancias con el JS de Flat-Folder", bad.len());
            eprintln!(
                "JS de Flat-Folder: {} de {} ejemplos con la misma preparación",
                total.prepare_lines.len(),
                total.prepare_lines.len()
            );
        }
        _ => eprintln!(
            "SALTADO el contraste exacto con el JS: FF_PREPARE_ORACLE no apunta a un TSV \
             (genéralo con engine/tests/oracle/ff_prepare_dump.mjs)"
        ),
    }
    // Búsqueda y estado (lote F1-D): componentes resueltas, estados hallados por componente
    // (hasta `FF_SOLVE_LIM`, 20 por defecto) y huella del PRIMER estado, contra el JS
    // (`FF_SOLVE_ORACLE`, TSV de `engine/tests/oracle/ff_solve_dump.mjs`).
    let ok = total.solve_lines.iter().filter(|l| l.contains("\tOK\t")).count();
    let unsat = total.solve_lines.iter().filter(|l| l.contains("\tUNSAT")).count();
    eprintln!(
        "búsqueda: {} ejemplos (<= {} caras, lim {}): {ok} con estado, {unsat} insatisfacibles",
        total.solve_lines.len(),
        max_faces(),
        solve_lim()
    );
    match std::env::var_os("FF_SOLVE_ORACLE").map(PathBuf::from) {
        Some(p) if p.is_file() => {
            let bad = compare_with_js(&total.solve_lines, &p);
            for b in bad.iter().take(20) {
                eprintln!("  DISCREPANCIA CON EL JS: {b}");
            }
            assert!(bad.is_empty(), "{} discrepancias con el JS de Flat-Folder", bad.len());
            eprintln!(
                "JS de Flat-Folder: {} de {} ejemplos con los mismos estados y el mismo primer estado",
                total.solve_lines.len(),
                total.solve_lines.len()
            );
        }
        _ => eprintln!(
            "SALTADO el contraste exacto con el JS: FF_SOLVE_ORACLE no apunta a un TSV \
             (genéralo con engine/tests/oracle/ff_solve_dump.mjs)"
        ),
    }
}

/// Las 12 instancias insatisfacibles publicadas por Flat-Folder (`examples/unsatisfiable`):
/// el port las detecta TODAS como `Unsatisfiable`, con caras en conflicto no vacías y, si
/// `FF_PREPARE_ORACLE` apunta al TSV del JS, idénticas a las de Flat-Folder (tipo de
/// restricción, caras y caras en conflicto). `FF_MAX_FACES_UNSAT` (1000 por defecto) acota
/// el tamaño.
#[test]
#[ignore = "necesita FF_EXAMPLES_DIR (la carpeta examples de Flat-Folder)"]
fn flat_layers_unsatisfiable_oracle() {
    let Some(root) = examples_dir() else {
        eprintln!("SALTADO: FF_EXAMPLES_DIR no apunta a la carpeta examples de Flat-Folder");
        return;
    };
    let max: usize =
        std::env::var("FF_MAX_FACES_UNSAT").ok().and_then(|v| v.parse().ok()).unwrap_or(1000);
    let dir = root.join("unsatisfiable");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        eprintln!("SALTADO: no hay {}", dir.display());
        return;
    };
    let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    files.sort();
    let mut lines = Vec::new();
    let mut detected = 0usize;
    let mut checked = 0usize;
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".fold") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("lee el ejemplo");
        let raw = parse_raw_fold(&text).unwrap_or_else(|| panic!("{name}: FOLD ilegible"));
        if raw.fv.len() > max {
            eprintln!("  saltado por tamaño ({} caras): {name}", raw.fv.len());
            continue;
        }
        let (positions, flipped) = ff_folded_positions(&raw)
            .unwrap_or_else(|| panic!("{name}: el desarrollo no cubre todos los vértices"));
        let input = FlatInput { positions, edges: raw.ev.clone(), faces: raw.fv.clone() };
        let graph = build_overlay(&input).unwrap_or_else(|e| panic!("{name}: overlay {e:?}"));
        let line = prepare_line(&graph, &raw_marks(&raw), &flipped);
        checked += 1;
        eprintln!("  {name}: {}", line.chars().take(110).collect::<String>());
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.first() == Some(&"UNSAT") {
            detected += 1;
            assert!(
                fields.get(3).is_some_and(|c| !c.is_empty()),
                "{name}: caras en conflicto vacías"
            );
        }
        lines.push(format!("unsatisfiable/{name}\t{line}"));
    }
    assert!(checked >= 1, "no se comprobó ninguna instancia");
    assert_eq!(detected, checked, "el port debe detectar TODAS como insatisfacibles");
    eprintln!("insatisfacibles detectadas: {detected} de {checked}");
    match std::env::var_os("FF_PREPARE_ORACLE").map(PathBuf::from) {
        Some(p) if p.is_file() => {
            let bad = compare_with_js(&lines, &p);
            for b in bad.iter().take(20) {
                eprintln!("  DISCREPANCIA CON EL JS: {b}");
            }
            assert!(bad.is_empty(), "{} discrepancias con el JS de Flat-Folder", bad.len());
            eprintln!(
                "JS de Flat-Folder: {checked} de {checked} con las mismas caras en conflicto"
            );
        }
        _ => {
            eprintln!("SALTADO el contraste exacto con el JS: FF_PREPARE_ORACLE no apunta a un TSV")
        }
    }
}

/// Casos CÍCLICOS de Flat-Folder (`FF_EXAMPLES_DIR`): el port da `Solved` con un estado cuyo
/// orden entre celdas tiene un ciclo (válido: cada celda es un orden total). Medido con el JS
/// (primer estado, 350 caras o menos): 50 de 230 diseños de instagram; los de este test son
/// los más pequeños. Si `FF_SOLVE_ORACLE` apunta al TSV del JS, el primer estado (huella) es
/// idéntico al de Flat-Folder.
#[test]
#[ignore = "necesita FF_EXAMPLES_DIR (la carpeta examples de Flat-Folder)"]
fn flat_layers_cyclic_oracle() {
    let Some(root) = examples_dir() else {
        eprintln!("SALTADO: FF_EXAMPLES_DIR no apunta a la carpeta examples de Flat-Folder");
        return;
    };
    let names = [
        "instagram/006_ku_Thirds_Pinwheel.fold",
        "instagram/102_traditionaloripa_Pinwheel.fold",
        "instagram/007_ku_Pinwheel_Pockets.fold",
        "grids/002_brown_2x2_D1.fold",
        "grids/026_brown_4x4_A4.fold",
        "grids/320_brown_4x4_D60.fold",
    ];
    let oracle: Option<std::collections::BTreeMap<String, String>> =
        std::env::var_os("FF_SOLVE_ORACLE")
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| {
                t.lines()
                    .filter_map(|l| l.split_once('\t'))
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect()
            });
    let mut checked = 0usize;
    for name in names {
        let path = root.join(name);
        let Ok(text) = std::fs::read_to_string(&path) else {
            eprintln!("  saltado (no existe): {name}");
            continue;
        };
        let raw = parse_raw_fold(&text).unwrap_or_else(|| panic!("{name}: FOLD ilegible"));
        let (positions, flipped) = ff_folded_positions(&raw)
            .unwrap_or_else(|| panic!("{name}: el desarrollo no cubre todos los vértices"));
        let input = FlatInput { positions, edges: raw.ev.clone(), faces: raw.fv.clone() };
        let faces = input.faces.len();
        let mut job =
            FlatLayerJob::from_input(input, raw_marks(&raw), flipped, params_for(solve_lim()));
        while job.step(u64::MAX) != JobStatus::Done {}
        let s = match job.into_result() {
            Some(Ok(FlatLayers::Solved(s))) => s,
            other => panic!("{name}: debía estar resuelto: {other:?}"),
        };
        assert!(s.state.has_global_cycle(faces), "{name}: el primer estado debía ser cíclico");
        assert!(s.state.stacks.iter().all(|st| !st.is_empty()));
        let line = format!(
            "OK\t|{}|\t{}",
            s.solution.counts().iter().map(usize::to_string).collect::<Vec<_>>().join("|"),
            state_digest(&s.state)
        );
        if let Some(o) = &oracle {
            match o.get(name) {
                Some(want) => assert_eq!(&line, want, "{name}: distinto del JS"),
                None => {
                    eprintln!("  {name}: sin línea en el oráculo (¿más caras que FF_MAX_FACES?)")
                }
            }
        }
        eprintln!("  {name}: {faces} caras, estado cíclico, {line}");
        checked += 1;
    }
    assert!(checked >= 1, "no se comprobó ningún caso cíclico");
}

/// El corpus de terceros ya importado (FOLD exportados en `ORIGAMI_FOLD_DIR`, defecto
/// `C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0\`): qué dice F0 + F1 de cada
/// patrón. `ORIGAMI_WORK_CAP` (propagaciones por componente; 5_000_000 por defecto) acota la
/// búsqueda. Solo imprime y comprueba lo que NO depende de la medición: que no haya pánico y
/// que el resultado sea reproducible; los veredictos van al informe del lote.
#[test]
#[ignore = "corpus local: lee los FOLD exportados de ORIGAMI_FOLD_DIR"]
fn flat_layers_corpus() {
    let dir = std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0"));
    let cap: u64 =
        std::env::var("ORIGAMI_WORK_CAP").ok().and_then(|v| v.parse().ok()).unwrap_or(5_000_000);
    let mut seen = 0usize;
    for name in ["bookman", "genericman16", "hutao", "dragon_drop_cp"] {
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.fold"))) else {
            eprintln!("SALTADO: no existe {name}.fold en {}", dir.display());
            continue;
        };
        let cp = formats::fold::from_fold(&text).unwrap_or_else(|e| panic!("{name}: {e:?}")).cp;
        let params = LayerParams { work_cap: Some(cap), ..LayerParams::default() };
        let t = std::time::Instant::now();
        let r = engine::flat_layers::job::solve_flat_layers(&cp, &params);
        let elapsed = t.elapsed();
        let summary = match &r {
            Ok(FlatLayers::Solved(s)) => {
                assert!(state_satisfies_everything(s), "{name}: el estado viola una restricción");
                format!(
                    "Solved: {} variables, {} componentes, estado {}, ciclico={}, restricciones OK",
                    s.stats.variables,
                    s.stats.components,
                    state_digest(&s.state),
                    s.state.has_global_cycle(cp.faces.len())
                )
            }
            Ok(FlatLayers::Unsatisfiable(u)) => format!("Unsatisfiable: {u:?}")
                .chars()
                .take(160)
                .collect::<String>(),
            Ok(FlatLayers::TooHard { component, size, explored, found }) => format!(
                "TooHard: componente {component} de {size} variables, {explored} propagaciones, {found} estados"
            ),
            Err(e) => format!("Error previo: {e:?}").chars().take(160).collect::<String>(),
        };
        eprintln!("  {name} ({} caras): {summary} [{elapsed:?}]", cp.faces.len());
        // Reproducible: la misma entrada da el mismo resultado.
        let again = engine::flat_layers::job::solve_flat_layers(&cp, &params);
        assert_eq!(format!("{r:?}"), format!("{again:?}"), "{name}: resultado no reproducible");
        seen += 1;
    }
    if seen == 0 {
        eprintln!("SALTADO: ORIGAMI_FOLD_DIR no tiene los FOLD del corpus");
    }
}

// ------------------------------------------------------- estados y rendimiento (F1-E)

/// Un ejemplo local de Flat-Folder listo para el port, con sus filas del CSV.
struct LocalExample {
    /// `conjunto/archivo`.
    key: String,
    row: CsvRow,
    csv: CsvStates,
    /// `setup_sec` y `solve_sec` publicados.
    csv_secs: (f64, f64),
    input: FlatInput,
    marks: Vec<EdgeMark>,
    flipped: Vec<bool>,
}

impl LocalExample {
    fn job(&self, params: LayerParams) -> FlatLayerJob {
        FlatLayerJob::from_input(
            self.input.clone(),
            self.marks.clone(),
            self.flipped.clone(),
            params,
        )
    }
}

/// Los ejemplos de `set` con fila en el CSV y a lo sumo `max_faces` caras, en orden de nombre.
fn load_examples(root: &std::path::Path, set: &str, max_faces: usize) -> Vec<LocalExample> {
    let Ok(csv) = std::fs::read_to_string(root.join(format!("{set}_data.csv"))) else {
        eprintln!("SALTADO {set}: sin {set}_data.csv");
        return Vec::new();
    };
    let rows = parse_csv(&csv);
    let states = parse_csv_states(&csv);
    let secs: std::collections::BTreeMap<String, (f64, f64)> = csv
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            let n = f.len();
            (n >= 19).then(|| {
                let sec = |i: usize| f[n - i].trim().parse().unwrap_or(f64::NAN);
                (f[0].trim().to_string(), (sec(2), sec(1)))
            })
        })
        .collect();
    let mut files: Vec<PathBuf> = std::fs::read_dir(root.join(set))
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    files.sort();
    let mut out = Vec::new();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".fold") {
            continue;
        }
        let number: String = name.chars().take(3).collect();
        let (Some((_, row)), Some((_, st)), Some(&csv_secs)) = (
            rows.iter().find(|(n, _)| *n == number),
            states.iter().find(|(n, _)| *n == number),
            secs.get(&number),
        ) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Some(raw) = parse_raw_fold(&text) else { continue };
        if raw.fv.len() > max_faces {
            continue;
        }
        let Some((positions, flipped)) = ff_folded_positions(&raw) else { continue };
        out.push(LocalExample {
            key: format!("{set}/{name}"),
            row: *row,
            csv: st.clone(),
            csv_secs,
            marks: raw_marks(&raw),
            input: FlatInput { positions, edges: raw.ev.clone(), faces: raw.fv.clone() },
            flipped,
        });
    }
    out
}

/// ¿Es el MISMO archivo que el de la fila del CSV? (vértices, aristas, caras y `eps`).
fn same_file_as_csv(ex: &LocalExample, solved: &engine::flat_layers::job::SolvedLayers) -> bool {
    let o = solved.stats.overlay;
    (o.vertices, o.edges, o.faces) == (ex.row.vertices, ex.row.edges, ex.row.faces)
        && (1u64 << o.eps_i) == ex.row.eps
}

/// Columna `states` del CSV: los estados por componente con el MISMO tope que el CSV
/// (`FF_STATES_LIM`, 10000 por defecto), en las filas del mismo archivo. Exige
/// `component_assignments` y `states` IDÉNTICOS a los publicados. `FF_STATES_MAX_FACES`
/// (120 por defecto) acota el tamaño.
#[test]
#[ignore = "necesita FF_EXAMPLES_DIR (la carpeta examples de Flat-Folder)"]
fn flat_layers_csv_states_oracle() {
    let Some(root) = examples_dir() else {
        eprintln!("SALTADO: FF_EXAMPLES_DIR no apunta a la carpeta examples de Flat-Folder");
        return;
    };
    let max_faces: usize =
        std::env::var("FF_STATES_MAX_FACES").ok().and_then(|v| v.parse().ok()).unwrap_or(120);
    let lim: usize =
        std::env::var("FF_STATES_LIM").ok().and_then(|v| v.parse().ok()).unwrap_or(10_000);
    let (mut compared, mut stale, mut limited_rows, mut capped_rows) =
        (0usize, 0usize, 0usize, 0usize);
    let mut bad: Vec<String> = Vec::new();
    let started = std::time::Instant::now();
    for set in ["instagram", "grids"] {
        for ex in load_examples(&root, set, max_faces) {
            let mut job = ex.job(params_for(lim));
            while job.step(u64::MAX) != JobStatus::Done {}
            let Some(Ok(FlatLayers::Solved(s))) = job.into_result() else {
                bad.push(format!("{}: sin estado", ex.key));
                continue;
            };
            if !same_file_as_csv(&ex, &s) {
                stale += 1;
                continue;
            }
            compared += 1;
            let ours: Vec<usize> = s.solution.counts();
            let csv_counts: Vec<u128> = ex
                .csv
                .assignments
                .split('|')
                .filter(|x| !x.is_empty())
                .filter_map(|x| x.parse().ok())
                .collect();
            if ex.csv.limited != "no limit" {
                limited_rows += 1;
            }
            // Una componente en nuestro tope solo puede compararse como «el CSV da al menos
            // tanto»; las demás (y los estados totales, si ninguna toca el tope) por igualdad.
            let capped = ours.contains(&lim);
            let same_len = ours.len() == csv_counts.len();
            let ok = same_len
                && ours.iter().zip(&csv_counts).all(|(&n, &c)| {
                    if n == lim {
                        c >= lim as u128
                    } else {
                        c == n as u128
                    }
                })
                && (capped || s.states().to_string() == ex.csv.states);
            if capped {
                capped_rows += 1;
            }
            if !ok {
                bad.push(format!(
                    "{}: port {ours:?} / {} != CSV {} / {}",
                    ex.key,
                    s.states(),
                    ex.csv.assignments,
                    ex.csv.states
                ));
            }
        }
    }
    eprintln!(
        "estados: {compared} filas del mismo archivo comparadas (<= {max_faces} caras, tope {lim}), \
         {limited_rows} con tope en el CSV, {capped_rows} tocan nuestro tope (comparadas como «al menos»), {stale} de otra versión, {} discrepancias, {:?}",
        bad.len(),
        started.elapsed()
    );
    for b in bad.iter().take(20) {
        eprintln!("  DISCREPANCIA: {b}");
    }
    assert!(compared >= 20, "se esperaban >= 20 filas comparables, hubo {compared}");
    assert!(bad.is_empty(), "{} discrepancias con el CSV", bad.len());
}

/// Rendimiento del PRIMER estado (`max_states = 1`, sin tope) sobre los ejemplos locales:
/// mediana y p90 del tiempo total (overlay + problema + asignación inicial + búsqueda +
/// estado), con el tiempo del CSV (setup+solve del JS, todos los estados) de las MISMAS filas
/// al lado. `FF_PERF_MAX_FACES` (400 por defecto) y `FF_PERF_MIN_FACES` (0) acotan el tamaño; `FF_PERF_OUT` escribe un
/// TSV `ejemplo caras variables ms unidades unidades_de_busqueda csv_ms`. Cada ejemplo rápido
/// (< 1 s) se corre DOS veces y se exige el mismo resultado (determinismo).
#[test]
#[ignore = "necesita FF_EXAMPLES_DIR; mide tiempos: ejecutar con --profile ci y --nocapture"]
fn flat_layers_perf() {
    let Some(root) = examples_dir() else {
        eprintln!("SALTADO: FF_EXAMPLES_DIR no apunta a la carpeta examples de Flat-Folder");
        return;
    };
    let max_faces: usize =
        std::env::var("FF_PERF_MAX_FACES").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    let min_faces: usize =
        std::env::var("FF_PERF_MIN_FACES").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut ms: Vec<f64> = Vec::new();
    let mut csv_total: Vec<f64> = Vec::new();
    let mut tsv = String::new();
    let mut max_search_units = 0u64;
    let mut max_overlay = (0.0f64, String::new(), 0usize);
    let mut max_overlay_step = (0.0f64, String::new(), 0usize);
    let mut slowest = (String::new(), 0.0f64);
    for set in ["instagram", "grids"] {
        for ex in load_examples(&root, set, max_faces) {
            if ex.input.faces.len() <= min_faces {
                continue;
            }
            let t = std::time::Instant::now();
            let mut job = ex.job(params_for(1));
            let mut search_from: Option<u64> = None;
            // El overlay es de varias unidades (un barrido del eps por paso): se mide el total
            // y el paso más caro.
            let mut overlay_step = 0.0f64;
            while job.phase() == engine::flat_layers::job::LayerPhase::Overlay {
                let s = std::time::Instant::now();
                if job.step(1) == JobStatus::Done {
                    break;
                }
                overlay_step = overlay_step.max(s.elapsed().as_secs_f64() * 1000.0);
            }
            if overlay_step > max_overlay_step.0 {
                max_overlay_step = (overlay_step, ex.key.clone(), ex.input.faces.len());
            }
            let overlay_ms = t.elapsed().as_secs_f64() * 1000.0;
            if overlay_ms > max_overlay.0 {
                max_overlay = (overlay_ms, ex.key.clone(), ex.input.faces.len());
            }
            while job.step(256) != JobStatus::Done {
                if search_from.is_none()
                    && job.phase() == engine::flat_layers::job::LayerPhase::Search
                {
                    search_from = Some(job.units_done());
                }
            }
            let elapsed = t.elapsed().as_secs_f64() * 1000.0;
            let units = job.units_done();
            let result = job.into_result();
            let Some(Ok(FlatLayers::Solved(s))) = result else {
                eprintln!("  {}: sin estado ({result:?})", ex.key);
                continue;
            };
            if !same_file_as_csv(&ex, &s) {
                continue;
            }
            let search_units = units.saturating_sub(search_from.unwrap_or(units));
            max_search_units = max_search_units.max(search_units);
            if elapsed < 1000.0 {
                let mut again = ex.job(params_for(1));
                while again.step(u64::MAX) != JobStatus::Done {}
                let Some(Ok(FlatLayers::Solved(s2))) = again.into_result() else {
                    panic!("{}: la segunda corrida no resolvió", ex.key);
                };
                assert_eq!(state_digest(&s.state), state_digest(&s2.state), "{}", ex.key);
                assert_eq!(s.solution.counts(), s2.solution.counts(), "{}", ex.key);
            }
            if elapsed > slowest.1 {
                slowest = (ex.key.clone(), elapsed);
            }
            let csv_ms = (ex.csv_secs.0 + ex.csv_secs.1) * 1000.0;
            ms.push(elapsed);
            csv_total.push(csv_ms);
            tsv.push_str(&format!(
                "{}\t{}\t{}\t{elapsed:.3}\t{units}\t{search_units}\t{csv_ms:.1}\n",
                ex.key,
                ex.input.faces.len(),
                s.stats.variables,
            ));
        }
    }
    let quantile = |v: &[f64], q: f64| -> f64 {
        let mut s = v.to_vec();
        s.sort_by(|a, b| a.total_cmp(b));
        s.get(((s.len().max(1) - 1) as f64 * q) as usize).copied().unwrap_or(f64::NAN)
    };
    eprintln!(
        "rendimiento ({} ejemplos del mismo archivo, <= {max_faces} caras, primer estado):\n  \
         port: mediana {:.1} ms, p90 {:.1} ms, máx {:.1} ms ({})\n  \
         CSV (JS, setup+solve, todos los estados): mediana {:.1} ms, p90 {:.1} ms\n  \
         unidades de búsqueda máximas en un ejemplo: {max_search_units}
           overlay entero más caro: {:.1} ms en {} ({} caras); paso de overlay más caro:          {:.1} ms en {} ({} caras)",
        ms.len(),
        quantile(&ms, 0.5),
        quantile(&ms, 0.9),
        quantile(&ms, 1.0),
        slowest.0,
        quantile(&csv_total, 0.5),
        quantile(&csv_total, 0.9),
        max_overlay.0,
        max_overlay.1,
        max_overlay.2,
        max_overlay_step.0,
        max_overlay_step.1,
        max_overlay_step.2,
    );
    if let Some(out) = std::env::var_os("FF_PERF_OUT") {
        std::fs::write(out, tsv).expect("escribe FF_PERF_OUT");
    }
    assert!(min_faces > 0 || ms.len() >= 20, "se esperaban >= 20 ejemplos, hubo {}", ms.len());
}

/// Coste de UNA propagación de la búsqueda (la unidad del tope `work_cap`) en los ejemplos
/// locales: para cada ejemplo se prepara el job hasta la fase de búsqueda y se le deja buscar
/// hasta `max_states = 10000` con un tope de `FF_RATE_CAP` unidades (2000 por defecto), midiendo
/// el tiempo de la búsqueda. Imprime la distribución de µs por unidad y cuántos ejemplos
/// agotan el tope. `FF_RATE_MAX_FACES` (400) y `FF_RATE_MIN_FACES` (0) acotan el tamaño;
/// `FF_RATE_OUT` escribe `ejemplo caras variables unidades ms resultado`.
#[test]
#[ignore = "necesita FF_EXAMPLES_DIR; mide tiempos: ejecutar con --profile ci y --nocapture"]
fn flat_layers_search_rate() {
    let Some(root) = examples_dir() else {
        eprintln!("SALTADO: FF_EXAMPLES_DIR no apunta a la carpeta examples de Flat-Folder");
        return;
    };
    let env = |k: &str, d: usize| -> usize {
        std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
    };
    let (max_faces, min_faces, cap) =
        (env("FF_RATE_MAX_FACES", 400), env("FF_RATE_MIN_FACES", 0), env("FF_RATE_CAP", 2000));
    let mut tsv = String::new();
    let mut rates: Vec<f64> = Vec::new();
    let (mut measured, mut capped) = (0usize, 0usize);
    for set in ["instagram", "grids"] {
        for ex in load_examples(&root, set, max_faces) {
            if ex.input.faces.len() <= min_faces {
                continue;
            }
            let params = LayerParams {
                max_states: 10_000,
                work_cap: Some(cap as u64),
                ..LayerParams::default()
            };
            let mut job = ex.job(params);
            // Hasta la fase de búsqueda (un paso de 1 unidad no se pasa de fase).
            while job.phase() != engine::flat_layers::job::LayerPhase::Search {
                if job.step(1) == JobStatus::Done {
                    break;
                }
            }
            if job.phase() != engine::flat_layers::job::LayerPhase::Search {
                continue;
            }
            let before = job.units_done();
            let t = std::time::Instant::now();
            while job.step(u64::MAX) != JobStatus::Done {}
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let units = job.units_done() - before;
            let kind = match job.into_result() {
                Some(Ok(FlatLayers::Solved(s))) if !same_file_as_csv(&ex, &s) => continue,
                Some(Ok(FlatLayers::Solved(_))) => "Solved",
                Some(Ok(FlatLayers::TooHard { .. })) => {
                    capped += 1;
                    "TooHard"
                }
                _ => continue,
            };
            if units >= 50 {
                rates.push(ms * 1000.0 / units as f64);
            }
            measured += 1;
            tsv.push_str(&format!(
                "{}\t{}\t{}\t{units}\t{ms:.3}\t{kind}\n",
                ex.key,
                ex.input.faces.len(),
                ex.row.faces
            ));
        }
    }
    rates.sort_by(|a, b| a.total_cmp(b));
    let q = |q: f64| rates.get(((rates.len().max(1) - 1) as f64 * q) as usize).copied();
    eprintln!(
        "búsqueda: {measured} ejemplos, {capped} agotan el tope de {cap} unidades; µs por \
         unidad (ejemplos con >= 50 unidades, {}): mediana {:?}, p90 {:?}, máx {:?}",
        rates.len(),
        q(0.5),
        q(0.9),
        q(1.0)
    );
    if let Some(out) = std::env::var_os("FF_RATE_OUT") {
        std::fs::write(out, tsv).expect("escribe FF_RATE_OUT");
    }
}

/// Objetivo de rendimiento de F1-E: el waterbomb 5 (100 caras, 4950 variables, 161700
/// transitividades) da su primer estado en menos de 1 s nativo (perfil `ci`). Medido: ver
/// `sdd/estado-plano-con-capas/thresholds`; el margen es de más de dos órdenes de magnitud, por
/// eso el test no es frágil en un CI lento.
#[test]
fn el_waterbomb_5_da_su_primer_estado_en_menos_de_un_segundo() {
    let cp = cp_of(generators::waterbomb(5, 1.0), "waterbomb 5");
    let t = std::time::Instant::now();
    let r = engine::flat_layers::job::solve_flat_layers(&cp, &LayerParams::default());
    let elapsed = t.elapsed();
    eprintln!("waterbomb 5, primer estado con el tope por defecto: {elapsed:?}");
    match r {
        Ok(FlatLayers::Solved(s)) => assert_eq!(s.stats.variables, 4950),
        other => panic!("el waterbomb 5 debía resolverse: {:?}", other.map(|_| ())),
    }
    assert!(elapsed.as_secs_f64() < 1.0, "tardó {elapsed:?}");
}
