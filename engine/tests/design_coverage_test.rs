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
//! # Cómo se movió la frontera, y adónde
//!
//! **8.10** — el hueco era que `active_polygons` exigía que toda esquina de cara
//! fuese una hoja. CERRADO: el grafo se construye solo con las hojas
//! (`design::active_polygons` sobre `faces::planar_faces`), así que toda esquina
//! lo es por construcción.
//!
//! **8.11** — el hueco pasó al ENSAMBLADO, y se diagnosticó como «falta la
//! asignación M/V de los ejes interiores». Ese diagnóstico era FALSO, y lo
//! refuta `axis_assembly_test.rs` con una búsqueda exhaustiva: 2⁸ por eje y 2¹⁴
//! por segmento axial dan CERO asignaciones válidas, porque el defecto no es de
//! color sino de GRADO — seis vértices interiores de grado 3, y ninguna
//! asignación arregla una paridad impar.
//!
//! **8.12** — la causa real: un polígono de `k` lados se lleva `k − 2` orejas
//! (Maekawa en el nodo de colapso), pero CUÁLES lo decidía un criterio local. Al
//! pegar, los dos dueños de cada camino activo interior tienen que coincidir.
//! `design` coordina ahora esa elección —es un 2-factor del grafo de adyacencia
//! de polígonos— y resuelve la M/V de los ejes sobre el CP ya montado. Con eso
//! **la estrella de 5 sale adelante y pasa los teoremas**, que es el primer caso
//! con varios polígonos activos que lo consigue. Ver `ear_coordination_test.rs`.
//!
//! Lo que queda es aguas arriba, en el EMPAQUETADO: las estrellas de 7 y 8 y el
//! árbol con espina dejan hojas que no llegan a ser esquina de ningún polígono.

use engine::cp::CreaseAssignment;
use engine::design::{active_polygons, design_from_tree, with_boundary_stubs, DesignError};
use engine::flat_fold::vertex_flat_foldable;
use engine::faces::FaceError;
use engine::molecule::active_polygon_check;
use engine::packing::{packing_search, SearchOptions, SquarePaper};
use engine::tree::{Tree, TreeEdge};
use engine::validate::{validate_crease_pattern, ValidationConfig};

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

/// Los casos que salen adelante hoy, y por qué cada uno.
///
/// La de **4** funciona por una coincidencia afortunada de la geometría, no por
/// una propiedad del algoritmo: cuatro puntas en un papel cuadrado ponen una
/// hoja en cada esquina, así que el papel entero es UN solo polígono activo y no
/// hay ningún eje interior que pegar.
///
/// La de **5** funciona por el algoritmo. Es el primer caso con VARIOS polígonos
/// activos —ocho triángulos y ocho ejes interiores— y solo sale desde que
/// `design` COORDINA la elección de oreja entre polígonos vecinos y resuelve la
/// montaña/valle de los ejes. Hasta entonces moría en `planarize` con un pliegue
/// colgante, y el diagnóstico que se había registrado (que faltaba la asignación
/// M/V) era falso: ver `axis_assembly_test.rs` y `ear_coordination_test.rs`.
#[test]
fn the_four_and_five_pointed_stars_work_today() {
    for legs in [4usize, 5] {
        let ok = design_from_tree(&star(legs, 0.5), 2.0, &SearchOptions::default(), 1e-6);
        assert!(ok.is_ok(), "la estrella de {legs} debe funcionar: {ok:?}");
    }

    for legs in [3usize, 6, 7, 8] {
        let result = design_from_tree(&star(legs, 0.5), 2.0, &SearchOptions::default(), 1e-6);
        assert!(
            result.is_err(),
            "la estrella de {legs} NO funciona hoy. Si este assert falla es una \
             BUENA noticia: el algoritmo cubre mas casos. Actualiza este test y \
             el limite declarado en design.rs y en el dialogo del cliente."
        );
    }
}

/// Y el patrón de la estrella de 5 no solo «sale»: pasa los teoremas.
///
/// Un `Ok` no vale de nada por sí solo — el peor resultado posible de este
/// camino es un patrón que parece bueno y no pliega, y ya se produjo una vez
/// (inventando la asignación de los ejes: 6 violaciones de Kawasaki y 7 de
/// plano-plegabilidad). Así que aquí se comprueba el CONTENIDO con el validador
/// de siempre, que no sabe nada de `design`.
///
/// Lo que NO se afirma: nada sobre plegado RÍGIDO ni sobre el orden de capas
/// global. Kawasaki y Maekawa son condiciones de APLANADO (ADR-0001, ADR-0009) y
/// el orden de capas es NP-duro y fuera del alcance de `exact_layer_order` a
/// este tamaño. Prometer más sería justo el error que este archivo existe para
/// impedir.
#[test]
fn the_five_pointed_star_pattern_passes_the_theorems() {
    let design = design_from_tree(&star(5, 0.5), 2.0, &SearchOptions::default(), 1e-6)
        .expect("la estrella de 5 sale adelante");
    let cp = &design.pattern;

    for v in 0..cp.vertices.len() {
        if cp.vertices[v].is_boundary {
            continue;
        }
        let degree = cp
            .creases
            .iter()
            .filter(|c| {
                (c.v0 == v || c.v1 == v)
                    && !matches!(
                        c.assignment,
                        CreaseAssignment::Border | CreaseAssignment::Flat
                    )
            })
            .count();
        assert_eq!(
            degree % 2,
            0,
            "el vertice interior {v} en {:?} tiene grado impar ({degree}): eso no \
             pliega plano jamas, y es el defecto que la coordinacion de orejas \
             existe para evitar",
            cp.vertices[v].position
        );
        assert!(
            vertex_flat_foldable(cp, v, 1e-6).is_ok(),
            "el vertice interior {v} no es plano-plegable: {:?}",
            vertex_flat_foldable(cp, v, 1e-6)
        );
    }

    let report = validate_crease_pattern(cp, &ValidationConfig::default());
    assert!(report.kawasaki_violations.is_empty(), "Kawasaki: {report:?}");
    assert!(report.maekawa_violations.is_empty(), "Maekawa: {report:?}");
    assert!(
        report.flat_fold_violations.is_empty(),
        "plano-plegabilidad local: {report:?}"
    );
}

/// Todo fallo tiene NOMBRE, y este test fija CUÁL, no solo que lo tenga.
///
/// Cada estrella muere por un motivo distinto, y saber cuál es lo que dice en
/// qué orden hay que atacar los huecos que quedan:
///
/// - **3 puntas**: con tres hojas y dos caminos activos no hay ciclo. El grafo
///   ni siquiera encierra una región.
/// - **6 puntas**: ahora muere en `EarsNotHonoured`. La coordinación pide una
///   oreja en un lado que su molécula no puede servir: o el lado ya murió en una
///   fusión del barrido, o se pidieron más de las `k − 2` que Maekawa admite. El
///   2-factor se resuelve sobre el grafo de adyacencia SIN mirar por dentro de
///   cada molécula, así que produce peticiones que la geometría no siempre puede
///   atender. Antes moría antes, por convexidad no estricta (el stub de borde
///   cae SOBRE el lado e introduce una esquina de 180°); ese problema sigue ahí
///   detrás.
/// - **7 y 8 puntas**: hay hojas que no llegan a ser esquina de ningún polígono
///   (una con un solo camino activo, otra sin ninguno). El empaquetado que
///   encuentra `packing_search` no es «bien formado» en el sentido de Lang.
#[test]
fn every_failure_names_its_exact_cause_instead_of_producing_a_bad_pattern() {
    // Cada caso es «cuántas puntas» y «qué causa se espera». El predicado va
    // como `fn` y no como closure para que la tabla siga siendo un dato.
    type Case = (usize, fn(&DesignError) -> bool);
    let cases: [Case; 4] = [
        (3, |e| matches!(e, DesignError::Faces(FaceError::TooFewEdges(_)))),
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
