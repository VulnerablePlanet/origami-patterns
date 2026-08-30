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
//! | Árbol | Antes de las esquinas | Con `with_corner_stubs` |
//! |---|---|---|
//! | estrella 4 | 4.0000 | 4.0000 |
//! | estrella 5 | 4.0000 | 4.0000 |
//! | estrella 6 | — | **4.0000** |
//! | estrella 7 | 2.6440 | 2.8923 |
//! | estrella 8 | 3.7015 | **4.0000** |
//! | árbol con espina | 3.0703 | 3.1417 |
//!
//! Papel = 4 en todos los casos.
//!
//! # De dónde salían los vértices reflejos
//!
//! Esto reordenó el diagnóstico. Los `NotConvex` con giro negativo parecían un
//! caso legítimo que había que resolver con la FRACTURA de Lang (§5.2). No lo
//! son: son la cicatriz de un grafo incompleto. Dos causas, las dos medidas:
//!
//! 1. **Las esquinas del papel sin hoja se quedaban fuera.** `active_polygons`
//!    une hojas consecutivas de un MISMO lado (`leaves_on_each_side`) y no puede
//!    dar la vuelta a una esquina — el grafo es de segmentos RECTOS y una arista
//!    que doble la esquina no es un segmento. RESUELTO por
//!    `design::with_corner_stubs`, que planta una hoja en la esquina huérfana con
//!    el ancla DENTRO de una arista del árbol (dos ecuaciones de tensión, dos
//!    incógnitas: la longitud y dónde se engancha).
//! 2. **Una hoja INTERIOR con solo dos caminos activos parte la cara.** El
//!    reflejo de 270° de la estrella de 7 está en una hoja interior de grado 2:
//!    la cara entra hasta ella y se vuelve, y la cuña de al lado se queda en la
//!    cara exterior. SIN RESOLVER.
//!
//! Las estrellas de 4 y 5 teselaban por coincidencia —ponen una punta en cada
//! esquina del papel—; las de 6 y 8 teselan ya por el algoritmo.
//!
//! # Lo que impide teselar a las dos que faltan
//!
//! A la estrella de 7 y al árbol con espina les queda alguna esquina huérfana, y
//! **no por la ecuación del stub**: por que un LADO ENTERO del papel se ha
//! quedado sin ninguna hoja, así que esa esquina no tiene dos vecinas que la
//! flanqueen y `with_corner_stubs` no tiene con qué plantear el sistema. Tratar
//! ese caso pide que los dos extremos del lado vacío se resuelvan a la vez, y que
//! el lado entero pase a ser camino activo.
//!
//! # Descartado por medición, para no repetirlo
//!
//! Exigir grado ≥ 3 a las hojas INTERIORES en `tighten_free_leaves` (en vez de
//! ≥ 2) parece la cura de la causa 2. Empeora: el asentamiento es codicioso, hoja
//! a hoja, y mover una para que gane su tercer camino le ROBA la tensión a otra.
//! Medido: las estrellas de 7 y 8 pasan a `IsolatedVertex` y el bicho a
//! `DanglingVertex`. Hace falta una vista global, no un umbral más alto.

use engine::design::{active_polygons, tighten_free_leaves, with_boundary_stubs, with_corner_stubs};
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

/// LA PROPIEDAD, donde hoy se cumple. Las estrellas de 4 y 5 la cumplían por
/// coincidencia —ponen una punta en cada esquina del papel—; las de 6 y 8 la
/// cumplen desde que `with_corner_stubs` planta una hoja en cada esquina
/// huérfana, que es lo que permite al grafo doblar la esquina.
#[test]
fn several_trees_tile_the_whole_paper() {
    for (name, tree) in [
        ("estrella 4", star(4, 0.5)),
        ("estrella 5", star(5, 0.5)),
        ("estrella 6", star(6, 0.5)),
        ("estrella 8", star(8, 0.5)),
    ] {
        let area = covered_area(&tree);
        assert!(
            (area - PAPER * PAPER).abs() < 1e-9,
            "{name} debe cubrir el papel entero ({}), cubre {area}",
            PAPER * PAPER
        );
    }
}

/// Y DONDE NO SE CUMPLE, que es el hueco de verdad. Este test está escrito para
/// FALLAR el día que el algoritmo mejore: si algún caso pasa a cubrir el papel,
/// hay que venir aquí, comprobarlo y mover la frontera a conciencia.
#[test]
fn the_other_trees_leave_paper_uncovered_and_that_is_the_real_gap() {
    let total = PAPER * PAPER;
    let cases: [(&str, Tree, f64); 2] = [
        ("estrella 7", star(7, 0.5), 2.8923),
        ("arbol con espina", spined_tree(), 3.1417),
    ];

    for (name, tree, expected) in cases {
        let area = covered_area(&tree);
        assert!(
            area < total - 1e-6,
            "{name}: cubre {area} de {total}. Si ya tesela, BUENA noticia: \
             comprueba que los poligonos son convexos y mueve la frontera."
        );
        assert!(
            (area - expected).abs() < 1e-3,
            "{name}: se esperaba cubrir ~{expected} y cubre {area}. La cifra \
             cambio, asi que algo aguas arriba se movio — averigua que antes de \
             actualizar el numero."
        );
    }
}
