//! Tests de la propagación, la inferencia y la preparación del solver de `engine::flat_layers`
//! (lote F1-C, tareas 1C.1-1C.3): asignación inicial por niveles con trazabilidad, caras en
//! conflicto y componentes independientes.
//!
//! Los fixtures son pequeños y a mano (libro, cuadrado en cuatro, el mismo con las cuatro
//! creases montaña); los patrones generados (waterbomb, Miura) y el contraste con el JS de
//! Flat-Folder viven en `formats/tests/flat_layers_oracle_test.rs`.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_diagnosis::flat_frame;
use engine::flat_layers::constraints::ConstraintType;
use engine::flat_layers::solver::{
    marks_of_cp, prepare, seed_assignment, EdgeMark, InitialAssignment, InitialStatus,
    LayerProblem, PrepareError, Propagator, SolverError,
};
use engine::flat_layers::{build_overlay, FlatInput, OverlayGraph};
use nalgebra::Point2;

use CreaseAssignment::{Border, Mountain, Valley};

fn vertex(x: f64, y: f64, boundary: bool) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: boundary }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease { v0, v1, assignment, target_fold_angle: 0.0 }
}

/// Cuadrado 2x2 con rectas x=1 e y=1. `center` da las cuatro asignaciones de las creases que
/// salen del centro: (izquierda, derecha, abajo, arriba).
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

/// 3 montañas y 1 valle: plegable plano.
fn quarter_fold() -> CreasePattern {
    quarter([Mountain, Valley, Mountain, Mountain])
}

/// Dos montañas y dos valles seguidos en el centro (viola Maekawa): MEDIDO, las 16
/// combinaciones del centro dan 6 insatisfacibles (taco-taco), todas con 2M2V.
fn quarter_all_mountain() -> CreasePattern {
    quarter([Valley, Valley, Mountain, Mountain])
}

/// Las cuatro montañas: MEDIDO, SÍ es satisfacible (el molinete): queda una componente libre.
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

struct Fixture {
    graph: OverlayGraph,
    problem: LayerProblem,
    marks: Vec<EdgeMark>,
    flipped: Vec<bool>,
}

fn fixture(cp: &CreasePattern) -> Fixture {
    let frame = flat_frame(cp, 1e-7).unwrap_or_else(|d| panic!("sin frame: {:?}", d.issues));
    let input = FlatInput::from_cp(cp, &frame);
    let graph = build_overlay(&input).unwrap_or_else(|e| panic!("sin overlay: {e:?}"));
    let problem = LayerProblem::build(&graph).unwrap_or_else(|e| panic!("sin problema: {e:?}"));
    Fixture { graph, problem, marks: marks_of_cp(cp), flipped: frame.face_flipped.clone() }
}

impl Fixture {
    fn seed(&self) -> Vec<u8> {
        seed_assignment(&self.graph, &self.problem, &self.marks, &self.flipped)
            .unwrap_or_else(|e| panic!("sin semilla: {e:?}"))
    }
}

#[test]
fn las_marcas_solo_distinguen_montana_valle_y_el_resto() {
    let cp = quarter_fold();
    let marks = marks_of_cp(&cp);
    assert_eq!(marks.len(), cp.creases.len());
    assert_eq!(marks.iter().filter(|m| **m == EdgeMark::Mountain).count(), 3);
    assert_eq!(marks.iter().filter(|m| **m == EdgeMark::Valley).count(), 1);
}

#[test]
fn la_semilla_del_libro_asigna_su_unica_variable_y_el_valle_invierte_a_la_montana() {
    let mut cp = book();
    let valley = fixture(&cp).seed();
    assert_eq!(valley.len(), 1);
    assert!(valley[0] == 1 || valley[0] == 2);
    // Cambiar V por M da el orden contrario (el libro al revés).
    cp.creases[6].assignment = Mountain;
    let mountain = fixture(&cp).seed();
    assert_eq!(mountain.len(), 1);
    assert_eq!(valley[0] + mountain[0], 3, "valle {valley:?} y montaña {mountain:?}");
}

#[test]
fn una_marca_en_una_arista_de_borde_es_un_error_tipado_no_un_panico() {
    let cp = book();
    let f = fixture(&cp);
    let mut marks = f.marks.clone();
    marks[0] = EdgeMark::Mountain; // una arista de borde (una sola cara)
    let r = seed_assignment(&f.graph, &f.problem, &marks, &f.flipped);
    assert_eq!(r, Err(SolverError::NotInteriorEdge { edge: 0 }));
    // Longitudes incoherentes.
    let r = seed_assignment(&f.graph, &f.problem, &marks[..3], &f.flipped);
    assert_eq!(r, Err(SolverError::BadInput));
    let r = seed_assignment(&f.graph, &f.problem, &f.marks, &[]);
    assert_eq!(r, Err(SolverError::BadInput));
}

#[test]
fn el_cuadrado_en_cuatro_se_resuelve_por_completo_en_la_asignacion_inicial() {
    let f = fixture(&quarter_fold());
    let ba0 = f.seed();
    assert_eq!(ba0.len(), 6, "cuatro caras: seis pares");
    let p = prepare(&f.graph, &f.problem, ba0.clone())
        .unwrap_or_else(|e| panic!("debía ser satisfacible: {e:?}"));
    assert_eq!(p.assignment.len(), 6);
    // Lo asignado por la semilla se conserva.
    for (i, &a) in ba0.iter().enumerate() {
        if a != 0 {
            assert_eq!(p.assignment[i], a, "la variable {i} cambió");
        }
    }
    // La componente 0 es siempre la de lo ya asignado, en orden creciente.
    let assigned: Vec<usize> = (0..6).filter(|&i| p.assignment[i] != 0).collect();
    assert_eq!(p.components[0], assigned);
    // Todas las variables están en exactamente una componente.
    let mut seen = vec![0u32; 6];
    for c in &p.components {
        for &v in c {
            seen[v] += 1;
        }
    }
    assert!(seen.iter().all(|&n| n == 1), "{seen:?}");
}

#[test]
fn el_libro_tiene_una_variable_asignada_y_ninguna_componente_libre() {
    let f = fixture(&book());
    let p = prepare(&f.graph, &f.problem, f.seed()).expect("el libro es satisfacible");
    assert_eq!(p.components, vec![vec![0usize]]);
    assert_eq!(p.trans.all, 0);
}

#[test]
fn con_dos_montanas_y_dos_valles_hay_conflicto_con_caras_no_vacias() {
    let f = fixture(&quarter_all_mountain());
    let Err(PrepareError::Unsatisfiable(u)) = prepare(&f.graph, &f.problem, f.seed()) else {
        panic!("2M2V no se puede aplanar");
    };
    assert!(!u.faces.is_empty());
    assert!(!u.conflict_faces.is_empty(), "las caras en conflicto no pueden quedar vacías");
    // Las caras en conflicto salen ordenadas, sin repetir, dentro de rango, y contienen las
    // de la restricción que falló.
    assert!(u.conflict_faces.windows(2).all(|w| w[0] < w[1]));
    assert!(u.conflict_faces.iter().all(|&c| (c as usize) < 4));
    for face in &u.faces {
        assert!(u.conflict_faces.contains(face), "{face} no está en {:?}", u.conflict_faces);
    }
}

#[test]
fn propagar_hasta_un_conflicto_devuelve_vacio_y_deshace_lo_asignado() {
    // Todas las semillas puestas salvo una: asignar la última cierra el conflicto del 2M2V
    // (la propagación devuelve vacío y deja la asignación como estaba) y en los plegables
    // no hay ninguno.
    let mut conflicts = 0;
    for (cp, unsat) in
        [(quarter_fold(), false), (quarter_pinwheel(), false), (quarter_all_mountain(), true)]
    {
        let f = fixture(&cp);
        let seed = f.seed();
        let mut pr = Propagator::new(&f.graph, &f.problem);
        for last in (0..seed.len()).filter(|&i| seed[i] != 0) {
            let mut ba = seed.clone();
            ba[last] = 0;
            let before = ba.clone();
            let b = pr.propagate(last, seed[last], &mut ba).expect("sin error de entrada");
            if b.is_empty() {
                conflicts += 1;
                assert!(unsat, "un patrón plegable no debe dar conflicto");
                assert_eq!(ba, before, "un conflicto debe dejar las asignaciones como estaban");
            } else {
                assert_eq!(b[0], last);
                assert!(b.iter().all(|&k| ba[k] != 0));
            }
        }
    }
    assert!(conflicts >= 1, "el 2M2V debía dar al menos un conflicto");
}

#[test]
fn propagar_las_semillas_de_un_patron_plegable_nunca_da_conflicto() {
    let f = fixture(&quarter_fold());
    let seed = f.seed();
    let mut pr = Propagator::new(&f.graph, &f.problem);
    let mut ba = vec![0u8; seed.len()];
    for (i, &a) in seed.iter().enumerate() {
        if a != 0 && ba[i] == 0 {
            let b = pr.propagate(i, a, &mut ba).expect("sin error de entrada");
            assert!(!b.is_empty(), "la semilla {i} no debería dar conflicto");
        }
    }
    assert!(ba.iter().all(|&a| a != 0));
}

#[test]
fn la_asignacion_inicial_troceada_es_identica_a_la_monolitica() {
    for cp in [quarter_fold(), quarter_all_mountain(), quarter_pinwheel(), book()] {
        let f = fixture(&cp);
        let seed = f.seed();
        let mono = {
            let mut pr = Propagator::new(&f.graph, &f.problem);
            let mut ia = InitialAssignment::new(seed.clone());
            let r = ia.step(&mut pr, u64::MAX);
            (r, ia.assignment().to_vec(), pr.trans())
        };
        let sliced = {
            let mut pr = Propagator::new(&f.graph, &f.problem);
            let mut ia = InitialAssignment::new(seed.clone());
            let mut steps = 0u32;
            let r = loop {
                let r = ia.step(&mut pr, 1);
                steps += 1;
                assert!(steps < 10_000, "no termina");
                if r != Ok(InitialStatus::Running) {
                    break r;
                }
            };
            (r, ia.assignment().to_vec(), pr.trans())
        };
        assert_eq!(mono, sliced);
    }
}

#[test]
fn la_preparacion_es_determinista_bit_a_bit() {
    let f = fixture(&quarter_fold());
    let a = prepare(&f.graph, &f.problem, f.seed());
    let b = prepare(&f.graph, &f.problem, f.seed());
    assert_eq!(a, b);
}

#[test]
fn una_semilla_de_longitud_incorrecta_es_un_error_no_un_panico() {
    let f = fixture(&quarter_fold());
    let r = prepare(&f.graph, &f.problem, vec![0u8; 2]);
    assert!(matches!(r, Err(PrepareError::Solver(SolverError::BadInput))), "{r:?}");
}

#[test]
fn el_tipo_de_la_restriccion_fallida_es_uno_de_los_cuatro() {
    let f = fixture(&quarter_all_mountain());
    let Err(PrepareError::Unsatisfiable(u)) = prepare(&f.graph, &f.problem, f.seed()) else {
        panic!("debía ser insatisfacible");
    };
    assert!(matches!(
        u.constraint,
        ConstraintType::TacoTaco
            | ConstraintType::TacoTortilla
            | ConstraintType::TortillaTortilla
            | ConstraintType::Transitivity
    ));
}

#[test]
fn el_molinete_de_cuatro_montanas_es_satisfacible_y_deja_una_componente_por_adivinar() {
    let f = fixture(&quarter_pinwheel());
    let p = prepare(&f.graph, &f.problem, f.seed()).expect("el molinete se puede plegar");
    assert_eq!(p.components.len(), 2, "lo asignado y una componente libre");
    assert!(p.components[0].len() < 6 && !p.components[1].is_empty());
    assert!(p.components[1].iter().all(|&v| p.assignment[v] == 0));
}

/// Tira [0, Σpaneles]×[0,1] con un pliegue vertical entre cada par de paneles (asignación
/// `mv[k]`); la cara `k` es el panel `k`.
fn strip(panels: &[f64], mv: &[CreaseAssignment]) -> CreasePattern {
    let n = panels.len() - 1;
    assert_eq!(mv.len(), n);
    let mut xs = vec![0.0];
    for p in panels {
        xs.push(xs[xs.len() - 1] + p);
    }
    let mut vertices: Vec<Vertex> = xs.iter().map(|&x| vertex(x, 0.0, true)).collect();
    vertices.extend(xs.iter().map(|&x| vertex(x, 1.0, true)));
    let (b, t) = (|i: usize| i, |i: usize| n + 2 + i);
    let mut creases = Vec::new();
    for i in 0..=n {
        creases.push(crease(b(i), b(i + 1), Border));
        creases.push(crease(t(i), t(i + 1), Border));
    }
    creases.push(crease(b(0), t(0), Border));
    creases.push(crease(b(n + 1), t(n + 1), Border));
    for (i, &a) in mv.iter().enumerate() {
        creases.push(crease(b(i + 1), t(i + 1), a));
    }
    let faces = (0..=n).map(|i| Face { vertices: vec![b(i), b(i + 1), t(i + 1), t(i)] }).collect();
    CreasePattern { vertices, creases, faces }
}

#[test]
fn las_caras_en_conflicto_siguen_a_las_variables_pendientes_del_nivel() {
    // Paneles 1,1,1,1,1,2 con el primer pliegue SIN plegar (`Flat`) y valles en los otros
    // cuatro: es la tira 2,1,1,1,2 con V,V,V,V, que no pliega. La subtira de las caras 2..5
    // sola SÍ pliega, así que la cara 1 es parte de la explicación: sobre ella van las
    // taco-tortilla [3,2,1] y [5,4,1], que existen porque su borde izquierdo es el pliegue sin
    // plegar F0|F1 (en la subtira es borde de papel y no existen). La cara 0 no solapa con
    // nada (no tiene ninguna variable): entra a través de ese borde de la cara 1, no como cara.
    // Sin seguir la traza de una variable forzada a valores opuestos DENTRO del mismo nivel
    // (aún pendiente, sin pasar a `ba`), la cadena se cortaba y la cara 1 no salía
    // (desviación nº 9 de Flat-Folder).
    let cp = strip(
        &[1.0, 1.0, 1.0, 1.0, 1.0, 2.0],
        &[CreaseAssignment::Flat, Valley, Valley, Valley, Valley],
    );
    let f = fixture(&cp);
    let con_cara_0 = f.problem.bf.iter().filter(|&&k| k >> 32 == 0 || k & 0xffff_ffff == 0);
    assert_eq!(con_cara_0.count(), 0, "la cara 0 no solapa con ninguna");
    let Err(PrepareError::Unsatisfiable(u)) = prepare(&f.graph, &f.problem, f.seed()) else {
        panic!("la tira 2,1,1,1,2 con cuatro valles no pliega");
    };
    assert_eq!(u.conflict_faces, vec![1, 2, 3, 4, 5], "{u:?}");
    for face in &u.faces {
        assert!(u.conflict_faces.contains(face), "{face} no está en {:?}", u.conflict_faces);
    }
}
