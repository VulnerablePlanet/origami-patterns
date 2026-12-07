//! `InterpretJob` de punta a punta: roles → tablas → SAT local → capas globales
//! (`MvAssignJob`). Casos sintéticos pequeños y deterministas; sin tiempos.

use engine::assignment::job::{InterpretJob, InterpretOutcome, InterpretParams, InterpretStatus};
use engine::assignment::role::CreaseRole;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::planar::{planarize, Segment};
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
fn sin_pliegues_libres_no_se_buscan_capas() {
    // Todo fijado por su M/V real: no queda nada que calcular y las capas no se buscan; el
    // veredicto lo dice (`layers_checked = false`) en vez de fingir una comprobación.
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
        InterpretOutcome::Assigned { layers_checked, assigned, unfolded, .. } => {
            assert!(!layers_checked);
            assert!(unfolded.is_empty());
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
