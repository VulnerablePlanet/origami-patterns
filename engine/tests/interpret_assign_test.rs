//! `InterpretJob` de punta a punta: roles → tablas → SAT local → capas globales
//! (`MvAssignJob`). Casos sintéticos pequeños y deterministas; sin tiempos.

use engine::assignment::domain::structural_mode;
use engine::assignment::job::Stage;
use engine::assignment::job::{
    GlobalFailure, InterpretJob, InterpretOutcome, InterpretParams, InterpretStatus,
};
use engine::assignment::role::CreaseRole;
use engine::assignment::table::EmptyReason;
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

// ------------------------------------------------- 2.7: bucle de rondas con nogoods (D5)

/// Corre con `step(1)` y con `step(∞)`, comprueba que dan lo mismo y lo devuelve.
fn correr_troceado(cp: &CreasePattern, roles: &[CreaseRole]) -> InterpretOutcome {
    let de_golpe = correr(cp, roles, u64::MAX);
    assert_eq!(correr(cp, roles, 1), de_golpe, "el troceo no cambia el veredicto");
    de_golpe
}

/// Rejilla 3×3 en papel 5×5 con rectas en 2 y 3 (paneles 2-1-2): la recta x=2 son tres
/// bisagras; los otros nueve tramos, `MvReal` con la M/V del bit `k` de `mv` (en orden de
/// índice: 1 = monte).
fn rejilla_212_con_bisagras(mv: u32) -> (CreasePattern, Vec<CreaseRole>, Vec<usize>) {
    let segs = [
        Segment::valley((2.0, 0.0), (2.0, 5.0)),
        Segment::valley((3.0, 0.0), (3.0, 5.0)),
        Segment::valley((0.0, 2.0), (5.0, 2.0)),
        Segment::valley((0.0, 3.0), (5.0, 3.0)),
    ];
    let mut cp = planarize(5.0, &segs).expect("planariza");
    let en_x2 = |cp: &CreasePattern, i: usize| {
        let c = &cp.creases[i];
        let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
        (a.x - 2.0).abs() < 1e-9 && (b.x - 2.0).abs() < 1e-9
    };
    let pliegues: Vec<usize> =
        (0..cp.creases.len()).filter(|&i| cp.creases[i].assignment.is_fold()).collect();
    let bisagras: Vec<usize> = pliegues.iter().copied().filter(|&i| en_x2(&cp, i)).collect();
    let fijos: Vec<usize> = pliegues.iter().copied().filter(|&i| !en_x2(&cp, i)).collect();
    assert_eq!((bisagras.len(), fijos.len()), (3, 9));
    let mut roles = vec![CreaseRole::Border; cp.creases.len()];
    for &i in &bisagras {
        roles[i] = CreaseRole::Hinge;
    }
    for (k, &i) in fijos.iter().enumerate() {
        cp.creases[i].assignment = if mv >> k & 1 == 1 { Mountain } else { Valley };
        roles[i] = CreaseRole::MvReal;
    }
    (cp, roles, bisagras)
}

#[test]
fn bisagras_unsat_global_itera() {
    // Con la M/V nº 74 de los tramos fijos, la rejilla con las tres bisagras plegadas (la
    // primera propuesta del SAT) NO tiene orden de capas; sin plegar ninguna, sí (medido con
    // el oráculo en la fuerza bruta de la 2.6; plegar solo alguna deja vértices de grado 3, que
    // las tablas locales prohíben). El bucle añade el nogood y prueba otra elección en vez de
    // devolver la fallida.
    let (cp, roles, bisagras) = rejilla_212_con_bisagras(74);
    match correr_troceado(&cp, &roles) {
        InterpretOutcome::Assigned { assigned, unfolded, rounds, .. } => {
            assert_eq!(rounds, 2, "una vuelta fallida y otra buena");
            assert_eq!(unfolded, bisagras, "las tres bisagras quedan sin plegar");
            for &i in &bisagras {
                assert_eq!(assigned.assignment[i], Flat);
            }
            for (i, c) in cp.creases.iter().enumerate() {
                if c.assignment.is_fold() && !bisagras.contains(&i) {
                    assert_eq!(assigned.assignment[i], c.assignment, "el M/V real no se toca");
                }
            }
        }
        otro => panic!("se esperaba Assigned tras iterar: {otro:?}"),
    }
}

#[test]
fn crimp_en_borde_sin_salida_es_unsatisfiable_tras_iterar() {
    // Paneles 2,1,2,1,1,1 con V,V (el crimp imposible del borde: cada panel largo cruza el
    // pliegue del otro), una bisagra y V,V. Ni plegada ni sin plegar hay orden de capas, pero
    // el primer nogood NO es vacío (la bisagra bordea el conflicto): el bucle prueba la otra
    // elección y, sin más alternativas, el SAT ya no tiene modelo. `Unsatisfiable` real, con
    // las caras del último conflicto.
    let cp =
        tira(9.0, &[(2.0, Valley), (3.0, Valley), (5.0, Valley), (6.0, Valley), (7.0, Valley)]);
    let mut roles = todo_mvreal(&cp);
    let bisagra = cp.creases.len() - 3;
    roles[bisagra] = CreaseRole::Hinge;
    match correr_troceado(&cp, &roles) {
        InterpretOutcome::Unsatisfiable { conflict, rounds } => {
            assert_eq!(rounds, 2, "las dos elecciones de la bisagra, una por vuelta");
            let caras = match conflict {
                Unsatisfiability::Constraint(c) => c.conflict_faces,
                Unsatisfiability::Component { faces, .. } => faces,
            };
            assert!(!caras.is_empty(), "el conflicto se localiza");
        }
        otro => panic!("se esperaba Unsatisfiable: {otro:?}"),
    }
}

#[test]
fn vertice_sin_comprobar_que_no_pliega_es_fallo_global() {
    // Doce crestas desde el centro de un papel 4×4: grado efectivo 12 > 10, el vértice queda
    // sin comprobar (sin restricción local) y el SAT lo acepta. Los sectores (37°, 23° y diez
    // de 30°) NO cumplen Kawasaki: lo rechaza el global, sin buscar capas.
    let centro = (2.0, 2.0);
    let mut grados = 0.0;
    let mut segs = Vec::new();
    for k in 0..12 {
        let a = f64::to_radians(grados);
        let (dx, dy) = (a.cos(), a.sin());
        // Hasta el borde del cuadrado [0,4]².
        let t = [dx, dy]
            .iter()
            .filter(|d| d.abs() > 1e-12)
            .map(|d| 2.0 / d.abs())
            .fold(f64::INFINITY, f64::min);
        segs.push(Segment::valley(centro, (centro.0 + t * dx, centro.1 + t * dy)));
        grados += if k == 0 {
            37.0
        } else if k == 1 {
            23.0
        } else {
            30.0
        };
    }
    let cp = planarize(4.0, &segs).expect("planariza");
    let r = roles(&cp, |_| CreaseRole::Ridge);
    match correr_troceado(&cp, &r) {
        InterpretOutcome::Global(GlobalFailure::NotFlat { issues }) => assert!(issues > 0),
        otro => panic!("se esperaba un fallo global por no plano: {otro:?}"),
    }
}

// ------------------------------------------------- 2.8: los topes son TooExpensive, nunca Unsatisfiable

/// Como [`correr`], con los parámetros dados; comprueba además el troceo.
fn correr_con(
    cp: &CreasePattern,
    roles: &[CreaseRole],
    params: InterpretParams,
) -> InterpretOutcome {
    let uno = |por_paso: u64| {
        let mut job = InterpretJob::new(cp, roles, params).expect("job");
        for _ in 0..100_000 {
            if let InterpretStatus::Done(o) = job.step(por_paso) {
                return o;
            }
        }
        panic!("la llamada no termina con el tope puesto");
    };
    let de_golpe = uno(u64::MAX);
    assert_eq!(uno(1), de_golpe, "el troceo no cambia el veredicto con tope");
    de_golpe
}

fn roles_de(cp: &CreasePattern, r: CreaseRole) -> Vec<CreaseRole> {
    cp.creases.iter().map(|c| if c.assignment.is_fold() { r } else { CreaseRole::Border }).collect()
}

/// Papel 3×3 con sus rectas enteras: las horizontales son bisagras (el SAT decide si se
/// pliegan) y las verticales, crestas.
fn rejilla_de_bisagras() -> (CreasePattern, Vec<CreaseRole>) {
    let cp = grid(3.0, 3.0, &[1.0, 2.0], &[1.0, 2.0], Valley);
    let roles =
        roles(&cp, |d| if d == Dir::Horizontal { CreaseRole::Hinge } else { CreaseRole::Ridge });
    (cp, roles)
}

#[test]
fn tope_agotado_es_too_expensive_local() {
    // Con una rebanada de 1 conflicto y un tope de 0, el SAT no llega a decidir: es
    // `TooExpensive{Local}` con los conflictos gastados, NUNCA `LocallyUnsat`.
    let (cp, roles) = rejilla_de_bisagras();
    let corto = InterpretParams { sat_slice: 1, sat_conflict_cap: 0, ..InterpretParams::default() };
    match correr_con(&cp, &roles, corto) {
        InterpretOutcome::TooExpensive { stage: Stage::Local, explored } => {
            assert!(explored >= 1, "gastó conflictos: {explored}");
        }
        otro => panic!("se esperaba TooExpensive{{Local}}: {otro:?}"),
    }
    assert!(matches!(
        correr_con(&cp, &roles, InterpretParams::default()),
        InterpretOutcome::Assigned { .. }
    ));
}

#[test]
fn tope_agotado_es_too_expensive_global() {
    // Capas con tope de trabajo 0, con libres (rejilla 5×5 de la 2.7): no deciden. (El caso
    // sin libres está en `sin_libres_con_el_tope_agotado_es_demasiado_caro_en_global`.)
    let cp = grid(4.0, 4.0, &[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0], Valley);
    let roles = roles_de(&cp, CreaseRole::Ridge);
    let corto = InterpretParams {
        assign: AssignParams { work_cap: Some(0), ..AssignParams::default() },
        ..InterpretParams::default()
    };
    match correr_con(&cp, &roles, corto) {
        InterpretOutcome::TooExpensive { stage: Stage::Global, .. } => {}
        otro => panic!("se esperaba TooExpensive{{Global}}: {otro:?}"),
    }
    assert!(matches!(
        correr_con(&cp, &roles, InterpretParams::default()),
        InterpretOutcome::Assigned { .. }
    ));
}

#[test]
fn tope_agotado_es_too_expensive_rondas() {
    // La 2.7 necesita DOS vueltas para resolver la rejilla 5×5: con `max_rounds = 1` el tope
    // se agota tras la primera, con `explored` = las vueltas hechas.
    let (cp, roles, _) = rejilla_212_con_bisagras(74);
    let una = InterpretParams { max_rounds: 1, ..InterpretParams::default() };
    match correr_con(&cp, &roles, una) {
        InterpretOutcome::TooExpensive { stage: Stage::Rounds, explored } => {
            assert_eq!(explored, 1, "una vuelta hecha");
        }
        otro => panic!("se esperaba TooExpensive{{Rounds}}: {otro:?}"),
    }
    // Con dos vueltas ya alcanza: el tope es lo único que cambia.
    let dos = InterpretParams { max_rounds: 2, ..InterpretParams::default() };
    assert!(matches!(correr_con(&cp, &roles, dos), InterpretOutcome::Assigned { rounds: 2, .. }));
}

#[test]
fn el_tope_de_rondas_no_se_confunde_con_unsatisfiable() {
    // El crimp imposible del borde (2.7) da `Unsatisfiable` tras 2 vueltas. Con `max_rounds = 1`
    // el cálculo NO puede afirmarlo: no agotó las alternativas, así que es `TooExpensive`.
    let cp =
        tira(9.0, &[(2.0, Valley), (3.0, Valley), (5.0, Valley), (6.0, Valley), (7.0, Valley)]);
    let mut roles = todo_mvreal(&cp);
    let bisagra = cp.creases.len() - 3;
    roles[bisagra] = CreaseRole::Hinge;
    let una = InterpretParams { max_rounds: 1, ..InterpretParams::default() };
    assert!(matches!(
        correr_con(&cp, &roles, una),
        InterpretOutcome::TooExpensive { stage: Stage::Rounds, explored: 1 }
    ));
    assert!(matches!(
        correr_con(&cp, &roles, InterpretParams::default()),
        InterpretOutcome::Unsatisfiable { rounds: 2, .. }
    ));
}

// ------------------------------------------------- 2.9: un caso por veredicto, con su localización

/// Índice del vértice de `cp` en `(x, y)`.
fn vertice_en(cp: &CreasePattern, x: f64, y: f64) -> usize {
    cp.vertices
        .iter()
        .position(|v| (v.position.x - x).abs() < 1e-9 && (v.position.y - y).abs() < 1e-9)
        .unwrap_or_else(|| panic!("no hay vértice en ({x}, {y})"))
}

fn caras_del_conflicto(c: &Unsatisfiability) -> Vec<u32> {
    match c {
        Unsatisfiability::Constraint(c) => c.conflict_faces.clone(),
        Unsatisfiability::Component { faces, .. } => faces.clone(),
    }
}

#[test]
fn veredictos_interpret_outcome() {
    // Assigned: la localización son los pliegues «sin plegar» (índices de la entrada).
    let cp = papel(true);
    let r = roles(&cp, |d| if d == Dir::Diagonal { CreaseRole::Hinge } else { CreaseRole::Ridge });
    match correr_troceado(&cp, &r) {
        InterpretOutcome::Assigned { assigned, unfolded, unchecked, rounds } => {
            let diagonal = (0..cp.creases.len()).find(|&i| dir(&cp, i) == Dir::Diagonal);
            assert_eq!(unfolded, vec![diagonal.expect("diagonal")]);
            assert_eq!((unchecked, rounds), (0, 1));
            assert_eq!(assigned.assignment.len(), cp.creases.len());
        }
        otro => panic!("Assigned: {otro:?}"),
    }

    // NotFlat por grado impar: el centro (cinco pliegues con la diagonal); la esquina es de
    // borde y admite cualquier tupla.
    let r = roles(&cp, |_| CreaseRole::Ridge);
    match correr_troceado(&cp, &r) {
        InterpretOutcome::NotFlat { vertices, unchecked } => {
            assert_eq!(unchecked, 0);
            assert_eq!(vertices.len(), 1, "{vertices:?}");
            assert_eq!(vertices[0].vertex, vertice_en(&cp, 1.0, 1.0), "el centro");
            assert!(
                matches!(vertices[0].reason, EmptyReason::OddDegree { degree: 5 }),
                "{:?}",
                vertices[0].reason
            );
        }
        otro => panic!("NotFlat (impar): {otro:?}"),
    }

    // NotFlat por Kawasaki: cuatro rayos a 0°, 40°, 180° y 270° desde el centro; el vértice del
    // centro es el único señalado, con residuo > 0.
    let segs = [
        Segment::valley((2.0, 2.0), (4.0, 2.0)),
        Segment::valley((2.0, 2.0), (4.0, 2.0 + 2.0 * 40f64.to_radians().tan())),
        Segment::valley((2.0, 2.0), (0.0, 2.0)),
        Segment::valley((2.0, 2.0), (2.0, 0.0)),
    ];
    let cp_k = planarize(4.0, &segs).expect("planariza");
    let r = roles(&cp_k, |_| CreaseRole::Ridge);
    match correr_troceado(&cp_k, &r) {
        InterpretOutcome::NotFlat { vertices, .. } => {
            let centro = vertice_en(&cp_k, 2.0, 2.0);
            let del_centro: Vec<_> = vertices.iter().filter(|v| v.vertex == centro).collect();
            assert_eq!(del_centro.len(), 1, "{vertices:?}");
            match del_centro[0].reason {
                EmptyReason::Kawasaki { residual } => assert!(residual > 1e-3, "{residual}"),
                ref otro => panic!("motivo: {otro:?}"),
            }
        }
        otro => panic!("NotFlat (Kawasaki): {otro:?}"),
    }

    // LocallyUnsat: papel 2×2 con las cuatro rectas del centro, contornos todos de paridad 0
    // (las cuatro `m = P`): cada vértice admite tupla, pero el centro (Maekawa) no a la vez.
    let cp = papel(false);
    let r = roles(&cp, |_| CreaseRole::Contour { parity: 0 });
    match correr_troceado(&cp, &r) {
        InterpretOutcome::LocallyUnsat { vertices } => {
            assert_eq!(vertices, vec![vertice_en(&cp, 1.0, 1.0)], "el vértice central");
        }
        otro => panic!("LocallyUnsat: {otro:?}"),
    }

    // Unsatisfiable por cláusula vacía (nada que cambiar: todo `MvReal`): a la primera vuelta,
    // con las caras de los paneles que se cruzan.
    let sin_salida = tira(5.0, &[(2.0, Valley), (3.0, Valley)]);
    match correr_troceado(&sin_salida, &todo_mvreal(&sin_salida)) {
        InterpretOutcome::Unsatisfiable { conflict, rounds } => {
            let caras = caras_del_conflicto(&conflict);
            assert!(!caras.is_empty() && caras.iter().all(|&f| (f as usize) < 3), "{caras:?}");
            assert_eq!(rounds, 1);
        }
        otro => panic!("Unsatisfiable (cláusula vacía): {otro:?}"),
    }

    // Unsatisfiable tras iterar (el SAT se queda sin modelo): la tira de 6 paneles.
    let cp =
        tira(9.0, &[(2.0, Valley), (3.0, Valley), (5.0, Valley), (6.0, Valley), (7.0, Valley)]);
    let mut r = todo_mvreal(&cp);
    let bisagra = cp.creases.len() - 3;
    r[bisagra] = CreaseRole::Hinge;
    match correr_troceado(&cp, &r) {
        InterpretOutcome::Unsatisfiable { conflict, rounds } => {
            let caras = caras_del_conflicto(&conflict);
            assert!(!caras.is_empty() && caras.iter().all(|&f| (f as usize) < 6), "{caras:?}");
            assert_eq!(rounds, 2);
        }
        otro => panic!("Unsatisfiable: {otro:?}"),
    }

    // TooExpensive: la etapa donde se agotó el tope y lo explorado.
    let una = InterpretParams { max_rounds: 1, ..InterpretParams::default() };
    match correr_con(&cp, &r, una) {
        InterpretOutcome::TooExpensive { stage, explored } => {
            assert_eq!((stage, explored), (Stage::Rounds, 1));
        }
        otro => panic!("TooExpensive: {otro:?}"),
    }
}

// ------------------------------------------------- 2.10: la Reference sin promover no participa

#[test]
fn referencia_sin_promover_no_participa() {
    // La diagonal es una `Reference` con marcador M/V (valle). Sin promover: no se pliega ni
    // cambia de estado, el cálculo es el mismo que si la diagonal fuese ya «plana», y el job
    // la declara propuesta PENDIENTE (el motor no la promueve a escondidas).
    let cp = papel(true);
    let r =
        roles(&cp, |d| if d == Dir::Diagonal { CreaseRole::Reference } else { CreaseRole::Ridge });
    let diagonal = (0..cp.creases.len()).find(|&i| dir(&cp, i) == Dir::Diagonal).expect("diag");
    let job = InterpretJob::new(&cp, &r, InterpretParams::default()).expect("job");
    assert_eq!(job.pending_references(), vec![diagonal], "queda pendiente de aceptar");

    let con_marcador = correr_troceado(&cp, &r);
    let mut plana = cp.clone();
    plana.creases[diagonal].assignment = Flat;
    assert_eq!(
        correr_troceado(&plana, &r),
        con_marcador,
        "el marcador M/V de la referencia no influye: no participa"
    );
    let (a, unfolded) = assigned(con_marcador);
    assert_eq!(a[diagonal], Flat, "no se pliega");
    assert!(unfolded.is_empty(), "y el SAT no decide nada sobre ella: {unfolded:?}");

    // Una referencia SIN marcador (la `.cp` de código 4, ya `Flat`) también queda pendiente.
    let job = InterpretJob::new(&plana, &r, InterpretParams::default()).expect("job");
    assert_eq!(job.pending_references(), vec![diagonal]);

    // Aceptada la promoción, SÍ participa: con ella plegada el centro es impar, así que el SAT
    // la deja «sin plegar», y ya no está pendiente.
    let promovida = InterpretParams { promote_references: true, ..InterpretParams::default() };
    let job = InterpretJob::new(&cp, &r, promovida).expect("job");
    assert!(job.pending_references().is_empty());
    match correr_con(&cp, &r, promovida) {
        InterpretOutcome::Assigned { unfolded, .. } => assert_eq!(unfolded, vec![diagonal]),
        otro => panic!("{otro:?}"),
    }

    // Sin ninguna referencia no hay nada pendiente: una bisagra «sin plegar» no es una
    // propuesta, la decide el SAT.
    let bisagra =
        roles(&cp, |d| if d == Dir::Diagonal { CreaseRole::Hinge } else { CreaseRole::Ridge });
    let job = InterpretJob::new(&cp, &bisagra, InterpretParams::default()).expect("job");
    assert!(job.pending_references().is_empty());
}

// ------------------------------------------------- 2.11: NO REGRESIÓN, `roles: None` y todo `MvReal`

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

/// Los patrones que ya plegaban, con la M/V que traen dibujada.
fn patrones_que_pliegan() -> Vec<(&'static str, CreasePattern)> {
    // Waterbomb 1×1 (las dos diagonales y las dos medianas, de ocho sectores iguales) con la
    // M/V que el asignador de hoy le halla: una dibujada que SÍ pliega.
    let mut waterbomb = planarize(
        2.0,
        &[
            Segment::mountain((0.0, 0.0), (2.0, 2.0)),
            Segment::mountain((0.0, 2.0), (2.0, 0.0)),
            Segment::valley((1.0, 0.0), (1.0, 2.0)),
            Segment::valley((0.0, 1.0), (2.0, 1.0)),
        ],
    )
    .expect("planariza");
    let pliegues: Vec<bool> = waterbomb.creases.iter().map(|c| c.assignment.is_fold()).collect();
    match assign_mountain_valley(&waterbomb, &pliegues, AssignParams::default()) {
        AssignOutcome::Assigned(a) => {
            for (c, x) in waterbomb.creases.iter_mut().zip(a.assignment) {
                c.assignment = x;
            }
        }
        otro => panic!("el waterbomb debe plegar: {otro:?}"),
    }
    vec![
        ("miura 3x3", CreasePattern::from_json_str(MIURA_3X3).expect("fixture")),
        ("waterbomb", waterbomb),
        ("tira 2-1-2 V,M", tira(5.0, &[(2.0, Valley), (3.0, Mountain)])),
        ("tira acordeón", tira(4.0, &[(1.0, Valley), (2.0, Mountain), (3.0, Valley)])),
        ("tira 2-1-2 M,V", tira(5.0, &[(2.0, Mountain), (3.0, Valley)])),
    ]
}

fn todos_con(cp: &CreasePattern, rol: CreaseRole) -> Vec<CreaseRole> {
    cp.creases
        .iter()
        .map(|c| if c.assignment.is_fold() { rol } else { CreaseRole::Border })
        .collect()
}

#[test]
fn roles_none_y_mvreal_misma_asignacion() {
    for (nombre, cp) in patrones_que_pliegan() {
        let dibujada: Vec<CreaseAssignment> = cp.creases.iter().map(|c| c.assignment).collect();
        let pliegues: Vec<bool> = cp.creases.iter().map(|c| c.assignment.is_fold()).collect();
        let mvreal = todos_con(&cp, CreaseRole::MvReal);
        let libres = todos_con(&cp, CreaseRole::Free);

        // 1. El enrutado: ni sin roles ni con todo `MvReal`/`Free` se entra en el modo
        //    estructural; el camino es el de hoy (`MvAssignJob`).
        assert!(!structural_mode(None), "{nombre}");
        assert!(!structural_mode(Some(&mvreal)), "{nombre}: todo MvReal");
        assert!(!structural_mode(Some(&libres)), "{nombre}: todo Free");

        // 2. Aun forzando el motor por roles, todo `MvReal` no toca NINGUNA M/V ni pliega algo
        //    distinto: la misma asignación que hoy deja el patrón (el camino de hoy, sin
        //    libres, no calcula nada).
        match correr_troceado(&cp, &mvreal) {
            InterpretOutcome::Assigned { assigned, unfolded, unchecked, rounds } => {
                assert_eq!(assigned.assignment, dibujada, "{nombre}: la M/V dibujada no cambia");
                assert_eq!((assigned.free, unfolded.len(), unchecked, rounds), (0, 0, 0, 1));
            }
            otro => panic!("{nombre}: todo MvReal: {otro:?}"),
        }
        assert!(
            matches!(
                assign_mountain_valley(
                    &cp,
                    &vec![false; cp.creases.len()],
                    AssignParams::default()
                ),
                AssignOutcome::NothingFree
            ),
            "{nombre}: el camino de hoy sin libres"
        );

        // 3. Y con todo `Free` (el rol del patrón sin convención) el motor por roles da
        //    EXACTAMENTE lo que el asignador de hoy con todos los pliegues libres.
        let hoy = match assign_mountain_valley(&cp, &pliegues, AssignParams::default()) {
            AssignOutcome::Assigned(a) => a,
            otro => panic!("{nombre}: hoy: {otro:?}"),
        };
        match correr_troceado(&cp, &libres) {
            InterpretOutcome::Assigned { assigned, unfolded, .. } => {
                assert!(unfolded.is_empty(), "{nombre}");
                assert_eq!(assigned, hoy, "{nombre}: mismo informe que el camino de hoy");
            }
            otro => panic!("{nombre}: todo Free: {otro:?}"),
        }
    }
}

// ------------------------------------------------- 9.3: las unidades del job (para el protocolo)

#[test]
fn las_unidades_gastadas_no_dependen_del_troceo() {
    let cp = papel(true);
    let r = roles(&cp, |d| if d == Dir::Diagonal { CreaseRole::Hinge } else { CreaseRole::Ridge });
    let unidades = |por_paso: u64| {
        let mut job = InterpretJob::new(&cp, &r, InterpretParams::default()).expect("job");
        assert_eq!(job.units_done(), 0, "antes de empezar");
        for _ in 0..100_000 {
            if let InterpretStatus::Done(_) = job.step(por_paso) {
                return job.units_done();
            }
        }
        panic!("no termina");
    };
    let de_golpe = unidades(u64::MAX);
    assert!(de_golpe >= 3, "al menos tablas, codificacion y SAT: {de_golpe}");
    assert_eq!(unidades(1), de_golpe);
    assert_eq!(unidades(7), de_golpe);
    // Una unidad por llamada a `step(1)`: las llamadas hasta terminar SON las unidades.
    let mut job = InterpretJob::new(&cp, &r, InterpretParams::default()).expect("job");
    let mut llamadas = 0;
    while !matches!(job.step(1), InterpretStatus::Done(_)) {
        llamadas += 1;
    }
    assert_eq!(job.units_done(), llamadas + 1);
}
