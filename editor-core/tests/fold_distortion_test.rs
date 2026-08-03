//! La DEFORMACIÓN al plegar como detector de lo que Kawasaki y Maekawa no ven.
//!
//! Los dos teoremas hablan de un vértice contra sí mismo. Un patrón puede
//! cumplirlos en TODOS sus vértices y aun así no poder plegarse, porque los
//! vértices se restringen entre sí; decidir eso en general es NP-duro. Lo que sí
//! se puede es MEDIR qué le pasa al papel al intentarlo, y eso es lo que estos
//! tests fijan.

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

/// GARANTIZA que las figuras que NO tienen forma plegada se DELATAN.
///
/// Todas cumplen Kawasaki, Maekawa y plano-plegabilidad local en cada vértice
/// —lo fijan los tests de `generators`— y aun así no existe una forma que el
/// papel pueda adoptar: son varios vértices interiores que no se ponen de
/// acuerdo. Ningún criterio local puede verlo; esta medida sí.
#[test]
fn patterns_with_no_folded_shape_give_themselves_away() {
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
/// Una figura que sí se pliega pasa por un bache a mitad de camino —el waterbomb
/// 1×1 llega al 6.9 % hacia el 60 % del recorrido— y VUELVE a cero, porque el
/// papel atraviesa un sitio estrecho y sale. Quedarse con el máximo confundiría
/// ese tránsito con una figura rota.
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
