//! Tests de integración de `engine::layer_order` (Fase 5.6).
//!
//! El fixture central es una tira enrollada en ESPIRAL (3 paneles de anchos
//! DISTINTOS): con paneles iguales todo se toca solo por bordes y ninguna
//! condición dispara; los anchos distintos fuerzan solapes estrictos y la
//! respuesta física es conocida — exactamente 2 órdenes válidos (el apilado
//! del enrollado y su volteo). Los conteos por condición aislada (16/64,
//! 4/8, 2/4 de flat-folder) se contrastan en los tests unitarios del módulo.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::fold_state::{FoldFrame, FoldState};
use engine::layer_order::{
    approximate_layer_order, count_valid_layer_orders, exact_layer_order, flat_state_check,
    LayerOrderError, NotFlatReason, MAX_FACES_EXACT,
};
use nalgebra::{Point2, Point3};
use std::f64::consts::PI;

const TOL: f64 = 1e-9;

fn vertex(x: f64, y: f64) -> Vertex {
    Vertex {
        position: Point2::new(x, y),
        is_boundary: true,
    }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment, angle: f64) -> Crease {
    Crease {
        v0,
        v1,
        assignment,
        target_fold_angle: angle,
    }
}

/// Tira [0,3]×[0,1] con pliegues en x=1 (valle) y x=1.5 (montaña):
/// paneles A=[0,1], B=[1,1.5], C=[1.5,3].
///
/// Plegada plana, B se refleja sobre [0.5,1] y C cae sobre [0.5,2]
/// (sobresale a la derecha): el interior de C atraviesa la crease A|B y el
/// interior de A atraviesa la crease B|C. Todos los vértices son de borde
/// (tira): las condiciones locales pasan trivialmente y lo que se testea
/// es EXACTAMENTE la maquinaria de capas.
fn spiral_strip() -> CreasePattern {
    CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0), // v0
            vertex(1.0, 0.0), // v1
            vertex(1.5, 0.0), // v2
            vertex(3.0, 0.0), // v3
            vertex(0.0, 1.0), // v4
            vertex(1.0, 1.0), // v5
            vertex(1.5, 1.0), // v6
            vertex(3.0, 1.0), // v7
        ],
        creases: vec![
            crease(1, 5, CreaseAssignment::Valley, PI),
            crease(2, 6, CreaseAssignment::Mountain, -PI),
            // Borde del papel (una sola cara adyacente: no clasifican).
            crease(0, 1, CreaseAssignment::Border, 0.0),
            crease(1, 2, CreaseAssignment::Border, 0.0),
            crease(2, 3, CreaseAssignment::Border, 0.0),
            crease(3, 7, CreaseAssignment::Border, 0.0),
            crease(7, 6, CreaseAssignment::Border, 0.0),
            crease(6, 5, CreaseAssignment::Border, 0.0),
            crease(5, 4, CreaseAssignment::Border, 0.0),
            crease(4, 0, CreaseAssignment::Border, 0.0),
        ],
        faces: vec![
            Face {
                vertices: vec![0, 1, 5, 4], // A
            },
            Face {
                vertices: vec![1, 2, 6, 5], // B
            },
            Face {
                vertices: vec![2, 3, 7, 6], // C
            },
        ],
    }
}

/// Estado plano del enrollado: A identidad, B reflejada en x=1 (x → 2−x),
/// C compuesta por ambos pliegues (x → x−1). Los vértices compartidos son
/// consistentes bajo ambos mapas (isometría por trozos de verdad).
fn spiral_flat_frame() -> FoldFrame {
    let flat_x = [0.0, 1.0, 0.5, 2.0, 0.0, 1.0, 0.5, 2.0];
    let flat_y = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    FoldFrame {
        state: FoldState {
            fold_angles: vec![PI, -PI, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        },
        positions: (0..8)
            .map(|i| Point3::new(flat_x[i], flat_y[i], 0.0))
            .collect(),
    }
}

// ===========================================================================
// La espiral: puerta + exacto + conteo
// ===========================================================================

#[test]
fn spiral_roll_has_exactly_two_layer_orders() {
    let cp = spiral_strip();
    let frame = spiral_flat_frame();
    let flat = flat_state_check(&cp, &frame, TOL).expect("el enrollado ES un estado plano");
    // La respuesta física: el apilado del enrollado y su volteo, nada más.
    assert_eq!(count_valid_layer_orders(&cp, &flat).unwrap(), 2);
}

#[test]
fn spiral_roll_certificate_is_the_roll_stacking() {
    let cp = spiral_strip();
    let frame = spiral_flat_frame();
    let flat = flat_state_check(&cp, &frame, TOL).unwrap();
    let cert = exact_layer_order(&cp, &flat).expect("existe orden válido");
    // Determinista: el primer orden lexicográfico válido es A(0), B(1), C(2)
    // de abajo hacia arriba — el apilado del enrollado.
    assert_eq!(cert.layer_of_face, vec![0, 1, 2]);
    // El certificado es una permutación de 0..n (orden TOTAL, sin huecos).
    let mut layers = cert.layer_of_face.clone();
    layers.sort_unstable();
    assert_eq!(layers, vec![0, 1, 2]);
}

#[test]
fn spiral_certificate_respects_no_crossing_by_inspection() {
    // Inspección directa de las dos prohibiciones físicas del enrollado
    // sobre el certificado: C nunca entre A y B; A nunca entre B y C.
    let cp = spiral_strip();
    let frame = spiral_flat_frame();
    let flat = flat_state_check(&cp, &frame, TOL).unwrap();
    let cert = exact_layer_order(&cp, &flat).unwrap();
    let l = &cert.layer_of_face;
    let between = |x: usize, lo: usize, hi: usize| {
        let (a, b) = (l[lo].min(l[hi]), l[lo].max(l[hi]));
        a < l[x] && l[x] < b
    };
    assert!(!between(2, 0, 1), "C atravesaría la crease A|B");
    assert!(!between(0, 1, 2), "A atravesaría la crease B|C");
}

// ===========================================================================
// La puerta: qué rechaza y cómo explica
// ===========================================================================

#[test]
fn flat_state_check_rejects_non_coplanar_frame() {
    let cp = spiral_strip();
    let mut frame = spiral_flat_frame();
    // Panel C levantado: el frame deja de ser plano.
    frame.positions[3].z = 0.7;
    frame.positions[7].z = 0.7;
    match flat_state_check(&cp, &frame, TOL) {
        Err(LayerOrderError::NotFlatState {
            reason: NotFlatReason::NotCoplanar { .. },
        }) => {}
        other => panic!("esperaba NotCoplanar, llegó {other:?}"),
    }
}

#[test]
fn flat_state_check_rejects_position_count_mismatch() {
    let cp = spiral_strip();
    let mut frame = spiral_flat_frame();
    frame.positions.pop();
    match flat_state_check(&cp, &frame, TOL) {
        Err(LayerOrderError::NotFlatState {
            reason:
                NotFlatReason::PositionCountMismatch {
                    positions: 7,
                    vertices: 8,
                },
        }) => {}
        other => panic!("esperaba PositionCountMismatch, llegó {other:?}"),
    }
}

#[test]
fn flat_state_check_rejects_non_finite_positions() {
    let cp = spiral_strip();
    let mut frame = spiral_flat_frame();
    frame.positions[2].x = f64::NAN;
    match flat_state_check(&cp, &frame, TOL) {
        Err(LayerOrderError::NotFlatState {
            reason: NotFlatReason::NonFinitePosition { vertex: 2 },
        }) => {}
        other => panic!("esperaba NonFinitePosition, llegó {other:?}"),
    }
}

// ===========================================================================
// El tope declarado
// ===========================================================================

/// Tira sin plegar de `n` paneles: estado plano trivial (posiciones = papel).
fn unfolded_strip(n: usize) -> (CreasePattern, FoldFrame) {
    let mut vertices = Vec::new();
    for i in 0..=n {
        vertices.push(vertex(i as f64, 0.0));
    }
    for i in 0..=n {
        vertices.push(vertex(i as f64, 1.0));
    }
    let top = n + 1; // offset de la fila superior
    let mut creases = Vec::new();
    for i in 1..n {
        creases.push(crease(i, top + i, CreaseAssignment::Mountain, -PI));
    }
    let faces = (0..n)
        .map(|i| Face {
            vertices: vec![i, i + 1, top + i + 1, top + i],
        })
        .collect();
    let positions = vertices
        .iter()
        .map(|v: &Vertex| Point3::new(v.position.x, v.position.y, 0.0))
        .collect();
    (
        CreasePattern {
            vertices,
            creases,
            faces,
        },
        FoldFrame {
            state: FoldState {
                fold_angles: vec![0.0; n.saturating_sub(1)],
            },
            positions,
        },
    )
}

#[test]
fn too_many_faces_is_an_error_not_a_hang() {
    let (cp, frame) = unfolded_strip(MAX_FACES_EXACT + 1);
    let flat = flat_state_check(&cp, &frame, TOL).expect("papel sin plegar es plano");
    match exact_layer_order(&cp, &flat) {
        Err(LayerOrderError::TooManyFaces { count, limit }) => {
            assert_eq!(count, MAX_FACES_EXACT + 1);
            assert_eq!(limit, MAX_FACES_EXACT);
        }
        other => panic!("esperaba TooManyFaces, llegó {other:?}"),
    }
    match count_valid_layer_orders(&cp, &flat) {
        Err(LayerOrderError::TooManyFaces { .. }) => {}
        other => panic!("esperaba TooManyFaces, llegó {other:?}"),
    }
}

// ===========================================================================
// Sin plegar: las creases son tortillas y nada restringe
// ===========================================================================

#[test]
fn unfolded_strip_leaves_all_orders_valid() {
    // Dos paneles lado a lado sin solapar: la crease intermedia es una
    // tortilla (lados opuestos) y no hay pareja colineal — 2! = 2 órdenes.
    let (cp, frame) = unfolded_strip(2);
    let flat = flat_state_check(&cp, &frame, TOL).unwrap();
    assert_eq!(count_valid_layer_orders(&cp, &flat).unwrap(), 2);
    // Y el certificado existe y es determinista (identidad lexicográfica).
    let cert = exact_layer_order(&cp, &flat).unwrap();
    assert_eq!(cert.layer_of_face, vec![0, 1]);
}

// ===========================================================================
// El aproximado: siempre responde, nunca certifica
// ===========================================================================

#[test]
fn approximate_answers_even_for_non_flat_frames() {
    let cp = spiral_strip();
    let mut frame = spiral_flat_frame();
    // Frame doblado en pleno vuelo (no plano): el aproximado responde igual.
    frame.positions[3].z = 0.7;
    frame.positions[7].z = 0.7;
    let order = approximate_layer_order(&cp, &frame);
    let mut sorted = order.face_order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, vec![0, 1, 2], "una capa por cara, sin huecos");
    // Determinista: misma entrada, misma salida.
    assert_eq!(order, approximate_layer_order(&cp, &frame));
}

#[test]
fn approximate_orders_flat_stack_by_face_id_on_ties() {
    // En el estado plano todas las profundidades empatan (mismo plano):
    // el desempate declarado es FaceId ascendente.
    let cp = spiral_strip();
    let frame = spiral_flat_frame();
    let order = approximate_layer_order(&cp, &frame);
    assert_eq!(order.face_order, vec![0, 1, 2]);
}
