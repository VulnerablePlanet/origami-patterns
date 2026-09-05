//! Tests del CONTACTO (Fase 8.19): umbral absoluto en la CCD y no-penetración
//! como constraint del solver.
//!
//! Los dos defectos que estos oráculos fijan, ambos medidos antes de existir:
//!
//! 1. El umbral de contacto de la CCD era `gap_ratio · d0` —una fracción de la
//!    distancia INICIAL del paso—, así que se DESVANECÍA según el papel se
//!    acercaba. Medido sobre el recorrido de `non_rigid`: dos aristas llegaban a
//!    9.03e-14 de separación sobre un papel de barra mínima 0.922, con el umbral
//!    calculado en 9.03e-17 —por debajo de la resolución del `f64`—, la CCD
//!    respondía «hay sitio» y las aristas se cruzaban. Un FALSO NEGATIVO, que es
//!    justo lo que ADR-0007 §4 promete no cometer nunca.
//!
//! 2. El contacto solo FRENABA: `advance_with_ccd` tomaba el `toi` mínimo de
//!    toda la hoja, escalaba todos los vértices y anulaba TODAS las velocidades.
//!    Una solapa de esquina en contacto congelaba el papel entero, y nada
//!    empujaba las capas a separarse mientras el pliegue seguía metiéndolas.

use engine::ccd::{
    active_contacts, collision_mesh, edge_edge_toi, CcdParams, CcdResult, CollisionMesh,
};
use engine::collision::{moller_intersect, IntersectResult};
use engine::cp::{CreasePattern, Face, Vertex};
use engine::physics::{
    advance_with_ccd, contact_thickness_for, xpbd_step_with_contacts, IntegratorParams, Material,
    PhysicsParams, PhysicsSession, PhysicsState, StepOutcome,
};
use nalgebra::{Point2, Point3, Vector3};

const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");
const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

fn p(x: f64, y: f64, z: f64) -> Point3<f64> {
    Point3::new(x, y, z)
}

/// CP de dos triángulos independientes (dos papeles sueltos), la geometría
/// mínima donde el contacto entre capas tiene sentido.
fn two_triangle_cp() -> CreasePattern {
    let vtx = || Vertex {
        position: Point2::new(0.0, 0.0),
        is_boundary: true,
    };
    CreasePattern {
        vertices: (0..6).map(|_| vtx()).collect(),
        creases: vec![],
        faces: vec![
            Face { vertices: vec![0, 1, 2] },
            Face { vertices: vec![3, 4, 5] },
        ],
    }
}

fn two_triangle_positions(b_z: f64) -> Vec<Point3<f64>> {
    vec![
        p(0.0, 0.0, 0.0),
        p(2.0, 0.0, 0.0),
        p(0.0, 2.0, 0.0),
        p(0.2, 0.2, b_z),
        p(1.2, 0.2, b_z),
        p(0.2, 1.2, b_z),
    ]
}

fn state_with(positions: Vec<Point3<f64>>) -> PhysicsState {
    let n = positions.len();
    PhysicsState {
        positions,
        velocities: vec![Vector3::zeros(); n],
        masses: vec![1.0; n],
        bars: vec![],
    }
}

/// Pares de triángulos NO adyacentes que se cruzan de verdad (oráculo estático
/// e independiente de la CCD: Möller).
fn penetrating_pairs(mesh: &CollisionMesh, pos: &[Point3<f64>]) -> usize {
    let tris = &mesh.triangles;
    let mut n = 0;
    for a in 0..tris.len() {
        for b in (a + 1)..tris.len() {
            let (ta, tb) = (tris[a], tris[b]);
            if ta.iter().any(|v| tb.contains(v)) {
                continue; // adyacentes: siempre «se tocan», no es penetración
            }
            let t = |x: [usize; 3]| [pos[x[0]], pos[x[1]], pos[x[2]]];
            if moller_intersect(&t(ta), &t(tb), 1e-12) == IntersectResult::Penetrating {
                n += 1;
            }
        }
    }
    n
}

// ---------------------------------------------------------------------------
// S1 — el umbral de contacto es ABSOLUTO
// ---------------------------------------------------------------------------

/// GARANTIZA: el umbral de contacto NO se encoge con la distancia inicial.
///
/// Es el falso negativo medido, reducido a su esqueleto: dos aristas que
/// arrancan pegadas a 1e-14 y se cruzan. Con el umbral relativo (`1e-3 · d0` =
/// 1e-17) la CCD respondía `Safe` y las dejaba pasar; con el umbral absoluto
/// están YA en contacto y el paso no puede aceptarse entero.
#[test]
fn contact_threshold_does_not_vanish_when_layers_are_already_touching() {
    let d0 = 1e-14;
    // Arista 1 fija sobre el eje X; arista 2 sobre el eje Y, a `d0` por encima,
    // que baja a −d0: cruce limpio de dos aristas que casi se tocaban.
    let res = edge_edge_toi(
        &p(-1.0, 0.0, 0.0),
        &p(-1.0, 0.0, 0.0),
        &p(1.0, 0.0, 0.0),
        &p(1.0, 0.0, 0.0),
        &p(0.0, -1.0, d0),
        &p(0.0, -1.0, -d0),
        &p(0.0, 1.0, d0),
        &p(0.0, 1.0, -d0),
        &CcdParams::default(),
    );
    assert_ne!(
        res,
        CcdResult::Safe,
        "la CCD declaró seguro un cruce entre aristas ya en contacto: FALSO NEGATIVO"
    );
}

/// GARANTIZA: el mismo acercamiento absoluto se juzga IGUAL venga de lejos o de
/// cerca. Con el umbral relativo el veredicto dependía de dónde arrancara el
/// paso, que es lo que lo hacía inútil.
#[test]
fn contact_verdict_is_independent_of_where_the_step_started() {
    let gap = CcdParams::default().contact_gap;
    // Punto que termina JUSTO dentro del margen de contacto, arrancando de dos
    // alturas muy distintas. El veredicto tiene que ser el mismo.
    let veredicto = |desde: f64| {
        engine::ccd::vertex_face_toi(
            &p(0.25, 0.25, desde),
            &p(0.25, 0.25, gap * 0.5),
            &p(0.0, 0.0, 0.0),
            &p(0.0, 0.0, 0.0),
            &p(1.0, 0.0, 0.0),
            &p(1.0, 0.0, 0.0),
            &p(0.0, 1.0, 0.0),
            &p(0.0, 1.0, 0.0),
            &CcdParams::default(),
        )
    };
    for desde in [1.0, 0.1, 0.01] {
        assert!(
            matches!(veredicto(desde), CcdResult::Collision { .. }),
            "arrancando desde {desde} el contacto pasó desapercibido"
        );
    }
}

// ---------------------------------------------------------------------------
// S2 — el contacto SEPARA, y no congela la hoja entera
// ---------------------------------------------------------------------------

/// GARANTIZA: dos capas más juntas que el grosor del papel se EMPUJAN hasta el
/// grosor. Antes el contacto solo frenaba: nada las separaba nunca, y el
/// constraint de pliegue seguía metiéndolas una dentro de otra cada paso.
#[test]
fn contact_constraint_pushes_layers_apart_to_the_paper_thickness() {
    let cp = two_triangle_cp();
    let mesh = collision_mesh(&cp);
    let grosor = 0.02;
    // Capas a la décima parte del grosor: dentro del margen, sin penetrar.
    let mut state = state_with(two_triangle_positions(grosor * 0.1));
    let separacion = |s: &PhysicsState| s.positions[3].z - s.positions[0].z;
    let antes = separacion(&state);
    assert!(antes < grosor, "el montaje debe partir DENTRO del grosor");

    assert!(
        !active_contacts(&mesh, &state.positions, grosor).is_empty(),
        "las capas parten dentro del grosor: tiene que haber contacto que resolver"
    );

    let params = IntegratorParams { damping: 0.0, ..IntegratorParams::default() };
    for _ in 0..40 {
        // Se recalculan cada paso: cuando el contacto queda resuelto la lista se
        // vacía sola, y eso es el éxito, no un fallo.
        let contacts = active_contacts(&mesh, &state.positions, grosor);
        xpbd_step_with_contacts(
            &mut state,
            &[],
            &Material::default(),
            &params,
            &[],
            1.0,
            &contacts,
            grosor,
        );
    }
    let despues = separacion(&state);
    assert!(
        despues >= grosor * 0.9,
        "el contacto no separó las capas: {antes:.4} -> {despues:.4}, grosor {grosor}"
    );
}

/// GARANTIZA: frenar por un contacto NO anula la velocidad del papel que no
/// participa en él.
///
/// Es la queja tal cual: cuando la solapa de la esquina llega a su tope, el
/// resto de los pliegues tiene que poder seguir. Antes `advance_with_ccd`
/// escribía `Vector3::zeros()` en TODAS las velocidades.
#[test]
fn braking_on_one_contact_does_not_freeze_the_rest_of_the_sheet() {
    // Tres triángulos: 0-1-2 y 3-4-5 chocan; 6-7-8 está lejos y va a lo suyo.
    let vtx = || Vertex { position: Point2::new(0.0, 0.0), is_boundary: true };
    let cp = CreasePattern {
        vertices: (0..9).map(|_| vtx()).collect(),
        creases: vec![],
        faces: vec![
            Face { vertices: vec![0, 1, 2] },
            Face { vertices: vec![3, 4, 5] },
            Face { vertices: vec![6, 7, 8] },
        ],
    };
    let mesh = collision_mesh(&cp);
    let lejos = 50.0;
    let mut posiciones = two_triangle_positions(1.0);
    posiciones.extend([
        p(lejos, 0.0, 0.0),
        p(lejos + 1.0, 0.0, 0.0),
        p(lejos, 1.0, 0.0),
    ]);
    let mut state = state_with(posiciones.clone());
    let marcha = Vector3::new(0.0, 0.0, 1.0);
    for v in state.velocities.iter_mut() {
        *v = marcha;
    }
    // Propuesta: el par en contacto se hunde (colisión), el triángulo lejano se
    // limita a subir.
    let mut proposed = two_triangle_positions(0.0);
    proposed.extend(posiciones[6..].iter().map(|q| p(q.x, q.y, q.z + 1.0)));

    let outcome = advance_with_ccd(&mut state, &mesh, &proposed, &CcdParams::default(), 0.9);
    assert!(matches!(outcome, StepOutcome::Partial { .. }), "debía frenar por contacto");
    for v in 6..9 {
        assert_eq!(
            state.velocities[v], marcha,
            "el vértice {v}, que no toca nada, perdió su velocidad por un contacto ajeno"
        );
    }
}

// ---------------------------------------------------------------------------
// El oráculo de extremo a extremo: el recorrido que se ENSEÑA no penetra
// ---------------------------------------------------------------------------

/// GARANTIZA: ninguna forma del recorrido de plegado se atraviesa a sí misma.
///
/// Se mide con Möller sobre la forma que el visor pone en pantalla, en todo el
/// recorrido del mando y para los dos caminos (rígido y física). Antes, sobre
/// `non_rigid`, aparecía una penetración real en el 98.3 % del recorrido.
#[test]
fn no_trajectory_frame_self_intersects() {
    for (nombre, json) in [("non_rigid", NON_RIGID), ("miura_3x3", MIURA_3X3)] {
        let cp = CreasePattern::from_json_str(json).unwrap();
        let mut sess =
            PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
                .unwrap();
        while !sess.trajectory_is_ready() {
            sess.step();
        }
        for k in 0..=60 {
            let progreso = k as f64 / 60.0;
            sess.set_fold_progress(progreso);
            sess.step();
            let pares = penetrating_pairs(&sess.mesh, sess.positions());
            assert_eq!(
                pares, 0,
                "{nombre} se atraviesa en el progreso {progreso:.3}: {pares} pares"
            );
        }
    }
}

/// GARANTIZA: el grosor del papel ESCALA con el papel. Un mismo dibujo hecho
/// grande y hecho pequeño tiene que contactar igual — el mismo motivo por el que
/// `Material::for_paper_of_size` existe.
#[test]
fn contact_thickness_scales_with_the_paper() {
    let chico = contact_thickness_for(1.0);
    let grande = contact_thickness_for(10.0);
    assert!(chico > 0.0, "el grosor debe ser positivo");
    assert!(
        (grande / chico - 10.0).abs() < 1e-12,
        "el grosor debe ser proporcional al papel: {chico} vs {grande}"
    );
}
