//! Tests de integración de `engine::fold_state::reflected_fold_frame`
//! (Fase 5.5b, eslabón previo a la molécula universal).
//!
//! El ORÁCULO fuerte es el catálogo de gadgets de 5.7b: sus constructores
//! traen el frame derivado FÍSICAMENTE (mapa de plegado cara a cara,
//! verificado a mano en cada gadget). El desarrollo por reflexiones debe
//! reproducir cada uno salvo isometría global — se comprueba con la matriz
//! completa de distancias por pares, que caracteriza la nube de puntos
//! salvo isometría — y además pasar `flat_state_check` y reproducir el
//! CONTEO de órdenes certificado de cada gadget (2, 8, 4, 8).

use engine::box_pleating::{accordion_strip, pleat_clause, pleat_crossover, pleat_split};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::fold_state::{reflected_fold_frame, FoldFrame, ReflectedFrameError};
use engine::layer_order::{count_valid_layer_orders, flat_state_check};
use nalgebra::Point2;

const TOL: f64 = 1e-9;

fn vertex(x: f64, y: f64, boundary: bool) -> Vertex {
    Vertex {
        position: Point2::new(x, y),
        is_boundary: boundary,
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

/// Libro de dos caras: el caso que se comprueba A MANO. La crease vertical
/// x=1 es valle; la cara derecha se refleja sobre la izquierda.
fn book_fold() -> CreasePattern {
    CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0, true),
            vertex(1.0, 0.0, true),
            vertex(2.0, 0.0, true),
            vertex(2.0, 1.0, true),
            vertex(1.0, 1.0, true),
            vertex(0.0, 1.0, true),
        ],
        creases: vec![
            crease(1, 4, CreaseAssignment::Valley, std::f64::consts::PI),
            crease(0, 1, CreaseAssignment::Border, 0.0),
            crease(1, 2, CreaseAssignment::Border, 0.0),
            crease(2, 3, CreaseAssignment::Border, 0.0),
            crease(3, 4, CreaseAssignment::Border, 0.0),
            crease(4, 5, CreaseAssignment::Border, 0.0),
            crease(5, 0, CreaseAssignment::Border, 0.0),
        ],
        faces: vec![
            Face {
                vertices: vec![0, 1, 4, 5],
            },
            Face {
                vertices: vec![1, 2, 3, 4],
            },
        ],
    }
}

#[test]
fn book_fold_develops_to_the_hand_computed_positions() {
    let cp = book_fold();
    let frame = reflected_fold_frame(&cp, TOL).expect("el libro cierra");
    // Cara 0 quieta; la cara 1 reflejada en x=1: (2,y)→(0,y).
    let expected = [
        (0.0, 0.0),
        (1.0, 0.0),
        (0.0, 0.0),
        (0.0, 1.0),
        (1.0, 1.0),
        (0.0, 1.0),
    ];
    for (v, &(x, y)) in expected.iter().enumerate() {
        let p = frame.positions[v];
        assert!(
            (p.x - x).abs() <= TOL && (p.y - y).abs() <= TOL && p.z == 0.0,
            "vértice {v}: esperaba ({x}, {y}), llegó ({}, {})",
            p.x,
            p.y
        );
    }
    // Contrato posicional de fold_angles.
    assert_eq!(frame.state.fold_angles.len(), cp.creases.len());
    assert_eq!(frame.state.fold_angles[0], std::f64::consts::PI);
}

/// Las dos nubes de posiciones plegadas coinciden salvo isometría global:
/// la matriz completa de distancias por pares lo caracteriza.
fn assert_isometric(derived: &FoldFrame, constructed: &FoldFrame) {
    assert_eq!(derived.positions.len(), constructed.positions.len());
    let n = derived.positions.len();
    for i in 0..n {
        for j in (i + 1)..n {
            let da = (derived.positions[i] - derived.positions[j]).norm();
            let db = (constructed.positions[i] - constructed.positions[j]).norm();
            assert!(
                (da - db).abs() <= 1e-9,
                "distancia {i}-{j}: derivada {da}, constructor {db}"
            );
        }
    }
}

/// El catálogo entero de 5.7b como oráculo: el frame de cada constructor
/// está derivado del plegado físico y verificado a mano; el desarrollo por
/// reflexiones debe reproducirlo salvo isometría, pasar la puerta de estado
/// plano y dar EXACTAMENTE el conteo de órdenes ya certificado del gadget.
#[test]
fn the_gadget_catalog_is_the_oracle_of_the_reflected_frame() {
    let cases: Vec<(&str, CreasePattern, FoldFrame, usize)> = {
        // Las MISMAS instancias cuyos conteos certificó box_pleating_test:
        // con anchuras uniformes los solapados degeneran (lección de la
        // espiral de 5.6: sin solape estricto ninguna condición dispara) y
        // el conteo sería otro.
        let (acc_cp, acc_frame) = accordion_strip(&[2, 1, 3], 2, 0.5).expect("construye");
        let (cross_cp, cross_frame) =
            pleat_crossover([2, 1, 3], [2, 1, 3], 0.5).expect("construye");
        let (split_cp, split_frame) = pleat_split(1, 0.5).expect("construye");
        let (clause_cp, clause_frame) = pleat_clause(1, 1.0).expect("construye");
        vec![
            ("accordion", acc_cp, acc_frame, 2),
            ("crossover", cross_cp, cross_frame, 8),
            ("split", split_cp, split_frame, 4),
            ("clause", clause_cp, clause_frame, 8),
        ]
    };
    for (name, cp, constructed, expected_orders) in cases {
        let derived = reflected_fold_frame(&cp, TOL)
            .unwrap_or_else(|e| panic!("{name}: el desarrollo debe cerrar, llegó {e:?}"));
        assert_isometric(&derived, &constructed);
        let flat = flat_state_check(&cp, &derived, TOL)
            .unwrap_or_else(|e| panic!("{name}: el frame derivado debe ser plano, llegó {e:?}"));
        assert_eq!(
            count_valid_layer_orders(&cp, &flat).expect("caras ≤ tope"),
            expected_orders,
            "{name}: el conteo certificado del gadget no depende de qué frame lo produjo"
        );
    }
}

/// Cuadrado con las dos diagonales (waterbomb de 4 caras): el ciclo de
/// caras alrededor del centro cierra (cuatro reflexiones sobre dos rectas
/// = identidad). Quitar UN pliegue del ciclo rompe la relación de plegado
/// en alguna crease — y este caso es EL contraejemplo que motivó verificar
/// mapas y no vértices: las dos mitades de cada diagonal comparten recta,
/// así que existe un desarrollo cuyos VÉRTICES cierran todos (el pliegue
/// simple por la diagonal entera, con la crease discrepante sin plegar
/// porque sus extremos caen sobre la recta). El error debe ser
/// `FoldMismatch`, no un frame que contradice su asignación en silencio.
#[test]
fn a_broken_cycle_is_a_fold_mismatch_not_a_silent_frame() {
    let diagonal_square = |missing: Option<usize>| {
        let mut assignments = [
            CreaseAssignment::Mountain,
            CreaseAssignment::Valley,
            CreaseAssignment::Mountain,
            CreaseAssignment::Valley,
        ];
        if let Some(k) = missing {
            assignments[k] = CreaseAssignment::Flat;
        }
        CreasePattern {
            vertices: vec![
                vertex(0.0, 0.0, true),
                vertex(1.0, 0.0, true),
                vertex(1.0, 1.0, true),
                vertex(0.0, 1.0, true),
                vertex(0.5, 0.5, false),
            ],
            creases: vec![
                crease(0, 4, assignments[0], 0.0),
                crease(1, 4, assignments[1], 0.0),
                crease(2, 4, assignments[2], 0.0),
                crease(3, 4, assignments[3], 0.0),
                crease(0, 1, CreaseAssignment::Border, 0.0),
                crease(1, 2, CreaseAssignment::Border, 0.0),
                crease(2, 3, CreaseAssignment::Border, 0.0),
                crease(3, 0, CreaseAssignment::Border, 0.0),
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
    };
    reflected_fold_frame(&diagonal_square(None), TOL).expect("el ciclo completo cierra");
    for k in 0..4 {
        match reflected_fold_frame(&diagonal_square(Some(k)), TOL) {
            Err(ReflectedFrameError::FoldMismatch { crease, .. }) => {
                assert!(crease < 4, "la relación rota es de un pliegue interior");
            }
            other => panic!("con el pliegue {k} quitado el ciclo no cierra, llegó {other:?}"),
        }
    }
}

#[test]
fn structural_errors_name_their_cause() {
    // Tolerancia inutilizable.
    for bad in [f64::NAN, -1.0, f64::INFINITY] {
        assert!(matches!(
            reflected_fold_frame(&book_fold(), bad),
            Err(ReflectedFrameError::InvalidTolerance { .. })
        ));
    }

    // Sin caras.
    let mut no_faces = book_fold();
    no_faces.faces.clear();
    assert!(matches!(
        reflected_fold_frame(&no_faces, TOL),
        Err(ReflectedFrameError::NoFaces)
    ));

    // Arista de cara sin crease que la respalde.
    let mut missing_crease = book_fold();
    missing_crease.creases.remove(3); // borde (2,3)
    assert!(matches!(
        reflected_fold_frame(&missing_crease, TOL),
        Err(ReflectedFrameError::FaceEdgeWithoutCrease { face: 1, .. })
    ));

    // Vértice fuera de rango.
    let mut out_of_range = book_fold();
    out_of_range.faces[1].vertices[1] = 99;
    assert!(matches!(
        reflected_fold_frame(&out_of_range, TOL),
        Err(ReflectedFrameError::VertexOutOfRange { vertex: 99 })
    ));

    // Dos triángulos sin crease compartida: desarrollo imposible.
    let disconnected = CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0, true),
            vertex(1.0, 0.0, true),
            vertex(0.0, 1.0, true),
            vertex(3.0, 0.0, true),
            vertex(4.0, 0.0, true),
            vertex(3.0, 1.0, true),
        ],
        creases: vec![
            crease(0, 1, CreaseAssignment::Border, 0.0),
            crease(1, 2, CreaseAssignment::Border, 0.0),
            crease(2, 0, CreaseAssignment::Border, 0.0),
            crease(3, 4, CreaseAssignment::Border, 0.0),
            crease(4, 5, CreaseAssignment::Border, 0.0),
            crease(5, 3, CreaseAssignment::Border, 0.0),
        ],
        faces: vec![
            Face {
                vertices: vec![0, 1, 2],
            },
            Face {
                vertices: vec![3, 4, 5],
            },
        ],
    };
    assert!(matches!(
        reflected_fold_frame(&disconnected, TOL),
        Err(ReflectedFrameError::DisconnectedFaces {
            reached: 1,
            total: 2
        })
    ));

    // Crease plegada degenerada (extremos coincidentes) COMPARTIDA por dos
    // caras: la reflexión que el desarrollo necesita no tiene recta.
    let degenerate = CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0, true),
            vertex(1.0, 0.0, true),
            vertex(1.0, 0.0, true),
            vertex(2.0, 0.0, true),
        ],
        creases: vec![
            crease(0, 1, CreaseAssignment::Border, 0.0),
            crease(2, 0, CreaseAssignment::Border, 0.0),
            crease(1, 2, CreaseAssignment::Mountain, 0.0),
            crease(2, 3, CreaseAssignment::Border, 0.0),
            crease(3, 1, CreaseAssignment::Border, 0.0),
        ],
        faces: vec![
            Face {
                vertices: vec![0, 1, 2],
            },
            Face {
                vertices: vec![2, 1, 3],
            },
        ],
    };
    assert!(matches!(
        reflected_fold_frame(&degenerate, TOL),
        Err(ReflectedFrameError::DegenerateCrease { crease: 2 })
    ));
}
