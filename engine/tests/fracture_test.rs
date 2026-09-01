//! La FRACTURA de Lang (§5.2), y dónde está hoy su límite.

use engine::design::{
    active_polygons, fracture_reflex_vertices, tighten_free_leaves, with_boundary_stubs,
    with_corner_stubs, ActivePolygon,
};
use engine::packing::{packing_search, SearchOptions, SquarePaper};
use engine::tree::{Tree, TreeEdge};
use nalgebra::Point2;

const PAPER: f64 = 2.0;
const TOL: f64 = 1e-6;

fn estrella(n: usize, largo: f64) -> Tree {
    Tree::new(
        n + 1,
        &(0..n).map(|i| TreeEdge::new(n, i, largo)).collect::<Vec<_>>(),
    )
    .unwrap()
}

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

/// Los polígonos activos del pipeline, justo antes de fracturar.
fn hasta_los_poligonos(tree: &Tree) -> (Tree, Vec<Point2<f64>>, f64, Vec<ActivePolygon>) {
    let paper = SquarePaper::new(PAPER).unwrap();
    let pack = packing_search(tree, &paper, &SearchOptions::default()).unwrap();
    let (escala, crudo) = (pack.best_found_scale(), pack.positions().to_vec());
    let asentado = tighten_free_leaves(tree, &crudo, escala, PAPER, TOL);
    let (t1, p1) = with_corner_stubs(tree, &asentado, escala, PAPER, TOL).unwrap();
    let (ext, pos) = with_boundary_stubs(&t1, &p1, escala, PAPER, TOL).unwrap();
    let polys = active_polygons(&ext, &pos, escala, PAPER, TOL).unwrap();
    (ext, pos, escala, polys)
}

fn cuenta_reflejos(polys: &[ActivePolygon]) -> usize {
    let mut total = 0;
    for poly in polys {
        let n = poly.corners.len();
        for k in 0..n {
            let a = poly.corners[(k + n - 1) % n];
            let b = poly.corners[k];
            let c = poly.corners[(k + 1) % n];
            let (u, v) = (b - a, c - b);
            let escala = u.norm() * v.norm();
            if escala > TOL && (u.x * v.y - u.y * v.x) / escala < -1e-9 {
                total += 1;
            }
        }
    }
    total
}

/// Un vértice reflejo aparece siempre sobre una hoja INTERIOR del papel.
///
/// Ésa es la causa, medida en los tres casos que fallan: nunca sobre una hoja
/// del borde. Alrededor de una hoja interior los polígonos activos incidentes se
/// reparten 360°, y basta que los demás sumen menos de 180 para que el que queda
/// pase de 180 y se doble.
///
/// NO es «grado 2», que era la sospecha anotada: la estrella de 7 tiene TRES
/// polígonos incidentes en sus dos vértices reflejos y se dobla igual.
#[test]
fn todo_vertice_reflejo_esta_sobre_una_hoja_interior() {
    for (nombre, tree) in [("estrella 7", estrella(7, 0.5)), ("estrella 8", estrella(8, 0.5))] {
        let (_, _, _, polys) = hasta_los_poligonos(&tree);
        let mut vistos = 0;
        for poly in &polys {
            let n = poly.corners.len();
            for k in 0..n {
                let a = poly.corners[(k + n - 1) % n];
                let b = poly.corners[k];
                let c = poly.corners[(k + 1) % n];
                let (u, v) = (b - a, c - b);
                let escala = u.norm() * v.norm();
                if escala <= TOL || (u.x * v.y - u.y * v.x) / escala >= -1e-9 {
                    continue;
                }
                vistos += 1;
                let p = poly.corners[k];
                let en_borde = p.x.abs() < 1e-6
                    || p.y.abs() < 1e-6
                    || (p.x - PAPER).abs() < 1e-6
                    || (p.y - PAPER).abs() < 1e-6;
                assert!(
                    !en_borde,
                    "{nombre}: el vértice reflejo ({}, {}) está en el BORDE del papel. \
                     La causa medida era la hoja interior; si ahora sale una de borde, \
                     el diagnóstico cambia y la fractura hay que replantearla.",
                    p.x, p.y
                );
            }
        }
        assert!(vistos > 0, "{nombre} ya no tiene vértices reflejos: revisa este test");
    }
}

/// Fracturar donde no hay nada que fracturar NO cambia nada.
///
/// Es la condición para poder montarla en el pipeline mientras se completa: en
/// los cuatro árboles sin vértices reflejos deja los mismos polígonos, sin
/// añadir ni una hoja.
#[test]
fn la_fractura_no_toca_lo_que_ya_es_convexo() {
    for (nombre, tree) in [
        ("estrella 4", estrella(4, 0.5)),
        ("estrella 5", estrella(5, 0.5)),
        ("estrella 6", estrella(6, 0.5)),
        ("bicho", bicho()),
    ] {
        let (ext, pos, escala, antes) = hasta_los_poligonos(&tree);
        assert_eq!(cuenta_reflejos(&antes), 0, "{nombre} tiene reflejos: no es este test");

        let (frac, fpos) =
            fracture_reflex_vertices(&ext, &pos, escala, PAPER, TOL).expect("sin reflejos, no falla");
        let despues = active_polygons(&frac, &fpos, escala, PAPER, TOL).unwrap();

        assert_eq!(
            (despues.len(), frac.node_count()),
            (antes.len(), ext.node_count()),
            "{nombre}: la fractura tocó un árbol que no tenía nada que partir"
        );
    }
}

/// La fractura ELIMINA el vértice reflejo y parte el polígono en cuatro.
///
/// Lang (§5.2, verbatim): «Adding a vertex to the interior of an order-N polygon
/// with four active paths **creates four new polygons**». Medido en la estrella
/// de 8: un vértice reflejo, y tras fracturar quedan CERO; los polígonos pasan
/// de 5 a 8 —uno partido en cuatro— y las ocho moléculas salen.
///
/// Con dos caminos activos esto no pasaba: el stub entraba, el reflejo
/// sobrevivía y el bucle refracturaba el mismo vértice hasta dejar su arista en
/// 0.0019. Hacen falta los cuatro, y el sistema 4×4 lo resuelve Newton.
#[test]
fn la_fractura_elimina_el_reflejo_de_la_estrella_de_8() {
    let tree = estrella(8, 0.5);
    let (ext, pos, escala, antes) = hasta_los_poligonos(&tree);
    assert_eq!(cuenta_reflejos(&antes), 1, "la estrella de 8 tenía UN vértice reflejo");

    let (frac, fpos) =
        fracture_reflex_vertices(&ext, &pos, escala, PAPER, TOL).expect("la fractura resuelve");
    let despues = active_polygons(&frac, &fpos, escala, PAPER, TOL).unwrap();

    assert_eq!(
        cuenta_reflejos(&despues),
        0,
        "quedan vértices reflejos tras fracturar: el stub entró pero no repartió el ángulo"
    );
    assert_eq!(
        despues.len(),
        antes.len() + 3,
        "un vértice con cuatro caminos activos parte UN polígono en CUATRO, así que          el total sube en tres. Si sube otra cosa, no se están imponiendo los cuatro"
    );

    // Y todas las moléculas salen, que es para lo que se fractura.
    for (i, poly) in despues.iter().enumerate() {
        assert!(
            engine::molecule::universal_molecule_propagated(
                &poly.corners,
                &frac,
                &poly.nodes,
                escala,
                TOL
            )
            .is_ok(),
            "el polígono {i} de la estrella de 8 fracturada no da molécula"
        );
    }
}

/// Un reflejo que no se puede fracturar se SALTA, no aborta.
///
/// La estrella de 7 tiene dos: el primero se fractura —su polígono es de 10
/// lados— y el segundo no —el suyo es un cuadrilátero, donde solo existe UNA
/// combinación de cuatro vértices—. Abortar al llegar al segundo tiraba también
/// el primero y dejaba el árbol sin tocar.
#[test]
fn un_reflejo_imposible_no_bloquea_a_los_demas() {
    let tree = estrella(7, 0.5);
    let (ext, pos, escala, antes) = hasta_los_poligonos(&tree);
    assert_eq!(cuenta_reflejos(&antes), 2, "la estrella de 7 tenía DOS reflejos");

    let (frac, fpos) = fracture_reflex_vertices(&ext, &pos, escala, PAPER, TOL)
        .expect("saltar el imposible no es un error");
    let despues = active_polygons(&frac, &fpos, escala, PAPER, TOL).unwrap();

    assert_eq!(
        cuenta_reflejos(&despues),
        1,
        "debía quedar UNO: el primero se fractura y el segundo no"
    );
    assert!(
        despues.len() > antes.len(),
        "no se aplicó ninguna fractura: {} polígonos antes, {} después",
        antes.len(),
        despues.len()
    );

    let salen = despues
        .iter()
        .filter(|poly| {
            engine::molecule::universal_molecule_propagated(
                &poly.corners,
                &frac,
                &poly.nodes,
                escala,
                TOL,
            )
            .is_ok()
        })
        .count();
    assert_eq!(
        (salen, despues.len()),
        (7, 8),
        "la estrella de 7 fracturada daba 7 moléculas de 8"
    );
}
