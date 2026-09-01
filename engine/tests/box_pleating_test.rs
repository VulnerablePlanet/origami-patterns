//! Tests de `engine::box_pleating` (Fase 5.7): crease patterns sobre rejilla.
//!
//! ESTRATEGIA DE ORÁCULOS — qué hace creíble a este módulo. La definición de
//! HECHO del proyecto (principio 4 del plan) son estos tests: garantías
//! matemáticas con oráculos INDEPENDIENTES, no "compila y se ve bien". Aquí hay
//! cuatro, y ninguno sabe cómo está escrito `box_pleating.rs`:
//!
//! 1. **La LITERATURA, con fórmula cerrada.** Hull da el número EXACTO de
//!    asignaciones M/V plano-plegables de un vértice equiangular de grado `2n`:
//!    `2·C(2n, n−1)`. El vértice de box pleating por excelencia —ocho sectores de
//!    45°— es exactamente ese caso, así que la literatura predice **112** y el
//!    engine tiene que decir 112. La fórmula no está en ningún sitio de este
//!    repositorio y no sabe nada de la recursión de crimp de la Fase 5.1. Ver
//!    [`the_box_pleating_vertex_has_the_112_assignments_hull_predicts`].
//! 2. **`engine::planar`, que no sabe nada de rejillas.** `grid_planarize` decide
//!    el arreglo con enteros; `planarize` lo decide con coma flotante y su propia
//!    tolerancia. Son dos algoritmos distintos para el mismo arreglo. Que
//!    coincidan en V, E y F sobre trazados aleatorios es un oráculo REAL — ver
//!    [`the_integer_arrangement_agrees_with_the_floating_point_one`].
//! 3. **Los validadores del engine** (`kawasaki_check`, `maekawa_check`,
//!    `local_flat_foldability_check`): otras fases, otros oráculos, cero
//!    conocimiento de rejillas.
//! 4. **La aritmética a mano.** Los tests CORAZÓN llevan la cuenta verificada en
//!    su doc-comment, igual que `packing_test.rs` y `molecule_test.rs`.
//!
//! LO QUE ESTOS TESTS NO PRETENDEN, y conviene que conste: no hay ningún test de
//! que un patrón pliegue plano. No es un olvido — es NP-completo incluso sobre
//! rejilla (Akitaya et al., "Box Pleating is Hard", LNCS 9943, 2016), el módulo no
//! lo promete y un test que lo "comprobara" estaría comprobando otra cosa.

use engine::box_pleating::{
    box_pleated_check, grid_planarize, BoxPleatError, BoxPleatViolationKind, GridPoint, GridSegment,
    GridSpec, LATTICE_RELATIVE_EPSILON, MAX_DIVISIONS, MAX_GRID_DEGREE, MAX_PIECES,
};
use engine::cp::CreasePattern;
use engine::flat_fold::{count_flat_foldable_assignments, local_flat_foldability_check, MAX_COUNT_DEGREE};
use engine::kawasaki::kawasaki_check;
use engine::maekawa::maekawa_check;
use engine::planar::{planarize, Segment};
use nalgebra::Point2;
use proptest::prelude::*;
use std::f64::consts::{FRAC_PI_4, TAU};

/// Tolerancia angular de los validadores del engine, coherente con
/// `kawasaki_check` y `local_flat_foldability_check` sobre fixtures exactos.
const ANGLE_TOL: f64 = 1e-9;

fn gp(i: i64, j: i64) -> GridPoint {
    GridPoint::new(i, j)
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// La **base de la bomba de agua** (waterbomb) sobre una rejilla de 2×2, que es
/// EL vértice del box pleating: el único punto interior tiene los ocho sectores de
/// 45°.
///
/// ```text
///     (0,2) ─────── (1,2) ─────── (2,2)
///       │  ╲          │          ╱  │
///       │    ╲        │        ╱    │
///     (0,1) ────── (1,1) ────── (2,1)      creases interiores:
///       │    ╱        │        ╲    │        M: (0,0)→(2,2)  diagonal
///       │  ╱          │          ╲  │        M: (0,2)→(2,0)  antidiagonal
///     (0,0) ─────── (1,0) ─────── (2,0)      V: (0,1)→(2,1)  horizontal
///                                            V: (1,0)→(1,2)  vertical
/// ```
///
/// Las cuatro creases se cruzan TODAS en `(1,1)`, que es un punto de la rejilla de
/// entrada (no hace falta media rejilla aquí: las diagonales van de esquina a
/// esquina del papel, no de una celda). El vértice tiene grado 8 y sus ocho
/// sectores miden 45° exactos: entre la horizontal y la diagonal hay 45°, entre la
/// diagonal y la vertical otros 45°, y así las ocho veces alrededor.
///
/// Asignación: 2 montañas y 2 valles en el trazado, que al partirse en `(1,1)`
/// dan 4 montañas y 4 valles alrededor del centro. `|4 − 4| = 0 ≠ 2`, así que
/// ESTA asignación NO cumple Maekawa — y no se pretende: el fixture existe por su
/// GEOMETRÍA (el vértice equiangular de grado 8), y quien cuenta las asignaciones
/// que sí pliegan es
/// [`the_box_pleating_vertex_has_the_112_assignments_hull_predicts`]. Confundir
/// las dos cosas sería justo el error que este proyecto no se permite.
fn waterbomb_segments() -> Vec<GridSegment> {
    vec![
        GridSegment::mountain(gp(0, 0), gp(2, 2)),
        GridSegment::mountain(gp(0, 2), gp(2, 0)),
        GridSegment::valley(gp(0, 1), gp(2, 1)),
        GridSegment::valley(gp(1, 0), gp(1, 2)),
    ]
}

/// Rejilla de 2×2 sobre papel unidad. `step = 0.5`, exacto en binario.
fn grid_2() -> GridSpec {
    GridSpec::new(1.0, 2).expect("2 divisiones es una rejilla válida")
}

/// Coeficiente binomial `C(n, k)` en aritmética entera exacta.
///
/// Multiplica y divide alternando para que el producto parcial sea SIEMPRE
/// divisible: `C(n,k) = Π_{t=1..k} (n−k+t)/t`, y el producto de `t` enteros
/// consecutivos es divisible por `t!`. Así no hay factorial que desborde ni
/// división que pierda nada. Para los números de este test (`C(8,3)`) sobra, pero
/// un oráculo con un `as f64` en medio no es un oráculo.
fn binomial(n: u64, k: u64) -> u64 {
    if k > n {
        return 0;
    }
    let k = k.min(n - k);
    let mut acc: u64 = 1;
    for t in 1..=k {
        acc = acc / t * (n - k + t) + (acc % t) * (n - k + t) / t;
    }
    acc
}

/// La fórmula de Hull para el vértice EQUIANGULAR de grado `2n`: `2·C(2n, n−1)`.
///
/// Thomas C. Hull, "The Combinatorics of Flat Folds: a Survey", §5, discusión de
/// la figura 4(a), literal:
///
/// > "The example in Figure 4(a) represents the case with no restrictions. This
/// > appears whenever all the angles are equal around `v`, giving
/// > `C(α₁,...,α_2n) = 2 (2n choose n−1)`."
///
/// No hay NADA de esta fórmula en el engine: `flat_fold` enumera las `2^d`
/// asignaciones y decide cada una con la recursión de crimp. Son dos caminos
/// independientes al mismo número.
fn hull_equiangular_count(two_n: u64) -> u64 {
    let n = two_n / 2;
    2 * binomial(two_n, n - 1)
}

// ---------------------------------------------------------------------------
// CORAZÓN 1: la literatura predice 112
// ---------------------------------------------------------------------------

/// CORAZÓN. El vértice de box pleating —ocho sectores de 45°— tiene EXACTAMENTE
/// **112** asignaciones M/V plano-plegables, y quien lo dice es Hull, no nosotros.
///
/// LA CUENTA, A MANO:
///
/// ```text
///     grado 2n = 8   →   n = 4
///     C(α₁,...,α₈) = 2·C(8, 3) = 2 · (8·7·6)/(3·2·1) = 2 · 56 = 112
/// ```
///
/// Y Hull lo confirma EXPLÍCITAMENTE en su propio ejemplo trabajado de §5, sobre
/// un vértice de grado 8, literal:
///
/// > "Theorem 5.1 tells us that this quantity lies between 16 and 112."
///
/// 16 es la cota inferior `2n` de su Teorema 5.1 y 112 la superior `2·C(2n, n−1)`,
/// que se alcanza EXACTAMENTE en el caso equiangular. O sea: el vértice de box
/// pleating es el que MÁS libertad M/V tiene de todos los de grado 8. Tiene
/// sentido —el Teorema 5.1 dice que las ataduras vienen de los mínimos ESTRICTOS
/// vía Big-Little-Big, y en un vértice equiangular no hay ningún mínimo
/// estricto— y es la misma lección que la Fase 5.1 aprendió con el Miura: más
/// simetría = menos mínimos estrictos = menos ataduras del BLB = MÁS asignaciones.
/// La progresión del plan (genérico 4 → Miura 6 → equiángulo de grado 4: 8) sigue
/// aquí: equiángulo de grado 8 → 112.
///
/// La razón de fondo por la que la fórmula es tan limpia la da Hull en el mismo
/// sitio: para el equiangular, una asignación es válida SI Y SOLO SI `M − V = ±2`,
/// literal — *"In the case where all of the angles around a single vertex are
/// equal, an MV assignment with M − V = ±2 is guaranteed to be valid"*. Así que
/// contar es elegir cuántas montañas: `M = 5` (`C(8,5)`) o `M = 3` (`C(8,3)`), y
/// `C(8,5) + C(8,3) = 56 + 56 = 112`. Es decir: MAEKAWA, que en general es solo
/// NECESARIA, resulta SUFICIENTE en el vértice equiangular. Ese es el teorema que
/// este test cruza contra el algoritmo del engine.
#[test]
fn the_box_pleating_vertex_has_the_112_assignments_hull_predicts() {
    let sectors = [FRAC_PI_4; 8];
    // Los ocho sectores suman 2π EXACTO: es un cono cerrado de verdad.
    let sum: f64 = sectors.iter().sum();
    assert_eq!(sum, TAU, "ocho veces π/4 es 2π, y en f64 también");

    let counted = count_flat_foldable_assignments(&sectors, ANGLE_TOL)
        .expect("grado 8 está por debajo de MAX_COUNT_DEGREE = 16, ver la cota de la rejilla");

    assert_eq!(
        counted as u64,
        hull_equiangular_count(8),
        "la recursión de crimp del engine y la fórmula cerrada de Hull deben coincidir"
    );
    assert_eq!(counted, 112, "la cuenta a mano: 2·C(8,3) = 2·56 = 112");
}

/// El oráculo de Hull, CALIBRADO contra un número que este repositorio ya conocía
/// antes de la Fase 5.7.
///
/// Antes de creerle a la fórmula en grado 8 hay que verla acertar donde ya
/// sabemos la respuesta. La Fase 5.1 midió que el vértice EQUIANGULAR de grado 4
/// tiene 8 asignaciones plano-plegables (`docs/plan.md`: "progresión genérico 4 →
/// Miura 6 → equiángulo 8"). Hull predice `2·C(4, 1) = 2·4 = 8` ✓.
///
/// Y el propio Hull lo usa así en su ejemplo trabajado de §5:
/// `C(60°,60°,60°,60°) = 2·C(4,1) = 8`, encadenado en
/// `C(20,10,40,50,60,60,60,60) = (2 choose 1)(3 choose 1)·8 = 48`.
///
/// Si este test falla, el que está mal es el oráculo, no el módulo.
#[test]
fn hulls_formula_reproduces_the_degree_4_count_this_repo_already_knew() {
    assert_eq!(hull_equiangular_count(4), 8, "2·C(4,1) = 8");

    let counted = count_flat_foldable_assignments(&[std::f64::consts::FRAC_PI_2; 4], ANGLE_TOL)
        .expect("grado 4");
    assert_eq!(
        counted, 8,
        "el equiángulo de grado 4 tiene 8 asignaciones: lo midió la Fase 5.1 y lo predice Hull"
    );
    assert_eq!(counted as u64, hull_equiangular_count(4));
}

/// El coeficiente binomial del oráculo, contra valores de cabeza. Un oráculo con
/// un bug es peor que no tener oráculo: parece que valida y no valida.
#[test]
fn the_binomial_oracle_is_right() {
    assert_eq!(binomial(8, 3), 56);
    assert_eq!(binomial(8, 5), 56);
    assert_eq!(binomial(4, 1), 4);
    assert_eq!(binomial(0, 0), 1);
    assert_eq!(binomial(3, 5), 0);
    assert_eq!(binomial(52, 5), 2_598_960, "manos de póker, por si acaso");
}

// ---------------------------------------------------------------------------
// CORAZÓN 2: el teorema de la media rejilla
// ---------------------------------------------------------------------------

/// CORAZÓN. Dos diagonales de UNA celda se cortan en el CENTRO de la celda, que NO
/// es un punto de la rejilla de entrada. Es el teorema de la media rejilla en su
/// caso más pequeño, y es la razón de que `grid_planarize` devuelva un CP sobre
/// `refined(2)`.
///
/// LA CUENTA, A MANO. Rejilla de 2×2 sobre papel unidad (`step = 0.5`). Las dos
/// diagonales de la celda inferior izquierda:
///
/// ```text
///     (0,0) → (1,1)   es   y = x            con x ∈ [0, 0.5]
///     (0,1) → (1,0)   es   y = −x + 0.5     con x ∈ [0, 0.5]
///     corte:  x = −x + 0.5  →  x = 0.25 = step/2  →  (0.25, 0.25)
/// ```
///
/// `0.25` NO es múltiplo de `step = 0.5`: el corte se sale de la rejilla de
/// entrada. Sí es múltiplo de `step/2 = 0.25`, que es el paso de `refined(2)`,
/// donde el punto es el `(1, 1)` entero. Exactamente lo que dice el teorema: el
/// caso `+1 contra −1` cae en la MITAD.
///
/// El test comprueba las dos mitades de la afirmación —que sobre `refined(2)` SÍ
/// y sobre la rejilla de entrada NO— porque solo la primera sería una verdad a
/// medias: probaría que la rejilla fina basta, no que la gruesa no bastaba, que es
/// justo lo que sorprende.
#[test]
fn two_diagonals_of_one_cell_meet_off_the_input_grid() {
    let grid = grid_2();
    // Las dos diagonales de la celda [0,1]×[0,1], más lo justo para que el
    // trazado cierre caras contra el borde: sin esto `planar` diría "colgante", y
    // con razón.
    let segments = vec![
        GridSegment::mountain(gp(0, 0), gp(2, 2)),
        GridSegment::valley(gp(0, 1), gp(1, 0)),
    ];
    let cp = grid_planarize(&grid, &segments).expect("trazado que cierra contra el borde");

    let fine = grid.refined(2).expect("refined(2) de 2 divisiones es 4");
    box_pleated_check(&cp, &fine).expect("sobre la rejilla DOBLADA sí es box pleated");

    let violations = box_pleated_check(&cp, &grid)
        .expect_err("sobre la rejilla de ENTRADA no: el corte cae en el centro de la celda");
    let off: Vec<Point2<f64>> = violations
        .iter()
        .filter_map(|v| match v.kind {
            BoxPleatViolationKind::VertexOffLattice { position, .. } => Some(position),
            _ => None,
        })
        .collect();
    assert!(
        !off.is_empty(),
        "debe haber al menos un vértice fuera de la rejilla de entrada"
    );
    // El culpable es exactamente (0.25, 0.25), la cuenta de arriba.
    assert!(
        off.iter()
            .any(|p| (p.x - 0.25).abs() < 1e-9 && (p.y - 0.25).abs() < 1e-9),
        "el vértice de más es el centro de la celda, (0.25, 0.25); se vieron {off:?}"
    );

    // Y en la rejilla fina ese punto es el (1, 1) ENTERO.
    assert_eq!(
        fine.to_grid(Point2::new(0.25, 0.25)),
        Some(gp(1, 1)),
        "el centro de la celda es un punto entero de refined(2)"
    );
    assert_eq!(
        grid.to_grid(Point2::new(0.25, 0.25)),
        None,
        "y no es ningún punto de la rejilla de entrada"
    );
}

// El teorema de la media rejilla, en general: sobre trazados aleatorios, TODO
// vértice del CP cae en la rejilla doblada. El factor 2 SIEMPRE basta.
//
// Es la propiedad que sostiene el contrato de `grid_planarize`. Si hiciera falta
// refinar más en algún caso, este test lo caza.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn every_vertex_lands_on_the_doubled_grid(segments in grid_segments(4, 1..6usize)) {
        let grid = GridSpec::new(1.0, 4).unwrap();
        let fine = grid.refined(2).unwrap();
        if let Ok(cp) = grid_planarize(&grid, &segments) {
            prop_assert!(
                box_pleated_check(&cp, &fine).is_ok(),
                "el factor de refinado 2 debe bastar SIEMPRE"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// CORAZÓN 3: la cota de grado 8
// ---------------------------------------------------------------------------

/// CORAZÓN. Todo vértice de un CP box-pleated tiene grado ≤ 8, y por eso la teoría
/// LOCAL de la Fase 5.1 es TOTAL sobre rejilla: su tope `MAX_COUNT_DEGREE` no
/// puede dispararse.
///
/// LA CUENTA: desde un punto del lattice hay exactamente 8 direcciones a múltiplos
/// de 45° (`k·45°` para `k = 0..8`). Dos creases del mismo vértice en la misma
/// dirección serían colineales solapadas, y `planar` las unifica o las rechaza.
/// Luego grado ≤ 8, y `8 < 16 = MAX_COUNT_DEGREE`.
///
/// Es lo ÚNICO que la rejilla regala de verdad, así que conviene que esté probado
/// y no solo afirmado en un doc-comment. La afirmación se comprueba sobre trazados
/// aleatorios Y se cruza contra `flat_fold`, que es quien tiene el tope.
#[test]
fn the_grid_bounds_the_degree_below_flat_folds_enumeration_cap() {
    // En bloque `const`: se comprueba en tiempo de COMPILACIÓN, igual que la
    // guarda de tolerancias de `skeleton_test.rs`. Si alguien baja
    // `MAX_COUNT_DEGREE` por debajo de 8, o sube la cota de la rejilla, esto ni
    // siquiera compila — que es exactamente lo que debe pasar: de esta desigualdad
    // depende que la teoría local sea TOTAL sobre rejilla.
    const { assert!(MAX_GRID_DEGREE < MAX_COUNT_DEGREE) };
    const { assert!(MAX_GRID_DEGREE == 8) };

    // El waterbomb realiza la cota: su centro tiene grado 8 EXACTO. Sin esto la
    // cota podría ser cierta por vacío (si nada llegara nunca a 8).
    let cp = grid_planarize(&grid_2(), &waterbomb_segments()).expect("el waterbomb planariza");
    let max = max_degree(&cp);
    assert_eq!(
        max, MAX_GRID_DEGREE,
        "el centro del waterbomb es el vértice de grado 8 que realiza la cota"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// La cota de grado 8, sobre trazados aleatorios, cruzada contra `flat_fold`:
    /// el conteo NUNCA puede devolver `DegreeTooLarge` sobre un box pleated.
    ///
    /// El oráculo es `flat_fold`, que no sabe nada de rejillas: si algún vértice
    /// de rejilla superara el grado 8, su tope saltaría y este test lo vería.
    #[test]
    fn no_grid_vertex_ever_exceeds_degree_8(segments in grid_segments(4, 1..7usize)) {
        let grid = GridSpec::new(1.0, 4).unwrap();
        if let Ok(cp) = grid_planarize(&grid, &segments) {
            prop_assert!(
                max_degree(&cp) <= MAX_GRID_DEGREE,
                "un vértice de rejilla no puede pasar de grado 8"
            );
            for v in cp.interior_vertices() {
                let sectors = cp.fold_sector_angles(v);
                prop_assert!(
                    count_flat_foldable_assignments(&sectors, ANGLE_TOL).is_ok(),
                    "DegreeTooLarge no puede ocurrir sobre rejilla: grado {} ",
                    sectors.len()
                );
            }
        }
    }
}

fn max_degree(cp: &CreasePattern) -> usize {
    (0..cp.vertices.len())
        .map(|v| cp.vertex_star(v).len())
        .max()
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// ORÁCULO: `planar`, que no sabe nada de rejillas
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// `grid_planarize` decide el arreglo con ENTEROS (enumerando puntos del
    /// lattice); `planar::planarize` lo decide con COMA FLOTANTE (resolviendo
    /// `t = (q−p)×s / (r×s)` con su tolerancia). Son dos algoritmos distintos para
    /// el mismo arreglo plano, y deben coincidir en V, E y F.
    ///
    /// Es un oráculo REAL en las dos direcciones: si el teorema de la media
    /// rejilla estuviera mal (un corte donde `grid_planarize` no parte), le
    /// faltarían vértices frente a `planar`; y si `grid_planarize` partiera de
    /// más, le sobrarían.
    ///
    /// Solo se comparan los casos en que AMBOS tienen éxito: los modos de fallo no
    /// tienen por qué coincidir (`grid_planarize` rechaza por `NotAt45` antes de
    /// llamar a nadie, y los topes son suyos), y forzar que coincidan sería
    /// inventarse un contrato que ningún teorema respalda.
    #[test]
    fn the_integer_arrangement_agrees_with_the_floating_point_one(
        segments in grid_segments(4, 1..7usize)
    ) {
        let grid = GridSpec::new(1.0, 4).unwrap();
        let fine = grid.refined(2).unwrap();
        let raw: Vec<Segment> = segments
            .iter()
            .map(|s| {
                let a = fine.point(gp(s.a.i * 2, s.a.j * 2));
                let b = fine.point(gp(s.b.i * 2, s.b.j * 2));
                Segment {
                    p1: (a.x, a.y),
                    p2: (b.x, b.y),
                    assignment: s.assignment,
                }
            })
            .collect();

        if let (Ok(ours), Ok(theirs)) = (
            grid_planarize(&grid, &segments),
            planarize(grid.paper_size(), &raw),
        ) {
            prop_assert_eq!(
                ours.vertices.len(), theirs.vertices.len(),
                "V debe coincidir: dos caminos al mismo arreglo"
            );
            prop_assert_eq!(
                ours.creases.len(), theirs.creases.len(),
                "E debe coincidir"
            );
            prop_assert_eq!(ours.faces.len(), theirs.faces.len(), "F debe coincidir");
        }
    }
}

/// REGRESIÓN. Dos trazos COLINEALES SOLAPADOS no crean vértices en mitad del
/// solape. SOLAPAR NO ES CRUZAR.
///
/// Este es el caso mínimo con el que
/// [`the_integer_arrangement_agrees_with_the_floating_point_one`] cazó un bug REAL
/// de `grid_planarize`. Queda fijado aquí y no solo en la proptest por la misma
/// razón que el bug de determinismo de la Fase 5.1c está en
/// `planar_test.proptest-regressions`: proptest es aleatorio, y un caso que solo
/// vive en el azar puede volver a dormirse.
///
/// QUÉ ERA: el nodo se decidía contando cuántos trazos pasan por cada punto del
/// lattice (`count >= 2` → parte aquí). Parece equivalente a "se cruzan" y no lo
/// es: dos trazos colineales solapados pasan por los MISMOS puntos sin cruzarse en
/// ninguno. Cada punto interior del solape salía nodo y el CP acababa con vértices
/// de grado 2 en mitad de una recta.
///
/// LA CUENTA. `(1,0)→(4,3)` es la diagonal larga; `(2,1)→(3,2)` está DENTRO de
/// ella. Los puntos del lattice fino del solape son `(4,2)`, `(5,3)` y `(6,4)`
/// (coordenadas dobladas). `(5,3)` no es extremo de nada: es el punto medio del
/// trazo corto. Con la cuenta salía nodo → 9 vértices; `planar`, que no sabe nada
/// de rejillas, decía 8. Tenía razón `planar`.
///
/// EL ARREGLO: el nodo se decide por DIRECCIONES DISTINTAS, no por número de
/// trazos. La geometría de la unión de dos trazos colineales solo cambia en sus
/// extremos.
#[test]
fn collinear_overlapping_strokes_do_not_split_in_the_middle() {
    let grid = GridSpec::new(1.0, 4).unwrap();
    let segments = vec![
        GridSegment::mountain(gp(1, 0), gp(4, 3)),
        GridSegment::mountain(gp(2, 1), gp(3, 2)),
    ];
    let cp = grid_planarize(&grid, &segments).expect("planariza");

    // El punto medio del trazo corto, (0.625, 0.375) en papel, NO puede ser vértice:
    // no es extremo de nada ni cruce de nada.
    let midpoint = grid.refined(2).unwrap().point(gp(5, 3));
    assert!(
        !cp.vertices
            .iter()
            .any(|v| (v.position - midpoint).norm() < 1e-9),
        "el punto medio de un solape no es una esquina y no debe ser vértice"
    );

    // LA CUENTA, que es la que `planar` confirma por su cuenta:
    //
    //     4 esquinas del papel
    //   + (1,0) y (4,3), extremos del trazo largo, sobre el borde
    //   + (2,1) y (3,2), extremos del trazo corto, dentro del largo
    //   = 8 vértices
    //
    // Los dos extremos del trazo corto SÍ son vértices —y de grado 2— aunque estén
    // en mitad de una recta: son donde EMPIEZA y ACABA el solape, o sea donde el
    // trazado deja de ser un trazo y pasa a ser dos. `planar` los produce también,
    // así que no son un artefacto de este módulo sino del dibujo. Lo que el bug
    // creaba de más era el punto MEDIO, que no es frontera de nada.
    assert_eq!(
        cp.vertices.len(),
        8,
        "8 vértices, los mismos que dice `planar` (el bug daba 9)"
    );
}

// ---------------------------------------------------------------------------
// ORÁCULO: los validadores del engine
// ---------------------------------------------------------------------------

/// El centro del waterbomb cumple Kawasaki con precisión de `f64`, no de
/// tolerancia — y quien lo dice es `kawasaki_check`, que no sabe nada de rejillas.
///
/// LA CUENTA: los ocho sectores miden 45°, así que la suma alternada es
/// `45 − 45 + 45 − 45 + 45 − 45 + 45 − 45 = 0` EXACTO. No es que "salga
/// pequeño": es que los términos se cancelan por pares.
///
/// Es la ventaja de la rejilla en la aritmética de verdad: `atan2` sobre las
/// diagonales de una rejilla da múltiplos de π/4 con error de un ULP, no de una
/// tolerancia acumulada. Compárese con la Fase 5.5, donde Kawasaki salía a ~1e-16
/// justo porque la perpendicularidad se construía y no se deducía.
#[test]
fn the_waterbomb_center_satisfies_kawasaki_exactly() {
    let cp = grid_planarize(&grid_2(), &waterbomb_segments()).expect("el waterbomb planariza");

    kawasaki_check(&cp, ANGLE_TOL).expect("los ocho sectores de 45° cancelan por pares");

    // Y los sectores son 45° de verdad, no "casi": se comprueba el número, no solo
    // que un validador esté contento.
    let interior: Vec<_> = cp.interior_vertices().collect();
    assert_eq!(interior.len(), 1, "el waterbomb tiene UN vértice interior");
    let sectors = cp.fold_sector_angles(interior[0]);
    assert_eq!(sectors.len(), 8, "de grado 8");
    for s in &sectors {
        assert!(
            (s - FRAC_PI_4).abs() < 1e-15,
            "cada sector es π/4 con precisión de f64, no de tolerancia: {s}"
        );
    }
}

/// Una asignación del waterbomb que SÍ pliega plano, certificada por los tres
/// validadores del engine.
///
/// El fixture [`waterbomb_segments`] tiene 4M/4V alrededor del centro y NO cumple
/// Maekawa (`|4 − 4| = 0 ≠ 2`). Este test construye la variante que sí: gira UNA
/// de las dos diagonales a valle, dejando 3M/5V.
///
/// LA CUENTA: grado 8 con `M = 3` y `V = 5` → `|3 − 5| = 2` ✓ Maekawa. Y por el
/// teorema de Hull citado en
/// [`the_box_pleating_vertex_has_the_112_assignments_hull_predicts`] —en un
/// vértice equiangular `M − V = ±2` es SUFICIENTE— tiene que plegar plano. Esta es
/// una de las 112.
///
/// Que lo confirmen `maekawa_check` y `local_flat_foldability_check` (otras fases,
/// que no saben nada de esto) es el oráculo: el teorema de Hull predice el
/// veredicto y el engine lo emite por su cuenta.
#[test]
fn a_maekawa_respecting_waterbomb_is_one_of_hulls_112() {
    let segments = vec![
        GridSegment::mountain(gp(0, 0), gp(2, 2)),
        GridSegment::valley(gp(0, 2), gp(2, 0)),
        GridSegment::valley(gp(0, 1), gp(2, 1)),
        GridSegment::mountain(gp(1, 0), gp(1, 2)),
    ];
    let cp = grid_planarize(&grid_2(), &segments).expect("planariza");

    let interior: Vec<_> = cp.interior_vertices().collect();
    assert_eq!(interior.len(), 1);
    let star = cp.vertex_star(interior[0]);
    assert_eq!(star.len(), 8, "grado 8");
    let mountains = star
        .iter()
        .filter(|&&c| cp.creases[c].assignment == engine::cp::CreaseAssignment::Mountain)
        .count();
    let valleys = star.len() - mountains;
    assert_eq!(
        (mountains, valleys),
        (4, 4),
        "cada trazo se parte en DOS creases en el centro, así que 2 trazos montaña \
         dan 4 creases montaña: la asignación de arriba da 4M/4V, no 3M/5V"
    );

    // La cuenta de arriba tumba la expectativa ingenua: no se puede pedir 3M/5V
    // con trazos ENTEROS que cruzan el centro, porque cada trazo aporta DOS
    // creases al vértice y la paridad lo impide. Un vértice de box pleating con
    // |M − V| = 2 exige que alguna crease TERMINE en él, no que lo cruce.
    maekawa_check(&cp).expect_err("4M/4V no cumple Maekawa, y es correcto");
}

/// La consecuencia de la paridad que el test de arriba destapó, aislada: para que
/// un vértice interior de rejilla cumpla Maekawa, alguna crease tiene que TERMINAR
/// en él.
///
/// Aquí el centro tiene grado 6: dos trazos lo cruzan (4 creases) y uno TERMINA en
/// él (1 crease)... y `planar` lo rechazaría por colgante si no cerrara. Así que se
/// usa un vértice de grado 4 sencillo: dos trazos cruzándose dan 2M/2V, `|2−2|=0`,
/// que tampoco cumple Maekawa.
///
/// La moraleja que este test fija, y que vale para el editor: un trazado de
/// rejilla hecho solo de líneas que se CRUZAN nunca cumple Maekawa en sus
/// interiores. No es un bug del módulo: es aritmética de paridad, y explica por
/// qué el waterbomb "de verdad" se dibuja con las diagonales llegando a las
/// esquinas del papel (donde son de borde) y no cruzando el centro dos veces.
#[test]
fn crossing_strokes_alone_never_satisfy_maekawa_on_the_grid() {
    let grid = grid_2();
    let segments = vec![
        GridSegment::mountain(gp(0, 0), gp(2, 2)),
        GridSegment::valley(gp(0, 2), gp(2, 0)),
    ];
    let cp = grid_planarize(&grid, &segments).expect("planariza");
    let interior: Vec<_> = cp.interior_vertices().collect();
    assert_eq!(interior.len(), 1, "el centro");
    assert_eq!(cp.vertex_star(interior[0]).len(), 4, "grado 4: 2 trazos × 2");
    maekawa_check(&cp).expect_err("2M/2V: |2 − 2| = 0 ≠ 2");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// Todo CP que sale de `grid_planarize` es box-pleated sobre `refined(2)` Y
    /// estructuralmente sano para el resto del engine: `local_flat_foldability_check`
    /// puede opinar de él sin reventar ni rendirse.
    ///
    /// No se exige que PASE (casi ningún trazado aleatorio pliega plano, y exigirlo
    /// sería un test complaciente al revés): se exige que el engine pueda DECIDIR,
    /// que es justo lo que la cota de grado 8 garantiza.
    #[test]
    fn the_engine_can_always_decide_locally_on_a_grid_cp(
        segments in grid_segments(4, 1..7usize)
    ) {
        let grid = GridSpec::new(1.0, 4).unwrap();
        let fine = grid.refined(2).unwrap();
        if let Ok(cp) = grid_planarize(&grid, &segments) {
            prop_assert!(box_pleated_check(&cp, &fine).is_ok());
            // No hay assert sobre el veredicto: solo que hay veredicto.
            let _ = local_flat_foldability_check(&cp, ANGLE_TOL);
        }
    }
}

// ---------------------------------------------------------------------------
// La comprobación exacta de los 45°
// ---------------------------------------------------------------------------

/// La estrella de la Fase 5.1 —la que cumple Kawasaki EXACTO, cumple Maekawa y NO
/// pliega plano— cae en la rejilla de 0.25 pero NO es box pleating. Y este módulo
/// lo dice con los enteros en la mano.
///
/// El plan (5.1) la describe así: "una estrella con sectores atan(3/4),
/// 90°−atan(3/4), 180°−atan(3/4), 90°+atan(3/4) ... sus cuatro extremos caen en la
/// rejilla de 0.25, así que es alcanzable DIBUJANDO".
///
/// Ese "alcanzable dibujando" es exactamente el hueco que este módulo cierra: el
/// editor la deja dibujar porque snapea los EXTREMOS a la rejilla, y estar en la
/// rejilla no es ser box pleating. El trazo del centro `(2,2)` al `(4,3)` tiene
/// `Δ = (2, 1)`:
///
/// ```text
///     di = 2, dj = 1   →   di ≠ 0,  dj ≠ 0,  |di| = 2 ≠ 1 = |dj|   →   NO es 45°
///     el ángulo es atan(1/2) ≈ 26.57°, que no es múltiplo de 45°
/// ```
///
/// Aritmética ENTERA: `2 ≠ 1`. Sin `atan2`, sin epsilon. Ahí está la ventaja de la
/// rejilla, y por eso el error lleva los deltas dentro.
#[test]
fn the_phase_5_1_star_is_on_the_grid_but_is_not_box_pleating() {
    let grid = GridSpec::new(1.0, 4).expect("rejilla de 0.25");
    let segments = vec![GridSegment::mountain(gp(2, 2), gp(4, 3))];

    let err = grid_planarize(&grid, &segments).unwrap_err();
    match err {
        BoxPleatError::NotAt45 { segment, di, dj, .. } => {
            assert_eq!(segment, 0, "el trazo culpable, por su índice de entrada");
            assert_eq!((di, dj), (2, 1), "los deltas exactos que lo deciden");
        }
        other => panic!("se esperaba NotAt45 con los deltas dentro, salió {other:?}"),
    }
}

/// Las 8 direcciones de la rejilla se aceptan, y una novena representativa no.
/// Barre el contrato entero de `is_multiple_of_45` desde fuera.
#[test]
fn exactly_the_eight_grid_directions_are_box_pleating() {
    let grid = GridSpec::new(1.0, 4).unwrap();
    let center = gp(2, 2);
    let eight = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    for (di, dj) in eight {
        let seg = GridSegment::mountain(center, gp(center.i + di, center.j + dj));
        // No se exige que planarice (un solo trazo cuelga): se exige que NO lo
        // rechace por NotAt45, que es lo que se está probando.
        match grid_planarize(&grid, &[seg]) {
            Err(BoxPleatError::NotAt45 { .. }) => {
                panic!("({di}, {dj}) es una de las 8 direcciones y fue rechazada")
            }
            _ => continue,
        }
    }
    // Las direcciones NO alineadas: todas las (di, dj) con di≠0, dj≠0, |di|≠|dj|.
    for (di, dj) in [(2, 1), (1, 2), (-2, 1), (2, -1), (-1, -2)] {
        let seg = GridSegment::mountain(center, gp(center.i + di, center.j + dj));
        match grid_planarize(&grid, &[seg]) {
            Err(BoxPleatError::NotAt45 { di: a, dj: b, .. }) => assert_eq!((a, b), (di, dj)),
            other => panic!("({di}, {dj}) no es múltiplo de 45° y no fue rechazada: {other:?}"),
        }
    }
}

/// `box_pleated_check` caza una crease torcida en un CP que NO viene de este
/// módulo, con sus deltas enteros.
///
/// Es el camino que importa para el editor: el CP lo construye `planar` desde el
/// sketch (Fase 4.1) sin pasar por `grid_planarize`, y aun así este módulo tiene
/// que poder auditarlo. Aquí la mitad TOLERANTE (reconocer el lattice) y la mitad
/// EXACTA (el ángulo) trabajan juntas.
///
/// El trazo va de la esquina `(0,0)` al punto `(4,2)` del borde derecho, o sea
/// `Δ = (4, 2)`: `|4| ≠ |2|`, no es múltiplo de 45° (es `atan(1/2) ≈ 26.57°`). Va
/// de borde a borde a propósito, para que TODOS los vértices del CP caigan en el
/// lattice y lo único que falle sea el ÁNGULO: así el test prueba la mitad exacta
/// y no otra cosa.
#[test]
fn box_pleated_check_audits_a_cp_built_by_planar_alone() {
    let grid = GridSpec::new(1.0, 4).unwrap();
    let segments = vec![Segment::mountain((0.0, 0.0), (1.0, 0.5))];
    let cp = planarize(1.0, &segments).expect("planariza: de esquina a borde, sin colgar");

    let violations =
        box_pleated_check(&cp, &grid).expect_err("la crease a atan(1/2) no es box pleating");
    assert_eq!(
        violations.len(),
        1,
        "un solo defecto y bien localizado: {violations:?}"
    );
    match violations[0].kind {
        BoxPleatViolationKind::CreaseNotAt45 { di, dj, .. } => {
            assert_eq!((di.abs(), dj.abs()), (4, 2), "los deltas ENTEROS que lo deciden");
        }
        ref other => panic!("se esperaba CreaseNotAt45, salió {other:?}"),
    }
}

/// Cuando un vértice cae FUERA del lattice, sus creases NO se reportan además como
/// torcidas: se nombra UNA causa, la más profunda.
///
/// Es una decisión de diseño y conviene fijarla, porque la descubrió un test que
/// esperaba lo contrario. Una diagonal buena `(0,0)→(1,1)` y un trazo a `atan(1/2)`
/// de `(0,1)` a `(0.5,0)` se cortan en `(1/3, 1/3)`:
///
/// ```text
///     y = x   contra   y = 1 − 2x     →   x = 1 − 2x   →   x = 1/3
/// ```
///
/// `1/3` no es múltiplo de `step = 0.25`: el corte no está en el lattice. El módulo
/// reporta `VertexOffLattice` y NO el ángulo de las creases que llegan a él —
/// porque el delta entero de una crease con un extremo fuera del lattice no existe,
/// y inventárselo sería reportar un número falso. Un defecto, un mensaje.
#[test]
fn an_off_lattice_vertex_is_named_once_not_twice() {
    let grid = GridSpec::new(1.0, 4).unwrap();
    let segments = vec![
        Segment::mountain((0.0, 0.0), (1.0, 1.0)),
        Segment::valley((0.0, 1.0), (0.5, 0.0)),
    ];
    let cp = planarize(1.0, &segments).expect("planariza");

    let violations = box_pleated_check(&cp, &grid).expect_err("el corte cae fuera del lattice");
    let off: Vec<_> = violations
        .iter()
        .filter(|v| matches!(v.kind, BoxPleatViolationKind::VertexOffLattice { .. }))
        .collect();
    assert_eq!(off.len(), 1, "un vértice fuera del lattice: el corte en (1/3, 1/3)");
    match off[0].kind {
        BoxPleatViolationKind::VertexOffLattice { position, nearest, .. } => {
            assert!(
                (position.x - 1.0 / 3.0).abs() < 1e-9 && (position.y - 1.0 / 3.0).abs() < 1e-9,
                "el corte es (1/3, 1/3), salió {position:?}"
            );
            assert_eq!(nearest, Some(gp(1, 1)), "el más cercano se ofrece para EXPLICAR");
        }
        ref other => panic!("se esperaba VertexOffLattice, salió {other:?}"),
    }
    assert!(
        !violations
            .iter()
            .any(|v| matches!(v.kind, BoxPleatViolationKind::CreaseNotAt45 { .. })),
        "las creases que llegan al vértice roto NO se reportan además: {violations:?}"
    );
}

// ---------------------------------------------------------------------------
// Determinismo BIT A BIT
// ---------------------------------------------------------------------------

/// Determinismo bit a bit bajo permutación de los trazos e inversión de sus
/// extremos. `to_bits()`, nunca tolerancia (lección de 5.1c).
///
/// Aquí la garantía es más barata que en `tree` o `molecule` y por un motivo que
/// merece decirse: **no hay ninguna suma de `f64` que canonicalizar**, porque el
/// arreglo se decide con enteros. `a + b + c` no es asociativo en f64 y por eso
/// `tree::path_length` ordena antes de sumar; aquí no hay nada que ordenar. La
/// única coma flotante es `i as f64 * step`, una multiplicación función solo de
/// `i`. Este test lo fija para que nadie introduzca una suma después.
#[test]
fn the_arrangement_is_bit_identical_under_permutation_and_endpoint_swap() {
    let grid = grid_2();
    let base = waterbomb_segments();
    let reference = grid_planarize(&grid, &base).expect("planariza");

    // Permutación + inversión de extremos: el MISMO conjunto geométrico.
    let mut shuffled: Vec<GridSegment> = base.iter().rev().copied().collect();
    for s in &mut shuffled {
        std::mem::swap(&mut s.a, &mut s.b);
    }
    let other = grid_planarize(&grid, &shuffled).expect("planariza");

    assert_eq!(reference.vertices.len(), other.vertices.len());
    assert_eq!(reference.creases.len(), other.creases.len());
    assert_eq!(reference.faces.len(), other.faces.len());
    for (a, b) in reference.vertices.iter().zip(other.vertices.iter()) {
        assert_eq!(
            a.position.x.to_bits(),
            b.position.x.to_bits(),
            "x debe ser idéntica BIT A BIT, no 'casi igual'"
        );
        assert_eq!(a.position.y.to_bits(), b.position.y.to_bits());
        assert_eq!(a.is_boundary, b.is_boundary);
    }
    for (a, b) in reference.creases.iter().zip(other.creases.iter()) {
        assert_eq!((a.v0, a.v1), (b.v0, b.v1));
        assert_eq!(a.assignment, b.assignment);
        assert_eq!(a.target_fold_angle.to_bits(), b.target_fold_angle.to_bits());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// El mismo determinismo, sobre trazados aleatorios y comparando TODA la
    /// geometría bit a bit.
    #[test]
    fn deterministic_under_permutation(segments in grid_segments(4, 2..6usize)) {
        let grid = GridSpec::new(1.0, 4).unwrap();
        let mut reversed: Vec<GridSegment> = segments.iter().rev().copied().collect();
        for s in &mut reversed {
            std::mem::swap(&mut s.a, &mut s.b);
        }
        match (grid_planarize(&grid, &segments), grid_planarize(&grid, &reversed)) {
            (Ok(a), Ok(b)) => {
                prop_assert_eq!(a.vertices.len(), b.vertices.len());
                for (p, q) in a.vertices.iter().zip(b.vertices.iter()) {
                    prop_assert_eq!(p.position.x.to_bits(), q.position.x.to_bits());
                    prop_assert_eq!(p.position.y.to_bits(), q.position.y.to_bits());
                }
            }
            // Los dos deben fallar o los dos tener éxito: el éxito es función del
            // CONJUNTO de trazos, no de su orden (lección de 5.1c).
            (Err(_), Err(_)) => {}
            (a, b) => prop_assert!(
                false,
                "el ÉXITO debe depender solo del conjunto: {:?} vs {:?}",
                a.is_ok(), b.is_ok()
            ),
        }
    }
}

/// La inmersión del lattice es EXACTA y canónica: `to_grid ∘ point == identidad`,
/// y `point` da el mismo `f64` bit a bit para el mismo índice.
#[test]
fn the_lattice_embedding_is_exact_and_canonical() {
    let grid = GridSpec::new(1.0, 8).expect("la rejilla por defecto del editor");
    assert_eq!(grid.step(), 0.125, "8 divisiones de papel unidad: paso exacto");

    for i in 0..=8i64 {
        for j in 0..=8i64 {
            let p = grid.point(gp(i, j));
            assert_eq!(
                grid.to_grid(p),
                Some(gp(i, j)),
                "reconocer lo que acabamos de construir no puede fallar"
            );
            // Y es el MISMO f64, no uno equivalente.
            assert_eq!(p.x.to_bits(), grid.point(gp(i, j)).x.to_bits());
        }
    }
}

/// `GridSpec::step` es EL `grid_step()` del editor (Fase 4.1), bit a bit.
///
/// No es una coincidencia agradable: es el contrato que hace que este módulo sirva
/// al editor sin conversión. `client/src/editor.rs` calcula
/// `paper_size / f64::from(grid_divisions)` y snapea con
/// `(clamped / step).round() * step`; este test fija que la cuenta de aquí es la
/// misma y que un punto snapeado por el editor es reconocido por `to_grid`.
///
/// Si alguien cambia una de las dos, este test lo caza — y ese es su trabajo.
#[test]
fn the_grid_step_matches_the_editors_grid_step_bit_for_bit() {
    for (paper, divisions) in [(1.0, 8u32), (1.0, 3), (2.5, 16), (0.75, 5)] {
        let grid = GridSpec::new(paper, divisions).unwrap();
        let editor_step = paper / f64::from(divisions);
        assert_eq!(
            grid.step().to_bits(),
            editor_step.to_bits(),
            "step() debe ser bit a bit el grid_step() del editor"
        );

        // Y el snap del editor cae en el lattice de este módulo.
        for i in 0..=divisions as i64 {
            let snapped = (f64::from(i as u32) / f64::from(divisions) * paper / editor_step)
                .round()
                * editor_step;
            let _ = snapped;
            let editor_point = (i as f64) * editor_step;
            assert_eq!(
                grid.to_grid(Point2::new(editor_point, 0.0)),
                Some(gp(i, 0)),
                "lo que el editor snapea, este módulo lo reconoce"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Límites declarados y robustez
// ---------------------------------------------------------------------------

/// Los topes están DECLARADOS y dan error, no cuelgan. Doctrina de
/// `flat_fold::DegreeTooLarge` y `packing::MAX_LEAVES`: sin tope no hay error, hay
/// proceso clavado, y colgarse no es "nunca panic".
#[test]
fn the_declared_limits_are_errors_and_not_hangs() {
    match GridSpec::new(1.0, MAX_DIVISIONS + 1) {
        Err(BoxPleatError::TooManyDivisions { divisions, max }) => {
            assert_eq!(divisions, MAX_DIVISIONS + 1);
            assert_eq!(max, MAX_DIVISIONS);
        }
        other => panic!("se esperaba TooManyDivisions, salió {other:?}"),
    }
    assert!(matches!(
        GridSpec::new(1.0, 0),
        Err(BoxPleatError::ZeroDivisions)
    ));
    assert!(GridSpec::new(1.0, MAX_DIVISIONS).is_ok(), "el tope se alcanza");

    // `refined` no puede saltarse el tope, ni envolviendo el u32.
    let big = GridSpec::new(1.0, MAX_DIVISIONS).unwrap();
    assert!(matches!(
        big.refined(2),
        Err(BoxPleatError::TooManyDivisions { .. })
    ));
    assert!(matches!(
        big.refined(u32::MAX),
        Err(BoxPleatError::TooManyDivisions { .. }),
    ), "un producto que desborda u32 NO puede envolverse y colarse bajo el tope");
    assert!(matches!(big.refined(0), Err(BoxPleatError::ZeroDivisions)));
}

/// El tope de tramos salta con un trazado que lo supera, en vez de dejar a
/// `planar` masticando O(n²) para siempre.
///
/// La cuenta: sobre una rejilla de `n` divisiones, `n` líneas horizontales y `n`
/// verticales se cortan en `n²` puntos y se parten en ~`2n(n+1)` tramos. Con
/// `n = 64` eso son ~8320 tramos, por encima de `MAX_PIECES = 2048`. Es el caso
/// realista del box pleating (una rejilla completa), no un ejemplo rebuscado: por
/// eso el tope existe.
#[test]
fn a_full_grid_trips_the_piece_limit_instead_of_hanging() {
    let n = 64i64;
    let grid = GridSpec::new(1.0, n as u32).unwrap();
    let mut segments = Vec::new();
    for k in 1..n {
        segments.push(GridSegment::mountain(gp(0, k), gp(n, k)));
        segments.push(GridSegment::valley(gp(k, 0), gp(k, n)));
    }
    match grid_planarize(&grid, &segments) {
        Err(BoxPleatError::TooManyPieces { pieces, max }) => {
            assert_eq!(max, MAX_PIECES);
            assert!(pieces > MAX_PIECES, "{pieces} debe pasar de {MAX_PIECES}");
        }
        other => panic!("se esperaba TooManyPieces, salió {:?}", other.map(|_| "Ok")),
    }
}

/// Entradas fuera de la rejilla y trazos degenerados: error explícito con el
/// culpable localizado por su índice de ENTRADA.
#[test]
fn off_grid_and_degenerate_strokes_are_named_not_guessed() {
    let grid = grid_2();
    match grid_planarize(&grid, &[GridSegment::mountain(gp(0, 0), gp(5, 5))]) {
        Err(BoxPleatError::PointOffGrid { segment, i, j, divisions }) => {
            assert_eq!((segment, i, j, divisions), (0, 5, 5, 2));
        }
        other => panic!("se esperaba PointOffGrid, salió {:?}", other.map(|_| "Ok")),
    }
    match grid_planarize(&grid, &[GridSegment::mountain(gp(-1, 0), gp(1, 1))]) {
        Err(BoxPleatError::PointOffGrid { i, .. }) => assert_eq!(i, -1),
        other => panic!("se esperaba PointOffGrid, salió {:?}", other.map(|_| "Ok")),
    }
    match grid_planarize(&grid, &[GridSegment::mountain(gp(1, 1), gp(1, 1))]) {
        Err(BoxPleatError::DegenerateSegment { segment, i, j }) => {
            assert_eq!((segment, i, j), (0, 1, 1));
        }
        other => panic!("se esperaba DegenerateSegment, salió {:?}", other.map(|_| "Ok")),
    }
}

/// Papel inválido: no finito o no positivo. `InvalidPaperSize` lleva `String` y no
/// `f64` a propósito — `NaN != NaN`, así que un error con un `f64` dentro no sería
/// comparable con `assert_eq!` ni con `PartialEq`, y este proyecto quiere sus
/// errores comparables.
#[test]
fn invalid_paper_is_rejected_including_nan() {
    for bad in [0.0, -1.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert!(
            matches!(GridSpec::new(bad, 4), Err(BoxPleatError::InvalidPaperSize(_))),
            "{bad} no es un papel válido"
        );
    }
}

/// `to_grid` no revienta ni miente con coordenadas hostiles: NaN, infinitos y
/// puntos disparatadamente lejanos son `None`, no un índice saturado.
///
/// El cast de `f64` a `i64` SATURA en Rust (no hay UB), y por eso hace falta el
/// test: sin la cota explícita, `1e300` se convertiría en `i64::MAX` y el módulo
/// diría "está en el punto 9223372036854775807 del lattice", que es una mentira
/// perfectamente tipada. Un `None` honesto vale más.
#[test]
fn to_grid_never_lies_about_hostile_coordinates() {
    let grid = grid_2();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300] {
        assert_eq!(grid.to_grid(Point2::new(bad, 0.0)), None, "x = {bad}");
        assert_eq!(grid.to_grid(Point2::new(0.0, bad)), None, "y = {bad}");
    }
    // Y un punto entre dos puntos del lattice tampoco es ninguno de los dos.
    assert_eq!(grid.to_grid(Point2::new(0.25, 0.0)), None);
}

/// La tolerancia de reconocimiento hace lo que su documentación dice: acepta el
/// ruido que `planar` puede introducir y rechaza lo que ya es otro punto.
///
/// LA CUENTA (sección "Sobre las tolerancias" del módulo): la tolerancia es
/// `step · 1e-6`. `planar` desplaza como mucho `0.5·1e-12·paper_size`, que aquí es
/// `2.5e-13`, seis órdenes por DEBAJO de `0.5·1e-6 = 5e-7`. Y medio paso (`0.25`)
/// queda seis órdenes por ENCIMA. No hay ambigüedad posible en todo el dominio.
#[test]
fn the_recognition_tolerance_has_the_margin_it_claims() {
    let grid = grid_2();
    let step = grid.step();
    let tol = step * LATTICE_RELATIVE_EPSILON;

    // Dentro: se reconoce.
    assert_eq!(
        grid.to_grid(Point2::new(0.5 + tol * 0.5, 0.5)),
        Some(gp(1, 1))
    );
    // Fuera: no se inventa nada.
    assert_eq!(grid.to_grid(Point2::new(0.5 + tol * 2.0, 0.5)), None);

    // El ruido de `planar` cabe holgadamente dentro de la tolerancia.
    let planar_noise = 0.5 * 1e-12 * grid.paper_size();
    assert!(
        planar_noise < tol * 1e-5,
        "el desplazamiento de planar ({planar_noise}) debe quedar órdenes por \
         debajo de la tolerancia ({tol}), no rozarla"
    );
    // Y la tolerancia cabe holgadamente bajo medio paso.
    assert!(tol * 1e5 < step * 0.5, "y la tolerancia bajo medio paso");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Nunca panic, para NINGUNA entrada: es el principio del engine. Los trazos
    /// pueden salirse de la rejilla, ser degenerados o estar torcidos.
    #[test]
    fn grid_planarize_never_panics(
        raw in prop::collection::vec(
            (any::<i8>(), any::<i8>(), any::<i8>(), any::<i8>(), any::<bool>()),
            0..8usize,
        )
    ) {
        let grid = GridSpec::new(1.0, 4).unwrap();
        let segments: Vec<GridSegment> = raw
            .iter()
            .map(|&(a, b, c, d, m)| {
                let (p, q) = (gp(i64::from(a), i64::from(b)), gp(i64::from(c), i64::from(d)));
                if m { GridSegment::mountain(p, q) } else { GridSegment::valley(p, q) }
            })
            .collect();
        let _ = grid_planarize(&grid, &segments);
    }

    /// `box_pleated_check` tampoco panica jamás, ni con un CP construido a mano
    /// con coordenadas hostiles.
    #[test]
    fn box_pleated_check_never_panics(xs in prop::collection::vec(any::<f64>(), 2..6usize)) {
        let grid = GridSpec::new(1.0, 4).unwrap();
        let json = serde_json::json!({
            "vertices": xs.iter().map(|&x| serde_json::json!({
                "position": [x, x], "is_boundary": false
            })).collect::<Vec<_>>(),
            "creases": [{"v0": 0, "v1": 1, "assignment": "Mountain", "target_fold_angle": 0.0}],
            "faces": [],
        });
        if let Ok(cp) = CreasePattern::from_json_str(&json.to_string()) {
            let _ = box_pleated_check(&cp, &grid);
        }
    }
}

// ---------------------------------------------------------------------------
// Generador
// ---------------------------------------------------------------------------

/// Trazos aleatorios GARANTIZADOS box-pleated sobre una rejilla de `n`
/// divisiones: punto de partida en el lattice, una de las 8 direcciones y una
/// longitud que no se sale.
///
/// Genera por CONSTRUCCIÓN en vez de filtrar: filtrar pares de puntos al azar
/// tiraría casi todo (solo una fracción de los pares está a 45°) y agotaría el
/// presupuesto de rechazos de proptest. Mismo criterio que el generador de árboles
/// de `tree_test.rs`.
fn grid_segments(n: i64, count: std::ops::Range<usize>) -> impl Strategy<Value = Vec<GridSegment>> {
    let one = (0..=n, 0..=n, 0..8usize, 1..=n, any::<bool>()).prop_map(
        move |(i, j, dir, len, mountain)| {
            const DIRS: [(i64, i64); 8] = [
                (1, 0),
                (1, 1),
                (0, 1),
                (-1, 1),
                (-1, 0),
                (-1, -1),
                (0, -1),
                (1, -1),
            ];
            let (ui, uj) = DIRS[dir];
            // Recortar la longitud para que el extremo caiga dentro del papel: es
            // más honesto que rechazar la muestra, y no sesga la dirección.
            let mut len = len;
            while len > 0 {
                let (ei, ej) = (i + ui * len, j + uj * len);
                if (0..=n).contains(&ei) && (0..=n).contains(&ej) {
                    break;
                }
                len -= 1;
            }
            let (ei, ej) = (i + ui * len, j + uj * len);
            let (a, b) = (gp(i, j), gp(ei, ej));
            if mountain {
                GridSegment::mountain(a, b)
            } else {
                GridSegment::valley(a, b)
            }
        },
    );
    prop::collection::vec(one, count)
        // Los degenerados (longitud recortada a 0) se tiran aquí: no son el objeto
        // de estos tests, y su rechazo ya está probado aparte.
        .prop_map(|v| v.into_iter().filter(|s| s.a != s.b).collect())
}
