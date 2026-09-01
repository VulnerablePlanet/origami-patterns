//! Tests de `engine::layer_ordering` (Fase 5.6): la ordenación de capas.
//!
//! ESTRATEGIA DE ORÁCULOS — qué hace creíble a este módulo:
//!
//! 1. **La Fase 5.1, que no sabe nada de capas.** Para un CP con UN SOLO vértice
//!    interior, "pliega plano" es exactamente "el vértice pliega plano", y eso lo
//!    decide `flat_fold::vertex_flat_foldable` con la recursión de crimp de Hull:
//!    otro algoritmo, otra teoría, otra fase. `miura_las_16_asignaciones_*` cruza
//!    las DOS respuestas sobre las 16 asignaciones M/V del vértice Miura. Dos
//!    algoritmos sin nada en común que coinciden 16 veces no coinciden por
//!    casualidad.
//! 2. **La Fase 5.5, que produce papel de verdad.** `rabbit_ear_molecule` es la
//!    molécula de Lang: una base uniaxial que se pliega con las manos. Si este
//!    módulo dijera que no pliega, este módulo estaría mal.
//! 3. **La Fase 0, para el plegado isométrico.** `flat_folding_map` cierra el
//!    plegado ⟺ `kawasaki_check` pasa. Son dos maneras independientes de decir
//!    lo mismo (una compone reflexiones, la otra suma ángulos con signo
//!    alternado) y ninguna sabe de la otra.
//! 4. **La aritmética a mano.** La tira 2-1-2 se resuelve ENTERA en el
//!    doc-comment de su test: dos restricciones taco-tortilla, una cadena de
//!    igualdades y una contradicción. Si el módulo y el papel discrepan, uno de
//!    los dos está mal.
//! 5. **El papel de verdad.** El convenio de signo M/V ↔ λ no se puede deducir de
//!    las restricciones (son invariantes bajo `λ → −λ`): se fija doblando papel,
//!    y el test lo escribe con la cuenta entera.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_fold::{local_flat_foldability_check, vertex_flat_foldable};
use engine::kawasaki::kawasaki_check;
use engine::layer_ordering::{
    flat_folding_map, layer_order_check, layer_order_search, FoldingMapError, LayerOrder,
    LayerViolation, Order, SearchOptions, SearchOutcome, MAX_FACES, OVERLAP_RELATIVE_EPSILON,
};
use engine::maekawa::maekawa_check;
use engine::molecule::rabbit_ear_molecule;
use engine::tree::{Tree, TreeEdge};
use nalgebra::Point2;

const TOL: f64 = 1e-9;

/// Los dos epsilon del engine responden preguntas DISTINTAS y no se pueden
/// unificar: este falla en COMPILACIÓN si alguien lo intenta. Misma guardia que
/// `skeleton_test.rs` puso entre `EVENT_RELATIVE_EPSILON` y el de `planar`.
#[test]
fn el_epsilon_de_solape_es_mas_flojo_que_el_de_planar() {
    const { assert!(OVERLAP_RELATIVE_EPSILON > engine::planar::RELATIVE_EPSILON) };
}

// ===========================================================================
// Fixtures
// ===========================================================================

fn v(x: f64, y: f64) -> Vertex {
    Vertex {
        position: Point2::new(x, y),
        is_boundary: true,
    }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease {
        v0,
        v1,
        assignment,
        target_fold_angle: 0.0,
    }
}

fn face(vertices: &[usize]) -> Face {
    Face {
        vertices: vertices.to_vec(),
    }
}

/// Un pliegue único: papel `[0,2] × [0,1]` con una crease vertical en `x = 1`.
///
/// `F0 = [0,1]` (izquierda) y `F1 = [1,2]` (derecha). Al plegar, `F1` se refleja
/// sobre `F0`.
fn single_fold(assignment: CreaseAssignment) -> CreasePattern {
    CreasePattern {
        vertices: vec![v(0.0, 0.0), v(1.0, 0.0), v(2.0, 0.0), v(2.0, 1.0), v(1.0, 1.0), v(0.0, 1.0)],
        creases: vec![
            crease(1, 4, assignment),
            crease(0, 1, CreaseAssignment::Border),
            crease(1, 2, CreaseAssignment::Border),
            crease(2, 3, CreaseAssignment::Border),
            crease(3, 4, CreaseAssignment::Border),
            crease(4, 5, CreaseAssignment::Border),
            crease(5, 0, CreaseAssignment::Border),
        ],
        faces: vec![face(&[0, 1, 4, 5]), face(&[1, 2, 3, 4])],
    }
}

/// La tira 2-1-2: papel `[0,5] × [0,1]` con creases en `x = 2` y `x = 3`.
///
/// `F0 = [0,2]`, `F1 = [2,3]` (la solapa pequeña), `F2 = [3,5]`. NO tiene ningún
/// vértice interior: los ocho vértices están en el borde del papel.
fn strip_212(a: CreaseAssignment, b: CreaseAssignment) -> CreasePattern {
    CreasePattern {
        vertices: vec![
            v(0.0, 0.0),
            v(2.0, 0.0),
            v(3.0, 0.0),
            v(5.0, 0.0),
            v(5.0, 1.0),
            v(3.0, 1.0),
            v(2.0, 1.0),
            v(0.0, 1.0),
        ],
        creases: vec![
            crease(1, 6, a),
            crease(2, 5, b),
            crease(0, 1, CreaseAssignment::Border),
            crease(1, 2, CreaseAssignment::Border),
            crease(2, 3, CreaseAssignment::Border),
            crease(3, 4, CreaseAssignment::Border),
            crease(4, 5, CreaseAssignment::Border),
            crease(5, 6, CreaseAssignment::Border),
            crease(6, 7, CreaseAssignment::Border),
            crease(7, 0, CreaseAssignment::Border),
        ],
        faces: vec![face(&[0, 1, 6, 7]), face(&[1, 2, 5, 6]), face(&[2, 3, 4, 5])],
    }
}

/// La MISMA tira 2-1-2, pero con la cara grande `F0` partida en dos por una
/// crease `Flat` (sin plegar) en `x = 1.5`.
///
/// `F0 = [0, 1.5]`, `F1 = [1.5, 2]`, `F2 = [2, 3]`, `F3 = [3, 5]`. La crease de
/// `x = 1.5` es una línea auxiliar: no es un pliegue. Físicamente el papel es el
/// mismo que el de `strip_212`.
fn strip_212_partida(a: CreaseAssignment, b: CreaseAssignment) -> CreasePattern {
    CreasePattern {
        vertices: vec![
            v(0.0, 0.0),
            v(1.5, 0.0),
            v(2.0, 0.0),
            v(3.0, 0.0),
            v(5.0, 0.0),
            v(5.0, 1.0),
            v(3.0, 1.0),
            v(2.0, 1.0),
            v(1.5, 1.0),
            v(0.0, 1.0),
        ],
        creases: vec![
            crease(1, 8, CreaseAssignment::Flat),
            crease(2, 7, a),
            crease(3, 6, b),
            crease(0, 1, CreaseAssignment::Border),
            crease(1, 2, CreaseAssignment::Border),
            crease(2, 3, CreaseAssignment::Border),
            crease(3, 4, CreaseAssignment::Border),
            crease(4, 5, CreaseAssignment::Border),
            crease(5, 6, CreaseAssignment::Border),
            crease(6, 7, CreaseAssignment::Border),
            crease(7, 8, CreaseAssignment::Border),
            crease(8, 9, CreaseAssignment::Border),
            crease(9, 0, CreaseAssignment::Border),
        ],
        faces: vec![
            face(&[0, 1, 8, 9]),
            face(&[1, 2, 7, 8]),
            face(&[2, 3, 6, 7]),
            face(&[3, 4, 5, 6]),
        ],
    }
}

fn miura() -> CreasePattern {
    let json = include_str!("fixtures/miura_3x3.json");
    CreasePattern::from_json_str(json).expect("fixture Miura válido")
}

/// La molécula rabbit ear del triángulo 3-4-5, con la oreja en el lado `AB`.
/// Mismo fixture que `molecule_test.rs` (allí está la aritmética entera:
/// incentro `(1,1)`, inradio 1, tangentes 1, 3, 2).
fn rabbit_ear_cp() -> CreasePattern {
    let polygon = [
        Point2::new(0.0, 0.0),
        Point2::new(4.0, 0.0),
        Point2::new(0.0, 3.0),
    ];
    let tree = Tree::new(
        4,
        &[
            TreeEdge::new(3, 0, 1.0),
            TreeEdge::new(3, 1, 3.0),
            TreeEdge::new(3, 2, 2.0),
        ],
    )
    .expect("la estrella de tres puntas es un árbol válido");
    rabbit_ear_molecule(&polygon, &tree, &[0, 1, 2], 1.0, 0, TOL).expect("molécula del 3-4-5")
}

// ===========================================================================
// CORAZÓN 1 — el convenio M/V ↔ λ, con la cuenta a mano
// ===========================================================================

/// Fija el convenio de signo contra un plegado que se comprueba con papel de
/// verdad, porque la matemática sola NO lo puede fijar: las cinco familias de
/// restricciones son invariantes bajo `λ → −λ` (girar el modelo entero), así que
/// la satisfacibilidad no distingue un estado de su imagen especular.
///
/// LA CUENTA, entera: papel `[0,2] × [0,1]`, crease en `x = 1`. La cara `F0`
/// (izquierda) no se mueve, luego `u_0 = +1`. La cara `F1` (derecha) se refleja,
/// luego `u_1 = −1`.
///
/// Con papel: sujeta `F0` sobre la mesa, levanta `F1` y túmbala ENCIMA de `F0`.
/// Durante el giro las dos caras suben, el lomo del pliegue queda ABAJO y las dos
/// caras impresas acaban mirándose: eso es un VALLE. Y `F1` (la reflejada) queda
/// ARRIBA, o sea `λ01 = −1` (`F0` debajo).
///
/// ```text
///     λ01 · u_0 = (−1) · (+1) = −1   →   VALLE
///     λ01 · u_0 = (+1) · (+1) = +1   →   MONTAÑA
/// ```
///
/// Y está BIEN DEFINIDO: al intercambiar los papeles de `i` y `j` se niegan LOS
/// DOS factores (`λ10 = −λ01` por antisimetría, `u_1 = −u_0` porque un pliegue
/// refleja) y el producto no se mueve. `λ10 · u_1 = (+1) · (−1) = −1` → valle,
/// la misma respuesta.
#[test]
fn corazon_valle_pone_la_cara_reflejada_encima() {
    let folding = flat_folding_map(&single_fold(CreaseAssignment::Valley)).expect("pliegue único");

    assert_eq!(folding.orientation(0), 1, "F0 no se mueve");
    assert_eq!(folding.orientation(1), -1, "F1 se refleja");
    assert_eq!(folding.overlapping_pairs(), &[(0, 1)]);

    let pinned = folding.pinned_order();
    assert_eq!(
        pinned.get(0, 1),
        Some(Order::Below),
        "valle: la cara reflejada (F1) queda ENCIMA, luego F0 está debajo"
    );
    assert_eq!(folding.pinned_count(), 1);
    assert_eq!(folding.free_count(), 0, "un pliegue único no deja nada que decidir");
}

#[test]
fn corazon_montana_pone_la_cara_reflejada_debajo() {
    let folding =
        flat_folding_map(&single_fold(CreaseAssignment::Mountain)).expect("pliegue único");
    assert_eq!(
        folding.pinned_order().get(0, 1),
        Some(Order::Above),
        "montaña: la cara reflejada (F1) queda DEBAJO, luego F0 está encima"
    );
}

#[test]
fn el_pliegue_unico_pliega_y_su_orden_se_certifica() {
    for assignment in [CreaseAssignment::Mountain, CreaseAssignment::Valley] {
        let cp = single_fold(assignment);
        let folding = flat_folding_map(&cp).expect("pliegue único");
        let SearchOutcome::Found(order) = layer_order_search(&folding, SearchOptions::default())
            .expect("presupuesto de sobra")
        else {
            panic!("un pliegue único pliega plano, {assignment:?}");
        };
        assert_eq!(order.len(), 1);
        assert!(layer_order_check(&folding, &order).is_ok());
    }
}

// ===========================================================================
// CORAZÓN 2 — la tira 2-1-2: local ≠ global, en la instancia más pequeña
// ===========================================================================

/// EL TEST QUE JUSTIFICA QUE ESTA FASE EXISTA. Un CP que pasa TODOS los checks
/// locales del engine y NO pliega plano.
///
/// La tira `2-1-2` (papel `[0,5] × [0,1]`, creases en `x = 2` y `x = 3`) no tiene
/// NINGÚN vértice interior: sus ocho vértices están en el borde. Luego
/// `kawasaki_check`, `maekawa_check` y `local_flat_foldability_check` pasan
/// VACUAMENTE — no por suerte, sino porque no tienen nada que mirar. Y aun así
/// una de las cuatro asignaciones M/V no pliega. Ninguna condición local puede
/// verlo: es exactamente el hueco que Bern y Hayes hicieron famoso y por el que
/// `flat_fold::local_flat_foldability_check` lleva `local` en el nombre.
///
/// LA CUENTA, entera y a mano. El plegado manda `F0 = [0,2] → [0,2]`,
/// `F1 = [2,3] → [1,2]` (reflejada en `x = 2`) y `F2 = [3,5] → [1,3]` (reflejada
/// en `x = 2` y luego en `x = 3`). Las tres se solapan dos a dos en `[1,2]`. Las
/// imágenes de las creases: `e01 → x = 2` y `e12 → x = 1`. Y entonces:
///
/// ```text
///   e01 (x=2) atraviesa el INTERIOR de F2 = [1,3]  → taco-tortilla: λ02 = λ12
///   e12 (x=1) atraviesa el INTERIOR de F0 = [0,2]  → taco-tortilla: λ01 = λ02
/// ```
///
/// Encadenando: `λ01 = λ02 = λ12`. Las dos puntas de esa cadena las FIJA la
/// asignación M/V, con `u_0 = +1`, `u_1 = −1`, `u_2 = +1`:
///
/// ```text
///   e01:  λ01 · u_0 = λ01 · (+1) = s01     →  λ01 = s01
///   e12:  λ12 · u_1 = λ12 · (−1) = s12     →  λ12 = −s12
/// ```
///
/// (`s = +1` montaña, `−1` valle.) La cadena exige `λ01 = λ12`, o sea
/// `s01 = −s12`: **las dos creases tienen que llevar asignación DISTINTA**.
/// M,V y V,M pliegan; M,M y V,V no.
///
/// Y con papel en la mano: montaña en `x = 2` mete la solapa `F1` DEBAJO de `F0`;
/// montaña en `x = 3` obliga a `F2` a salir de `F1` hacia ARRIBA, o sea a colarse
/// entre `F1` y `F0` — pero `F0` y `F1` son la MISMA hoja de papel unida en
/// `x = 2`, y `F2` llega hasta `x = 3`, más allá de esa unión. Tendría que
/// atravesarla. Por eso M,M no existe.
#[test]
fn corazon_tira_212_las_dos_creases_tienen_que_ser_distintas() {
    use CreaseAssignment::{Mountain, Valley};
    let casos = [
        (Mountain, Valley, true),
        (Valley, Mountain, true),
        (Mountain, Mountain, false),
        (Valley, Valley, false),
    ];
    for (a, b, debe_plegar) in casos {
        let cp = strip_212(a, b);

        // Los checks LOCALES del engine no ven nada: no hay vértices interiores.
        assert_eq!(cp.interior_vertices().count(), 0);
        assert!(kawasaki_check(&cp, TOL).is_ok());
        assert!(maekawa_check(&cp).is_ok());
        assert!(local_flat_foldability_check(&cp, TOL).is_ok());

        let folding = flat_folding_map(&cp).expect("tira 2-1-2");
        assert_eq!(folding.overlapping_pairs(), &[(0, 1), (0, 2), (1, 2)]);
        assert_eq!(folding.pinned_count(), 2, "las dos creases fijan λ01 y λ12");
        assert_eq!(folding.free_count(), 1, "solo λ02 queda libre");

        let outcome =
            layer_order_search(&folding, SearchOptions::default()).expect("presupuesto de sobra");
        match (outcome, debe_plegar) {
            (SearchOutcome::Found(order), true) => {
                assert!(
                    layer_order_check(&folding, &order).is_ok(),
                    "lo que la búsqueda devuelve lo certifica el verificador"
                );
                // La cadena λ01 = λ02 = λ12, comprobada sobre el resultado.
                assert_eq!(order.get(0, 1), order.get(0, 2));
                assert_eq!(order.get(0, 2), order.get(1, 2));
            }
            (SearchOutcome::NoValidOrder, false) => {}
            (o, esperado) => panic!("{a:?},{b:?}: esperaba plegar={esperado}, salió {o:?}"),
        }
    }
}

/// Las dos restricciones taco-tortilla de la tira están ahí, y son las que dice
/// la cuenta: ninguna otra familia aplica (las dos imágenes de crease caen en
/// `x = 2` y `x = 1`, no son colineales, así que no hay taco-taco).
#[test]
fn la_tira_212_genera_exactamente_las_restricciones_de_la_cuenta() {
    let cp = strip_212(CreaseAssignment::Mountain, CreaseAssignment::Valley);
    let folding = flat_folding_map(&cp).expect("tira 2-1-2");
    assert_eq!(folding.folded_crease_count(), 2);
    assert_eq!(folding.unfolded_crease_count(), 0);
    // 1 transitividad (el único triple) + 2 taco-tortilla.
    assert_eq!(folding.constraint_count(), 3);
}

/// Un orden que viola taco-tortilla se RECHAZA, y el verificador dice cuál y
/// dónde. Construido a mano: `F2` metida entre `F0` y `F1`, que es justo lo que
/// la condición prohíbe.
#[test]
fn corazon_el_verificador_caza_el_taco_tortilla_a_mano() {
    let cp = strip_212(CreaseAssignment::Mountain, CreaseAssignment::Valley);
    let folding = flat_folding_map(&cp).expect("tira 2-1-2");

    // F0 encima de F1 (montaña en x=2, la cuenta de arriba), y F2 EN MEDIO:
    // encima de F1 pero debajo de F0. Atraviesa el lomo del taco e01.
    let mut order = LayerOrder::new();
    order.set(0, 1, Order::Above);
    order.set(0, 2, Order::Above);
    order.set(1, 2, Order::Below);

    let violations = layer_order_check(&folding, &order).expect_err("F2 atraviesa el taco e01");
    assert!(
        violations.iter().any(|x| matches!(
            x,
            LayerViolation::TacoTortilla { i: 0, j: 1, k: 2, .. }
        )),
        "esperaba taco-tortilla (i=0, j=1, k=2), salió {violations:?}"
    );
}

/// El dominio del orden es EXACTAMENTE los pares que se solapan: ni uno menos
/// (no se puede dejar sin decidir un par que se pisa) ni uno más (ordenar dos
/// caras que no se tocan no es el objeto que el Teorema 1 caracteriza).
#[test]
fn el_verificador_exige_el_dominio_exacto() {
    let cp = strip_212(CreaseAssignment::Mountain, CreaseAssignment::Valley);
    let folding = flat_folding_map(&cp).expect("tira 2-1-2");

    let vacio = LayerOrder::new();
    let violations = layer_order_check(&folding, &vacio).expect_err("faltan los tres pares");
    assert_eq!(violations.len(), 3);
    assert!(violations
        .iter()
        .all(|x| matches!(x, LayerViolation::MissingOrder { .. })));

    let SearchOutcome::Found(mut order) =
        layer_order_search(&folding, SearchOptions::default()).unwrap()
    else {
        panic!("M,V pliega");
    };
    order.set(0, 7, Order::Above);
    let violations = layer_order_check(&folding, &order).expect_err("la cara 7 no existe");
    assert!(violations
        .iter()
        .any(|x| matches!(x, LayerViolation::SpuriousOrder { a: 0, b: 7 })));
}

// ===========================================================================
// CORAZÓN 3 — tortilla-tortilla: dibujar una raya no cambia cómo pliega
// ===========================================================================

/// EL ORÁCULO DE LA FAMILIA TORTILLA-TORTILLA, y es un teorema sobre el papel:
/// **dibujar una línea que NO se pliega no puede cambiar si el patrón pliega.**
/// Una crease `Flat` es una raya, no un pliegue.
///
/// Se parte la cara grande de la tira 2-1-2 en dos con una crease `Flat` en
/// `x = 1.5`. El papel es EL MISMO, así que la respuesta tiene que ser la misma
/// que la de `corazon_tira_212_las_dos_creases_tienen_que_ser_distintas`: M,V y
/// V,M pliegan; M,M y V,V no.
///
/// Y esto es EXACTAMENTE lo que la condición tortilla-tortilla existe para
/// garantizar. Sin ella, `F0` y `F1` (que son la MISMA hoja continua, unidas por
/// la raya) podrían separarse y dejar que `F2` o `F3` se colara entre medias, y
/// M,M "plegaría": una respuesta distinta para el mismo papel solo porque hemos
/// dibujado una raya. Cazado: quitar la comprobación tortilla-tortilla hace que
/// este test falle y el de la tira sin partir no.
///
/// LA CUENTA, a mano. `u_0 = u_1 = +1` (la raya no refleja), `u_2 = −1`,
/// `u_3 = +1`. Imágenes: `F0 = [0,1.5]`, `F1 = [1.5,2]`, `F2 = [1,2]`,
/// `F3 = [1,3]`; raya en `x = 1.5`, `e12 → x = 2`, `e23 → x = 1`.
///
/// ```text
///   raya (x=1.5) la cruzan F2 y F3   → tortilla-tortilla: λ02 = λ12,  λ03 = λ13
///   e12  (x=2)   la cruza  F3        → taco-tortilla:     λ13 = λ23
///   e23  (x=1)   la cruza  F0        → taco-tortilla:     λ02 = λ03
/// ```
///
/// Encadenando: `λ12 = λ02 = λ03 = λ13 = λ23`, luego `λ12 = λ23`. Con
/// `λ12 = s12` y `λ23 = −s23`, hace falta `s12 = −s23`: asignaciones DISTINTAS.
/// La misma conclusión que la tira sin partir, como debe ser.
#[test]
fn corazon_una_raya_sin_plegar_no_cambia_si_pliega() {
    use CreaseAssignment::{Mountain, Valley};
    for (a, b, debe_plegar) in [
        (Mountain, Valley, true),
        (Valley, Mountain, true),
        (Mountain, Mountain, false),
        (Valley, Valley, false),
    ] {
        let cp = strip_212_partida(a, b);
        assert_eq!(cp.interior_vertices().count(), 0);
        assert!(local_flat_foldability_check(&cp, TOL).is_ok());

        let folding = flat_folding_map(&cp).expect("tira partida");
        assert_eq!(folding.unfolded_crease_count(), 1, "la raya es una tortilla");
        assert_eq!(folding.folded_crease_count(), 2);
        assert!(
            !folding.overlapping_pairs().contains(&(0, 1)),
            "las dos mitades de la raya NO se solapan: están una al lado de la otra"
        );

        let plegó = matches!(
            layer_order_search(&folding, SearchOptions::default()).expect("presupuesto de sobra"),
            SearchOutcome::Found(_)
        );
        assert_eq!(
            plegó, debe_plegar,
            "{a:?},{b:?}: partir la cara con una raya no cambia el papel"
        );
    }
}

// ===========================================================================
// CORAZÓN 4 — la Fase 5.1 como oráculo: las 16 asignaciones del Miura
// ===========================================================================

/// EL ORÁCULO FUERTE. Para un CP con UN SOLO vértice interior, "el patrón pliega
/// plano" y "el vértice pliega plano" son la MISMA pregunta: no hay más vértices
/// cuyas capas puedan estorbarse, que es justo lo que hace NP-duro el caso
/// general. Así que la respuesta de este módulo tiene que coincidir con la de
/// `flat_fold::vertex_flat_foldable` en las 16 asignaciones M/V del vértice
/// Miura.
///
/// Y son dos algoritmos que no comparten NADA: `flat_fold` decide con la
/// recursión de crimp de Hull sobre ángulos sectoriales; `layer_ordering` decide
/// buscando un orden de capas que satisfaga las cinco familias de restricciones
/// de Akitaya, Demaine y Ku sobre la geometría plegada. Ni una línea en común.
/// Coincidir 16 veces por casualidad no pasa.
///
/// El fixture es el Miura `[β, β, π−β, π−β]`, el vértice canónico del proyecto, y
/// la Fase 5.1 ya dejó dicho cuántas de sus 16 asignaciones pliegan: SEIS (no
/// cuatro — fue una expectativa tumbada por sus tests). Este test lo vuelve a
/// medir desde el otro lado.
#[test]
fn corazon_miura_las_16_asignaciones_coinciden_con_flat_fold() {
    let base = miura();
    let folds: Vec<usize> = (0..base.creases.len())
        .filter(|&i| base.creases[i].assignment.is_fold())
        .collect();
    assert_eq!(folds.len(), 4, "el Miura tiene grado 4");

    let mut plegables = 0;
    for mask in 0u32..16 {
        let mut cp = base.clone();
        for (bit, &c) in folds.iter().enumerate() {
            cp.creases[c].assignment = if mask & (1 << bit) != 0 {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            };
        }

        // Oráculo: la Fase 5.1, que no sabe nada de capas.
        let local = vertex_flat_foldable(&cp, 4, TOL).is_ok();

        let folding = flat_folding_map(&cp).expect("el Miura cumple Kawasaki con cualquier M/V");
        let global = matches!(
            layer_order_search(&folding, SearchOptions::default()).expect("presupuesto de sobra"),
            SearchOutcome::Found(_)
        );

        assert_eq!(
            local, global,
            "mask {mask:04b}: flat_fold dice {local}, layer_ordering dice {global}"
        );
        if global {
            plegables += 1;
        }
    }
    assert_eq!(
        plegables, 6,
        "el vértice Miura tiene 6 asignaciones plano-plegables (hallazgo de la Fase 5.1)"
    );
}

/// El Miura de verdad (el del fixture, con su M/V real) pliega, y su orden se
/// certifica con el verificador.
#[test]
fn el_miura_pliega_y_su_orden_se_certifica() {
    let cp = miura();
    let folding = flat_folding_map(&cp).expect("Miura");
    assert_eq!(folding.face_count(), 4);
    let SearchOutcome::Found(order) =
        layer_order_search(&folding, SearchOptions::default()).expect("presupuesto de sobra")
    else {
        panic!("el Miura pliega plano: es EL patrón plano-plegable del proyecto");
    };
    assert!(layer_order_check(&folding, &order).is_ok());
}

// ===========================================================================
// CORAZÓN 4 — la Fase 5.5 como oráculo: la molécula pliega
// ===========================================================================

/// La rabbit ear de Lang es una base uniaxial: se pliega CON LAS MANOS. Si este
/// módulo dijera que no tiene orden de capas, este módulo estaría mal. Es un
/// oráculo de otra fase y, detrás de ella, de la literatura (Lang, SoCG '96, §5.1).
#[test]
fn corazon_la_molecula_de_la_fase_55_pliega_plano() {
    let cp = rabbit_ear_cp();
    // La 5.5 ya certificó que sus vértices pliegan plano; aquí se pregunta por el
    // PATRÓN, que es estrictamente más.
    assert!(local_flat_foldability_check(&cp, TOL).is_ok());

    let folding = flat_folding_map(&cp).expect("la molécula cumple Kawasaki en su incentro");
    let SearchOutcome::Found(order) =
        layer_order_search(&folding, SearchOptions::default()).expect("presupuesto de sobra")
    else {
        panic!("la rabbit ear se pliega con las manos: tiene orden de capas");
    };
    assert!(layer_order_check(&folding, &order).is_ok());
}

// ===========================================================================
// CORAZÓN 5 — la Fase 0 como oráculo: el plegado cierra ⟺ Kawasaki
// ===========================================================================

/// `flat_folding_map` compone reflexiones a lo largo de un árbol BFS y comprueba
/// que al volver a una cara ya colocada el resultado COINCIDE. `kawasaki_check`
/// suma ángulos con signo alternado. No se parecen en nada, y dicen lo mismo: un
/// plegado plano isométrico existe ⟺ se cumple Kawasaki en cada vértice interior.
///
/// Se mueve el vértice interior del Miura fuera de su sitio (a `(1.3, 1.2)`, que
/// rompe Kawasaki sin romper nada estructural) y se comprueba que las DOS
/// funciones cambian de opinión a la vez.
#[test]
fn corazon_el_cierre_del_plegado_es_kawasaki() {
    let bueno = miura();
    assert!(kawasaki_check(&bueno, TOL).is_ok());
    assert!(flat_folding_map(&bueno).is_ok());

    let mut malo = miura();
    malo.vertices[4].position = Point2::new(1.3, 1.2);
    assert!(
        kawasaki_check(&malo, TOL).is_err(),
        "mover el vértice interior rompe Kawasaki"
    );
    let err = flat_folding_map(&malo).expect_err("y por tanto el plegado no cierra");
    assert!(
        matches!(err, FoldingMapError::InconsistentFoldingMap { .. }),
        "el error nombra la causa REAL (Kawasaki), no las capas: {err:?}"
    );
}

// ===========================================================================
// La simetría especular: un teorema, no una propiedad del código
// ===========================================================================

/// Girar el modelo plegado entero (`λ → −λ`) es una simetría FÍSICA: el estado
/// especular de un estado válido es válido, y su asignación M/V es la contraria.
/// Luego voltear todas las M/V de un CP no puede cambiar si pliega o no.
///
/// Es un teorema sobre el papel, no sobre este código, y por eso sirve de test.
#[test]
fn voltear_todas_las_mv_no_cambia_si_pliega() {
    let base = miura();
    let folds: Vec<usize> = (0..base.creases.len())
        .filter(|&i| base.creases[i].assignment.is_fold())
        .collect();

    for mask in 0u32..16 {
        let mut cp = base.clone();
        let mut espejo = base.clone();
        for (bit, &c) in folds.iter().enumerate() {
            let m = mask & (1 << bit) != 0;
            cp.creases[c].assignment = if m {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            };
            espejo.creases[c].assignment = if m {
                CreaseAssignment::Valley
            } else {
                CreaseAssignment::Mountain
            };
        }
        let a = matches!(
            layer_order_search(&flat_folding_map(&cp).unwrap(), SearchOptions::default()).unwrap(),
            SearchOutcome::Found(_)
        );
        let b = matches!(
            layer_order_search(&flat_folding_map(&espejo).unwrap(), SearchOptions::default())
                .unwrap(),
            SearchOutcome::Found(_)
        );
        assert_eq!(a, b, "mask {mask:04b}: el espejo tiene que responder igual");
    }
}

/// Y el orden del espejo es EXACTAMENTE el orden volteado: no solo "también
/// pliega", sino que pliega del otro lado.
#[test]
fn el_orden_del_espejo_es_el_orden_volteado() {
    let cp = strip_212(CreaseAssignment::Mountain, CreaseAssignment::Valley);
    let espejo = strip_212(CreaseAssignment::Valley, CreaseAssignment::Mountain);

    let fa = flat_folding_map(&cp).unwrap();
    let fb = flat_folding_map(&espejo).unwrap();
    let (SearchOutcome::Found(oa), SearchOutcome::Found(ob)) = (
        layer_order_search(&fa, SearchOptions::default()).unwrap(),
        layer_order_search(&fb, SearchOptions::default()).unwrap(),
    ) else {
        panic!("las dos pliegan");
    };
    for (i, j, o) in oa.pairs() {
        assert_eq!(
            ob.get(i, j),
            Some(o.flipped()),
            "el par ({i},{j}) tiene que salir volteado"
        );
    }
}

// ===========================================================================
// Determinismo — con to_bits(), no con tolerancia
// ===========================================================================

/// Una garantía de determinismo comprobada con tolerancia no es una garantía, es
/// un parecido. Se compara `to_bits()`.
///
/// LÍMITE DECLARADO (y testeado en lo que SÍ cubre): la garantía es "mismo CP →
/// mismos bits", no "mismo CP salvo reetiquetado de caras → mismos bits". La
/// transformación de cada cara es el producto de las reflexiones del camino del
/// árbol BFS, y el árbol lo fija la numeración de las caras. Mismo límite honesto
/// que `packing`.
#[test]
fn el_plegado_es_bit_a_bit_determinista() {
    let cp = miura();
    let a = flat_folding_map(&cp).unwrap();
    let b = flat_folding_map(&cp).unwrap();
    for f in 0..a.face_count() {
        let (pa, pb) = (a.folded_polygon(f), b.folded_polygon(f));
        assert_eq!(pa.len(), pb.len());
        for (u, w) in pa.iter().zip(pb.iter()) {
            assert_eq!(u.x.to_bits(), w.x.to_bits(), "cara {f}: x");
            assert_eq!(u.y.to_bits(), w.y.to_bits(), "cara {f}: y");
        }
    }
    assert_eq!(a.overlapping_pairs(), b.overlapping_pairs());
    assert_eq!(a.constraint_count(), b.constraint_count());
    assert_eq!(a.epsilon().to_bits(), b.epsilon().to_bits());
}

#[test]
fn la_busqueda_es_determinista() {
    let cp = miura();
    let folding = flat_folding_map(&cp).unwrap();
    let a = layer_order_search(&folding, SearchOptions::default()).unwrap();
    let b = layer_order_search(&folding, SearchOptions::default()).unwrap();
    assert_eq!(a, b, "sin aleatoriedad no hay nada que congelar: DFS puro");
}

// ===========================================================================
// Los límites, declarados en el tipo
// ===========================================================================

/// Sin tope, un CP grande no da error: se CUELGA. Y colgarse no es "nunca
/// panic". Doctrina de `flat_fold::DegreeTooLarge` y `packing::MAX_LEAVES`.
#[test]
fn demasiadas_caras_da_error_no_se_cuelga() {
    let mut cp = single_fold(CreaseAssignment::Valley);
    let plantilla = cp.faces[0].clone();
    while cp.faces.len() <= MAX_FACES {
        cp.faces.push(plantilla.clone());
    }
    let err = flat_folding_map(&cp).expect_err("por encima del tope");
    assert!(matches!(
        err,
        FoldingMapError::TooManyFaces {
            max: MAX_FACES,
            ..
        }
    ));
}

/// El presupuesto agotado es `Err`, y `Err` NO es "no existe". Con presupuesto 0
/// no se visita ni un nodo, así que ni siquiera de un CP que SÍ pliega se puede
/// decir nada.
#[test]
fn el_presupuesto_agotado_no_es_un_no() {
    let cp = miura();
    let folding = flat_folding_map(&cp).unwrap();
    assert!(folding.free_count() > 0, "si no, no hay nada que buscar");
    let err = layer_order_search(&folding, SearchOptions { node_budget: 0 })
        .expect_err("presupuesto 0 no decide nada");
    assert!(matches!(
        err,
        engine::layer_ordering::SearchLimit::NodeBudgetExhausted { budget: 0, .. }
    ));
    // Y con presupuesto de verdad, la MISMA instancia sí se decide. El `Err` era
    // del presupuesto, no del papel.
    assert!(matches!(
        layer_order_search(&folding, SearchOptions::default()).unwrap(),
        SearchOutcome::Found(_)
    ));
}

/// La convexidad de las caras es la HIPÓTESIS del Teorema 1 de Akitaya, Demaine
/// y Ku, no una comodidad de implementación: sin ella la definición facewise ya
/// no es equivalente a la pointwise y un `Ok` no certificaría nada. Se rechaza
/// nombrando la cara, en vez de dar un veredicto que el teorema no respalda.
#[test]
fn una_cara_no_convexa_se_rechaza_por_nombre() {
    let mut cp = single_fold(CreaseAssignment::Valley);
    // Hunde el vértice (0,1) hacia dentro: la cara 0 pasa a ser una flecha.
    cp.vertices[5].position = Point2::new(0.6, 0.5);
    let err = flat_folding_map(&cp).expect_err("cara no convexa");
    assert!(
        matches!(err, FoldingMapError::NonConvexFace { face: 0 }),
        "{err:?}"
    );
}

#[test]
fn un_cp_sin_caras_da_error() {
    let cp = CreasePattern {
        vertices: vec![],
        creases: vec![],
        faces: vec![],
    };
    assert!(matches!(
        flat_folding_map(&cp).expect_err("sin caras"),
        FoldingMapError::NoFaces
    ));
}

/// Nunca panic con geometría basura: `NaN` sale por el `Result`, no por un
/// `unwrap`. Y NaN no se compara con `assert_eq!` (`NaN != NaN`): se comprueba la
/// VARIANTE.
#[test]
fn geometria_no_finita_sale_por_el_result() {
    let mut cp = single_fold(CreaseAssignment::Valley);
    cp.vertices[0].position = Point2::new(f64::NAN, 0.0);
    let err = flat_folding_map(&cp).expect_err("NaN");
    assert!(
        matches!(err, FoldingMapError::DegenerateGeometry { face: 0 }),
        "{err:?}"
    );
}
