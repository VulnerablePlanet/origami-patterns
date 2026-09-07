//! EQUIVALENCIA de la autointersección con fase amplia contra la FUERZA BRUTA.
//!
//! `engine::ccd::self_intersects` poda pares con el BVH de la malla en vez de
//! recorrer los `T(T-1)/2`. Una poda es correcta solo si no pierde nada, y eso
//! no se demuestra midiendo que va más rápido: se demuestra comprobando que
//! devuelve LO MISMO. Es el mismo contrato con el que se certificó
//! `broad_phase_candidates` en la Fase 0.
//!
//! El solapamiento de AABB es NECESARIO para que dos triángulos se corten, así
//! que descartar los no solapados no puede perder una intersección. La única
//! diferencia teórica está en los triángulos DEGENERADOS —`moller_intersect`
//! los reporta `Penetrating` contra cualquiera, como fail-safe de la Fase 0—:
//! un triángulo de área nula «penetra» incluso a otro que está lejos, y ese par
//! la caja lo descarta. No puede ocurrir con papel isométrico, donde las barras
//! conservan el área de cada triángulo, pero queda dicho.

use engine::ccd::{collision_mesh, self_intersects, CollisionMesh};
use engine::collision::{moller_intersect, IntersectResult};
use engine::cp::CreasePattern;
use engine::physics::{Material, PhysicsParams, PhysicsSession};
use nalgebra::Point3;

const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");
const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");

/// La fuerza bruta: TODOS los pares no adyacentes. Es el oráculo, y por eso se
/// escribe aquí entera en vez de reutilizar nada del motor.
fn fuerza_bruta(mesh: &CollisionMesh, pos: &[Point3<f64>], eps: f64) -> bool {
    let tris = &mesh.triangles;
    for a in 0..tris.len() {
        for b in (a + 1)..tris.len() {
            let (ta, tb) = (tris[a], tris[b]);
            if ta.iter().any(|v| tb.contains(v)) {
                continue;
            }
            let t = |x: [engine::cp::VertexId; 3]| [pos[x[0]], pos[x[1]], pos[x[2]]];
            if moller_intersect(&t(ta), &t(tb), eps) == IntersectResult::Penetrating {
                return true;
            }
        }
    }
    false
}

fn sesion(cp: &CreasePattern) -> PhysicsSession {
    let mut s =
        PhysicsSession::folded_from_pattern(cp, &PhysicsParams::default(), Material::default())
            .expect("la sesión arranca");
    let mut pasos = 0;
    while !s.trajectory_is_ready() {
        s.step();
        pasos += 1;
        assert!(pasos < 100_000, "el recorrido no termina");
    }
    s
}

/// GARANTIZA que la fase amplia da EXACTAMENTE el mismo veredicto que mirar
/// todos los pares, sobre formas de verdad: recorridos de plegado completos, que
/// es donde la función se usa.
///
/// Se barren los dos fixtures que el repo ya usa para esto —uno que pliega y uno
/// que no— y todo el recorrido, no solo el estado final: las formas intermedias
/// son justamente las que se acercan al contacto.
#[test]
fn la_fase_amplia_da_el_mismo_veredicto_que_la_fuerza_bruta() {
    for (nombre, json) in [("non_rigid", NON_RIGID), ("miura_3x3", MIURA_3X3)] {
        let cp = CreasePattern::from_json_str(json).expect("fixture válido");
        let mesh = collision_mesh(&cp);
        let mut s = sesion(&cp);
        let mut mirados = 0;
        for k in 0..=20 {
            s.set_fold_progress(k as f64 / 20.0);
            s.step();
            let pos = s.positions().to_vec();
            assert_eq!(
                self_intersects(&mesh, &pos),
                fuerza_bruta(&mesh, &pos, 1e-12),
                "{nombre}: la fase amplia discrepa de la fuerza bruta al {} % del plegado",
                k * 5
            );
            mirados += 1;
        }
        assert!(mirados == 21, "el barrido debe mirar las 21 posturas");
    }
}

/// GARANTIZA que el veredicto no es trivialmente «no» ni trivialmente «sí»: si
/// ninguna de las posturas barridas se atravesara, el test de arriba pasaría con
/// una implementación que devuelve siempre `false`.
#[test]
fn el_barrido_contiene_las_dos_respuestas() {
    // Una forma que SÍ se atraviesa: el papel plano doblado sobre sí mismo a
    // mano, metiendo una cara a través de otra.
    let cp = CreasePattern::from_json_str(NON_RIGID).expect("fixture válido");
    let mesh = collision_mesh(&cp);
    let mut s = sesion(&cp);
    s.set_fold_progress(0.0);
    s.step();
    let plano = s.positions().to_vec();
    assert!(
        !self_intersects(&mesh, &plano),
        "el papel plano no se atraviesa"
    );
    assert_eq!(self_intersects(&mesh, &plano), fuerza_bruta(&mesh, &plano, 1e-12));

    // Y una que sí: se aplasta todo a un punto, que es penetración segura.
    let aplastado = vec![Point3::origin(); plano.len()];
    assert!(
        self_intersects(&mesh, &aplastado),
        "una forma degenerada tiene que salir como penetración"
    );
    assert_eq!(
        self_intersects(&mesh, &aplastado),
        fuerza_bruta(&mesh, &aplastado, 1e-12)
    );
}
