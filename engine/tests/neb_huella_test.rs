//! Huella de la NEB con el relajador XPBD (cambio `modelo-energia-plegado`,
//! tarea 3.1). Fija, BIT A BIT, lo que produce el afinado de la banda del
//! waterbomb 3×3 con el relajador de siempre, ANTES de tocar `refine_step`:
//! la extracción de `relax_band_image` y el selector `BandRelaxer` tienen que
//! dejar esta huella intacta (con `BandRelaxer::Xpbd`, el valor por defecto).
//!
//! Procedencia: 2026-10-03, rama `feat/modelo-energia`, perfil `ci`,
//! `cargo test -p engine --profile ci --test neb_huella_test` (~5-8 s).

use engine::cp::CreasePattern;
use engine::physics::{Material, PhysicsParams, PhysicsSession, RefinementOutcome, SolverKind};

const WATERBOMB_3X3: &str = include_str!("fixtures/waterbomb_3x3.json");

/// FNV-1a de los bits de todas las coordenadas de todos los fotogramas.
fn huella(frames: &[Vec<nalgebra::Point3<f64>>]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in frames.iter().flatten() {
        for c in p.coords.iter() {
            h ^= c.to_bits();
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

/// Corre la NEB del waterbomb 3×3 con XPBD y devuelve (huella de la banda
/// adoptada, desenlace).
fn neb_w3_xpbd() -> (u64, Option<RefinementOutcome>) {
    neb_w3_xpbd_con(false).0
}

/// Igual, con o sin perfil por bloques; devuelve también el perfil.
fn neb_w3_xpbd_con(
    perfil: bool,
) -> ((u64, Option<RefinementOutcome>), Option<engine::physics::BandProfile>) {
    let cp = CreasePattern::from_json_str(WATERBOMB_3X3).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    s.solver = SolverKind::Xpbd;
    if perfil {
        s.band_profile = Some(Default::default());
    }
    s.precompute_trajectory(120);
    assert!(s.begin_refinement(&cp), "la NEB debe arrancar");
    while s.is_refining() {
        s.step();
    }
    let frames = s.trajectory.as_ref().expect("hay recorrido").frame_data();
    ((huella(frames), s.last_refinement()), s.band_profile)
}

/// GARANTIZA: la NEB con XPBD es determinista y no cambia (bit a bit).
#[test]
fn la_neb_xpbd_conserva_la_banda_bit_a_bit() {
    let (h, desenlace) = neb_w3_xpbd();
    let Some(RefinementOutcome::Adopted { antes, despues }) = desenlace else {
        panic!("la NEB debia adoptar la banda: {desenlace:?}");
    };
    println!("huella NEB {h} antes {:#018x} despues {:#018x}", antes.to_bits(), despues.to_bits());
    assert_eq!(antes.to_bits(), 0x3fc572d9660935f9, "pico previo");
    assert_eq!(despues.to_bits(), 0x3fbd85d65363aab5, "pico de la banda");
    assert_eq!(h, 7863629270302022472, "la banda de la NEB cambio");
}

/// GARANTIZA: los cronómetros por bloque NO cambian la banda (misma huella,
/// bit a bit) y SÍ se rellenan: hay imágenes, relajación y reloj en cada bloque
/// que el XPBD ejecuta.
#[test]
fn el_perfil_por_bloques_no_cambia_la_banda_y_se_rellena() {
    let ((h, desenlace), perfil) = neb_w3_xpbd_con(true);
    assert!(matches!(desenlace, Some(RefinementOutcome::Adopted { .. })));
    assert_eq!(h, 7863629270302022472, "el perfil cambio la banda");
    let p = perfil.expect("el perfil se conserva");
    assert!(p.imagenes > 0 && p.pasos > std::time::Duration::ZERO);
    assert!(p.relajacion > std::time::Duration::ZERO);
    assert!(p.xpbd_barridos > std::time::Duration::ZERO);
    assert!(p.ccd > std::time::Duration::ZERO);
    assert!(p.relajacion <= p.pasos);
    assert_eq!(p.newton.iters, 0, "con XPBD no hay Newton");
}
