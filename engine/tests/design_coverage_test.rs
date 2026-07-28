//! COBERTURA REAL del camino de diseño (`engine::design`), medida y fijada.
//!
//! # Por qué existe este archivo
//!
//! El camino `árbol → empaquetado → polígonos activos → molécula` se anunció
//! como funcional «para 3..8 puntas». Era FALSO: solo funciona la estrella de 4.
//! El test que lo respaldaba probaba exactamente ese caso — el punto ciego
//! clásico: se testea lo que uno espera que funcione.
//!
//! Estos tests no comprueban que el diseño «funcione». Comprueban DÓNDE está la
//! frontera hoy, para que nadie —yo el primero— vuelva a prometer de más. Cuando
//! el algoritmo cubra más casos, estos tests FALLARÁN, y esa es su función:
//! obligar a mover la frontera a conciencia en vez de por accidente.
//!
//! # Cuál es el hueco, en una frase
//!
//! `design::active_polygons` exige que TODA esquina de cara sea una hoja del
//! árbol. En un empaquetado real las caras también tienen esquinas en las
//! ESQUINAS DEL PAPEL sin hoja y en los CRUCES de caminos activos. Tratar esos
//! dos casos es el método de Lang de verdad (§5), y no está implementado.

use engine::design::{design_from_tree, DesignError};
use engine::packing::SearchOptions;
use engine::tree::{Tree, TreeEdge};

fn star(legs: usize, leg: f64) -> Tree {
    let edges: Vec<TreeEdge> = (0..legs).map(|i| TreeEdge::new(legs, i, leg)).collect();
    Tree::new(legs + 1, &edges).expect("estrella valida")
}

/// El ÚNICO caso que sale adelante hoy, y se entiende por qué: cuatro puntas en
/// un papel cuadrado ponen una hoja en cada esquina, así que no queda ni una
/// esquina huérfana. Es una coincidencia afortunada de la geometría, no una
/// propiedad del algoritmo.
#[test]
fn the_four_pointed_star_is_the_only_star_that_works_today() {
    let ok = design_from_tree(&star(4, 0.5), 2.0, &SearchOptions::default(), 1e-6);
    assert!(ok.is_ok(), "la estrella de 4 debe seguir funcionando: {ok:?}");

    for legs in [3usize, 5, 6, 7, 8] {
        let result = design_from_tree(&star(legs, 0.5), 2.0, &SearchOptions::default(), 1e-6);
        assert!(
            result.is_err(),
            "la estrella de {legs} NO funciona hoy. Si este assert falla es una \
             BUENA noticia: el algoritmo cubre mas casos. Actualiza este test y \
             el limite declarado en design.rs y en el dialogo del cliente."
        );
    }
}

/// Todo fallo tiene NOMBRE: nunca un panic y nunca —lo peor— un patrón malo en
/// silencio.
///
/// Este test ya cambió una vez y por el motivo bueno: cuando las caras sin
/// esquina-hoja pasaron de ERROR a descarte (que es lo que dice Lang), el error
/// de la estrella de 3 dejó de ser `CornerIsNotALeaf` y el test lo cazó. Esa es
/// su función: obligar a mover la frontera a conciencia, no por accidente.
#[test]
fn every_failure_names_its_cause_instead_of_producing_a_bad_pattern() {
    for legs in [3usize, 5, 6, 7, 8] {
        match design_from_tree(&star(legs, 0.5), 2.0, &SearchOptions::default(), 1e-6) {
            Ok(_) => panic!(
                "la estrella de {legs} devolvio Ok. Si es correcto, BUENA noticia:                  actualiza este archivo y los limites declarados."
            ),
            Err(err) => assert!(
                matches!(
                    err,
                    DesignError::NoActivePolygons { .. }
                        | DesignError::CornerIsNotALeaf { .. }
                        | DesignError::Molecule(_)
                        | DesignError::Planar(_)
                ),
                "la estrella de {legs} fallo con un error sin catalogar: {err:?}"
            ),
        }
    }
}

/// Un árbol con ESPINA —cuerpo, cabeza, cola y cuatro patas: la forma de
/// cualquier animal, y el objetivo real del proyecto— tampoco sale adelante.
///
/// Es el caso que importa, y por eso está aquí en vez de en una nota: mientras
/// este test siga esperando `Err`, «convertir un modelo complejo» no está hecho.
#[test]
fn a_spined_tree_the_shape_of_every_animal_does_not_work_yet() {
    let edges = vec![
        TreeEdge::new(0, 1, 0.6), // espina delantera
        TreeEdge::new(1, 2, 0.6), // espina trasera
        TreeEdge::new(0, 3, 0.35), // cabeza
        TreeEdge::new(2, 4, 0.5), // cola
        TreeEdge::new(1, 5, 0.4), // patas
        TreeEdge::new(1, 6, 0.4),
        TreeEdge::new(2, 7, 0.4),
        TreeEdge::new(2, 8, 0.4),
    ];
    let tree = Tree::new(9, &edges).expect("bicho valido");
    assert_eq!(tree.leaves().len(), 6, "cabeza, cola y cuatro patas");

    for paper in [1.0f64, 2.0, 4.0] {
        let result = design_from_tree(&tree, paper, &SearchOptions::default(), 1e-6);
        assert!(
            result.is_err(),
            "papel {paper}: el arbol con espina NO funciona hoy. Si esto falla, \
             el objetivo del proyecto acaba de avanzar — actualiza el test."
        );
    }
}
