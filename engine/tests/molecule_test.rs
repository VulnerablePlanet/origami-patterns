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
use engine::kawasaki::kawasaki_check;
use engine::maekawa::maekawa_check;
use engine::molecule::{active_polygon_check, rabbit_ear_molecule, MoleculeError};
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
    rabbit_ear_molecule(
        &triangle_345(),
        &star_345(),
        &[0, 1, 2],
        1.0,
        0,
        ACTIVE_TOL,
    )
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
fn assignment_between(
    cp: &CreasePattern,
    a: VertexId,
    b: VertexId,
) -> Option<CreaseAssignment> {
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
    assert_eq!(cp.vertices.len(), 5, "A, B, C, el incentro y el pie de la oreja");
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
    assert_eq!(cp.creases.len(), 8, "3 bisectrices + 1 oreja + 4 tramos de borde");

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
    assert!((sectors[0] - std::f64::consts::FRAC_PI_4).abs() < 1e-12, "45°");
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
        &rabbit_ear_molecule(&triangle_345(), &star_345(), &[0, 1, 2], 1.0, 0, ACTIVE_TOL)
            .unwrap(),
    );
    let b = canonical_json(
        &rabbit_ear_molecule(&triangle_345(), &star_345(), &[0, 1, 2], 1.0, 1, ACTIVE_TOL)
            .unwrap(),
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
    assert!((r - 1.0).abs() < 1e-12, "el inradio del 3-4-5 es 1, salió {r}");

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
    assert_eq!(flap_by_tree, vec![1.0, 3.0, 2.0], "l_A = 1, l_B = 3, l_C = 2");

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
    let base = canonical_json(
        &rabbit_ear_molecule(&tri, &tree, &[0, 1, 2], 1.0, 0, ACTIVE_TOL).unwrap(),
    );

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

    assert_eq!(base, rot1, "rotar [A,B,C] → [B,C,A] no puede mover ni un ULP");
    assert_eq!(base, rot2, "rotar [A,B,C] → [C,A,B] no puede mover ni un ULP");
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

/// Un vértice de 180° tampoco es convexo ESTRICTO: no es una esquina y no define
/// bisectriz. Se rechaza con el mismo error y con giro ~0, que es lo que es.
#[test]
fn un_vertice_colineal_se_rechaza_por_no_ser_convexo_estricto() {
    let flat = vec![
        Point2::new(0.0, 0.0),
        Point2::new(2.0, 0.0), // en medio del lado (0,0)–(4,0)
        Point2::new(4.0, 0.0),
        Point2::new(0.0, 3.0),
    ];
    let tree = star_345();
    let err = active_polygon_check(&flat, &tree, &[0, 1, 2, 3], 1.0, ACTIVE_TOL)
        .expect_err("un vértice de 180° no es convexo estricto");
    match err {
        MoleculeError::NotConvex { vertex, turn } => {
            assert_eq!(vertex, 1);
            assert!(turn.abs() < 1e-9, "el giro de un vértice colineal es ~0: {turn}");
        }
        otro => panic!("se esperaba NotConvex, salió {otro:?}"),
    }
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
            assert!((required - 3.5).abs() < 1e-12, "el árbol pide 1 + 2.5 = 3.5");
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
    let err = active_polygon_check(&cw, &star_345(), &[0, 1, 2], 1.0, ACTIVE_TOL)
        .expect_err("horario");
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
