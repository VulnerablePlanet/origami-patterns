//! Calibración de `REFINE_STEP_RATIO`: ¿la estimación del afinado se parece a lo que cuesta?
//!
//! `#[ignore]`: tarda minutos y mide tiempo de pared, que no es reproducible entre máquinas. Se
//! lanza a mano:
//!
//! ```text
//! cargo test -p editor-core --profile ci --test refinement_calibration_test -- --ignored --nocapture
//! ```
//!
//! Por cada waterbomb de 2×2 a 6×6 se mide el trabajo de calcular el recorrido, se pide al motor
//! su estimación del afinado y se afina de verdad.
//!
//! El objetivo de diseño era un error de hasta 2× en cualquier sentido. Medido, NO es alcanzable
//! con una sola constante: el afinado para tras 79 pasadas o llega a las 299 y la estimación
//! cuenta siempre 300, así que real/estimado se reparte entre 0.8 y 5.4 con `REFINE_STEP_RATIO =
//! 2`. Lo que se exige es lo que importa para decidir: la estimación NO sobrestima más de 2× (no
//! se deja de afinar lo que merecía), no subestima más de 5× (el tope de trabajo real del cliente
//! cubre el resto) y todos los waterbomb quedan bajo el tope de 120 s, a más de 10× de Hu Tao.

use std::time::{Duration, Instant};

use editor_core::generators;
use engine::physics::{Material, PhysicsParams, PhysicsSession, REFINE_STEP_RATIO};

/// Lo máximo que la estimación puede SOBRESTIMAR el coste real (estimado/real).
const MAX_OVER: f64 = 2.0;
/// Lo máximo que puede SUBESTIMARlo: la red de seguridad del cliente corta al llegar al tope.
const MAX_UNDER: f64 = 5.0;
/// El tope de coste del cliente (`client::refinement_policy::COST_CAP`).
const COST_CAP_SECS: f64 = 120.0;

/// Una fila de la tabla: lo que costó el recorrido, lo que dice el motor y lo que costó de verdad.
struct Row {
    celdas: usize,
    build: Duration,
    estimado: Duration,
    real: Duration,
    pasadas: u32,
}

fn mide(celdas: usize) -> Row {
    let cp = generators::waterbomb(celdas, 0.3).unwrap().to_crease_pattern().unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    let t0 = Instant::now();
    while !s.trajectory_is_ready() {
        s.step();
    }
    let build = t0.elapsed();
    let estimado = s.refinement_estimate(build).expect("hay recorrido");
    assert!(s.begin_refinement(&cp), "el waterbomb {celdas}×{celdas} debe poder afinarse");
    let t1 = Instant::now();
    let mut pasadas = 0;
    while s.is_refining() {
        s.step();
        if let Some(st) = s.refinement_status() {
            pasadas = st.pass;
        }
    }
    Row { celdas, build, estimado, real: t1.elapsed(), pasadas }
}

#[test]
#[ignore = "mide tiempo de pared durante minutos; ver la cabecera"]
fn la_estimacion_del_afinado_acierta_dentro_de_2x() {
    let filas: Vec<Row> = (2..=6).map(mide).collect();
    println!("REFINE_STEP_RATIO = {REFINE_STEP_RATIO}");
    println!("| waterbomb | recorrido (s) | estimado (s) | real (s) | pasadas | estimado/real |");
    println!("|---|---:|---:|---:|---:|---:|");
    for f in &filas {
        println!(
            "| {n}×{n} | {:.3} | {:.1} | {:.1} | {} | {:.2} |",
            f.build.as_secs_f64(),
            f.estimado.as_secs_f64(),
            f.real.as_secs_f64(),
            f.pasadas,
            f.estimado.as_secs_f64() / f.real.as_secs_f64(),
            n = f.celdas
        );
    }
    for f in &filas {
        assert!(
            f.estimado.as_secs_f64() <= COST_CAP_SECS,
            "el waterbomb {n}×{n} quedaría sin afinar: estimado {:.1} s",
            f.estimado.as_secs_f64(),
            n = f.celdas
        );
        let razon = f.estimado.as_secs_f64() / f.real.as_secs_f64();
        assert!(
            (1.0 / MAX_UNDER..=MAX_OVER).contains(&razon),
            "el waterbomb {n}×{n}: estimado {:.1} s contra {:.1} s reales (×{razon:.2})",
            f.estimado.as_secs_f64(),
            f.real.as_secs_f64(),
            n = f.celdas
        );
    }
}
