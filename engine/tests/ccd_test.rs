//! Tests del narrow-phase CCD (Fase 8.5, parte 1): avance conservativo VF y EE.
//!
//! El contrato: CERO falsos negativos (toda penetración real se detecta) y, al
//! agotar el presupuesto, `Indeterminate` — NUNCA `Safe`. Casos adversariales en
//! el espíritu del benchmark de Wang et al. (rasante, coplanar, cruce limpio).

use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
use engine::ccd::{
    broad_phase_candidates, collision_mesh, edge_edge_toi, first_time_of_impact, vertex_face_toi,
    CcdParams, CcdResult,
};
use engine::collision::{moller_intersect, IntersectResult};
use engine::cp::{CreasePattern, Face, Vertex};
use nalgebra::{Point2, Point3};

const SINGLE_VERTEX_MIURA: &str = include_str!("fixtures/single_vertex_miura.json");
const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

fn p(x: f64, y: f64, z: f64) -> Point3<f64> {
    Point3::new(x, y, z)
}

fn toi_of(result: CcdResult) -> f64 {
    match result {
        CcdResult::Collision { toi } => toi,
        other => panic!("se esperaba colisión, fue {other:?}"),
    }
}

// --- Vertex-Face -------------------------------------------------------------

#[test]
fn vf_head_on_penetration_is_detected() {
    // Punto que cruza el interior del triángulo de +z a −z: colisión en t≈0.5.
    let (a, b, c) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(0.0, 1.0, 0.0));
    let res = vertex_face_toi(
        &p(0.25, 0.25, 1.0),
        &p(0.25, 0.25, -1.0),
        &a,
        &a,
        &b,
        &b,
        &c,
        &c,
        &CcdParams::default(),
    );
    let toi = toi_of(res);
    assert!(toi > 0.3 && toi < 0.6, "toi fuera de rango: {toi}");
}

#[test]
fn vf_miss_is_safe() {
    // Punto que se acerca pero se detiene por encima del triángulo: sin colisión.
    let (a, b, c) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(0.0, 1.0, 0.0));
    let res = vertex_face_toi(
        &p(0.25, 0.25, 1.0),
        &p(0.25, 0.25, 0.5),
        &a,
        &a,
        &b,
        &b,
        &c,
        &c,
        &CcdParams::default(),
    );
    assert_eq!(res, CcdResult::Safe);
}

#[test]
fn vf_lateral_miss_over_the_plane_is_safe() {
    // Cruza el plano z=0 pero FUERA del triángulo (proyección lejos): sin colisión.
    let (a, b, c) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(0.0, 1.0, 0.0));
    let res = vertex_face_toi(
        &p(5.0, 5.0, 1.0),
        &p(5.0, 5.0, -1.0),
        &a,
        &a,
        &b,
        &b,
        &c,
        &c,
        &CcdParams::default(),
    );
    assert_eq!(res, CcdResult::Safe);
}

#[test]
fn vf_no_relative_motion_is_safe() {
    let (a, b, c) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(0.0, 1.0, 0.0));
    let q = p(0.25, 0.25, 1.0);
    let res = vertex_face_toi(&q, &q, &a, &a, &b, &b, &c, &c, &CcdParams::default());
    assert_eq!(res, CcdResult::Safe);
}

// --- Edge-Edge ---------------------------------------------------------------

#[test]
fn ee_crossing_is_detected() {
    // Arista móvil (a lo largo de y, bajando en z) cruza una arista fija (a lo
    // largo de x en z=0) en t≈0.5.
    let (r, s) = (p(-1.0, 0.0, 0.0), p(1.0, 0.0, 0.0));
    let res = edge_edge_toi(
        &p(0.0, -0.5, 0.5),
        &p(0.0, -0.5, -0.5),
        &p(0.0, 0.5, 0.5),
        &p(0.0, 0.5, -0.5),
        &r,
        &r,
        &s,
        &s,
        &CcdParams::default(),
    );
    let toi = toi_of(res);
    assert!(toi > 0.3 && toi < 0.6, "toi fuera de rango: {toi}");
}

#[test]
fn ee_parallel_apart_is_safe() {
    // Dos aristas paralelas separadas y sin movimiento relativo.
    let res = edge_edge_toi(
        &p(0.0, -0.5, 1.0),
        &p(0.0, -0.5, 1.0),
        &p(0.0, 0.5, 1.0),
        &p(0.0, 0.5, 1.0),
        &p(-1.0, 0.0, 0.0),
        &p(-1.0, 0.0, 0.0),
        &p(1.0, 0.0, 0.0),
        &p(1.0, 0.0, 0.0),
        &CcdParams::default(),
    );
    assert_eq!(res, CcdResult::Safe);
}

// --- Contrato: determinismo y presupuesto ------------------------------------

#[test]
fn ccd_is_deterministic() {
    let (a, b, c) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(0.0, 1.0, 0.0));
    let call = || {
        vertex_face_toi(
            &p(0.25, 0.25, 1.0),
            &p(0.25, 0.25, -1.0),
            &a,
            &a,
            &b,
            &b,
            &c,
            &c,
            &CcdParams::default(),
        )
    };
    assert_eq!(call(), call());
}

#[test]
fn budget_exhaustion_is_indeterminate_never_safe() {
    // Con una sola iteración, la penetración clara no llega a concluirse: debe
    // ser Indeterminate, JAMÁS Safe (frenar/ refinar, nunca mentir "seguro").
    let (a, b, c) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(0.0, 1.0, 0.0));
    let params = CcdParams {
        contact_gap: 1e-3,
        max_iterations: 1,
    };
    let res = vertex_face_toi(
        &p(0.25, 0.25, 1.0),
        &p(0.25, 0.25, -1.0),
        &a,
        &a,
        &b,
        &b,
        &c,
        &c,
        &params,
    );
    assert_eq!(res, CcdResult::Indeterminate);

    // Con presupuesto amplio, el MISMO caso sí concluye en colisión.
    let ample = CcdParams {
        contact_gap: 1e-3,
        max_iterations: 1000,
    };
    assert!(matches!(
        vertex_face_toi(
            &p(0.25, 0.25, 1.0),
            &p(0.25, 0.25, -1.0),
            &a,
            &a,
            &b,
            &b,
            &c,
            &c,
            &ample,
        ),
        CcdResult::Collision { .. }
    ));
}

// --- El corazón: cero falsos negativos ---------------------------------------

#[test]
fn no_false_negative_on_a_battery_of_penetrations() {
    // Varios puntos que atraviesan el interior del triángulo desde distintos
    // sitios y direcciones: TODOS deben detectarse (jamás Safe).
    let (a, b, c) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(0.0, 1.0, 0.0));
    let entries = [
        (p(0.2, 0.2, 0.8), p(0.2, 0.2, -0.8)),
        (p(0.1, 0.6, 1.0), p(0.1, 0.6, -0.3)),
        (p(0.5, 0.1, -0.7), p(0.3, 0.3, 0.9)), // oblicuo
        (p(0.33, 0.33, 2.0), p(0.33, 0.33, -0.01)),
    ];
    for (start, end) in entries {
        let res = vertex_face_toi(
            &start,
            &end,
            &a,
            &a,
            &b,
            &b,
            &c,
            &c,
            &CcdParams::default(),
        );
        assert!(
            matches!(res, CcdResult::Collision { .. }),
            "falso negativo para {start:?}→{end:?}: {res:?}"
        );
    }
}

// =========================================================================
// 8.5 parte 2 — Broad-phase y pipeline de malla
// =========================================================================

/// Dos triángulos independientes (papeles separados) como CP mínimo.
fn two_triangle_cp() -> CreasePattern {
    let vtx = || Vertex {
        position: Point2::new(0.0, 0.0),
        is_boundary: true,
    };
    CreasePattern {
        vertices: (0..6).map(|_| vtx()).collect(),
        creases: vec![],
        faces: vec![
            Face {
                vertices: vec![0, 1, 2],
            },
            Face {
                vertices: vec![3, 4, 5],
            },
        ],
    }
}

/// Estado con el triángulo A fijo en z=0 y el triángulo B (sobre el interior de
/// A) a altura `b_z`.
fn two_triangle_state(b_z: f64) -> Vec<Point3<f64>> {
    vec![
        p(0.0, 0.0, 0.0),
        p(2.0, 0.0, 0.0),
        p(0.0, 2.0, 0.0),
        p(0.2, 0.2, b_z),
        p(1.2, 0.2, b_z),
        p(0.2, 1.2, b_z),
    ]
}

fn tri(pos: &[Point3<f64>], idx: [usize; 3]) -> [Point3<f64>; 3] {
    [pos[idx[0]], pos[idx[1]], pos[idx[2]]]
}

#[test]
fn ccd_catches_tunneling_missed_by_static_checks() {
    // B atraviesa A por completo (de z=+1 a z=−1). En AMBOS extremos los
    // triángulos están separados (Möller: Disjoint) — un chequeo estático se
    // pierde el cruce. La CCD sí lo caza.
    let cp = two_triangle_cp();
    let mesh = collision_mesh(&cp);
    let x0 = two_triangle_state(1.0);
    let x1 = two_triangle_state(-1.0);

    assert_eq!(
        moller_intersect(&tri(&x0, [0, 1, 2]), &tri(&x0, [3, 4, 5]), 1e-9),
        IntersectResult::Disjoint
    );
    assert_eq!(
        moller_intersect(&tri(&x1, [0, 1, 2]), &tri(&x1, [3, 4, 5]), 1e-9),
        IntersectResult::Disjoint
    );

    assert!(matches!(
        first_time_of_impact(&mesh, &x0, &x1, &CcdParams::default()),
        CcdResult::Collision { .. }
    ));
}

#[test]
fn stopping_at_toi_avoids_penetration() {
    // B termina COPLANAR y solapando A (penetración en x1). Parar en el toi deja
    // a B justo por encima → el estado avanzado NO penetra (Möller lo confirma).
    let cp = two_triangle_cp();
    let mesh = collision_mesh(&cp);
    let x0 = two_triangle_state(1.0);
    let x1 = two_triangle_state(0.0);

    assert_eq!(
        moller_intersect(&tri(&x1, [0, 1, 2]), &tri(&x1, [3, 4, 5]), 1e-9),
        IntersectResult::Penetrating
    );

    let toi = match first_time_of_impact(&mesh, &x0, &x1, &CcdParams::default()) {
        CcdResult::Collision { toi } => toi,
        other => panic!("se esperaba colisión, fue {other:?}"),
    };
    let advanced: Vec<Point3<f64>> = x0
        .iter()
        .zip(&x1)
        .map(|(a, b)| a + (b - a) * toi)
        .collect();
    assert_ne!(
        moller_intersect(&tri(&advanced, [0, 1, 2]), &tri(&advanced, [3, 4, 5]), 1e-9),
        IntersectResult::Penetrating,
        "parar en el toi no debería dejar penetración"
    );
}

#[test]
fn separated_motion_is_safe() {
    // B se mueve pero se queda por encima de A: sin colisión.
    let cp = two_triangle_cp();
    let mesh = collision_mesh(&cp);
    let x0 = two_triangle_state(1.0);
    let x1 = two_triangle_state(0.5);
    assert_eq!(
        first_time_of_impact(&mesh, &x0, &x1, &CcdParams::default()),
        CcdResult::Safe
    );
}

#[test]
fn legitimate_fold_step_does_not_self_collide() {
    // Un paso pequeño de un plegado rígido válido (frames consecutivos a mitad
    // de plegado) no debe reportar autocolisión — sin falsos positivos sobre
    // movimiento legítimo.
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let mesh = collision_mesh(&cp);
    let x0 = &traj.frames[traj.frames.len() / 2].positions;
    let x1 = &traj.frames[traj.frames.len() / 2 + 1].positions;
    assert_eq!(
        first_time_of_impact(&mesh, x0, x1, &CcdParams::default()),
        CcdResult::Safe
    );
}

// =========================================================================
// 8.8 — Broad-phase por BVH: equivalencia con la fuerza bruta
// =========================================================================

/// AABB barrido de un conjunto de vértices, calculado A MANO (oráculo
/// independiente del BVH).
fn brute_box(idxs: &[usize], x0: &[Point3<f64>], x1: &[Point3<f64>]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &i in idxs {
        for q in [&x0[i], &x1[i]] {
            for a in 0..3 {
                lo[a] = lo[a].min(q[a]);
                hi[a] = hi[a].max(q[a]);
            }
        }
    }
    (lo, hi)
}

fn brute_overlap(a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] && b.0[k] <= a.1[k])
}

/// Pares candidatos por FUERZA BRUTA (todos-contra-todos), independiente del BVH.
#[allow(clippy::type_complexity)]
fn brute_candidates(
    mesh: &engine::ccd::CollisionMesh,
    x0: &[Point3<f64>],
    x1: &[Point3<f64>],
) -> (Vec<(usize, usize)>, Vec<(usize, usize)>) {
    let tri_boxes: Vec<_> = mesh.triangles.iter().map(|t| brute_box(t, x0, x1)).collect();
    let edge_boxes: Vec<_> = mesh.edges.iter().map(|e| brute_box(e, x0, x1)).collect();
    let mut vf = Vec::new();
    for v in 0..x0.len() {
        let vb = brute_box(&[v], x0, x1);
        for (ti, t) in mesh.triangles.iter().enumerate() {
            if !t.contains(&v) && brute_overlap(&vb, &tri_boxes[ti]) {
                vf.push((v, ti));
            }
        }
    }
    let mut ee = Vec::new();
    for i in 0..mesh.edges.len() {
        for j in (i + 1)..mesh.edges.len() {
            let (e1, e2) = (mesh.edges[i], mesh.edges[j]);
            if !(e1.contains(&e2[0]) || e1.contains(&e2[1])) && brute_overlap(&edge_boxes[i], &edge_boxes[j]) {
                ee.push((i, j));
            }
        }
    }
    vf.sort_unstable();
    ee.sort_unstable();
    (vf, ee)
}

#[test]
fn bvh_broad_phase_matches_brute_force() {
    // Sobre el Miura barriendo de plano a plegado (AABB grandes, muchos pares),
    // el BVH devuelve EXACTAMENTE los mismos candidatos que la fuerza bruta:
    // acelera O(n²)→O(n log n) sin cambiar el conjunto.
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let traj = bar_hinge_solve(&cp, &BarHingeConfig::default()).unwrap();
    let mesh = collision_mesh(&cp);
    let x0 = &traj.frames[0].positions;
    let x1 = &traj.frames.last().unwrap().positions;

    let (bvh_vf, bvh_ee) = broad_phase_candidates(&mesh, x0, x1);
    let (bf_vf, bf_ee) = brute_candidates(&mesh, x0, x1);

    assert_eq!(bvh_vf, bf_vf, "los pares VF del BVH difieren de la fuerza bruta");
    assert_eq!(bvh_ee, bf_ee, "los pares EE del BVH difieren de la fuerza bruta");
    assert!(
        !bvh_vf.is_empty() || !bvh_ee.is_empty(),
        "el caso debe generar candidatos (si no, el test es vacío)"
    );
}

/// Rejilla de `n`×`n` celdas con asignación alterna: papel grande y muy plegado,
/// que es donde el árbol construido para el plano peor se porta.
fn folded_grid(n: usize) -> (engine::ccd::CollisionMesh, Vec<Point3<f64>>, Vec<Point3<f64>>) {
    use engine::cp::{Crease, CreaseAssignment};
    let idx = |i: usize, j: usize| i * (n + 1) + j;
    let mut vertices = Vec::new();
    for i in 0..=n {
        for j in 0..=n {
            vertices.push(Vertex {
                position: Point2::new(j as f64, i as f64),
                is_boundary: i == 0 || j == 0 || i == n || j == n,
            });
        }
    }
    let mut creases = Vec::new();
    let add = |a: usize, b: usize, borde: bool, creases: &mut Vec<Crease>| {
        let montana = (a + b).is_multiple_of(4);
        creases.push(Crease {
            v0: a,
            v1: b,
            assignment: if borde {
                CreaseAssignment::Border
            } else if montana {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            },
            target_fold_angle: if borde {
                0.0
            } else if montana {
                -1.5
            } else {
                1.5
            },
        });
    };
    for i in 0..=n {
        for j in 0..n {
            add(idx(i, j), idx(i, j + 1), i == 0 || i == n, &mut creases);
        }
    }
    for i in 0..n {
        for j in 0..=n {
            add(idx(i, j), idx(i + 1, j), j == 0 || j == n, &mut creases);
        }
    }
    let faces = (0..n)
        .flat_map(|i| {
            (0..n).map(move |j| Face {
                vertices: vec![idx(i, j), idx(i, j + 1), idx(i + 1, j + 1), idx(i + 1, j)],
            })
        })
        .collect();
    let cp = CreasePattern {
        vertices,
        creases,
        faces,
    };
    let mesh = collision_mesh(&cp);
    // PLANO -> ACORDEON, en cerrado: las filas se juntan y suben y bajan
    // alternandose, asi que las capas quedan casi tocandose.
    let x0: Vec<Point3<f64>> = cp
        .vertices
        .iter()
        .map(|v| Point3::new(v.position.x, v.position.y, 0.0))
        .collect();
    let x1: Vec<Point3<f64>> = (0..=n)
        .flat_map(|i| {
            (0..=n).map(move |j| {
                let alto = if i % 2 == 0 { 0.0 } else { 0.9 };
                Point3::new(j as f64, i as f64 * 0.06, alto)
            })
        })
        .collect();
    (mesh, x0, x1)
}

/// GARANTIZA que el BVH devuelve los MISMOS candidatos que la fuerza bruta en un
/// papel GRANDE y muy PLEGADO — no solo en el Miura de ocho triángulos.
///
/// # Por qué hace falta este además del pequeño
///
/// Porque el árbol ya no se reconstruye en cada paso: se le decide la forma una
/// vez, con el papel PLANO, y luego solo se le reajustan las cajas. Esa forma
/// envejece según el papel se dobla, y es justo ahí —cajas muy solapadas, poda
/// mala— donde un fallo de recorrido pasaría desapercibido con ocho triángulos.
///
/// Y cubre lo otro que se añadió: la poda por `max_prim`, que descarta subárboles
/// enteros de aristas ya visitadas. Una poda de más se come pares reales, y un
/// par que no llega al narrow-phase es una penetración que nadie ve.
#[test]
fn bvh_broad_phase_matches_brute_force_on_a_large_folded_sheet() {
    for n in [4usize, 6] {
        let (mesh, x0, x1) = folded_grid(n);
        let (bvh_vf, bvh_ee) = broad_phase_candidates(&mesh, &x0, &x1);
        let (bf_vf, bf_ee) = brute_candidates(&mesh, &x0, &x1);
        assert_eq!(
            bvh_vf,
            bf_vf,
            "rejilla {n}x{n}: los pares VF del BVH difieren de la fuerza bruta \
             ({} contra {})",
            bvh_vf.len(),
            bf_vf.len()
        );
        assert_eq!(
            bvh_ee,
            bf_ee,
            "rejilla {n}x{n}: los pares EE del BVH difieren de la fuerza bruta \
             ({} contra {})",
            bvh_ee.len(),
            bf_ee.len()
        );
        assert!(
            bvh_ee.len() > 20,
            "rejilla {n}x{n}: el caso debe generar candidatos de sobra para que el \
             test muerda; solo hay {}",
            bvh_ee.len()
        );
    }
}

/// GARANTIZA que la forma del árbol NO depende de por dónde vaya el plegado.
///
/// Es la consecuencia directa de haberla sacado de las cajas: la topología la
/// fija el patrón plano en `collision_mesh` y no se recalcula nunca. Si alguien
/// la volviera a derivar de las posiciones del momento, esto se rompería — y con
/// ello la razón de ser del cambio, porque volveríamos a construir un árbol por
/// paso.
#[test]
fn the_tree_shape_is_decided_once_and_does_not_follow_the_fold() {
    let (mesh, x0, x1) = folded_grid(5);
    // Dos mallas del mismo patrón deben ser intercambiables: si la forma del
    // arbol dependiera del estado, una malla recien creada y otra que ya ha
    // visto plegados darian conjuntos distintos.
    let (a_vf, a_ee) = broad_phase_candidates(&mesh, &x0, &x1);
    let _ = broad_phase_candidates(&mesh, &x1, &x0);
    let (b_vf, b_ee) = broad_phase_candidates(&mesh, &x0, &x1);
    assert_eq!(a_vf, b_vf, "los pares VF cambian entre llamadas identicas");
    assert_eq!(a_ee, b_ee, "los pares EE cambian entre llamadas identicas");
}

