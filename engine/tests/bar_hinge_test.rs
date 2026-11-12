//! Tests del solver barra-bisagra con cierre de lazos. Contrato de las
//! tareas 0.5 y 0.6 (#1). Invariantes duros: cierre de lazos = identidad y
//! conservación de longitudes de barra en TODOS los frames aceptados.

use engine::analytic::collinear_from_zigzag;
use engine::bar_hinge::{
    bar_hinge_solve, rigid_blocking_vertices, vertex_loop_closure_residual, BarHingeConfig,
    RigidFoldError,
};
use engine::cp::{CreaseId, CreasePattern, VertexId};

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");
const SINGLE_VERTEX_MIURA: &str = include_str!("fixtures/single_vertex_miura.json");

/// El Miura-ori es rígidamente plegable con exactamente 1 GDL: el solver
/// completa la trayectoria de plano a plegado y reporta dof == 1.
#[test]
fn miura_folds_rigidly_with_single_dof() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj =
        bar_hinge_solve(&cp, &BarHingeConfig::default()).expect("Miura es rígidamente plegable");
    assert_eq!(traj.dof, 1);
    assert!(traj.frames.len() >= 2);
}

/// Clasifica las creases de pliegue incidentes al vértice `v` en colineales
/// (con pareja antipodal) y zigzag, devolviendo además el ángulo sectorial
/// pequeño `beta`. Espeja la geometría del módulo `analytic`.
fn classify_star(cp: &CreasePattern, v: VertexId) -> (f64, Vec<CreaseId>, Vec<CreaseId>) {
    let beta = cp.sector_angles(v).iter().cloned().fold(f64::INFINITY, f64::min);
    let star = cp.vertex_star(v);
    let dir = |c: CreaseId| {
        let crease = &cp.creases[c];
        let other = if crease.v0 == v { crease.v1 } else { crease.v0 };
        (cp.vertices[other].position - cp.vertices[v].position).normalize()
    };
    let fold_star: Vec<CreaseId> =
        star.iter().cloned().filter(|&c| cp.creases[c].assignment.is_fold()).collect();
    let mut collinear = Vec::new();
    let mut zigzag = Vec::new();
    for &c in &fold_star {
        let dc = dir(c);
        let has_antipode = fold_star.iter().any(|&e| e != c && dc.dot(&dir(e)) < -1.0 + 1e-9);
        if has_antipode {
            collinear.push(c);
        } else {
            zigzag.push(c);
        }
    }
    (beta, collinear, zigzag)
}

/// Relación analítica del vértice grado 4 (Huffman/Tachi): comparar los ángulos
/// diédricos de la trayectoria contra la fórmula cerrada, frame a frame, con
/// tolerancia 1e-6. Usa single_vertex_miura.json.
///
/// En cada frame, tomando el ángulo de una crease zigzag como conductor:
/// - la otra zigzag comparte valor exacto;
/// - las dos colineales cumplen `tan(rho_col/2) = ±cos(beta)·tan(rho_zig/2)`
///   con magnitudes iguales y signos opuestos.
#[test]
fn single_vertex_matches_analytic_relation() {
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let v = cp.interior_vertices().next().expect("un vértice interior");
    let (beta, collinear, zigzag) = classify_star(&cp, v);
    assert_eq!(collinear.len(), 2, "un par colineal");
    assert_eq!(zigzag.len(), 2, "un par zigzag");

    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default())
        .expect("vértice grado 4 rígidamente plegable");

    const TOL: f64 = 1e-6;
    for frame in &traj.frames {
        let angle = |c: CreaseId| frame.state.fold_angles[c];
        let rho_zig = angle(zigzag[0]);

        // Las dos creases zigzag comparten valor.
        assert!((angle(zigzag[1]) - rho_zig).abs() < TOL);

        // Magnitud colineal esperada por la relación cerrada.
        let rho_col = collinear_from_zigzag(beta, rho_zig);
        let (c0, c1) = (angle(collinear[0]), angle(collinear[1]));
        // Igual magnitud, signo opuesto.
        assert!((c0.abs() - rho_col.abs()).abs() < TOL);
        assert!((c1.abs() - rho_col.abs()).abs() < TOL);
        assert!((c0 + c1).abs() < TOL);
    }
}

/// Invariante duro: producto de rotaciones alrededor de cada vértice interior
/// = identidad (residuo < 1e-9) en todos los frames aceptados.
#[test]
fn loop_closure_residual_is_identity_on_every_frame() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    // Por cada frame y cada vértice interior, el producto de rotaciones del lazo
    // debe ser la identidad: ‖M − I‖ < 1e-9.
    for frame in &traj.frames {
        for v in cp.interior_vertices() {
            let residual = vertex_loop_closure_residual(&cp, v, &frame.state.fold_angles);
            assert!(residual < 1e-9, "cierre de lazo en vértice {v}: residuo {residual:e}");
        }
    }
}

/// Conservación de longitudes de barra (< 1e-9 relativo) en cada frame:
/// la rigidez de los paneles es la garantía central del modelo.
#[test]
fn bar_lengths_are_conserved() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    for frame in &traj.frames {
        for crease in &cp.creases {
            let rest = (cp.vertices[crease.v1].position - cp.vertices[crease.v0].position).norm();
            let len = (frame.positions[crease.v1] - frame.positions[crease.v0]).norm();
            assert!(((len - rest) / rest).abs() < 1e-9);
        }
    }
}

/// Regresión: la conservación de longitudes debe cumplirse en AMBAS ramas de
/// plegado (fixture y su espejo con todos los targets negados). La rama espejo
/// detectó un bug de signo en la reconstrucción BFS: el ángulo diédrico
/// aplicado depende del lado de la cara hija respecto a la crease dirigida.
#[test]
fn both_branches_conserve_bar_lengths() {
    let max_error = |cp: &CreasePattern| -> f64 {
        let traj = bar_hinge_solve(cp, &BarHingeConfig::default()).unwrap();
        let mut worst = 0.0f64;
        for frame in &traj.frames {
            for crease in &cp.creases {
                let rest =
                    (cp.vertices[crease.v1].position - cp.vertices[crease.v0].position).norm();
                let len = (frame.positions[crease.v1] - frame.positions[crease.v0]).norm();
                worst = worst.max(((len - rest) / rest).abs());
            }
        }
        worst
    };
    for (name, json) in [("miura_3x3", MIURA_3X3), ("single_vertex", SINGLE_VERTEX_MIURA)] {
        let cp = CreasePattern::from_json_str(json).unwrap();
        let mut mirror = cp.clone();
        for c in &mut mirror.creases {
            c.target_fold_angle = -c.target_fold_angle;
        }
        let (e_direct, e_mirror) = (max_error(&cp), max_error(&mirror));
        assert!(e_direct < 1e-9, "{name} rama directa: {e_direct:e}");
        assert!(e_mirror < 1e-9, "{name} rama espejo: {e_mirror:e}");
    }
}

/// Negativo: un CP plano-plegable pero NO rígidamente plegable (exige flexión
/// de panel) debe rechazarse con un error explícito.
#[test]
fn non_rigidly_foldable_pattern_is_rejected() {
    // Vértice grado 4 cuyos sectores NO permiten cerrar el lazo bajo plegado
    // finito (exigiría flexión de panel): el cierre de lazos diverge.
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let err = bar_hinge_solve(&cp, &BarHingeConfig::default())
        .expect_err("el patrón no es rígidamente plegable");
    assert!(
        matches!(err, RigidFoldError::LoopClosureDiverged { .. }),
        "se esperaba LoopClosureDiverged, se obtuvo {err:?}"
    );
}

/// REGRESIÓN (8.10): una hoja SIN PLIEGUES tumbaba la aplicación entera.
///
/// Sin creases plegables no hay variables, así que el Gram del Jacobiano es una
/// matriz 0×0 y nalgebra hace panic («Cannot compute the SVD of an empty
/// matrix»). En wasm eso no es un error recuperable: aborta el módulo y la
/// página se queda muerta. Y la entrada que lo provocaba era la más inocente
/// posible — abrir la app y pulsar «Simular en 3D».
///
/// El contrato es que devuelva un ERROR TIPADO que nombra la causa, no que
/// «funcione»: una hoja en blanco efectivamente no tiene nada que plegar.
#[test]
fn a_blank_sheet_is_refused_by_name_instead_of_crashing() {
    // Cuatro esquinas de frontera y ni un solo pliegue: el papel recién abierto.
    let cp = CreasePattern {
        vertices: [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .into_iter()
            .map(|(x, y)| engine::cp::Vertex {
                position: nalgebra::Point2::new(x, y),
                is_boundary: true,
            })
            .collect(),
        creases: Vec::new(),
        faces: Vec::new(),
    };

    let err = bar_hinge_solve(&cp, &BarHingeConfig::default())
        .expect_err("una hoja en blanco no es un mecanismo");

    assert!(
        matches!(err, RigidFoldError::NoFoldCreases),
        "se esperaba NoFoldCreases, se obtuvo {err:?}"
    );
}

/// Hoja con un vértice INTERIOR en (0.5, 0.5) del que salen los pliegues dados
/// (cada uno termina en su propio vértice de borde, en `puntas`). Sin caras:
/// `rigid_blocking_vertices` solo mira la estrella del vértice.
fn star_cp(puntas: &[(f64, f64)]) -> CreasePattern {
    use engine::cp::{Crease, CreaseAssignment, Vertex};
    let mut vertices =
        vec![Vertex { position: nalgebra::Point2::new(0.5, 0.5), is_boundary: false }];
    let mut creases = Vec::new();
    for (i, &(x, y)) in puntas.iter().enumerate() {
        vertices.push(Vertex { position: nalgebra::Point2::new(x, y), is_boundary: true });
        creases.push(Crease {
            v0: 0,
            v1: i + 1,
            assignment: if i % 2 == 0 {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            },
            target_fold_angle: 0.0,
        });
    }
    CreasePattern { vertices, creases, faces: Vec::new() }
}

/// El caso del Bookman: dos pliegues EN ANGULO (una V) en un vertice interior
/// no giran. Hay que devolver ese vertice, con su posicion en el papel.
#[test]
fn a_degree_two_vertex_with_creases_at_an_angle_blocks() {
    let cp = star_cp(&[(0.0, 0.0), (1.0, 0.0)]);
    assert_eq!(rigid_blocking_vertices(&cp), vec![0]);
}

/// Dos pliegues que forman UNA RECTA si giran (cruzan recto): no bloquean.
#[test]
fn a_degree_two_vertex_with_a_straight_line_does_not_block() {
    let cp = star_cp(&[(0.0, 0.5), (1.0, 0.5)]);
    assert!(rigid_blocking_vertices(&cp).is_empty());
}

/// Tres pliegues en tres direcciones distintas (sin ningun par colineal): lo
/// que el aviso describe como «no gira».
#[test]
fn a_degree_three_vertex_with_three_distinct_directions_blocks() {
    let cp = star_cp(&[(1.0, 0.5), (0.0, 1.0), (0.0, 0.0)]);
    assert_eq!(rigid_blocking_vertices(&cp), vec![0]);
}

/// Una T (dos colineales y uno suelto) SI gira por la recta: no se acusa.
#[test]
fn a_degree_three_vertex_with_a_collinear_pair_does_not_block() {
    let cp = star_cp(&[(0.0, 0.5), (1.0, 0.5), (0.5, 1.0)]);
    assert!(rigid_blocking_vertices(&cp).is_empty());
}

/// Un vertice de borde nunca bloquea (no es interior), y los de grado 4 no son
/// de este criterio.
#[test]
fn boundary_and_degree_four_vertices_are_not_blockers() {
    let mut cp = star_cp(&[(0.0, 0.0), (1.0, 0.0)]);
    cp.vertices[0].is_boundary = true;
    assert!(rigid_blocking_vertices(&cp).is_empty());
    let cp4 = star_cp(&[(1.0, 0.5), (0.5, 1.0), (0.0, 0.5), (0.5, 0.0)]);
    assert!(rigid_blocking_vertices(&cp4).is_empty());
}

/// El Miura 3x3 pliega rigido: ningun vertice suyo bloquea.
#[test]
fn miura_has_no_blockers() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    assert!(rigid_blocking_vertices(&cp).is_empty());
}
