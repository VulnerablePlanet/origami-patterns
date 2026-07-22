//! Tests del puente editor → `CreasePattern` (Fase 4.0): planarización,
//! borde del papel, extracción de caras, determinismo y errores estructurados.
//!
//! La definición de HECHO del proyecto son estos tests, en especial el
//! roundtrip del Miura 3x3: reconstruir el fixture completo alimentando a
//! `planar` SOLO sus segmentos interiores demuestra que el pipeline produce
//! exactamente la estructura que el resto del engine ya sabe validar.

use engine::cp::{CreaseAssignment, CreasePattern};
use engine::planar::{planarize, planarize_with_border, PlanarError, Segment};
use engine::validate::{validate_crease_pattern, ValidationConfig};
use proptest::prelude::*;
use std::collections::BTreeSet;

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

// ---------------------------------------------------------------------------
// Utilidades de comparación estructural
// ---------------------------------------------------------------------------

/// Rango total sobre `CreaseAssignment` (no deriva `Ord`) para poder meter
/// creases en conjuntos ordenados.
fn rank(a: CreaseAssignment) -> u8 {
    match a {
        CreaseAssignment::Mountain => 0,
        CreaseAssignment::Valley => 1,
        CreaseAssignment::Border => 2,
        CreaseAssignment::Flat => 3,
        CreaseAssignment::Cut => 4,
    }
}

/// Creases como conjunto de (v_menor, v_mayor, asignación): la comparación
/// estructural no depende del orden de emisión ni de la orientación v0/v1.
fn crease_set(cp: &CreasePattern) -> BTreeSet<(usize, usize, u8)> {
    cp.creases
        .iter()
        .map(|c| {
            let (a, b) = if c.v0 <= c.v1 { (c.v0, c.v1) } else { (c.v1, c.v0) };
            (a, b, rank(c.assignment))
        })
        .collect()
}

/// Rotación canónica de un ciclo de cara (empieza en el menor índice,
/// conserva la orientación CCW).
fn canon(mut cycle: Vec<usize>) -> Vec<usize> {
    if let Some(k) = cycle
        .iter()
        .enumerate()
        .min_by_key(|&(_, &v)| v)
        .map(|(i, _)| i)
    {
        cycle.rotate_left(k);
    }
    cycle
}

fn face_set(cp: &CreasePattern) -> BTreeSet<Vec<usize>> {
    cp.faces.iter().map(|f| canon(f.vertices.clone())).collect()
}

/// Índice del vértice de `cp` en (x, y) con tolerancia holgada (la rejilla de
/// cuantización perturba las posiciones en ~1e-12 relativo).
fn vertex_at(cp: &CreasePattern, x: f64, y: f64) -> usize {
    cp.vertices
        .iter()
        .position(|v| (v.position.x - x).abs() < 1e-6 && (v.position.y - y).abs() < 1e-6)
        .unwrap_or_else(|| panic!("no hay vértice en ({x}, {y})"))
}

/// Doble del área con signo de una cara (positivo ⇒ CCW, la convención del formato).
fn face_area2(cp: &CreasePattern, face: &[usize]) -> f64 {
    let n = face.len();
    let mut s = 0.0;
    for i in 0..n {
        let a = &cp.vertices[face[i]].position;
        let b = &cp.vertices[face[(i + 1) % n]].position;
        s += a.x * b.y - b.x * a.y;
    }
    s
}

/// Característica de Euler contando la cara exterior: V − E + (F + 1).
fn euler(cp: &CreasePattern) -> i64 {
    cp.vertices.len() as i64 - cp.creases.len() as i64 + cp.faces.len() as i64 + 1
}

fn count_assignment(cp: &CreasePattern, a: CreaseAssignment) -> usize {
    cp.creases.iter().filter(|c| c.assignment == a).count()
}

// ---------------------------------------------------------------------------
// Casos elementales
// ---------------------------------------------------------------------------

/// Papel vacío: el contorno solo, una única cara (el papel entero), CCW.
#[test]
fn empty_paper_is_single_face() {
    let cp = planarize(1.0, &[]).expect("papel vacío debe planarizar");
    assert_eq!(cp.vertices.len(), 4);
    assert!(cp.vertices.iter().all(|v| v.is_boundary));
    assert_eq!(cp.creases.len(), 4);
    assert!(cp.creases.iter().all(|c| c.assignment == CreaseAssignment::Border));
    assert!(cp.creases.iter().all(|c| c.target_fold_angle == 0.0));
    assert_eq!(cp.faces.len(), 1);
    assert_eq!(cp.faces[0].vertices.len(), 4);
    let a2 = face_area2(&cp, &cp.faces[0].vertices);
    assert!(a2 > 0.0, "la cara debe ser CCW");
    assert!((a2 - 2.0).abs() < 1e-9, "área del papel = 1 (2·área = {a2})");
    assert_eq!(euler(&cp), 2);
}

/// Una diagonal de esquina a esquina parte el papel en 2 caras triangulares.
#[test]
fn single_diagonal_yields_two_faces() {
    let cp = planarize(1.0, &[Segment::mountain((0.0, 0.0), (1.0, 1.0))])
        .expect("diagonal debe planarizar");
    assert_eq!(cp.vertices.len(), 4);
    assert_eq!(cp.creases.len(), 5);
    assert_eq!(count_assignment(&cp, CreaseAssignment::Mountain), 1);
    assert_eq!(count_assignment(&cp, CreaseAssignment::Border), 4);
    assert_eq!(cp.faces.len(), 2);
    assert!(cp.faces.iter().all(|f| f.vertices.len() == 3));
    // Convención de signo: montaña negativa.
    let m = cp
        .creases
        .iter()
        .find(|c| c.assignment == CreaseAssignment::Mountain)
        .expect("debe existir la crease montaña");
    assert!(m.target_fold_angle < 0.0);
    assert_eq!(euler(&cp), 2);
}

/// Cruz completa (dos segmentos borde a borde que se cruzan en el centro):
/// 4 caras y UN vértice interior nuevo en la intersección.
#[test]
fn full_cross_yields_four_faces_and_interior_vertex() {
    let cp = planarize(
        1.0,
        &[
            Segment::mountain((0.5, 0.0), (0.5, 1.0)),
            Segment::valley((0.0, 0.5), (1.0, 0.5)),
        ],
    )
    .expect("cruz debe planarizar");
    assert_eq!(cp.vertices.len(), 9);
    let center = vertex_at(&cp, 0.5, 0.5);
    assert!(!cp.vertices[center].is_boundary, "el cruce es un vértice INTERIOR");
    assert_eq!(
        cp.vertices.iter().filter(|v| v.is_boundary).count(),
        8,
        "el resto de vértices está sobre el borde"
    );
    assert_eq!(cp.creases.len(), 12);
    assert_eq!(count_assignment(&cp, CreaseAssignment::Border), 8);
    assert_eq!(count_assignment(&cp, CreaseAssignment::Mountain), 2);
    assert_eq!(count_assignment(&cp, CreaseAssignment::Valley), 2);
    assert_eq!(cp.faces.len(), 4);
    assert!(cp.faces.iter().all(|f| f.vertices.len() == 4));
    assert_eq!(euler(&cp), 2);
}

/// T-junction: el extremo de un segmento cae en el INTERIOR de otro y debe
/// crear un vértice que parte al segmento atravesado.
#[test]
fn t_junction_splits_crossed_segment() {
    let cp = planarize(
        1.0,
        &[
            Segment::valley((0.0, 0.5), (1.0, 0.5)),
            Segment::mountain((0.5, 0.5), (0.5, 1.0)),
        ],
    )
    .expect("T-junction debe planarizar");
    assert_eq!(cp.vertices.len(), 8);
    let center = vertex_at(&cp, 0.5, 0.5);
    assert!(!cp.vertices[center].is_boundary);
    // La horizontal quedó partida en 2 tramos por el pie de la T.
    assert_eq!(count_assignment(&cp, CreaseAssignment::Valley), 2);
    assert_eq!(count_assignment(&cp, CreaseAssignment::Mountain), 1);
    assert_eq!(count_assignment(&cp, CreaseAssignment::Border), 7);
    assert_eq!(cp.faces.len(), 3);
    assert_eq!(euler(&cp), 2);
}

/// Un segmento que toca el borde en dos puntos no-esquina subdivide el contorno.
#[test]
fn segment_touching_border_subdivides_it() {
    let cp = planarize(1.0, &[Segment::mountain((0.5, 0.0), (0.5, 1.0))])
        .expect("segmento vertical debe planarizar");
    assert_eq!(cp.vertices.len(), 6);
    assert!(cp.vertices.iter().all(|v| v.is_boundary));
    // Contorno: lados superior e inferior partidos en dos → 6 creases Border.
    assert_eq!(count_assignment(&cp, CreaseAssignment::Border), 6);
    assert_eq!(count_assignment(&cp, CreaseAssignment::Mountain), 1);
    assert_eq!(cp.faces.len(), 2);
    assert_eq!(euler(&cp), 2);
}

/// Colineales solapados con la MISMA asignación: se fusionan en tramos únicos
/// partidos por los extremos de ambos (semántica documentada del módulo).
#[test]
fn collinear_overlap_same_assignment_merges() {
    let cp = planarize(
        1.0,
        &[
            Segment::mountain((0.0, 0.5), (0.6, 0.5)),
            Segment::mountain((0.4, 0.5), (1.0, 0.5)),
        ],
    )
    .expect("colineales de la misma asignación deben fusionarse");
    assert_eq!(cp.vertices.len(), 8);
    // 3 tramos montaña: [0, 0.4], [0.4, 0.6] (compartido, deduplicado), [0.6, 1].
    assert_eq!(count_assignment(&cp, CreaseAssignment::Mountain), 3);
    assert_eq!(count_assignment(&cp, CreaseAssignment::Border), 6);
    assert_eq!(cp.faces.len(), 2);
    assert_eq!(euler(&cp), 2);
}

/// Extremos casi iguales (ruido numérico, muy por debajo de la rejilla)
/// colapsan al MISMO vértice: la cruz dibujada en cuatro trazos con jitter se
/// comporta igual que la cruz exacta.
#[test]
fn near_equal_endpoints_weld_to_one_vertex() {
    let j = 1e-13;
    let cp = planarize(
        1.0,
        &[
            Segment::mountain((0.0, 0.5), (0.5 + j, 0.5 - j)),
            Segment::mountain((0.5, 0.5), (1.0, 0.5)),
            Segment::valley((0.5, 0.5 + j), (0.5, 1.0)),
            Segment::valley((0.5 - j, 0.0), (0.5, 0.5)),
        ],
    )
    .expect("los extremos con ruido numérico deben soldarse");
    assert_eq!(cp.vertices.len(), 9, "un único vértice central, no cuatro");
    assert_eq!(cp.faces.len(), 4);
    assert_eq!(euler(&cp), 2);
}

// ---------------------------------------------------------------------------
// Errores estructurados (nunca panic)
// ---------------------------------------------------------------------------

#[test]
fn invalid_paper_size_is_rejected() {
    assert!(matches!(planarize(0.0, &[]), Err(PlanarError::InvalidPaperSize(_))));
    assert!(matches!(planarize(-1.0, &[]), Err(PlanarError::InvalidPaperSize(_))));
    assert!(matches!(planarize(f64::NAN, &[]), Err(PlanarError::InvalidPaperSize(_))));
    assert!(matches!(
        planarize(f64::INFINITY, &[]),
        Err(PlanarError::InvalidPaperSize(_))
    ));
}

#[test]
fn out_of_paper_segment_is_rejected() {
    let r = planarize(1.0, &[Segment::mountain((0.5, 0.5), (1.5, 0.5))]);
    assert!(matches!(r, Err(PlanarError::OutOfPaper { segment: 0 })));
}

#[test]
fn degenerate_segment_is_rejected() {
    let r = planarize(1.0, &[Segment::valley((0.3, 0.3), (0.3, 0.3))]);
    assert!(matches!(r, Err(PlanarError::DegenerateSegment { segment: 0 })));
}

#[test]
fn non_finite_coordinates_are_rejected() {
    let r = planarize(1.0, &[Segment::mountain((f64::NAN, 0.2), (0.8, 0.8))]);
    assert!(matches!(r, Err(PlanarError::NonFiniteCoordinate { segment: 0 })));
}

/// Montaña dibujada sobre valle en el mismo tramo: conflicto explícito, no
/// hay regla de prioridad tácita.
#[test]
fn conflicting_overlap_is_rejected() {
    let r = planarize(
        1.0,
        &[
            Segment::mountain((0.0, 0.5), (1.0, 0.5)),
            Segment::valley((0.4, 0.5), (0.8, 0.5)),
        ],
    );
    assert!(matches!(r, Err(PlanarError::ConflictingOverlap { .. })));
}

/// Un trazo montaña/valle ENCIMA del borde del papel también es un conflicto
/// de asignaciones (contra las creases Border del contorno).
#[test]
fn segment_on_border_is_rejected() {
    let r = planarize(1.0, &[Segment::mountain((0.2, 0.0), (0.8, 0.0))]);
    assert!(matches!(r, Err(PlanarError::ConflictingOverlap { .. })));
}

/// Un pliegue con un extremo suelto no delimita caras: error explicable.
#[test]
fn dangling_crease_is_rejected() {
    let r = planarize(1.0, &[Segment::mountain((0.2, 0.2), (0.8, 0.8))]);
    assert!(matches!(r, Err(PlanarError::DanglingCrease { .. })));
    let r = planarize(1.0, &[Segment::valley((0.0, 0.0), (0.5, 0.5))]);
    assert!(matches!(r, Err(PlanarError::DanglingCrease { .. })));
}

/// Una isla de pliegues cerrada que no toca el borde crearía una cara con
/// agujero: el formato no la representa y se rechaza.
#[test]
fn floating_island_is_rejected() {
    let r = planarize(
        1.0,
        &[
            Segment::mountain((0.5, 0.3), (0.7, 0.5)),
            Segment::mountain((0.7, 0.5), (0.5, 0.7)),
            Segment::mountain((0.5, 0.7), (0.3, 0.5)),
            Segment::mountain((0.3, 0.5), (0.5, 0.3)),
        ],
    );
    assert!(matches!(r, Err(PlanarError::Disconnected)));
}

/// Con borde CÓNCAVO, un segmento con ambos extremos dentro puede cruzar por
/// fuera del papel: se detecta tramo a tramo tras la planarización.
#[test]
fn concave_border_rejects_segment_crossing_outside() {
    // Hexágono del Miura 3x3: cóncavo en (0.3, 1).
    let border = [
        (0.0, 0.0),
        (2.0, 0.0),
        (2.3, 1.0),
        (2.0, 2.0),
        (0.0, 2.0),
        (0.3, 1.0),
    ];
    // Vertical x = 0.2: extremos dentro, pero pasa por (0.2, 1.0), que queda
    // FUERA (la muesca del borde llega hasta x = 0.3 en y = 1).
    let r = planarize_with_border(&border, &[Segment::mountain((0.2, 0.4), (0.2, 1.6))]);
    assert!(matches!(r, Err(PlanarError::OutOfPaper { segment: 0 })));
}

// ---------------------------------------------------------------------------
// Roundtrip Miura 3x3 (el test más importante de la fase)
// ---------------------------------------------------------------------------

/// Reconstruye el fixture Miura 3x3 completo alimentando a `planar` SOLO sus
/// 4 segmentos interiores (con sus asignaciones M/V) y el contorno REAL del
/// papel (hexágono: las columnas del Miura se cizallan alternadamente). El
/// resultado debe ser estructuralmente equivalente al fixture — mismos
/// vértices (con tolerancia), mismas creases con misma asignación, mismas
/// caras — y pasar el pipeline COMPLETO de validación física.
#[test]
fn miura_roundtrip_from_interior_segments() {
    let fixture = CreasePattern::from_json_str(MIURA_3X3).expect("fixture válido");
    let border = [
        (0.0, 0.0),
        (2.0, 0.0),
        (2.3, 1.0),
        (2.0, 2.0),
        (0.0, 2.0),
        (0.3, 1.0),
    ];
    let segments = [
        Segment::valley((0.3, 1.0), (1.3, 1.0)),
        Segment::mountain((1.3, 1.0), (2.3, 1.0)),
        Segment::mountain((1.0, 0.0), (1.3, 1.0)),
        Segment::mountain((1.3, 1.0), (1.0, 2.0)),
    ];
    let cp = planarize_with_border(&border, &segments).expect("el Miura debe planarizar");

    // (a) Mismos vértices con tolerancia, con los mismos flags de borde.
    //     Nótese que (1.0, 0.0) y (1.0, 2.0) NO son esquinas del contorno de
    //     entrada: deben emerger de la subdivisión del borde por los extremos
    //     de los segmentos zigzag.
    assert_eq!(cp.vertices.len(), fixture.vertices.len());
    let map: Vec<usize> = fixture
        .vertices
        .iter()
        .map(|fv| vertex_at(&cp, fv.position.x, fv.position.y))
        .collect();
    let distinct: BTreeSet<usize> = map.iter().copied().collect();
    assert_eq!(distinct.len(), fixture.vertices.len(), "el mapeo debe ser biyectivo");
    for (fv, &pid) in fixture.vertices.iter().zip(&map) {
        assert_eq!(
            fv.is_boundary, cp.vertices[pid].is_boundary,
            "flag de borde distinto en el vértice del fixture en ({}, {})",
            fv.position.x, fv.position.y
        );
    }

    // (b) Mismas creases con la misma asignación (comparación como conjuntos,
    //     independiente del orden y la orientación v0/v1).
    let expected: BTreeSet<(usize, usize, u8)> = fixture
        .creases
        .iter()
        .map(|c| {
            let (a, b) = (map[c.v0], map[c.v1]);
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            (a, b, rank(c.assignment))
        })
        .collect();
    assert_eq!(expected, crease_set(&cp));

    // Convención de signo de los objetivos coherente con la asignación.
    for c in &cp.creases {
        match c.assignment {
            CreaseAssignment::Mountain => assert!(c.target_fold_angle < 0.0),
            CreaseAssignment::Valley => assert!(c.target_fold_angle > 0.0),
            _ => assert_eq!(c.target_fold_angle, 0.0),
        }
    }

    // (c) Mismas caras (ciclos CCW comparados en forma canónica).
    let expected_faces: BTreeSet<Vec<usize>> = fixture
        .faces
        .iter()
        .map(|f| canon(f.vertices.iter().map(|&v| map[v]).collect()))
        .collect();
    assert_eq!(expected_faces, face_set(&cp));

    // (d) Y el resultado pasa el pipeline COMPLETO de validación física
    //     (Kawasaki → Maekawa → barra-bisagra → colisiones).
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    assert!(
        report.is_valid,
        "el Miura reconstruido debe validar: {report:?}"
    );
}

// ---------------------------------------------------------------------------
// Determinismo
// ---------------------------------------------------------------------------

/// La misma entrada permutada y con extremos intercambiados produce un
/// `CreasePattern` BYTE a byte idéntico (comparado por su JSON canónico).
#[test]
fn permuted_input_yields_identical_output() {
    let a = [
        Segment::mountain((0.5, 0.0), (0.5, 1.0)),
        Segment::valley((0.0, 0.5), (1.0, 0.5)),
        Segment::mountain((0.0, 0.0), (0.5, 0.5)),
    ];
    let b = [
        Segment::mountain((0.5, 0.5), (0.0, 0.0)),
        Segment::mountain((0.5, 1.0), (0.5, 0.0)),
        Segment::valley((1.0, 0.5), (0.0, 0.5)),
    ];
    let cp_a = planarize(1.0, &a).expect("entrada válida");
    let cp_b = planarize(1.0, &b).expect("entrada válida");
    let json_a = serde_json::to_string(&cp_a).expect("serializable");
    let json_b = serde_json::to_string(&cp_b).expect("serializable");
    assert_eq!(json_a, json_b);
}

// ---------------------------------------------------------------------------
// Propiedades (proptest)
// ---------------------------------------------------------------------------

fn arb_assignment() -> impl Strategy<Value = engine::planar::SegmentAssignment> {
    prop_oneof![
        Just(engine::planar::SegmentAssignment::Mountain),
        Just(engine::planar::SegmentAssignment::Valley),
    ]
}

/// Líneas que atraviesan el papel de lado a lado: producen arreglos que casi
/// siempre planarizan Ok (ejercitan el camino feliz de la propiedad).
fn arb_spanning_segment() -> impl Strategy<Value = Segment> {
    (0.05..0.95f64, 0.05..0.95f64, 0u8..3u8, arb_assignment()).prop_map(
        |(a, b, kind, assignment)| {
            let (p1, p2) = match kind {
                0 => ((a, 0.0), (a, 1.0)),
                1 => ((0.0, a), (1.0, a)),
                _ => ((a, 0.0), (b, 1.0)),
            };
            Segment { p1, p2, assignment }
        },
    )
}

/// Segmentos totalmente arbitrarios dentro del papel: ejercitan los caminos
/// de error (colgantes, islas…) sin salirse del dominio.
fn arb_free_segment() -> impl Strategy<Value = Segment> {
    ((0.0..1.0f64, 0.0..1.0f64), (0.0..1.0f64, 0.0..1.0f64), arb_assignment())
        .prop_map(|(p1, p2, assignment)| Segment { p1, p2, assignment })
}

proptest! {
    /// Propiedad de Euler: para CUALQUIER arreglo de segmentos, si `planar`
    /// devuelve Ok entonces V − E + F = 2 (contando la cara exterior), las
    /// caras son polígonos simples CCW y ninguna llamada hace panic (proptest
    /// convierte cualquier panic en fallo del test).
    #[test]
    fn euler_holds_and_never_panics(
        segs in prop::collection::vec(
            prop_oneof![3 => arb_spanning_segment(), 1 => arb_free_segment()],
            0..8,
        )
    ) {
        if let Ok(cp) = planarize(1.0, &segs) {
            prop_assert_eq!(euler(&cp), 2);
            for face in &cp.faces {
                prop_assert!(face.vertices.len() >= 3);
                prop_assert!(face_area2(&cp, &face.vertices) > 0.0, "cara no CCW");
                let unique: BTreeSet<usize> = face.vertices.iter().copied().collect();
                prop_assert_eq!(unique.len(), face.vertices.len(), "cara no simple");
            }
        }
    }

    /// Determinismo bajo permutación: reordenar los segmentos e invertir sus
    /// extremos no cambia NADA del resultado.
    #[test]
    fn deterministic_under_permutation(
        (original, shuffled) in prop::collection::vec(arb_spanning_segment(), 1..6)
            .prop_flat_map(|v| {
                let flipped: Vec<Segment> = v
                    .iter()
                    .map(|s| Segment { p1: s.p2, p2: s.p1, assignment: s.assignment })
                    .collect();
                (Just(v), Just(flipped).prop_shuffle())
            })
    ) {
        let ra = planarize(1.0, &original);
        let rb = planarize(1.0, &shuffled);
        prop_assert_eq!(ra.is_ok(), rb.is_ok());
        if let (Ok(ca), Ok(cb)) = (ra, rb) {
            let ja = serde_json::to_string(&ca).expect("serializable");
            let jb = serde_json::to_string(&cb).expect("serializable");
            prop_assert_eq!(ja, jb);
        }
    }
}
