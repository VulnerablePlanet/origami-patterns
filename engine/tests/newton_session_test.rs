//! Integración del solver Newton en `PhysicsSession` (lote D del cambio
//! `solver-newton-cuasiestatico`).

use engine::cp::CreasePattern;
use engine::newton_fold::fold_fraction;
use engine::physics::{Material, PhysicsParams, PhysicsSession, SolverKind};
use nalgebra::Point3;

const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");

/// Sesión lista para plegar y con el recorrido ya construido a `samples`
/// muestras por el camino de física, con el solver que se pida.
fn recorrido(samples: usize, configura: impl FnOnce(&mut PhysicsSession)) -> Vec<Vec<Point3<f64>>> {
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    configura(&mut s);
    s.precompute_trajectory(samples);
    let t = s.trajectory.as_ref().expect("hay recorrido");
    assert_eq!(t.frames(), samples + 1, "frames = samples + 1");
    let mut out = vec![Point3::origin(); s.state.positions.len()];
    (0..=samples)
        .map(|k| {
            t.write_into(k as f64 / samples as f64, &mut out);
            out.clone()
        })
        .collect()
}

/// Huella FNV-1a de los bits de todas las coordenadas de todos los fotogramas.
fn huella(frames: &[Vec<Point3<f64>>]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in frames.iter().flatten() {
        for c in p.coords.iter() {
            h ^= c.to_bits();
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

/// Referencia del recorrido XPBD (fotograma, x, y, z), grabada sobre el commit
/// anterior a introducir `relax_sample`.
const XPBD_REFERENCIA: &str = include_str!("fixtures/xpbd_recorrido_referencia.txt");

/// Tolerancia absoluta de la comparación con la referencia (papel de lado ~10).
///
/// POR QUÉ NO UNA HUELLA BIT A BIT: la huella FNV grabada en Windows fallaba en
/// el CI (Linux x86_64) porque `sin`/`cos`/`atan2` salen de la libm de cada
/// plataforma y difieren en el último bit. MEDIDO (mismo código, Windows vs
/// contenedor `rust:1.97.1`): el fotograma 0-8 coincide exacto y la diferencia
/// crece con el recorrido (6e-17 en el 9, 2e-13 en el 14, 1.8e-7 en el 19): el
/// XPBD amplifica el último bit. 1e-4 deja ~500x de margen sobre lo medido y
/// sigue siendo órdenes de magnitud MENOR que cualquier cambio real del
/// algoritmo (otro `relax_per_advance` o restricción mueve vértices décimas).
const XPBD_TOL: f64 = 1e-4;

/// GARANTIZA (P1/P3): con `SolverKind::Xpbd` el recorrido es el que producía el
/// código previo a introducir `relax_sample`, dentro de `XPBD_TOL` (no bit a bit:
/// ver la tolerancia).
#[test]
fn xpbd_conserva_el_recorrido() {
    let frames = recorrido(20, |_| {});
    let referencia: Vec<(usize, [f64; 3])> = XPBD_REFERENCIA
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let mut it = l.split_whitespace();
            let k: usize = it.next().unwrap().parse().unwrap();
            let mut c = [0.0; 3];
            for v in c.iter_mut() {
                *v = it.next().unwrap().parse().unwrap();
            }
            (k, c)
        })
        .collect();
    let obtenido: Vec<(usize, [f64; 3])> = frames
        .iter()
        .enumerate()
        .flat_map(|(k, f)| f.iter().map(move |p| (k, [p.x, p.y, p.z])))
        .collect();
    assert_eq!(obtenido.len(), referencia.len(), "mismo número de vértices y fotogramas");
    let mut peor = 0.0f64;
    for ((k, a), (kr, b)) in obtenido.iter().zip(&referencia) {
        assert_eq!(k, kr, "fotograma desalineado");
        for i in 0..3 {
            peor = peor.max((a[i] - b[i]).abs());
        }
    }
    assert!(
        peor <= XPBD_TOL,
        "el recorrido XPBD cambió: desviación máxima {peor:e} > {XPBD_TOL:e}"
    );
}

/// GARANTIZA: `SolverKind::Xpbd` es el valor por defecto de la sesión (este lote
/// no cambia el comportamiento de nadie) y `Newton` no toca el estado XPBD.
#[test]
fn el_solver_por_defecto_es_xpbd() {
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let s =
        PhysicsSession::from_pattern(&cp, &PhysicsParams::default(), Material::default()).unwrap();
    assert_eq!(s.solver, SolverKind::Xpbd);
    assert!(s.newton.is_none());
}

/// GARANTIZA (P1): con `Newton` y un patrón sin camino rígido el recorrido sale
/// completo (samples + 1 fotogramas), finito, distinto del XPBD y avanza el
/// plegado: más fracción que el papel plano.
#[test]
fn newton_construye_el_recorrido_completo() {
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    s.solver = SolverKind::Newton;
    s.precompute_trajectory(20);
    assert!(s.newton.is_some(), "Newton debió usarse (el workspace se crea al usarlo)");
    let frames = recorrido(20, |s| s.solver = SolverKind::Newton);
    assert_eq!(frames.len(), 21);
    assert!(frames.iter().flatten().all(|p| p.coords.iter().all(|c| c.is_finite())));
    assert_ne!(huella(&frames), huella(&recorrido(20, |_| {})), "Newton = otro solver");
    let f0 = fold_fraction(&frames[0], &s.hinges);
    let f1 = fold_fraction(&frames[20], &s.hinges);
    assert!(f1 > f0, "el plegado no avanza: {f0} -> {f1}");
}

/// GARANTIZA: `begin_trajectory` empieza cada recorrido con un workspace limpio
/// (el patrón puede haber cambiado entre dos recorridos).
#[test]
fn begin_trajectory_resetea_el_workspace_de_newton() {
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    s.solver = SolverKind::Newton;
    s.precompute_trajectory(4);
    s.solver = SolverKind::Xpbd;
    s.begin_trajectory(4);
    assert!(s.newton.is_none(), "begin_trajectory debe resetear `newton`");
}

/// GARANTIZA: la sesión cuenta lo que hace el Newton (una entrada por muestra,
/// frame 0 incluido), respeta el tope de iteraciones y `begin_trajectory` la
/// pone a cero.
#[test]
fn la_sesion_cuenta_las_iteraciones_de_newton() {
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    s.solver = SolverKind::Newton;
    s.precompute_trajectory(10);
    assert_eq!(s.newton_stats.samples, 11);
    assert!(s.newton_stats.iters_max <= s.newton_params.max_iters);
    assert!(s.newton_stats.iters_sum >= s.newton_stats.iters_max);
    s.solver = SolverKind::Xpbd;
    s.begin_trajectory(10);
    assert_eq!(s.newton_stats.samples, 0);
}

/// GARANTIZA: el camino de LM (amortiguación) se ejercita de verdad dentro de la
/// sesión y no rompe nada. Con un paso `h` grande el Hessiano pierde el
/// refuerzo de la inercia y el Cholesky o Armijo fallan a menudo (medido en
/// `non_rigid`: decenas de muestras con LM): ahí el recorrido debe seguir
/// siendo finito y con el papel plegado más que plano.
#[test]
fn el_camino_lm_se_ejercita_y_el_recorrido_sigue_finito() {
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    s.solver = SolverKind::Newton;
    s.newton_params.h = 0.5;
    s.newton_params.inertia_carry = 0.0;
    s.precompute_trajectory(120);
    assert!(s.newton_stats.lm_samples > 0, "el caso debía necesitar LM: {:?}", s.newton_stats);
    let tr = s.trajectory.as_ref().unwrap();
    let mut out = vec![Point3::origin(); s.state.positions.len()];
    for k in 0..=120 {
        tr.write_into(k as f64 / 120.0, &mut out);
        assert!(
            out.iter().all(|p| p.coords.iter().all(|c| c.is_finite())),
            "NaN en la muestra {k}"
        );
    }
    assert!(fold_fraction(&out, &s.hinges) > 0.01);
}

// ---------------------------------------------------------------------------
// Calibración y coste (MEDIDOS, #[ignore]; perfil `ci`)
// ---------------------------------------------------------------------------

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const WATERBOMB_3X3: &str = include_str!("fixtures/waterbomb_3x3.json");

/// Resultado de construir UN recorrido con Newton.
struct Medida {
    fraccion: f64,
    estirado: f64,
    iters_por_muestra: f64,
    iters_max: usize,
    lm: usize,
    toi: usize,
    total_ms: f64,
    p95_ms: f64,
}

/// Recorrido de 120 muestras por el camino de física con Newton y esos
/// parámetros; mide el último fotograma y el tiempo de cada muestra.
fn mide(json: &str, solver: SolverKind, h: f64, gamma: f64) -> Medida {
    use engine::physics::max_bar_strain;
    use std::time::Instant;
    let cp = CreasePattern::from_json_str(json).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    s.solver = solver;
    s.newton_params.h = h;
    s.newton_params.inertia_carry = gamma;
    let mut tiempos = Vec::new();
    let t0 = Instant::now();
    s.begin_trajectory(120);
    tiempos.push(t0.elapsed().as_secs_f64() * 1e3);
    while !s.trajectory_is_ready() {
        let t = Instant::now();
        s.step();
        tiempos.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let total_ms = t0.elapsed().as_secs_f64() * 1e3;
    let tr = s.trajectory.as_ref().unwrap();
    let mut out = vec![Point3::origin(); s.state.positions.len()];
    let mut estirado = 0.0f64;
    for k in 0..=120 {
        tr.write_into(k as f64 / 120.0, &mut out);
        estirado = estirado.max(max_bar_strain(&out, &s.state.bars));
    }
    tr.write_into(1.0, &mut out);
    tiempos.sort_by(|a, b| a.total_cmp(b));
    let st = s.newton_stats;
    Medida {
        fraccion: fold_fraction(&out, &s.hinges),
        estirado,
        iters_por_muestra: st.iters_sum as f64 / st.samples.max(1) as f64,
        iters_max: st.iters_max,
        lm: st.lm_samples,
        toi: st.toi_samples,
        total_ms,
        p95_ms: tiempos[(tiempos.len() as f64 * 0.95) as usize - 1],
    }
}

/// Barrido de calibración de `h` y `γ` (diseño, tarea 8.2): imprime fracción,
/// estiramiento máximo, iteraciones y milisegundos por patrón y combinación.
/// No afirma nada: su salida es la tabla que fija los valores por defecto.
///
/// # MEDIDO (perfil `ci`, 120 muestras, γ = 0.2; XPBD = línea base)
///
/// | patrón        | solver / h | fracción | estirado | it/muestra (máx) | ms (p95) |
/// |---------------|------------|----------|----------|------------------|----------|
/// | waterbomb 3×3 | XPBD       | 0.658    | 16.76 %  | -                | 91 (0.93) |
/// | waterbomb 3×3 | 1/60       | 0.253    | 9.64 %   | 3.5 (5)          | 186 (2.0) |
/// | waterbomb 3×3 | 2/60       | 0.303    | 11.48 %  | 4.8 (8)          | 239 (2.8) |
/// | waterbomb 3×3 | **8/60**   | 0.372    | 7.26 %   | 5.3 (16)         | 264 (4.8) |
/// | waterbomb 3×3 | 0.5        | 0.289    | 3.75 %   | 5.9 (20)         | 289 (6.5) |
/// | miura 3×3     | XPBD       | 1.000    | 1.48 %   | -                | 19 (0.16) |
/// | miura 3×3     | **8/60**   | 1.000    | 1.44 %   | 4.9 (6)          | 40 (0.39) |
/// | non_rigid     | XPBD       | 0.976    | 14.31 %  | -                | 18 (0.19) |
/// | non_rigid     | 1/60       | 0.921    | 10.24 %  | 6.1 (20)         | 42 (0.92) |
/// | non_rigid     | **8/60**   | 0.207    | 3.30 %   | 0.3 (20)         | 21 (0.27) |
///
/// γ casi no mueve nada (±0.03 de fracción en todo el barrido). `h` pesa: un
/// paso corto ANCLA cada muestra a la anterior (la inercia `M/h²` domina) y
/// pliega más pero estirando más; uno largo acerca la muestra al equilibrio
/// estático y estira menos pero se queda a medias. En el waterbomb ninguna
/// combinación cumple a la vez fracción ≥ 0.85 y estirado ≤ 3 %.
///
/// `cargo test -p engine --profile ci --test newton_session_test barrido_newton -- --ignored --nocapture`
#[test]
#[ignore = "barrido de calibracion; medir a mano"]
fn barrido_newton() {
    println!("patron h gamma | fraccion estirado% | it/muestra max lm toi | total_ms p95_ms");
    for (nombre, json) in
        [("non_rigid", NON_RIGID), ("miura_3x3", MIURA_3X3), ("waterbomb_3x3", WATERBOMB_3X3)]
    {
        // Línea base: el XPBD actual sobre el MISMO patrón y la MISMA métrica.
        let b = mide(json, SolverKind::Xpbd, 0.0, 0.0);
        println!(
            "{nombre} XPBD | {:.3} {:.2} | - - - - | {:.0} {:.2}",
            b.fraccion,
            b.estirado * 100.0,
            b.total_ms,
            b.p95_ms
        );
        for h in [1.0 / 60.0, 2.0 / 60.0, 8.0 / 60.0, 0.5] {
            for gamma in [0.0, 0.2, 0.5] {
                let m = mide(json, SolverKind::Newton, h, gamma);
                println!(
                    "{nombre} {h:.4} {gamma:.1} | {:.3} {:.2} | {:.2} {} {} {} | {:.0} {:.2}",
                    m.fraccion,
                    m.estirado * 100.0,
                    m.iters_por_muestra,
                    m.iters_max,
                    m.lm,
                    m.toi,
                    m.total_ms,
                    m.p95_ms
                );
            }
        }
    }
}

const WATERBOMB_6X6: &str = include_str!("fixtures/waterbomb_6x6.json");

/// Coste del Newton por malla (tarea 8.2/9.2): iteraciones y milisegundos por
/// muestra con los parámetros por defecto, XPBD al lado, sobre la malla más
/// pequeña y la MÁS GRANDE disponible (waterbomb 6×6, 85 vértices). No afirma:
/// documenta cómo escala el ensamblado y el Cholesky.
///
/// `cargo test -p engine --profile ci --test newton_session_test coste_del_newton -- --ignored --nocapture`
#[test]
#[ignore = "medicion de coste; medir a mano"]
fn coste_del_newton() {
    let p = engine::newton_fold::NewtonParams::default();
    println!("patron solver | fraccion estirado% | it/muestra max lm toi | total_ms p95_ms");
    for (nombre, json) in [("waterbomb_3x3", WATERBOMB_3X3), ("waterbomb_6x6", WATERBOMB_6X6)] {
        for (etq, solver) in [("XPBD", SolverKind::Xpbd), ("Newton", SolverKind::Newton)] {
            let m = mide(json, solver, p.h, p.inertia_carry);
            println!(
                "{nombre} {etq} | {:.3} {:.2} | {:.2} {} {} {} | {:.0} {:.2}",
                m.fraccion,
                m.estirado * 100.0,
                m.iters_por_muestra,
                m.iters_max,
                m.lm,
                m.toi,
                m.total_ms,
                m.p95_ms
            );
        }
    }
}
