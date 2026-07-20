//! Tests de integración de `engine::box_pleating` (Fase 5.7).
//!
//! El oráculo de referencia es el fixture Miura 3×3 del proyecto: NO es box
//! pleating (sus diagonales no van a 45°) y el check debe decirlo. El
//! positivo canónico es el waterbomb/diagonal sobre rejilla. Ningún test
//! del CHECK afirma nada de plegabilidad: la clase es sintáctica (Akitaya
//! et al., JCDCGG 2015 — la rejilla no hace tratable la plano-plegabilidad).
//! Los tests del GADGET (5.7b) sí certifican plegado, pero nunca por fe:
//! toda afirmación pasa por los validadores de las otras fases.

use engine::box_pleating::{
    accordion_strip, box_pleating_check, glue_gadgets, pleat_clause, pleat_crossover, pleat_split,
    BoxPleatingError, BoxPleatingViolation, ClauseGadgetError, CrossoverGadgetError,
    GlueGadgetError, GlueSide, SplitGadgetError, StripGadgetError,
};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_fold::local_flat_foldability_check;
use engine::fold_state::{FoldFrame, FoldState};
use engine::layer_order::{
    count_valid_layer_orders, enumerate_valid_layer_orders, exact_layer_order, flat_state_check,
    induced_assignment, LayerOrderError, MAX_FACES_EXACT,
};
use nalgebra::{Point2, Point3};

const TOL: f64 = 1e-9;

fn vertex(x: f64, y: f64, boundary: bool) -> Vertex {
    Vertex {
        position: Point2::new(x, y),
        is_boundary: boundary,
    }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease {
        v0,
        v1,
        assignment,
        target_fold_angle: 0.0,
    }
}

/// Cuadrado unidad con las dos diagonales al centro: el CP box pleating
/// mínimo con contenido (rejilla de paso 0.5, diagonales exactas a 45°).
fn diagonal_square() -> CreasePattern {
    CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0, true),
            vertex(1.0, 0.0, true),
            vertex(1.0, 1.0, true),
            vertex(0.0, 1.0, true),
            vertex(0.5, 0.5, false),
        ],
        creases: vec![
            crease(0, 1, CreaseAssignment::Border),
            crease(1, 2, CreaseAssignment::Border),
            crease(2, 3, CreaseAssignment::Border),
            crease(3, 0, CreaseAssignment::Border),
            crease(0, 4, CreaseAssignment::Mountain),
            crease(1, 4, CreaseAssignment::Valley),
            crease(2, 4, CreaseAssignment::Mountain),
            crease(3, 4, CreaseAssignment::Valley),
        ],
        faces: vec![
            Face {
                vertices: vec![0, 1, 4],
            },
            Face {
                vertices: vec![1, 2, 4],
            },
            Face {
                vertices: vec![2, 3, 4],
            },
            Face {
                vertices: vec![3, 0, 4],
            },
        ],
    }
}

#[test]
fn diagonal_square_is_box_pleated() {
    let cp = diagonal_square();
    box_pleating_check(&cp, 0.5, TOL).expect("ejes + diagonales 45° en rejilla 0.5");
}

#[test]
fn miura_fixture_is_not_box_pleated_and_says_where() {
    // El Miura 3×3 del proyecto tiene diagonales de pendiente ≠ ±1: es el
    // NEGATIVO de referencia — un CP completamente válido del MVP que NO
    // pertenece a la clase. Si este test falla, o el fixture cambió o el
    // check se volvió permisivo.
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/miura_3x3.json"
    ))
    .expect("fixture Miura del proyecto");
    let cp = CreasePattern::from_json_str(&json).expect("fixture válido");
    match box_pleating_check(&cp, 0.25, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            assert!(
                violations
                    .iter()
                    .any(|v| matches!(v, BoxPleatingViolation::CreaseOffAxes { .. })),
                "el Miura debe fallar por DIRECCIÓN, no solo por rejilla: {violations:?}"
            );
        }
        other => panic!("el Miura no es box pleating; llegó {other:?}"),
    }
}

#[test]
fn off_grid_vertex_is_reported_with_nearest_point() {
    let mut cp = diagonal_square();
    cp.vertices[4].position = Point2::new(0.5, 0.3); // fuera de rejilla 0.5
    match box_pleating_check(&cp, 0.5, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            let off_grid = violations.iter().find_map(|v| match v {
                BoxPleatingViolation::VertexOffGrid {
                    vertex, nearest, ..
                } => Some((*vertex, *nearest)),
                _ => None,
            });
            let (v, nearest) = off_grid.expect("debe reportar VertexOffGrid");
            assert_eq!(v, 4);
            assert_eq!(nearest, Point2::new(0.5, 0.5));
        }
        other => panic!("esperaba NotBoxPleated, llegó {other:?}"),
    }
}

#[test]
fn slope_one_half_line_fails_direction_even_on_grid() {
    // La trampa que motiva el check direccional: extremos EN rejilla con
    // pendiente 1/2. El snap del editor no la detecta; esto sí.
    let cp = CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0, true),
            vertex(1.0, 0.5, true),
            vertex(1.0, 0.0, true),
        ],
        creases: vec![
            crease(0, 1, CreaseAssignment::Mountain),
            crease(1, 2, CreaseAssignment::Border),
            crease(2, 0, CreaseAssignment::Border),
        ],
        faces: vec![Face {
            vertices: vec![0, 1, 2],
        }],
    };
    match box_pleating_check(&cp, 0.5, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            let angle = violations.iter().find_map(|v| match v {
                BoxPleatingViolation::CreaseOffAxes {
                    crease: 0,
                    angle_degrees,
                } => Some(*angle_degrees),
                _ => None,
            });
            let angle = angle.expect("la crease 0 (pendiente 1/2) debe fallar dirección");
            assert!((angle - 26.565051177077994).abs() < 1e-9);
        }
        other => panic!("esperaba NotBoxPleated, llegó {other:?}"),
    }
}

#[test]
fn nan_vertex_is_explicit_never_silent_pass() {
    // NaN > tolerance es false: sin el caso explícito, un vértice NaN
    // APROBARÍA la rejilla en silencio (lección de 5.4).
    let mut cp = diagonal_square();
    cp.vertices[2].position = Point2::new(f64::NAN, 1.0);
    match box_pleating_check(&cp, 0.5, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            assert!(violations
                .iter()
                .any(|v| matches!(v, BoxPleatingViolation::NonFiniteVertex { vertex: 2 })));
            // Y sus creases incidentes NO añaden ruido encima.
            assert!(!violations
                .iter()
                .any(|v| matches!(v, BoxPleatingViolation::DegenerateCrease { .. })));
        }
        other => panic!("esperaba NotBoxPleated, llegó {other:?}"),
    }
}

#[test]
fn invalid_pitch_is_an_error_not_a_verdict() {
    let cp = diagonal_square();
    assert!(matches!(
        box_pleating_check(&cp, 0.0, TOL),
        Err(BoxPleatingError::InvalidPitch { .. })
    ));
    assert!(matches!(
        box_pleating_check(&cp, f64::NAN, TOL),
        Err(BoxPleatingError::InvalidPitch { .. })
    ));
}

#[test]
fn degenerate_crease_between_coincident_vertices_is_reported() {
    let mut cp = diagonal_square();
    cp.vertices.push(vertex(0.5, 0.5, false)); // v5 coincide con v4
    cp.creases.push(crease(4, 5, CreaseAssignment::Valley));
    match box_pleating_check(&cp, 0.5, TOL) {
        Err(BoxPleatingError::NotBoxPleated(violations)) => {
            assert!(violations
                .iter()
                .any(|v| matches!(v, BoxPleatingViolation::DegenerateCrease { crease: 8 })));
        }
        other => panic!("esperaba NotBoxPleated, llegó {other:?}"),
    }
}

// ===========================================================================
// 5.7b — Gadget 1: acordeón. El contrato del catálogo: el gadget construye,
// las OTRAS fases certifican. Nada de lo que sigue confía en el gadget.
// ===========================================================================

#[test]
fn accordion_strip_is_certified_by_the_other_phases() {
    // [2,1,3] a pitch 0.5 reproduce EXACTAMENTE la geometría de la espiral
    // de 5.6 (paneles [0,1],[1,1.5],[1.5,3], plegado en [0,1]/[0.5,1]/
    // [0.5,2]): su oráculo físico aplica — 2 órdenes y certificado [0,1,2].
    let (cp, frame) = accordion_strip(&[2, 1, 3], 2, 0.5).expect("entrada válida");

    // Invariante de clase: lo que el gadget promete por construcción,
    // verificado por el certificador que no sabe de gadgets.
    box_pleating_check(&cp, 0.5, TOL).expect("el acordeón vive en la rejilla 0.5");

    // Condiciones locales (la tira no tiene vértices interiores: pasan
    // trivialmente, igual que en la espiral de 5.6 — se exige igualmente
    // para que un futuro gadget CON vértices interiores no relaje esto).
    local_flat_foldability_check(&cp, TOL).expect("sin vértices interiores que violar");

    // Certificado de capas REAL: puerta de estado plano + orden exacto.
    let flat = flat_state_check(&cp, &frame, TOL).expect("el frame del gadget ES plano");
    assert_eq!(
        count_valid_layer_orders(&cp, &flat).unwrap(),
        2,
        "el apilado del acordeón y su volteo, nada más"
    );
    let cert = exact_layer_order(&cp, &flat).expect("existe orden válido");
    assert_eq!(cert.layer_of_face, vec![0, 1, 2]);
}

#[test]
fn accordion_fold_angles_honor_the_positional_contract() {
    // `FoldState::fold_angles` es POSICIONAL respecto a `creases` (Border
    // incluido, con 0.0). Este test es la regresión del bug de construcción:
    // los ángulos se calcularon una vez ANTES de añadir los bordes.
    let (cp, frame) = accordion_strip(&[1, 1, 1, 1], 1, 1.0).expect("entrada válida");
    assert_eq!(frame.state.fold_angles.len(), cp.creases.len());
    for (crease, &angle) in cp.creases.iter().zip(&frame.state.fold_angles) {
        match crease.assignment {
            CreaseAssignment::Valley => assert!(angle > 0.0, "valle es +"),
            CreaseAssignment::Mountain => assert!(angle < 0.0, "montaña es −"),
            _ => assert_eq!(angle, 0.0, "Border/Flat no pliegan"),
        }
    }
    // Y la alternancia V/M/V… empezando en valle, que es lo que hace
    // acordeón al acordeón.
    let interior: Vec<_> = cp
        .creases
        .iter()
        .filter(|c| c.assignment.is_fold())
        .map(|c| c.assignment)
        .collect();
    assert_eq!(
        interior,
        vec![
            CreaseAssignment::Valley,
            CreaseAssignment::Mountain,
            CreaseAssignment::Valley,
        ]
    );
}

#[test]
fn accordion_beyond_exact_limit_builds_but_gets_no_layer_certificate() {
    // La frontera declarada en el doc del gadget: tiras más largas que
    // `MAX_FACES_EXACT` se construyen y pertenecen a la clase, pero el
    // certificado de capas NO existe — el error es del solicitante, no un
    // cuelgue ni una promesa rota.
    let widths = vec![1u32; MAX_FACES_EXACT + 1];
    let (cp, frame) = accordion_strip(&widths, 1, 1.0).expect("construir siempre construye");
    box_pleating_check(&cp, 1.0, TOL).expect("la clase no depende del tamaño");
    let flat = flat_state_check(&cp, &frame, TOL).expect("el frame sigue siendo plano");
    match exact_layer_order(&cp, &flat) {
        Err(LayerOrderError::TooManyFaces { count, limit }) => {
            assert_eq!(count, MAX_FACES_EXACT + 1);
            assert_eq!(limit, MAX_FACES_EXACT);
        }
        other => panic!("esperaba TooManyFaces, llegó {other:?}"),
    }
}

// ===========================================================================
// 5.7b — Gadget 2: crossover. Primer gadget con vértices interiores: el
// check local trabaja de verdad, y el teorema del cruce de Akitaya et al.
// (señal conservada ⟺ pliega plano) se OBSERVA en Maekawa, no se cita.
// ===========================================================================

#[test]
fn crossover_is_certified_by_the_other_phases() {
    // [2,1,3]×[2,1,3] a pitch 0.5: cada eje reproduce el acordeón de la
    // espiral de 5.6 (anchuras distintas → solapes estrictos). 9 caras,
    // 4 vértices interiores de grado 4 con sectores de 90°.
    let (cp, frame) = pleat_crossover([2, 1, 3], [2, 1, 3], 0.5).expect("entrada válida");
    assert_eq!(
        cp.vertices.iter().filter(|v| !v.is_boundary).count(),
        4,
        "los 4 cruces son interiores: aquí el check local no pasa gratis"
    );

    box_pleating_check(&cp, 0.5, TOL).expect("el crossover vive en la rejilla 0.5");
    local_flat_foldability_check(&cp, TOL)
        .expect("asignación canónica: 3–1 en cada cruce de 4×90°");

    let flat = flat_state_check(&cp, &frame, TOL).expect("el frame del gadget ES plano");
    // El conteo tiene justificación FÍSICA, no es fe en el engine:
    // 2 (qué pliegue agrupa: x-primero o y-primero) × 2 (volteo del
    // acordeón x) × 2 (volteo del acordeón y) = 8. Un candidato fuera de
    // esas 8 (fila central sin invertir) viola el taco-taco colineal de
    // las creases horizontales: intervalos (0,3) y (1,4) entrelazados.
    assert_eq!(count_valid_layer_orders(&cp, &flat).unwrap(), 8);
    // El certificado determinista es el apilado x-primero (derivado a mano
    // plegando: filas 1,2,3 de abajo arriba, fila central invertida
    // A1B1C1 | C2B2A2 | A3B3C3), con caras en orden fila-mayor.
    let cert = exact_layer_order(&cp, &flat).expect("existe orden válido");
    assert_eq!(cert.layer_of_face, vec![0, 1, 2, 5, 4, 3, 6, 7, 8]);
}

#[test]
fn crossover_signal_break_fails_maekawa_at_the_crossing() {
    // El teorema del cruce, observado: si la crease horizontal SALE del
    // cruce con asignación distinta a la que entró (señal no conservada),
    // el vértice del cruce queda con 4 creases del mismo tipo y Maekawa
    // (|M−V|=2) es imposible. La crease 8 es el segmento de columna C de
    // la horizontal y=y1 (V canónica); invertirla deja 4 M en el vértice 6
    // (cruce x2,y1) — y SOLO en ese.
    let (mut cp, _) = pleat_crossover([2, 1, 3], [2, 1, 3], 0.5).expect("entrada válida");
    assert_eq!(cp.creases[8].assignment, CreaseAssignment::Valley);
    cp.creases[8].assignment = CreaseAssignment::Mountain;
    cp.creases[8].target_fold_angle = -std::f64::consts::PI;
    match local_flat_foldability_check(&cp, TOL) {
        Err(violations) => {
            assert_eq!(
                violations.iter().map(|v| v.vertex).collect::<Vec<_>>(),
                vec![6],
                "falla el cruce (x2,y1) y NINGÚN otro vértice: {violations:?}"
            );
        }
        Ok(()) => panic!("una señal rota debe romper Maekawa en el cruce"),
    }
}

#[test]
fn crossover_fold_angles_honor_the_positional_contract() {
    let (cp, frame) = pleat_crossover([1, 2, 1], [2, 1, 3], 1.0).expect("entrada válida");
    assert_eq!(frame.state.fold_angles.len(), cp.creases.len());
    for (crease, &angle) in cp.creases.iter().zip(&frame.state.fold_angles) {
        match crease.assignment {
            CreaseAssignment::Valley => assert!(angle > 0.0, "valle es +"),
            CreaseAssignment::Mountain => assert!(angle < 0.0, "montaña es −"),
            _ => assert_eq!(angle, 0.0, "Border/Flat no pliegan"),
        }
    }
    // La firma de la asignación canónica: verticales UNIFORMES por columna
    // (V,V,V / M,M,M), horizontales con el centro INVERTIDO (V,M,V / M,V,M).
    use CreaseAssignment::{Mountain, Valley};
    let interior: Vec<_> = cp.creases[..12].iter().map(|c| c.assignment).collect();
    assert_eq!(
        interior,
        vec![
            Valley, Valley, Valley, // x = x1, filas 1..3
            Mountain, Mountain, Mountain, // x = x2
            Valley, Mountain, Valley, // y = y1, columnas A,B,C
            Mountain, Valley, Mountain, // y = y2
        ]
    );
}

// ===========================================================================
// 5.7b — Gadget 3: split. Primer gadget con DIAGONALES y el que destapó el
// bug de solidez de `segment_overlaps_face` en 5.6 (creases colineales con
// la costura del abanico + extremos plegados dentro de otras caras). El
// teorema all-equal de Akitaya et al. (Lemma 4) se observa en Maekawa.
// ===========================================================================

#[test]
fn split_is_certified_by_the_other_phases() {
    // Caras: 0=b, 1=pleat, 2=a, 3=triángulo, 4=NE, 5=SE, 6=cuña este.
    let (cp, frame) = pleat_split(1, 0.5).expect("entrada válida");
    assert_eq!(
        cp.vertices.iter().filter(|v| !v.is_boundary).count(),
        3,
        "los interiores son L, M y U — sectores mixtos 135/90/45/90"
    );

    // Clase: primera vez que el brazo de 45° del check trabaja en un gadget.
    box_pleating_check(&cp, 0.5, TOL).expect("rejilla 0.5 con diagonales exactas");
    // Local: Maekawa 3–1 en los tres cruces, y BLB en los sectores de 45°
    // (la vertical del triángulo y el chevrón DEBEN ser opuestos — lo son).
    local_flat_foldability_check(&cp, TOL).expect("asignación canónica de la Fig. 4");

    let flat = flat_state_check(&cp, &frame, TOL).expect("el frame del gadget ES plano");
    // El 4 tiene doble derivación independiente: (a) restricciones físicas
    // derivadas a mano crease a crease y fuerza bruta sobre las 5040
    // permutaciones → 4; (b) el engine CORREGIDO (el split destapó que a
    // `segment_overlaps_face` se le escapaban 5 instancias not_between;
    // con el bug daba 6, con dos órdenes de papel-a-través-de-papel) → 4.
    assert_eq!(count_valid_layer_orders(&cp, &flat).unwrap(), 4);
    let cert = exact_layer_order(&cp, &flat).expect("existe orden válido");
    // El apilado físico: b, pleat, triángulo, SE, cuña, NE, a (de abajo
    // arriba) — determinista, primer orden lexicográfico válido.
    assert_eq!(cert.layer_of_face, vec![0, 1, 6, 2, 5, 3, 4]);
}

#[test]
fn split_theorem_one_variable_flipped_fails_at_its_two_crossings() {
    // Lemma 4 (Akitaya et al.), observado: invertir UNA variable rompe
    // Maekawa exactamente en los dos vértices interiores donde esa
    // variable toca el núcleo. Vértices: L=4, M=5, U=7. Variables como
    // pares de creases: entrante {0,1}, NE {5,6}, SE {7,8}.
    let cases: [(&str, [usize; 2], [usize; 2]); 3] = [
        ("entrante", [0, 1], [4, 7]), // rompe L y U
        ("NE", [5, 6], [5, 7]),       // rompe M y U
        ("SE", [7, 8], [4, 5]),       // rompe L y M
    ];
    for (name, creases, expected_vertices) in cases {
        let (mut cp, _) = pleat_split(1, 0.5).expect("entrada válida");
        for ci in creases {
            let flipped = match cp.creases[ci].assignment {
                CreaseAssignment::Valley => CreaseAssignment::Mountain,
                CreaseAssignment::Mountain => CreaseAssignment::Valley,
                other => other,
            };
            cp.creases[ci].assignment = flipped;
            cp.creases[ci].target_fold_angle = -cp.creases[ci].target_fold_angle;
        }
        match local_flat_foldability_check(&cp, TOL) {
            Err(violations) => {
                let mut got: Vec<_> = violations.iter().map(|v| v.vertex).collect();
                got.sort_unstable();
                assert_eq!(
                    got, expected_vertices,
                    "variable {name} invertida: deben fallar SOLO sus dos cruces"
                );
            }
            Ok(()) => panic!("variable {name} desigual debe romper Maekawa"),
        }
    }
}

#[test]
fn split_theorem_all_variables_flipped_is_the_second_state() {
    // Las tres variables invertidas A LA VEZ (con las creases internas del
    // núcleo) son el espejo del estado canónico: el segundo estado
    // all-equal del teorema. El check local lo acepta.
    let (mut cp, _) = pleat_split(1, 0.5).expect("entrada válida");
    for crease in cp.creases.iter_mut() {
        let flipped = match crease.assignment {
            CreaseAssignment::Valley => CreaseAssignment::Mountain,
            CreaseAssignment::Mountain => CreaseAssignment::Valley,
            other => other,
        };
        crease.assignment = flipped;
        crease.target_fold_angle = -crease.target_fold_angle;
    }
    local_flat_foldability_check(&cp, TOL).expect("el espejo del canónico pliega");
}

#[test]
fn split_fold_angles_honor_the_positional_contract() {
    let (cp, frame) = pleat_split(2, 0.25).expect("entrada válida");
    assert_eq!(frame.state.fold_angles.len(), cp.creases.len());
    for (crease, &angle) in cp.creases.iter().zip(&frame.state.fold_angles) {
        match crease.assignment {
            CreaseAssignment::Valley => assert!(angle > 0.0, "valle es +"),
            CreaseAssignment::Mountain => assert!(angle < 0.0, "montaña es −"),
            _ => assert_eq!(angle, 0.0, "Border/Flat no pliegan"),
        }
    }
}

#[test]
fn split_rejects_degenerate_inputs() {
    assert!(matches!(
        pleat_split(0, 0.5),
        Err(SplitGadgetError::ZeroHalfWidth)
    ));
    assert!(matches!(
        pleat_split(1, 0.0),
        Err(SplitGadgetError::InvalidPitch { .. })
    ));
    assert!(matches!(
        pleat_split(1, f64::NAN),
        Err(SplitGadgetError::InvalidPitch { .. })
    ));
}

#[test]
fn crossover_rejects_degenerate_inputs() {
    assert!(matches!(
        pleat_crossover([2, 0, 1], [1, 1, 1], 0.5),
        Err(CrossoverGadgetError::ZeroWidthColumn { index: 1 })
    ));
    assert!(matches!(
        pleat_crossover([1, 1, 1], [1, 1, 0], 0.5),
        Err(CrossoverGadgetError::ZeroWidthRow { index: 2 })
    ));
    assert!(matches!(
        pleat_crossover([1, 1, 1], [1, 1, 1], -1.0),
        Err(CrossoverGadgetError::InvalidPitch { .. })
    ));
    assert!(matches!(
        pleat_crossover([1, 1, 1], [1, 1, 1], f64::NAN),
        Err(CrossoverGadgetError::InvalidPitch { .. })
    ));
}

#[test]
fn accordion_strip_rejects_degenerate_inputs() {
    assert!(matches!(
        accordion_strip(&[], 2, 0.5),
        Err(StripGadgetError::NoPanels)
    ));
    assert!(matches!(
        accordion_strip(&[2, 0, 1], 2, 0.5),
        Err(StripGadgetError::ZeroWidthPanel { index: 1 })
    ));
    assert!(matches!(
        accordion_strip(&[1], 0, 0.5),
        Err(StripGadgetError::ZeroHeight)
    ));
    assert!(matches!(
        accordion_strip(&[1], 1, 0.0),
        Err(StripGadgetError::InvalidPitch { .. })
    ));
    assert!(matches!(
        accordion_strip(&[1], 1, f64::NAN),
        Err(StripGadgetError::InvalidPitch { .. })
    ));
}

// ===========================================================================
// 5.7b — Gadget 4: clause (NAE)
// ===========================================================================

/// Índices posicionales de las creases interiores del clause, para leer
/// los tests: [D1, D2, techo L-X, H inferior, chevrón L-M, chevrón X-M,
/// H superior, V izquierda, V derecha]. Las variables son las parejas
/// diagonal (0,1), horizontal (3,6) y vertical (7,8); el resto es el
/// núcleo de la unión.
const CLAUSE_DIAG: (usize, usize) = (0, 1);
const CLAUSE_HORIZ: (usize, usize) = (3, 6);
const CLAUSE_VERT: (usize, usize) = (7, 8);

/// El clause pasa TODOS los validadores de las otras fases: clase box
/// pleating, condiciones locales, estado plano y certificado de capas. El
/// conteo es 8 y su estructura completa (6 estados NAE + 2 wraps, cerrada
/// bajo negación) la certifica el test del teorema; aquí queda el número
/// y el testigo determinista del solver.
#[test]
fn clause_is_certified_by_the_other_phases() {
    let (cp, frame) = pleat_clause(1, 0.5).expect("clause 1×0.5 construye");
    box_pleating_check(&cp, 0.5, TOL).expect("el clause es box pleating por construcción");
    local_flat_foldability_check(&cp, TOL).expect("asignación canónica localmente plegable");
    let flat = flat_state_check(&cp, &frame, TOL).expect("el estado plegado es plano");
    assert_eq!(
        count_valid_layer_orders(&cp, &flat).expect("7 caras ≤ tope"),
        8
    );
    let cert = exact_layer_order(&cp, &flat).expect("hay orden válido");
    assert_eq!(cert.layer_of_face, vec![0, 3, 4, 2, 5, 1, 6]);
}

/// El teorema NAE del clause (Lemma 5 de Akitaya et al.), OBSERVADO con el
/// puente de 5.6: los 8 órdenes válidos inducen 8 asignaciones distintas y
/// cerradas bajo negación; las 6 con forma de pliegue en las tres
/// variables proyectan sobre EXACTAMENTE los 6 estados not-all-equal, y
/// las 2 restantes son la pareja wrap (diagonal y horizontal enrollan en
/// espiral — plegados legítimos del CP suelto, fuera de la codificación de
/// variables). Cada asignación inducida pasa además el check local: los
/// dos certificados parciales son coherentes entre sí.
///
/// La calibración de "all-equal" no es la letra ingenua de la primera
/// crease: leyendo λ entre las tres caras grandes (que se solapan
/// mutuamente plegadas), los dos estados cíclicos — los all-equal del
/// paper — caen en (D1, H_inf, V_izq) = (M, M, V) y (V, V, M). Son
/// exactamente los dos que ningún orden induce.
#[test]
fn clause_theorem_orders_induce_exactly_the_six_nae_states() {
    let (cp, frame) = pleat_clause(1, 1.0).expect("construye");
    let flat = flat_state_check(&cp, &frame, TOL).expect("estado plano");
    let orders = enumerate_valid_layer_orders(&cp, &flat).expect("7 caras ≤ tope");
    assert_eq!(orders.len(), 8);

    let induced: Vec<Vec<CreaseAssignment>> = orders
        .iter()
        .map(|cert| induced_assignment(&cp, &flat, cert).expect("certificado propio"))
        .collect();

    // Coherencia entre certificados parciales: la asignación que REALIZA
    // cada orden válido pasa el check local al escribirla en el CP.
    for assignment in &induced {
        let mut realized = cp.clone();
        for (crease, &a) in realized.creases.iter_mut().zip(assignment) {
            crease.assignment = a;
        }
        local_flat_foldability_check(&realized, TOL)
            .expect("toda asignación inducida es localmente plegable");
    }

    // Cerrado bajo negación: leer el modelo desde el otro lado del papel.
    let negate = |a: &Vec<CreaseAssignment>| -> Vec<CreaseAssignment> {
        a.iter()
            .map(|&x| match x {
                CreaseAssignment::Mountain => CreaseAssignment::Valley,
                CreaseAssignment::Valley => CreaseAssignment::Mountain,
                other => other,
            })
            .collect()
    };
    for assignment in &induced {
        assert!(
            induced.contains(&negate(assignment)),
            "falta la negación de {assignment:?}"
        );
    }

    // Partición: pliegue propio (M/V opuestas en las tres variables) o wrap.
    let is_pleat = |a: &Vec<CreaseAssignment>, (lo, hi): (usize, usize)| a[lo] != a[hi];
    let (pleats, wraps): (Vec<_>, Vec<_>) = induced.iter().partition(|a| {
        is_pleat(a, CLAUSE_DIAG) && is_pleat(a, CLAUSE_HORIZ) && is_pleat(a, CLAUSE_VERT)
    });
    assert_eq!(pleats.len(), 6);
    assert_eq!(wraps.len(), 2);

    // Los 6 estados con forma de pliegue son todos DISTINTOS y son todas
    // las combinaciones salvo los dos all-equal.
    let mut states: Vec<(CreaseAssignment, CreaseAssignment, CreaseAssignment)> = pleats
        .iter()
        .map(|a| (a[CLAUSE_DIAG.0], a[CLAUSE_HORIZ.0], a[CLAUSE_VERT.0]))
        .collect();
    states.sort_by_key(|s| format!("{s:?}"));
    states.dedup();
    assert_eq!(
        states.len(),
        6,
        "cada estado NAE aparece exactamente una vez"
    );
    use CreaseAssignment::{Mountain as M, Valley as V};
    for all_equal in [(M, M, V), (V, V, M)] {
        assert!(
            !states.contains(&all_equal),
            "el estado all-equal {all_equal:?} no debe ser realizable"
        );
    }

    // La pareja wrap: diagonal y horizontal enrolladas, vertical en pliegue.
    for a in &wraps {
        assert!(!is_pleat(a, CLAUSE_DIAG) && !is_pleat(a, CLAUSE_HORIZ));
        assert!(is_pleat(a, CLAUSE_VERT));
    }

    // La asignación canónica del constructor (los colores de la Fig. 4) es
    // una de las inducidas: la figura del paper está entre los 8 plegados.
    let canonical: Vec<CreaseAssignment> = cp.creases.iter().map(|c| c.assignment).collect();
    assert!(induced.contains(&canonical));
}

/// El hallazgo que el clause deja en el catálogo: el estado all-equal es
/// INVISIBLE para el check local. Con (D1, H_inf, V_izq) = (M, M, V),
/// Maekawa en los tres vértices interiores fuerza el núcleo (techo,
/// chevrón L-M, chevrón X-M) = (M, M, M) como única opción, y esa
/// asignación pasa la caracterización local COMPLETA (crimp) en L, X y M
/// — derivado a mano por crimping y confirmado aquí. Pero ningún orden de
/// capas la induce: la contradicción del Lemma 5 es global (λ cíclica
/// entre las tres caras grandes), invisible vértice a vértice. Esto
/// justifica el puente de 5.6: sin leer los órdenes, ningún validador
/// nuestro refuta el all-equal.
#[test]
fn clause_lemma_all_equal_passes_local_but_no_order_realizes_it() {
    let (cp, frame) = pleat_clause(1, 1.0).expect("construye");
    let flat = flat_state_check(&cp, &frame, TOL).expect("estado plano");
    let induced: Vec<Vec<CreaseAssignment>> = enumerate_valid_layer_orders(&cp, &flat)
        .expect("7 caras ≤ tope")
        .iter()
        .map(|cert| induced_assignment(&cp, &flat, cert).expect("certificado propio"))
        .collect();

    use CreaseAssignment::{Border, Mountain as M, Valley as V};
    // [D1, D2, techo, H_inf, chevrón L-M, chevrón X-M, H_sup, V_izq, V_der]
    let all_equal_interior = [M, V, M, M, M, M, V, V, M];
    for interior in [
        all_equal_interior,
        all_equal_interior.map(|a| match a {
            M => V,
            V => M,
            other => other,
        }),
    ] {
        let mut cursed = cp.clone();
        for (crease, &a) in cursed.creases.iter_mut().zip(interior.iter()) {
            crease.assignment = a;
            crease.target_fold_angle = match a {
                V => std::f64::consts::PI,
                M => -std::f64::consts::PI,
                _ => 0.0,
            };
        }
        local_flat_foldability_check(&cursed, TOL)
            .expect("el all-equal PASA el check local: el teorema no es local");
        let full: Vec<CreaseAssignment> = cursed
            .creases
            .iter()
            .map(|c| {
                if c.assignment == Border {
                    Border
                } else {
                    c.assignment
                }
            })
            .collect();
        assert!(
            !induced.contains(&full),
            "ningún orden de capas realiza el all-equal {interior:?}"
        );
    }
}

/// Contrato posicional de `fold_angles` con `creases`, como en el resto
/// del catálogo: ±π según asignación y 0.0 en las Border.
#[test]
fn clause_fold_angles_follow_creases() {
    let (cp, frame) = pleat_clause(2, 0.25).expect("construye");
    assert_eq!(frame.state.fold_angles.len(), cp.creases.len());
    for (crease, &angle) in cp.creases.iter().zip(&frame.state.fold_angles) {
        let expected = match crease.assignment {
            CreaseAssignment::Valley => std::f64::consts::PI,
            CreaseAssignment::Mountain => -std::f64::consts::PI,
            _ => 0.0,
        };
        assert_eq!(angle, expected);
        assert_eq!(crease.target_fold_angle, expected);
    }
}

/// Entradas degeneradas: anchura cero y pitch inutilizable, con el error
/// tipado de cada caso.
#[test]
fn clause_rejects_degenerate_inputs() {
    assert!(matches!(
        pleat_clause(0, 1.0),
        Err(ClauseGadgetError::ZeroWidth)
    ));
    for bad_pitch in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            pleat_clause(1, bad_pitch),
            Err(ClauseGadgetError::InvalidPitch { .. })
        ));
    }
}

// ===========================================================================
// 5.7b — Composición acotada: `glue_gadgets`. El pegado garantiza
// ESTRUCTURA (costura vértice a vértice, frame de B conjugado y
// verificado); la señal y la clase del compuesto las certifican los
// validadores de siempre; y la dureza aparece exactamente donde el paper
// la pone: al COMPONER, no en el gadget suelto.
// ===========================================================================

/// Tira de variable de 3 paneles [0,2]×[0,4] en rejilla 1: dos pliegues
/// horizontales (M en y=1, V en y=2) que CONTINÚAN las señales H_inf y
/// H_sup del clause al pegarla a su este. Su borde oeste calca el borde
/// este del clause(1, 1.0): vértices en y = 0, 1, 2, 4.
fn variable_strip() -> (CreasePattern, FoldFrame) {
    let cp = CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0, true),
            vertex(2.0, 0.0, true),
            vertex(0.0, 1.0, true),
            vertex(2.0, 1.0, true),
            vertex(0.0, 2.0, true),
            vertex(2.0, 2.0, true),
            vertex(0.0, 4.0, true),
            vertex(2.0, 4.0, true),
        ],
        creases: vec![
            Crease {
                v0: 2,
                v1: 3,
                assignment: CreaseAssignment::Mountain,
                target_fold_angle: -std::f64::consts::PI,
            },
            Crease {
                v0: 4,
                v1: 5,
                assignment: CreaseAssignment::Valley,
                target_fold_angle: std::f64::consts::PI,
            },
            crease(0, 1, CreaseAssignment::Border),
            crease(1, 3, CreaseAssignment::Border),
            crease(3, 5, CreaseAssignment::Border),
            crease(5, 7, CreaseAssignment::Border),
            crease(7, 6, CreaseAssignment::Border),
            crease(6, 4, CreaseAssignment::Border),
            crease(4, 2, CreaseAssignment::Border),
            crease(2, 0, CreaseAssignment::Border),
        ],
        faces: vec![
            Face {
                vertices: vec![0, 1, 3, 2],
            },
            Face {
                vertices: vec![2, 3, 5, 4],
            },
            Face {
                vertices: vec![4, 5, 7, 6],
            },
        ],
    };
    // Mapas por panel: f0 = id, f1 = (x, 2−y), f2 = (x, y−2).
    let positions = vec![
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(2.0, 0.0, 0.0),
        Point3::new(0.0, 1.0, 0.0),
        Point3::new(2.0, 1.0, 0.0),
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(2.0, 0.0, 0.0),
        Point3::new(0.0, 2.0, 0.0),
        Point3::new(2.0, 2.0, 0.0),
    ];
    let fold_angles = cp.creases.iter().map(|c| c.target_fold_angle).collect();
    (
        cp,
        FoldFrame {
            state: FoldState { fold_angles },
            positions,
        },
    )
}

/// Espeja un gadget por `x → width − x` conservando las etiquetas M/V:
/// el espejo con etiquetas conservadas sigue siendo un plegado válido
/// (plegar desde el dorso y negar dos veces). El winding de cada cara se
/// invierte con el espejo, así que se revierte la lista de vértices.
fn mirror_x(cp: &CreasePattern, frame: &FoldFrame, width: f64) -> (CreasePattern, FoldFrame) {
    let mut cp = cp.clone();
    for v in cp.vertices.iter_mut() {
        v.position.x = width - v.position.x;
    }
    for f in cp.faces.iter_mut() {
        f.vertices.reverse();
    }
    let mut frame = frame.clone();
    for p in frame.positions.iter_mut() {
        p.x = width - p.x;
    }
    (cp, frame)
}

/// Niega todas las asignaciones M↔V (con sus ángulos objetivo y el frame
/// posicional de ángulos): el modelo leído desde el otro lado del papel.
fn negate_assignments(cp: &mut CreasePattern, frame: &mut FoldFrame) {
    for c in cp.creases.iter_mut() {
        c.assignment = match c.assignment {
            CreaseAssignment::Mountain => CreaseAssignment::Valley,
            CreaseAssignment::Valley => CreaseAssignment::Mountain,
            other => other,
        };
        c.target_fold_angle = -c.target_fold_angle;
    }
    for a in frame.state.fold_angles.iter_mut() {
        *a = -*a;
    }
}

/// El compuesto clause + variable llega EXACTAMENTE al tope del solver
/// (7 + 3 = 10 = `MAX_FACES_EXACT`) y se certifica entero: clase, local,
/// plano y las 960 = 8 × C(10,3) órdenes de capas. La justificación del
/// conteo es física e independiente: 8 órdenes del clause suelto × 120
/// intercalados de los 3 paneles de la tira (el orden RELATIVO de la tira
/// lo fuerzan las tortilla-tortilla de la costura — cada panel calca el
/// mapa de la cara del clause que continúa). Y la CONTINUIDAD DE SEÑAL se
/// observa, no se impone: en los 960 órdenes, la asignación inducida de
/// cada pliegue de la tira coincide con la del pliegue del clause que
/// continúa, y los tramos de costura (papel continuo) se inducen `Flat`.
#[test]
fn glued_clause_and_variable_is_certified_at_the_cap_and_the_signal_continues() {
    let (clause_cp, clause_frame) = pleat_clause(1, 1.0).expect("construye");
    let (strip_cp, strip_frame) = variable_strip();
    let (cp, frame) = glue_gadgets(
        (&clause_cp, &clause_frame),
        (&strip_cp, &strip_frame),
        GlueSide::East,
        TOL,
    )
    .expect("los bordes calcan: el pegado es estructuralmente válido");

    assert_eq!(cp.faces.len(), MAX_FACES_EXACT, "justo el tope del solver");
    box_pleating_check(&cp, 1.0, TOL).expect("la traslación conserva la rejilla");
    local_flat_foldability_check(&cp, TOL)
        .expect("la señal continúa: M con M y V con V en la costura");
    let flat = flat_state_check(&cp, &frame, TOL).expect("el frame conjugado es plano");

    let orders = enumerate_valid_layer_orders(&cp, &flat).expect("10 caras = tope, no más");
    assert_eq!(orders.len(), 960, "8 del clause × C(10,3) intercalados");

    // Ids en el compuesto: H_inf del clause = 3 (M), H_sup = 6 (V); los
    // pliegues de la tira se anexan tras las 18 creases del clause con
    // sus 3 tramos de costura ya descontados → M de la tira = 18, V = 19.
    // Los tramos de costura del clause son sus creases 11, 12 y 13.
    for cert in &orders {
        let induced = induced_assignment(&cp, &flat, cert).expect("certificado propio");
        assert_eq!(induced[18], induced[3], "la señal H_inf cruza la costura");
        assert_eq!(induced[19], induced[6], "la señal H_sup cruza la costura");
        for seam in [11, 12, 13] {
            assert_eq!(
                induced[seam],
                CreaseAssignment::Flat,
                "papel continuo en la costura"
            );
        }
    }
}

/// La dureza queda donde toca: dos clauses espejados pegan sin error (el
/// espejo hace calcar bordes Y estados plegados), el compuesto pasa
/// clase, local y plano — pero con 14 caras el certificado de capas ya
/// no se intenta: `TooManyFaces`, la NP-hardness de Akitaya et al. hecha
/// frontera de tipo. Componer SUMA caras; el primer compuesto no trivial
/// tras el tope ya está fuera.
#[test]
fn glued_mirrored_clauses_hit_the_declared_hardness_boundary() {
    let (a_cp, a_frame) = pleat_clause(1, 1.0).expect("construye");
    let (b_cp, b_frame) = mirror_x(&a_cp, &a_frame, 4.0);
    let (cp, frame) = glue_gadgets((&a_cp, &a_frame), (&b_cp, &b_frame), GlueSide::East, TOL)
        .expect("el espejo calca el borde este del clause");

    assert_eq!(cp.faces.len(), 14);
    box_pleating_check(&cp, 1.0, TOL).expect("el espejo conserva la rejilla");
    local_flat_foldability_check(&cp, TOL).expect("señal M-M y V-V en la costura");
    let flat = flat_state_check(&cp, &frame, TOL).expect("frame conjugado plano");
    assert!(matches!(
        exact_layer_order(&cp, &flat),
        Err(LayerOrderError::TooManyFaces {
            count: 14,
            limit: MAX_FACES_EXACT
        })
    ));
    assert!(matches!(
        count_valid_layer_orders(&cp, &flat),
        Err(LayerOrderError::TooManyFaces { .. })
    ));
}

/// El contrato de conexión de la reducción, observado: si la señal
/// QUIEBRA en la costura (M continúa como V), el pegado NO falla — la
/// geometría calca — pero `local_flat_foldability_check` señala
/// exactamente los dos vértices de costura donde el pliegue cruza con la
/// asignación rota. Ni un vértice más: el resto de ambos gadgets es
/// localmente válido (la negación completa de un gadget válido es válida).
#[test]
fn glued_signal_mismatch_is_caught_by_the_local_check_at_the_seam() {
    let (a_cp, a_frame) = pleat_clause(1, 1.0).expect("construye");
    let (mut b_cp, mut b_frame) = mirror_x(&a_cp, &a_frame, 4.0);
    negate_assignments(&mut b_cp, &mut b_frame);
    let (cp, _) = glue_gadgets((&a_cp, &a_frame), (&b_cp, &b_frame), GlueSide::East, TOL)
        .expect("negar etiquetas no mueve geometría: el pegado no lo ve");

    match local_flat_foldability_check(&cp, TOL) {
        Err(violations) => {
            let mut got: Vec<_> = violations.iter().map(|v| v.vertex).collect();
            got.sort_unstable();
            got.dedup();
            assert_eq!(
                got,
                vec![5, 7],
                "deben fallar SOLO los dos vértices de costura que cruzan pliegues"
            );
        }
        Ok(()) => panic!("M continuando como V debe romper el check local"),
    }
}

/// Estados plegados que QUIEBRAN en la costura: dos splits apilados al
/// norte calcan bordes (misma anchura), pero la diagonal del split sale
/// con pendiente +1 y la del siguiente entra con −1 — el pliegue no
/// continúa, refleja. La conjugación del frame lo detecta vértice a
/// vértice: `SeamFoldMismatch`, no un compuesto roto en silencio.
/// Encaminar diagonales exige gadgets de giro/espejo — trabajo declarado,
/// no prometido.
#[test]
fn glue_detects_folded_states_that_break_at_the_seam() {
    let (cp, frame) = pleat_split(1, 1.0).expect("construye");
    match glue_gadgets((&cp, &frame), (&cp, &frame), GlueSide::North, TOL) {
        Err(GlueGadgetError::SeamFoldMismatch { position, distance }) => {
            assert_eq!(position, Point2::new(6.0, 6.0));
            assert!((distance - 4.0).abs() <= TOL);
        }
        other => panic!("el quiebre diagonal debe ser SeamFoldMismatch, fue {other:?}"),
    }
}

/// Errores estructurales del pegado, cada uno con su dato: bordes que no
/// calcan vértice a vértice, tolerancia inutilizable, frame fuera del
/// plano y papeles que solo se tocan en un punto.
#[test]
fn glue_rejects_structural_mismatches() {
    let (clause_cp, clause_frame) = pleat_clause(1, 1.0).expect("construye");

    // El borde este del clause tiene vértices en y = 1 y 2 que su borde
    // oeste no tiene: clause contra clause en crudo no calca.
    match glue_gadgets(
        (&clause_cp, &clause_frame),
        (&clause_cp, &clause_frame),
        GlueSide::East,
        TOL,
    ) {
        Err(GlueGadgetError::SeamVertexMismatch { position }) => {
            assert_eq!(position, Point2::new(4.0, 1.0));
        }
        other => panic!("bordes que no calcan deben ser SeamVertexMismatch, fue {other:?}"),
    }

    let (strip_cp, strip_frame) = variable_strip();
    for bad in [f64::NAN, -1.0, f64::INFINITY] {
        assert!(matches!(
            glue_gadgets(
                (&clause_cp, &clause_frame),
                (&strip_cp, &strip_frame),
                GlueSide::East,
                bad,
            ),
            Err(GlueGadgetError::InvalidTolerance { .. })
        ));
    }

    let mut bumped = clause_frame.clone();
    bumped.positions[0].z = 1.0;
    assert!(matches!(
        glue_gadgets(
            (&clause_cp, &bumped),
            (&strip_cp, &strip_frame),
            GlueSide::East,
            TOL,
        ),
        Err(GlueGadgetError::FrameNotFlat { vertex: 0, .. })
    ));

    // Dos triángulos que solo se tocan en la esquina (1, 0): hay pareja
    // de vértice pero ningún tramo de borde compartido — sin costura.
    let triangle = |points: [(f64, f64); 3]| {
        let cp = CreasePattern {
            vertices: points.iter().map(|&(x, y)| vertex(x, y, true)).collect(),
            creases: vec![
                crease(0, 1, CreaseAssignment::Border),
                crease(1, 2, CreaseAssignment::Border),
                crease(2, 0, CreaseAssignment::Border),
            ],
            faces: vec![Face {
                vertices: vec![0, 1, 2],
            }],
        };
        let positions = points
            .iter()
            .map(|&(x, y)| Point3::new(x, y, 0.0))
            .collect();
        (
            cp,
            FoldFrame {
                state: FoldState {
                    fold_angles: vec![0.0; 3],
                },
                positions,
            },
        )
    };
    let (ta_cp, ta_frame) = triangle([(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]);
    let (tb_cp, tb_frame) = triangle([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]);
    assert!(matches!(
        glue_gadgets(
            (&ta_cp, &ta_frame),
            (&tb_cp, &tb_frame),
            GlueSide::East,
            TOL
        ),
        Err(GlueGadgetError::EmptySeam)
    ));
}
