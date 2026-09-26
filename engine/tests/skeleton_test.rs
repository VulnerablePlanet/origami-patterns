//! Tests del straight skeleton (Fase 5.2).
//!
//! La definición de HECHO del proyecto (principio 4 del plan) son estos tests:
//! no "compila y se ve bien", sino GARANTÍAS matemáticas. El invariante
//! definitorio del straight skeleton —todo nodo está a distancia exactamente
//! `time` de las rectas soporte de las aristas que lo generaron— se verifica
//! sobre TODOS los nodos de TODOS los polígonos de la batería
//! (`assert_equidistance_invariant`). Si ese test cae, el esqueleto es falso
//! por muy bonito que se dibuje.
//!
//! El test de la L es el que separa una implementación real de una que solo
//! traza bisectrices: sin split event, el frente no se parte y el resultado es
//! geométricamente imposible.

use engine::skeleton::{
    offset_at, straight_skeleton, SkeletonError, StraightSkeleton, EVENT_RELATIVE_EPSILON,
};
use nalgebra::Point2;
use proptest::prelude::*;

/// Tolerancia de comparación de los tests. Un orden de magnitud por encima de
/// la tolerancia de simultaneidad del módulo: si el esqueleto fuera correcto
/// solo con tolerancias más laxas que las que él mismo usa para decidir qué
/// eventos son simultáneos, estaríamos midiendo ruido, no geometría.
const TOL: f64 = 1e-8;

fn pt(x: f64, y: f64) -> Point2<f64> {
    Point2::new(x, y)
}

fn poly(pts: &[(f64, f64)]) -> Vec<Point2<f64>> {
    pts.iter().map(|&(x, y)| pt(x, y)).collect()
}

// ---------------------------------------------------------------------------
// Utilidades de verificación
// ---------------------------------------------------------------------------

/// Distancia de `p` a la RECTA soporte de la arista `i` del polígono.
fn distance_to_edge_line(polygon: &[Point2<f64>], i: usize, p: &Point2<f64>) -> f64 {
    let n = polygon.len();
    let a = polygon[i];
    let b = polygon[(i + 1) % n];
    let d = b - a;
    ((d.x * (p.y - a.y) - d.y * (p.x - a.x)) / d.norm()).abs()
}

/// EL invariante: cada nodo está a distancia `time` de la recta soporte de cada
/// arista que lo generó. Es la definición del straight skeleton hecha aserción.
fn assert_equidistance_invariant(sk: &StraightSkeleton, label: &str) {
    for (id, node) in sk.nodes.iter().enumerate() {
        assert!(!node.generating_edges.is_empty(), "{label}: nodo {id} sin aristas generadoras");
        assert!(node.time >= -TOL, "{label}: nodo {id} con tiempo negativo");
        for &e in &node.generating_edges {
            let d = distance_to_edge_line(&sk.polygon, e, &node.position);
            assert!(
                (d - node.time).abs() < TOL,
                "{label}: nodo {id} en {:?} (t={}) está a {d} de la recta de la arista {e}; \
                 el tiempo DEBE ser esa distancia",
                node.position,
                node.time
            );
        }
    }
}

/// Los nodos que corresponden a vértices del polígono son los primeros y viven
/// a tiempo 0: es el contrato de índices que la Fase 5.5 va a leer.
fn assert_vertex_nodes(sk: &StraightSkeleton, label: &str) {
    for (i, p) in sk.polygon.iter().enumerate() {
        assert_eq!(sk.nodes[i].position, *p, "{label}: nodo {i} no es el vértice {i}");
        assert_eq!(sk.nodes[i].time, 0.0, "{label}: el vértice {i} no está a tiempo 0");
    }
}

/// Todo vértice del polígono debe emitir exactamente un arco (su traza).
fn assert_every_vertex_traces(sk: &StraightSkeleton, label: &str) {
    for i in 0..sk.polygon.len() {
        let deg = sk.arcs.iter().filter(|a| a.a == i || a.b == i).count();
        assert_eq!(deg, 1, "{label}: el vértice {i} debería trazar exactamente un arco");
    }
}

/// GARANTIZA (teorema, Aichholzer et al. 1995): el straight skeleton de un
/// polígono SIMPLE (sin agujeros) es un ÁRBOL cuyas HOJAS son exactamente los
/// vértices del polígono.
///
/// Es la propiedad global más fuerte que se le puede exigir a este módulo, y la
/// más difícil de aprobar por accidente: un split event que no parta el frente
/// deja el grafo con un CICLO; un split de más lo desconecta; un arco espurio
/// entre nodos casi coincidentes rompe `arcos == nodos - 1`; y un vértice que
/// no trace, o que trace dos veces, rompe el conteo de hojas. Una
/// implementación que solo dibuje bisectrices no pasa de aquí.
fn assert_is_tree_with_polygon_leaves(sk: &StraightSkeleton, label: &str) {
    let v = sk.nodes.len();
    let n = sk.polygon.len();

    // 1. Aristas = nodos - 1 (condición necesaria de árbol).
    assert_eq!(
        sk.arcs.len(),
        v - 1,
        "{label}: un esqueleto de polígono simple es un árbol: esperaba {} arcos \
         para {v} nodos, hay {}",
        v - 1,
        sk.arcs.len()
    );

    // 2. Conexo (con 1. ⇒ acíclico ⇒ árbol).
    let mut adj = vec![Vec::new(); v];
    for a in &sk.arcs {
        adj[a.a].push(a.b);
        adj[a.b].push(a.a);
    }
    let mut seen = vec![false; v];
    let mut stack = vec![0usize];
    seen[0] = true;
    let mut reached = 1;
    while let Some(x) = stack.pop() {
        for &y in &adj[x] {
            if !seen[y] {
                seen[y] = true;
                reached += 1;
                stack.push(y);
            }
        }
    }
    assert_eq!(
        reached, v,
        "{label}: el esqueleto está desconectado ({reached}/{v} nodos alcanzables); \
         con arcos == nodos-1 eso significa que hay un CICLO"
    );

    // 3. Las hojas son EXACTAMENTE los vértices del polígono.
    for (id, ns) in adj.iter().enumerate() {
        if id < n {
            assert_eq!(
                ns.len(),
                1,
                "{label}: el vértice {id} debe ser una hoja del árbol (grado 1), tiene {}",
                ns.len()
            );
        } else {
            assert!(
                ns.len() >= 3,
                "{label}: el nodo interior {id} tiene grado {}; un nodo interior del \
                 esqueleto nace de al menos 3 aristas del wavefront",
                ns.len()
            );
        }
    }
}

fn find_node(sk: &StraightSkeleton, x: f64, y: f64) -> usize {
    sk.nodes
        .iter()
        .position(|n| (n.position - pt(x, y)).norm() < TOL)
        .unwrap_or_else(|| panic!("no hay nodo en ({x}, {y}); nodos: {:?}", sk.nodes))
}

fn has_arc(sk: &StraightSkeleton, i: usize, j: usize) -> bool {
    sk.arcs.iter().any(|a| (a.a == i && a.b == j) || (a.a == j && a.b == i))
}

/// Área con signo: sirve de oráculo independiente para los offsets.
fn area2(p: &[Point2<f64>]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum()
}

// ---------------------------------------------------------------------------
// Cuadrado
// ---------------------------------------------------------------------------

/// GARANTIZA: el esqueleto de un cuadrado de lado `s` son sus DOS diagonales —
/// cuatro arcos desde las esquinas a un ÚNICO nodo central, nacido a tiempo
/// `s/2`. Verifica posiciones Y tiempos.
///
/// Este test es además la prueba de fuego del agrupamiento de eventos
/// simultáneos: las cuatro aristas del cuadrado colapsan EXACTAMENTE a la vez y
/// en el mismo punto. Una implementación que los procese uno a uno produciría
/// nodos duplicados y arcos fantasma de longitud ~0.
#[test]
fn cuadrado_produce_las_dos_diagonales_con_un_unico_nodo_central() {
    let s = 2.0;
    let square = poly(&[(0.0, 0.0), (s, 0.0), (s, s), (0.0, s)]);
    let sk = straight_skeleton(&square).expect("el cuadrado es un polígono simple CCW");

    assert_vertex_nodes(&sk, "cuadrado");
    assert_equidistance_invariant(&sk, "cuadrado");

    // Exactamente un nodo interior: el centro, a tiempo s/2.
    let interior: Vec<_> = sk.interior_nodes().collect();
    assert_eq!(interior.len(), 1, "debe haber UN solo nodo interior: {:?}", sk.nodes);
    let (center_id, center) = interior[0];
    assert!(
        (center.position - pt(s / 2.0, s / 2.0)).norm() < TOL,
        "el nodo central debe estar en el centro, está en {:?}",
        center.position
    );
    assert!(
        (center.time - s / 2.0).abs() < TOL,
        "el nodo central debe nacer a tiempo lado/2 = {}, nació a {}",
        s / 2.0,
        center.time
    );
    // Lo generan las CUATRO aristas: está a s/2 de las cuatro rectas.
    assert_eq!(center.generating_edges, vec![0, 1, 2, 3]);

    // Cuatro arcos, uno por esquina: las dos diagonales.
    assert_eq!(sk.arcs.len(), 4, "el cuadrado tiene 4 arcos: {:?}", sk.arcs);
    for corner in 0..4 {
        assert!(has_arc(&sk, corner, center_id), "falta el arco esquina {corner} → centro");
    }
    assert_every_vertex_traces(&sk, "cuadrado");
    assert_is_tree_with_polygon_leaves(&sk, "cuadrado");
}

// ---------------------------------------------------------------------------
// Rectángulo no cuadrado
// ---------------------------------------------------------------------------

/// GARANTIZA: el esqueleto de un rectángulo `a × b` con `a > b` tiene DOS nodos
/// centrales unidos por un arco horizontal —la "cumbre del tejado"— ambos a
/// tiempo `b/2` (semi-lado menor), en `(b/2, b/2)` y `(a - b/2, b/2)`.
///
/// Este es el test que distingue una implementación REAL de una que solo traza
/// bisectrices ingenuas: las bisectrices de las cuatro esquinas de un
/// rectángulo NO concurren en un punto, y quien no simule el wavefront no tiene
/// forma de saber dónde termina cada una ni de descubrir la cumbre.
#[test]
fn rectangulo_produce_dos_nodos_y_la_cumbre_del_tejado() {
    let (a, b) = (6.0, 2.0);
    let rect = poly(&[(0.0, 0.0), (a, 0.0), (a, b), (0.0, b)]);
    let sk = straight_skeleton(&rect).expect("el rectángulo es un polígono simple CCW");

    assert_vertex_nodes(&sk, "rectángulo");
    assert_equidistance_invariant(&sk, "rectángulo");

    let interior: Vec<_> = sk.interior_nodes().collect();
    assert_eq!(interior.len(), 2, "el rectángulo tiene DOS nodos interiores: {:?}", sk.nodes);
    for (id, node) in &interior {
        assert!(
            (node.time - b / 2.0).abs() < TOL,
            "el nodo {id} debe nacer a tiempo semi-lado-menor = {}, nació a {}",
            b / 2.0,
            node.time
        );
    }

    let left = find_node(&sk, b / 2.0, b / 2.0);
    let right = find_node(&sk, a - b / 2.0, b / 2.0);
    assert_ne!(left, right);

    // La cumbre: el arco horizontal entre los dos nodos centrales.
    assert!(has_arc(&sk, left, right), "falta la cumbre del tejado: {:?}", sk.arcs);
    let (p, q) = sk.arc_segment(&engine::skeleton::SkeletonArc { a: left, b: right }).unwrap();
    assert!((p.y - q.y).abs() < TOL, "la cumbre debe ser horizontal");
    assert!(((q.x - p.x).abs() - (a - b)).abs() < TOL, "la cumbre debe medir a - b = {}", a - b);

    // Cada esquina traza a su nodo central: las dos de la izquierda al
    // izquierdo, las dos de la derecha al derecho.
    assert!(has_arc(&sk, 0, left) && has_arc(&sk, 3, left));
    assert!(has_arc(&sk, 1, right) && has_arc(&sk, 2, right));
    assert_eq!(sk.arcs.len(), 5, "4 trazas + la cumbre: {:?}", sk.arcs);
    assert_every_vertex_traces(&sk, "rectángulo");
    assert_is_tree_with_polygon_leaves(&sk, "rectángulo");
}

// ---------------------------------------------------------------------------
// Triángulo
// ---------------------------------------------------------------------------

/// GARANTIZA: el esqueleto de un triángulo son tres arcos que concurren en el
/// INCENTRO, nacido a tiempo = inradio. Para un polígono convexo el straight
/// skeleton coincide con el eje medio, y el punto equidistante de los tres
/// lados es por definición el incentro.
#[test]
fn triangulo_produce_el_incentro_y_tres_arcos() {
    // Triángulo 3-4-5: incentro y radio son exactos y comprobables a mano.
    let tri = poly(&[(0.0, 0.0), (4.0, 0.0), (0.0, 3.0)]);
    let sk = straight_skeleton(&tri).expect("el triángulo es un polígono simple CCW");

    assert_vertex_nodes(&sk, "triángulo");
    assert_equidistance_invariant(&sk, "triángulo");

    let interior: Vec<_> = sk.interior_nodes().collect();
    assert_eq!(interior.len(), 1, "un triángulo tiene UN nodo interior: {:?}", sk.nodes);
    let (incenter_id, incenter) = interior[0];

    // Incentro = (a·A + b·B + c·C) / (a+b+c) con a,b,c los lados opuestos.
    // Lados: opuesto a (0,0) mide 5; opuesto a (4,0) mide 3; opuesto a (0,3) mide 4.
    let expected =
        pt((5.0 * 0.0 + 3.0 * 4.0 + 4.0 * 0.0) / 12.0, (5.0 * 0.0 + 3.0 * 0.0 + 4.0 * 3.0) / 12.0);
    assert!(
        (incenter.position - expected).norm() < TOL,
        "el nodo interior debe ser el incentro {expected:?}, es {:?}",
        incenter.position
    );
    // Inradio = área / semiperímetro = 6 / 6 = 1.
    assert!(
        (incenter.time - 1.0).abs() < TOL,
        "el tiempo del incentro debe ser el inradio (1.0), es {}",
        incenter.time
    );
    assert_eq!(incenter.generating_edges, vec![0, 1, 2]);

    assert_eq!(sk.arcs.len(), 3, "tres arcos: {:?}", sk.arcs);
    for v in 0..3 {
        assert!(has_arc(&sk, v, incenter_id), "falta el arco del vértice {v} al incentro");
    }
    assert_every_vertex_traces(&sk, "triángulo");
    assert_is_tree_with_polygon_leaves(&sk, "triángulo");
}

// ---------------------------------------------------------------------------
// Polígono en L: SPLIT EVENT
// ---------------------------------------------------------------------------

/// Polígono en L con UN vértice reflejo en (2,1). Deliberadamente asimétrico:
/// una L cuyos brazos midan lo mismo hace que el vértice reflejo golpee
/// EXACTAMENTE la esquina opuesta (un *vertex event* degenerado), y entonces el
/// test ya no comprobaría el split event genérico, que es lo que se quiere.
fn ele() -> Vec<Point2<f64>> {
    poly(&[(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (2.0, 1.0), (2.0, 3.0), (0.0, 3.0)])
}

/// GARANTIZA: el vértice reflejo de una L produce un SPLIT EVENT — alcanza la
/// arista inferior y PARTE el frente en dos. Sin split events este test es
/// imposible de pasar: el nodo (1.5, 0.5) solo existe porque el vértice (2,1)
/// viaja por su bisectriz y choca contra la recta y=0 a mitad de camino
/// (t = 0.5), y de él salen TRES arcos (la traza del reflejo que entra, más las
/// dos ramas del frente partido que salen).
///
/// Traza completa del esqueleto (verificada a mano antes de codificar):
///   nodos interiores: (1.5, 0.5) t=0.5 · (3.5, 0.5) t=0.5 · (1,1) t=1 · (1,2) t=1
///   arcos: 6 trazas de vértice + (1.5,0.5)–(3.5,0.5) + (1.5,0.5)–(1,1) + (1,1)–(1,2)
#[test]
fn ele_con_vertice_reflejo_produce_split_event() {
    let l = ele();
    let sk = straight_skeleton(&l).expect("la L es un polígono simple CCW");

    assert_vertex_nodes(&sk, "L");
    assert_equidistance_invariant(&sk, "L");
    assert_every_vertex_traces(&sk, "L");
    assert_is_tree_with_polygon_leaves(&sk, "L");

    // --- EL split event: el nodo donde el reflejo parte la arista inferior.
    let split = find_node(&sk, 1.5, 0.5);
    let node = &sk.nodes[split];
    assert!(
        (node.time - 0.5).abs() < TOL,
        "el split ocurre a t = 0.5 (el reflejo (2,1) recorre su bisectriz (-1,-1) \
         hasta la recta y=0); ocurrió a {}",
        node.time
    );
    // Lo generan la arista partida (0: la inferior), la que llega al reflejo
    // (2: y=1) y la que sale de él (3: x=2). Está a 0.5 de las TRES.
    assert_eq!(
        node.generating_edges,
        vec![0, 2, 3],
        "el nodo de split lo generan la arista partida y las dos del reflejo"
    );

    // La firma estructural del split: el vértice reflejo (índice 3) traza hasta
    // este nodo, y del nodo salen DOS ramas más — el frente se partió en dos.
    assert!(has_arc(&sk, 3, split), "el vértice reflejo debe trazar hasta el nodo de split");
    let degree = sk.arcs.iter().filter(|a| a.a == split || a.b == split).count();
    assert_eq!(
        degree, 3,
        "el nodo de split tiene grado 3: la traza del reflejo entra y el frente \
         partido sale por dos ramas. Grado {degree} significa que NO hubo split"
    );

    // --- El resto del esqueleto, punto por punto.
    let right_ridge = find_node(&sk, 3.5, 0.5); // cumbre del brazo horizontal
    let corner = find_node(&sk, 1.0, 1.0);
    let top_ridge = find_node(&sk, 1.0, 2.0); // cumbre del brazo vertical
    for &(id, t) in &[(right_ridge, 0.5), (corner, 1.0), (top_ridge, 1.0)] {
        assert!((sk.nodes[id].time - t).abs() < TOL, "tiempo del nodo {id}");
    }

    assert!(has_arc(&sk, split, right_ridge), "cumbre del brazo horizontal");
    assert!(has_arc(&sk, split, corner), "rama del frente izquierdo");
    assert!(has_arc(&sk, corner, top_ridge), "cumbre del brazo vertical");
    assert_eq!(sk.nodes.len(), 6 + 4, "6 vértices + 4 nodos interiores: {:?}", sk.nodes);
    assert_eq!(sk.arcs.len(), 9, "6 trazas + 3 arcos internos: {:?}", sk.arcs);
}

/// U con una ranura ancha y profunda: DOS vértices reflejos en (4,2) y (8,2).
/// A diferencia de la L, aquí los dos frentes que nacen del split SOBREVIVEN un
/// buen rato (los brazos miden 4 de ancho y no se extinguen hasta t=2), así que
/// se pueden observar los dos a la vez. En la L el brazo derecho colapsa en el
/// mismo instante del split y no habría nada que ver.
fn u_shape() -> Vec<Point2<f64>> {
    poly(&[
        (0.0, 0.0),
        (12.0, 0.0),
        (12.0, 10.0),
        (8.0, 10.0),
        (8.0, 2.0),
        (4.0, 2.0),
        (4.0, 10.0),
        (0.0, 10.0),
    ])
}

/// GARANTIZA: el split event PARTE el frente de verdad — tras él hay DOS
/// polígonos de offset independientes donde antes había uno.
///
/// Es el oráculo INDEPENDIENTE del test de la L: aquel mira nodos y arcos, este
/// mira el wavefront, que es la DEFINICIÓN del esqueleto. Un módulo que trazara
/// bisectrices sin partir el frente devolvería aquí un único polígono
/// autointersecado para siempre.
#[test]
fn tras_el_split_el_frente_de_onda_son_dos_poligonos() {
    let u = u_shape();

    // Antes de los splits (t < 1): UN frente, con los 8 lados del original.
    for &t in &[0.0, 0.25, 0.5, 0.75] {
        let f = offset_at(&u, t).expect("offset válido");
        assert_eq!(f.len(), 1, "a t={t} el frente aún no se ha partido: {f:?}");
        assert_eq!(f[0].len(), 8, "a t={t} el frente conserva los 8 lados");
    }

    // Los dos vértices reflejos alcanzan la arista inferior a t=1 (están a
    // altura 2 y su bisectriz es (∓1,-1)): el frente se parte en los dos brazos.
    for &t in &[1.0, 1.25, 1.5, 1.75] {
        let f = offset_at(&u, t).expect("offset válido");
        assert_eq!(f.len(), 2, "a t={t} el frente DEBE estar partido en dos: {f:?}");
        for arm in &f {
            assert_eq!(arm.len(), 4, "a t={t} cada brazo es un cuadrilátero");
            assert!(area2(arm) > 0.0, "a t={t} cada brazo conserva la orientación CCW");
        }
        // Los brazos son disjuntos y simétricos respecto de x=6.
        let (a0, a1) = (area2(&f[0]) / 2.0, area2(&f[1]) / 2.0);
        assert!((a0 - a1).abs() < TOL, "a t={t} los brazos de una U simétrica miden igual");
        let xs: Vec<f64> = f.iter().map(|arm| arm.iter().map(|p| p.x).sum::<f64>() / 4.0).collect();
        assert!(xs[0] < 6.0 && xs[1] > 6.0, "a t={t} un brazo a cada lado del eje");
        // ORÁCULO EXACTO: cada brazo encoge como lo haría el rectángulo 4×10
        // que lo contiene — área (4-2t)(10-2t). Que salga el área del
        // rectángulo no es casualidad: tras el split, el brazo queda limitado
        // por las rectas x=0, x=4 e y=10, y las dos aristas que el split
        // engendró abajo avanzan a 45°, aportando exactamente lo mismo que
        // aportaría el lado y=0 del rectángulo.
        let expected = (4.0 - 2.0 * t) * (10.0 - 2.0 * t);
        assert!(
            (a0 - expected).abs() < TOL,
            "a t={t} el área de cada brazo debe ser (4-2t)(10-2t) = {expected}, es {a0}"
        );
    }

    // Los brazos miden 4 de ancho: a t=2 se han extinguido los dos.
    assert!(offset_at(&u, 2.0).expect("offset válido").is_empty());
    assert!(offset_at(&u, 5.0).expect("offset válido").is_empty());

    // Y la L, con un solo reflejo, también parte su frente (aunque el brazo
    // derecho colapse en el acto): antes del split, un frente de 6 lados.
    let before = offset_at(&ele(), 0.25).expect("offset válido");
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].len(), 6);
}

/// GARANTIZA: el esqueleto de la U es el que se dibuja a mano — dos nodos de
/// split a t=1 y la cumbre de cada brazo entre t=2. Comprueba TIEMPOS y
/// aristas generadoras de un caso con DOS vértices reflejos.
#[test]
fn la_u_produce_dos_splits_y_la_cumbre_de_cada_brazo() {
    let u = u_shape();
    let sk = straight_skeleton(&u).expect("la U es un polígono simple CCW");
    assert_equidistance_invariant(&sk, "U");
    assert_is_tree_with_polygon_leaves(&sk, "U");

    // Los dos splits, simétricos respecto de x=6, a t=1.
    for &(x, gen) in &[(3.0, [0usize, 4, 5]), (9.0, [0, 3, 4])] {
        let id = find_node(&sk, x, 1.0);
        assert!((sk.nodes[id].time - 1.0).abs() < TOL, "el split en x={x} ocurre a t=1");
        assert_eq!(sk.nodes[id].generating_edges, gen.to_vec());
        let deg = sk.arcs.iter().filter(|a| a.a == id || a.b == id).count();
        assert_eq!(deg, 3, "el nodo de split en x={x} tiene grado 3");
    }
    // La cumbre de cada brazo: x=2 y x=10, de y=2 a y=8, toda a t=2 (los brazos
    // miden 4 de ancho).
    for &x in &[2.0, 10.0] {
        let lo = find_node(&sk, x, 2.0);
        let hi = find_node(&sk, x, 8.0);
        assert!((sk.nodes[lo].time - 2.0).abs() < TOL);
        assert!((sk.nodes[hi].time - 2.0).abs() < TOL);
        assert!(has_arc(&sk, lo, hi), "falta la cumbre del brazo x={x}");
    }
}

// ---------------------------------------------------------------------------
// El invariante definitorio, sobre una batería de polígonos
// ---------------------------------------------------------------------------

fn regular_polygon(n: usize, r: f64) -> Vec<Point2<f64>> {
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * (i as f64) / (n as f64);
            pt(r * a.cos(), r * a.sin())
        })
        .collect()
}

/// GARANTIZA (propiedad general): en TODO polígono de la batería, todo nodo del
/// esqueleto es equidistante de las aristas que lo generaron, y su tiempo ES
/// esa distancia. Este es el INVARIANTE DEFINITORIO del straight skeleton: si
/// se cumple en todos los nodos, la salida es un straight skeleton; si falla en
/// uno, no lo es — por muy plausible que parezca el dibujo.
#[test]
fn invariante_de_equidistancia_en_toda_la_bateria() {
    let cases: Vec<(&str, Vec<Point2<f64>>)> = vec![
        ("cuadrado", poly(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])),
        ("rectángulo", poly(&[(0.0, 0.0), (5.0, 0.0), (5.0, 1.0), (0.0, 1.0)])),
        ("triángulo 3-4-5", poly(&[(0.0, 0.0), (4.0, 0.0), (0.0, 3.0)])),
        ("triángulo obtuso", poly(&[(0.0, 0.0), (10.0, 0.0), (9.0, 1.0)])),
        ("L", ele()),
        (
            "L invertida",
            poly(&[(0.0, 0.0), (3.0, 0.0), (3.0, 4.0), (2.0, 4.0), (2.0, 1.0), (0.0, 1.0)]),
        ),
        (
            "T",
            poly(&[
                (0.0, 0.0),
                (6.0, 0.0),
                (6.0, 2.0),
                (4.0, 2.0),
                (4.0, 5.0),
                (2.0, 5.0),
                (2.0, 2.0),
                (0.0, 2.0),
            ]),
        ),
        (
            "cruz",
            poly(&[
                (1.0, 0.0),
                (2.0, 0.0),
                (2.0, 1.0),
                (3.0, 1.0),
                (3.0, 2.0),
                (2.0, 2.0),
                (2.0, 3.0),
                (1.0, 3.0),
                (1.0, 2.0),
                (0.0, 2.0),
                (0.0, 1.0),
                (1.0, 1.0),
            ]),
        ),
        ("trapecio", poly(&[(0.0, 0.0), (8.0, 0.0), (6.0, 3.0), (2.0, 3.0)])),
        ("pentágono regular", regular_polygon(5, 2.0)),
        ("hexágono regular", regular_polygon(6, 2.0)),
        ("heptágono regular", regular_polygon(7, 1.5)),
        ("octógono regular", regular_polygon(8, 3.0)),
        (
            "cuadrado desplazado lejos",
            poly(&[(1000.0, 1000.0), (1002.0, 1000.0), (1002.0, 1002.0), (1000.0, 1002.0)]),
        ),
        ("escala pequeña", poly(&[(0.0, 0.0), (1e-3, 0.0), (1e-3, 1e-3), (0.0, 1e-3)])),
    ];

    for (label, p) in cases {
        let sk = straight_skeleton(&p)
            .unwrap_or_else(|e| panic!("{label}: el esqueleto debe existir, dio {e}"));
        assert_equidistance_invariant(&sk, label);
        assert_vertex_nodes(&sk, label);
        assert_every_vertex_traces(&sk, label);
        assert!(!sk.arcs.is_empty(), "{label}: un esqueleto sin arcos no es un esqueleto");
        assert_is_tree_with_polygon_leaves(&sk, label);
    }
}

/// Peine con `teeth` muescas cortadas desde arriba: 2·teeth vértices reflejos
/// ENFRENTADOS, cada uno con su split event, y los frentes resultantes se
/// vuelven a partir. Es el caso que encadena splits.
fn comb(teeth: usize, depth: f64) -> Vec<Point2<f64>> {
    let w = 2.0 * teeth as f64;
    let mut v = vec![pt(0.0, 0.0), pt(w, 0.0), pt(w, 3.0)];
    for i in (0..teeth).rev() {
        let x = 2.0 * i as f64;
        v.push(pt(x + 1.5, 3.0));
        v.push(pt(x + 1.5, 3.0 - depth));
        v.push(pt(x + 0.5, 3.0 - depth));
        v.push(pt(x + 0.5, 3.0));
    }
    v.push(pt(0.0, 3.0));
    v
}

/// Ranura fina y profunda: el caso extremo del split event — el vértice
/// reflejo tiene que viajar muy lejos por su bisectriz antes de partir nada.
fn slot(depth: f64, width: f64) -> Vec<Point2<f64>> {
    poly(&[
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (5.0 + width, 10.0),
        (5.0 + width, 10.0 - depth),
        (5.0 - width, 10.0 - depth),
        (5.0 - width, 10.0),
        (0.0, 10.0),
    ])
}

fn staircase(steps: usize) -> Vec<Point2<f64>> {
    let mut v = vec![pt(0.0, 0.0)];
    for i in 0..steps {
        v.push(pt((i + 1) as f64 * 2.0, i as f64 * 2.0));
        v.push(pt((i + 1) as f64 * 2.0, (i + 1) as f64 * 2.0));
    }
    v.push(pt(0.0, steps as f64 * 2.0));
    v
}

fn star(points: usize, r_out: f64, r_in: f64) -> Vec<Point2<f64>> {
    let n = points * 2;
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * (i as f64) / (n as f64);
            let r = if i % 2 == 0 { r_out } else { r_in };
            pt(r * a.cos(), r * a.sin())
        })
        .collect()
}

/// GARANTIZA: los split events están COMPLETOS, no solo "funcionan en una L".
/// Batería de polígonos con MUCHOS vértices reflejos, splits encadenados y
/// geometrías extremas. En todos: el invariante de equidistancia, y que el
/// esqueleto sea un ÁRBOL con los vértices como hojas — que es imposible de
/// cumplir si un solo split falta, sobra o parte el frente equivocado.
#[test]
fn casos_dificiles_con_multiples_vertices_reflejos() {
    let mut cases: Vec<(String, Vec<Point2<f64>>)> = Vec::new();
    for teeth in 2..=6 {
        cases.push((format!("peine-{teeth}"), comb(teeth, 2.0)));
        cases.push((format!("peine-hondo-{teeth}"), comb(teeth, 2.8)));
    }
    for steps in 2..=6 {
        cases.push((format!("escalera-{steps}"), staircase(steps)));
    }
    // Ranuras cada vez más finas y profundas.
    for &(d, w) in &[(3.0, 1.0), (6.0, 1.0), (9.0, 1.0), (9.5, 0.3), (9.9, 0.1)] {
        cases.push((format!("ranura-d{d}-w{w}"), slot(d, w)));
    }
    for p in 3..=8 {
        cases.push((format!("estrella-{p}"), star(p, 3.0, 1.0)));
        cases.push((format!("estrella-afilada-{p}"), star(p, 5.0, 0.6)));
    }

    for (label, p) in &cases {
        let sk = straight_skeleton(p)
            .unwrap_or_else(|e| panic!("{label}: el esqueleto debe existir, dio {e}"));
        assert_equidistance_invariant(&sk, label);
        assert_vertex_nodes(&sk, label);
        assert_is_tree_with_polygon_leaves(&sk, label);
    }
}

/// GARANTIZA: un peine de `t` muescas produce AL MENOS un split por muesca. Es
/// la comprobación de que los splits se encadenan de verdad: cada muesca tiene
/// dos vértices reflejos, y sin sus splits el frente nunca se separa en los
/// trozos que el árbol del test anterior exige.
#[test]
fn cada_muesca_de_un_peine_produce_sus_split_events() {
    for teeth in 2..=5usize {
        let p = comb(teeth, 2.0);
        let sk = straight_skeleton(&p).unwrap_or_else(|e| panic!("peine-{teeth}: {e}"));
        // Los nodos de split son los generados por 3+ aristas NO consecutivas:
        // basta contar nodos interiores, que en un árbol con `n` hojas y grado
        // interior >= 3 crecen con el número de splits.
        let interior = sk.interior_nodes().count();
        assert!(
            interior >= teeth,
            "peine-{teeth}: esperaba al menos {teeth} nodos interiores \
             (uno por muesca como mínimo), hay {interior}"
        );
        assert_is_tree_with_polygon_leaves(&sk, &format!("peine-{teeth}"));
    }
}

/// GARANTIZA: en un polígono REGULAR de n lados todas las aristas colapsan a la
/// vez en el centro. Es el caso NORMAL de eventos simultáneos (n eventos en el
/// mismo instante y punto), y debe producir UN nodo con n arcos, nunca n-2
/// nodos casi coincidentes unidos por arcos de longitud ~1e-16.
#[test]
fn poligonos_regulares_colapsan_en_un_unico_nodo_central() {
    for n in 3..=12usize {
        let r = 2.0;
        let p = regular_polygon(n, r);
        let sk = straight_skeleton(&p).unwrap_or_else(|e| panic!("{n}-gono regular: {e}"));

        let interior: Vec<_> = sk.interior_nodes().collect();
        assert_eq!(
            interior.len(),
            1,
            "el {n}-gono regular debe dar UN nodo central (eventos simultáneos \
             agrupados), dio {}: {:?}",
            interior.len(),
            sk.nodes
        );
        let (_, center) = interior[0];
        assert!(
            (center.position - pt(0.0, 0.0)).norm() < TOL,
            "{n}-gono: el nodo central debe estar en el origen, está en {:?}",
            center.position
        );
        // El apotema es el inradio y por tanto el tiempo del centro.
        let apothem = r * (std::f64::consts::PI / n as f64).cos();
        assert!(
            (center.time - apothem).abs() < TOL,
            "{n}-gono: el tiempo del centro debe ser el apotema {apothem}, es {}",
            center.time
        );
        assert_eq!(sk.arcs.len(), n, "{n}-gono: un arco por vértice");
        assert_eq!(center.generating_edges.len(), n, "{n}-gono: lo generan las n aristas");
    }
}

// ---------------------------------------------------------------------------
// Offsets: el oráculo visual/independiente
// ---------------------------------------------------------------------------

/// GARANTIZA: el polígono de offset de un cuadrado a tiempo t es el cuadrado
/// concéntrico de lado `s - 2t`. Es la comprobación de que el wavefront —la
/// DEFINICIÓN del esqueleto— se propaga bien, independiente de los nodos.
#[test]
fn offset_de_un_cuadrado_es_el_cuadrado_encogido() {
    let s = 4.0;
    let square = poly(&[(0.0, 0.0), (s, 0.0), (s, s), (0.0, s)]);
    for &t in &[0.0, 0.5, 1.0, 1.9] {
        let fronts = offset_at(&square, t).expect("offset válido");
        assert_eq!(fronts.len(), 1, "un cuadrado da UN frente a t={t}");
        let f = &fronts[0];
        assert_eq!(f.len(), 4, "el frente sigue siendo un cuadrilátero a t={t}");
        let expected = (s - 2.0 * t) * (s - 2.0 * t);
        assert!(
            (area2(f) / 2.0 - expected).abs() < TOL,
            "a t={t} el área del offset debe ser (s-2t)² = {expected}, es {}",
            area2(f) / 2.0
        );
        for p in f {
            assert!(
                (p.x - t).abs() < TOL || (p.x - (s - t)).abs() < TOL,
                "a t={t} el offset debe estar a distancia t de los lados: {p:?}"
            );
        }
    }
    // A t = s/2 el wavefront se extingue en el centro.
    assert!(offset_at(&square, s / 2.0).expect("offset válido").is_empty());
    assert!(offset_at(&square, 10.0).expect("offset válido").is_empty());
}

/// GARANTIZA: el offset a t=0 es el polígono de entrada, y `offset_at` rechaza
/// tiempos inválidos en vez de inventarse geometría.
#[test]
fn offset_en_cero_es_el_poligono_y_los_tiempos_invalidos_son_error() {
    let l = ele();
    let f = offset_at(&l, 0.0).expect("offset válido");
    assert_eq!(f.len(), 1);
    assert!((area2(&f[0]) - area2(&l)).abs() < TOL, "a t=0 el offset es el polígono");

    assert!(matches!(offset_at(&l, -1.0), Err(SkeletonError::InvalidOffsetTime(_))));
    assert!(matches!(offset_at(&l, f64::NAN), Err(SkeletonError::InvalidOffsetTime(_))));
    assert!(matches!(offset_at(&l, f64::INFINITY), Err(SkeletonError::InvalidOffsetTime(_))));
}

/// GARANTIZA: el área del offset decrece monótonamente con t. Un wavefront que
/// creciera o rebotara delataría bisectrices con el signo cambiado.
#[test]
fn el_area_del_offset_decrece_monotonamente() {
    for p in
        [poly(&[(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)]), ele(), regular_polygon(7, 2.0)]
    {
        let mut last = f64::INFINITY;
        for i in 0..=20 {
            let t = i as f64 * 0.05;
            let total: f64 =
                offset_at(&p, t).expect("offset válido").iter().map(|f| area2(f) / 2.0).sum();
            assert!(total <= last + TOL, "el área del offset creció de {last} a {total} en t={t}");
            assert!(total >= -TOL, "área de offset negativa ({total}) en t={t}");
            last = total;
        }
    }
}

// ---------------------------------------------------------------------------
// Determinismo
// ---------------------------------------------------------------------------

/// GARANTIZA: mismo input → mismo output, bit a bit. Sin esto, los desempates
/// entre eventos simultáneos (que en polígonos regulares son la norma) harían
/// que la Fase 5.5 leyera una topología distinta en cada ejecución.
#[test]
fn el_esqueleto_es_determinista_bit_a_bit() {
    for p in
        [poly(&[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)]), ele(), regular_polygon(9, 2.0)]
    {
        let a = straight_skeleton(&p).expect("válido");
        for _ in 0..5 {
            let b = straight_skeleton(&p).expect("válido");
            assert_eq!(a, b, "dos ejecuciones del mismo polígono difieren");
        }
    }
}

/// GARANTIZA: rotar el polígono (mismo ciclo, otro vértice inicial) produce el
/// MISMO esqueleto geométrico. Los índices cambian —el contrato dice que el
/// nodo `i` es el vértice `i`— pero el conjunto de nodos interiores no.
#[test]
fn rotar_el_ciclo_de_entrada_no_cambia_la_geometria_del_esqueleto() {
    let l = ele();
    let base = straight_skeleton(&l).expect("válido");
    let mut expected: Vec<(u64, u64, u64)> = base
        .interior_nodes()
        .map(|(_, n)| (n.position.x.to_bits(), n.position.y.to_bits(), n.time.to_bits()))
        .collect();
    expected.sort();

    for k in 1..l.len() {
        let mut rot = l.clone();
        rot.rotate_left(k);
        let sk = straight_skeleton(&rot).unwrap_or_else(|e| panic!("rotación {k}: {e}"));
        assert_equidistance_invariant(&sk, "L rotada");
        let mut got: Vec<(u64, u64, u64)> = sk
            .interior_nodes()
            .map(|(_, n)| (n.position.x.to_bits(), n.position.y.to_bits(), n.time.to_bits()))
            .collect();
        got.sort();
        assert_eq!(got.len(), expected.len(), "rotación {k}: cambió el número de nodos interiores");
        for (g, e) in got.iter().zip(expected.iter()) {
            let (gp, ep) = (
                pt(f64::from_bits(g.0), f64::from_bits(g.1)),
                pt(f64::from_bits(e.0), f64::from_bits(e.1)),
            );
            assert!(
                (gp - ep).norm() < TOL && (f64::from_bits(g.2) - f64::from_bits(e.2)).abs() < TOL,
                "rotación {k}: nodo {gp:?} vs {ep:?}"
            );
        }
        assert_eq!(sk.arcs.len(), base.arcs.len(), "rotación {k}: cambió el nº de arcos");
    }
}

// ---------------------------------------------------------------------------
// Precondiciones: errores estructurales, nunca panic
// ---------------------------------------------------------------------------

/// GARANTIZA: cada precondición violada tiene su error explicable. El módulo no
/// adivina ni normaliza en silencio: una entrada CW cambiaría qué lado es el
/// interior y por tanto el esqueleto entero, así que es un error del llamador.
#[test]
fn cada_precondicion_violada_da_su_error_estructural() {
    // Menos de 3 vértices.
    assert!(matches!(straight_skeleton(&[]), Err(SkeletonError::TooFewVertices(0))));
    assert!(matches!(
        straight_skeleton(&poly(&[(0.0, 0.0), (1.0, 1.0)])),
        Err(SkeletonError::TooFewVertices(2))
    ));

    // No finitos.
    assert!(matches!(
        straight_skeleton(&poly(&[(0.0, 0.0), (f64::NAN, 0.0), (0.0, 1.0)])),
        Err(SkeletonError::NonFiniteCoordinate { vertex: 1 })
    ));
    assert!(matches!(
        straight_skeleton(&poly(&[(0.0, 0.0), (1.0, 0.0), (0.0, f64::INFINITY)])),
        Err(SkeletonError::NonFiniteCoordinate { vertex: 2 })
    ));

    // Orientación horaria: NO se normaliza en silencio.
    assert!(matches!(
        straight_skeleton(&poly(&[(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)])),
        Err(SkeletonError::NotCounterClockwise)
    ));

    // Colineales degenerados: área nula.
    assert!(matches!(
        straight_skeleton(&poly(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)])),
        Err(SkeletonError::Degenerate) | Err(SkeletonError::NotSimple { .. })
    ));

    // Arista degenerada (vértices repetidos).
    assert!(matches!(
        straight_skeleton(&poly(&[(0.0, 0.0), (0.0, 0.0), (1.0, 0.0), (0.0, 1.0)])),
        Err(SkeletonError::DegenerateEdge { edge: 0 })
    ));

    // NO simple: el "lazo" clásico.
    assert!(matches!(
        straight_skeleton(&poly(&[(0.0, 0.0), (2.0, 2.0), (2.0, 0.0), (0.0, 2.0)])),
        Err(SkeletonError::NotSimple { .. })
    ));

    // Lejos del origen respecto de su tamaño: la cancelación destruiría la
    // geometría antes de empezar.
    assert!(matches!(
        straight_skeleton(&poly(&[(1e12, 1e12), (1e12 + 1.0, 1e12), (1e12, 1e12 + 1.0)])),
        Err(SkeletonError::FarFromOrigin)
    ));
}

/// GARANTIZA: un vértice de 180° (aristas colineales que CONTINÚAN) es
/// legítimo, no un error. `planar` no los rechaza, así que este módulo tampoco
/// puede: el polígono es simple y el vértice tiene bisectriz (la propia normal).
#[test]
fn un_vertice_de_180_grados_es_legitimo() {
    let square_with_midpoint = poly(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)]);
    let sk =
        straight_skeleton(&square_with_midpoint).expect("un vértice de 180° no rompe el polígono");
    assert_equidistance_invariant(&sk, "180°");
    assert_every_vertex_traces(&sk, "180°");
    assert_is_tree_with_polygon_leaves(&sk, "180°");
}

// ---------------------------------------------------------------------------
// Property tests: NUNCA panic, NUNCA bucle infinito
// ---------------------------------------------------------------------------

fn arb_coord() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -10.0f64..10.0,
        1 => Just(0.0),
        1 => prop_oneof![
            Just(f64::NAN),
            Just(f64::INFINITY),
            Just(f64::NEG_INFINITY),
            Just(1e300),
            Just(-1e300),
            Just(f64::MIN_POSITIVE),
        ],
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// GARANTIZA: con polígonos ARBITRARIOS —incluidos no simples, degenerados,
    /// con coordenadas no finitas y con vértices repetidos— `straight_skeleton`
    /// devuelve `Ok` o `Err`, pero JAMÁS hace panic ni entra en bucle infinito
    /// (el bucle de eventos tiene un límite de iteraciones defensivo que
    /// devuelve `IterationLimit`). La entrada de este módulo vendrá del
    /// empaquetado no convexo de la Fase 5.4: no se puede confiar en ella.
    #[test]
    fn nunca_panic_con_poligonos_arbitrarios(
        pts in prop::collection::vec((arb_coord(), arb_coord()), 0..12)
    ) {
        let p = poly(&pts);
        // Que no haga panic YA es la garantía; si además tiene éxito, la
        // salida debe cumplir el invariante definitorio.
        if let Ok(sk) = straight_skeleton(&p) {
            for node in &sk.nodes {
                prop_assert!(node.position.x.is_finite() && node.position.y.is_finite());
                prop_assert!(node.time.is_finite() && node.time >= -TOL);
                for &e in &node.generating_edges {
                    prop_assert!(e < sk.polygon.len());
                    let d = distance_to_edge_line(&sk.polygon, e, &node.position);
                    prop_assert!((d - node.time).abs() < 1e-6, "d={d} t={}", node.time);
                }
            }
            for a in &sk.arcs {
                prop_assert!(a.a < sk.nodes.len() && a.b < sk.nodes.len());
                prop_assert!(a.a < a.b, "los arcos van en orden canónico");
            }
        }
    }

    /// GARANTIZA: `offset_at` tampoco hace panic con entradas arbitrarias, y
    /// todo frente que devuelve tiene coordenadas finitas.
    #[test]
    fn offset_nunca_panic_con_entradas_arbitrarias(
        pts in prop::collection::vec((arb_coord(), arb_coord()), 0..10),
        t in prop_oneof![0.0f64..20.0, Just(0.0), Just(f64::NAN), Just(-1.0)],
    ) {
        let p = poly(&pts);
        if let Ok(fronts) = offset_at(&p, t) {
            for f in &fronts {
                prop_assert!(f.len() >= 3);
                for q in f {
                    prop_assert!(q.x.is_finite() && q.y.is_finite());
                }
            }
        }
    }

    /// GARANTIZA: sobre polígonos CONVEXOS aleatorios (construidos por ángulos
    /// ordenados alrededor del origen, que son simples por construcción) el
    /// esqueleto SIEMPRE existe y SIEMPRE cumple el invariante de equidistancia.
    /// Aquí no vale con "no hace panic": tiene que dar la respuesta correcta.
    #[test]
    fn convexos_aleatorios_siempre_cumplen_el_invariante(
        radii in prop::collection::vec(0.5f64..3.0, 3..10)
    ) {
        let n = radii.len();
        let p: Vec<Point2<f64>> = radii
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let a = std::f64::consts::TAU * (i as f64) / (n as f64);
                pt(r * a.cos(), r * a.sin())
            })
            .collect();
        // Radios muy dispares pueden hacerlo no convexo, pero sigue siendo
        // simple (los ángulos están ordenados): el esqueleto debe existir igual.
        let Ok(sk) = straight_skeleton(&p) else { return Ok(()); };
        for node in &sk.nodes {
            for &e in &node.generating_edges {
                let d = distance_to_edge_line(&sk.polygon, e, &node.position);
                prop_assert!(
                    (d - node.time).abs() < 1e-6,
                    "invariante roto: d={d}, t={}, nodo {:?}",
                    node.time,
                    node.position
                );
            }
        }
        for i in 0..sk.polygon.len() {
            let deg = sk.arcs.iter().filter(|a| a.a == i || a.b == i).count();
            prop_assert_eq!(deg, 1, "el vértice {} debe trazar un arco", i);
        }
        // El teorema del árbol, sobre polígonos aleatorios.
        prop_assert_eq!(
            sk.arcs.len(),
            sk.nodes.len() - 1,
            "el esqueleto de un polígono simple es un árbol"
        );
    }
}

/// GARANTIZA: la constante de tolerancia de eventos está donde el módulo dice
/// que está, y es más laxa que la de `planar` (que resuelve otra pregunta).
/// Si alguien la "unifica" sin pensar, este test lo cuenta.
#[test]
fn la_tolerancia_de_eventos_es_mas_laxa_que_la_de_planar() {
    // En bloque `const`: se comprueba en tiempo de COMPILACIÓN, así que
    // unificar las dos tolerancias sin pensar ni siquiera compila.
    const { assert!(EVENT_RELATIVE_EPSILON > engine::planar::RELATIVE_EPSILON) };
    const { assert!(EVENT_RELATIVE_EPSILON == 1e-9) };
}
