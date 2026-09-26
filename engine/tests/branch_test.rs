//! BUG-001: la selección de RAMA en la bifurcación plana.
//!
//! El estado plano es un punto de bifurcación, y la rama del PLIEGUE SIMPLE
//! —doblar por una línea y dejar el resto del papel quieto— es un movimiento
//! rígido tan legítimo como el que el dibujo describe. Durante mucho tiempo el
//! solver elegía esa: 2 de 4 pliegues en un Miura 2×2, 3 de 12 en un 3×3, 4 de
//! 24 en un 4×4, con lo que esos patrones caían al plegado aproximado por física
//! pudiendo plegarse exactos.
//!
//! Aquí vive la FRONTERA del bug: hay patrones que el solver rechaza CON RAZÓN,
//! y confundirlos con BUG-001 lleva a «arreglar» algo que ya está bien. El bug
//! propiamente dicho se fija en `editor-core/tests/branch_test.rs`, sobre los
//! patrones que el generador produce de verdad — un Miura escrito a mano es
//! fácil de escribir MAL, y un fixture con la asignación equivocada acusa al
//! solver de un fallo que es del fixture (me pasó al escribir esto: alternar los
//! tramos verticales por FILA en vez de por COLUMNA deja la mitad de los signos
//! en contra, y parece BUG-001 clavado).

use engine::bar_hinge::{bar_hinge_solve, straight_cross_vertices, BarHingeConfig};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::physics::{dihedral_angle, hinges_from_pattern, HingeKind};
use nalgebra::Point2;

/// Hasta dónde se conduce el plegado, igual que `physics::rigid_trajectory`.
const RIGID_FOLD_ANGLE: f64 = 0.99 * std::f64::consts::PI;

/// Cuánto tiene que doblarse un pliegue, respecto del más cerrado, para contar
/// como doblado DE VERDAD. Mismo criterio que la guarda del motor.
const DOBLADO: f64 = 0.3;

/// Vértice interior donde DOS RECTAS se cruzan con ángulo `alpha`: cuatro
/// creases, cada una con su opuesta exactamente colineal.
fn cruce_de_rectas(alpha: f64) -> CreasePattern {
    use CreaseAssignment::{Border, Mountain, Valley};
    let dir = [0.0, alpha, std::f64::consts::PI, std::f64::consts::PI + alpha];
    let mut vertices = vec![Vertex { position: Point2::new(0.0, 0.0), is_boundary: false }];
    for a in dir {
        vertices.push(Vertex { position: Point2::new(a.cos(), a.sin()), is_boundary: true });
    }
    let f = |v0, v1, a: CreaseAssignment| Crease {
        v0,
        v1,
        assignment: a,
        target_fold_angle: match a {
            Mountain => -RIGID_FOLD_ANGLE,
            Valley => RIGID_FOLD_ANGLE,
            _ => 0.0,
        },
    };
    CreasePattern {
        vertices,
        creases: vec![
            f(0, 1, Mountain),
            f(0, 2, Valley),
            f(0, 3, Mountain),
            f(0, 4, Mountain),
            f(1, 2, Border),
            f(2, 3, Border),
            f(3, 4, Border),
            f(4, 1, Border),
        ],
        faces: vec![
            Face { vertices: vec![0, 1, 2] },
            Face { vertices: vec![0, 2, 3] },
            Face { vertices: vec![0, 3, 4] },
            Face { vertices: vec![0, 4, 1] },
        ],
    }
}

/// Ángulos diédricos de los pliegues en el ÚLTIMO fotograma, con su objetivo.
fn cierre_final(cp: &CreasePattern) -> Vec<(f64, f64)> {
    let t = bar_hinge_solve(cp, &BarHingeConfig::default()).expect("el solver debe resolver");
    let last = &t.frames.last().expect("hay fotogramas").positions;
    hinges_from_pattern(cp)
        .expect("las bisagras se extraen")
        .iter()
        .filter(|h| h.kind == HingeKind::Fold)
        .map(|h| (dihedral_angle(last, h.i, h.j, h.flap_a, h.flap_b), h.target_angle))
        .collect()
}

/// GARANTIZA que NO se confunda con BUG-001 un patrón que el solver rechaza con
/// razón.
///
/// En un cruce de rectas el pliegue simple no es una rama entre varias: es la
/// ÚNICA que sale del plano. Devolverlo es acertar, y este test existe para que
/// nadie —yo el primero— vuelva a leer ese 2 de 4 como el bug y se ponga a
/// «arreglar» el solver. Ver [`straight_cross_vertices`] para la medida.
#[test]
fn el_cruce_de_rectas_no_es_bug_001() {
    for grados in [45.0_f64, 70.0, 90.0, 110.0] {
        let cp = cruce_de_rectas(grados.to_radians());
        assert_eq!(
            straight_cross_vertices(&cp),
            vec![0],
            "el cruce a {grados}° debe reconocerse como cruce de rectas"
        );
        let angulos = cierre_final(&cp);
        let mayor = angulos.iter().map(|(a, _)| a.abs()).fold(0.0_f64, f64::max);
        let doblados = angulos.iter().filter(|(a, _)| a.abs() >= DOBLADO * mayor).count();
        assert_eq!(
            doblados,
            2,
            "en un cruce de rectas solo el pliegue simple sale del plano, y el solver \
             devolvió {doblados} de {} pliegues doblados a {grados}°",
            angulos.len()
        );
    }
}

/// GARANTIZA que el certificado no dispara donde no debe: un vértice cuyas
/// creases NO son colineales dos a dos no es un cruce de rectas, y marcarlo lo
/// mandaría a un diagnóstico falso.
#[test]
fn un_vertice_normal_no_es_un_cruce_de_rectas() {
    // El mismo montaje, pero moviendo una crease fuera de la recta: basta una
    // décima de grado para que la rama exista, y el certificado tiene que
    // soltarlo. Ver [`straight_cross_vertices`] para por qué el umbral es tacaño.
    use CreaseAssignment::{Border, Mountain, Valley};
    let a = std::f64::consts::FRAC_PI_2;
    let torcido = std::f64::consts::PI + 0.1_f64.to_radians();
    let dir = [0.0, a, torcido, std::f64::consts::PI + a];
    let mut vertices = vec![Vertex { position: Point2::new(0.0, 0.0), is_boundary: false }];
    for d in dir {
        vertices.push(Vertex { position: Point2::new(d.cos(), d.sin()), is_boundary: true });
    }
    let f = |v0, v1, asig| Crease { v0, v1, assignment: asig, target_fold_angle: 0.0 };
    let cp = CreasePattern {
        vertices,
        creases: vec![
            f(0, 1, Mountain),
            f(0, 2, Valley),
            f(0, 3, Mountain),
            f(0, 4, Mountain),
            f(1, 2, Border),
            f(2, 3, Border),
            f(3, 4, Border),
            f(4, 1, Border),
        ],
        faces: vec![
            Face { vertices: vec![0, 1, 2] },
            Face { vertices: vec![0, 2, 3] },
            Face { vertices: vec![0, 3, 4] },
            Face { vertices: vec![0, 4, 1] },
        ],
    };
    assert!(
        straight_cross_vertices(&cp).is_empty(),
        "una crease a 0.1 grados de la recta ya NO es un cruce de rectas"
    );
}
