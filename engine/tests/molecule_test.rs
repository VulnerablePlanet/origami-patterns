//! Tests de `engine::molecule` (Fase 5.5): la molécula rabbit ear del triángulo.
//!
//! ESTRATEGIA DE ORÁCULOS — qué hace creíble a este módulo:
//!
//! 1. **Los validadores del engine, que no saben nada de moléculas.** El CP que
//!    produce `rabbit_ear_molecule` se pasa por `kawasaki_check`,
//!    `maekawa_check` y `local_flat_foldability_check`: código de otras fases,
//!    con sus propios oráculos y sus propios tests. Que un CP generado aquí los
//!    satisfaga es un oráculo REAL — no hay nada reimplementado contra lo que
//!    compararse. Si la molécula miente, lo cazan.
//! 2. **La aritmética a mano.** El triángulo 3-4-5 tiene incentro, inradio y
//!    tangentes de números enteros, y los cuatro sectores del incentro se
//!    calculan a mano en el doc del test. Si el módulo y el papel discrepan,
//!    uno de los dos está mal y hay que mirar.
//! 3. **Fórmulas independientes del algoritmo.** El inradio se comprueba por
//!    `Área / s` (Herón) contra la distancia punto-recta del incentro a cada
//!    lado; las longitudes de solapa, contra las distancias del ÁRBOL a la
//!    mediana de los tres nodos. Ninguna de esas fórmulas está en `molecule.rs`.
//! 4. **Propiedades sobre triángulos aleatorios**, no solo sobre el fixture
//!    bonito: un test complaciente pasa en el 3-4-5 y falla en un triángulo
//!    obtuso y flaco.

use engine::cp::{CreaseAssignment, CreasePattern, VertexId};
use engine::flat_fold::local_flat_foldability_check;
use engine::fold_state::reflected_fold_frame;
use engine::kawasaki::kawasaki_check;
use engine::layer_order::{exact_layer_order, flat_state_check};
use engine::maekawa::maekawa_check;
use engine::molecule::{
    active_polygon_check, rabbit_ear_molecule, universal_molecule, MoleculeError,
};
use engine::tree::{Tree, TreeEdge};
use nalgebra::Point2;
use proptest::prelude::*;

/// Tolerancia angular de los validadores del engine, coherente con
/// `kawasaki_check` y `local_flat_foldability_check` sobre fixtures exactos.
const ANGLE_TOL: f64 = 1e-9;

/// Tolerancia de actividad para los fixtures, en unidades de papel. Los fixtures
/// son exactos, así que esto es holgadísimo a propósito: no se está calibrando
/// nada, solo dejando pasar el ruido de f64.
const ACTIVE_TOL: f64 = 1e-9;

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// El triángulo rectángulo 3-4-5, elegido porque TODO en él es entero y se puede
/// verificar de cabeza:
///
/// ```text
///     A = (0, 0)    B = (4, 0)    C = (0, 3)
///     lados:  a = |BC| = 5    b = |CA| = 3    c = |AB| = 4
///     semiperímetro s = 6      área = 3·4/2 = 6      inradio r = área/s = 1
///     incentro = (a·A + b·B + c·C)/(a+b+c) = (5·(0,0) + 3·(4,0) + 4·(0,3))/12
///             = (12, 12)/12 = (1, 1)
///     tangentes:  l_A = s − a = 1    l_B = s − b = 3    l_C = s − c = 2
/// ```
///
/// El incentro `(1, 1)` está a distancia 1 del eje X (lado `AB`), a distancia 1
/// del eje Y (lado `CA`) y a `|3·1 + 4·1 − 12| / 5 = 1` de la recta `BC`
/// (`3x + 4y − 12 = 0`): equidista de los tres lados, como debe.
fn triangle_345() -> Vec<Point2<f64>> {
    vec![
        Point2::new(0.0, 0.0),
        Point2::new(4.0, 0.0),
        Point2::new(0.0, 3.0),
    ]
}

/// El subárbol del 3-4-5: una estrella de tres puntas con centro en el nodo 3 y
/// hojas 0 (A), 1 (B), 2 (C) de longitudes 1, 3 y 2.
///
/// Con `scale = 1` los tres lados son caminos ACTIVOS exactos:
/// `path(0,1) = 1+3 = 4 = |AB|`, `path(1,2) = 3+2 = 5 = |BC|`,
/// `path(2,0) = 2+1 = 3 = |CA|`. Las longitudes de las hojas son EXACTAMENTE las
/// tangentes del triángulo, que no es casualidad: es la identidad de la mediana.
fn star_345() -> Tree {
    Tree::new(
        4,
        &[
            TreeEdge::new(3, 0, 1.0),
            TreeEdge::new(3, 1, 3.0),
            TreeEdge::new(3, 2, 2.0),
        ],
    )
    .expect("la estrella de tres puntas es un árbol válido")
}

/// La molécula del fixture, con la oreja en el lado `AB` (arista 0).
fn molecule_345() -> CreasePattern {
    rabbit_ear_molecule(&triangle_345(), &star_345(), &[0, 1, 2], 1.0, 0, ACTIVE_TOL)
        .expect("el 3-4-5 con su estrella es un polígono activo triangular válido")
}

// ---------------------------------------------------------------------------
// Utilidades de test (deliberadamente independientes de `molecule.rs`)
// ---------------------------------------------------------------------------

/// Localiza un vértice del CP por posición. Los índices que asigna `planar` son
/// función del orden canónico por posición, no del orden en que se construyó
/// nada; buscar por coordenada hace los tests legibles y a prueba de que ese
/// orden cambie.
fn find_vertex(cp: &CreasePattern, x: f64, y: f64) -> VertexId {
    cp.vertices
        .iter()
        .position(|v| (v.position - Point2::new(x, y)).norm() < 1e-9)
        .unwrap_or_else(|| panic!("no hay ningún vértice en ({x}, {y})"))
}

/// Asignación de la crease entre dos vértices, o `None` si no hay arista.
fn assignment_between(cp: &CreasePattern, a: VertexId, b: VertexId) -> Option<CreaseAssignment> {
    cp.creases
        .iter()
        .find(|c| (c.v0 == a && c.v1 == b) || (c.v0 == b && c.v1 == a))
        .map(|c| c.assignment)
}

/// Distancia de un punto a la RECTA que pasa por `a` y `b`. Fórmula del producto
/// vectorial, sin nada que ver con cómo `molecule.rs` calcula el incentro.
fn point_line_distance(p: &Point2<f64>, a: &Point2<f64>, b: &Point2<f64>) -> f64 {
    let d = b - a;
    let v = p - a;
    (d.x * v.y - d.y * v.x).abs() / d.norm()
}

/// Serialización canónica del CP: dos CPs con el mismo JSON son idénticos BIT A
/// BIT. `serde_json` emite el `f64` con la representación más corta que
/// round-trippea, así que dos flotantes que difieran en un solo ULP producen
/// cadenas distintas — que es justo lo que un test de determinismo tiene que
/// poder ver.
fn canonical_json(cp: &CreasePattern) -> String {
    serde_json::to_string(cp).expect("un CreasePattern siempre serializa")
}

/// Estrella de tres puntas con las tangentes de un triángulo cualquiera, y el
/// triángulo. `None` si el triángulo es degenerado.
fn star_for_triangle(tri: &[Point2<f64>]) -> Option<Tree> {
    let a = (tri[2] - tri[1]).norm();
    let b = (tri[0] - tri[2]).norm();
    let c = (tri[1] - tri[0]).norm();
    let s = (a + b + c) / 2.0;
    let (la, lb, lc) = (s - a, s - b, s - c);
    if la <= 0.0 || lb <= 0.0 || lc <= 0.0 {
        return None;
    }
    Tree::new(
        4,
        &[
            TreeEdge::new(3, 0, la),
            TreeEdge::new(3, 1, lb),
            TreeEdge::new(3, 2, lc),
        ],
    )
    .ok()
}

// ---------------------------------------------------------------------------
// EL TEST CORAZÓN: la rabbit ear, verificada a mano
// ---------------------------------------------------------------------------

/// EL test del módulo. La molécula del 3-4-5 debe ser exactamente la rabbit ear
/// clásica, y todos los números salen a mano.
///
/// Geometría esperada (ver `triangle_345` para las cuentas del incentro):
///
/// ```text
///     incentro I = (1, 1),  inradio r = 1
///     oreja en el lado AB (el eje X): el pie es la proyección de (1,1) → (1, 0)
/// ```
///
/// El pie de la perpendicular está a distancia `|A − P| = 1 = l_A` de `A` y
/// `|B − P| = 3 = l_B` de `B`: el pie de la perpendicular desde el incentro ES el
/// punto de tangencia del incírculo, y las tangentes son las longitudes de las
/// solapas del árbol. Que esos números coincidan sin que `molecule.rs` los use
/// para colocar el pie (lo coloca por proyección ortogonal) es el primer indicio
/// de que la construcción es la correcta.
///
/// Los ÁNGULOS del triángulo:
///
/// ```text
///     α (en A) = 90°       β (en B) = atan(3/4) = 36.8699°
///     γ (en C) = atan(4/3) = 53.1301°       α + β + γ = 180° ✓
/// ```
///
/// Y los cuatro sectores alrededor del incentro, por la fórmula del módulo
/// (`∠(IA,IP) = π/2 − α/2`, etc., que sale del triángulo rectángulo `A I P`):
///
/// ```text
///     ∠(IA, IP) = 90 − 45      = 45°
///     ∠(IP, IB) = 90 − 18.4349 = 71.5651°
///     ∠(IB, IC) = 90 + 45      = 135°
///     ∠(IC, IA) = 90 + 18.4349 = 108.4349°
///     suma = 360° ✓
///     Kawasaki: 45 − 71.5651 + 135 − 108.4349 = 0 ✓
/// ```
///
/// `fold_sector_angles` los devuelve en orden de ángulo polar ascendente, que
/// arranca en `IA` (−135°), sigue `IP` (−90°), `IB` (−18.43°) y `IC` (+116.57°):
/// o sea exactamente la lista de arriba.
#[test]
fn la_rabbit_ear_del_3_4_5_pone_el_incentro_en_1_1_y_sus_cuatro_sectores_salen_a_mano() {
    let cp = molecule_345();

    // --- Los cinco vértices, y solo cinco.
    assert_eq!(
        cp.vertices.len(),
        5,
        "A, B, C, el incentro y el pie de la oreja"
    );
    let a = find_vertex(&cp, 0.0, 0.0);
    let b = find_vertex(&cp, 4.0, 0.0);
    let c = find_vertex(&cp, 0.0, 3.0);
    let i = find_vertex(&cp, 1.0, 1.0);
    let p = find_vertex(&cp, 1.0, 0.0);

    // --- El incentro es el ÚNICO vértice interior. Los demás están en el borde
    // del triángulo, y el pie de la oreja también (parte el lado AB en dos).
    let interior: Vec<VertexId> = cp.interior_vertices().collect();
    assert_eq!(interior, vec![i], "solo el incentro es interior");

    // --- Las creases: tres bisectrices montaña, una oreja valle.
    assert_eq!(
        assignment_between(&cp, a, i),
        Some(CreaseAssignment::Mountain),
        "la bisectriz A→I es montaña"
    );
    assert_eq!(
        assignment_between(&cp, b, i),
        Some(CreaseAssignment::Mountain),
        "la bisectriz B→I es montaña"
    );
    assert_eq!(
        assignment_between(&cp, c, i),
        Some(CreaseAssignment::Mountain),
        "la bisectriz C→I es montaña"
    );
    assert_eq!(
        assignment_between(&cp, i, p),
        Some(CreaseAssignment::Valley),
        "la oreja I→P es valle"
    );

    // --- El lado AB llegó PARTIDO en el pie de la oreja: A—P y P—B, no A—B.
    assert_eq!(
        assignment_between(&cp, a, p),
        Some(CreaseAssignment::Border),
        "el lado AB está partido en P: el tramo A—P es borde"
    );
    assert_eq!(
        assignment_between(&cp, p, b),
        Some(CreaseAssignment::Border),
        "el lado AB está partido en P: el tramo P—B es borde"
    );
    assert_eq!(
        assignment_between(&cp, a, b),
        None,
        "no puede quedar un lado AB entero: el pie de la oreja lo parte"
    );

    // --- Ocho aristas: 3 bisectrices + 1 oreja + 4 tramos de borde.
    assert_eq!(
        cp.creases.len(),
        8,
        "3 bisectrices + 1 oreja + 4 tramos de borde"
    );

    // --- Los cuatro sectores del incentro, contra las cuentas a mano.
    let sectors = cp.fold_sector_angles(i);
    let expected: [f64; 4] = [
        std::f64::consts::FRAC_PI_2 - (std::f64::consts::FRAC_PI_2) / 2.0, // π/2 − α/2, α = π/2
        std::f64::consts::FRAC_PI_2 - (3.0_f64 / 4.0).atan() / 2.0,        // π/2 − β/2
        std::f64::consts::FRAC_PI_2 + (std::f64::consts::FRAC_PI_2) / 2.0, // π/2 + α/2
        std::f64::consts::FRAC_PI_2 + (3.0_f64 / 4.0).atan() / 2.0,        // π/2 + β/2
    ];
    assert_eq!(sectors.len(), 4, "el incentro tiene grado 4");
    for (k, (got, want)) in sectors.iter().zip(expected.iter()).enumerate() {
        assert!(
            (got - want).abs() < 1e-12,
            "sector {k}: el módulo da {got} rad y la cuenta a mano {want} rad"
        );
    }

    // --- Y los números redondos, por si la fórmula de arriba se torciera:
    // 45° y 135° son exactos en este triángulo.
    assert!(
        (sectors[0] - std::f64::consts::FRAC_PI_4).abs() < 1e-12,
        "45°"
    );
    assert!(
        (sectors[2] - 3.0 * std::f64::consts::FRAC_PI_4).abs() < 1e-12,
        "135°"
    );
    let suma: f64 = sectors.iter().sum();
    assert!(
        (suma - std::f64::consts::TAU).abs() < 1e-12,
        "los cuatro sectores tienen que cerrar 2π, dieron {suma}"
    );
}

// ---------------------------------------------------------------------------
// EL ORÁCULO: los validadores independientes del engine
// ---------------------------------------------------------------------------

/// El oráculo que da valor al módulo: el CP que produce la molécula pasa los
/// validadores que YA existían, escritos por otras fases y con sus propios
/// oráculos.
///
/// `kawasaki_check` no sabe qué es una molécula: mide la suma alternada de
/// sectores en cada vértice interior. `maekawa_check` cuenta montañas y valles.
/// `local_flat_foldability_check` es estrictamente más fuerte que ambos juntos
/// (añade Big-Little-Big, BLB generalizado y la recursión de crimp completa).
/// Que los tres acepten un CP generado aquí es evidencia REAL de que la
/// construcción es la correcta, y no una comprobación del módulo contra sí mismo.
///
/// Si la rabbit ear estuviera mal —el incentro descentrado, la oreja no
/// perpendicular, las tres perpendiculares en vez de una— este test lo caza.
#[test]
fn el_cp_de_la_rabbit_ear_pasa_kawasaki_maekawa_y_plano_plegabilidad_local() {
    let cp = molecule_345();

    kawasaki_check(&cp, ANGLE_TOL).expect("Kawasaki en todo vértice interior");
    maekawa_check(&cp).expect("Maekawa: grado 4 con 3 montañas y 1 valle, |3−1| = 2");
    local_flat_foldability_check(&cp, ANGLE_TOL)
        .expect("el incentro pliega plano localmente con su asignación M/V");
}

/// El oráculo, pero para las TRES elecciones de oreja. Lang deja libre la
/// orientación de las solapas (§5.3) y `rabbit_ear_molecule` la expone en
/// `ear_edge` en vez de elegir en silencio; las tres tienen que ser válidas, o el
/// parámetro estaría mintiendo.
#[test]
fn las_tres_elecciones_de_oreja_producen_un_cp_valido() {
    for ear in 0..3 {
        let cp = rabbit_ear_molecule(
            &triangle_345(),
            &star_345(),
            &[0, 1, 2],
            1.0,
            ear,
            ACTIVE_TOL,
        )
        .unwrap_or_else(|e| panic!("la oreja {ear} debería ser válida: {e}"));

        kawasaki_check(&cp, ANGLE_TOL)
            .unwrap_or_else(|v| panic!("Kawasaki falla con la oreja {ear}: {v:?}"));
        maekawa_check(&cp).unwrap_or_else(|v| panic!("Maekawa falla con la oreja {ear}: {v:?}"));
        local_flat_foldability_check(&cp, ANGLE_TOL)
            .unwrap_or_else(|v| panic!("plano-plegabilidad falla con la oreja {ear}: {v:?}"));

        // Y las tres son moléculas DISTINTAS: si `ear_edge` se ignorara, este
        // test pasaría igual sin que el parámetro hiciera nada.
        assert_eq!(cp.vertices.len(), 5, "oreja {ear}");
        assert_eq!(cp.creases.len(), 8, "oreja {ear}");
    }
    let a = canonical_json(
        &rabbit_ear_molecule(&triangle_345(), &star_345(), &[0, 1, 2], 1.0, 0, ACTIVE_TOL).unwrap(),
    );
    let b = canonical_json(
        &rabbit_ear_molecule(&triangle_345(), &star_345(), &[0, 1, 2], 1.0, 1, ACTIVE_TOL).unwrap(),
    );
    assert_ne!(a, b, "dos orejas distintas no pueden dar el mismo CP");
}

// ---------------------------------------------------------------------------
// La estructura uniaxial: un oráculo MÁS DÉBIL, y declarado como tal
// ---------------------------------------------------------------------------

/// LO QUE ESTE TEST CERTIFICA, Y LO QUE NO. Es el oráculo honesto del punto 3 del
/// DoD, y hay que leer el límite antes que el test.
///
/// NO pliega el CP en 3D ni comprueba que la base resultante sea uniaxial: eso
/// exigiría resolver el plegado (`bar_hinge`, `fold_state`) y decidir el orden de
/// capas, y el plegado plano global es NP-completo (Bern y Hayes). Este test
/// comprueba la ESTRUCTURA MÉTRICA que la base uniaxial obliga a tener al crease
/// pattern, que es una condición NECESARIA y verificable:
///
/// 1. **Los tres lados caen sobre un mismo eje.** Al plegar, los tres lados del
///    triángulo aterrizan sobre la línea del eje. El incentro es un punto único,
///    así que su distancia al eje es una sola: los tres lados TIENEN que estar a
///    la misma distancia de él. Se comprueba con la distancia punto-recta contra
///    el inradio de Herón (`área / s`), dos fórmulas que no están en el módulo.
/// 2. **Cada solapa mide lo que dice el árbol.** El vértice `A` aterriza a
///    distancia `l_A` del pie del incentro sobre el eje, y `l_A` tiene que ser la
///    distancia del ÁRBOL del nodo `u_A` a la mediana de los tres nodos. Se
///    comprueba contra `tree.path_length`, que es la aritmética de la Fase 5.3, y
///    contra la longitud tangente medida sobre el papel.
///
/// Es decir: se certifica que las longitudes de las solapas de la base SON las
/// del árbol, que es la promesa de TreeMaker; no se certifica que la base exista.
/// Lo segundo es el Teorema 4 de Lang, que el módulo INVOCA y no demuestra.
#[test]
fn la_geometria_de_la_molecula_realiza_las_longitudes_de_solapa_del_arbol() {
    let tri = triangle_345();
    let tree = star_345();
    let cp = molecule_345();
    let i_pos = cp.vertices[find_vertex(&cp, 1.0, 1.0)].position;

    // --- (1) El incentro equidista de los tres lados: los tres caen sobre el
    // mismo eje al plegar. Inradio por Herón, que no es la fórmula del módulo.
    let a = (tri[2] - tri[1]).norm();
    let b = (tri[0] - tri[2]).norm();
    let c = (tri[1] - tri[0]).norm();
    let s = (a + b + c) / 2.0;
    let area = (s * (s - a) * (s - b) * (s - c)).sqrt();
    let r = area / s;
    assert!(
        (r - 1.0).abs() < 1e-12,
        "el inradio del 3-4-5 es 1, salió {r}"
    );

    for k in 0..3 {
        let d = point_line_distance(&i_pos, &tri[k], &tri[(k + 1) % 3]);
        assert!(
            (d - r).abs() < 1e-12,
            "el incentro debe estar a r = {r} del lado {k}, está a {d}: \
             si no equidista, los tres lados no caen sobre un mismo eje"
        );
    }

    // --- (2) Las solapas miden lo que dice el árbol. La mediana de los tres
    // nodos hoja de la estrella es su centro, el nodo 3.
    let median = 3;
    // Longitud de solapa esperada por el ÁRBOL (Fase 5.3), con scale = 1.
    let flap_by_tree: Vec<f64> = (0..3)
        .map(|u| tree.path_length(u, median).expect("nodos del árbol"))
        .collect();
    assert_eq!(
        flap_by_tree,
        vec![1.0, 3.0, 2.0],
        "l_A = 1, l_B = 3, l_C = 2"
    );

    // Longitud de solapa medida sobre el PAPEL: la tangente desde cada vértice.
    // La identidad clásica de la mediana de un árbol, d(u,m) = (l_uv + l_uw −
    // l_vw)/2, es la misma cuenta que la tangente (s − lado opuesto). Que las dos
    // coincidan es lo que hace que este triángulo sea una molécula y no un dibujo.
    let flap_by_paper = [s - a, s - b, s - c];
    for k in 0..3 {
        assert!(
            (flap_by_paper[k] - flap_by_tree[k]).abs() < 1e-12,
            "la solapa {k} mide {} sobre el papel y el árbol pide {}",
            flap_by_paper[k],
            flap_by_tree[k]
        );
    }

    // --- Y el pie de la oreja está justo a esa distancia de los dos extremos de
    // su lado: es el punto de tangencia del incírculo. `molecule.rs` lo coloca
    // por PROYECCIÓN ORTOGONAL, sin usar ninguna de estas longitudes, así que la
    // coincidencia es una comprobación de verdad y no una tautología.
    let p_pos = cp.vertices[find_vertex(&cp, 1.0, 0.0)].position;
    assert!(
        ((p_pos - tri[0]).norm() - flap_by_tree[0]).abs() < 1e-12,
        "el pie de la oreja está a l_A del vértice A"
    );
    assert!(
        ((p_pos - tri[1]).norm() - flap_by_tree[1]).abs() < 1e-12,
        "el pie de la oreja está a l_B del vértice B"
    );
}

// ---------------------------------------------------------------------------
// Determinismo
// ---------------------------------------------------------------------------

/// Determinismo bajo ROTACIÓN del orden de los vértices de entrada.
///
/// `[A,B,C]`, `[B,C,A]` y `[C,A,B]` son EL MISMO polígono activo: la rotación es
/// solo dónde el llamador decidió empezar a listar. El CP tiene que salir
/// idéntico BIT A BIT, y el sitio donde eso se puede romper es la aritmética, no
/// el orden de la salida: el incentro es `a·pA + b·pB + c·pC`, y `x + y + z` no
/// es asociativo en f64 (lección de la Fase 5.1c). Sin ordenar los tres términos
/// canónicamente antes de sumarlos, rotar la entrada movería el incentro unos
/// ULPs y este test lo vería.
///
/// La oreja se rota con los vértices: en `[B,C,A]` el lado `AB` es la arista 2.
#[test]
fn rotar_los_vertices_de_entrada_da_el_mismo_cp_bit_a_bit() {
    let tri = triangle_345();
    let tree = star_345();

    // (polígono, nodos, arista de la oreja) — las tres son la misma molécula:
    // triángulo 3-4-5 con la oreja en el lado AB.
    let base =
        canonical_json(&rabbit_ear_molecule(&tri, &tree, &[0, 1, 2], 1.0, 0, ACTIVE_TOL).unwrap());

    let rot1 = canonical_json(
        &rabbit_ear_molecule(
            &[tri[1], tri[2], tri[0]],
            &tree,
            &[1, 2, 0],
            1.0,
            2, // en [B,C,A] las aristas son (B,C)=0, (C,A)=1, (A,B)=2
            ACTIVE_TOL,
        )
        .unwrap(),
    );
    let rot2 = canonical_json(
        &rabbit_ear_molecule(
            &[tri[2], tri[0], tri[1]],
            &tree,
            &[2, 0, 1],
            1.0,
            1, // en [C,A,B] las aristas son (C,A)=0, (A,B)=1, (B,C)=2
            ACTIVE_TOL,
        )
        .unwrap(),
    );

    assert_eq!(
        base, rot1,
        "rotar [A,B,C] → [B,C,A] no puede mover ni un ULP"
    );
    assert_eq!(
        base, rot2,
        "rotar [A,B,C] → [C,A,B] no puede mover ni un ULP"
    );
}

/// Determinismo puro: la misma llamada, dos veces, bit a bit.
#[test]
fn la_misma_entrada_da_la_misma_molecula_bit_a_bit() {
    let uno = canonical_json(&molecule_345());
    let dos = canonical_json(&molecule_345());
    assert_eq!(uno, dos);
}

// ---------------------------------------------------------------------------
// Rechazo estructural
// ---------------------------------------------------------------------------

/// Un polígono NO CONVEXO no es un caso difícil de la molécula universal: es un
/// caso de OTRO algoritmo (Lang FRACTURA los polígonos no convexos, §5.2). El
/// error tiene que decir eso, y tiene que decirlo ANTES que `NotATriangle`: al
/// dueño de un cuadrilátero cóncavo no se le manda a "hacerlo triangular", se le
/// dice que su polígono no cumple la hipótesis del algoritmo.
#[test]
fn un_poligono_no_convexo_se_rechaza_nombrando_la_convexidad_y_no_el_numero_de_lados() {
    // Cometa cóncava: el vértice 3 es reflejo.
    let concave = vec![
        Point2::new(0.0, 0.0),
        Point2::new(4.0, 0.0),
        Point2::new(4.0, 4.0),
        Point2::new(2.0, 1.0), // hacia dentro: giro a la derecha
    ];
    let tree = star_345();
    let err = active_polygon_check(&concave, &tree, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect_err("un polígono cóncavo no es un polígono activo válido");
    match err {
        MoleculeError::NotConvex { vertex, turn } => {
            assert_eq!(vertex, 3, "el vértice reflejo es el 3");
            assert!(turn < 0.0, "un vértice reflejo gira a la derecha: {turn}");
        }
        otro => panic!("se esperaba NotConvex, salió {otro:?}"),
    }

    // Y `rabbit_ear_molecule` da el MISMO error, no `NotATriangle`: la hipótesis
    // se comprueba entera antes de mirar cuántos lados hay.
    let err = rabbit_ear_molecule(&concave, &tree, &[0, 1, 2, 3], 1.0, 0, ACTIVE_TOL)
        .expect_err("cóncavo");
    assert!(
        matches!(err, MoleculeError::NotConvex { .. }),
        "la causa profunda es la convexidad, no el número de lados: salió {err:?}"
    );
}

/// Un vértice de 180° SÍ se admite, y este test fija por qué el criterio cambió.
///
/// Antes se rechazaba con el argumento de que «no es una esquina y no define
/// bisectriz». La segunda mitad es falsa: en un giro de 180° la bisectriz
/// interior es la perpendicular al lado, y la cinemática del barrido queda en su
/// punto MÁS estable (`|v| = 1/sin(θ/2) = 1`, `cot(θ/2) = 0`).
///
/// Y no es un caso de laboratorio: lo produce el propio pipeline. `design` parte
/// los lados del papel con holgura metiendo un stub COLINEAL entre las dos hojas
/// vecinas, y ese stub es un nodo del árbol con un camino activo tenso a cada
/// lado. Rechazarlo era rechazar la reparación que el diseño acababa de hacer.
///
/// El fixture es exactamente esa forma: `M` parte el lado `A→B` en dos tramos
/// TENSOS, y el polígono `A, M, B, C` es convexo salvo por ese giro nulo.
#[test]
fn un_vertice_colineal_es_una_esquina_valida_de_180_grados() {
    // Árbol: centro 4 con cuatro puntas — A=3, M=0.5, B=3, C=1.
    let tree = Tree::new(
        5,
        &[
            TreeEdge::new(4, 0, 3.0),
            TreeEdge::new(4, 1, 0.5),
            TreeEdge::new(4, 2, 3.0),
            TreeEdge::new(4, 3, 1.0),
        ],
    )
    .expect("arbol valido");

    // |A−M| = |M−B| = 3.5 (tensos), |B−C| = |C−A| = 4 (tensos).
    // Holgura donde debe haberla: |A−B| = 7 ≥ 6 y |M−C| = √3.75 ≈ 1.94 ≥ 1.5.
    let a = Point2::new(0.0, 0.0);
    let m = Point2::new(3.5, 0.0);
    let b = Point2::new(7.0, 0.0);
    let c = Point2::new(3.5, 3.75_f64.sqrt());
    let polygon = vec![a, m, b, c];

    active_polygon_check(&polygon, &tree, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect("un vertice de 180 grados con dos caminos tensos es valido");

    // Y no se queda en la hipótesis: el barrido lo digiere y devuelve un patrón,
    // gate de plano-plegabilidad local incluido (lo aplica `universal_molecule`).
    let cp = universal_molecule(&polygon, &tree, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect("la molecula rellena el poligono con el vertice de 180 grados");
    assert!(
        !cp.creases.is_empty() && !cp.faces.is_empty(),
        "el patron no puede salir vacio: {cp:?}"
    );

    // Lo que NO cambia: el giro NEGATIVO sigue siendo un error, y de otra clase.
    // Un vértice reflejo no es un caso difícil de esta construcción, es un caso
    // de otra — la fractura de Lang (§5.2).
    let reflex = vec![a, Point2::new(3.5, 0.5), b, c];
    let err = active_polygon_check(&reflex, &tree, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect_err("un vertice reflejo sigue rechazandose");
    assert!(
        matches!(err, MoleculeError::NotConvex { .. })
            || matches!(err, MoleculeError::BoundaryPathNotActive { .. }),
        "el reflejo debe morir por convexidad o por dejar de ser camino activo: {err:?}"
    );
}

/// Un polígono CONVEXO válido de más de tres lados llega hasta el final de la
/// hipótesis y se rechaza por el límite REAL del módulo, con el error que lo
/// dice. Es el límite declarado en el tipo.
#[test]
fn un_cuadrilatero_convexo_valido_se_rechaza_con_not_a_triangle() {
    // Cuadrado 4×4 con una estrella de cuatro puntas: los cuatro lados son
    // activos (2 + 2 = 4 = lado) y las diagonales tienen holgura
    // (|diagonal| = 4√2 ≈ 5.657 ≥ 2 + 2 = 4 ✓).
    let square = vec![
        Point2::new(0.0, 0.0),
        Point2::new(4.0, 0.0),
        Point2::new(4.0, 4.0),
        Point2::new(0.0, 4.0),
    ];
    let tree = Tree::new(
        5,
        &[
            TreeEdge::new(4, 0, 2.0),
            TreeEdge::new(4, 1, 2.0),
            TreeEdge::new(4, 2, 2.0),
            TreeEdge::new(4, 3, 2.0),
        ],
    )
    .unwrap();

    // La HIPÓTESIS se cumple: es un polígono activo convexo perfectamente válido.
    active_polygon_check(&square, &tree, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect("el cuadrado con su estrella ES un polígono activo convexo válido");

    // Pero la CONCLUSIÓN no está: este módulo solo sabe triángulos, y lo dice.
    let err = rabbit_ear_molecule(&square, &tree, &[0, 1, 2, 3], 1.0, 0, ACTIVE_TOL)
        .expect_err("el módulo no construye la molécula del cuadrilátero");
    assert_eq!(err, MoleculeError::NotATriangle { sides: 4 });
}

/// Incoherencia entre el polígono y el subárbol: un lado que NO es un camino
/// activo. La frontera de un polígono activo son caminos activos y nada más; un
/// lado con holgura significa que el polígono que llega no es el que el
/// empaquetado tensó, y el error lo dice con el residuo.
#[test]
fn un_lado_con_holgura_no_es_un_camino_activo_y_se_rechaza_con_su_residuo() {
    // El árbol correcto es 1/3/2; se acorta la hoja B a 2.5, así que el lado AB
    // pasa a exigir 1 + 2.5 = 3.5 cuando el papel da 4: holgura de 0.5.
    let tree = Tree::new(
        4,
        &[
            TreeEdge::new(3, 0, 1.0),
            TreeEdge::new(3, 1, 2.5),
            TreeEdge::new(3, 2, 2.0),
        ],
    )
    .unwrap();
    let err = active_polygon_check(&triangle_345(), &tree, &[0, 1, 2], 1.0, ACTIVE_TOL)
        .expect_err("con la hoja B acortada, el lado AB tiene holgura");
    match err {
        MoleculeError::BoundaryPathNotActive {
            edge,
            paper_distance,
            required,
            residual,
            ..
        } => {
            assert_eq!(edge, 0, "el lado AB es la arista 0");
            assert!((paper_distance - 4.0).abs() < 1e-12, "|AB| = 4");
            assert!(
                (required - 3.5).abs() < 1e-12,
                "el árbol pide 1 + 2.5 = 3.5"
            );
            assert!((residual - 0.5).abs() < 1e-12, "sobra 0.5 de papel");
        }
        otro => panic!("se esperaba BoundaryPathNotActive, salió {otro:?}"),
    }
}

/// La otra cara: un lado DEMASIADO CORTO viola la condición de árbol de Lang
/// (Teorema 2). También es un lado no activo, y también se caza — el residuo es
/// positivo en los dos sentidos porque lo que se reporta es la magnitud del
/// desajuste, no su signo.
#[test]
fn un_lado_demasiado_corto_viola_la_condicion_de_arbol_y_tambien_se_rechaza() {
    let tree = Tree::new(
        4,
        &[
            TreeEdge::new(3, 0, 1.0),
            TreeEdge::new(3, 1, 4.0), // el lado AB exigiría 5, y solo mide 4
            TreeEdge::new(3, 2, 2.0),
        ],
    )
    .unwrap();
    let err = active_polygon_check(&triangle_345(), &tree, &[0, 1, 2], 1.0, ACTIVE_TOL)
        .expect_err("el lado AB no da de sí lo que el árbol exige");
    match err {
        MoleculeError::BoundaryPathNotActive {
            required, residual, ..
        } => {
            assert!((required - 5.0).abs() < 1e-12);
            assert!((residual - 1.0).abs() < 1e-12, "faltan 1.0 de papel");
        }
        otro => panic!("se esperaba BoundaryPathNotActive, salió {otro:?}"),
    }
}

/// Un polígono en orden HORARIO se rechaza nombrando la orientación, no la
/// convexidad: invertir el recorrido cambia qué lado es "dentro", así que es un
/// error del llamador que hay que nombrar, no adivinar. Mismo criterio que
/// `skeleton::straight_skeleton`.
#[test]
fn un_triangulo_horario_se_rechaza_por_la_orientacion_y_no_por_la_convexidad() {
    let cw = vec![
        Point2::new(0.0, 0.0),
        Point2::new(0.0, 3.0),
        Point2::new(4.0, 0.0),
    ];
    let err =
        active_polygon_check(&cw, &star_345(), &[0, 1, 2], 1.0, ACTIVE_TOL).expect_err("horario");
    assert_eq!(err, MoleculeError::NotCounterClockwise);
}

/// Degenerados y entradas imposibles: cada uno con su causa nombrada. Ninguno
/// hace panic — es el principio no negociable del proyecto.
#[test]
fn las_entradas_degeneradas_dan_errores_que_nombran_su_causa_y_jamas_un_panic() {
    let tree = star_345();
    let tri = triangle_345();

    // Menos de 3 vértices.
    assert_eq!(
        active_polygon_check(&tri[..2], &tree, &[0, 1], 1.0, ACTIVE_TOL),
        Err(MoleculeError::TooFewVertices(2))
    );

    // Área nula (tres puntos colineales). Se reporta como degenerado, que es la
    // causa: no tiene sentido hablar de su orientación ni de su convexidad.
    let collinear = vec![
        Point2::new(0.0, 0.0),
        Point2::new(1.0, 0.0),
        Point2::new(2.0, 0.0),
    ];
    assert_eq!(
        active_polygon_check(&collinear, &tree, &[0, 1, 2], 1.0, ACTIVE_TOL),
        Err(MoleculeError::Degenerate)
    );

    // Arista degenerada (dos vértices coincidentes).
    let pinched = vec![
        Point2::new(0.0, 0.0),
        Point2::new(0.0, 0.0),
        Point2::new(4.0, 3.0),
    ];
    assert!(matches!(
        active_polygon_check(&pinched, &tree, &[0, 1, 2], 1.0, ACTIVE_TOL),
        Err(MoleculeError::DegenerateEdge { .. })
    ));

    // Coordenada no finita.
    let nan = vec![
        Point2::new(0.0, 0.0),
        Point2::new(f64::NAN, 0.0),
        Point2::new(0.0, 3.0),
    ];
    assert_eq!(
        active_polygon_check(&nan, &tree, &[0, 1, 2], 1.0, ACTIVE_TOL),
        Err(MoleculeError::NonFiniteCoordinate { vertex: 1 })
    );

    // Número de nodos distinto del de vértices.
    assert_eq!(
        active_polygon_check(&tri, &tree, &[0, 1], 1.0, ACTIVE_TOL),
        Err(MoleculeError::NodeCountMismatch {
            polygon: 3,
            nodes: 2
        })
    );

    // Nodo inexistente.
    assert_eq!(
        active_polygon_check(&tri, &tree, &[0, 1, 99], 1.0, ACTIVE_TOL),
        Err(MoleculeError::UnknownNode {
            vertex: 2,
            node: 99
        })
    );

    // Nodo repetido: dos vértices del polígono no pueden ser la misma punta.
    assert_eq!(
        active_polygon_check(&tri, &tree, &[0, 1, 1], 1.0, ACTIVE_TOL),
        Err(MoleculeError::RepeatedNode {
            vertex: 2,
            other: 1,
            node: 1
        })
    );

    // Escala y tolerancia inválidas.
    assert_eq!(
        active_polygon_check(&tri, &tree, &[0, 1, 2], 0.0, ACTIVE_TOL),
        Err(MoleculeError::InvalidScale(0.0))
    );
    // El NaN se comprueba por la VARIANTE y no con `assert_eq!`: `NaN != NaN`, así
    // que comparar `Err(InvalidScale(NAN))` con `Err(InvalidScale(NAN))` es
    // FALSO siempre y el test no podría pasar jamás. Lo que se afirma es que la
    // escala llega hasta el error sin que nadie la sanee por el camino.
    match active_polygon_check(&tri, &tree, &[0, 1, 2], f64::NAN, ACTIVE_TOL).unwrap_err() {
        MoleculeError::InvalidScale(v) => assert!(v.is_nan(), "llegó {v} en vez del NaN"),
        other => panic!("se esperaba InvalidScale(NaN), llegó {other:?}"),
    }
    assert_eq!(
        active_polygon_check(&tri, &tree, &[0, 1, 2], 1.0, -1.0),
        Err(MoleculeError::InvalidTolerance(-1.0))
    );

    // Oreja fuera de rango. Se compara el ERROR y no el `Result` entero porque
    // `CreasePattern` no implementa `PartialEq` (es el contrato serializado de
    // `docs/cp-format.md`, y una igualdad estructural sobre f64 sería justo la
    // clase de comparación que este proyecto no admite a ciegas).
    assert_eq!(
        rabbit_ear_molecule(&tri, &tree, &[0, 1, 2], 1.0, 3, ACTIVE_TOL).unwrap_err(),
        MoleculeError::EarEdgeOutOfRange {
            ear_edge: 3,
            sides: 3
        }
    );
}

/// Un polígono cuyos vértices giran TODOS a la izquierda pero que se cierra dos
/// veces sobre sí mismo no es simple, y la comprobación de convexidad por sí sola
/// no lo vería: por eso el módulo mide también el GIRO TOTAL. Es el caso que
/// justifica esa comprobación, y sin este test no habría forma de saber que
/// sirve.
#[test]
fn un_poligono_que_da_dos_vueltas_no_es_simple_aunque_todos_sus_giros_sean_a_la_izquierda() {
    // Hexágono "doblado": el triángulo recorrido dos veces, con los vértices
    // ligeramente perturbados para que ninguna arista sea degenerada ni haya dos
    // vértices coincidentes. Todos los giros son a la izquierda; el giro total
    // es 4π.
    use std::f64::consts::TAU;
    let doubled: Vec<Point2<f64>> = (0..6)
        .map(|k| {
            // Dos vueltas en 6 pasos: cada paso avanza 2/6 de vuelta = 4π/6.
            let ang = 2.0 * TAU * (k as f64) / 6.0;
            let rad = 1.0 + 0.01 * (k as f64); // espiral: nunca se repite un punto
            Point2::new(rad * ang.cos(), rad * ang.sin())
        })
        .collect();

    let tree = Tree::new(
        7,
        &[
            TreeEdge::new(6, 0, 1.0),
            TreeEdge::new(6, 1, 1.0),
            TreeEdge::new(6, 2, 1.0),
            TreeEdge::new(6, 3, 1.0),
            TreeEdge::new(6, 4, 1.0),
            TreeEdge::new(6, 5, 1.0),
        ],
    )
    .unwrap();

    let err = active_polygon_check(&doubled, &tree, &[0, 1, 2, 3, 4, 5], 1.0, ACTIVE_TOL)
        .expect_err("un polígono que da dos vueltas no es simple");
    match err {
        MoleculeError::WindsMoreThanOnce { turns, turning } => {
            assert_eq!(turns, 2, "da dos vueltas");
            assert!(
                (turning - 2.0 * TAU).abs() < 1e-9,
                "el giro total de dos vueltas es 4π, salió {turning}"
            );
        }
        // Si la espiral hiciera saltar antes otra comprobación, el test no
        // estaría probando lo que dice, y eso hay que verlo.
        otro => panic!("se esperaba WindsMoreThanOnce, salió {otro:?}"),
    }
}

// ---------------------------------------------------------------------------
// Propiedades sobre triángulos aleatorios
// ---------------------------------------------------------------------------

proptest! {
    /// EL oráculo, pero sobre triángulos cualesquiera y no sobre el fixture
    /// bonito. Para cualquier triángulo no degenerado, la estrella de sus
    /// tangentes lo convierte en un polígono activo, y la molécula tiene que
    /// producir un CP que pasen los tres validadores del engine.
    ///
    /// Es el test que separa "funciona" de "funciona en el 3-4-5": los triángulos
    /// obtusos, flacos y afilados son donde una construcción a ojo se rompe.
    #[test]
    fn cualquier_triangulo_no_degenerado_produce_un_cp_que_pasa_los_validadores(
        ax in -5.0f64..5.0, ay in -5.0f64..5.0,
        bx in -5.0f64..5.0, by in -5.0f64..5.0,
        cx in -5.0f64..5.0, cy in -5.0f64..5.0,
        ear in 0usize..3,
    ) {
        let mut tri = vec![
            Point2::new(ax, ay),
            Point2::new(bx, by),
            Point2::new(cx, cy),
        ];
        // Orientación CCW: el módulo exige CCW y no adivina, así que se le da
        // CCW. Girar el triángulo no es un caso de test, es preparar la entrada.
        let area2 = (tri[1] - tri[0]).x * (tri[2] - tri[0]).y
            - (tri[1] - tri[0]).y * (tri[2] - tri[0]).x;
        if area2 < 0.0 {
            tri.swap(1, 2);
        }
        // Se descartan los triángulos que no dan un polígono ACTIVO sano: casi
        // degenerados (área minúscula frente a su tamaño) o con lados muy
        // desiguales. No es esconder casos: los degenerados ya tienen su propio
        // test de rechazo, y aquí lo que se prueba es la CONSTRUCCIÓN.
        let a = (tri[2] - tri[1]).norm();
        let b = (tri[0] - tri[2]).norm();
        let c = (tri[1] - tri[0]).norm();
        let s = (a + b + c) / 2.0;
        let area = area2.abs() / 2.0;
        prop_assume!(a > 0.5 && b > 0.5 && c > 0.5);
        prop_assume!(area > 0.25);

        let Some(tree) = star_for_triangle(&tri) else {
            return Ok(());
        };
        // La estrella se construyó DE las tangentes, así que el triángulo es
        // activo por construcción; si esto fallara, la identidad de la mediana
        // estaría rota y habría que enterarse.
        prop_assert!(
            active_polygon_check(&tri, &tree, &[0, 1, 2], 1.0, 1e-9).is_ok(),
            "la estrella de las tangentes SIEMPRE hace activo a su triángulo"
        );

        let cp = rabbit_ear_molecule(&tri, &tree, &[0, 1, 2], 1.0, ear, 1e-9)
            .map_err(|e| TestCaseError::fail(format!("molécula: {e}")))?;

        // --- Los tres validadores independientes.
        prop_assert!(
            kawasaki_check(&cp, ANGLE_TOL).is_ok(),
            "Kawasaki falla en el triángulo {tri:?} con oreja {ear}"
        );
        prop_assert!(
            maekawa_check(&cp).is_ok(),
            "Maekawa falla en el triángulo {tri:?} con oreja {ear}"
        );
        prop_assert!(
            local_flat_foldability_check(&cp, ANGLE_TOL).is_ok(),
            "plano-plegabilidad local falla en el triángulo {tri:?} con oreja {ear}"
        );

        // --- Y la forma es siempre la misma rabbit ear: 5 vértices, 8 aristas,
        // un solo vértice interior de grado 4.
        prop_assert_eq!(cp.vertices.len(), 5);
        prop_assert_eq!(cp.creases.len(), 8);
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        prop_assert_eq!(interior.len(), 1, "solo el incentro es interior");
        prop_assert_eq!(cp.fold_sector_angles(interior[0]).len(), 4);

        // --- El incentro equidista de los tres lados (inradio de Herón), que es
        // lo que hace que los tres lados caigan sobre un mismo eje al plegar.
        let r = area / s;
        let i_pos = cp.vertices[interior[0]].position;
        for k in 0..3 {
            let d = point_line_distance(&i_pos, &tri[k], &tri[(k + 1) % 3]);
            prop_assert!(
                (d - r).abs() < 1e-9 * r.max(1.0),
                "el incentro no equidista: al lado {k} hay {d}, el inradio es {r}"
            );
        }
    }

    /// Determinismo bajo rotación, sobre triángulos aleatorios. El test del
    /// fixture podría pasar por casualidad si el 3-4-5 tuviera simetrías que
    /// escondan el problema; este no.
    #[test]
    fn rotar_los_vertices_de_cualquier_triangulo_da_el_mismo_cp_bit_a_bit(
        ax in -5.0f64..5.0, ay in -5.0f64..5.0,
        bx in -5.0f64..5.0, by in -5.0f64..5.0,
        cx in -5.0f64..5.0, cy in -5.0f64..5.0,
    ) {
        let mut tri = vec![
            Point2::new(ax, ay),
            Point2::new(bx, by),
            Point2::new(cx, cy),
        ];
        let area2 = (tri[1] - tri[0]).x * (tri[2] - tri[0]).y
            - (tri[1] - tri[0]).y * (tri[2] - tri[0]).x;
        if area2 < 0.0 {
            tri.swap(1, 2);
        }
        let a = (tri[2] - tri[1]).norm();
        let b = (tri[0] - tri[2]).norm();
        let c = (tri[1] - tri[0]).norm();
        prop_assume!(a > 0.5 && b > 0.5 && c > 0.5);
        prop_assume!(area2.abs() / 2.0 > 0.25);

        let Some(tree) = star_for_triangle(&tri) else {
            return Ok(());
        };

        // La misma molécula listada desde tres puntos de partida distintos: la
        // oreja siempre en el lado (tri[0], tri[1]).
        let base = rabbit_ear_molecule(&tri, &tree, &[0, 1, 2], 1.0, 0, 1e-9);
        let rot1 = rabbit_ear_molecule(
            &[tri[1], tri[2], tri[0]], &tree, &[1, 2, 0], 1.0, 2, 1e-9,
        );
        let rot2 = rabbit_ear_molecule(
            &[tri[2], tri[0], tri[1]], &tree, &[2, 0, 1], 1.0, 1, 1e-9,
        );

        match (base, rot1, rot2) {
            (Ok(x), Ok(y), Ok(z)) => {
                prop_assert_eq!(canonical_json(&x), canonical_json(&y));
                prop_assert_eq!(canonical_json(&x), canonical_json(&z));
            }
            // Si una rotación falla, TODAS deben fallar: aceptar la entrada o no
            // es parte del contrato y tampoco puede depender del orden.
            (base, rot1, rot2) => {
                prop_assert!(
                    base.is_err() && rot1.is_err() && rot2.is_err(),
                    "rotar la entrada cambió si la molécula se acepta o no"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// LA MOLÉCULA UNIVERSAL (Fase 5.5b): el barrido, verificado a mano
// ---------------------------------------------------------------------------
//
// Misma estrategia de oráculos que la rabbit ear, más un escalón: cada CP se
// CERTIFICA con la cadena completa de las otras fases — `reflected_fold_frame`
// (5.5b-a: el estado plano que la asignación implica, por reflexiones),
// `flat_state_check` (5.6: el token de estado plano) y `exact_layer_order`
// (5.6: existe un orden de capas exacto). Ninguno de los tres sabe nada del
// barrido; si la molécula miente, la cadena la caza.

/// Certificación completa de una molécula universal: los tres validadores
/// locales, el frame derivado de la asignación y un orden de capas exacto.
fn certify_molecule(cp: &CreasePattern, context: &str) {
    kawasaki_check(cp, ANGLE_TOL).unwrap_or_else(|e| panic!("{context}: Kawasaki falla: {e:?}"));
    maekawa_check(cp).unwrap_or_else(|e| panic!("{context}: Maekawa falla: {e:?}"));
    local_flat_foldability_check(cp, ANGLE_TOL)
        .unwrap_or_else(|e| panic!("{context}: plano-plegabilidad local falla: {e:?}"));
    let frame = reflected_fold_frame(cp, ANGLE_TOL)
        .unwrap_or_else(|e| panic!("{context}: la asignación no desarrolla un frame: {e:?}"));
    let flat = flat_state_check(cp, &frame, ANGLE_TOL)
        .unwrap_or_else(|e| panic!("{context}: el frame derivado no es un estado plano: {e:?}"));
    exact_layer_order(cp, &flat)
        .unwrap_or_else(|e| panic!("{context}: no existe orden de capas exacto: {e:?}"));
}

/// El caso n = 3 del barrido debe reproducir la rabbit ear — no por decreto,
/// sino porque en un triángulo activo los tres lados se contraen A LA VEZ en
/// h = r (la identidad `l_i = r·cot(α_i/2)` de las tangentes) y el terminal de
/// punto con la elección canónica (saltar los DOS lados de índice más bajo)
/// pliega exactamente la perpendicular del lado 2, que es `ear_edge = 2`.
///
/// La comparación es GEOMÉTRICA con tolerancia, no bit a bit: las dos
/// construcciones llegan al incentro por aritmética distinta (fórmula ponderada
/// vs media canónica de esquinas barridas) y exigir igualdad de ULPs sería
/// exigir una coincidencia que ninguna identidad matemática promete.
#[test]
fn la_molecula_universal_del_triangulo_es_la_rabbit_ear() {
    let um = universal_molecule(&triangle_345(), &star_345(), &[0, 1, 2], 1.0, ACTIVE_TOL)
        .expect("el 3-4-5 es un polígono activo válido para el barrido");
    let ear = rabbit_ear_molecule(&triangle_345(), &star_345(), &[0, 1, 2], 1.0, 2, ACTIVE_TOL)
        .expect("la rabbit ear con oreja en el lado 2");

    assert_eq!(um.vertices.len(), ear.vertices.len());
    assert_eq!(um.creases.len(), ear.creases.len());
    // Cada vértice de la rabbit ear existe en la molécula universal (ambos
    // salen de `planar` en orden canónico por posición, así que emparejar por
    // posición es emparejar de verdad)...
    for v in &ear.vertices {
        find_vertex(&um, v.position.x, v.position.y);
    }
    // ...y cada crease lleva la MISMA asignación entre los mismos puntos.
    for c in &ear.creases {
        let p0 = &ear.vertices[c.v0].position;
        let p1 = &ear.vertices[c.v1].position;
        let a = find_vertex(&um, p0.x, p0.y);
        let b = find_vertex(&um, p1.x, p1.y);
        assert_eq!(
            assignment_between(&um, a, b),
            Some(c.assignment),
            "la crease ({p0:?} – {p1:?}) difiere entre el barrido y la rabbit ear"
        );
    }
    certify_molecule(&um, "triángulo 3-4-5");
}

/// La molécula de HUSIMI: el cuadrado de lado 2 con la estrella de 4 puntas de
/// longitud 1. TODO sale a mano:
///
/// ```text
///     Los cuatro lados son activos (1 + 1 = 2) y las diagonales tienen holgura
///     (2√2 ≈ 2.83 ≥ 2). Cada esquina es de 90°, así que cot(45°) = 1 y cada
///     lado se contrae a h = 2/(1+1) = 1: TERMINAL DE PUNTO en el centro (1,1),
///     a la vez que los caminos reducidos l(h) = 2 − 2h se anulan (árbol
///     exhausto ✓ — la coincidencia no es casual, es el Main Theorem).
///
///     Ridges: las 4 diagonales esquina → centro, MONTAÑA.
///     Perpendiculares: el criterio geométrico (normal interior mayor) pliega
///     los lados de normal (0,1) y (1,0) — el lado 0 (base, pie (1,0)) y el
///     lado 3 (izquierda, pie (0,1)).
///
///     Kawasaki en el centro (direcciones 0°, 90°, 45°, 135°, 225°, 315°):
///     sectores alternos 45/45/90/45/45/90 → suma alternada 0 ✓
///     Maekawa: |4M − 2V| = 2 ✓
/// ```
#[test]
fn la_molecula_de_husimi_colapsa_el_cuadrado_en_su_centro_y_sale_a_mano() {
    let square = [
        Point2::new(0.0, 0.0),
        Point2::new(2.0, 0.0),
        Point2::new(2.0, 2.0),
        Point2::new(0.0, 2.0),
    ];
    let star4 = Tree::new(
        5,
        &[
            TreeEdge::new(4, 0, 1.0),
            TreeEdge::new(4, 1, 1.0),
            TreeEdge::new(4, 2, 1.0),
            TreeEdge::new(4, 3, 1.0),
        ],
    )
    .unwrap();
    let cp = universal_molecule(&square, &star4, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect("el cuadrado de Husimi es un polígono activo válido");

    // La geometría, punto a punto.
    let center = find_vertex(&cp, 1.0, 1.0);
    assert!(!cp.vertices[center].is_boundary);
    assert_eq!(cp.vertices.len(), 7); // 4 esquinas + centro + 2 pies

    for corner in [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)] {
        let v = find_vertex(&cp, corner.0, corner.1);
        assert_eq!(
            assignment_between(&cp, v, center),
            Some(CreaseAssignment::Mountain),
            "el ridge de {corner:?} al centro debe ser montaña"
        );
    }
    for foot in [(1.0, 0.0), (0.0, 1.0)] {
        let v = find_vertex(&cp, foot.0, foot.1);
        assert_eq!(
            assignment_between(&cp, v, center),
            Some(CreaseAssignment::Valley),
            "la perpendicular del centro a {foot:?} debe ser valle"
        );
    }

    // Los conteos, derivados arriba (segunda derivación: la enumeración
    // geométrica del doc, no el algoritmo).
    let m = cp
        .creases
        .iter()
        .filter(|c| c.assignment == CreaseAssignment::Mountain)
        .count();
    let v = cp
        .creases
        .iter()
        .filter(|c| c.assignment == CreaseAssignment::Valley)
        .count();
    let b = cp
        .creases
        .iter()
        .filter(|c| c.assignment == CreaseAssignment::Border)
        .count();
    assert_eq!((m, v, b), (4, 2, 6));

    certify_molecule(&cp, "cuadrado de Husimi");
}

/// La molécula de MAEKAWA: el rectángulo 4×2 con el árbol en H — el primer
/// fixture con TERMINAL DE SEGMENTO (espina). A mano:
///
/// ```text
///     Árbol: nodos internos 4–5 a distancia 2; hojas 0,3 en el 4 y 1,2 en el
///     5, todas de longitud 1. Lados: 4 = 1+2+1 ✓ y 2 = 1+1 ✓ activos;
///     diagonales √20 ≈ 4.47 ≥ 4 ✓.
///
///     Esquinas de 90° (cot 45° = 1): los lados cortos (longitud 2, ritmo 2)
///     mueren a h = 1; los largos (4/2 = 2) sobreviven. Dos fusiones
///     simultáneas: (v1,v2) → (3,1) y (v3,v0) → (1,1). Quedan 2 esquinas:
///     TERMINAL DE SEGMENTO con espina (1,1)–(3,1), cuyo camino reducido vale
///     4 − 1·2 = 2 = |PQ| ✓ (la espina ES el tronco 4–5 del árbol).
///
///     Cada nodo: 2 ridges M + 1 perpendicular V al lado corto + espina M
///     → grado 4, |3M − 1V| = 2 ✓. Kawasaki en (1,1) (direcciones 0°, 135°,
///     180°, 225°): 135 − 45 + 45 − 135 = 0 ✓.
///
///     El camino reducido (0,2) NO parte la molécula: su activación cae
///     exactamente en h = 1 (discriminante cero, tangencia), que es la
///     coincidencia del terminal, no un gusset temprano.
/// ```
#[test]
fn la_molecula_de_maekawa_pliega_el_rectangulo_a_su_espina() {
    let rect = [
        Point2::new(0.0, 0.0),
        Point2::new(4.0, 0.0),
        Point2::new(4.0, 2.0),
        Point2::new(0.0, 2.0),
    ];
    let htree = Tree::new(
        6,
        &[
            TreeEdge::new(4, 5, 2.0),
            TreeEdge::new(4, 0, 1.0),
            TreeEdge::new(5, 1, 1.0),
            TreeEdge::new(5, 2, 1.0),
            TreeEdge::new(4, 3, 1.0),
        ],
    )
    .unwrap();
    let cp = universal_molecule(&rect, &htree, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect("el rectángulo de Maekawa es un polígono activo válido");

    let left = find_vertex(&cp, 1.0, 1.0);
    let right = find_vertex(&cp, 3.0, 1.0);
    assert!(!cp.vertices[left].is_boundary);
    assert!(!cp.vertices[right].is_boundary);
    assert_eq!(cp.vertices.len(), 8); // 4 esquinas + 2 nodos + 2 pies

    // La espina.
    assert_eq!(
        assignment_between(&cp, left, right),
        Some(CreaseAssignment::Mountain),
        "la espina es la montaña central de la base"
    );
    // Los ridges de cada nodo.
    for (corner, node) in [
        ((0.0, 0.0), left),
        ((0.0, 2.0), left),
        ((4.0, 0.0), right),
        ((4.0, 2.0), right),
    ] {
        let v = find_vertex(&cp, corner.0, corner.1);
        assert_eq!(
            assignment_between(&cp, v, node),
            Some(CreaseAssignment::Mountain),
            "el ridge de {corner:?} debe ser montaña"
        );
    }
    // Las perpendiculares a los lados cortos.
    for (foot, node) in [((0.0, 1.0), left), ((4.0, 1.0), right)] {
        let v = find_vertex(&cp, foot.0, foot.1);
        assert_eq!(
            assignment_between(&cp, v, node),
            Some(CreaseAssignment::Valley),
            "la perpendicular a {foot:?} debe ser valle"
        );
    }

    let m = cp
        .creases
        .iter()
        .filter(|c| c.assignment == CreaseAssignment::Mountain)
        .count();
    let v = cp
        .creases
        .iter()
        .filter(|c| c.assignment == CreaseAssignment::Valley)
        .count();
    assert_eq!((m, v), (5, 2)); // 4 ridges + espina, 2 perpendiculares

    certify_molecule(&cp, "rectángulo de Maekawa");
}

/// El GUSSET QUAD: un camino reducido que se activa ANTES de toda contracción
/// parte la molécula (Lang §5.1, figura 7), el barrido recurre en las dos
/// submoléculas y las pega por el segmento de partición. A mano:
///
/// ```text
///     Trapecio isósceles con w = 1+√5: (0,0), (w,0), (w−1,2), (1,2), estrella
///     de 4 puntas con ℓ = [1.9, √5−0.9, 0.9, √5−1.9]. Los cuatro lados son
///     activos por construcción (cada ℓᵢ+ℓⱼ es la longitud del lado) y el
///     trapecio es TANGENCIAL (inradio 1), así que sin gusset TODO se
///     contraería a la vez en h = 1.
///
///     Pero la diagonal (0,2): |ΔP| = 3, L = 1.9 + 0.9 = 2.8 — holgura 0.2.
///     Con cot(α₀/2) = φ = (1+√5)/2 y cot(α₂/2) = φ−1, el ritmo es
///     rate = √5 y las velocidades dan |Δv|² = 9. La ecuación de activación
///     4h² + (5.6√5 − 18)h + 1.16 = 0 tiene raíz menor h = (3+√5)/20
///     (verificado sustituyendo: 4h² = 0.14+0.06√5, (5.6√5−18)h = −1.3−0.06√5,
///     y 0.14+0.06√5 − 1.3 − 0.06√5 + 1.16 = 0 ✓), o sea h ≈ 0.2618 < 1.
///
///     Como el lado 0 (la base) es el eje X y el inset es UNIFORME, la imagen
///     insetada de la esquina 0 —un extremo del gusset— cae a altura EXACTA
///     h = (3+√5)/20 sobre la base: su coordenada y ES la altura de partición.
///
///     El resultado son DOS triángulos pegados por la diagonal-valle, cada uno
///     una rabbit ear con su oreja en un lado ORIGINAL. Vértices 10, caras 8,
///     8 M / 3 V (gusset + 2 orejas) / 6 borde. Las dos esquinas del corte son
///     vértices de grado 4 con 3 M (ridge entrante + un ridge por submolécula)
///     y la valle del gusset: |3 − 1| = 2 ✓.
/// ```
///
/// El par (1,3) NUNCA se activa: su árbol se consume antes (la rama espuria de
/// la ecuación). El GATE + `reflected_fold_frame` + `flat_state_check` +
/// `exact_layer_order` certifican que el gusset quad pliega plano y admite orden
/// de capas — la molécula que la Fase 5.5 no sabía construir, ahora certificada.
#[test]
fn el_gusset_quad_parte_el_trapecio_en_dos_rabbit_ears_certificadas() {
    let w = 1.0 + 5.0_f64.sqrt();
    let trap = [
        Point2::new(0.0, 0.0),
        Point2::new(w, 0.0),
        Point2::new(w - 1.0, 2.0),
        Point2::new(1.0, 2.0),
    ];
    let s5 = 5.0_f64.sqrt();
    let star = Tree::new(
        5,
        &[
            TreeEdge::new(4, 0, 1.9),
            TreeEdge::new(4, 1, s5 - 0.9),
            TreeEdge::new(4, 2, 0.9),
            TreeEdge::new(4, 3, s5 - 1.9),
        ],
    )
    .unwrap();

    let cp = universal_molecule(&trap, &star, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect("la diagonal (0,2) parte el trapecio en un gusset quad válido");

    // Conteos, derivados a mano arriba (segunda derivación de la enumeración).
    assert_eq!(cp.vertices.len(), 10);
    assert_eq!(cp.faces.len(), 8);
    let count = |a: CreaseAssignment| cp.creases.iter().filter(|c| c.assignment == a).count();
    assert_eq!(count(CreaseAssignment::Mountain), 8);
    assert_eq!(count(CreaseAssignment::Valley), 3);
    assert_eq!(count(CreaseAssignment::Border), 6);

    // El GUSSET es la ÚNICA valle con los dos extremos interiores (las orejas
    // tienen un extremo en el borde). Sus extremos son las esquinas del corte.
    let gusset: Vec<&engine::cp::Crease> = cp
        .creases
        .iter()
        .filter(|c| {
            c.assignment == CreaseAssignment::Valley
                && !cp.vertices[c.v0].is_boundary
                && !cp.vertices[c.v1].is_boundary
        })
        .collect();
    assert_eq!(
        gusset.len(),
        1,
        "debe haber exactamente un segmento de partición"
    );
    let g = gusset[0];

    // La coordenada y del extremo INFERIOR del gusset es la altura de partición
    // (3+√5)/20 exacta, porque la base es el eje X y el inset es uniforme.
    let y_low = cp.vertices[g.v0]
        .position
        .y
        .min(cp.vertices[g.v1].position.y);
    let expected = (3.0 + s5) / 20.0;
    assert!(
        (y_low - expected).abs() <= 1e-9,
        "altura de partición {y_low}, esperada (3+√5)/20 = {expected}"
    );

    // Cada esquina del corte es un vértice de grado 4 con 3 montañas y 1 valle.
    for &cut in &[g.v0, g.v1] {
        let inc: Vec<CreaseAssignment> = cp
            .creases
            .iter()
            .filter(|c| c.v0 == cut || c.v1 == cut)
            .map(|c| c.assignment)
            .collect();
        assert_eq!(inc.len(), 4, "la esquina del corte es de grado 4");
        assert_eq!(
            inc.iter()
                .filter(|&&a| a == CreaseAssignment::Mountain)
                .count(),
            3
        );
        assert_eq!(
            inc.iter()
                .filter(|&&a| a == CreaseAssignment::Valley)
                .count(),
            1
        );
    }

    certify_molecule(&cp, "gusset quad del trapecio");
}

/// Determinismo del barrido: rotar los vértices de entrada (mismo polígono,
/// mismos nodos) da el MISMO CP bit a bit. La garantía llega a la aritmética:
/// nodos de fusión y longitudes canónicas se suman en orden lexicográfico, no
/// en orden de llegada. Se usa el rectángulo de Maekawa porque ejercita las dos
/// clases de evento (fusión y terminal de segmento).
#[test]
fn rotar_la_entrada_de_la_molecula_universal_da_el_mismo_cp_bit_a_bit() {
    let rect = [
        Point2::new(0.0, 0.0),
        Point2::new(4.0, 0.0),
        Point2::new(4.0, 2.0),
        Point2::new(0.0, 2.0),
    ];
    let htree = Tree::new(
        6,
        &[
            TreeEdge::new(4, 5, 2.0),
            TreeEdge::new(4, 0, 1.0),
            TreeEdge::new(5, 1, 1.0),
            TreeEdge::new(5, 2, 1.0),
            TreeEdge::new(4, 3, 1.0),
        ],
    )
    .unwrap();

    let base = universal_molecule(&rect, &htree, &[0, 1, 2, 3], 1.0, ACTIVE_TOL).unwrap();
    for shift in 1..4 {
        let poly: Vec<Point2<f64>> = (0..4).map(|i| rect[(i + shift) % 4]).collect();
        let nodes: Vec<usize> = (0..4).map(|i| (i + shift) % 4).collect();
        let rotated = universal_molecule(&poly, &htree, &nodes, 1.0, ACTIVE_TOL).unwrap();
        assert_eq!(
            canonical_json(&base),
            canonical_json(&rotated),
            "la rotación {shift} cambió la molécula"
        );
    }
}

/// Determinismo del barrido CON PARTICIÓN: rotar la entrada del gusset quad da
/// el mismo CP bit a bit. Es el caso que ejercita el desempate del evento de
/// partición, que se hace por el par de `rep` (invariante por rotación) y no por
/// el orden de anillo, que sí rota. El gusset se dibuja una vez y las dos
/// submoléculas se pegan igual sea cual sea el vértice de arranque.
#[test]
fn rotar_la_entrada_del_gusset_quad_da_el_mismo_cp_bit_a_bit() {
    let w = 1.0 + 5.0_f64.sqrt();
    let trap = [
        Point2::new(0.0, 0.0),
        Point2::new(w, 0.0),
        Point2::new(w - 1.0, 2.0),
        Point2::new(1.0, 2.0),
    ];
    let s5 = 5.0_f64.sqrt();
    let star = Tree::new(
        5,
        &[
            TreeEdge::new(4, 0, 1.9),
            TreeEdge::new(4, 1, s5 - 0.9),
            TreeEdge::new(4, 2, 0.9),
            TreeEdge::new(4, 3, s5 - 1.9),
        ],
    )
    .unwrap();

    let base = universal_molecule(&trap, &star, &[0, 1, 2, 3], 1.0, ACTIVE_TOL).unwrap();
    for shift in 1..4 {
        let poly: Vec<Point2<f64>> = (0..4).map(|i| trap[(i + shift) % 4]).collect();
        let nodes: Vec<usize> = (0..4).map(|i| (i + shift) % 4).collect();
        let rotated = universal_molecule(&poly, &star, &nodes, 1.0, ACTIVE_TOL).unwrap();
        assert_eq!(
            canonical_json(&base),
            canonical_json(&rotated),
            "la rotación {shift} cambió el gusset quad"
        );
    }
}

/// La hipótesis se comprueba ENTERA antes de construir nada: un lado con
/// holgura llega como `BoundaryPathNotActive`, exactamente igual que en
/// `active_polygon_check`. El barrido no tiene una puerta trasera.
#[test]
fn la_molecula_universal_rechaza_un_poligono_no_activo_con_el_error_de_la_hipotesis() {
    let square = [
        Point2::new(0.0, 0.0),
        Point2::new(2.0, 0.0),
        Point2::new(2.0, 2.0),
        Point2::new(0.0, 2.0),
    ];
    // Estrella demasiado corta: el lado 0 mide 2 pero el árbol exige 1.8.
    let short = Tree::new(
        5,
        &[
            TreeEdge::new(4, 0, 0.9),
            TreeEdge::new(4, 1, 0.9),
            TreeEdge::new(4, 2, 0.9),
            TreeEdge::new(4, 3, 0.9),
        ],
    )
    .unwrap();
    let err = universal_molecule(&square, &short, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect_err("un lado con holgura no es un camino activo");
    assert!(
        matches!(err, MoleculeError::BoundaryPathNotActive { edge: 0, .. }),
        "se esperaba BoundaryPathNotActive en el lado 0, llegó {err:?}"
    );
}
