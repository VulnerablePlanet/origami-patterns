//! Tests del narrow-phase CCD (Fase 8.5, parte 1): avance conservativo VF y EE.
//!
//! El contrato: CERO falsos negativos (toda penetración real se detecta) y, al
//! agotar el presupuesto, `Indeterminate` — NUNCA `Safe`. Casos adversariales en
//! el espíritu del benchmark de Wang et al. (rasante, coplanar, cruce limpio).

use engine::ccd::{edge_edge_toi, vertex_face_toi, CcdParams, CcdResult};
use nalgebra::Point3;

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
        gap_ratio: 1e-3,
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
        gap_ratio: 1e-3,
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
