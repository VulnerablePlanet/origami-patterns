//! Tests del empaquetado de Lang (Fase 5.4).
//!
//! La definición de HECHO del proyecto (principio 4 del plan) son estos tests:
//! no "compila y se ve bien", sino GARANTÍAS matemáticas con ORÁCULOS
//! INDEPENDIENTES del algoritmo. Aquí hay DOS oráculos, y ninguno de los dos
//! sabe nada de cómo está escrito el optimizador:
//!
//! 1. **La Fase 5.3.** El optimizador PROPONE y `engine::tree` —escrito por otro,
//!    con su propio oráculo (la condición de los cuatro puntos de Buneman)—
//!    DISPONE. Todo lo que salga de `packing_search` tiene que pasar
//!    `tree_condition_check` a la escala que afirma, con tolerancia CERO. Un
//!    optimizador que devuelve una escala que su propia solución no soporta es el
//!    peor bug posible en este módulo, y [`every_packing_is_feasible_at_the_scale_it_claims`]
//!    lo hace imposible.
//! 2. **La literatura.** Para un árbol ESTRELLA de hojas iguales, el problema de
//!    Lang colapsa EXACTAMENTE en un problema clásico con óptimos DEMOSTRADOS y
//!    tabulados desde los años 60 (ver [`star_trees_never_beat_the_proven_optimum`]).
//!    Que el optimizador no pueda superarlos es una comprobación de corrección
//!    que no depende de nada de este repositorio.
//!
//! Los tests CORAZÓN llevan la aritmética verificada A MANO en su doc-comment,
//! igual que `tree_test.rs` y `flat_fold_test.rs`.

use engine::packing::{
    packing_search, FeasiblePacking, PackingError, SearchOptions, SearchTermination, SquarePaper,
    MAX_LEAVES,
};
use engine::tree::{self, Tree, TreeEdge, MAX_COORDINATE};
use nalgebra::Point2;
use proptest::prelude::*;

fn edge(a: usize, b: usize, length: f64) -> TreeEdge {
    TreeEdge::new(a, b, length)
}

/// Árbol ESTRELLA: `n` hojas de longitud `length` colgando de un nodo central.
///
/// Es la forma canónica del método del árbol (la base del pájaro es la de 4
/// puntas) y la que conecta con la literatura: en una estrella, el camino entre
/// dos hojas cualesquiera son sus DOS aristas, así que `pathLength(i,j) = 2·length`
/// para TODOS los pares. Ver [`star_trees_never_beat_the_proven_optimum`].
fn star_tree(leaves: usize, length: f64) -> Tree {
    let edges: Vec<TreeEdge> = (1..=leaves).map(|i| edge(0, i, length)).collect();
    Tree::new(leaves + 1, &edges).expect("una estrella es un árbol")
}

/// Árbol de la BASE DEL PÁJARO del enunciado de la Fase 5.4: cuatro puntas de
/// longitud 1 colgando de un nodo central.
///
/// ```text
///        1                nodo 0 = centro (interior)
///        |                nodos 1..4 = las cuatro puntas
///   4 -- 0 -- 2           cada arista mide 1
///        |
///        3
/// ```
fn bird_base_tree() -> Tree {
    star_tree(4, 1.0)
}

/// Opciones BARATAS para las proptests. La búsqueda por defecto (32 arranques ×
/// 2000 iteraciones) es milisegundos, pero multiplicada por cientos de casos de
/// proptest y sin optimizar (los tests corren en `debug`) se iría de las manos.
/// Lo que las proptests comprueban son INVARIANTES (factibilidad, determinismo),
/// y un invariante no necesita una búsqueda buena: tiene que cumplirse también
/// con una mala. Es más: con pocos arranques la salida es PEOR, y una salida peor
/// es un test MÁS exigente para la factibilidad.
fn cheap_options(seed: u64) -> SearchOptions {
    SearchOptions {
        seed,
        restarts: 3,
        max_iterations: 150,
    }
}

/// Genera un árbol ALEATORIO válido por construcción: el nodo `i` (para `i ≥ 1`)
/// se cuelga de un nodo escogido en `0..i`. Eso hace imposible el ciclo y
/// garantiza la conexión, así que la estrategia genera SOLO árboles y no está
/// midiendo el validador de `Tree` — está midiendo el empaquetado. Es la misma
/// estrategia que `tree_test.rs`, a propósito: el generador es de la 5.3 y aquí
/// se reutiliza su contrato.
fn arb_tree() -> impl Strategy<Value = Tree> {
    (3usize..=10).prop_flat_map(|n| {
        let parents = (1..n).map(|i| 0..i).collect::<Vec<_>>();
        let lengths = prop::collection::vec(0.05f64..5.0, n - 1);
        (Just(n), parents, lengths).prop_map(|(n, parents, lengths)| {
            let edges: Vec<TreeEdge> = (1..n)
                .map(|i| edge(parents[i - 1], i, lengths[i - 1]))
                .collect();
            Tree::new(n, &edges).expect("la construcción por padres siempre da un árbol")
        })
    })
}

/// Comprueba las DOS garantías que `FeasiblePacking` promete en su tipo. Es la
/// función que hace de puente con el oráculo de la Fase 5.3.
fn assert_feasible(tree: &Tree, paper: &SquarePaper, packing: &FeasiblePacking) {
    assert_eq!(
        packing.positions().len(),
        tree.leaves().len(),
        "una posición por hoja"
    );
    for (i, &p) in packing.positions().iter().enumerate() {
        assert!(
            paper.contains(p),
            "la hoja {i} en {p:?} se salió del papel de lado {}",
            paper.size()
        );
    }
    // EL ORÁCULO: lo dice la 5.3, con TOLERANCIA CERO, no este módulo.
    assert!(
        tree::tree_condition_check(tree, packing.positions(), packing.best_found_scale(), 0.0)
            .is_ok(),
        "la escala afirmada {} NO la soporta la propia solución devuelta",
        packing.best_found_scale()
    );
}

// ---------------------------------------------------------------------------
// 1. EL ORÁCULO: la Fase 5.3 tiene la última palabra
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// EL TEST DEL MÓDULO — sea cual sea el árbol, sea cual sea la semilla, sea
    /// cual sea el papel, TODA salida es FACTIBLE a la escala que afirma.
    ///
    /// POR QUÉ es un oráculo de verdad y no una tautología: `packing_search` NO
    /// comprueba la factibilidad con el mismo código con el que la produce. La
    /// produce con un ascenso sobre una puntuación interna, y la CERTIFICA
    /// llamando a `tree::max_scale` y `tree::tree_condition_check` — módulo de
    /// otra fase, con su propio oráculo independiente (la condición de los cuatro
    /// puntos de Buneman). Si el optimizador se inventara medio ULP de escala de
    /// más, este test lo caza, porque la 5.3 no le debe ningún favor.
    ///
    /// Y se comprueba con TOLERANCIA CERO, que es lo que hace que la garantía del
    /// tipo `FeasiblePacking` no tenga asteriscos. Ver `packing::certify_scale`:
    /// `max_scale` sale de una división redondeada, así que devolverlo tal cual
    /// podría pasarse por un ULP; el módulo baja los poquísimos ULPs necesarios
    /// para poder prometer factibilidad EXACTA en vez de "factible salvo ruido".
    #[test]
    fn every_packing_is_feasible_at_the_scale_it_claims(
        tree in arb_tree(),
        seed in any::<u64>(),
        size in 0.1f64..10.0,
    ) {
        let paper = SquarePaper::new(size).unwrap();
        let packing = packing_search(&tree, &paper, &cheap_options(seed)).unwrap();

        prop_assert_eq!(packing.positions().len(), tree.leaves().len());
        for (i, &p) in packing.positions().iter().enumerate() {
            prop_assert!(paper.contains(p), "la hoja {} en {:?} se salió del papel", i, p);
        }
        prop_assert!(
            packing.best_found_scale().is_finite() && packing.best_found_scale() >= 0.0,
            "escala absurda: {}", packing.best_found_scale()
        );
        prop_assert!(
            tree::tree_condition_check(
                &tree, packing.positions(), packing.best_found_scale(), 0.0
            ).is_ok(),
            "la escala afirmada {} NO la soporta la solución devuelta",
            packing.best_found_scale()
        );
    }

    /// La escala afirmada NUNCA supera a `tree::max_scale` de sus propias
    /// posiciones, que es por definición la mayor admisible para ellas.
    ///
    /// Es la otra mitad del oráculo anterior: aquel comprueba que la escala no se
    /// pasa (factible); este, que tampoco se queda corta más allá de los pocos
    /// ULPs de la certificación. Un optimizador que devolviera `scale = 0` sería
    /// FACTIBLE siempre y pasaría el test de arriba tan campante; este lo caza.
    #[test]
    fn the_claimed_scale_is_max_scale_up_to_the_ulps_of_certification(
        tree in arb_tree(),
        seed in any::<u64>(),
    ) {
        let paper = SquarePaper::new(1.0).unwrap();
        let packing = packing_search(&tree, &paper, &cheap_options(seed)).unwrap();
        let exact = tree::max_scale(&tree, packing.positions()).unwrap();

        prop_assert!(
            packing.best_found_scale() <= exact,
            "la escala afirmada {} SUPERA a max_scale {} de sus propias posiciones",
            packing.best_found_scale(), exact
        );
        // Y no se queda corta: la certificación baja como mucho unos pocos ULPs.
        prop_assert!(
            exact - packing.best_found_scale() <= 1e-12 * (1.0 + exact),
            "la escala afirmada {} se queda muy por debajo de max_scale {}",
            packing.best_found_scale(), exact
        );
    }

    /// En el empaquetado devuelto SIEMPRE hay al menos un camino ACTIVO.
    ///
    /// Es la premisa que Lang ASUME en §6.1 —*"Once a pattern of nodes and active
    /// constraints is found that forms a network of active polygons…"*— y lo que
    /// la Fase 5.5 (molécula) necesita como frontera de sus polígonos. Sin
    /// caminos activos no hay ningún polígono activo sobre el que aplicar el
    /// Teorema 4 de Lang, y el empaquetado no serviría para nada aguas abajo.
    ///
    /// Que aparezcan no es casualidad ni mérito del optimizador: es la definición
    /// de `max_scale`. La escala es el MÍNIMO de los cocientes `d/l`, así que el
    /// par que alcanza ese mínimo queda tenso por construcción. Ese es justo el
    /// puente entre 5.3 y 5.4 que documenta `tree::max_scale`, y por eso la
    /// tolerancia con la que se buscan los activos no puede ser cero: la escala
    /// certificada está unos ULPs POR DEBAJO del mínimo exacto (ver
    /// `certify_scale`), así que el par mínimo tiene una holgura de ULPs en vez de
    /// cero clavado. Con tolerancia cero este test fallaría por el redondeo, no
    /// por la geometría.
    #[test]
    fn the_returned_packing_always_has_at_least_one_active_path(
        tree in arb_tree(),
        seed in any::<u64>(),
    ) {
        let paper = SquarePaper::new(1.0).unwrap();
        let packing = packing_search(&tree, &paper, &cheap_options(seed)).unwrap();
        let scale = packing.best_found_scale();
        let tolerance = 1e-9 * (1.0 + scale);

        let active = tree::active_paths(&tree, packing.positions(), scale, tolerance)
            .expect("la solución es factible, luego los caminos activos están definidos");
        prop_assert!(
            !active.is_empty(),
            "el empaquetado devuelto (escala {}) no deja NINGÚN camino tenso", scale
        );
    }

    // -----------------------------------------------------------------------
    // 2. Monotonía
    // -----------------------------------------------------------------------

    /// MONOTONÍA (el teorema): alargar una arista NO puede aumentar la escala
    /// admisible de unas posiciones DADAS.
    ///
    /// Es un oráculo ESTRUCTURAL y exacto, completamente independiente del
    /// algoritmo. La razón es de una línea: alargar una arista solo puede hacer
    /// CRECER (o dejar igual) la longitud de cada camino `l_ij`, y
    ///
    /// ```text
    ///     max_scale(P) = min sobre pares de |p_u − p_v| / l_ij
    /// ```
    ///
    /// es decreciente en cada `l_ij` con las posiciones fijas. Ningún numerador
    /// cambia. Así que el mínimo solo puede bajar.
    ///
    /// Se comprueba aplicándolo a la SALIDA REAL del empaquetado, no a posiciones
    /// inventadas: la escala que el árbol alargado admite en el empaquetado que se
    /// encontró para el árbol original nunca supera a la que se afirmó.
    #[test]
    fn lengthening_an_edge_cannot_increase_the_scale_of_the_packing_found(
        tree in arb_tree(),
        seed in any::<u64>(),
        extra in 0.01f64..3.0,
        which in any::<prop::sample::Index>(),
    ) {
        let paper = SquarePaper::new(1.0).unwrap();
        let packing = packing_search(&tree, &paper, &cheap_options(seed)).unwrap();

        // Alargar UNA arista, dejando el resto igual.
        let mut edges: Vec<TreeEdge> = tree.edges().to_vec();
        let idx = which.index(edges.len());
        edges[idx].length += extra;
        let longer = Tree::new(tree.node_count(), &edges).unwrap();

        // Mismo árbol, mismas hojas, mismas posiciones: solo cambian las `l_ij`.
        let before = packing.best_found_scale();
        let after = tree::max_scale(&longer, packing.positions()).unwrap();
        prop_assert!(
            after <= before + 1e-12 * (1.0 + before),
            "alargar la arista {} subió la escala de {} a {}", idx, before, after
        );
    }

    // -----------------------------------------------------------------------
    // 3. Determinismo
    // -----------------------------------------------------------------------

    /// Misma entrada + misma semilla → misma salida BIT A BIT.
    ///
    /// El assert es sobre BITS y no con tolerancia, por la lección de 5.1c
    /// (`docs/plan.md`): una garantía de determinismo comprobada con tolerancia no
    /// es una garantía de determinismo, es una garantía de que las dos corridas se
    /// parecen. Aquí no hay excusa para que difieran: el PRNG es SplitMix64 vive
    /// en el propio módulo y la aritmética es la misma en ambas corridas.
    #[test]
    fn the_same_seed_reproduces_the_same_packing_bit_for_bit(
        tree in arb_tree(),
        seed in any::<u64>(),
        size in 0.5f64..4.0,
    ) {
        let paper = SquarePaper::new(size).unwrap();
        let a = packing_search(&tree, &paper, &cheap_options(seed)).unwrap();
        let b = packing_search(&tree, &paper, &cheap_options(seed)).unwrap();

        prop_assert_eq!(
            a.best_found_scale().to_bits(), b.best_found_scale().to_bits(),
            "la escala cambió entre dos corridas con la misma semilla"
        );
        prop_assert_eq!(a.positions().len(), b.positions().len());
        for (i, (p, q)) in a.positions().iter().zip(b.positions()).enumerate() {
            prop_assert_eq!(p.x.to_bits(), q.x.to_bits(), "la hoja {} cambió en x", i);
            prop_assert_eq!(p.y.to_bits(), q.y.to_bits(), "la hoja {} cambió en y", i);
        }
        prop_assert_eq!(a.termination(), b.termination());
        prop_assert_eq!(a.winning_restart(), b.winning_restart());
    }

    /// PERMUTAR las aristas de entrada (y voltear sus extremos) NO cambia el
    /// empaquetado, BIT A BIT.
    ///
    /// Es el alcance EXACTO que el módulo promete, ni más ni menos, y se sostiene
    /// por una razón concreta: `Tree` es canónico bajo permutación de aristas e
    /// intercambio de extremos (contrato de la 5.3), y aquí todo —el orden de las
    /// hojas, la tabla de pares, el reparto de arranques— se deriva del `Tree`, no
    /// de la lista de aristas que entró.
    ///
    /// Ojo con lo que este test NO comprueba, que el módulo declara como límite:
    /// la invarianza bajo REETIQUETADO de nodos. Reetiquetar reordena
    /// `Tree::leaves()`, y el orden de las hojas decide qué punto de arranque
    /// recibe cada una y en qué orden se acumulan los subgradientes (`a+b+c` no es
    /// asociativo en f64). `tree` sí puede prometerlo porque canonicaliza su suma
    /// por el MULTICONJUNTO de longitudes; una búsqueda no tiene ningún
    /// multiconjunto que canonicalizar, porque su estado ES el vector de
    /// posiciones. Ver [`relabeling_nodes_is_a_declared_limit_not_a_promise`].
    #[test]
    fn permuting_the_input_edges_does_not_change_the_packing(
        tree in arb_tree(),
        seed in any::<u64>(),
        shuffle in any::<u64>(),
    ) {
        let mut shuffled: Vec<TreeEdge> = tree.edges().to_vec();
        let mut rng = shuffle | 1;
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

        let paper = SquarePaper::new(1.0).unwrap();
        let a = packing_search(&tree, &paper, &cheap_options(seed)).unwrap();
        let b = packing_search(&rebuilt, &paper, &cheap_options(seed)).unwrap();

        prop_assert_eq!(
            a.best_found_scale().to_bits(), b.best_found_scale().to_bits(),
            "la escala cambió al permutar las aristas de entrada"
        );
        for (i, (p, q)) in a.positions().iter().zip(b.positions()).enumerate() {
            prop_assert_eq!(p.x.to_bits(), q.x.to_bits(), "la hoja {} cambió en x", i);
            prop_assert_eq!(p.y.to_bits(), q.y.to_bits(), "la hoja {} cambió en y", i);
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Test CORAZÓN — óptimo CONOCIDO y verificado a mano
// ---------------------------------------------------------------------------

/// CORAZÓN — la base del pájaro sobre el cuadrado unidad alcanza EXACTAMENTE la
/// escala óptima `1/2`, y el óptimo son las cuatro esquinas.
///
/// # La cuenta, a mano
///
/// ÁRBOL: estrella de 4 puntas de longitud `1` alrededor del nodo 0. Las hojas
/// son los nodos 1, 2, 3, 4. Todo camino entre dos hojas pasa por el centro y usa
/// DOS aristas:
///
/// ```text
///     pathLength(i, j) = 1 + 1 = 2     para los 6 pares
/// ```
///
/// PAPEL: el cuadrado unidad `[0,1]²`.
///
/// La escala admisible de unas posiciones es
/// `max_scale(P) = min sobre pares |p_i − p_j| / 2`, así que MAXIMIZARLA sobre
/// `P ⊂ [0,1]²` es exactamente maximizar la MÍNIMA DISTANCIA entre 4 puntos del
/// cuadrado unidad, dividida por 2:
///
/// ```text
///     escala óptima = d_4 / 2      donde  d_4 = max min |p_i − p_j|
/// ```
///
/// # Por qué `d_4 = 1`: DEMOSTRACIÓN, no una tabla
///
/// Las cuatro esquinas dan `d = 1` (los lados miden 1, las diagonales √2, el
/// mínimo es 1), luego `d_4 ≥ 1`. Falta ver que no se puede mejorar. Supongamos
/// 4 puntos del cuadrado unidad con TODAS las distancias `> 1`. Dos casos:
///
/// * **En posición convexa** (cuadrilátero `ABCD`): sus cuatro ángulos interiores
///   suman `2π`, luego alguno es `≥ π/2`; digamos el de `B`. Como `cos(∠ABC) ≤ 0`,
///   el teorema del coseno da
///
///   ```text
///       AC² = AB² + BC² − 2·AB·BC·cos(∠ABC) ≥ AB² + BC² > 1 + 1 = 2
///   ```
///
///   luego `AC > √2`, que es el DIÁMETRO del cuadrado unidad. Imposible.
///
/// * **Uno dentro** (`D` en el triángulo `ABC`): los tres ángulos en `D` suman
///   `2π`, luego alguno es `≥ 2π/3`; digamos `∠ADB`. Como `cos(∠ADB) ≤ −1/2`,
///
///   ```text
///       AB² = AD² + DB² − 2·AD·DB·cos(∠ADB) ≥ AD² + DB² + AD·DB > 1 + 1 + 1 = 3
///   ```
///
///   luego `AB > √3 > √2`. Imposible también.
///
/// Así que alguna distancia es `≤ 1`, o sea `d_4 ≤ 1`. Con la cota de abajo,
/// `d_4 = 1` EXACTO, alcanzado en las cuatro esquinas.
///
/// **Escala óptima = 1/2, y este test comprueba que el optimizador la alcanza.**
///
/// # Coherencia con la Fase 5.3
///
/// El mismo dibujo está en `tree_test.rs::a_tree_too_big_for_its_paper_reports_all_six_pairs_with_their_residuals`,
/// que verifica a mano `max_scale = 0.5` para este árbol EN las cuatro esquinas.
/// Aquel test daba las posiciones; este las ENCUENTRA. Que los dos números
/// coincidan es la costura entre las dos fases.
///
/// # El resultado real, sin maquillar
///
/// Lo alcanza, y EXACTO (bit a bit `0.5`), no dentro de una tolerancia. Ver
/// [`star_trees_never_beat_the_proven_optimum`] para los casos en los que NO
/// llega al óptimo conocido, que también están medidos y declarados.
#[test]
fn bird_base_on_the_unit_square_reaches_the_known_optimal_scale_of_one_half() {
    let tree = bird_base_tree();
    assert_eq!(tree.leaves(), &[1, 2, 3, 4], "las 4 puntas son las 4 hojas");

    // Los 6 caminos miden 2 EXACTO (1 + 1 es exacto en binario).
    let d = tree.leaf_path_lengths();
    for i in 0..4 {
        for j in (i + 1)..4 {
            assert_eq!(d.get(i, j).unwrap(), 2.0, "pathLength({i},{j})");
        }
    }

    let paper = SquarePaper::new(1.0).unwrap();
    let packing = packing_search(&tree, &paper, &SearchOptions::default()).unwrap();
    assert_feasible(&tree, &paper, &packing);

    // d_4 = 1 (demostrado arriba) → escala óptima = 1/2. Y sale EXACTA.
    assert_eq!(
        packing.best_found_scale(),
        0.5,
        "el óptimo demostrado es 1/2 y el optimizador tiene que alcanzarlo EXACTO"
    );

    // Y las posiciones son, en efecto, las cuatro esquinas: cada esquina del papel
    // está ocupada por exactamente una hoja.
    let corners = [
        Point2::new(0.0, 0.0),
        Point2::new(1.0, 0.0),
        Point2::new(0.0, 1.0),
        Point2::new(1.0, 1.0),
    ];
    for c in corners {
        assert_eq!(
            packing.positions().iter().filter(|p| **p == c).count(),
            1,
            "la esquina {c:?} tiene que estar ocupada por exactamente una punta"
        );
    }
}

/// CORAZÓN (continuación) — en el óptimo de la base del pájaro los caminos
/// ACTIVOS son los 4 LADOS del cuadrado, y las diagonales tienen holgura.
///
/// # La cuenta, a mano
///
/// Con las puntas en las esquinas y `s = 1/2`, cada par necesita
/// `|p_i − p_j| ≥ 0.5 · 2 = 1`:
///
/// ```text
///     4 lados:      1     ≥ 1   ✓  con IGUALDAD → caminos ACTIVOS
///     2 diagonales: 1.414 ≥ 1   ✓  con holgura 0.414
/// ```
///
/// # Por qué importa (punto 3 de la DoD)
///
/// No es decoración: es la PREMISA que Lang asume en §6.1 y la entrada de la Fase
/// 5.5. Por el Teorema 3 de Lang, *"Every active path is either a crease or the
/// edge of the square"* — y aquí los 4 activos son literalmente los bordes del
/// papel. Las diagonales de la base del pájaro SÍ son creases, pero NO son
/// caminos activos: las genera la molécula (5.5), no el empaquetado. Que el
/// módulo distinga esas dos cosas es justo lo que se comprueba.
///
/// La tolerancia es CERO: en las esquinas exactas, `|p_i − p_j| = 1.0` y
/// `s · pathLength = 0.5 · 2 = 1.0` son el MISMO f64. Si los lados solo salieran
/// activos con una tolerancia generosa, el módulo estaría detectando ruido y
/// llamándolo estructura del crease pattern.
#[test]
fn at_the_bird_base_optimum_the_active_paths_are_the_four_square_edges() {
    let tree = bird_base_tree();
    let paper = SquarePaper::new(1.0).unwrap();
    let packing = packing_search(&tree, &paper, &SearchOptions::default()).unwrap();

    assert_eq!(packing.best_found_scale(), 0.5);

    // TOLERANCIA CERO: igualdad exacta, no "casi".
    let active = tree::active_paths(&tree, packing.positions(), 0.5, 0.0)
        .expect("la solución es factible a s = 1/2");
    assert_eq!(
        active.len(),
        4,
        "los 4 LADOS están tensos; las 2 diagonales tienen holgura √2 − 1"
    );
    for a in &active {
        assert_eq!(a.slack, 0.0, "el lado {:?} no está tenso EXACTAMENTE", a.leaves);
        assert_eq!(a.paper_distance, 1.0, "un lado del cuadrado mide 1");
        assert_eq!(a.path_length, 2.0);
    }
}

// ---------------------------------------------------------------------------
// 5. EL SEGUNDO ORÁCULO: la literatura
// ---------------------------------------------------------------------------

/// ORÁCULO INDEPENDIENTE — sobre árboles ESTRELLA, el optimizador NUNCA supera el
/// óptimo DEMOSTRADO en la literatura, y se queda muy cerca de él.
///
/// # Por qué una estrella conecta con un problema clásico
///
/// En una estrella de `n` hojas de longitud `L`, el camino entre dos hojas
/// cualesquiera son sus dos aristas: `pathLength(i,j) = 2L` para TODOS los pares.
/// La función objetivo colapsa:
///
/// ```text
///     max_scale(P) = min |p_i − p_j| / (2L) = (min |p_i − p_j|) / (2L)
/// ```
///
/// así que maximizarla sobre `[0,1]²` es EXACTAMENTE el problema clásico de
/// *spreading points*: repartir `n` puntos en el cuadrado unidad maximizando la
/// mínima distancia entre ellos. Con `L = 1`:
///
/// ```text
///     escala óptima = d_n / 2
/// ```
///
/// # Los valores, y de dónde salen
///
/// `d_n` está RESUELTO y demostrado para `n` pequeño desde los años 60 (el
/// problema es equivalente, por una biyección clásica, al de empaquetar `n`
/// círculos iguales en un cuadrado; J. Schaer y A. Meir resolvieron los primeros
/// casos, y hoy hay demostraciones para `n ≤ 30`):
///
/// ```text
///     n     d_n              valor
///     2     √2               1.41421…
///     3     √6 − √2          1.03527…
///     4     1                1           ← demostrado en el test CORAZÓN
///     5     √2/2             0.70710…
///     6     √13/6            0.60092…
/// ```
///
/// Referencias: J. Schaer y A. Meir, "On a geometric extremum problem",
/// *Canadian Mathematical Bulletin* 8 (1965), pp. 21–27; y la recopilación de
/// H. T. Croft, K. J. Falconer y R. K. Guy, *Unsolved Problems in Geometry*,
/// Springer, 1991, problema D5.
///
/// # Qué comprueba este test, y por qué el sentido de la desigualdad es LA clave
///
/// La aserción PRINCIPAL es `encontrado ≤ óptimo`. Ese es el oráculo de
/// CORRECCIÓN, y es genuino: si el optimizador afirmara una escala MAYOR que el
/// óptimo demostrado, o bien su solución es infactible (y mentiría), o bien la
/// literatura lleva sesenta años equivocada. No depende de ninguna línea de este
/// repositorio. Es además la comprobación experimental de que `best_found_scale`
/// es lo que su nombre dice: una COTA INFERIOR del óptimo.
///
/// La aserción secundaria es un SUELO DE CALIDAD (`≥ 99%` del óptimo), y está
/// puesta con margen sobre lo medido de verdad con las opciones por defecto:
///
/// ```text
///     n     fracción del óptimo alcanzada
///     2     1.000000000   (exacto)
///     3     0.999571673   ← el único que NO converge a precisión de máquina
///     4     1.000000000   (exacto, bit a bit)
///     5     1.000000000   (a 7·10⁻¹⁴)
///     6     1.000000000   (a 2·10⁻¹²)
/// ```
///
/// LA VERDAD SOBRE `n = 3`, sin maquillar: es el ÚNICO caso conocido en el que
/// este optimizador no alcanza el óptimo demostrado. Se queda a un `4·10⁻⁴`
/// relativo, y NO es cuestión de presupuesto — se midió con 200 arranques y 50000
/// iteraciones y da lo mismo, porque todos los arranques se ESTANCAN. Su óptimo
/// es el triángulo equilátero inscrito girado 15°, un máximo muy plano en el que
/// las mejoras caen por debajo de lo que el criterio de aceptación estricto puede
/// distinguir. Está DECLARADO como límite, no escondido bajo una tolerancia
/// generosa: el suelo del 99% lo cubre con holgura deliberada para que el test
/// mida el CONTRATO (cota inferior + calidad razonable) y no el dígito 14 de una
/// heurística.
#[test]
fn star_trees_never_beat_the_proven_optimum_and_get_close_to_it() {
    // (n, d_n) — óptimos DEMOSTRADOS, no calculados por este repositorio.
    let known: [(usize, f64); 5] = [
        (2, std::f64::consts::SQRT_2),
        (3, 6.0_f64.sqrt() - 2.0_f64.sqrt()),
        (4, 1.0),
        (5, std::f64::consts::SQRT_2 / 2.0),
        (6, 13.0_f64.sqrt() / 6.0),
    ];
    let paper = SquarePaper::new(1.0).unwrap();

    for (n, d_n) in known {
        let tree = star_tree(n, 1.0);
        // pathLength = 2 para todos los pares → escala óptima = d_n / 2.
        let optimal = d_n / 2.0;
        let packing = packing_search(&tree, &paper, &SearchOptions::default()).unwrap();
        assert_feasible(&tree, &paper, &packing);
        let found = packing.best_found_scale();

        // EL ORÁCULO: superar el óptimo demostrado es imposible. La tolerancia es
        // de redondeo puro (d_n se evalúa aquí con raíces en f64), no de calidad.
        assert!(
            found <= optimal + 1e-12,
            "n={n}: la escala encontrada {found} SUPERA el óptimo demostrado {optimal}. \
             O la solución es infactible, o Schaer y Meir se equivocaron en 1965"
        );

        // Suelo de calidad, con margen sobre lo medido (el peor real es n=3 a
        // 0.99957 del óptimo).
        assert!(
            found >= 0.99 * optimal,
            "n={n}: la escala encontrada {found} está por debajo del 99% del óptimo {optimal}"
        );
    }
}

/// La escala de la base del pájaro sobre un papel de lado `k` es `k` veces la del
/// papel unidad: el problema es HOMOGÉNEO, y eso no depende del optimizador.
///
/// Es un oráculo estructural barato y de verdad: multiplicar el papel por `k`
/// multiplica todas las distancias por `k` y no toca ninguna `l_ij`, así que
/// `max_scale` se multiplica por `k` exactamente. Si el optimizador tuviera una
/// tolerancia o un paso ABSOLUTO escondido (en vez de relativo al papel), este
/// test lo cazaría: la escala dejaría de escalar.
#[test]
fn the_problem_is_homogeneous_in_the_paper_size() {
    let tree = bird_base_tree();
    for k in [0.25f64, 1.0, 7.0, 1000.0] {
        let paper = SquarePaper::new(k).unwrap();
        let packing = packing_search(&tree, &paper, &SearchOptions::default()).unwrap();
        assert_feasible(&tree, &paper, &packing);
        assert_eq!(
            packing.best_found_scale(),
            0.5 * k,
            "con papel de lado {k} la escala óptima es 0.5·{k}"
        );
    }
}

// ---------------------------------------------------------------------------
// 6. Terminación reportada como DATO
// ---------------------------------------------------------------------------

/// Quedarse sin iteraciones NO es un error ni un `Ok` silencioso: es un DATO, y
/// la solución devuelta sigue siendo FACTIBLE.
///
/// Es la misma doctrina que `flat_fold::DegreeTooLarge`: los límites se declaran.
/// Aquí el límite no impide devolver algo útil —la factibilidad no depende de
/// haber terminado—, así que se reporta en el resultado en vez de en un `Err`.
#[test]
fn running_out_of_iterations_is_reported_as_data_and_the_result_is_still_feasible() {
    let tree = star_tree(5, 1.0);
    let paper = SquarePaper::new(1.0).unwrap();
    let options = SearchOptions {
        seed: 7,
        restarts: 2,
        max_iterations: 1,
    };
    let packing = packing_search(&tree, &paper, &options).unwrap();

    assert_eq!(
        packing.termination(),
        SearchTermination::IterationBudgetExhausted { iterations: 1 },
        "con 1 iteración el ascenso no puede haberse estancado"
    );
    // Y pese a no haber convergido, lo que devuelve es factible.
    assert_feasible(&tree, &paper, &packing);
}

/// Cuando el ascenso sí termina, lo dice — y el nombre de la variante no promete
/// optimalidad global: es `LocallyStalled`, no `Converged`.
#[test]
fn a_finished_search_reports_that_it_stalled_locally_never_that_it_converged() {
    let tree = bird_base_tree();
    let paper = SquarePaper::new(1.0).unwrap();
    let packing = packing_search(&tree, &paper, &SearchOptions::default()).unwrap();
    assert!(matches!(
        packing.termination(),
        SearchTermination::LocallyStalled { .. }
    ));
    assert_eq!(packing.restarts(), 32);
}

/// El arranque 0 es la REJILLA determinista, y para 4 hojas la rejilla `2×2` son
/// las cuatro esquinas: el óptimo del caso canónico se alcanza sin depender de la
/// semilla.
///
/// Lo comprueba con `restarts = 1`, que apaga por completo el multiarranque
/// pseudoaleatorio. Que esto funcione es la razón de que el arranque 0 no sea
/// aleatorio: hace la búsqueda útil y reproducible incluso con el presupuesto
/// mínimo, y con CUALQUIER semilla.
#[test]
fn the_deterministic_grid_start_alone_solves_the_bird_base_for_any_seed() {
    let tree = bird_base_tree();
    let paper = SquarePaper::new(1.0).unwrap();
    for seed in [0u64, 1, 42, u64::MAX] {
        let options = SearchOptions {
            seed,
            restarts: 1,
            max_iterations: 2000,
        };
        let packing = packing_search(&tree, &paper, &options).unwrap();
        assert_eq!(
            packing.best_found_scale(),
            0.5,
            "la rejilla sola tiene que dar el óptimo (semilla {seed})"
        );
        assert_eq!(packing.winning_restart(), 0);
    }
}

/// Semillas DISTINTAS pueden dar resultados distintos — y eso no contradice el
/// determinismo, lo define.
///
/// Existe para que nadie "arregle" el determinismo fijando la semilla dentro del
/// módulo: la garantía es *misma entrada + misma semilla → misma salida*, no
/// *toda semilla da lo mismo*. Se usa un caso con muchos óptimos locales (una
/// estrella de 7 puntas, cuyo óptimo NO es la rejilla) para que las semillas se
/// noten.
///
/// `restarts: 6` y no 2: desde 8.10 los TRES primeros arranques son
/// deterministas (rejilla + dos de perímetro), así que con 2 o 3 el RNG no se
/// usa y todas las semillas coinciden. No se sube el número para que el test
/// pase: se sube porque para probar que la SEMILLA influye hay que llegar a los
/// arranques que la usan. El límite está declarado en `SearchOptions::restarts`.
#[test]
fn different_seeds_may_explore_different_local_optima() {
    let tree = star_tree(7, 1.0);
    let paper = SquarePaper::new(1.0).unwrap();
    let mut scales = Vec::new();
    for seed in 0..6u64 {
        let options = SearchOptions {
            seed,
            restarts: 6,
            max_iterations: 400,
        };
        let packing = packing_search(&tree, &paper, &options).unwrap();
        assert_feasible(&tree, &paper, &packing);
        scales.push(packing.best_found_scale());
    }
    assert!(
        scales.windows(2).any(|w| w[0] != w[1]),
        "con 6 semillas distintas y pocos arranques, alguna debería diferir: {scales:?}"
    );
}

/// REETIQUETAR los nodos SÍ puede cambiar el resultado. Es un LÍMITE DECLARADO
/// del módulo, y este test lo fija para que nadie lo lea como una promesa.
///
/// `tree::path_length` es invariante bit a bit bajo reetiquetado porque
/// canonicaliza su suma por el MULTICONJUNTO de longitudes del camino. Una
/// BÚSQUEDA no puede hacer lo mismo: su estado es el vector de posiciones,
/// indexado por el orden de `Tree::leaves()`, que el reetiquetado permuta. Eso
/// cambia qué punto de arranque recibe cada hoja y en qué orden se acumulan los
/// subgradientes (`a+b+c` no es asociativo en f64).
///
/// Lo que este test comprueba NO es que cambie (podría no cambiar en un caso
/// simétrico), sino que la FACTIBILIDAD y la calidad se conservan: el reetiquetado
/// no rompe nada, solo mueve la búsqueda. La promesa que el módulo hace es la
/// invarianza bajo PERMUTACIÓN DE ARISTAS, que sí está comprobada bit a bit en
/// [`permuting_the_input_edges_does_not_change_the_packing`].
#[test]
fn relabeling_nodes_is_a_declared_limit_not_a_promise() {
    // Mismo árbol estrella descrito con dos etiquetados distintos del centro.
    let centre_first = Tree::new(
        5,
        &[edge(0, 1, 1.0), edge(0, 2, 1.0), edge(0, 3, 1.0), edge(0, 4, 1.0)],
    )
    .unwrap();
    let centre_last = Tree::new(
        5,
        &[edge(4, 0, 1.0), edge(4, 1, 1.0), edge(4, 2, 1.0), edge(4, 3, 1.0)],
    )
    .unwrap();
    assert_eq!(centre_first.leaves(), &[1, 2, 3, 4]);
    assert_eq!(centre_last.leaves(), &[0, 1, 2, 3]);

    let paper = SquarePaper::new(1.0).unwrap();
    let a = packing_search(&centre_first, &paper, &SearchOptions::default()).unwrap();
    let b = packing_search(&centre_last, &paper, &SearchOptions::default()).unwrap();

    // Las dos son FACTIBLES y las dos alcanzan el óptimo: el reetiquetado no
    // degrada nada. Solo NO se promete que los vectores sean idénticos.
    assert_feasible(&centre_first, &paper, &a);
    assert_feasible(&centre_last, &paper, &b);
    assert_eq!(a.best_found_scale(), 0.5);
    assert_eq!(b.best_found_scale(), 0.5);
}

// ---------------------------------------------------------------------------
// 7. Rechazo estructural: cada patología con su error explicativo
// ---------------------------------------------------------------------------

/// Un papel de lado CERO o NEGATIVO no admite ningún empaquetado, y el error lo
/// dice con su nombre. El límite vive en el TIPO `SquarePaper`, no en cada
/// función que reciba un `f64`.
#[test]
fn rejects_a_paper_with_non_positive_size() {
    assert_eq!(
        SquarePaper::new(0.0).unwrap_err(),
        PackingError::NonPositivePaperSize(0.0)
    );
    assert_eq!(
        SquarePaper::new(-3.0).unwrap_err(),
        PackingError::NonPositivePaperSize(-3.0)
    );
    assert!(SquarePaper::new(0.0)
        .unwrap_err()
        .to_string()
        .contains("no admite ningún empaquetado"));
}

/// Papel de lado no finito: NaN e infinito, cada uno rechazado antes de que pueda
/// contaminar una coordenada.
#[test]
fn rejects_a_paper_with_non_finite_size() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        match SquarePaper::new(bad).unwrap_err() {
            PackingError::NonFinitePaperSize(v) => assert!(!v.is_finite()),
            other => panic!("se esperaba NonFinitePaperSize para {bad}, llegó {other:?}"),
        }
    }
}

/// Papel por encima de [`MAX_COORDINATE`]: se rechaza porque por encima de esa
/// cota la Fase 5.3 ya no puede demostrar que la distancia euclídea no desborda a
/// infinito. El límite es de `tree` y este módulo lo HEREDA en vez de
/// reinventarlo con otro número.
#[test]
fn rejects_a_paper_larger_than_the_bound_that_tree_can_measure() {
    match SquarePaper::new(MAX_COORDINATE * 10.0).unwrap_err() {
        PackingError::PaperSizeOutOfRange { max, .. } => assert_eq!(max, MAX_COORDINATE),
        other => panic!("se esperaba PaperSizeOutOfRange, llegó {other:?}"),
    }
    // Y justo en la cota, se acepta: la frontera es inclusiva y está declarada.
    assert!(SquarePaper::new(MAX_COORDINATE).is_ok());
}

/// Una búsqueda con 0 arranques o 0 iteraciones no puede devolver nada, y lo dice
/// en vez de devolver un empaquetado inventado.
#[test]
fn rejects_a_search_budget_that_cannot_produce_anything() {
    let tree = bird_base_tree();
    let paper = SquarePaper::new(1.0).unwrap();

    let no_restarts = SearchOptions {
        seed: 0,
        restarts: 0,
        max_iterations: 100,
    };
    assert_eq!(
        packing_search(&tree, &paper, &no_restarts).unwrap_err(),
        PackingError::NoRestarts
    );

    let no_iterations = SearchOptions {
        seed: 0,
        restarts: 4,
        max_iterations: 0,
    };
    assert_eq!(
        packing_search(&tree, &paper, &no_iterations).unwrap_err(),
        PackingError::NoIterations
    );
}

/// Un árbol con más de [`MAX_LEAVES`] hojas se rechaza con un error, NO se
/// intenta.
///
/// Es la doctrina de `flat_fold::DegreeTooLarge` aplicada aquí: sin tope, un árbol
/// enorme no daría un error, dejaría el proceso colgado — y colgarse no satisface
/// "nunca panic". El límite se DECLARA EN EL TIPO.
#[test]
fn rejects_a_tree_with_more_leaves_than_the_declared_bound() {
    let tree = star_tree(MAX_LEAVES + 1, 1.0);
    let paper = SquarePaper::new(1.0).unwrap();
    assert_eq!(
        packing_search(&tree, &paper, &SearchOptions::default()).unwrap_err(),
        PackingError::TooManyLeaves {
            leaves: MAX_LEAVES + 1,
            max: MAX_LEAVES,
        }
    );

    // Y JUSTO en la cota se acepta: la frontera está declarada y es alcanzable.
    let at_bound = star_tree(MAX_LEAVES, 1.0);
    let cheap = SearchOptions {
        seed: 0,
        restarts: 1,
        max_iterations: 50,
    };
    let packing = packing_search(&at_bound, &paper, &cheap).unwrap();
    assert_feasible(&at_bound, &paper, &packing);
}

/// NO existe el "árbol de una sola hoja", y por eso NO hay un error para él.
///
/// El enunciado de la Fase 5.4 pedía rechazarlo. No se puede, y no por descuido:
/// es IMPOSIBLE de construir. `Tree::new` exige `node_count ≥ 2`, conexo y
/// acíclico, y todo árbol de dos o más nodos tiene AL MENOS dos nodos de grado 1
/// (los extremos de cualquier camino más largo). El caso mínimo —dos nodos y una
/// arista— tiene exactamente dos hojas.
///
/// Añadir una variante `TooFewLeaves` a [`PackingError`] habría sido añadir un
/// error que la función no puede devolver JAMÁS: una forma pequeña de mentir, y
/// exactamente lo que `tree::PositionsError` documenta que no se debe hacer. La
/// garantía la da el constructor de la 5.3, y este test la fija.
#[test]
fn a_single_leaf_tree_cannot_exist_so_there_is_no_error_for_it() {
    // Un solo nodo: ni siquiera es un árbol de origami.
    assert!(Tree::new(1, &[]).is_err());

    // El árbol MÍNIMO tiene dos nodos, y AMBOS son hojas.
    let minimal = Tree::new(2, &[edge(0, 1, 1.0)]).unwrap();
    assert_eq!(minimal.leaves().len(), 2, "el árbol mínimo ya tiene 2 hojas");

    // Y se empaqueta sin ningún caso especial: dos puntas de longitud 1/2 (camino
    // total 1) en el cuadrado unidad se van a dos esquinas OPUESTAS, a distancia
    // √2, luego la escala es √2/1 = √2. Es el caso n=2 de la tabla de
    // `star_trees_never_beat_the_proven_optimum_and_get_close_to_it`.
    let two_flaps = Tree::new(2, &[edge(0, 1, 1.0)]).unwrap();
    let paper = SquarePaper::new(1.0).unwrap();
    let packing = packing_search(&two_flaps, &paper, &SearchOptions::default()).unwrap();
    assert_feasible(&two_flaps, &paper, &packing);
    assert!(
        (packing.best_found_scale() - std::f64::consts::SQRT_2).abs() < 1e-12,
        "dos puntas se van a esquinas opuestas: escala √2, llegó {}",
        packing.best_found_scale()
    );
}

/// Un árbol DEMASIADO GRANDE para su papel no es un error: es una escala pequeña.
///
/// Es la misma decisión de diseño que en `tree::max_scale` (dos hojas en el mismo
/// punto dan `max_scale = 0` y eso no es un caso especial). El número dice la
/// verdad mejor que un `Err`, y el llamador decide qué hacer con una escala
/// diminuta. Aquí: puntas de longitud 1000 en un papel de lado 1 dan la MISMA
/// escala que puntas de longitud 1 en un papel de lado 1/1000 — el problema es
/// homogéneo.
#[test]
fn a_tree_far_too_big_for_its_paper_is_a_small_scale_not_an_error() {
    let huge = star_tree(4, 1000.0);
    let paper = SquarePaper::new(1.0).unwrap();
    let packing = packing_search(&huge, &paper, &SearchOptions::default()).unwrap();
    assert_feasible(&huge, &paper, &packing);

    // pathLength = 2000, esquinas a distancia 1 → escala = 1/2000.
    assert_eq!(packing.best_found_scale(), 0.0005);
}
