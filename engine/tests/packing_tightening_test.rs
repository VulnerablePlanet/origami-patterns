//! ASENTAR LAS HOJAS SUELTAS: qué arregla, y qué promete a cambio.
//!
//! # El problema, medido
//!
//! `packing_search` maximiza la ESCALA. Y la escala la fijan SOLO los pares más
//! apretados: `min` sobre pares de `|p_u − p_v| / pathLength(u, v)`. Las hojas
//! que no participan en ese mínimo no le importan a la función objetivo, así que
//! se quedan donde cayeron, con holgura. Para el empaquetado eso es óptimo; para
//! el diseño es inservible, porque una hoja con menos de dos aristas no es
//! esquina de ningún polígono activo y su solapa no sale de ninguna parte.
//!
//! Papel 2×2, opciones por defecto, antes de asentar:
//!
//! | Árbol | Hojas | Caminos activos | Holguras que sobraban |
//! |---|---|---|---|
//! | estrella 5 | 5 | 4 | — |
//! | estrella 7 | 7 | **1** | 1e-4 … 3.8e-3 |
//! | estrella 8 | 8 | **1** | 3e-6 … 1.1e-3 |
//! | árbol con espina | 6 | **1** | 8.7e-4 … 5.1e-2 |
//!
//! Un camino activo entre siete hojas no parte el papel en nada. Y las holguras
//! están de dos a cuatro órdenes por encima de la tolerancia de 1e-6, así que no
//! son ruido numérico: son hojas sueltas de verdad.
//!
//! # Lo que este archivo GARANTIZA
//!
//! 1. Que asentar no baja la escala. Es la propiedad que hace la operación
//!    gratis: si bajase, estaría deshaciendo el trabajo de `packing_search`.
//! 2. Que los casos que morían en `faces` —hoja colgante, hoja aislada— dejan de
//!    morir ahí y llegan a extraer sus polígonos activos.
//!
//! Lo que NO garantiza, y conviene decirlo antes de que nadie lo suponga: que el
//! diseño termine. Los tres casos siguen fallando, ahora DENTRO de la molécula y
//! por convexidad. Mover la frontera no es cruzarla.

use engine::design::{active_polygons, tighten_free_leaves, with_boundary_stubs, DesignError};
use engine::faces::FaceError;
use engine::packing::{packing_search, SearchOptions, SquarePaper};
use engine::tree::{active_paths, max_scale, Tree, TreeEdge};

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

fn cases() -> Vec<(&'static str, Tree)> {
    vec![
        ("estrella 7", star(7, 0.5)),
        ("estrella 8", star(8, 0.5)),
        ("arbol con espina", spined_tree()),
    ]
}

/// LA PROPIEDAD que hace la operación gratis: asentar nunca baja la escala.
///
/// Se comprueba con `tree::max_scale`, que es el oráculo independiente — la
/// misma definición que maximiza `packing_search`, calculada aparte. Si asentar
/// pudiera bajarla, estaría deshaciendo el trabajo del optimizador a cambio de
/// una propiedad estructural, y eso sería un intercambio, no una reparación.
#[test]
fn settling_the_free_leaves_never_lowers_the_scale() {
    for (name, tree) in cases() {
        let paper = SquarePaper::new(PAPER).expect("papel valido");
        let pack = packing_search(&tree, &paper, &SearchOptions::default()).expect("empaqueta");
        let (scale, before) = (pack.best_found_scale(), pack.positions().to_vec());

        let after = tighten_free_leaves(&tree, &before, scale, PAPER, TOL);

        let was = max_scale(&tree, &before).expect("escala antes");
        let now = max_scale(&tree, &after).expect("escala despues");
        assert!(
            now >= was - TOL,
            "{name}: asentar bajo la escala de {was} a {now}"
        );

        // Y sigue siendo un empaquetado LEGAL: ningún par por debajo de lo que
        // el árbol exige. `active_paths` es `Err` si alguno lo viola.
        assert!(
            active_paths(&tree, &after, scale, TOL).is_ok(),
            "{name}: asentar rompio la condicion de arbol"
        );
    }
}

/// Y LO QUE ARREGLA: los tres casos que morían en `faces` con una hoja colgante
/// o aislada llegan ahora a extraer sus polígonos activos.
///
/// El test comprueba las DOS mitades —que antes fallaba ahí y que después no—
/// porque solo la segunda dejaría pasar una mejora imaginaria: si el caso nunca
/// hubiera fallado en `faces`, asentar no habría arreglado nada y el test seguiría
/// verde sin medir nada.
#[test]
fn settling_turns_dangling_leaves_into_polygon_corners() {
    for (name, tree) in cases() {
        let paper = SquarePaper::new(PAPER).expect("papel valido");
        let pack = packing_search(&tree, &paper, &SearchOptions::default()).expect("empaqueta");
        let (scale, before) = (pack.best_found_scale(), pack.positions().to_vec());

        // ANTES: hoja que no llega a ser esquina de nada.
        let (raw_tree, raw_pos) =
            with_boundary_stubs(&tree, &before, scale, PAPER, TOL).expect("stubs");
        match active_polygons(&raw_tree, &raw_pos, scale, PAPER, TOL) {
            Err(DesignError::Faces(
                FaceError::DanglingVertex(_) | FaceError::IsolatedVertex(_),
            )) => {}
            other => panic!(
                "{name}: se esperaba que SIN asentar muriera con una hoja suelta, \
                 y dio {other:?}. Si el empaquetado mejoro, este test sobra."
            ),
        }

        // DESPUÉS: los polígonos salen.
        let after = tighten_free_leaves(&tree, &before, scale, PAPER, TOL);
        let (ext, pos) = with_boundary_stubs(&tree, &after, scale, PAPER, TOL).expect("stubs");
        let polygons = active_polygons(&ext, &pos, scale, PAPER, TOL)
            .unwrap_or_else(|e| panic!("{name}: tras asentar deberia haber poligonos: {e:?}"));
        assert!(
            !polygons.is_empty(),
            "{name}: tras asentar la lista de poligonos no puede estar vacia"
        );
    }
}
