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
//! # Lo medido
//!
//! | Árbol | Polígonos | Área cubierta | Papel |
//! |---|---|---|---|
//! | estrella 5 | 8 | **4.0000** | 4 |
//! | estrella 7 | 1 | **2.6440** | 4 |
//! | estrella 8 | 2 | 3.7015 | 4 |
//! | árbol con espina | 2 | 3.0703 | 4 |
//!
//! A la estrella de 7 le falta el 34 % del papel.
//!
//! # Y de ahí salen los vértices reflejos
//!
//! Esto reordena el diagnóstico. Los `NotConvex` con giro negativo parecían un
//! caso legítimo que había que resolver con la FRACTURA de Lang (§5.2). No lo
//! son: son la cicatriz de un grafo incompleto. Dos causas, las dos medidas:
//!
//! 1. **Las esquinas del papel sin hoja se quedan fuera.** `active_polygons` une
//!    hojas consecutivas de un MISMO lado (`leaves_on_each_side`) y nunca da la
//!    vuelta a una esquina. En la estrella de 7 el contorno del único polígono va
//!    de `(0, 0.928)` a `(0.535, 0)` en diagonal: la esquina `(0,0)` no está en
//!    ninguna cara. Tres de las cuatro esquinas quedan así.
//! 2. **Una hoja INTERIOR con solo dos caminos activos parte la cara.** El
//!    reflejo de 270° de la estrella de 7 está en una hoja interior de grado 2:
//!    la cara entra hasta ella y se vuelve, y la cuña de al lado se queda en la
//!    cara exterior.
//!
//! La estrella de 5 cubre el papel entero por una razón concreta y poco
//! tranquilizadora, la misma que ya salvaba a la de 4: pone una punta en cada
//! esquina del papel, así que no hay ninguna esquina huérfana.
//!
//! **Consecuencia práctica**: implementar la fractura de Lang sobre estos
//! polígonos sería construir sobre arena. Primero hay que hacer que teselen.
//!
//! # Descartado por medición, para no repetirlo
//!
//! Exigir grado ≥ 3 a las hojas INTERIORES en `tighten_free_leaves` (en vez de
//! ≥ 2) parece la cura de la causa 2. Empeora: el asentamiento es codicioso, hoja
//! a hoja, y mover una para que gane su tercer camino le ROBA la tensión a otra.
//! Medido: las estrellas de 7 y 8 pasan a `IsolatedVertex` y el bicho a
//! `DanglingVertex`. Hace falta una vista global, no un umbral más alto.

use engine::design::{active_polygons, tighten_free_leaves, with_boundary_stubs};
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
    let settled = tighten_free_leaves(tree, &raw, scale, PAPER, TOL);
    let (ext, pos) = with_boundary_stubs(tree, &settled, scale, PAPER, TOL).expect("stubs");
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

/// LA PROPIEDAD, donde hoy se cumple. La estrella de 5 tesela el papel entero —
/// y por eso es el único caso con varios polígonos que llega al final.
#[test]
fn the_five_pointed_star_tiles_the_whole_paper() {
    let area = covered_area(&star(5, 0.5));
    assert!(
        (area - PAPER * PAPER).abs() < 1e-9,
        "la estrella de 5 debe cubrir el papel entero ({}), cubre {area}",
        PAPER * PAPER
    );
}

/// Y DONDE NO SE CUMPLE, que es el hueco de verdad. Este test está escrito para
/// FALLAR el día que el algoritmo mejore: si algún caso pasa a cubrir el papel,
/// hay que venir aquí, comprobarlo y mover la frontera a conciencia.
#[test]
fn the_other_trees_leave_paper_uncovered_and_that_is_the_real_gap() {
    let total = PAPER * PAPER;
    let cases: [(&str, Tree, f64); 3] = [
        ("estrella 7", star(7, 0.5), 2.6440),
        ("estrella 8", star(8, 0.5), 3.7015),
        ("arbol con espina", spined_tree(), 3.0703),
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
