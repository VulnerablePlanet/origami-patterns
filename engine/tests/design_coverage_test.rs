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
//! Por eso cada caso fija su CAUSA EXACTA y no un `is_err()` genérico: un test
//! que solo pide «que falle» sigue verde cuando el fallo cambia de sitio, y
//! entonces deja de medir nada.
//!
//! # Dónde está el hueco AHORA (8.11), que ya no es donde estaba
//!
//! El hueco de 8.10 —«`active_polygons` exige que toda esquina de cara sea una
//! hoja»— está CERRADO: el grafo se construye ahora solo con las hojas
//! (`design::active_polygons` sobre `faces::planar_faces`), así que toda esquina
//! es una hoja por construcción y no hay nada que comprobar.
//!
//! El hueco se ha movido, y a un sitio más profundo. La estrella de 5 llega
//! ahora hasta el final: sus 8 polígonos activos son correctos y la molécula los
//! ACEPTA uno por uno (lo fija `the_five_pointed_star_now_yields_valid_active_polygons`).
//! Lo que falta es PEGARLOS: `universal_molecule` devuelve los lados de su
//! polígono como borde, y los lados interiores —que son caminos activos, o sea
//! pliegues axiales de verdad— se pierden al acumular. Asignarles montaña o
//! valle a ojo está medido y NO vale: da 6 violaciones de Kawasaki y 7 de
//! plano-plegabilidad.
//!
//! CORRECCIÓN: este comentario concluía que «la asignación de los ejes es la
//! siguiente pieza». No lo es. La búsqueda exhaustiva de asignaciones (2⁸ por
//! eje, 2¹⁴ por segmento) da CERO válidas, porque el ensamblado deja seis
//! vértices interiores de GRADO 3 y ningún color arregla una paridad impar.
//! El detalle, con su medición, está en `axis_assembly_test.rs`.

use engine::design::{active_polygons, design_from_tree, with_boundary_stubs, DesignError};
use engine::faces::FaceError;
use engine::molecule::active_polygon_check;
use engine::packing::{packing_search, SearchOptions, SquarePaper};
use engine::tree::{Tree, TreeEdge};

fn star(legs: usize, leg: f64) -> Tree {
    let edges: Vec<TreeEdge> = (0..legs).map(|i| TreeEdge::new(legs, i, leg)).collect();
    Tree::new(legs + 1, &edges).expect("estrella valida")
}

/// El árbol con ESPINA —cuerpo, cabeza, cola y cuatro patas: la forma de
/// cualquier animal, y el objetivo real del proyecto.
fn spined_tree() -> Tree {
    let edges = vec![
        TreeEdge::new(0, 1, 0.6),  // espina delantera
        TreeEdge::new(1, 2, 0.6),  // espina trasera
        TreeEdge::new(0, 3, 0.35), // cabeza
        TreeEdge::new(2, 4, 0.5),  // cola
        TreeEdge::new(1, 5, 0.4),  // patas
        TreeEdge::new(1, 6, 0.4),
        TreeEdge::new(2, 7, 0.4),
        TreeEdge::new(2, 8, 0.4),
    ];
    Tree::new(9, &edges).expect("bicho valido")
}

/// El ÚNICO caso que sale adelante hoy, y se entiende por qué: cuatro puntas en
/// un papel cuadrado ponen una hoja en cada esquina, así que el papel entero es
/// UN solo polígono activo. Al haber uno solo, sus lados son el borde del papel
/// y no hay ningún eje interior que pegar — que es justo lo que aún no se sabe
/// hacer. Es una coincidencia afortunada de la geometría, no una propiedad del
/// algoritmo.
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

/// Todo fallo tiene NOMBRE, y este test fija CUÁL, no solo que lo tenga.
///
/// Cada estrella muere por un motivo distinto, y saber cuál es lo que dice en
/// qué orden hay que atacar los huecos que quedan:
///
/// - **3 puntas**: con tres hojas y dos caminos activos no hay ciclo. El grafo
///   ni siquiera encierra una región.
/// - **5 puntas**: llega hasta el ENSAMBLADO. Los polígonos son válidos y las
///   moléculas también; lo que falta es pegar los ejes interiores, y sin ellos
///   `planarize` denuncia un pliegue colgante. Es el caso más avanzado y el que
///   marca la frontera.
/// - **6 puntas**: la molécula rechaza dos caras por convexidad no estricta —el
///   stub de borde cae SOBRE el lado, así que introduce una esquina de 180°— y
///   una tercera por tener un lado del papel que no es camino activo.
/// - **7 y 8 puntas**: hay hojas que no llegan a ser esquina de ningún polígono
///   (una con un solo camino activo, otra sin ninguno). El empaquetado que
///   encuentra `packing_search` no es «bien formado» en el sentido de Lang.
#[test]
fn every_failure_names_its_exact_cause_instead_of_producing_a_bad_pattern() {
    let cases: [(usize, fn(&DesignError) -> bool); 5] = [
        (3, |e| matches!(e, DesignError::Faces(FaceError::TooFewEdges(_)))),
        (5, |e| matches!(e, DesignError::Planar(_))),
        (6, |e| matches!(e, DesignError::Molecule(_))),
        (7, |e| matches!(e, DesignError::Faces(FaceError::DanglingVertex(_)))),
        (8, |e| matches!(e, DesignError::Faces(FaceError::IsolatedVertex(_)))),
    ];
    for (legs, expected) in cases {
        match design_from_tree(&star(legs, 0.5), 2.0, &SearchOptions::default(), 1e-6) {
            Ok(_) => panic!(
                "la estrella de {legs} devolvio Ok. Si es correcto, BUENA noticia: \
                 actualiza este archivo y los limites declarados."
            ),
            Err(err) => assert!(
                expected(&err),
                "la estrella de {legs} fallo por un motivo DISTINTO al fijado: {err:?}. \
                 La frontera se ha movido; averigua hacia donde antes de tocar el test."
            ),
        }
    }
}

/// EL AVANCE de 8.11, fijado para que no se pierda: la estrella de 5 —que antes
/// no pasaba de `active_polygons`— produce ahora OCHO polígonos activos, y
/// `molecule::active_polygon_check` los acepta TODOS.
///
/// Es lo que desbloqueó construir el grafo solo con las hojas: los cuatro stubs
/// de borde llegan por fin a ser vértices de la subdivisión, y cada uno tiene
/// además un camino activo hacia el centro que parte su lado en dos caras. Por
/// eso ninguna esquina de 180° sobrevive aquí, al revés que en la de 6.
///
/// El oráculo es independiente: `active_polygon_check` no sabe nada de este
/// módulo, comprueba la hipótesis del Teorema 4 de Lang por su cuenta.
#[test]
fn the_five_pointed_star_now_yields_valid_active_polygons() {
    let tree = star(5, 0.5);
    let paper = SquarePaper::new(2.0).unwrap();
    let pack = packing_search(&tree, &paper, &SearchOptions::default()).unwrap();
    let (scale, positions) = (pack.best_found_scale(), pack.positions().to_vec());

    let (ext, epos) = with_boundary_stubs(&tree, &positions, scale, 2.0, 1e-6)
        .expect("los cuatro lados con holgura se fracturan");
    assert_eq!(ext.leaves().len(), 9, "5 puntas + 4 stubs, uno por lado del papel");

    let polygons = active_polygons(&ext, &epos, scale, 2.0, 1e-6)
        .expect("el grafo de hojas debe encerrar los poligonos activos");
    assert_eq!(polygons.len(), 8, "ocho triangulos: {polygons:?}");

    let mut area = 0.0;
    for (i, poly) in polygons.iter().enumerate() {
        assert_eq!(poly.corners.len(), 3, "el poligono {i} deberia ser un triangulo");
        assert_eq!(poly.corners.len(), poly.nodes.len(), "un nodo por esquina");
        assert!(
            active_polygon_check(&poly.corners, &ext, &poly.nodes, scale, 1e-6).is_ok(),
            "la molecula rechaza el poligono {i}: {:?}",
            active_polygon_check(&poly.corners, &ext, &poly.nodes, scale, 1e-6)
        );
        // Área por la fórmula del cordón; los polígonos salen en CCW.
        let n = poly.corners.len();
        let mut a2 = 0.0;
        for k in 0..n {
            let (p, q) = (poly.corners[k], poly.corners[(k + 1) % n]);
            a2 += p.x * q.y - q.x * p.y;
        }
        assert!(a2 > 0.0, "el poligono {i} debe salir en CCW");
        area += a2 * 0.5;
    }
    assert!(
        (area - 4.0).abs() < 1e-9,
        "los poligonos activos cubren el papel entero (2x2), cubren {area}"
    );
}

/// Un árbol con ESPINA —la forma de cualquier animal— tampoco sale adelante, y
/// ahora se sabe exactamente por qué: el empaquetado deja una punta con un solo
/// camino activo, así que esa hoja no es esquina de ningún polígono y su solapa
/// no saldría de ninguna parte. El fallo NO está en la extracción de caras: está
/// antes, en que el empaquetado no es «bien formado» en el sentido de Lang.
///
/// Es el caso que importa, y por eso está aquí en vez de en una nota: mientras
/// este test siga esperando `Err`, «convertir un modelo complejo» no está hecho.
#[test]
fn a_spined_tree_the_shape_of_every_animal_does_not_work_yet() {
    let tree = spined_tree();
    assert_eq!(tree.leaves().len(), 6, "cabeza, cola y cuatro patas");

    for paper in [1.0f64, 2.0, 4.0] {
        match design_from_tree(&tree, paper, &SearchOptions::default(), 1e-6) {
            Ok(_) => panic!(
                "papel {paper}: el arbol con espina funciona. Si esto pasa, el \
                 objetivo del proyecto acaba de avanzar — actualiza el test."
            ),
            Err(err) => assert!(
                matches!(err, DesignError::Faces(FaceError::DanglingVertex(_))),
                "papel {paper}: el bicho fallo por un motivo distinto al fijado: {err:?}"
            ),
        }
    }
}
