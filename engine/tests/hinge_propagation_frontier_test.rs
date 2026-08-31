//! La FRONTERA de la propagación por conjunto de nivel, medida y fijada.
//!
//! No son tests de una función: son tests de dónde está exactamente el límite
//! de la construcción, para que el siguiente paso no tenga que redescubrirlo y
//! para que un cambio que lo mueva se note al instante.

use engine::design::{active_polygons, tighten_free_leaves, with_boundary_stubs, with_corner_stubs};
use engine::molecule::{universal_molecule_propagated, MoleculeError};
use engine::packing::{packing_search, SearchOptions, SquarePaper};
use engine::tree::{Tree, TreeEdge};

const PAPER: f64 = 2.0;
const TOL: f64 = 1e-6;

fn estrella(n: usize, largo: f64) -> Tree {
    Tree::new(
        n + 1,
        &(0..n).map(|i| TreeEdge::new(n, i, largo)).collect::<Vec<_>>(),
    )
    .unwrap()
}

/// Un árbol con espina: dos nodos internos en fila y hojas colgando de cada uno.
fn bicho() -> Tree {
    Tree::new(
        9,
        &[
            TreeEdge::new(0, 1, 0.6),
            TreeEdge::new(1, 2, 0.6),
            TreeEdge::new(0, 3, 0.35),
            TreeEdge::new(2, 4, 0.5),
            TreeEdge::new(1, 5, 0.4),
            TreeEdge::new(1, 6, 0.4),
            TreeEdge::new(2, 7, 0.4),
            TreeEdge::new(2, 8, 0.4),
        ],
    )
    .unwrap()
}

/// Corre el pipeline hasta los polígonos activos y devuelve el resultado de
/// propagar cada uno.
fn propagar(tree: &Tree) -> Vec<Result<(), MoleculeError>> {
    let paper = SquarePaper::new(PAPER).unwrap();
    let pack = packing_search(tree, &paper, &SearchOptions::default()).unwrap();
    let (escala, crudo) = (pack.best_found_scale(), pack.positions().to_vec());
    let asentado = tighten_free_leaves(tree, &crudo, escala, PAPER, TOL);
    let (t1, p1) = with_corner_stubs(tree, &asentado, escala, PAPER, TOL).unwrap();
    let (ext, pos) = with_boundary_stubs(&t1, &p1, escala, PAPER, TOL).unwrap();
    active_polygons(&ext, &pos, escala, PAPER, TOL)
        .unwrap()
        .iter()
        .map(|poly| {
            universal_molecule_propagated(&poly.corners, &ext, &poly.nodes, escala, TOL).map(|_| ())
        })
        .collect()
}

/// La pseudohinge de Lang & Demaine (p. 196) cierra una clase entera de fallo.
///
/// Un nodo interior al que no llega NINGUNA bisagra se queda con sus crestas
/// solas, y si son impares no hay asignación montaña/valle que lo salve. La
/// pseudohinge le baja una crease a la frontera y la paridad se arregla.
///
/// El test no mide «cuántas moléculas salen» —ese número no se movió— sino que
/// en el bicho no queda ya NINGÚN vértice de grado impar. Sin la pseudohinge
/// fallaba por uno de grado 3 en (0.410517, 1.789681), que es exactamente un
/// nodo interior sin bisagra.
#[test]
fn pseudohinges_cierran_la_clase_de_grado_impar() {
    for (i, r) in propagar(&bicho()).iter().enumerate() {
        if let Err(MoleculeError::PropagationLeftBadVertex { degree, x, y, .. }) = r {
            assert_eq!(
                degree % 2,
                0,
                "bicho p{i}: el vértice ({x}, {y}) quedó con grado IMPAR {degree}.                  La pseudohinge existe justamente para que eso no pase: si un nodo                  interior se queda sin bisagra, se le baja una crease a la frontera."
            );
        }
    }
}

/// Y lo que la pseudohinge NO cubre, dicho con nombre en vez de callado.
///
/// La estrella de 6 conserva un vértice de grado 7. Es impar, pero NO es la
/// clase de arriba: a ese nodo sí le llegan bisagras, así que la pseudohinge lo
/// salta a propósito. Un nodo con bisagras y grado impar significa que falta
/// una bisagra DE VERDAD, y bajarle una pseudohinge sería taparlo, no
/// arreglarlo: la pseudohinge no mapea a ningún nodo de ramificación.
///
/// Cuando la propagación por profundidad esté bien (ver el test siguiente),
/// este vértice debería desaparecer solo. Si desaparece antes, hay que venir a
/// entender por qué.
#[test]
fn el_grado_impar_que_queda_es_de_otra_clase_y_esta_localizado() {
    let impares: Vec<_> = propagar(&estrella(6, 0.5))
        .into_iter()
        .filter_map(|r| match r {
            Err(MoleculeError::PropagationLeftBadVertex { degree, x, y, .. })
                if degree % 2 == 1 =>
            {
                Some((degree, x, y))
            }
            _ => None,
        })
        .collect();

    assert_eq!(
        impares.len(),
        1,
        "la estrella de 6 tenía UN vértice de grado impar y ahora tiene {}: {impares:?}.          Si bajó a cero la propagación mejoró y este test sobra; si subió, se rompió algo",
        impares.len()
    );
    assert_eq!(impares[0].0, 7, "el grado del vértice que queda cambió: {impares:?}");
}

/// LA FRONTERA, y su causa exacta.
///
/// Los sectores de la forma `a, 180−a, a, 180−a` en un vértice de grado 4 son
/// DOS RECTAS cruzándose. Y una bisagra recta cruzando una cresta recta es el
/// caso que ya está demostrado imposible: la suma alterna vale `4a − 360`, nula
/// solo si a = 90°. Es decir, la bisagra ATRAVESÓ la cresta sin reflejarse.
///
/// Por qué no se reflejó, medido: el conjunto de nivel solo ve las crestas
/// cuyos DOS extremos tienen profundidad conocida, y `depth_at` devuelve un
/// `NodeId`. Los puntos de quiebre que el barrido genera al fusionar el frente
/// tienen profundidad EN MEDIO de una arista del árbol, no sobre un nodo, así
/// que devuelven `None` y su cresta se descarta entera. En el bicho eso deja
/// 2 crestas visibles de 9: el 78% de los cruces son invisibles, y sin cruces
/// el camino se tiende recto.
///
/// El arreglo NO es un parche en el cálculo del cruce: es que el TIPO de la
/// profundidad está mal. Una profundidad es un punto del árbol métrico —una
/// arista y una fracción—, no un nodo.
#[test]
fn lo_que_queda_es_una_bisagra_recta_cruzando_una_cresta_recta() {
    let fallos: Vec<_> = propagar(&bicho())
        .into_iter()
        .filter_map(|r| match r {
            Err(MoleculeError::PropagationLeftBadVertex { sectors, .. }) if sectors.len() == 4 => {
                Some(sectors)
            }
            _ => None,
        })
        .collect();

    assert!(
        !fallos.is_empty(),
        "el bicho ya no falla por un vértice de grado 4: si la propagación mejoró, \
         este test sobra y hay que retirarlo con la medición nueva delante"
    );

    for sectores in fallos {
        let (a, b, c, d) = (sectores[0], sectores[1], sectores[2], sectores[3]);
        assert!(
            (a - c).abs() < 1e-6 && (b - d).abs() < 1e-6 && (a + b - 180.0).abs() < 1e-6,
            "sectores {sectores:?}: se esperaban DOS RECTAS cruzándose (a, 180−a, a, 180−a). \
             Si ya no lo son, el fallo cambió de naturaleza y el diagnóstico de \
             `depth_at` como cuello de botella hay que rehacerlo"
        );
        assert!(
            (a - 90.0).abs() > 1.0,
            "un cruce a 90° SÍ cumple Kawasaki: este vértice no debería estar fallando"
        );
    }
}
