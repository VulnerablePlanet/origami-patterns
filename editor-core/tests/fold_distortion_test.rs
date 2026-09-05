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

/// Patrones de UN vértice interior, que son los que hoy conservan su trayectoria
/// rígida: ver la guarda `rigid_trajectory_folds_it` del motor.
const SINGLE_VERTEX_MIURA: &str =
    include_str!("../../engine/tests/fixtures/single_vertex_miura.json");
const MIURA_3X3_FIXTURE: &str = include_str!("../../engine/tests/fixtures/miura_3x3.json");

/// Deformación por el camino que sigue la APLICACIÓN: se construye la sesión y
/// se la deja terminar su recorrido, sea el rígido o el de física.
///
/// Aquí había un `precompute_trajectory(120)`, que fuerza el camino de física y
/// se salta el enrutado. Medía, por tanto, algo que la aplicación ya no hace —y
/// daba verde igual, que es lo peligroso de un test que no ejercita el camino
/// real.
fn distorsion(cp: &CreasePattern) -> f64 {
    let mut s =
        PhysicsSession::folded_from_pattern(cp, &PhysicsParams::default(), Material::default())
            .expect("la sesión de física debe arrancar");
    let mut pasos = 0;
    while !s.trajectory_is_ready() {
        s.step();
        pasos += 1;
        assert!(pasos < 10_000, "el recorrido no termina");
    }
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
        // Estos dos llegaron aquí desde el otro grupo el día que se corrigió la
        // asignación M/V del generador: alternaba por FILA cuando la que pliega
        // alterna por COLUMNA. Con la buena, el visor los resuelve por el camino
        // RÍGIDO y salen con deformación 0.00 % — venían del 13.64 % y el 6.52 %.
        ("miura 3x3", cp_de(generators::miura(3, 3, 0.7, 0.5, 0.3))),
        ("miura 4x4", cp_de(generators::miura(4, 4, 0.7, 0.5, 0.3))),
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
/// waterbomb 1×1 llega al 4.4 % hacia el 60 % del recorrido— y VUELVE a cero,
/// porque el papel atraviesa un sitio estrecho y sale. Quedarse con el máximo
/// confundiría ese tránsito con un plegado fallido.
///
/// El bache MENGUÓ, y por eso el listón de abajo bajó con él: era 6.9 % cuando
/// el pliegue tenía la última palabra sobre la longitud de las barras, y es
/// 4.4 % desde que la isometría cierra cada subpaso. La guarda sigue haciendo su
/// trabajo —el bache tiene que superar el umbral de aviso para que el test
/// signifique algo— pero se mide contra lo que hoy pasa, no contra lo que pasaba.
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
        pico > 2.0 * DISTORTION_WARNING,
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
    let add = |a: usize, b: usize, asig: CreaseAssignment, cs: &mut Vec<Crease>| {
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

/// GARANTIZA que un patrón con trayectoria rígida se pliega EXACTO.
///
/// # De dónde viene este test
///
/// De su contrario. Aquí había un CONTRAEJEMPLO: un Miura-ori 4×2 de libro que
/// `bar_hinge_solve` plegaba hasta 171° con deformación cero mientras la sesión
/// lo dejaba en un 4.95 %. Existía para desmontar una lectura mía equivocada —yo
/// había escrito que una deformación alta significaba que el dibujo era
/// imposible— y su mensaje de fallo decía qué hacer el día que eso se arreglara.
///
/// Se arregló, y no enseñando a la física a plegar sino PREGUNTANDO ANTES: la
/// sesión intenta primero la trayectoria rígida y solo simula si no la hay. El
/// contraejemplo se convierte así en la garantía.
///
/// # Qué se exige
///
/// Las dos mitades, porque una sin la otra no vale: que la forma sea isométrica
/// —el papel se dobla, no se estira— y que cada pliegue doble en el SENTIDO que
/// se dibujó. Lo segundo no es gratis: `bar_hinge` y `physics` miden el ángulo
/// diedro con convenios OPUESTOS, y sin el puente un patrón dibujado todo en
/// montaña se vería plegado todo en valle.
#[test]
fn a_pattern_with_a_rigid_trajectory_is_folded_exactly() {
    use engine::physics::{dihedral_angle, max_bar_strain, HingeKind};
    use std::f64::consts::PI;

    for (nombre, json) in [
        ("vertice suelto", SINGLE_VERTEX_MIURA),
        ("miura 3x3", MIURA_3X3_FIXTURE),
    ] {
        let cp = CreasePattern::from_json_str(json).expect("fixture válido");
        let mut s = PhysicsSession::folded_from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .expect("la sesión debe arrancar");
        let mut pasos = 0;
        while !s.trajectory_is_ready() {
            s.step();
            pasos += 1;
            assert!(pasos < 10_000, "el recorrido no termina");
        }
        s.set_fold_progress(1.0);

        let deformacion = max_bar_strain(s.positions(), &s.state.bars);
        assert!(
            deformacion < 1e-6,
            "{nombre}: tiene trayectoria rigida y aun asi el papel sale              estirado un {:.2e}. La sesion deberia estar leyendo esa trayectoria, no              simulando — mira `rigid_trajectory`.",
            deformacion
        );

        let mut cerrado: f64 = 0.0;
        for h in s.hinges.iter().filter(|h| h.kind == HingeKind::Fold) {
            let a = dihedral_angle(s.positions(), h.i, h.j, h.flap_a, h.flap_b);
            cerrado = cerrado.max(a.abs());
            if a.abs() <= 0.05 {
                continue; // esencialmente plano: su signo es ruido
            }
            assert_eq!(
                a.signum(),
                h.target_angle.signum(),
                "{nombre}: el pliegue ({},{}) dobla a {a:+.3} cuando se dibujo                  hacia {:+.3}. Los dos modulos miden el diedro con convenios opuestos;                  mira el reflejo en Z de `rigid_trajectory`.",
                h.i,
                h.j,
                h.target_angle
            );
        }
        assert!(
            cerrado > 0.9 * PI,
            "{nombre}: con el mando al maximo el pliegue mas cerrado se queda              en {:.0} % de pi",
            100.0 * cerrado / PI
        );
    }
}

/// GARANTIZA que el detector de grados de libertad ve UNO en un Miura-ori.
///
/// Es la propiedad más conocida de esta teselación: un Miura es un mecanismo de
/// un solo grado de libertad, a cualquier tamaño. Que el solver rígido dijera
/// `NotSingleDof { detected: 6 }` en un 3×3 no era una propiedad del patrón sino
/// un fallo suyo, y uno que no se veía venir.
///
/// # Qué fallaba
///
/// La proyección de la semilla a la variedad de restricciones no acotaba el paso
/// de Newton, y Newton se DISPARABA: ángulos de pliegue de 152.289 radianes,
/// unas veinticuatro mil vueltas. Y «convergía», porque las restricciones de
/// cierre son productos de rotaciones y por tanto PERIÓDICAS — el residuo bajaba
/// a 3.6e-11 tan ricamente.
///
/// El daño estaba después: el Jacobiano se calcula por diferencias finitas con
/// paso `1e-7`, y un `f64` de magnitud `1e5` resuelve como mucho `1e-11`. La
/// derivada en ese punto era RUIDO, el espectro salía con seis valores hundidos
/// en `1e-10`, y el rango medido sobre ruido daba seis grados de libertad.
///
/// # Por qué importaba
///
/// Porque `NotSingleDof` es lo que decide que un patrón NO tiene trayectoria
/// rígida y hay que plegarlo por física, que es aproximado. Estos Miura sí la
/// tienen: con el arreglo se pliegan con **0.00 %** de deformación, mientras la
/// física los deja entre el 6.5 % y el 13.7 %.
#[test]
fn the_dof_detector_sees_one_degree_of_freedom_in_a_miura() {
    use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
    use engine::physics::max_bar_strain;
    use std::f64::consts::PI;

    for (cols, rows) in [(2usize, 2usize), (4, 2), (3, 3), (4, 4)] {
        let cp = miura_de_libro(cols, rows, 0.95 * PI);
        let barras = PhysicsSession::from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .expect("la sesión debe arrancar")
        .state
        .bars
        .clone();

        let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap_or_else(|e| {
            panic!(
                "el Miura {cols}×{rows} es un mecanismo de UN grado de libertad y el \
                 detector dice {e:?}. Mira el tope del paso de Newton al proyectar la \
                 semilla (SEED_STEP_LIMIT): sin él Newton se dispara y el rango se mide \
                 sobre ruido de diferencias finitas."
            )
        });
        assert_eq!(traj.dof, 1, "Miura {cols}×{rows}: grados de libertad");

        // Y la trayectoria que sale es ISOMÉTRICA, que es lo que la hace valiosa.
        let fin = traj.frames.last().expect("hay fotogramas");
        let deformacion = max_bar_strain(&fin.positions, &barras);
        assert!(
            deformacion < 1e-6,
            "Miura {cols}×{rows}: la trayectoria rigida deforma el papel un {:.2e}",
            deformacion
        );
    }
}

/// GARANTIZA que la semilla desde la que se mide el rango sigue siendo un estado
/// LIGERAMENTE plegado.
///
/// Es la condición que el arreglo protege, dicha directamente en vez de a través
/// de su síntoma. Si alguien quita el tope del paso de Newton, esto se rompe
/// antes de que se rompa nada más — y el mensaje dice dónde mirar.
///
/// Se comprueba por el lado observable: un patrón cuya semilla se dispara acaba
/// con el Jacobiano medido sobre ruido, y eso se manifiesta como un rango
/// absurdamente bajo. Aquí se exige lo contrario en la familia entera.
#[test]
fn the_rank_is_measured_on_a_barely_folded_seed() {
    use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
    use std::f64::consts::PI;
    // Cuatro tamaños y dos aperturas: si la proyeccion se disparara en alguno,
    // el detector lo delataria con un dof inflado.
    for (cols, rows) in [(2usize, 2usize), (3, 3), (4, 4), (4, 2)] {
        for frac in [0.5, 0.95] {
            let cp = miura_de_libro(cols, rows, frac * PI);
            let dof = bar_hinge_solve(&cp, &BarHingeConfig::default())
                .map(|t| t.dof)
                .unwrap_or_else(|e| panic!("Miura {cols}×{rows} a {frac}π: {e:?}"));
            assert_eq!(dof, 1, "Miura {cols}×{rows} a {frac}π");
        }
    }
}
