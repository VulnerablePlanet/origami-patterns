//! Tests de la teoría de árboles de Lang (Fase 5.3).
//!
//! La definición de HECHO del proyecto (principio 4 del plan) son estos tests:
//! no "compila y se ve bien", sino GARANTÍAS matemáticas con ORÁCULOS
//! INDEPENDIENTES del algoritmo.
//!
//! EL test del módulo es [`four_point_condition`]: la distancia de camino en un
//! árbol es una MÉTRICA DE ÁRBOL, y las métricas de árbol están CARACTERIZADAS
//! por la condición de los cuatro puntos de Buneman. Es un teorema clásico que
//! no sabe nada de cómo está escrito `path_length`, así que aprobarlo por
//! accidente es casi imposible: la condición es una IGUALDAD exacta entre las
//! dos mayores de tres sumas, y un `path_length` que sumara aristas de más o de
//! menos rompería esa igualdad de inmediato.
//!
//! Los tests CORAZÓN (`bird_base_*`, `mammal_*`) llevan la aritmética verificada
//! A MANO en su doc-comment, igual que `flat_fold_test.rs`: los números salen a
//! mano y el engine confirma. Si algún día hay que cambiarlos, la cuenta está
//! escrita y se puede discutir.

use engine::tree::{
    active_paths, max_scale, tree_condition_check, PositionsError, Tree, TreeConditionFailure,
    TreeEdge, TreeError, MAX_COORDINATE,
};
use nalgebra::Point2;
use proptest::prelude::*;

fn pt(x: f64, y: f64) -> Point2<f64> {
    Point2::new(x, y)
}

fn edge(a: usize, b: usize, length: f64) -> TreeEdge {
    TreeEdge::new(a, b, length)
}

/// Extrae las violaciones de camino, o falla el test si el fallo fue de otro
/// tipo. Existe para que un error ESTRUCTURAL inesperado no se disfrace de
/// "cero violaciones" en un test.
fn path_violations(failure: &TreeConditionFailure) -> &[engine::tree::PathViolation] {
    match failure {
        TreeConditionFailure::Paths(v) => v,
        other => panic!("se esperaban violaciones de camino, llegó {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Árboles de origami reales
// ---------------------------------------------------------------------------

/// Árbol de la BASE DEL PÁJARO: cuatro puntas iguales saliendo de un nodo
/// central.
///
/// ```text
///        1                nodo 0 = centro (interior)
///        |                nodos 1..4 = las cuatro puntas
///   4 -- 0 -- 2           cada arista mide 1/2
///        |
///        3
/// ```
fn bird_base_tree() -> Tree {
    Tree::new(
        5,
        &[
            edge(0, 1, 0.5),
            edge(0, 2, 0.5),
            edge(0, 3, 0.5),
            edge(0, 4, 0.5),
        ],
    )
    .expect("el árbol de la base del pájaro es un árbol")
}

/// Árbol de MAMÍFERO de 4 puntas con espina: dos nodos interiores.
///
/// ```text
///   2        4            nodos 0, 1 = interiores (espina), arista 0–1 = 2
///    \      /             nodos 2, 3 cuelgan de 0 con longitud 1
///     0 -- 1              nodos 4, 5 cuelgan de 1 con longitud 1
///    /      \
///   3        5
/// ```
///
/// Existe además del pájaro porque el pájaro es una ESTRELLA: todos sus caminos
/// tienen exactamente dos aristas y no atraviesan ningún nodo interior. Este
/// árbol obliga a `path_length` a atravesar DOS nodos interiores, que es donde
/// se rompería una implementación que solo mirase a los vecinos.
fn mammal_tree() -> Tree {
    Tree::new(
        6,
        &[
            edge(0, 1, 2.0),
            edge(0, 2, 1.0),
            edge(0, 3, 1.0),
            edge(1, 4, 1.0),
            edge(1, 5, 1.0),
        ],
    )
    .expect("el árbol del mamífero es un árbol")
}

// ---------------------------------------------------------------------------
// 1. EL ORÁCULO: la condición de los cuatro puntos (Buneman)
// ---------------------------------------------------------------------------

/// Matriz de distancias sobre TODOS los nodos, solo para los tests. No vive en
/// el engine porque el engine solo necesita la de hojas (es la que usa la
/// condición de árbol); aquí sirve para aplicar el oráculo al conjunto más
/// grande posible.
struct FullMatrix {
    n: usize,
    data: Vec<f64>,
}

impl FullMatrix {
    fn get(&self, i: usize, j: usize) -> f64 {
        self.data[i * self.n + j]
    }
}

/// Genera un árbol ALEATORIO válido por construcción: el nodo `i` (para `i ≥ 1`)
/// se cuelga de un nodo escogido en `0..i`. Eso hace imposible el ciclo (toda
/// arista va de un nodo nuevo a uno viejo) y garantiza la conexión (todo nodo
/// tiene camino al 0), así que la estrategia genera SOLO árboles y no está
/// midiendo el validador — está midiendo la métrica.
///
/// Las aristas se emiten en un orden y con unos extremos ARBITRARIOS respecto de
/// la construcción, para que el árbol generado no venga peinado.
fn arb_tree() -> impl Strategy<Value = Tree> {
    (4usize..=12).prop_flat_map(|n| {
        let parents = (1..n)
            .map(|i| 0..i)
            .collect::<Vec<_>>();
        let lengths = prop::collection::vec(0.05f64..25.0, n - 1);
        (Just(n), parents, lengths).prop_map(|(n, parents, lengths)| {
            let edges: Vec<TreeEdge> = (1..n)
                .map(|i| edge(parents[i - 1], i, lengths[i - 1]))
                .collect();
            Tree::new(n, &edges).expect("la construcción por padres siempre da un árbol")
        })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    /// EL TEST DEL MÓDULO — condición de los cuatro puntos (Buneman, "The
    /// recovery of trees from measures of dissimilarity", 1971).
    ///
    /// TEOREMA: una métrica `d` sobre un conjunto finito es la métrica de camino
    /// de un árbol con longitudes NO NEGATIVAS si y solo si, para cualesquiera
    /// cuatro puntos `w, x, y, z`, de las tres sumas
    ///
    ///   S1 = d(w,x) + d(y,z)
    ///   S2 = d(w,y) + d(x,z)
    ///   S3 = d(w,z) + d(x,y)
    ///
    /// LAS DOS MAYORES SON IGUALES (equivalentemente: la mayor no es única, o
    /// `S_max = S_medio ≥ S_min`).
    ///
    /// POR QUÉ es un oráculo de verdad y no una reimplementación disfrazada: el
    /// enunciado no menciona aristas, ni caminos, ni recorridos. Es una relación
    /// entre SEIS distancias. `path_length` podría estar implementado con
    /// cualquier algoritmo —o mal— y esta igualdad lo delataría: si un camino
    /// contase una arista de más, la suma que la incluye crecería sola y la
    /// igualdad de las dos mayores se rompería.
    ///
    /// La intuición geométrica: cuatro hojas de un árbol siempre se agrupan en
    /// dos parejas separadas por un "puente" interior de longitud `m ≥ 0`. Las
    /// dos sumas que CRUZAN el puente lo pagan las dos veces y salen iguales; la
    /// que no lo cruza sale menor por `2m`. De ahí las dos mayores iguales.
    ///
    /// TOLERANCIA: relativa a la magnitud de las sumas. La igualdad es exacta en
    /// ℝ pero las tres sumas recorren conjuntos de aristas distintos, así que en
    /// f64 difieren en unos pocos ULPs (~1e-16 relativo). 1e-9 relativo deja
    /// siete órdenes de margen sobre ese ruido y sigue siendo ordenes de
    /// magnitud más fino que cualquier discrepancia estructural: una arista de
    /// más nunca mide 1e-9 (el generador las hace de 0.05 para arriba).
    /// SOBRE QUÉ CONJUNTO se comprueba, que no es un detalle: sobre TODOS los
    /// nodos, no solo las hojas. La condición de los cuatro puntos caracteriza
    /// la métrica de árbol sobre CUALQUIER subconjunto de puntos, así que
    /// aplicarla a todos los nodos es estrictamente más fuerte que aplicarla a
    /// las hojas (los caminos entre nodos interiores también tienen que ser
    /// consistentes). Y de paso elimina un problema real del test: un árbol
    /// aleatorio de 4–12 nodos con frecuencia tiene MENOS de 4 hojas (un camino
    /// tiene exactamente 2), así que filtrar por "≥ 4 hojas" descartaría medio
    /// generador y arriesgaría agotar el presupuesto de rechazos de proptest.
    /// Que el ORÁCULO cubre también `leaf_path_lengths` lo garantiza
    /// [`leaf_matrix_agrees_bit_for_bit_with_path_length`].
    #[test]
    fn four_point_condition(tree in arb_tree()) {
        let n = tree.node_count();
        // Matriz completa sobre TODOS los nodos.
        let mut m = vec![0.0f64; n * n];
        for u in 0..n {
            for v in 0..n {
                m[u * n + v] = tree.path_length(u, v).unwrap();
            }
        }
        let d = FullMatrix { n, data: m };

        for a in 0..n {
            for b in (a + 1)..n {
                for c in (b + 1)..n {
                    for e in (c + 1)..n {
                        let s1 = d.get(a, b) + d.get(c, e);
                        let s2 = d.get(a, c) + d.get(b, e);
                        let s3 = d.get(a, e) + d.get(b, c);

                        let mut sums = [s1, s2, s3];
                        sums.sort_by(|x, y| x.total_cmp(y));
                        let (smin, smid, smax) = (sums[0], sums[1], sums[2]);

                        let tol = 1e-9 * smax.max(1.0);
                        prop_assert!(
                            (smax - smid).abs() <= tol,
                            "las dos mayores no coinciden en las hojas {a},{b},{c},{e}: \
                             S={sums:?}, diferencia {} > tol {tol}",
                            smax - smid
                        );
                        prop_assert!(
                            smin <= smid + tol,
                            "la menor supera a la mediana en {a},{b},{c},{e}: S={sums:?}"
                        );
                    }
                }
            }
        }
    }

    /// La otra mitad del oráculo: el DEFECTO del puente es no negativo, y es
    /// `2m` donde `m` es la longitud del camino interior que separa las dos
    /// parejas. Comprobar que `S_max − S_min ≥ 0` es trivial; lo que NO es
    /// trivial —y es lo que se comprueba aquí— es que ese defecto sea PAR en el
    /// sentido de que se puede escribir como el doble de una distancia real del
    /// árbol: la distancia de Gromov `(x|y)_w = (d(w,x) + d(w,y) − d(x,y))/2`
    /// tiene que ser no negativa para toda terna. Es la condición de los TRES
    /// puntos, necesaria en cualquier métrica de árbol y consecuencia directa de
    /// la desigualdad triangular.
    #[test]
    fn gromov_products_are_non_negative(tree in arb_tree()) {
        let d = tree.leaf_path_lengths();
        let n = d.len();
        for w in 0..n {
            for x in 0..n {
                for y in 0..n {
                    let g = (d.get(w, x).unwrap() + d.get(w, y).unwrap() - d.get(x, y).unwrap())
                        / 2.0;
                    prop_assert!(
                        g >= -1e-9,
                        "producto de Gromov negativo en ({w}|{x},{y}): {g}"
                    );
                }
            }
        }
    }

    /// PUENTE del oráculo: `leaf_path_lengths` coincide BIT A BIT con
    /// `path_length` sobre cada par de hojas.
    ///
    /// [`four_point_condition`] verifica la métrica a través de `path_length`.
    /// Este test es lo que TRANSFIERE esa garantía a `leaf_path_lengths`, que es
    /// la que consume de verdad la condición de árbol. Sin él, la matriz podría
    /// estar mal indexada (un `i * n + j` cambiado por `j * n + i` en la mitad
    /// de las escrituras, el bug clásico) y el oráculo no se enteraría, porque
    /// nunca mira la matriz.
    ///
    /// La igualdad se exige EXACTA porque las dos rutas suman el mismo
    /// multiconjunto de longitudes con la misma canonicalización: si difirieran
    /// en un solo ULP, una de las dos no estaría canonicalizando.
    #[test]
    fn leaf_matrix_agrees_bit_for_bit_with_path_length(tree in arb_tree()) {
        let d = tree.leaf_path_lengths();
        let leaves = tree.leaves();
        prop_assert_eq!(d.len(), leaves.len());
        for i in 0..leaves.len() {
            prop_assert_eq!(d.get(i, i).unwrap(), 0.0, "diagonal no nula en {}", i);
            for j in 0..leaves.len() {
                let direct = tree.path_length(leaves[i], leaves[j]).unwrap();
                prop_assert_eq!(
                    d.get(i, j).unwrap().to_bits(),
                    direct.to_bits(),
                    "la matriz discrepa de path_length en las hojas {},{}", i, j
                );
                // Simetría de la matriz, bit a bit.
                prop_assert_eq!(
                    d.get(i, j).unwrap().to_bits(),
                    d.get(j, i).unwrap().to_bits(),
                    "matriz asimétrica en {},{}", i, j
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // 2. Métrica: simetría, diagonal nula, desigualdad triangular
    // -----------------------------------------------------------------------

    /// La distancia de camino es una MÉTRICA.
    ///
    /// La SIMETRÍA se exige BIT A BIT, no con tolerancia, y eso es deliberado:
    /// `d(u,v)` y `d(v,u)` recorren el mismo conjunto de aristas, y la suma
    /// canónica del módulo (longitudes ordenadas por `total_cmp` antes de
    /// sumar) hace que el orden de sumación no dependa de por qué extremo se
    /// entró. Si esta igualdad exacta cayera, la canonicalización de la
    /// aritmética estaría rota — que es EXACTAMENTE la clase de bug que mordió a
    /// `planar` (docs/plan.md, 5.1c) y que un `assert` con tolerancia habría
    /// dejado dormido.
    ///
    /// La TRIANGULAR sí va con tolerancia relativa: `d(u,w) + d(w,v)` suma dos
    /// caminos por separado y `d(u,v)` uno solo, así que son aritméticas
    /// distintas y la igualdad (cuando `w` está en el camino) solo puede ser
    /// aproximada.
    #[test]
    fn path_length_is_a_metric(tree in arb_tree()) {
        let n = tree.node_count();
        for u in 0..n {
            // Identidad: d(u, u) = 0.
            prop_assert_eq!(tree.path_length(u, u).unwrap(), 0.0);
            for v in 0..n {
                let duv = tree.path_length(u, v).unwrap();
                let dvu = tree.path_length(v, u).unwrap();
                // Simetría BIT A BIT.
                prop_assert_eq!(duv.to_bits(), dvu.to_bits(), "d({},{}) != d({},{})", u, v, v, u);
                // No negatividad y separación: nodos distintos, distancia > 0
                // (todas las aristas son estrictamente positivas por contrato).
                if u == v {
                    prop_assert_eq!(duv, 0.0);
                } else {
                    prop_assert!(duv > 0.0, "d({u},{v}) = {duv} no es positiva");
                }
                for w in 0..n {
                    let duw = tree.path_length(u, w).unwrap();
                    let dwv = tree.path_length(w, v).unwrap();
                    let tol = 1e-9 * (duw + dwv).max(1.0);
                    prop_assert!(
                        duv <= duw + dwv + tol,
                        "triangular rota: d({u},{v})={duv} > d({u},{w})+d({w},{v})={}",
                        duw + dwv
                    );
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // 6. Determinismo
    // -----------------------------------------------------------------------

    /// PERMUTAR las aristas de entrada y/o INTERCAMBIAR sus extremos produce un
    /// `Tree` idéntico campo a campo y una métrica idéntica BIT A BIT.
    ///
    /// Es la lección de 5.1c aplicada por adelantado: ordenar la salida no basta
    /// para prometer determinismo si la ARITMÉTICA que la produce depende del
    /// orden de entrada. Aquí el peligro concreto es que `a + b + c` no es
    /// asociativo en f64; si el camino se sumara en orden de recorrido, permutar
    /// la lista de aristas cambiaría el orden del recorrido y el resultado por
    /// ULPs. Por eso el assert es sobre BITS.
    #[test]
    fn tree_is_invariant_under_edge_permutation(
        tree in arb_tree(),
        seed in any::<u64>(),
    ) {
        let mut shuffled: Vec<TreeEdge> = tree.edges().to_vec();
        // Permutación y volteo de extremos deterministas a partir de la semilla.
        let mut rng = seed | 1;
        let m = shuffled.len();
        for i in (1..m).rev() {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let j = (rng >> 33) as usize % (i + 1);
            shuffled.swap(i, j);
        }
        for e in &mut shuffled {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            if rng & (1 << 40) != 0 {
                std::mem::swap(&mut e.a, &mut e.b);
            }
        }

        let rebuilt = Tree::new(tree.node_count(), &shuffled).unwrap();
        prop_assert_eq!(&rebuilt, &tree, "el árbol reconstruido no es idéntico");

        let n = tree.node_count();
        for u in 0..n {
            for v in 0..n {
                prop_assert_eq!(
                    rebuilt.path_length(u, v).unwrap().to_bits(),
                    tree.path_length(u, v).unwrap().to_bits(),
                    "d({},{}) cambió al permutar las aristas", u, v
                );
            }
        }
    }

    /// REETIQUETAR los nodos por una permutación `π` no cambia ninguna distancia
    /// BIT A BIT: `d(π(u), π(v)) == d(u, v)`.
    ///
    /// Es una garantía estrictamente MÁS FUERTE que la invarianza bajo
    /// permutación de aristas, y solo se sostiene porque el orden de sumación se
    /// deriva del MULTICONJUNTO DE LONGITUDES (ordenado por `total_cmp`) y no de
    /// los identificadores de nodo ni de arista. Si alguien "optimizase"
    /// `sum_lengths` sumando en orden de recorrido, o canonicalizara por
    /// `(min_nodo, max_nodo)` en vez de por longitud, este test caería y el de
    /// arriba no: por eso están los dos.
    #[test]
    fn distances_are_invariant_under_node_relabeling(
        tree in arb_tree(),
        seed in any::<u64>(),
    ) {
        let n = tree.node_count();
        let mut perm: Vec<usize> = (0..n).collect();
        let mut rng = seed | 1;
        for i in (1..n).rev() {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let j = (rng >> 33) as usize % (i + 1);
            perm.swap(i, j);
        }

        let relabeled: Vec<TreeEdge> = tree
            .edges()
            .iter()
            .map(|e| edge(perm[e.a], perm[e.b], e.length))
            .collect();
        let other = Tree::new(n, &relabeled).unwrap();

        for u in 0..n {
            for v in 0..n {
                prop_assert_eq!(
                    other.path_length(perm[u], perm[v]).unwrap().to_bits(),
                    tree.path_length(u, v).unwrap().to_bits(),
                    "d({},{}) cambió al reetiquetar los nodos", u, v
                );
            }
        }
    }

    /// `max_scale` es, por definición, el MAYOR `s` admisible. Se comprueba
    /// contra la definición desde los dos lados, que es lo que "máximo"
    /// significa: en `max_scale` la condición se cumple, y por encima de él ya
    /// no. El oráculo es la propia semántica de `tree_condition_check`, que es
    /// código independiente de `max_scale` (no comparten el cálculo del mínimo).
    #[test]
    fn max_scale_is_the_supremum(
        tree in arb_tree(),
        // 12 coordenadas FIJAS, no un rango: un árbol de <= 12 nodos tiene como
        // mucho 11 hojas, así que siempre sobran y no hace falta `prop_assume`.
        // Un `prop_assume` aquí rechazaría casos a mansalva (el número de hojas
        // es aleatorio) y podría agotar el presupuesto de rechazos de proptest,
        // que es un test que se apaga solo sin avisar.
        coords in prop::collection::vec((-10.0f64..10.0, -10.0f64..10.0), 12),
    ) {
        let leaves = tree.leaves().len();
        let positions: Vec<Point2<f64>> =
            coords.iter().take(leaves).map(|&(x, y)| pt(x, y)).collect();

        let s = max_scale(&tree, &positions).unwrap();
        prop_assert!(s.is_finite() && s >= 0.0, "escala máxima absurda: {}", s);

        // En la escala máxima se cumple (con una tolerancia mínima: `s` sale de
        // una división, así que `s · L` puede pasarse de `|p_u − p_v|` por ULPs).
        let tol = 1e-9 * (1.0 + s);
        prop_assert!(
            tree_condition_check(&tree, &positions, s, tol).is_ok(),
            "la condición falla EN la escala máxima {}", s
        );

        // Por encima, no. Salvo el caso degenerado s == 0 (dos hojas en el mismo
        // punto): ahí cualquier escala positiva viola, lo cual también se
        // comprueba, con el mismo 1.5×.
        let bigger = if s > 0.0 { s * 1.5 } else { 1.0 };
        let failure = tree_condition_check(&tree, &positions, bigger, 0.0);
        prop_assert!(
            failure.is_err(),
            "la condición se cumple POR ENCIMA de la escala máxima ({} > {})", bigger, s
        );
    }

    /// En `max_scale` hay SIEMPRE al menos un camino activo, y los caminos
    /// activos son exactamente los pares que alcanzan el mínimo.
    ///
    /// Es el puente con la Fase 5.4 y merece un test propio: si `max_scale`
    /// devolviera un valor correcto pero `active_paths` no marcase a los pares
    /// que lo determinan, el empaquetado no tendría de dónde sacar la estructura
    /// del crease pattern.
    #[test]
    fn at_max_scale_there_is_always_an_active_path(
        tree in arb_tree(),
        coords in prop::collection::vec((-10.0f64..10.0, -10.0f64..10.0), 12),
    ) {
        let leaves = tree.leaves().len();
        let positions: Vec<Point2<f64>> =
            coords.iter().take(leaves).map(|&(x, y)| pt(x, y)).collect();

        let s = max_scale(&tree, &positions).unwrap();
        let tol = 1e-9 * (1.0 + s);
        let active = active_paths(&tree, &positions, s, tol).unwrap();
        prop_assert!(
            !active.is_empty(),
            "en la escala máxima {} no hay ningún camino tenso", s
        );

        // Y todo camino activo alcanza el mínimo: su cociente es `s`.
        let d = tree.leaf_path_lengths();
        for a in &active {
            let ratio = a.paper_distance / d.get(a.leaves.0, a.leaves.1).unwrap();
            prop_assert!(
                (ratio - s).abs() <= 1e-6 * (1.0 + s),
                "camino activo con cociente {} != escala máxima {}", ratio, s
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 3. Tests CORAZÓN — árboles de origami reales, aritmética A MANO
// ---------------------------------------------------------------------------

/// CORAZÓN — la base del pájaro cumple la condición a `s = 1` y NO a `s > 1`.
///
/// # La cuenta, a mano
///
/// ÁRBOL (ver [`bird_base_tree`]): estrella de 4 puntas de longitud `1/2`
/// alrededor del nodo 0. Las hojas son los nodos 1, 2, 3, 4.
///
/// Todo camino entre dos hojas pasa por el centro y usa DOS aristas:
///
/// ```text
///     pathLength(i, j) = 1/2 + 1/2 = 1     para los 6 pares
/// ```
///
/// PAPEL: el cuadrado unidad, una punta en cada esquina, en el orden de
/// `Tree::leaves()` (nodos 1, 2, 3, 4 → índices de hoja 0, 1, 2, 3):
///
/// ```text
///     p_0 = (0, 0)   p_1 = (1, 0)   p_2 = (1, 1)   p_3 = (0, 1)
/// ```
///
/// Las 6 distancias sobre el papel:
///
/// ```text
///     |p_0 − p_1| = 1              (lado inferior)
///     |p_1 − p_2| = 1              (lado derecho)
///     |p_2 − p_3| = 1              (lado superior)
///     |p_3 − p_0| = 1              (lado izquierdo)
///     |p_0 − p_2| = √2 = 1.41421…  (diagonal)
///     |p_1 − p_3| = √2 = 1.41421…  (diagonal)
/// ```
///
/// CONDICIÓN a `s = 1`: hace falta `|p_u − p_v| ≥ 1 · 1 = 1`.
///
/// ```text
///     4 lados:     1     ≥ 1   ✓  con IGUALDAD → caminos ACTIVOS
///     2 diagonales: 1.414 ≥ 1  ✓  con holgura 0.414
/// ```
///
/// Se cumple. Y `max_scale = min(1/1, 1/1, 1/1, 1/1, √2/1, √2/1) = 1` EXACTO.
///
/// CONDICIÓN a `s = 1 + 1e-6`: hace falta `≥ 1.000001`.
///
/// ```text
///     4 lados:     1     < 1.000001  ✗  residuo = 1e-6 cada uno
///     2 diagonales: 1.414 ≥ 1.000001 ✓
/// ```
///
/// Falla, y falla EN LOS 4 LADOS, no en las diagonales. Cuáles fallan importa
/// tanto como que fallen.
///
/// # Por qué este resultado es el correcto y no una coincidencia
///
/// Los 4 caminos activos son exactamente los 4 LADOS del cuadrado, y eso es lo
/// que predice el Teorema 3 de Lang: *"Every active path is either a crease or
/// the edge of the square"*. Aquí son literalmente los bordes del papel. Las
/// diagonales de la base del pájaro SÍ son creases, pero NO son caminos activos:
/// las genera la molécula (Fase 5.5), no la condición de árbol. Que el módulo
/// distinga esas dos cosas es justo lo que se está comprobando.
#[test]
fn bird_base_satisfies_the_tree_condition_at_scale_one_and_fails_above() {
    let tree = bird_base_tree();
    assert_eq!(tree.leaves(), &[1, 2, 3, 4], "las 4 puntas son las 4 hojas");

    let positions = [pt(0.0, 0.0), pt(1.0, 0.0), pt(1.0, 1.0), pt(0.0, 1.0)];

    // Los 6 caminos miden 1 EXACTO (0.5 + 0.5 es exacto en binario).
    let d = tree.leaf_path_lengths();
    for i in 0..4 {
        for j in (i + 1)..4 {
            assert_eq!(d.get(i, j).unwrap(), 1.0, "pathLength({i},{j})");
        }
    }

    // s = 1: se cumple, y la escala máxima es 1 BIT A BIT.
    assert!(tree_condition_check(&tree, &positions, 1.0, 0.0).is_ok());
    assert_eq!(max_scale(&tree, &positions).unwrap(), 1.0);

    // s > 1: fallan exactamente los 4 lados, con residuo 1e-6.
    let failure = tree_condition_check(&tree, &positions, 1.0 + 1e-6, 0.0)
        .expect_err("por encima de la escala máxima la condición NO puede cumplirse");
    let violations = path_violations(&failure);
    assert_eq!(violations.len(), 4, "solo los 4 lados violan, no las diagonales");
    let violating: Vec<(usize, usize)> = violations.iter().map(|v| v.leaves).collect();
    assert_eq!(violating, vec![(0, 1), (0, 3), (1, 2), (2, 3)]);
    for v in violations {
        assert!(
            (v.residual - 1e-6).abs() < 1e-12,
            "residuo {} != 1e-6 en {:?}",
            v.residual,
            v.leaves
        );
        assert_eq!(v.paper_distance, 1.0);
        assert_eq!(v.path_length, 1.0);
    }
}

/// CORAZÓN — los caminos ACTIVOS de la base del pájaro son los 4 lados del
/// cuadrado, detectados con IGUALDAD EXACTA (tolerancia CERO).
///
/// La aritmética está en [`bird_base_satisfies_the_tree_condition_at_scale_one_and_fails_above`].
/// Lo que este test añade es que la detección NO depende de la tolerancia: con
/// `tolerance = 0.0` los 4 lados siguen saliendo activos, porque `|p_0 − p_1| =
/// 1.0` y `1.0 · pathLength = 1.0` son el MISMO f64, bit a bit. Si los lados
/// solo apareciesen activos con una tolerancia generosa, el módulo estaría
/// detectando ruido y llamándolo estructura del crease pattern.
///
/// Cumple el punto 4 de la DoD.
#[test]
fn bird_base_active_paths_are_the_four_square_edges_with_exact_equality() {
    let tree = bird_base_tree();
    let positions = [pt(0.0, 0.0), pt(1.0, 0.0), pt(1.0, 1.0), pt(0.0, 1.0)];

    // TOLERANCIA CERO: igualdad exacta, no "casi".
    let active = active_paths(&tree, &positions, 1.0, 0.0).expect("la condición se cumple a s=1");

    let pairs: Vec<(usize, usize)> = active.iter().map(|a| a.leaves).collect();
    assert_eq!(
        pairs,
        vec![(0, 1), (0, 3), (1, 2), (2, 3)],
        "los caminos activos son los 4 LADOS; las diagonales (0,2) y (1,3) tienen holgura"
    );
    for a in &active {
        assert_eq!(a.slack, 0.0, "el par {:?} no está tenso EXACTAMENTE", a.leaves);
        assert_eq!(a.paper_distance, 1.0);
    }

    // Y las diagonales, en efecto, NO están: su holgura es √2 − 1.
    let d = tree.leaf_path_lengths();
    assert_eq!(d.get(0, 2).unwrap(), 1.0);
    assert!((positions[2] - positions[0]).norm() - 1.0 > 0.414);
}

/// CORAZÓN — mamífero de 4 puntas sobre un papel 4×2: la condición atraviesa
/// DOS nodos interiores.
///
/// # La cuenta, a mano
///
/// ÁRBOL (ver [`mammal_tree`]): espina `0–1` de longitud 2; las hojas 2 y 3
/// cuelgan del 0 con longitud 1; las hojas 4 y 5 cuelgan del 1 con longitud 1.
/// `Tree::leaves()` = `[2, 3, 4, 5]` → índices de hoja 0, 1, 2, 3.
///
/// Longitudes de camino (los caminos "cruzados" recorren la espina entera):
///
/// ```text
///     d(2,3) = 1 + 1         = 2      (misma mitad, por el nodo 0)
///     d(4,5) = 1 + 1         = 2      (misma mitad, por el nodo 1)
///     d(2,4) = 1 + 2 + 1     = 4      (cruzado: 2 → 0 → 1 → 4)
///     d(2,5) = 1 + 2 + 1     = 4
///     d(3,4) = 1 + 2 + 1     = 4
///     d(3,5) = 1 + 2 + 1     = 4
/// ```
///
/// PAPEL: rectángulo 4×2, una punta en cada esquina:
///
/// ```text
///     p_0 (hoja 2) = (0, 0)      p_1 (hoja 3) = (0, 2)
///     p_2 (hoja 4) = (4, 2)      p_3 (hoja 5) = (4, 0)
/// ```
///
/// Distancias sobre el papel y cociente con la longitud de camino:
///
/// ```text
///     |p_0 − p_1| = 2            d = 2   →  2/2 = 1          ACTIVO
///     |p_2 − p_3| = 2            d = 2   →  2/2 = 1          ACTIVO
///     |p_0 − p_3| = 4            d = 4   →  4/4 = 1          ACTIVO
///     |p_1 − p_2| = 4            d = 4   →  4/4 = 1          ACTIVO
///     |p_0 − p_2| = √(4²+2²)
///                 = √20 = 4.4721 d = 4   →  4.4721/4 = 1.118 holgura
///     |p_1 − p_3| = √20 = 4.4721 d = 4   →  1.118              holgura
/// ```
///
/// `max_scale = min(1, 1, 1, 1, 1.118, 1.118) = 1` EXACTO, con CUATRO caminos
/// activos (los 4 lados del rectángulo) y dos diagonales con holgura. La misma
/// estructura que el pájaro —los activos son los bordes del papel, Teorema 3 de
/// Lang— pero con un árbol cuyos caminos atraviesan dos nodos interiores.
#[test]
fn mammal_tree_on_a_4x2_paper_has_four_active_edges_and_two_slack_diagonals() {
    let tree = mammal_tree();
    assert_eq!(tree.leaves(), &[2, 3, 4, 5]);
    assert_eq!(tree.degree(0), Some(3), "el nodo 0 es interior, no una punta");
    assert_eq!(tree.degree(1), Some(3), "el nodo 1 es interior, no una punta");

    // Las longitudes de camino, exactamente las de la cuenta a mano.
    let d = tree.leaf_path_lengths();
    assert_eq!(d.get(0, 1).unwrap(), 2.0, "d(hoja2, hoja3)");
    assert_eq!(d.get(2, 3).unwrap(), 2.0, "d(hoja4, hoja5)");
    for &(i, j) in &[(0, 2), (0, 3), (1, 2), (1, 3)] {
        assert_eq!(d.get(i, j).unwrap(), 4.0, "camino cruzado ({i},{j})");
    }

    let positions = [pt(0.0, 0.0), pt(0.0, 2.0), pt(4.0, 2.0), pt(4.0, 0.0)];

    assert_eq!(max_scale(&tree, &positions).unwrap(), 1.0);
    assert!(tree_condition_check(&tree, &positions, 1.0, 0.0).is_ok());

    let active = active_paths(&tree, &positions, 1.0, 0.0).unwrap();
    let pairs: Vec<(usize, usize)> = active.iter().map(|a| a.leaves).collect();
    assert_eq!(
        pairs,
        vec![(0, 1), (0, 3), (1, 2), (2, 3)],
        "los 4 lados del rectángulo están tensos; las diagonales (0,2) y (1,3) no"
    );
    for a in &active {
        assert_eq!(a.slack, 0.0, "el lado {:?} no está tenso exactamente", a.leaves);
    }

    // Justo por encima de s = 1 fallan esos mismos 4 lados, y SOLO ellos.
    //
    // OJO con la ventana, que es donde este test casi se escribe mal: los lados
    // fallan para cualquier `s > 1`, pero las DIAGONALES aguantan hasta
    // `s = √20/4 = 1.1180…`, que es su propio cociente. Así que "solo fallan los
    // lados" es cierto únicamente en `1 < s ≤ 1.118`. Con `s = 1.5`, por
    // ejemplo, las diagonales necesitarían `1.5·4 = 6 > 4.472` y también
    // fallarían: los SEIS pares violan. Este test se probó primero con 1.5 y el
    // engine lo desmintió — la cuenta a mano estaba mal, no el código.
    let s = 1.0 + 1e-6;
    assert!(s < 20.0_f64.sqrt() / 4.0, "s tiene que caer en la ventana");
    let failure = tree_condition_check(&tree, &positions, s, 0.0).unwrap_err();
    let violations = path_violations(&failure);
    let violating: Vec<(usize, usize)> = violations.iter().map(|v| v.leaves).collect();
    assert_eq!(
        violating,
        vec![(0, 1), (0, 3), (1, 2), (2, 3)],
        "solo los 4 lados; las diagonales aguantan hasta s = 1.118"
    );
    // Residuo del lado corto: (1+1e-6)·2 − 2 = 2e-6. Del largo: (1+1e-6)·4 − 4 = 4e-6.
    assert!((violations[0].residual - 2e-6).abs() < 1e-12, "lado corto (0,1)");
    assert!((violations[1].residual - 4e-6).abs() < 1e-12, "lado largo (0,3)");
}

/// Un árbol DEMASIADO GRANDE para su papel no cumple a `s = 1`, y el módulo dice
/// CUÁNTO falta.
///
/// # La cuenta, a mano
///
/// Base del pájaro con puntas de longitud `1` en vez de `1/2`: cada camino entre
/// hojas mide `1 + 1 = 2`. Sobre el mismo cuadrado unidad, a `s = 1` haría falta
/// que cada par de esquinas estuviera a distancia `≥ 2`, y la mayor distancia
/// disponible es la diagonal `√2 ≈ 1.4142`. Nada lo cumple:
///
/// ```text
///     4 lados:      1      < 2   ✗  residuo = 2 − 1     = 1
///     2 diagonales: 1.4142 < 2   ✗  residuo = 2 − 1.4142 = 0.5858
/// ```
///
/// Los 6 pares violan. `max_scale = min(1/2, √2/2) = 0.5`: el pájaro de puntas
/// de longitud 1 SOLO cabe en el cuadrado unidad a media escala. Y eso es
/// coherente con el test del pájaro de puntas `1/2` a escala 1 — es literalmente
/// el mismo dibujo con las longitudes multiplicadas por 2.
#[test]
fn a_tree_too_big_for_its_paper_reports_all_six_pairs_with_their_residuals() {
    let tree = Tree::new(
        5,
        &[
            edge(0, 1, 1.0),
            edge(0, 2, 1.0),
            edge(0, 3, 1.0),
            edge(0, 4, 1.0),
        ],
    )
    .unwrap();
    let positions = [pt(0.0, 0.0), pt(1.0, 0.0), pt(1.0, 1.0), pt(0.0, 1.0)];

    assert_eq!(max_scale(&tree, &positions).unwrap(), 0.5);

    let failure = tree_condition_check(&tree, &positions, 1.0, 0.0).unwrap_err();
    let violations = path_violations(&failure);
    assert_eq!(violations.len(), 6, "los 6 pares violan");

    // Lados: residuo 1. Diagonales: residuo 2 − √2.
    let by_pair = |u, v| {
        violations
            .iter()
            .find(|x| x.leaves == (u, v))
            .unwrap_or_else(|| panic!("falta la violación ({u},{v})"))
    };
    assert_eq!(by_pair(0, 1).residual, 1.0);
    assert_eq!(by_pair(0, 1).required, 2.0);
    assert!((by_pair(0, 2).residual - (2.0 - 2.0_f64.sqrt())).abs() < 1e-15);
}

/// `active_paths` se NIEGA a devolver caminos activos cuando la condición no se
/// cumple, aunque haya pares en igualdad.
///
/// No es un capricho: "camino activo" está definido por Lang (§4) sobre
/// configuraciones que satisfacen las tree conditions. En una configuración que
/// las viola, un par en igualdad no es un camino tenso del que colgar estructura
/// del crease pattern — es ruido al lado de un par que ya se pasó de largo.
/// Devolver un `ActivePath` ahí sería prometer una crease que no existe.
#[test]
fn active_paths_refuses_when_the_condition_is_violated() {
    let tree = bird_base_tree();
    // El par (0,1) queda justo en igualdad a s = 1 (distancia 1, camino 1)…
    // …pero el par (0,3) está a distancia 0.5 < 1: viola.
    let positions = [pt(0.0, 0.0), pt(1.0, 0.0), pt(1.0, 1.0), pt(0.0, 0.5)];

    let failure = active_paths(&tree, &positions, 1.0, 0.0)
        .expect_err("hay violaciones: no puede devolver caminos activos");
    let violations = path_violations(&failure);
    assert!(
        violations.iter().any(|v| v.leaves == (0, 3)),
        "la violación (0,3) tiene que reportarse"
    );
}

// ---------------------------------------------------------------------------
// 5. Rechazo estructural: cada patología con su error explicativo
// ---------------------------------------------------------------------------

/// Un grafo con CICLO no es un árbol, y el error nombra la arista que lo cierra.
///
/// Triángulo `0–1–2–0`: 3 nodos y 3 aristas. La tercera arista (`2–0`) une dos
/// nodos que ya estaban conectados por el camino `2–1–0`: eso ES cerrar un
/// ciclo, y es lo que el union-find detecta al insertarla.
#[test]
fn rejects_a_graph_with_a_cycle_naming_the_closing_edge() {
    let err = Tree::new(3, &[edge(0, 1, 1.0), edge(1, 2, 1.0), edge(2, 0, 1.0)]).unwrap_err();
    assert_eq!(err, TreeError::Cycle { edge: 2, a: 0, b: 2 });
    assert!(err.to_string().contains("ciclo"));
}

/// Un grafo DESCONECTADO no es un árbol: hay puntas que no pueden alcanzar a las
/// demás, así que "la distancia entre ellas" no existe.
///
/// Dos aristas sueltas `0–1` y `2–3`: 4 nodos, 2 aristas, sin ciclos (es un
/// BOSQUE) pero con dos componentes. Nótese que también incumple
/// `aristas == nodos − 1` (2 ≠ 3): las dos cosas son la misma, que es justo por
/// lo que el módulo no comprueba el conteo por separado.
#[test]
fn rejects_a_disconnected_graph_listing_its_components() {
    let err = Tree::new(4, &[edge(0, 1, 1.0), edge(2, 3, 1.0)]).unwrap_err();
    assert_eq!(
        err,
        TreeError::Disconnected {
            components: 2,
            representatives: vec![0, 2],
        }
    );
    assert!(err.to_string().contains("conexo"));
}

/// Un nodo AISLADO también es desconexión: el caso que se olvida siempre.
#[test]
fn rejects_an_isolated_node_as_a_disconnection() {
    // Nodos 0,1,2 conectados; el nodo 3 no toca nada.
    let err = Tree::new(4, &[edge(0, 1, 1.0), edge(1, 2, 1.0)]).unwrap_err();
    match err {
        TreeError::Disconnected {
            components,
            representatives,
        } => {
            assert_eq!(components, 2);
            assert!(representatives.contains(&3), "el nodo 3 está suelto");
        }
        other => panic!("se esperaba Disconnected, llegó {other:?}"),
    }
}

/// Longitud NEGATIVA: una punta de longitud negativa no es una punta.
#[test]
fn rejects_a_negative_edge_length() {
    let err = Tree::new(3, &[edge(0, 1, 1.0), edge(1, 2, -0.5)]).unwrap_err();
    assert_eq!(
        err,
        TreeError::NonPositiveLength {
            edge: 1,
            length: -0.5
        }
    );
}

/// Longitud CERO: se rechaza, y no por purismo.
///
/// Es lo que hace que `max_scale` sea una función TOTAL: con toda longitud
/// estrictamente positiva, dos hojas distintas siempre tienen `pathLength > 0`,
/// así que la división `|p_u − p_v| / pathLength` NUNCA divide por cero. La
/// alternativa —permitir el cero y defenderse en cada consumidor— es más cara y
/// más frágil. La restricción vive en la frontera, donde se puede explicar.
#[test]
fn rejects_a_zero_edge_length_because_it_is_what_makes_max_scale_total() {
    let err = Tree::new(3, &[edge(0, 1, 1.0), edge(1, 2, 0.0)]).unwrap_err();
    assert_eq!(
        err,
        TreeError::NonPositiveLength {
            edge: 1,
            length: 0.0
        }
    );
    assert!(err.to_string().contains("no es una punta"));
}

/// Longitudes NO FINITAS: NaN e infinito, cada uno con su error.
#[test]
fn rejects_non_finite_edge_lengths() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let err = Tree::new(3, &[edge(0, 1, 1.0), edge(1, 2, bad)]).unwrap_err();
        match err {
            TreeError::NonFiniteLength { edge, length } => {
                assert_eq!(edge, 1);
                assert!(!length.is_finite());
            }
            other => panic!("se esperaba NonFiniteLength para {bad}, llegó {other:?}"),
        }
    }
}

/// Longitud por encima de [`MAX_COORDINATE`]: se rechaza para que ninguna suma
/// de camino pueda desbordar.
#[test]
fn rejects_an_edge_length_above_the_declared_bound() {
    let err = Tree::new(2, &[edge(0, 1, MAX_COORDINATE * 10.0)]).unwrap_err();
    match err {
        TreeError::LengthOutOfRange { edge, max, .. } => {
            assert_eq!(edge, 0);
            assert_eq!(max, MAX_COORDINATE);
        }
        other => panic!("se esperaba LengthOutOfRange, llegó {other:?}"),
    }
}

/// HOJAS DUPLICADAS: dos aristas que unen el mismo par de nodos.
///
/// Es la forma más común de "duplicar una punta": añadir dos veces la misma
/// pata. Estructuralmente es un ciclo de longitud 2, pero el error lo dice con
/// su nombre y señala a las DOS aristas culpables — el error debe nombrar la
/// causa, no el síntoma (mismo criterio que `skeleton`, que comprueba la
/// simplicidad ANTES que el área para no reportar un lazo como "degenerado").
#[test]
fn rejects_duplicate_edges_naming_both_culprits_instead_of_calling_it_a_cycle() {
    let err = Tree::new(3, &[edge(0, 1, 1.0), edge(0, 2, 1.0), edge(1, 0, 2.0)]).unwrap_err();
    assert_eq!(
        err,
        TreeError::DuplicateEdge {
            edge: 2,
            other: 0,
            a: 0,
            b: 1,
        }
    );
    assert!(err.to_string().contains("paralelas"));
}

/// Un BUCLE (arista de un nodo a sí mismo) se reporta como bucle, no como ciclo.
#[test]
fn rejects_a_self_loop_with_its_own_name() {
    let err = Tree::new(3, &[edge(0, 1, 1.0), edge(1, 1, 1.0)]).unwrap_err();
    assert_eq!(err, TreeError::SelfLoop { edge: 1, node: 1 });
}

/// Aristas que referencian nodos inexistentes.
#[test]
fn rejects_edges_referencing_nodes_out_of_range() {
    let err = Tree::new(2, &[edge(0, 7, 1.0)]).unwrap_err();
    assert_eq!(
        err,
        TreeError::NodeOutOfRange {
            edge: 0,
            node: 7,
            node_count: 2
        }
    );
}

/// Un árbol de menos de 2 nodos no tiene puntas.
#[test]
fn rejects_trees_with_fewer_than_two_nodes() {
    assert_eq!(Tree::new(0, &[]).unwrap_err(), TreeError::TooFewNodes(0));
    assert_eq!(Tree::new(1, &[]).unwrap_err(), TreeError::TooFewNodes(1));
}

/// El árbol MÍNIMO: dos nodos y una arista. Sus dos nodos son hojas — es una
/// sola punta vista desde los dos extremos, y el caso base que rompe las
/// implementaciones que asumen "toda hoja cuelga de un interior".
#[test]
fn the_minimal_tree_is_two_leaves_joined_by_one_edge() {
    let tree = Tree::new(2, &[edge(0, 1, 3.0)]).unwrap();
    assert_eq!(tree.leaves(), &[0, 1]);
    assert_eq!(tree.path_length(0, 1).unwrap(), 3.0);
    assert_eq!(tree.leaf_path_lengths().get(0, 1).unwrap(), 3.0);

    // A distancia 3 sobre el papel, la escala máxima es 1 y el par está tenso.
    let positions = [pt(0.0, 0.0), pt(3.0, 0.0)];
    assert_eq!(max_scale(&tree, &positions).unwrap(), 1.0);
    let active = active_paths(&tree, &positions, 1.0, 0.0).unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].slack, 0.0);
}

// ---------------------------------------------------------------------------
// Rechazo de posiciones
// ---------------------------------------------------------------------------

/// El número de posiciones tiene que coincidir con el número de HOJAS, no con el
/// de nodos. Es el error que va a cometer todo el mundo al usar este módulo, así
/// que el mensaje dice los dos números.
#[test]
fn rejects_a_positions_vector_that_does_not_match_the_leaf_count() {
    let tree = bird_base_tree(); // 5 nodos, 4 hojas.
    let err = max_scale(&tree, &[pt(0.0, 0.0); 5]).unwrap_err();
    assert_eq!(
        err,
        PositionsError::LeafCountMismatch {
            expected: 4,
            got: 5
        }
    );
}

/// Posiciones no finitas: error explicativo, jamás un NaN propagándose hasta el
/// optimizador de 5.4.
#[test]
fn rejects_non_finite_positions() {
    let tree = bird_base_tree();
    let positions = [pt(0.0, 0.0), pt(1.0, f64::NAN), pt(1.0, 1.0), pt(0.0, 1.0)];
    assert_eq!(
        max_scale(&tree, &positions).unwrap_err(),
        PositionsError::NonFinitePosition { leaf: 1, node: 2 }
    );
    assert_eq!(
        tree_condition_check(&tree, &positions, 1.0, 0.0).unwrap_err(),
        TreeConditionFailure::Positions(PositionsError::NonFinitePosition { leaf: 1, node: 2 })
    );
}

/// Coordenadas por encima de [`MAX_COORDINATE`]: se rechazan ANTES de que la
/// distancia pueda desbordar a infinito.
///
/// Sin esta cota, dos hojas en `±1e308` darían `|p_u − p_v| = inf` y `max_scale`
/// devolvería `inf` EN SILENCIO. Una escala infinita es una mentira mucho peor
/// que un error: el optimizador de 5.4 la creería.
#[test]
fn rejects_coordinates_that_could_overflow_the_distance() {
    let tree = bird_base_tree();
    let positions = [
        pt(-1e300, 0.0),
        pt(1e300, 0.0),
        pt(1.0, 1.0),
        pt(0.0, 1.0),
    ];
    match max_scale(&tree, &positions).unwrap_err() {
        PositionsError::CoordinateOutOfRange { leaf, max, .. } => {
            assert_eq!(leaf, 0);
            assert_eq!(max, MAX_COORDINATE);
        }
        other => panic!("se esperaba CoordinateOutOfRange, llegó {other:?}"),
    }
}

/// Escala y tolerancia inválidas se distinguen entre sí y de las posiciones.
#[test]
fn rejects_invalid_scale_and_tolerance_separately() {
    let tree = bird_base_tree();
    let positions = [pt(0.0, 0.0), pt(1.0, 0.0), pt(1.0, 1.0), pt(0.0, 1.0)];

    assert_eq!(
        tree_condition_check(&tree, &positions, -1.0, 0.0).unwrap_err(),
        TreeConditionFailure::InvalidScale(-1.0)
    );
    assert!(matches!(
        tree_condition_check(&tree, &positions, f64::NAN, 0.0).unwrap_err(),
        TreeConditionFailure::InvalidScale(s) if s.is_nan()
    ));
    assert_eq!(
        tree_condition_check(&tree, &positions, 1.0, -1e-9).unwrap_err(),
        TreeConditionFailure::InvalidTolerance(-1e-9)
    );

    // `scale = 0` es VÁLIDO: la condición se cumple trivialmente (0 ≥ 0).
    assert!(tree_condition_check(&tree, &positions, 0.0, 0.0).is_ok());
}

/// Dos hojas en la MISMA posición dan `max_scale == 0`, y eso no es un caso
/// especial ni un error: es la verdad. A escala 0 la condición se cumple; a
/// cualquier escala positiva, ese par viola.
#[test]
fn two_leaves_at_the_same_point_give_max_scale_zero_and_that_is_not_an_error() {
    let tree = bird_base_tree();
    let positions = [pt(0.0, 0.0), pt(0.0, 0.0), pt(1.0, 1.0), pt(0.0, 1.0)];

    assert_eq!(max_scale(&tree, &positions).unwrap(), 0.0);
    assert!(tree_condition_check(&tree, &positions, 0.0, 0.0).is_ok());

    let failure = tree_condition_check(&tree, &positions, 1e-9, 0.0).unwrap_err();
    let violations = path_violations(&failure);
    assert!(violations.iter().any(|v| v.leaves == (0, 1)));
}

// ---------------------------------------------------------------------------
// Consultas fuera de rango
// ---------------------------------------------------------------------------

#[test]
fn path_length_rejects_unknown_nodes_instead_of_panicking() {
    let tree = bird_base_tree();
    assert_eq!(tree.path_length(0, 9).unwrap_err(), TreeError::UnknownNode(9));
    assert_eq!(tree.path_length(9, 0).unwrap_err(), TreeError::UnknownNode(9));
    assert_eq!(tree.degree(9), None);
    assert_eq!(tree.leaf_index(0), None, "el nodo 0 es interior, no una hoja");
    assert_eq!(tree.leaf_index(3), Some(2));
    assert!(tree.leaf_path_lengths().get(0, 9).is_none());
}

/// Las aristas se guardan en FORMA CANÓNICA, no en el orden de entrada. Es parte
/// del contrato y 5.4 va a depender de ello.
#[test]
fn edges_are_stored_in_canonical_form_not_input_order() {
    let tree = Tree::new(3, &[edge(2, 1, 5.0), edge(1, 0, 7.0)]).unwrap();
    assert_eq!(
        tree.edges(),
        &[edge(0, 1, 7.0), edge(1, 2, 5.0)],
        "a < b, y ordenadas por (a, b)"
    );
}
