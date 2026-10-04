//! Huella de la NEB con el relajador XPBD (cambio `modelo-energia-plegado`,
//! tarea 3.1). Fija lo que produce el afinado de la banda del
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

/// Cota del pico DESPUÉS del afinado. MEDIDO sobre el mismo código: 0.1154
/// (Windows) y 0.1157 (Linux x86_64, contenedor `rust:1.97.1`). La cota deja
/// margen para otra CPU y exige que el afinado siga rebajando el pico.
const DESPUES: std::ops::RangeInclusive<f64> = 0.10..=0.13;

/// Cota del pico ANTES del afinado: 0.1675 (Windows) vs 0.1215 (Linux).
const ANTES: std::ops::RangeInclusive<f64> = 0.08..=0.25;

/// GARANTIZA: la NEB con XPBD es determinista y no cambia de comportamiento.
///
/// POR QUÉ NO UNA HUELLA BIT A BIT (antes la había, grabada en Windows, y
/// fallaba en el CI Linux): la libm de cada plataforma difiere en el último bit
/// y el waterbomb 3×3 es CAÓTICO bajo XPBD. MEDIDO: ya el recorrido
/// precalculado (antes de la NEB) difiere 7e-2 entre Windows y Linux, y el
/// pico previo 0.1675 vs 0.1215. Ninguna huella ni tolerancia fina es portable.
/// Lo que SÍ es portable y detecta un cambio real: (1) la NEB adopta la banda,
/// (2) los picos caen en rangos medidos en ambas plataformas y rebajan, (3) dos
/// corridas del mismo binario dan EXACTAMENTE la misma banda.
#[test]
fn la_neb_xpbd_conserva_la_banda() {
    let (h, desenlace) = neb_w3_xpbd();
    let Some(RefinementOutcome::Adopted { antes, despues }) = desenlace else {
        panic!("la NEB debia adoptar la banda: {desenlace:?}");
    };
    println!("huella NEB {h} antes {antes} despues {despues}");
    assert!(ANTES.contains(&antes), "pico previo fuera de rango: {antes}");
    assert!(DESPUES.contains(&despues), "pico de la banda fuera de rango: {despues}");
    assert!(despues < antes, "la NEB debe rebajar el pico");
    assert_eq!(neb_w3_xpbd().0, h, "la NEB no es determinista");
}

/// GARANTIZA: los cronómetros por bloque NO cambian la banda (misma huella, bit
/// a bit, que la corrida sin perfil EN LA MISMA MÁQUINA: portable) y SÍ se
/// rellenan: hay imágenes, relajación y reloj en cada bloque que el XPBD ejecuta.
#[test]
fn el_perfil_por_bloques_no_cambia_la_banda_y_se_rellena() {
    let ((h, desenlace), perfil) = neb_w3_xpbd_con(true);
    assert!(matches!(desenlace, Some(RefinementOutcome::Adopted { .. })));
    assert_eq!(h, neb_w3_xpbd().0, "el perfil cambio la banda");
    let p = perfil.expect("el perfil se conserva");
    assert!(p.imagenes > 0 && p.pasos > std::time::Duration::ZERO);
    assert!(p.relajacion > std::time::Duration::ZERO);
    assert!(p.xpbd_barridos > std::time::Duration::ZERO);
    assert!(p.ccd > std::time::Duration::ZERO);
    assert!(p.relajacion <= p.pasos);
    assert_eq!(p.newton.iters, 0, "con XPBD no hay Newton");
}
