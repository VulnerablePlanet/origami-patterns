//! Cálculo automático de montes y valles (`engine::mv_assign`): con los pliegues libres el
//! resolvedor de capas encuentra un orden válido y de él se lee la asignación.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_diagnosis::FlatIssue;
use engine::flat_figure::{FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus};
use engine::flat_fold::FlatFoldViolationKind;
use engine::mv_assign::{
    assign_mountain_valley, AssignOutcome, AssignParams, AssignStatus, Assigned, MvAssignJob,
};
use nalgebra::Point2;
use CreaseAssignment::{Border, Flat, Mountain, Valley};

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const SINGLE_VERTEX_MIURA: &str = include_str!("fixtures/single_vertex_miura.json");
const KAWASAKI_VIOLATION: &str = include_str!("fixtures/kawasaki_violation.json");

fn load(json: &str) -> CreasePattern {
    CreasePattern::from_json_str(json).expect("fixture")
}

fn vertex(x: f64, y: f64) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: true }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease { v0, v1, assignment, target_fold_angle: 0.0 }
}

/// Tira [0,length]x[0,1] con pliegues verticales en `folds` (x, asignación).
fn strip(length: f64, folds: &[(f64, CreaseAssignment)]) -> CreasePattern {
    let n = folds.len();
    let mut xs = vec![0.0];
    xs.extend(folds.iter().map(|f| f.0));
    xs.push(length);
    let mut vertices: Vec<Vertex> = xs.iter().map(|&x| vertex(x, 0.0)).collect();
    vertices.extend(xs.iter().map(|&x| vertex(x, 1.0)));
    let (b, t) = (|i: usize| i, |i: usize| n + 2 + i);
    let mut creases = Vec::new();
    for i in 0..=n {
        creases.push(crease(b(i), b(i + 1), Border));
        creases.push(crease(t(i), t(i + 1), Border));
    }
    creases.push(crease(b(0), t(0), Border));
    creases.push(crease(b(n + 1), t(n + 1), Border));
    for (i, f) in folds.iter().enumerate() {
        creases.push(crease(b(i + 1), t(i + 1), f.1));
    }
    let faces = (0..=n).map(|i| Face { vertices: vec![b(i), b(i + 1), t(i + 1), t(i)] }).collect();
    CreasePattern { vertices, creases, faces }
}

/// Rejilla del rectángulo [0,w]x[0,h] con rectas verticales en `xs` y horizontales en `ys`, de
/// borde a borde, todas con `a`. Las caras son las celdas.
fn grid(w: f64, h: f64, xs: &[f64], ys: &[f64], a: CreaseAssignment) -> CreasePattern {
    let mut gx = vec![0.0];
    gx.extend_from_slice(xs);
    gx.push(w);
    let mut gy = vec![0.0];
    gy.extend_from_slice(ys);
    gy.push(h);
    let (nx, ny) = (gx.len(), gy.len());
    let id = |i: usize, j: usize| j * nx + i;
    let mut vertices = Vec::new();
    for (j, &y) in gy.iter().enumerate() {
        for (i, &x) in gx.iter().enumerate() {
            let boundary = i == 0 || j == 0 || i == nx - 1 || j == ny - 1;
            vertices.push(Vertex { position: Point2::new(x, y), is_boundary: boundary });
        }
    }
    let mut creases = Vec::new();
    for j in 0..ny {
        for i in 0..nx - 1 {
            let k = if j == 0 || j == ny - 1 { Border } else { a };
            creases.push(crease(id(i, j), id(i + 1, j), k));
        }
    }
    for i in 0..nx {
        for j in 0..ny - 1 {
            let k = if i == 0 || i == nx - 1 { Border } else { a };
            creases.push(crease(id(i, j), id(i, j + 1), k));
        }
    }
    let mut faces = Vec::new();
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            faces.push(Face {
                vertices: vec![id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)],
            });
        }
    }
    CreasePattern { vertices, creases, faces }
}

fn all_free(cp: &CreasePattern) -> Vec<bool> {
    vec![true; cp.creases.len()]
}

fn folds(cp: &CreasePattern) -> Vec<usize> {
    (0..cp.creases.len()).filter(|&i| cp.creases[i].assignment.is_fold()).collect()
}

fn assigned(o: AssignOutcome) -> Assigned {
    match o {
        AssignOutcome::Assigned(a) => a,
        other => panic!("debia asignar: {other:?}"),
    }
}

fn applied(cp: &CreasePattern, a: &Assigned) -> CreasePattern {
    let mut out = cp.clone();
    for (c, &x) in out.creases.iter_mut().zip(&a.assignment) {
        c.assignment = x;
    }
    out
}

/// ¿La figura final del patrón sale certificada?
fn certifies(cp: &CreasePattern) -> bool {
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    matches!(job.into_outcome(), Some(FinalFigureOutcome::Figure(_)))
}

/// El patrón con la asignación de TODOS sus pliegues machacada (todos monte): lo que llega
/// cuando el archivo no trae montes y valles.
fn erased(cp: &CreasePattern) -> CreasePattern {
    let mut out = cp.clone();
    for c in out.creases.iter_mut().filter(|c| c.assignment.is_fold()) {
        c.assignment = Mountain;
    }
    out
}

#[test]
fn un_vertice_sin_asignar_recibe_montes_y_valles_que_pliegan_plano() {
    let original = load(SINGLE_VERTEX_MIURA);
    let cp = erased(&original);
    let a = assigned(assign_mountain_valley(&cp, &all_free(&cp), AssignParams::default()));
    assert_eq!((a.free, a.pinned), (4, 0));
    assert_eq!(a.mountains + a.valleys, 4);
    // Maekawa en el unico vertice y la convencion: sin fijados, mas valles que montes.
    assert_eq!((a.mountains, a.valleys), (1, 3), "{:?}", a.assignment);
    for (c, &x) in cp.creases.iter().zip(&a.assignment) {
        assert_eq!(c.assignment.is_fold(), x.is_fold(), "solo cambian los pliegues");
        assert!(x != Flat);
    }
    assert!(certifies(&applied(&cp, &a)), "la figura certifica");
}

#[test]
fn el_miura_3x3_borrado_recupera_una_asignacion_con_figura_certificada() {
    let original = load(MIURA_3X3);
    let cp = erased(&original);
    assert!(!certifies(&cp), "todo montes no pliega: el test no es vacio");
    let a = assigned(assign_mountain_valley(&cp, &all_free(&cp), AssignParams::default()));
    assert_eq!(a.free, folds(&cp).len());
    assert!(a.valleys >= a.mountains);
    assert!(certifies(&applied(&cp, &a)));
    assert!(a.solutions.distinct >= 2, "al menos la solucion y su volteo: {:?}", a.solutions);
}

#[test]
fn una_rejilla_de_tres_por_dos_sin_asignar_pliega_con_figura_certificada() {
    let cp = grid(3.0, 2.0, &[1.0, 2.0], &[1.0], Mountain);
    assert!(!certifies(&cp), "todo montes no pliega");
    let a = assigned(assign_mountain_valley(&cp, &all_free(&cp), AssignParams::default()));
    assert_eq!(a.free, 7);
    assert!(certifies(&applied(&cp, &a)));
    assert!(
        a.solutions.distinct > 2,
        "un mapa de 3x2 se pliega de varias formas: {:?}",
        a.solutions
    );
}

#[test]
fn los_pliegues_fijados_se_respetan() {
    let cp = load(MIURA_3X3);
    let fs = folds(&cp);
    // Libres: uno de cada dos pliegues; el resto conserva su valor ORIGINAL.
    let mut free = vec![false; cp.creases.len()];
    for &i in fs.iter().step_by(2) {
        free[i] = true;
    }
    let mut input = cp.clone();
    for &i in fs.iter().step_by(2) {
        input.creases[i].assignment = Mountain; // lo que hubiera no cuenta
    }
    let a = assigned(assign_mountain_valley(&input, &free, AssignParams::default()));
    assert_eq!(a.free, fs.iter().step_by(2).count());
    assert_eq!(a.pinned, fs.len() - a.free);
    for &i in &fs {
        if !free[i] {
            assert_eq!(a.assignment[i], cp.creases[i].assignment, "fijado {i}");
        }
    }
    assert!(certifies(&applied(&input, &a)));
}

#[test]
fn una_tira_con_un_pliegue_fijado_obliga_al_otro() {
    // Paneles 2, 1, 2: los dos pliegues iguales no pliegan (cada panel largo cruza el pliegue
    // del otro); fijado el primero en valle, el segundo solo puede ser monte.
    let cp = strip(5.0, &[(2.0, Valley), (3.0, Valley)]);
    let fs = folds(&cp);
    let mut free = vec![false; cp.creases.len()];
    free[fs[1]] = true;
    let a = assigned(assign_mountain_valley(&cp, &free, AssignParams::default()));
    assert_eq!(a.assignment[fs[0]], Valley);
    assert_eq!(a.assignment[fs[1]], Mountain);
    assert_eq!((a.solutions.distinct, a.solutions.exact), (1, true), "unica");
}

#[test]
fn dos_fijados_incompatibles_dan_un_fallo_con_las_caras_del_conflicto() {
    let cp = strip(5.0, &[(2.0, Valley), (3.0, Valley), (4.5, Valley)]);
    let fs = folds(&cp);
    let mut free = vec![false; cp.creases.len()];
    free[fs[2]] = true;
    match assign_mountain_valley(&cp, &free, AssignParams::default()) {
        AssignOutcome::Unsatisfiable(u) => {
            let faces = match u {
                engine::flat_layers::job::Unsatisfiability::Constraint(c) => c.conflict_faces,
                engine::flat_layers::job::Unsatisfiability::Component { faces, .. } => faces,
            };
            assert!(!faces.is_empty(), "el conflicto se localiza en caras");
            assert!(faces.iter().all(|&f| (f as usize) < 3), "las de los paneles 2,1,2: {faces:?}");
        }
        other => panic!("debia ser insatisfacible: {other:?}"),
    }
}

#[test]
fn un_vertice_con_todos_sus_pliegues_fijados_y_mal_asignado_sale_como_culpable_sin_buscar() {
    // Dos vertices interiores; el primero con sus cuatro pliegues fijados en monte (Maekawa
    // imposible) y libres solo los que NO lo tocan.
    let cp = grid(2.0, 1.0, &[0.5, 1.5], &[0.5], Mountain);
    let v = cp.interior_vertices().next().expect("un interior");
    let around: Vec<usize> =
        (0..cp.creases.len()).filter(|&i| cp.creases[i].v0 == v || cp.creases[i].v1 == v).collect();
    assert_eq!(around.len(), 4);
    let free: Vec<bool> = (0..cp.creases.len()).map(|i| !around.contains(&i)).collect();
    assert!(free.iter().zip(&cp.creases).any(|(&f, c)| f && c.assignment.is_fold()));
    let mut job = MvAssignJob::new(&cp, &free, AssignParams::default());
    assert_eq!(job.step(u64::MAX), AssignStatus::Done);
    assert_eq!(job.units_done(), 0, "no se busca");
    match job.into_outcome() {
        Some(AssignOutcome::PinnedVertices(issues)) => {
            assert_eq!(issues.len(), 1, "{issues:?}");
            assert!(
                matches!(&issues[0], FlatIssue::LocalFlatFold { vertex, .. } if *vertex == v),
                "{issues:?}"
            );
        }
        other => panic!("debia culpar al vertice {v}: {other:?}"),
    }
}

#[test]
fn un_vertice_que_no_cumple_kawasaki_es_el_culpable_y_no_se_busca() {
    let cp = load(KAWASAKI_VIOLATION);
    let mut job = MvAssignJob::new(&cp, &all_free(&cp), AssignParams::default());
    assert_eq!(job.step(u64::MAX), AssignStatus::Done);
    assert_eq!(job.units_done(), 0, "sin Kawasaki no hay busqueda");
    match job.into_outcome() {
        Some(AssignOutcome::NotFlat(d)) => {
            let holonomy =
                d.issues.iter().any(|i| matches!(i, FlatIssue::VertexHolonomy { vertex: 0, .. }));
            let kawasaki = d.issues.iter().any(|i| {
                matches!(
                    i,
                    FlatIssue::LocalFlatFold {
                        vertex: 0,
                        kind: FlatFoldViolationKind::Kawasaki { .. }
                    }
                )
            });
            assert!(holonomy && kawasaki, "{:?}", d.issues);
            // Nada inventado por la asignacion de relleno: solo causas que no dependen de ella.
            assert!(d.issues.iter().all(|i| !matches!(
                i,
                FlatIssue::LocalFlatFold {
                    kind: FlatFoldViolationKind::BigLittleBig { .. }
                        | FlatFoldViolationKind::GeneralizedBigLittleBig { .. }
                        | FlatFoldViolationKind::CrimpStuck { .. },
                    ..
                }
            )));
        }
        other => panic!("debia ser NotFlat: {other:?}"),
    }
}

#[test]
fn un_vertice_de_grado_impar_es_el_culpable() {
    let mut cp = load(SINGLE_VERTEX_MIURA);
    cp.creases[0].assignment = Flat; // un pliegue que ya no lo es: grado 3
    match assign_mountain_valley(&cp, &all_free(&cp), AssignParams::default()) {
        AssignOutcome::NotFlat(d) => assert!(
            d.issues.iter().any(|i| matches!(
                i,
                FlatIssue::LocalFlatFold {
                    vertex: 0,
                    kind: FlatFoldViolationKind::DegreeNotFoldable { degree: 3 }
                }
            )),
            "{:?}",
            d.issues
        ),
        other => panic!("debia ser NotFlat: {other:?}"),
    }
}

#[test]
fn sin_pliegues_libres_no_hay_nada_que_calcular() {
    let cp = load(MIURA_3X3);
    let free = vec![false; cp.creases.len()];
    assert!(matches!(
        assign_mountain_valley(&cp, &free, AssignParams::default()),
        AssignOutcome::NothingFree
    ));
    // Un borde «libre» tampoco es un pliegue.
    let free: Vec<bool> = cp.creases.iter().map(|c| !c.assignment.is_fold()).collect();
    assert!(matches!(
        assign_mountain_valley(&cp, &free, AssignParams::default()),
        AssignOutcome::NothingFree
    ));
}

#[test]
fn con_el_tope_agotado_el_veredicto_es_demasiado_caro_y_es_reproducible() {
    let cp = erased(&load(MIURA_3X3));
    let params = AssignParams { work_cap: Some(0), ..AssignParams::default() };
    let a = assign_mountain_valley(&cp, &all_free(&cp), params);
    let b = assign_mountain_valley(&cp, &all_free(&cp), params);
    match (&a, &b) {
        (
            AssignOutcome::TooExpensive { component, size, explored },
            AssignOutcome::TooExpensive { component: c2, size: s2, explored: e2 },
        ) => {
            assert_eq!((component, size, explored), (c2, s2, e2));
            assert!(*size > 0);
            assert_eq!(*explored, 0);
        }
        other => panic!("debia ser TooExpensive: {other:?}"),
    }
}

#[test]
fn el_troceo_no_cambia_el_resultado_y_el_progreso_es_monotono() {
    let cp = erased(&load(MIURA_3X3));
    let whole = assigned(assign_mountain_valley(&cp, &all_free(&cp), AssignParams::default()));
    let mut job = MvAssignJob::new(&cp, &all_free(&cp), AssignParams::default());
    let (mut steps, mut last) = (0u32, 0u64);
    while let AssignStatus::Running { units_done, .. } = job.step(1) {
        assert!(units_done >= last);
        last = units_done;
        steps += 1;
    }
    assert!(steps > 10, "se puede cancelar entre pasos: {steps}");
    assert_eq!(assigned(job.into_outcome().expect("termino")), whole);
}

#[test]
fn un_solo_pliegue_tiene_dos_soluciones_y_el_z_de_tercios_mas() {
    let book = strip(2.0, &[(1.0, Mountain)]);
    let a = assigned(assign_mountain_valley(&book, &all_free(&book), AssignParams::default()));
    assert_eq!((a.solutions.distinct, a.solutions.exact), (2, true), "la solucion y su volteo");
    assert_eq!((a.mountains, a.valleys), (0, 1), "sin fijados, valle");
    let z = strip(3.0, &[(1.0, Mountain), (2.0, Mountain)]);
    let a = assigned(assign_mountain_valley(&z, &all_free(&z), AssignParams::default()));
    assert!(a.solutions.distinct > 2, "el z y el enrollado, con sus volteos: {:?}", a.solutions);
}

#[test]
fn una_lista_de_libres_de_otra_longitud_no_entra_en_panico() {
    let cp = load(MIURA_3X3);
    assert!(matches!(
        assign_mountain_valley(&cp, &[true], AssignParams::default()),
        AssignOutcome::Failed(_)
    ));
}
