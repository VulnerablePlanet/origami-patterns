//! `InterpretJob` de punta a punta: roles → tablas → SAT local → capas globales
//! (`MvAssignJob`). Casos sintéticos pequeños y deterministas; sin tiempos.

use engine::assignment::job::Stage;
use engine::assignment::job::{InterpretJob, InterpretOutcome, InterpretParams, InterpretStatus};
use engine::assignment::role::CreaseRole;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_layers::job::Unsatisfiability;
use engine::mv_assign::{assign_mountain_valley, AssignOutcome, AssignParams};
use engine::planar::{planarize, Segment};
use nalgebra::Point2;
use CreaseAssignment::{Border, Flat, Mountain, Valley};

/// Papel 2×2 con las dos rectas del centro (verticales y horizontales) y, si `bisagra`, la
/// diagonal de la esquina (0,0) al centro: con ella el centro tiene grado 5 (impar).
fn papel(bisagra: bool) -> CreasePattern {
    let mut segs =
        vec![Segment::valley((1.0, 0.0), (1.0, 2.0)), Segment::valley((0.0, 1.0), (2.0, 1.0))];
    if bisagra {
        segs.push(Segment::valley((0.0, 0.0), (1.0, 1.0)));
    }
    planarize(2.0, &segs).expect("planariza")
}

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    Vertical,
    Horizontal,
    Diagonal,
}

fn dir(cp: &CreasePattern, i: usize) -> Dir {
    let c = &cp.creases[i];
    let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
    if (a.x - b.x).abs() < 1e-9 {
        Dir::Vertical
    } else if (a.y - b.y).abs() < 1e-9 {
        Dir::Horizontal
    } else {
        Dir::Diagonal
    }
}

/// Rol por trazo: `Border` en los bordes del papel y `f(dirección)` en los demás.
fn roles(cp: &CreasePattern, f: impl Fn(Dir) -> CreaseRole) -> Vec<CreaseRole> {
    (0..cp.creases.len())
        .map(
            |i| if cp.creases[i].assignment.is_fold() { f(dir(cp, i)) } else { CreaseRole::Border },
        )
        .collect()
}

fn correr(cp: &CreasePattern, roles: &[CreaseRole], por_paso: u64) -> InterpretOutcome {
    let mut job = InterpretJob::new(cp, roles, InterpretParams::default()).expect("job");
    for _ in 0..100_000 {
        if let InterpretStatus::Done(o) = job.step(por_paso) {
            return o;
        }
    }
    panic!("no termina");
}

fn assigned(o: InterpretOutcome) -> (Vec<CreaseAssignment>, Vec<usize>) {
    match o {
        InterpretOutcome::Assigned { assigned, unfolded, .. } => (assigned.assignment, unfolded),
        otro => panic!("se esperaba Assigned: {otro:?}"),
    }
}

/// Cuántos pliegues de `a` son monte y cuántos valle.
fn mv(a: &[CreaseAssignment]) -> (usize, usize) {
    (a.iter().filter(|&&x| x == Mountain).count(), a.iter().filter(|&&x| x == Valley).count())
}

#[test]
fn interpret_estructural_sintetico_solved() {
    // Las dos rectas del centro son crestas; la diagonal, una bisagra: con ella plegada el
    // centro tiene grado 5 y no pliega plano. La única salida es dejarla «sin plegar».
    let cp = papel(true);
    let r = roles(&cp, |d| if d == Dir::Diagonal { CreaseRole::Hinge } else { CreaseRole::Ridge });
    let (a, unfolded) = assigned(correr(&cp, &r, u64::MAX));
    assert_eq!(a.len(), cp.creases.len());
    let diagonal: Vec<usize> = (0..a.len()).filter(|&i| dir(&cp, i) == Dir::Diagonal).collect();
    assert_eq!(diagonal.len(), 1);
    assert_eq!(unfolded, diagonal, "la bisagra es lo único sin plegar");
    assert_eq!(a[diagonal[0]], Flat, "la bisagra sin plegar sale Flat");
    // Los bordes siguen siendo borde y las cuatro crestas pliegan con Maekawa (3 y 1).
    for (i, c) in cp.creases.iter().enumerate() {
        if c.assignment == Border {
            assert_eq!(a[i], Border);
        }
    }
    let crestas: Vec<_> = (0..a.len())
        .filter(|&i| dir(&cp, i) != Dir::Diagonal && a[i] != Border)
        .map(|i| a[i])
        .collect();
    assert_eq!(crestas.len(), 4);
    let (m, v) = mv(&crestas);
    assert_eq!(m + v, 4);
    assert_eq!(m.abs_diff(v), 2, "Maekawa en el centro: {crestas:?}");
}

#[test]
fn el_troceo_no_cambia_el_veredicto_global() {
    let cp = papel(true);
    let r = roles(&cp, |d| if d == Dir::Diagonal { CreaseRole::Hinge } else { CreaseRole::Ridge });
    assert_eq!(correr(&cp, &r, 1), correr(&cp, &r, u64::MAX));
}

#[test]
fn los_mvreal_quedan_fijados_en_el_global() {
    // Tres rectas del centro con su M/V real (monte, monte, monte) y una cresta libre: por
    // Maekawa la cresta es valle. Sin fijar los reales, el asignador (que prefiere valles)
    // lo invertiría todo.
    let mut cp = papel(false);
    let folds: Vec<usize> =
        (0..cp.creases.len()).filter(|&i| cp.creases[i].assignment.is_fold()).collect();
    assert_eq!(folds.len(), 4);
    for &i in &folds {
        cp.creases[i].assignment = Mountain;
    }
    let libre = folds[3];
    let r: Vec<CreaseRole> = (0..cp.creases.len())
        .map(|i| match i {
            _ if i == libre => CreaseRole::Ridge,
            _ if folds.contains(&i) => CreaseRole::MvReal,
            _ => CreaseRole::Border,
        })
        .collect();
    let (a, unfolded) = assigned(correr(&cp, &r, u64::MAX));
    assert!(unfolded.is_empty());
    for &i in &folds[..3] {
        assert_eq!(a[i], Mountain, "el M/V real no se toca");
    }
    assert_eq!(a[libre], Valley);
}

#[test]
fn los_contornos_quedan_fijados_en_el_global() {
    // Tres contornos de paridad 0 y una cresta: `m = P` en los tres, con la `P` del SAT
    // (verde = monte de inicio). La cresta es entonces valle. Sin fijar los contornos, el
    // asignador voltearía todo a «más valles».
    let cp = papel(false);
    let folds: Vec<usize> =
        (0..cp.creases.len()).filter(|&i| cp.creases[i].assignment.is_fold()).collect();
    let libre = folds[3];
    let r: Vec<CreaseRole> = (0..cp.creases.len())
        .map(|i| match i {
            _ if i == libre => CreaseRole::Ridge,
            _ if folds.contains(&i) => CreaseRole::Contour { parity: 0 },
            _ => CreaseRole::Border,
        })
        .collect();
    let (a, _) = assigned(correr(&cp, &r, u64::MAX));
    for &i in &folds[..3] {
        assert_eq!(a[i], Mountain, "contorno con la P del SAT");
    }
    assert_eq!(a[libre], Valley);
}

#[test]
fn sin_pliegues_libres_el_asignado_conserva_lo_fijado() {
    // Todo fijado por su M/V real en el papel 2x2: el veredicto sale de las capas y respeta lo
    // fijado (el caso sin orden de capas está en `sin_libres_tambien_se_comprueban_las_capas`).
    let mut cp = papel(false);
    let folds: Vec<usize> =
        (0..cp.creases.len()).filter(|&i| cp.creases[i].assignment.is_fold()).collect();
    for (k, &i) in folds.iter().enumerate() {
        cp.creases[i].assignment = if k == 0 { Valley } else { Mountain };
    }
    let r: Vec<CreaseRole> = (0..cp.creases.len())
        .map(|i| if folds.contains(&i) { CreaseRole::MvReal } else { CreaseRole::Border })
        .collect();
    match correr(&cp, &r, u64::MAX) {
        InterpretOutcome::Assigned { assigned, unfolded, .. } => {
            assert!(unfolded.is_empty());
            assert_eq!(assigned.free, 0);
            assert_eq!(assigned.assignment[folds[0]], Valley);
        }
        otro => panic!("{otro:?}"),
    }
}

#[test]
fn la_referencia_sin_promover_queda_sin_plegar_aunque_traiga_marcador() {
    // La diagonal es una referencia con un M/V de MARCADOR (valle) en el patrón. Sin
    // promover no es variable: no entra en las tablas (el centro es de grado 4) ni se pliega.
    // En CP' pasa a `Flat` y no cuenta como «sin plegar» elegida por el SAT.
    let cp = papel(true);
    let r =
        roles(&cp, |d| if d == Dir::Diagonal { CreaseRole::Reference } else { CreaseRole::Ridge });
    let (a, unfolded) = assigned(correr(&cp, &r, u64::MAX));
    let diagonal = (0..a.len()).find(|&i| dir(&cp, i) == Dir::Diagonal).expect("diagonal");
    assert_eq!(a[diagonal], Flat);
    assert!(unfolded.is_empty(), "no la eligió el SAT: {unfolded:?}");
}

/// Tira [0,largo]x[0,1] con pliegues verticales en `folds` (x, asignación). Sus vértices son
/// de borde: no hay tablas locales, el único juez es el orden de capas.
fn tira(largo: f64, folds: &[(f64, CreaseAssignment)]) -> CreasePattern {
    let n = folds.len();
    let mut xs = vec![0.0];
    xs.extend(folds.iter().map(|f| f.0));
    xs.push(largo);
    let v = |x: f64, y: f64| Vertex { position: Point2::new(x, y), is_boundary: true };
    let c = |v0, v1, assignment| Crease { v0, v1, assignment, target_fold_angle: 0.0 };
    let mut vertices: Vec<Vertex> = xs.iter().map(|&x| v(x, 0.0)).collect();
    vertices.extend(xs.iter().map(|&x| v(x, 1.0)));
    let (b, t) = (|i: usize| i, |i: usize| n + 2 + i);
    let mut creases = Vec::new();
    for i in 0..=n {
        creases.push(c(b(i), b(i + 1), Border));
        creases.push(c(t(i), t(i + 1), Border));
    }
    creases.push(c(b(0), t(0), Border));
    creases.push(c(b(n + 1), t(n + 1), Border));
    for (i, f) in folds.iter().enumerate() {
        creases.push(c(b(i + 1), t(i + 1), f.1));
    }
    let faces = (0..=n).map(|i| Face { vertices: vec![b(i), b(i + 1), t(i + 1), t(i)] }).collect();
    CreasePattern { vertices, creases, faces }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease { v0, v1, assignment, target_fold_angle: 0.0 }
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

/// Todo pliegue de `cp` con su M/V real.
fn todo_mvreal(cp: &CreasePattern) -> Vec<CreaseRole> {
    cp.creases
        .iter()
        .map(|c| if c.assignment.is_fold() { CreaseRole::MvReal } else { CreaseRole::Border })
        .collect()
}

#[test]
fn sin_libres_tambien_se_comprueban_las_capas() {
    // Paneles 2, 1, 2 con los dos pliegues en valle: cada panel largo cruza el pliegue del
    // otro, no hay orden de capas. No hay NINGÚN pliegue libre, pero el veredicto no puede
    // ser «asignado»: las capas se comprueban igual y localizan el conflicto en los paneles.
    let cp = tira(5.0, &[(2.0, Valley), (3.0, Valley)]);
    let r = todo_mvreal(&cp);
    let de_golpe = correr(&cp, &r, u64::MAX);
    match &de_golpe {
        InterpretOutcome::Unsatisfiable { conflict, rounds } => {
            assert_eq!(*rounds, 1);
            let caras = match conflict {
                Unsatisfiability::Constraint(c) => c.conflict_faces.clone(),
                Unsatisfiability::Component { faces, .. } => faces.clone(),
            };
            assert!(!caras.is_empty(), "el conflicto se localiza");
            assert!(caras.iter().all(|&f| (f as usize) < 3), "{caras:?}");
        }
        otro => panic!("sin orden de capas no puede ser Assigned: {otro:?}"),
    }
    assert_eq!(correr(&cp, &r, 1), de_golpe, "el troceo no cambia el veredicto");
}

#[test]
fn sin_libres_que_pliega_se_comprueba_y_se_conserva_la_asignacion() {
    // Los mismos paneles con valle y monte: SÍ tiene orden. Todo fijado, todo comprobado.
    let cp = tira(5.0, &[(2.0, Valley), (3.0, Mountain)]);
    let r = todo_mvreal(&cp);
    let de_golpe = correr(&cp, &r, u64::MAX);
    match &de_golpe {
        InterpretOutcome::Assigned { assigned, unfolded, .. } => {
            assert!(unfolded.is_empty());
            assert_eq!(assigned.free, 0);
            assert_eq!(assigned.pinned, 2);
            let actual: Vec<_> = cp.creases.iter().map(|c| c.assignment).collect();
            assert_eq!(assigned.assignment, actual, "lo fijado no se toca");
        }
        otro => panic!("{otro:?}"),
    }
    assert_eq!(correr(&cp, &r, 1), de_golpe);
}

#[test]
fn sin_libres_con_el_tope_agotado_es_demasiado_caro_en_global() {
    // Una rejilla 4x4 con la M/V que las capas le hallan, todo fijado: con tope 0 las capas
    // no llegan a decidir.
    let mut cp = grid(4.0, 4.0, &[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0], Mountain);
    for c in cp.creases.iter_mut().filter(|c| c.assignment.is_fold()) {
        c.assignment = Mountain;
    }
    let libres: Vec<bool> = cp.creases.iter().map(|c| c.assignment.is_fold()).collect();
    match assign_mountain_valley(&cp, &libres, AssignParams::default()) {
        AssignOutcome::Assigned(a) => {
            for (c, x) in cp.creases.iter_mut().zip(a.assignment) {
                c.assignment = x;
            }
        }
        otro => panic!("{otro:?}"),
    }
    let r = todo_mvreal(&cp);
    let con = |work_cap| {
        let params = InterpretParams {
            assign: AssignParams { work_cap, ..AssignParams::default() },
            ..InterpretParams::default()
        };
        let mut job = InterpretJob::new(&cp, &r, params).expect("job");
        loop {
            if let InterpretStatus::Done(o) = job.step(u64::MAX) {
                break o;
            }
        }
    };
    let o = con(Some(0));
    assert!(matches!(o, InterpretOutcome::TooExpensive { stage: Stage::Global, .. }), "{o:?}");
    // Con el tope por defecto, el mismo patrón se comprueba y queda asignado.
    assert!(matches!(con(AssignParams::default().work_cap), InterpretOutcome::Assigned { .. }));
}
