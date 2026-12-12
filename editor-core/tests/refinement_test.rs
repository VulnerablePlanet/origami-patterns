//! El REFINADO del recorrido en segundo plano (método de la cuerda).
//!
//! Lo que se refina es el recorrido de los patrones sin plegado rígido, que sale
//! de la continuación de ida con el papel estirado. La banda con los DOS
//! extremos anclados —el plano y el estado plegado isométrico exacto— lo
//! arregla: medido, el waterbomb 2×2 pasa de un pico del 11.4 % de estirado y un
//! 82 % de cierre a 1.7 % y 100 %.
//!
//! Se hace en segundo plano y sobre una tabla aparte porque el método **no
//! converge de forma monótona** —el 3×3 sube a 33.4 % antes de bajar— y porque
//! cuesta treinta veces lo que el recorrido.
//!
//! Estos tests fijan el CONTRATO, que es lo que hace la función usable: nunca
//! empeora, nunca congela, y no se mete donde no hay nada que ganar.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::physics::{
    dihedral_angle, max_bar_strain, HingeKind, Material, PhysicsParams, PhysicsSession,
    RefinementOutcome, DISTORTION_WARNING,
};

const NON_RIGID: &str = include_str!("../../engine/tests/fixtures/non_rigid.json");

fn cp_de(
    d: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
) -> CreasePattern {
    d.expect("el generador produce el documento").to_crease_pattern().expect("el patrón planariza")
}

/// Sesión con su recorrido ya calculado.
fn sesion(cp: &CreasePattern) -> PhysicsSession {
    let mut s =
        PhysicsSession::folded_from_pattern(cp, &PhysicsParams::default(), Material::default())
            .expect("la sesión arranca");
    let mut pasos = 0;
    while !s.trajectory_is_ready() {
        s.step();
        pasos += 1;
        assert!(pasos < 100_000, "el recorrido no termina");
    }
    s
}

/// Lleva el refinado hasta el final dando pasos, como haría el visor.
fn refina_del_todo(s: &mut PhysicsSession) {
    let mut pasos = 0;
    while s.is_refining() {
        s.step();
        pasos += 1;
        assert!(pasos < 5_000_000, "el refinado no termina");
    }
}

/// GARANTIZA lo que la función promete: que el papel salga MENOS deformado, y
/// que además CIERRE.
///
/// | patrón        | antes (pico / extremo / cierre) | después              |
/// |---------------|---------------------------------|----------------------|
/// | waterbomb 2×2 | 10.68 % / 3.80 % / 82 %         | 2.34 % / 0.00 % / 100 % |
/// | waterbomb 3×3 | 13.42 % / 12.67 % / 66 %        | 8.94 % / 0.00 % / 100 % |
///
/// El extremo sale isométrico EXACTO porque el extremo ES el estado plegado
/// isométrico: es el anclaje de la banda, y no se toca.
#[test]
fn el_refinado_deja_el_papel_menos_deformado_y_cerrado() {
    for celdas in [2usize, 3] {
        let cp = cp_de(generators::waterbomb(celdas, 0.3));
        let mut s = sesion(&cp);
        let antes = s.fold_distortion().expect("hay recorrido");
        assert!(
            antes > DISTORTION_WARNING,
            "el waterbomb {celdas}×{celdas} debe partir deformado para que el test muerda:              {:.2} %",
            antes * 100.0
        );
        assert!(s.begin_refinement(&cp), "debe poder refinarse");
        refina_del_todo(&mut s);
        let despues = s.fold_distortion().expect("sigue habiendo recorrido");
        assert!(
            despues < 1e-9,
            "el waterbomb {celdas}×{celdas} debía terminar en el anclaje isométrico y sale              con {:.2e} de deformación (venía de {:.2} %)",
            despues,
            antes * 100.0
        );
        // Y el resultado se puede CONTAR: un afinado que entra lo dice, y dice
        // desde dónde. Sin esto el visor no puede distinguir «no hacía falta»
        // de «se calculó una mejora y se tiró».
        match s.last_refinement() {
            Some(RefinementOutcome::Adopted { antes: a, despues: d }) => assert!(
                d < a,
                "el waterbomb {celdas}×{celdas} dice haber adoptado y no mejora: {:.2} % -> {:.2} %",
                a * 100.0,
                d * 100.0
            ),
            otro => panic!(
                "el waterbomb {celdas}×{celdas} adoptó la banda pero no lo cuenta: {otro:?}"
            ),
        }
        // Y CIERRA: todos los pliegues al final del recorrido.
        s.set_fold_progress(1.0);
        s.step();
        let pos = s.positions().to_vec();
        let flojo = s
            .hinges
            .iter()
            .filter(|h| h.kind == HingeKind::Fold)
            .map(|h| dihedral_angle(&pos, h.i, h.j, h.flap_a, h.flap_b).abs())
            .fold(f64::INFINITY, f64::min);
        assert!(
            flojo > 0.99 * std::f64::consts::PI,
            "el waterbomb {celdas}×{celdas} deja un pliegue a {:.1}° con el mando al máximo",
            flojo.to_degrees()
        );
    }
}

/// GARANTIZA que el pico de deformación baja en TODO el recorrido, no solo al
/// final.
///
/// La distinción importa: `fold_distortion` mide el extremo, y una banda podría
/// arreglar el final dejando un bache peor a mitad de camino — que es justo lo
/// que hacía la continuación invertida, mejorando el extremo de 12.67 a 5.65 %
/// mientras disparaba el máximo del camino a 38.7 %.
#[test]
fn el_pico_de_todo_el_recorrido_tambien_baja() {
    for celdas in [2usize, 3] {
        let cp = cp_de(generators::waterbomb(celdas, 0.3));
        let mut s = sesion(&cp);
        let pico = |s: &mut PhysicsSession| {
            let mut m: f64 = 0.0;
            for k in 0..=40 {
                s.set_fold_progress(k as f64 / 40.0);
                s.step();
                m = m.max(max_bar_strain(s.positions(), &s.state.bars));
            }
            m
        };
        let antes = pico(&mut s);
        s.set_fold_progress(1.0);
        assert!(s.begin_refinement(&cp), "debe poder refinarse");
        refina_del_todo(&mut s);
        let despues = pico(&mut s);
        assert!(
            despues < antes,
            "el waterbomb {celdas}×{celdas}: el pico del recorrido no bajó, {:.2} % -> {:.2} %",
            antes * 100.0,
            despues * 100.0
        );
    }
}

/// GARANTIZA que no se mete donde no le llaman.
///
/// Tres negativas, cada una por su motivo:
/// - un patrón que ya pliega isométrico no tiene nada que ganar;
/// - uno cuyo estado plegado no cierra no tiene ANCLAJE (el fixture `non_rigid`
///   reconstruye con un 27.9 % de estirado: eso no es un anclaje, es un papel
///   roto);
/// - y no se arranca un refinado sobre otro.
#[test]
fn el_refinado_se_niega_cuando_no_toca() {
    // Ya isométrico: el Miura va por el camino rígido con 0.00 % de deformación.
    let miura = cp_de(generators::miura(3, 3, 0.7, 0.5, 0.3));
    let mut s = sesion(&miura);
    assert!(s.last_refinement().is_none(), "sin afinado no hay desenlace que contar");
    assert!(
        !s.begin_refinement(&miura),
        "el Miura ya pliega exacto: refinarlo es gastar por gastar"
    );
    assert!(
        s.last_refinement().is_none(),
        "negarse a refinar NO es un desenlace: no se ha calculado nada"
    );

    // Sin anclaje.
    let nr = CreasePattern::from_json_str(NON_RIGID).expect("fixture válido");
    let mut s = sesion(&nr);
    assert!(
        s.fold_distortion().expect("hay recorrido") > DISTORTION_WARNING,
        "el fixture debe estar deformado, si no este test no prueba lo que dice"
    );
    assert!(
        !s.begin_refinement(&nr),
        "`non_rigid` no tiene estado plegado isométrico al que anclar la banda"
    );

    // Y no dos veces a la vez.
    let wb = cp_de(generators::waterbomb(2, 0.3));
    let mut s = sesion(&wb);
    assert!(s.begin_refinement(&wb));
    assert!(!s.begin_refinement(&wb), "no se arranca un refinado sobre otro");
}

/// GARANTIZA que el recorrido sigue siendo usable MIENTRAS se refina.
///
/// Es la razón de ser del doble búfer: el mando lee la tabla buena todo el rato
/// y no ve nada a medias. Si esto fallara, el refinado sería una congelación con
/// otro nombre.
#[test]
fn el_mando_funciona_durante_el_refinado() {
    let cp = cp_de(generators::waterbomb(2, 0.3));
    let mut s = sesion(&cp);
    let forma_en = |s: &mut PhysicsSession, p: f64| {
        s.set_fold_progress(p);
        s.step();
        s.positions().to_vec()
    };
    let referencia = forma_en(&mut s, 0.5);
    assert!(s.begin_refinement(&cp));
    // Mil pasos de refinado: la tabla NO puede haber cambiado todavía.
    for _ in 0..1000 {
        s.step();
    }
    assert!(s.is_refining(), "el refinado debe seguir en marcha");
    let durante = forma_en(&mut s, 0.5);
    assert_eq!(
        referencia, durante,
        "la forma cambió a mitad del refinado: el doble búfer no está aislando nada"
    );
    // Y el progreso avanza, que es lo que se le puede enseñar al usuario.
    let avance = s.refinement_progress().expect("hay refinado");
    assert!(avance > 0.0 && avance < 1.0, "progreso fuera de rango: {avance}");
}

/// GARANTIZA que el recorrido refinado NO se atraviesa a sí mismo.
///
/// La banda se relaja sin la CCD —es una proyección, no un movimiento—, así que
/// la no-penetración se comprueba antes de adoptarla. Esa garantía no se cambia
/// por unos puntos de estirado.
#[test]
fn el_recorrido_refinado_no_se_atraviesa() {
    use engine::collision::{moller_intersect, IntersectResult};
    let cp = cp_de(generators::waterbomb(2, 0.3));
    let mut s = sesion(&cp);
    assert!(s.begin_refinement(&cp));
    refina_del_todo(&mut s);
    for k in 0..=40 {
        s.set_fold_progress(k as f64 / 40.0);
        s.step();
        let pos = s.positions().to_vec();
        let tris = &s.mesh.triangles;
        for a in 0..tris.len() {
            for b in (a + 1)..tris.len() {
                let (ta, tb) = (tris[a], tris[b]);
                if ta.iter().any(|v| tb.contains(v)) {
                    continue;
                }
                let t = |x: [usize; 3]| [pos[x[0]], pos[x[1]], pos[x[2]]];
                assert_ne!(
                    moller_intersect(&t(ta), &t(tb), 1e-12),
                    IntersectResult::Penetrating,
                    "el recorrido refinado se atraviesa en el progreso {:.2}",
                    k as f64 / 40.0
                );
            }
        }
    }
}

/// GARANTIZA que `can_refine` es la misma comprobación que `begin_refinement`
/// pero sin arrancar nada: en un waterbomb deformado dice que sí y no deja un
/// afinado en marcha; con un patrón cuyo ancla no cierra dice que no.
#[test]
fn can_refine_coincide_con_begin_refinement_sin_arrancar() {
    let cp = cp_de(generators::waterbomb(2, 0.3));
    let mut s = sesion(&cp);
    assert!(s.can_refine(&cp), "el waterbomb 2×2 deformado tiene algo que ganar");
    assert!(!s.is_refining(), "preguntar no arranca el afinado");
    assert!(s.begin_refinement(&cp), "y arrancar confirma lo que se preguntó");
    s.release_refinement();
    assert!(!s.is_refining(), "soltar deja la sesión sin afinado");

    let roto = engine::cp::CreasePattern::from_json_str(NON_RIGID).unwrap();
    let s = sesion(&roto);
    assert!(!s.can_refine(&roto), "sin ancla válida, no");
}
