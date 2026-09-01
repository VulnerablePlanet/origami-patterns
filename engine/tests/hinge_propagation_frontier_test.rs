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

/// Ningún vértice interior queda con grado IMPAR.
///
/// Un grado impar significa que falta un pliegue, y no hay asignación
/// montaña/valle que lo salve —sea cual sea—. Que no quede ninguno en los seis
/// árboles es la prueba de que la bisagra alcanza TODOS los nodos de su nivel.
///
/// No siempre fue así: con la bisagra tendida como recta del pie a un destino
/// único, la estrella de 6 y el bicho dejaban vértices de grado 3, y hubo que
/// taparlos con la pseudohinge de Lang (p. 196). Tendida como el árbol de
/// nivel, la pseudohinge se dispara CERO veces y se retiró: el nodo huérfano
/// era el síntoma de la recta que se saltaba nodos, no una pieza que faltara.
#[test]
fn ningun_vertice_interior_queda_con_grado_impar() {
    for (nombre, tree) in [
        ("estrella 4", estrella(4, 0.5)),
        ("estrella 5", estrella(5, 0.5)),
        ("estrella 6", estrella(6, 0.5)),
        ("estrella 7", estrella(7, 0.5)),
        ("estrella 8", estrella(8, 0.5)),
        ("bicho", bicho()),
    ] {
        for (i, r) in propagar(&tree).iter().enumerate() {
            if let Err(MoleculeError::PropagationLeftBadVertex { degree, x, y, .. }) = r {
                assert_eq!(
                    degree % 2,
                    0,
                    "{nombre} p{i}: el vértice ({x}, {y}) quedó con grado IMPAR {degree}.                      Falta una bisagra: algún nodo interior de ese nivel no está                      conectado, y el árbol de nivel existe justamente para que eso                      no pase. NO se arregla con una pseudohinge — eso lo taparía."
                );
            }
        }
    }
}

/// Y la topología no se rompe por ningún otro lado.
///
/// Los tres modos de fallo que las construcciones descartadas producían —caras
/// de área nula, bisagras pisando el borde, pliegues colgantes— salen todos de
/// `planarize`, no del gate de Kawasaki. Que no aparezca ninguno es lo que
/// separa «el patrón está incompleto» de «el patrón está mal trazado», y este
/// proyecto prefiere lo primero.
///
/// El MST sobre todos los puntos rompía esto (unía dos pies por fuera, pegado
/// al borde) y la cadena ordenada por proyección también.
#[test]
fn lo_que_falla_falla_por_kawasaki_y_no_por_geometria_degenerada() {
    for (nombre, tree) in [
        ("estrella 6", estrella(6, 0.5)),
        ("estrella 7", estrella(7, 0.5)),
        ("estrella 8", estrella(8, 0.5)),
        ("bicho", bicho()),
    ] {
        for (i, r) in propagar(&tree).iter().enumerate() {
            if let Err(e) = r {
                assert!(
                    !matches!(e, MoleculeError::Planar(_)),
                    "{nombre} p{i}: la planarización falló ({e}). Un fallo de                      `planar` significa geometría DEGENERADA —trazos superpuestos,                      una bisagra sobre el borde—, no un patrón incompleto."
                );
            }
        }
    }
}


/// El desglose de cobertura, fijado árbol por árbol.
///
/// El barrido reduce el camino entre dos esquinas en `dh·(cot_a + cot_b)`: cada
/// una consume `dh·cot` de longitud de árbol POR SÍ SOLA. Acumular ese término
/// es avanzar sobre el árbol métrico, y `SweepCorner::depth` lo guarda.
///
/// Eso convierte la profundidad en lo que Lang dice que es —un punto del árbol,
/// no un nodo—, y es lo que permite clasificar los vértices que caen EN MEDIO de
/// una arista. La vía vieja (`tree_meeting_node`, que pide el nodo donde se
/// encuentran las hojas) solo acierta cuando el frente colapsa justo sobre un
/// nodo de ramificación.
///
/// **30 de 33, y CERO fallos de propagación**: los tres que faltan son los tres
/// `NotConvex`, que es territorio de la fractura de Lang (§5.2) — la molécula
/// universal exige convexidad y ahí no entra.
///
/// Dicho de otro modo: **todo polígono activo convexo da molécula**. El bicho y
/// la estrella de 6 salen enteros.
#[test]
fn el_desglose_de_cobertura_por_arbol() {
    let esperado = [
        ("estrella 4", 1, 1),
        ("estrella 5", 8, 8),
        ("estrella 6", 7, 7),
        ("estrella 7", 3, 5),
        ("estrella 8", 4, 5),
        ("bicho", 7, 7),
    ];
    let arboles = [
        estrella(4, 0.5),
        estrella(5, 0.5),
        estrella(6, 0.5),
        estrella(7, 0.5),
        estrella(8, 0.5),
        bicho(),
    ];
    for ((nombre, ok_esperado, total_esperado), tree) in esperado.iter().zip(arboles.iter()) {
        let r = propagar(tree);
        let ok = r.iter().filter(|x| x.is_ok()).count();
        assert_eq!(
            (ok, r.len()),
            (*ok_esperado, *total_esperado),
            "{nombre}: la cobertura se movió. Si SUBIÓ, actualiza el esperado y \
             celebra; si BAJÓ, la profundidad se está acumulando mal."
        );
    }
}

/// Lo único que impide una molécula es la CONVEXIDAD.
///
/// Es la afirmación fuerte, y la que de verdad cierra el frente: si un polígono
/// activo es convexo, la propagación le saca su crease pattern. Los únicos
/// fallos que quedan son `NotConvex`.
#[test]
fn todo_poligono_convexo_da_molecula() {
    for (nombre, tree) in [
        ("estrella 4", estrella(4, 0.5)),
        ("estrella 5", estrella(5, 0.5)),
        ("estrella 6", estrella(6, 0.5)),
        ("estrella 7", estrella(7, 0.5)),
        ("estrella 8", estrella(8, 0.5)),
        ("bicho", bicho()),
    ] {
        for (i, r) in propagar(&tree).iter().enumerate() {
            if let Err(e) = r {
                assert!(
                    matches!(e, MoleculeError::NotConvex { .. }),
                    "{nombre} p{i}: falla por algo que NO es convexidad ({e}).                      La propagación cubre todo polígono convexo; si aparece otro                      modo de fallo, se ha roto algo o hay un caso nuevo."
                );
            }
        }
    }
}
