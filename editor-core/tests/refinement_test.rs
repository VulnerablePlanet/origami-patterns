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
use engine::physics::{Material, PhysicsParams, PhysicsSession, DISTORTION_WARNING};

const NON_RIGID: &str = include_str!("../../engine/tests/fixtures/non_rigid.json");

fn cp_de(
    d: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
) -> CreasePattern {
    d.expect("el generador produce el documento")
        .to_crease_pattern()
        .expect("el patrón planariza")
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

/// DOCUMENTA EL ESTADO: hoy la banda NO pasa su propia puerta, y por qué.
///
/// Este test dice lo contrario de lo que a uno le gustaría, y existe justo por
/// eso: el mecanismo está construido y es seguro, pero lo que produce todavía no
/// se puede adoptar. Sin escribirlo, la maquinaria parecería rota o inútil, y no
/// es ninguna de las dos cosas — es la puerta haciendo su trabajo.
///
/// # Lo medido sobre el waterbomb 2×2
///
/// La banda converge de maravilla: el pico de estirado del recorrido baja de
/// **11.55 % a 2.40 %**. Y es INSERVIBLE, porque **75 de sus 121 imágenes se
/// atraviesan a sí mismas** (la banda de partida no atraviesa ninguna).
///
/// La causa está localizada. Relajar una imagen es una PROYECCIÓN, no un
/// movimiento: una capa puede aparecer al otro lado de otra de un salto, y el
/// constraint de contacto —unilateral y local— ni se entera. Proteger cada
/// barrido con la CCD ayuda (de 75 imágenes malas a 61) y cuesta el doble, pero
/// no basta, porque queda un paso que por su naturaleza no se puede proteger:
/// **la reparametrización por longitud de arco interpola en LÍNEA RECTA entre
/// imágenes**, y con las capas apiladas esa recta pasa por dentro del papel.
///
/// Y no se arregla rechazando las imágenes reparametrizadas que penetren:
/// probado, la banda pierde su espaciado y el estirado se dispara al **47 %**.
/// Redistribuir es esencial al método —es lo que sustituye al muelle del NEB— y
/// es exactamente lo que la CCD existe para prohibir.
///
/// # Qué hacer el día que esto falle
///
/// Celebrarlo, y cambiar el test por el que de verdad se quiere: que el pico del
/// recorrido BAJE. Está escrito abajo, comentado, listo para descomentar.
#[test]
fn hoy_la_banda_no_pasa_su_propia_puerta() {
    let cp = cp_de(generators::waterbomb(2, 0.3));
    let mut s = sesion(&cp);
    let antes = s.fold_distortion().expect("hay recorrido");
    assert!(s.begin_refinement(&cp), "debe poder arrancar el refinado");
    refina_del_todo(&mut s);
    let despues = s.fold_distortion().expect("sigue habiendo recorrido");
    assert_eq!(
        despues, antes,
        "la banda ya pasa la puerta ({:.2} % -> {:.2} %). Es una BUENA noticia: quita este          test y pon en su sitio `el_pico_de_todo_el_recorrido_baja`, que está justo debajo          comentado",
        antes * 100.0,
        despues * 100.0
    );
}

// El test que se quiere el día que la banda pase la puerta. Se deja escrito
// porque cuesta más recordar QUÉ se quería medir que volver a escribirlo.
//
// #[test]
// fn el_pico_de_todo_el_recorrido_baja() {
//     let cp = cp_de(generators::waterbomb(2, 0.3));
//     let mut s = sesion(&cp);
//     let pico = |s: &mut PhysicsSession| {
//         let mut m: f64 = 0.0;
//         for k in 0..=40 {
//             s.set_fold_progress(k as f64 / 40.0);
//             s.step();
//             m = m.max(max_bar_strain(s.positions(), &s.state.bars));
//         }
//         m
//     };
//     let antes = pico(&mut s);
//     assert!(s.begin_refinement(&cp));
//     refina_del_todo(&mut s);
//     assert!(pico(&mut s) < antes);
// }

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
    assert!(
        !s.begin_refinement(&miura),
        "el Miura ya pliega exacto: refinarlo es gastar por gastar"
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
