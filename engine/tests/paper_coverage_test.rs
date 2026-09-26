//! ¿CUBREN los polígonos activos el papel? Medido — y hoy, para casi todos, no.
//!
//! # Por qué este archivo existe
//!
//! El camino de diseño lleva tres fases moviendo la frontera de sitio, y en cada
//! una el fallo se leyó donde uno estaba mirando: primero en `faces`, luego en la
//! asignación M/V, luego en la convexidad. Este archivo mide una propiedad que
//! NADIE estaba comprobando y que es más básica que todas ellas:
//!
//! > los polígonos activos deben TESELAR el papel, sin dejar hueco.
//!
//! Es la propiedad que hace del empaquetado una partición y no un dibujo. Si
//! falta papel, ese papel no pertenece a ninguna solapa y el modelo no existe.
//!
//! # Lo medido, y cómo se movió
//!
//! Papel = 4 en todos los casos.
//!
//! | Árbol | Sin esquinas | Con esquinas | Con esquinas «contra cualquier hoja» |
//! |---|---|---|---|
//! | estrella 4 | 4.0000 | 4.0000 | 4.0000 |
//! | estrella 5 | 4.0000 | 4.0000 | 4.0000 |
//! | estrella 6 | — | **4.0000** | 4.0000 |
//! | estrella 7 | 2.6440 | 2.8923 | **4.0000** |
//! | estrella 8 | 3.7015 | **4.0000** | 4.0000 |
//! | árbol con espina | 3.0703 | 3.1417 | **4.0000** |
//!
//! # De dónde salían los vértices reflejos
//!
//! Esto reordenó el diagnóstico. Los `NotConvex` con giro negativo parecían un
//! caso legítimo que había que resolver con la FRACTURA de Lang (§5.2). No lo
//! son del todo: en buena parte eran la cicatriz de un grafo incompleto. Dos
//! causas, las dos medidas:
//!
//! 1. **Las esquinas del papel sin hoja se quedaban fuera.** `active_polygons`
//!    une hojas consecutivas de un MISMO lado y no puede dar la vuelta a una
//!    esquina — el grafo es de segmentos RECTOS y una arista que doble la esquina
//!    no es un segmento. **RESUELTA** por `design::with_corner_stubs`.
//! 2. **Una hoja INTERIOR con solo dos caminos activos parte la cara.** La cara
//!    entra hasta ella y se vuelve, y la cuña de al lado se queda en la cara
//!    exterior. **SIN RESOLVER**: es el vértice reflejo que sigue matando a las
//!    estrellas de 7 y 8 y al árbol con espina.
//!
//! # Descartado por medición, para no repetirlo
//!
//! - Exigir grado ≥ 3 a las hojas INTERIORES en `tighten_free_leaves` (en vez de
//!   ≥ 2) parece la cura de la causa 2. Empeora: el asentamiento es codicioso,
//!   hoja a hoja, y mover una para que gane su tercer camino le ROBA la tensión a
//!   otra. Medido: las estrellas de 7 y 8 pasan a `IsolatedVertex` y el bicho a
//!   `DanglingVertex`. Hace falta vista global, no un umbral más alto.
//! - Resolver las dos esquinas de un lado VACÍO a la vez, con las dos puntas
//!   colgando del MISMO nodo para cerrar el sistema. La ecuación queda
//!   `d(m,a) + d(m,b) = (|C1−a| + |C2−b| − |C1−C2|) / s` y en la estrella de 7 el
//!   lado derecho vale **−0.637**: una suma de distancias no puede ser negativa,
//!   así que la condición canónica excluía justo el caso que quería resolver. La
//!   salida fue ver que el lado vacío NO tiene que quedar tenso ahí —
//!   `with_boundary_stubs` lo parte después— y tensar la esquina contra
//!   cualquier otra hoja.

use engine::design::{
    active_polygons, tighten_free_leaves, with_boundary_stubs, with_corner_stubs,
};
use engine::packing::{packing_search, SearchOptions, SquarePaper};
use engine::tree::{Tree, TreeEdge};

const PAPER: f64 = 2.0;
const TOL: f64 = 1e-6;

fn star(legs: usize, leg: f64) -> Tree {
    let edges: Vec<TreeEdge> = (0..legs).map(|i| TreeEdge::new(legs, i, leg)).collect();
    Tree::new(legs + 1, &edges).expect("estrella valida")
}

fn spined_tree() -> Tree {
    let edges = vec![
        TreeEdge::new(0, 1, 0.6),
        TreeEdge::new(1, 2, 0.6),
        TreeEdge::new(0, 3, 0.35),
        TreeEdge::new(2, 4, 0.5),
        TreeEdge::new(1, 5, 0.4),
        TreeEdge::new(1, 6, 0.4),
        TreeEdge::new(2, 7, 0.4),
        TreeEdge::new(2, 8, 0.4),
    ];
    Tree::new(9, &edges).expect("bicho valido")
}

/// Área que los polígonos activos cubren, por la fórmula del cordón. Salen en
/// CCW, así que todas las áreas son positivas y se suman sin más.
fn covered_area(tree: &Tree) -> f64 {
    let paper = SquarePaper::new(PAPER).expect("papel valido");
    let pack = packing_search(tree, &paper, &SearchOptions::default()).expect("empaqueta");
    let (scale, raw) = (pack.best_found_scale(), pack.positions().to_vec());
    // El camino REAL del pipeline, en su orden. Si este helper se desincroniza de
    // `crease_pattern_from_tree`, el test deja de medir lo que dice medir — que
    // es justo como se coló el hueco que este archivo existe para vigilar.
    let settled = tighten_free_leaves(tree, &raw, scale, PAPER, TOL);
    let (t1, p1) = with_corner_stubs(tree, &settled, scale, PAPER, TOL).expect("esquinas");
    let (ext, pos) = with_boundary_stubs(&t1, &p1, scale, PAPER, TOL).expect("stubs");
    let polygons = active_polygons(&ext, &pos, scale, PAPER, TOL).expect("poligonos activos");

    polygons
        .iter()
        .map(|p| {
            let n = p.corners.len();
            (0..n)
                .map(|k| {
                    let (a, b) = (p.corners[k], p.corners[(k + 1) % n]);
                    a.x * b.y - b.x * a.y
                })
                .sum::<f64>()
                / 2.0
        })
        .sum()
}

/// LA PROPIEDAD, y ahora se cumple en TODOS los casos que el proyecto mide.
///
/// Conviene saber por qué cada uno, porque no es el mismo motivo: las estrellas
/// de 4 y 5 teselaban ya antes, por una coincidencia de la geometría (ponen una
/// punta en cada esquina del papel). Las de 6, 7 y 8 y el árbol con espina
/// teselan por el algoritmo — `design::with_corner_stubs` planta una hoja en cada
/// esquina huérfana.
#[test]
fn every_measured_tree_tiles_the_whole_paper() {
    for (name, tree) in [
        ("estrella 4", star(4, 0.5)),
        ("estrella 5", star(5, 0.5)),
        ("estrella 6", star(6, 0.5)),
        ("estrella 7", star(7, 0.5)),
        ("estrella 8", star(8, 0.5)),
        ("arbol con espina", spined_tree()),
    ] {
        let area = covered_area(&tree);
        assert!(
            (area - PAPER * PAPER).abs() < 1e-9,
            "{name} debe cubrir el papel entero ({}), cubre {area}. Si esto falla,              una esquina volvio a quedarse huerfana — mira `with_corner_stubs`.",
            PAPER * PAPER
        );
    }
}

/// Y lo que teselar NO arregla, para que nadie lea el test de arriba como más de
/// lo que dice. Teselar es NECESARIO y no suficiente: las estrellas de 7 y 8 y el
/// árbol con espina cubren el papel entero y siguen sin producir un patrón,
/// porque les queda un vértice REFLEJO — la causa 2, la hoja interior de grado 2
/// que parte la cara, que sigue sin resolver.
#[test]
fn tiling_is_necessary_but_not_sufficient() {
    use engine::design::design_from_tree;
    for (name, tree) in [
        ("estrella 7", star(7, 0.5)),
        ("estrella 8", star(8, 0.5)),
        ("arbol con espina", spined_tree()),
    ] {
        let area = covered_area(&tree);
        assert!((area - PAPER * PAPER).abs() < 1e-9, "{name} tesela");
        assert!(
            design_from_tree(&tree, PAPER, &SearchOptions::default(), TOL).is_err(),
            "{name} ya produce un patron pese al vertice reflejo. Si es correcto,              BUENA noticia: comprueba el patron y mueve la frontera."
        );
    }
}
