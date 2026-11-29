//! Tests de `engine::flat_diagnosis` (cambio `estado-plano-con-capas`, lote F0-D).
//!
//! Los fixtures sintéticos viven aquí (el motor no depende de `editor-core`); el
//! contraste con el corpus generado y con el helper de holonomía de la línea base
//! está en `formats/tests/flat_baseline_test.rs`.

use engine::box_pleating::{accordion_strip, pleat_clause, pleat_crossover, pleat_split};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex, VertexId};
use engine::flat_diagnosis::{
    convexify, convexify_with_parents, diagnose_flat, flat_frame, DiagnoseConfig, FlatIssue,
    FlatVerdict, HolonomyKind, NotApplicableReason,
};
use engine::fold_state::reflected_fold_frame;
use engine::planar::{planarize, Segment, SegmentAssignment};
use nalgebra::Point2;

use CreaseAssignment::{Border, Flat, Mountain, Valley};

fn vertex(x: f64, y: f64, boundary: bool) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: boundary }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease { v0, v1, assignment, target_fold_angle: 0.0 }
}

fn cfg() -> DiagnoseConfig {
    DiagnoseConfig::default()
}

/// Libro de dos caras con la línea x=0.5 troceada por vértices intermedios en las
/// alturas `ys` (todos con la misma asignación). Vértices: 0..=3 esquinas, 4/5 pie y
/// cabeza de la línea, 6.. los intermedios. Con `ys` vacío es el libro simple.
fn book(ys: &[f64], line: CreaseAssignment) -> CreasePattern {
    let mut vertices = vec![
        vertex(0.0, 0.0, true),
        vertex(1.0, 0.0, true),
        vertex(1.0, 1.0, true),
        vertex(0.0, 1.0, true),
        vertex(0.5, 0.0, true),
        vertex(0.5, 1.0, true),
    ];
    for &y in ys {
        vertices.push(vertex(0.5, y, false));
    }
    let mut creases = vec![
        crease(0, 4, Border),
        crease(4, 1, Border),
        crease(1, 2, Border),
        crease(2, 5, Border),
        crease(5, 3, Border),
        crease(3, 0, Border),
    ];
    // Cadena 4 -> 6 -> 7 ... -> 5 (de abajo arriba).
    let mut chain = vec![4];
    chain.extend(6..6 + ys.len());
    chain.push(5);
    for w in chain.windows(2) {
        creases.push(crease(w[0], w[1], line));
    }
    let mut left = vec![0, 4];
    left.extend(6..6 + ys.len());
    left.extend([5, 3]);
    let mut right = vec![4, 1, 2, 5];
    right.extend((6..6 + ys.len()).rev());
    CreasePattern {
        vertices,
        creases,
        faces: vec![Face { vertices: left }, Face { vertices: right }],
    }
}

/// Cuadrado con UN vértice interior (índice 8) unido a los cuatro puntos medios de
/// los lados. Con el centro en (0.5, 0.5) los cuatro ángulos son rectos (plegable).
/// Las creases salen en el orden `order` (permuta el orden de lista, no el angular).
fn cross(
    center: (f64, f64),
    assignments: [CreaseAssignment; 4],
    order: [usize; 4],
) -> CreasePattern {
    let vertices = vec![
        vertex(0.0, 0.0, true),            // 0
        vertex(1.0, 0.0, true),            // 1
        vertex(1.0, 1.0, true),            // 2
        vertex(0.0, 1.0, true),            // 3
        vertex(0.5, 0.0, true),            // 4 abajo
        vertex(1.0, 0.5, true),            // 5 derecha
        vertex(0.5, 1.0, true),            // 6 arriba
        vertex(0.0, 0.5, true),            // 7 izquierda
        vertex(center.0, center.1, false), // 8
    ];
    let spokes = [4, 5, 6, 7];
    let mut creases = vec![
        crease(0, 4, Border),
        crease(4, 1, Border),
        crease(1, 5, Border),
        crease(5, 2, Border),
        crease(2, 6, Border),
        crease(6, 3, Border),
        crease(3, 7, Border),
        crease(7, 0, Border),
    ];
    for &k in &order {
        creases.push(crease(8, spokes[k], assignments[k]));
    }
    let faces = vec![
        Face { vertices: vec![0, 4, 8, 7] },
        Face { vertices: vec![4, 1, 5, 8] },
        Face { vertices: vec![8, 5, 2, 6] },
        Face { vertices: vec![7, 8, 6, 3] },
    ];
    CreasePattern { vertices, creases, faces }
}

const MMMV: [CreaseAssignment; 4] = [Mountain, Mountain, Valley, Mountain];
const NATURAL: [usize; 4] = [0, 1, 2, 3];

fn holonomy_vertices(issues: &[FlatIssue]) -> Vec<VertexId> {
    issues
        .iter()
        .filter_map(|i| match i {
            FlatIssue::VertexHolonomy { vertex, .. } => Some(*vertex),
            _ => None,
        })
        .collect()
}

/// Todo vértice nombrado en el informe, sea del tipo que sea.
fn reported_vertices(issues: &[FlatIssue]) -> Vec<VertexId> {
    let mut out = Vec::new();
    for i in issues {
        match i {
            FlatIssue::VertexHolonomy { vertex, .. }
            | FlatIssue::LocalFlatFold { vertex, .. }
            | FlatIssue::NotIsometric { vertex, .. } => out.push(*vertex),
            _ => {}
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

// ---------------------------------------------------------------------- D.1

/// D.1: la API compila y los CP triviales no hacen panic.
#[test]
fn cp_vacio_y_un_triangulo_no_hacen_panic() {
    let vacio = CreasePattern { vertices: vec![], creases: vec![], faces: vec![] };
    let d = diagnose_flat(&vacio, &cfg());
    assert!(d.frame.is_none(), "sin caras no hay frame");
    assert!(d.issues.contains(&FlatIssue::DisconnectedPaper { components: 0 }));
    let triangulo = CreasePattern {
        vertices: vec![vertex(0.0, 0.0, true), vertex(1.0, 0.0, true), vertex(0.0, 1.0, true)],
        creases: vec![crease(0, 1, Border), crease(1, 2, Border), crease(2, 0, Border)],
        faces: vec![Face { vertices: vec![0, 1, 2] }],
    };
    let d = diagnose_flat(&triangulo, &cfg());
    assert!(d.issues.is_empty(), "{:?}", d.issues);
    assert_eq!(d.verdict, FlatVerdict::Flat);
    assert!(d.frame.is_some());
}

/// Entradas rotas: índices fuera de rango, posiciones NaN, arista sin crease. Sin
/// panic y con un hallazgo tipado.
#[test]
fn las_entradas_rotas_dan_hallazgo_y_no_panic() {
    let mut cp = book(&[], Valley);
    cp.faces[0].vertices[1] = 99;
    let d = diagnose_flat(&cp, &cfg());
    assert!(d.issues.iter().any(|i| matches!(i, FlatIssue::MalformedCp(_))), "{:?}", d.issues);
    assert!(d.frame.is_none());

    let mut cp = book(&[], Valley);
    cp.vertices[4].position.x = f64::NAN;
    let d = diagnose_flat(&cp, &cfg());
    assert!(d.issues.iter().any(|i| matches!(i, FlatIssue::MalformedCp(_))), "{:?}", d.issues);

    let mut cp = book(&[], Valley);
    cp.creases.remove(0);
    let d = diagnose_flat(&cp, &cfg());
    assert!(d.issues.iter().any(|i| matches!(i, FlatIssue::MalformedCp(_))), "{:?}", d.issues);
}

// ---------------------------------------------------------------------- D.2

/// Una crease de 1e-9 (como la 113 del dragón de Lang) se reporta con id y longitud.
#[test]
fn una_crease_de_1e_9_es_degenerada_con_id_y_longitud() {
    let cp = book(&[0.5, 0.5 + 1e-9], Valley);
    // Cadena 4 -> 6 -> 7 -> 5: creases 6 (4-6), 7 (6-7), 8 (7-5).
    let d = diagnose_flat(&cp, &cfg());
    let degenerate: Vec<_> = d
        .issues
        .iter()
        .filter_map(|i| match i {
            FlatIssue::DegenerateCrease { crease, length } => Some((*crease, *length)),
            _ => None,
        })
        .collect();
    assert_eq!(degenerate.len(), 1, "{:?}", d.issues);
    assert_eq!(degenerate[0].0, 7);
    assert!((degenerate[0].1 - 1e-9).abs() < 1e-12, "{}", degenerate[0].1);
    assert!(d.frame.is_none(), "una crease degenerada impide el frame");
    assert_eq!(d.verdict, FlatVerdict::NotFlat);
}

#[test]
fn un_papel_en_dos_componentes_se_reporta() {
    let mut cp = book(&[], Valley);
    // Una segunda hoja suelta, lejos de la primera.
    let base = cp.vertices.len();
    cp.vertices.extend([vertex(3.0, 0.0, true), vertex(4.0, 0.0, true), vertex(3.0, 1.0, true)]);
    cp.creases.extend([
        crease(base, base + 1, Border),
        crease(base + 1, base + 2, Border),
        crease(base + 2, base, Border),
    ]);
    cp.faces.push(Face { vertices: vec![base, base + 1, base + 2] });
    let d = diagnose_flat(&cp, &cfg());
    assert!(d.issues.contains(&FlatIssue::DisconnectedPaper { components: 2 }), "{:?}", d.issues);
    assert!(d.frame.is_none());
}

// ---------------------------------------------------------------------- D.3

/// El frame coincide con `reflected_fold_frame` (misma pose: cara 0 quieta) y el
/// volteo de cada cara es la paridad de reflexiones del camino del árbol.
#[test]
fn el_frame_coincide_con_reflected_fold_frame_en_el_libro_y_los_gadgets() {
    let (acc, _) = accordion_strip(&[2, 1, 3], 2, 0.5).expect("construye");
    let (cross_cp, _) = pleat_crossover([2, 1, 3], [2, 1, 3], 0.5).expect("construye");
    let (split, _) = pleat_split(1, 0.5).expect("construye");
    let (clause, _) = pleat_clause(1, 1.0).expect("construye");
    let cases = [
        ("libro", book(&[], Valley)),
        ("libro con vertice recto", book(&[0.4], Mountain)),
        ("accordion", acc),
        ("crossover", cross_cp),
        ("split", split),
        ("clause", clause),
    ];
    for (name, cp) in cases {
        let d = diagnose_flat(&cp, &cfg());
        let frame = d.frame.as_ref().unwrap_or_else(|| panic!("{name}: sin frame: {:?}", d.issues));
        let oracle = reflected_fold_frame(&cp, d.frame_tolerance)
            .unwrap_or_else(|e| panic!("{name}: el oraculo no cierra: {e}"));
        assert_eq!(frame.positions.len(), oracle.positions.len());
        for (v, (a, b)) in frame.positions.iter().zip(&oracle.positions).enumerate() {
            let dist = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
            assert!(dist <= d.frame_tolerance.max(1e-9), "{name}: vertice {v} a {dist}");
        }
        // face_flipped = paridad: en el libro, la cara 1 va boca abajo.
        if name == "libro" {
            assert_eq!(frame.face_flipped, vec![false, true]);
        }
        assert_eq!(frame.face_flipped.len(), cp.faces.len());
        // Cara 0 con la pose de identidad.
        assert!(!frame.face_flipped[0]);
    }
}

/// `flat_frame` devuelve el frame cuando cierra y el informe cuando no.
#[test]
fn flat_frame_devuelve_el_frame_o_el_informe() {
    assert!(flat_frame(&book(&[], Valley), 1.94e-7).is_ok());
    let torcida = cross((0.55, 0.52), MMMV, NATURAL);
    let err = flat_frame(&torcida, 1.94e-7).expect_err("no cierra");
    assert!(err.frame.is_none());
    assert!(holonomy_vertices(&err.issues).contains(&8));
}

// ---------------------------------------------------------------------- D.4

#[test]
fn el_vertice_recto_a_90_grados_no_tiene_holonomia() {
    let d = diagnose_flat(&cross((0.5, 0.5), MMMV, NATURAL), &cfg());
    assert!(d.issues.is_empty(), "{:?}", d.issues);
    assert_eq!(d.verdict, FlatVerdict::Flat);
}

/// Perturbar el vértice interior (con vecinos todos de borde): el informe contiene
/// EXACTAMENTE ese vértice, como rotación con desplazamiento > tolerancia.
#[test]
fn perturbar_el_vertice_interior_lo_marca_a_el_y_solo_a_el() {
    let cp = cross((0.55, 0.52), MMMV, NATURAL);
    let d = diagnose_flat(&cp, &cfg());
    assert_eq!(reported_vertices(&d.issues), vec![8], "{:?}", d.issues);
    let h = d
        .issues
        .iter()
        .find_map(|i| match i {
            FlatIssue::VertexHolonomy { displacement, kind, .. } => Some((*displacement, *kind)),
            _ => None,
        })
        .expect("holonomia en el centro");
    assert!(h.0 > cfg().rel_tolerance * d.scale);
    assert!(matches!(h.1, HolonomyKind::Rotation { .. }), "{:?}", h.1);
    assert!(d.frame.is_none());
    assert_eq!(d.verdict, FlatVerdict::NotFlat);
}

/// El orden angular no depende del orden en que vienen las creases en la lista.
#[test]
fn el_orden_de_la_lista_de_creases_no_cambia_el_veredicto() {
    let base = diagnose_flat(&cross((0.55, 0.52), MMMV, NATURAL), &cfg());
    for order in [[3, 2, 1, 0], [2, 0, 3, 1], [1, 3, 0, 2]] {
        let d = diagnose_flat(&cross((0.55, 0.52), MMMV, order), &cfg());
        assert_eq!(reported_vertices(&d.issues), vec![8], "{order:?}");
        let (a, b) = (disp(&base.issues), disp(&d.issues));
        assert!((a - b).abs() <= 1e-12 * base.scale, "{order:?}: {a} vs {b}");
    }
}

fn disp(issues: &[FlatIssue]) -> f64 {
    issues
        .iter()
        .find_map(|i| match i {
            FlatIssue::VertexHolonomy { displacement, .. } => Some(*displacement),
            _ => None,
        })
        .unwrap()
}

/// Un número impar de pliegues es una reflexión: nunca la identidad.
#[test]
fn un_pliegue_de_menos_es_holonomia_impar() {
    let cp = cross((0.5, 0.5), [Mountain, Mountain, Valley, Flat], NATURAL);
    let d = diagnose_flat(&cp, &cfg());
    assert!(
        d.issues.iter().any(|i| matches!(
            i,
            FlatIssue::VertexHolonomy {
                vertex: 8,
                kind: HolonomyKind::OddReflection { folds: 3 },
                ..
            }
        )),
        "{:?}",
        d.issues
    );
}

/// El umbral es el de la línea base: ruido por debajo no se reporta, un defecto sí.
#[test]
fn la_tolerancia_separa_el_ruido_del_defecto() {
    let ruido = diagnose_flat(&cross((0.5 + 1e-12, 0.5 - 1e-12), MMMV, NATURAL), &cfg());
    assert!(holonomy_vertices(&ruido.issues).is_empty(), "{:?}", ruido.issues);
    assert!(ruido.frame.is_some());
    let defecto = diagnose_flat(&cross((0.5 + 1e-3, 0.5 - 2e-3), MMMV, NATURAL), &cfg());
    assert!(holonomy_vertices(&defecto.issues).contains(&8));
}

/// Teorema en ambos sentidos: sin holonomía ni degeneradas el desarrollo del motor
/// cierra con la tolerancia del informe; si no cierra, hay vértice culpable.
#[test]
fn teorema_holonomia_trivial_sii_el_frame_cierra() {
    let cases = [
        cross((0.5, 0.5), MMMV, NATURAL),
        cross((0.55, 0.52), MMMV, NATURAL),
        cross((0.5, 0.5), [Mountain, Mountain, Valley, Flat], NATURAL),
        book(&[0.3, 0.7], Valley),
    ];
    for cp in cases {
        let d = diagnose_flat(&cp, &cfg());
        let trivial = holonomy_vertices(&d.issues).is_empty();
        let closes = reflected_fold_frame(&cp, d.frame_tolerance).is_ok();
        assert_eq!(trivial, closes, "{:?}", d.issues);
        if !closes {
            // Con una tolerancia minima, FoldMismatch => existe un vertice culpable.
            assert!(!holonomy_vertices(&d.issues).is_empty());
        }
    }
}

// ---------------------------------------------------------------------- D.5

/// Kirigami (libro con ranura): NotApplicable(Cuts) y ninguna holonomía espuria.
#[test]
fn el_kirigami_es_no_aplicable_y_sin_holonomia_espuria() {
    let segs = vec![
        Segment::mountain((1.0, 0.0), (1.0, 2.0)),
        Segment { p1: (0.0, 1.0), p2: (1.0, 1.0), assignment: SegmentAssignment::Cut },
    ];
    let cp = planarize(2.0, &segs).expect("planariza");
    let d = diagnose_flat(&cp, &cfg());
    assert_eq!(d.verdict, FlatVerdict::NotApplicable(NotApplicableReason::Cuts), "{:?}", d.issues);
    assert!(holonomy_vertices(&d.issues).is_empty(), "{:?}", d.issues);
}

/// Un vértice de grado 2 recto (bloqueante en cuanto a GDL rígidos, pero plano) no
/// cambia el veredicto: sigue Flat.
#[test]
fn un_vertice_de_grado_2_recto_no_cambia_el_veredicto() {
    let d = diagnose_flat(&book(&[0.5], Mountain), &cfg());
    assert!(d.issues.is_empty(), "{:?}", d.issues);
    assert_eq!(d.verdict, FlatVerdict::Flat);
}

/// Maekawa violado (cuatro montañas): la holonomía es trivial (el desarrollo
/// cierra) pero el vértice no es plano-plegable. El hallazgo es LocalFlatFold, el
/// frame existe y el veredicto es NotFlat.
#[test]
fn maekawa_violado_es_local_flat_fold_y_no_impide_el_frame() {
    let cp = cross((0.5, 0.5), [Mountain; 4], NATURAL);
    let d = diagnose_flat(&cp, &cfg());
    assert!(
        d.issues.iter().any(|i| matches!(i, FlatIssue::LocalFlatFold { vertex: 8, .. })),
        "{:?}",
        d.issues
    );
    assert!(holonomy_vertices(&d.issues).is_empty());
    assert!(d.frame.is_some(), "LocalFlatFold no impide el frame");
    assert_eq!(d.verdict, FlatVerdict::NotFlat);
}

/// Un anillo de 8 celdas (3x3 sin la central): la holonomía de los vértices es
/// trivial (todos de borde) pero el lazo del agujero no cierra con un solo pliegue.
#[test]
fn el_agujero_con_un_pliegue_es_cycle_mismatch_no_holonomia() {
    let cp = ring_with_one_fold();
    let d = diagnose_flat(&cp, &cfg());
    assert!(holonomy_vertices(&d.issues).is_empty(), "{:?}", d.issues);
    assert!(
        d.issues.iter().any(|i| matches!(i, FlatIssue::CycleMismatch { .. })),
        "{:?}",
        d.issues
    );
    assert!(d.frame.is_none());
    assert_eq!(d.verdict, FlatVerdict::NotFlat);
}

/// Anillo 3x3 sin la celda central; todo Flat salvo UNA crease del anillo (Valley).
fn ring_with_one_fold() -> CreasePattern {
    let mut vertices = Vec::new();
    for j in 0..4 {
        for i in 0..4 {
            vertices.push(vertex(i as f64, j as f64, true));
        }
    }
    let vid = |i: usize, j: usize| j * 4 + i;
    let cells: Vec<(usize, usize)> =
        (0..3).flat_map(|j| (0..3).map(move |i| (i, j))).filter(|&c| c != (1, 1)).collect();
    let faces: Vec<Face> = cells
        .iter()
        .map(|&(i, j)| Face {
            vertices: vec![vid(i, j), vid(i + 1, j), vid(i + 1, j + 1), vid(i, j + 1)],
        })
        .collect();
    // Aristas únicas de las caras: las de una sola cara son Border; las compartidas,
    // Flat salvo la ÚLTIMA (índice mayor), que es Valley.
    let mut seen: Vec<((usize, usize), usize)> = Vec::new();
    for f in &faces {
        let n = f.vertices.len();
        for k in 0..n {
            let (a, b) = (f.vertices[k], f.vertices[(k + 1) % n]);
            let key = (a.min(b), a.max(b));
            match seen.iter_mut().find(|(e, _)| *e == key) {
                Some((_, c)) => *c += 1,
                None => seen.push((key, 1)),
            }
        }
    }
    let last = seen.iter().rposition(|(_, c)| *c == 2).unwrap();
    let creases = seen
        .iter()
        .enumerate()
        .map(|(i, ((a, b), c))| {
            let asg = if *c == 1 {
                Border
            } else if i == last {
                Valley
            } else {
                Flat
            };
            crease(*a, *b, asg)
        })
        .collect();
    CreasePattern { vertices, creases, faces }
}

// ---------------------------------------------------------------------- D.6

/// Dos triángulos que solo comparten el vértice 0 (pellizco), unidos por una cara
/// puente: el desarrollo coloca el vértice 0 en dos sitios distintos.
fn pinch() -> CreasePattern {
    // v=0, a=1, b=2, c=3, d=4. A=(v,a,b), B=(v,c,d), C=(b,c,d,a) puente.
    let vertices = vec![
        vertex(0.0, 0.0, true),
        vertex(2.0, 0.0, true),
        vertex(1.0, 1.0, true),
        vertex(-1.0, 1.0, true),
        vertex(-2.0, 0.0, true),
    ];
    let creases = vec![
        crease(1, 2, Valley), // A | C
        crease(3, 4, Valley), // B | C
        crease(0, 1, Border),
        crease(2, 0, Border),
        crease(0, 3, Border),
        crease(4, 0, Border),
        crease(2, 3, Border),
        crease(4, 1, Border),
    ];
    let faces = vec![
        Face { vertices: vec![2, 3, 4, 1] }, // C: b,c,d,a
        Face { vertices: vec![0, 1, 2] },    // A
        Face { vertices: vec![0, 3, 4] },    // B
    ];
    CreasePattern { vertices, creases, faces }
}

#[test]
fn un_cp_no_isometrico_se_reporta_con_el_vertice_culpable() {
    let d = diagnose_flat(&pinch(), &cfg());
    let culprit = d.issues.iter().find_map(|i| match i {
        FlatIssue::NotIsometric { vertex, distance } => Some((*vertex, *distance)),
        _ => None,
    });
    let (v, dist) = culprit.unwrap_or_else(|| panic!("sin NotIsometric: {:?}", d.issues));
    assert_eq!(v, 0);
    assert!((dist - 4.0).abs() < 1e-9, "{dist}");
    assert!(d.frame.is_none());
    assert_eq!(d.verdict, FlatVerdict::NotFlat);
}

/// Papel en L: una sola cara con un vértice cóncavo (índice 3).
fn l_shape() -> CreasePattern {
    let pts = [(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0), (1.0, 2.0), (0.0, 2.0)];
    let vertices: Vec<Vertex> = pts.iter().map(|&(x, y)| vertex(x, y, true)).collect();
    let creases = (0..6).map(|i| crease(i, (i + 1) % 6, Border)).collect();
    CreasePattern { vertices, creases, faces: vec![Face { vertices: (0..6).collect() }] }
}

fn face_lists(cp: &CreasePattern) -> Vec<Vec<usize>> {
    cp.faces.iter().map(|f| f.vertices.clone()).collect()
}

#[test]
fn una_cara_no_convexa_se_convexifica_y_el_frame_es_valido() {
    let cp = l_shape();
    let d = diagnose_flat(&cp, &cfg());
    assert!(
        !d.issues.iter().any(|i| matches!(i, FlatIssue::NonConvexFace { .. })),
        "{:?}",
        d.issues
    );
    let convex = convexify(&cp, cfg().rel_tolerance).expect("la L se puede partir");
    assert!(convex.faces.len() >= 2);
    let added = convex.creases.len() - cp.creases.len();
    assert_eq!(added, convex.faces.len() - 1, "una diagonal por cada cara nueva");
    assert!(convex.creases[cp.creases.len()..].iter().all(|c| c.assignment == Flat));
    // Determinismo.
    let again = convexify(&cp, cfg().rel_tolerance).unwrap();
    assert_eq!(face_lists(&convex), face_lists(&again));
    // Ya convexo: no cambia nada.
    let sq = book(&[], Valley);
    let same = convexify(&sq, cfg().rel_tolerance).unwrap();
    assert_eq!(same.faces.len(), sq.faces.len());
    assert_eq!(same.creases.len(), sq.creases.len());
    // Frame válido tras convexify.
    let f = flat_frame(&convex, cfg().rel_tolerance).expect("frame valido");
    for (a, b) in f.positions.iter().zip(&cp.vertices) {
        assert!((a.x - b.position.x).abs() < 1e-9 && (a.y - b.position.y).abs() < 1e-9);
    }
    // Todas las caras de salida son convexas: giro a izquierdas en cada esquina.
    for face in &convex.faces {
        let n = face.vertices.len();
        for k in 0..n {
            let p = convex.vertices[face.vertices[k]].position;
            let q = convex.vertices[face.vertices[(k + 1) % n]].position;
            let r = convex.vertices[face.vertices[(k + 2) % n]].position;
            let cr = (q.x - p.x) * (r.y - q.y) - (q.y - p.y) * (r.x - q.x);
            assert!(cr >= -1e-12, "cara no convexa tras convexify: {:?}", face.vertices);
        }
    }
}

/// GARANTIZA: `convexify_with_parents` da el MISMO patrón que `convexify` y, por cada cara de
/// salida, la cara de la que sale: una cara convexa se queda (una pieza) y las piezas de una cara
/// partida van seguidas. Con esto la figura puede traducir sus índices de cara de vuelta al
/// patrón de entrada (numeración canónica del protocolo de la figura).
#[test]
fn convexify_with_parents_dice_de_que_cara_sale_cada_pieza() {
    // Un cuadrado (cara 0) pegado por la arista 1-2 a la L (cara 1, cóncava).
    let mut cp = l_shape();
    cp.vertices.push(vertex(3.0, 0.0, true));
    cp.vertices.push(vertex(3.0, 1.0, true));
    cp.creases[1].assignment = Valley;
    for (a, b) in [(1, 6), (6, 7), (7, 2)] {
        cp.creases.push(crease(a, b, Border));
    }
    let l = cp.faces.remove(0);
    cp.faces = vec![Face { vertices: vec![1, 6, 7, 2] }, l];
    let (convex, parents) = convexify_with_parents(&cp, cfg().rel_tolerance).expect("se parte");
    let alone = convexify(&cp, cfg().rel_tolerance).unwrap();
    assert_eq!(face_lists(&convex), face_lists(&alone));
    assert_eq!(convex.creases.len(), alone.creases.len());
    assert!(convex.faces.len() >= 3, "la L se parte");
    assert_eq!(parents.len(), convex.faces.len());
    assert_eq!(parents[0], 0, "el cuadrado se queda");
    assert!(parents[1..].iter().all(|&p| p == 1), "{parents:?}");
    assert_eq!(convex.faces[0].vertices, vec![1, 6, 7, 2]);
    // Ya convexo: una pieza por cara, en su sitio.
    let sq = book(&[], Valley);
    let (_, same) = convexify_with_parents(&sq, cfg().rel_tolerance).unwrap();
    assert_eq!(same, (0..sq.faces.len()).collect::<Vec<_>>());
}

/// Un «polígono» que se corta a sí mismo no se puede partir: NonConvexFace.
#[test]
fn una_cara_autointersecante_es_non_convex_face() {
    let pts = [(0.0, 0.0), (1.0, 1.0), (1.0, 0.0), (0.0, 1.0)];
    let vertices: Vec<Vertex> = pts.iter().map(|&(x, y)| vertex(x, y, true)).collect();
    let creases = (0..4).map(|i| crease(i, (i + 1) % 4, Border)).collect();
    let cp = CreasePattern { vertices, creases, faces: vec![Face { vertices: vec![0, 1, 2, 3] }] };
    let d = diagnose_flat(&cp, &cfg());
    assert!(d.issues.contains(&FlatIssue::NonConvexFace { face: 0 }), "{:?}", d.issues);
    assert!(convexify(&cp, cfg().rel_tolerance).is_err());
}

// ---------------------------------------------------------------------- D.8

/// Rendimiento: un papel de ~2000 caras y ~4000 creases (mayor que cualquier patrón
/// del corpus medido: hutao tiene 1481 creases) se diagnostica en < 1 s con el perfil
/// `ci`, y el informe de un papel exacto es limpio. Se mide también el tiempo del
/// desarrollo por separado de la comprobación local (que es O(V·C) y vive en
/// `flat_fold`, que no se toca).
#[test]
fn el_diagnostico_del_patron_mayor_tarda_menos_de_un_segundo() {
    let cp = grid_of_crosses(45);
    assert!(cp.creases.len() > 4000 && cp.faces.len() > 2000);
    let t = std::time::Instant::now();
    let d = diagnose_flat(&cp, &cfg());
    let elapsed = t.elapsed();
    eprintln!(
        "diagnostico de {} caras / {} creases: {elapsed:?}",
        cp.faces.len(),
        cp.creases.len()
    );
    assert!(d.issues.is_empty(), "{:?}", &d.issues[..d.issues.len().min(3)]);
    assert!(d.frame.is_some());
    assert!(elapsed < std::time::Duration::from_secs(1), "{elapsed:?} >= 1 s");
}

// ---------------------------------------------------------------------- D.7

/// k = 1, 2, 3 vértices interiores NO adyacentes perturbados en un patrón con muchos
/// vértices interiores: el informe los contiene a todos y está dentro de la unión de
/// sus vecindades cerradas.
#[test]
fn mutacion_k_vertices_no_adyacentes_en_la_union_de_sus_vecindades() {
    let cp = grid_of_crosses(4);
    let d0 = diagnose_flat(&cp, &cfg());
    assert!(d0.issues.is_empty(), "el patron sin perturbar debe ser plano: {:?}", d0.issues);
    let interior: Vec<VertexId> = cp.interior_vertices().collect();
    assert!(interior.len() >= 9);
    for pick in [&[0usize][..], &[0, 8][..], &[0, 4, 8][..]] {
        let chosen: Vec<VertexId> = pick.iter().map(|&i| interior[i]).collect();
        for (a, &u) in chosen.iter().enumerate() {
            for &w in &chosen[a + 1..] {
                assert!(!adjacent(&cp, u, w), "los elegidos no deben ser adyacentes");
            }
        }
        let mut bad = cp.clone();
        for (k, &v) in chosen.iter().enumerate() {
            bad.vertices[v].position.x += 0.021 + 0.003 * k as f64;
            bad.vertices[v].position.y -= 0.017;
        }
        let d = diagnose_flat(&bad, &cfg());
        let culprits = holonomy_vertices(&d.issues);
        for v in &chosen {
            assert!(culprits.contains(v), "{v} debe estar en {culprits:?}");
        }
        let reported = reported_vertices(&d.issues);
        let union: Vec<VertexId> =
            chosen.iter().flat_map(|&v| closed_neighborhood(&bad, v)).collect();
        assert!(
            reported.iter().all(|r| union.contains(r)),
            "{reported:?} fuera de la union {union:?}"
        );
    }
}

fn adjacent(cp: &CreasePattern, a: VertexId, b: VertexId) -> bool {
    cp.creases.iter().any(|c| (c.v0 == a && c.v1 == b) || (c.v0 == b && c.v1 == a))
}

fn closed_neighborhood(cp: &CreasePattern, v: VertexId) -> Vec<VertexId> {
    let mut out = vec![v];
    for c in &cp.creases {
        if c.v0 == v {
            out.push(c.v1);
        }
        if c.v1 == v {
            out.push(c.v0);
        }
    }
    out
}

/// Rejilla `n`x`n` de celdas unitarias. Cada vértice interior tiene sus cuatro
/// ángulos rectos (Kawasaki exacto) y 3 montañas + 1 valle (Maekawa): las
/// horizontales son montaña y las verticales alternan valle/montaña con la paridad
/// de `i + j`. Es plegable plano EXACTO, base de las mutaciones.
fn grid_of_crosses(n: usize) -> CreasePattern {
    let mut vertices = Vec::new();
    for j in 0..=n {
        for i in 0..=n {
            let boundary = i == 0 || j == 0 || i == n || j == n;
            vertices.push(vertex(i as f64, j as f64, boundary));
        }
    }
    let vid = |i: usize, j: usize| j * (n + 1) + i;
    let mut creases = Vec::new();
    for j in 0..=n {
        for i in 0..n {
            let asg = if j == 0 || j == n { Border } else { Mountain };
            creases.push(crease(vid(i, j), vid(i + 1, j), asg));
        }
    }
    for i in 0..=n {
        for j in 0..n {
            let asg = if i == 0 || i == n {
                Border
            } else if (i + j) % 2 == 0 {
                Valley
            } else {
                Mountain
            };
            creases.push(crease(vid(i, j), vid(i, j + 1), asg));
        }
    }
    let faces = (0..n)
        .flat_map(|j| (0..n).map(move |i| (i, j)))
        .map(|(i, j)| Face {
            vertices: vec![vid(i, j), vid(i + 1, j), vid(i + 1, j + 1), vid(i, j + 1)],
        })
        .collect();
    CreasePattern { vertices, creases, faces }
}
