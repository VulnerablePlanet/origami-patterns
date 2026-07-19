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
    accordion_strip, box_pleating_check, pleat_crossover, pleat_split, BoxPleatingError,
    BoxPleatingViolation, CrossoverGadgetError, SplitGadgetError, StripGadgetError,
};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_fold::local_flat_foldability_check;
use engine::layer_order::{
    count_valid_layer_orders, exact_layer_order, flat_state_check, LayerOrderError, MAX_FACES_EXACT,
};
use nalgebra::Point2;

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
