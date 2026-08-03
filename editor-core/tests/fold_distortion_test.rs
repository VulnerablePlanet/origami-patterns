//! La DEFORMACIÓN al plegar: cuánto se aleja de isométrico lo que el simulador
//! acaba enseñando.
//!
//! El papel se DOBLA, no se estira, así que cualquier valor apreciable dice que
//! la forma en pantalla no es una que ese papel pueda adoptar. Eso es lo que
//! estos tests fijan — y SOLO eso: un número alto acusa al simulador, no al
//! dibujo. Un Miura 4×2 que `bar_hinge_solve` pliega hasta 171° con 0.00 % de
//! deformación sale de esta simulación con un 4.95 %.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::physics::{Material, PhysicsParams, PhysicsSession, DISTORTION_WARNING};

fn distorsion(cp: &CreasePattern) -> f64 {
    let mut s =
        PhysicsSession::folded_from_pattern(cp, &PhysicsParams::default(), Material::default())
            .expect("la sesión de física debe arrancar");
    s.precompute_trajectory(120);
    s.fold_distortion()
        .expect("con el recorrido calculado la distorsión existe")
}

fn cp_de(doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>) -> CreasePattern {
    doc.expect("generador válido")
        .to_crease_pattern()
        .expect("el patrón debe planarizar")
}

/// GARANTIZA que las figuras que SÍ se pliegan terminan el recorrido sin
/// deformar el papel.
///
/// Es la mitad que evita el falso positivo: si esto fallara, la herramienta
/// estaría avisando de un problema a quien no lo tiene, que es peor que no
/// avisar. Las tres tienen UN vértice interior, que es la frontera medida:
/// con uno, cualquier asignación localmente válida se puede realizar.
#[test]
fn patterns_that_do_fold_end_up_undistorted() {
    for (nombre, cp) in [
        ("waterbomb 1x1", cp_de(generators::waterbomb(1, 0.3))),
        ("miura 2x2", cp_de(generators::miura(2, 2, 0.7, 0.5, 0.3))),
        ("acordeon", cp_de(generators::accordion(6, 2, 8, 0.3))),
    ] {
        let d = distorsion(&cp);
        assert!(
            d < DISTORTION_WARNING,
            "{nombre} se pliega de verdad, pero la medida dice que se deforma un \
             {:.1} % — eso es un aviso FALSO, y avisar a quien no tiene el problema \
             es peor que no avisar",
            d * 100.0
        );
    }
}

/// GARANTIZA que cuando el simulador NO encuentra la forma, la medida lo
/// delata en vez de dejar pasar un papel estirado como si fuera bueno.
///
/// Los cuatro cumplen Kawasaki, Maekawa y plano-plegabilidad local en cada
/// vértice —lo fijan los tests de `generators`— y los cuatro tienen VARIOS
/// vértices interiores, que es la frontera medida: con uno solo el simulador
/// acierta siempre; con más, falla. Y falla igual con la asignación de libro
/// que con la de los generadores, así que no es cosa de la asignación.
///
/// Este test NO afirma que esos patrones sean imposibles. Afirma que el
/// simulador no da con su forma, que es lo único comprobado.
#[test]
fn the_measure_catches_when_the_simulator_cannot_find_the_shape() {
    for (nombre, cp) in [
        ("waterbomb 2x2", cp_de(generators::waterbomb(2, 0.3))),
        ("waterbomb 3x3", cp_de(generators::waterbomb(3, 0.3))),
        ("miura 3x3", cp_de(generators::miura(3, 3, 0.7, 0.5, 0.3))),
        ("miura 4x4", cp_de(generators::miura(4, 4, 0.7, 0.5, 0.3))),
    ] {
        let d = distorsion(&cp);
        assert!(
            d > DISTORTION_WARNING,
            "{nombre} no tiene forma plegada exacta y la medida no lo delata: \
             solo {:.1} % de deformación",
            d * 100.0
        );
    }
}

/// GARANTIZA que se mide al FINAL del recorrido y no el máximo.
///
/// No es un detalle de implementación: es lo que hace que la medida distinga.
/// Una figura que el simulador SÍ pliega pasa por un bache a mitad de camino —el
/// waterbomb 1×1 llega al 6.9 % hacia el 60 % del recorrido— y VUELVE a cero,
/// porque el papel atraviesa un sitio estrecho y sale. Quedarse con el máximo
/// confundiría ese tránsito con un plegado fallido.
#[test]
fn the_transient_hump_of_a_foldable_pattern_is_not_a_defect() {
    use engine::physics::max_bar_strain;
    let cp = cp_de(generators::waterbomb(1, 0.3));
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    s.precompute_trajectory(120);
    let mut pico = 0.0_f64;
    for k in 0..=20 {
        s.set_fold_progress(k as f64 / 20.0);
        pico = pico.max(max_bar_strain(s.positions(), &s.state.bars));
    }
    let final_ = s.fold_distortion().unwrap();
    assert!(
        pico > 3.0 * DISTORTION_WARNING,
        "el caso debe tener un bache de verdad para que el test muerda; pico {:.1} %",
        pico * 100.0
    );
    assert!(
        final_ < DISTORTION_WARNING,
        "y debe terminar limpio: {:.1} %",
        final_ * 100.0
    );
}

/// Miura-ori de LIBRO: filas rectas en `y`, columnas en zigzag. Asignación
/// clásica — horizontales montaña, y el tramo vertical entre la fila `i` y la
/// `i+1` alterna con la paridad de `i`, que en cada vértice interior da el 3:1
/// que pide Maekawa.
fn miura_de_libro(cols: usize, rows: usize, objetivo: f64) -> CreasePattern {
    use engine::cp::{Crease, CreaseAssignment, Face, Vertex};
    use nalgebra::Point2;
    let (w, h, shift) = (1.0, 0.8, 0.35);
    let idx = |i: usize, j: usize| i * (cols + 1) + j;
    let vertices = (0..=rows)
        .flat_map(|i| {
            (0..=cols).map(move |j| Vertex {
                position: Point2::new(j as f64 * w + (i % 2) as f64 * shift, i as f64 * h),
                is_boundary: i == 0 || j == 0 || i == rows || j == cols,
            })
        })
        .collect();
    let mut creases: Vec<Crease> = Vec::new();
    let mut add = |a: usize, b: usize, asig: CreaseAssignment, cs: &mut Vec<Crease>| {
        let ang = match asig {
            CreaseAssignment::Mountain => -objetivo,
            CreaseAssignment::Valley => objetivo,
            _ => 0.0,
        };
        cs.push(Crease { v0: a, v1: b, assignment: asig, target_fold_angle: ang });
    };
    for i in 0..=rows {
        for j in 0..cols {
            let a = if i == 0 || i == rows {
                CreaseAssignment::Border
            } else {
                CreaseAssignment::Mountain
            };
            add(idx(i, j), idx(i, j + 1), a, &mut creases);
        }
    }
    for i in 0..rows {
        for j in 0..=cols {
            let a = if j == 0 || j == cols {
                CreaseAssignment::Border
            } else if i % 2 == 0 {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            };
            add(idx(i, j), idx(i + 1, j), a, &mut creases);
        }
    }
    let faces = (0..rows)
        .flat_map(|i| {
            (0..cols).map(move |j| Face {
                vertices: vec![idx(i, j), idx(i, j + 1), idx(i + 1, j + 1), idx(i + 1, j)],
            })
        })
        .collect();
    CreasePattern { vertices, creases, faces }
}

/// GARANTIZA el CONTRAEJEMPLO: existe un patrón que se pliega casi plano de
/// forma exacta y que esta simulación NO consigue plegar.
///
/// # Para qué sirve fijar esto
///
/// Para que nadie vuelva a leer una deformación alta como «este dibujo es
/// imposible». Yo lo leí así y lo escribí en la documentación y en el aviso del
/// visor, y era falso: había comparado contra el solver rígido pidiéndole los
/// ±90° que el patrón declaraba, no el plegado completo. Con el objetivo puesto
/// a 171° el solver lo resuelve igual, y con deformación CERO.
///
/// Lo que este test fija es el hecho que desmonta aquella lectura. El día que la
/// física aprenda a plegar patrones de varios vértices, aquí se podrá añadir la
/// otra mitad —que la simulación también lo consigue— y ese día habrá que
/// reescribir el aviso del visor otra vez, esta vez para quitarlo.
#[test]
fn a_pattern_that_provably_folds_can_still_defeat_the_simulator() {
    use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
    use engine::physics::max_bar_strain;
    use std::f64::consts::PI;

    let cp = miura_de_libro(4, 2, 0.95 * PI);
    let sesion = PhysicsSession::folded_from_pattern(
        &cp,
        &PhysicsParams::default(),
        Material::default(),
    )
    .expect("la sesión debe arrancar");
    let barras = sesion.state.bars.clone();

    // 1. La forma plegada EXISTE, y es exacta.
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default())
        .expect("el Miura 4x2 de libro es rigidamente plegable");
    let fin = traj.frames.last().expect("la trayectoria tiene fotogramas");
    let angulo = fin
        .state
        .fold_angles
        .iter()
        .fold(0.0_f64, |m, a| m.max(a.abs()));
    let deformacion_rigida = max_bar_strain(&fin.positions, &barras);
    assert!(
        angulo > 0.9 * PI,
        "el solver rigido debe llegar casi a plano; se quedo en {:.0} grados",
        angulo.to_degrees()
    );
    assert!(
        deformacion_rigida < 1e-6,
        "y su forma es isometrica por construccion; mide {:.2e}",
        deformacion_rigida
    );

    // 2. Y la simulación NO da con ella.
    let mut s = sesion;
    s.precompute_trajectory(120);
    let d = s.fold_distortion().expect("recorrido calculado");
    assert!(
        d > DISTORTION_WARNING,
        "si esto ya no falla, ENHORABUENA: la fisica ha aprendido a plegar patrones \
         de varios vertices ({:.2} % de deformacion). Quita este test, y con el el \
         aviso de plegado aproximado del visor.",
        d * 100.0
    );
}
