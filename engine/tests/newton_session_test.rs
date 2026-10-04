//! Integración del solver Newton en `PhysicsSession` (lote D del cambio
//! `solver-newton-cuasiestatico`).

use engine::cp::CreasePattern;
use engine::newton_fold::fold_fraction;
use engine::newton_fold::targets::{FoldTargets, ScheduleError, TargetSchedule};
use engine::physics::{Material, PhysicsParams, PhysicsSession, SolverKind};
use nalgebra::Point3;

const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");
const MIURA_4X4: &str = include_str!("fixtures/miura_4x4.json");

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

// ---------------------------------------------------------------------------
// F1 — calendario de objetivos en la sesión (cambio `modelo-energia-plegado`)
// ---------------------------------------------------------------------------

/// Sesión Miura 4×4 recién creada: trae el camino RÍGIDO como recorrido, del
/// que sale el calendario.
fn miura() -> PhysicsSession {
    let cp = CreasePattern::from_json_str(MIURA_4X4).unwrap();
    PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
        .unwrap()
}

/// Fotogramas del recorrido de una sesión, muestreado a `samples + 1` puntos.
fn fotogramas(s: &PhysicsSession, samples: usize) -> Vec<Vec<Point3<f64>>> {
    let t = s.trajectory.as_ref().expect("hay recorrido");
    let mut out = vec![Point3::origin(); s.state.positions.len()];
    (0..=samples)
        .map(|k| {
            t.write_into(k as f64 / samples as f64, &mut out);
            out.clone()
        })
        .collect()
}

/// Un calendario de UNA bisagra (no es el de ningún patrón real).
fn calendario_ajeno() -> TargetSchedule {
    use engine::physics::{Hinge, HingeKind};
    let (c, s) = (1.0f64.cos(), 1.0f64.sin());
    let f = |phi: (f64, f64)| {
        vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.2, 0.0, 0.0),
            Point3::new(0.7, 0.9, 0.0),
            Point3::new(0.6, -0.9 * phi.0, 0.9 * phi.1),
        ]
    };
    let h = Hinge {
        i: 0,
        j: 1,
        flap_a: 2,
        flap_b: 3,
        rest_angle: 3.0,
        target_angle: 3.0,
        kind: HingeKind::Fold,
    };
    TargetSchedule::from_frames(&[f((1.0, 0.0)), f((c, s))], &[h]).unwrap_or_else(|_| {
        // El signo del diedro depende del convenio: con el contrario, el objetivo también.
        TargetSchedule::from_frames(
            &[f((1.0, 0.0)), f((c, s))],
            &[Hinge { target_angle: -3.0, ..h }],
        )
        .unwrap()
    })
}

/// GARANTIZA: el calendario por defecto es `Uniform`, y fijar uno de otro número
/// de bisagras se rechaza SIN cambiar nada.
#[test]
fn set_fold_targets_valida_el_numero_de_bisagras() {
    let mut s = miura();
    assert_eq!(s.fold_targets, FoldTargets::Uniform);
    let ajeno = calendario_ajeno();
    assert_ne!(ajeno.n_hinges(), s.hinges.len());
    let e = s.set_fold_targets(FoldTargets::Schedule(ajeno)).unwrap_err();
    assert!(matches!(e, ScheduleError::HingeCount { got: 1, .. }), "{e:?}");
    assert_eq!(s.fold_targets, FoldTargets::Uniform, "un rechazo no cambia el estado");
    // Uniform siempre vale; un calendario del tamaño justo también.
    s.set_fold_targets(FoldTargets::Uniform).unwrap();
    let sch = s.fold_targets_from_trajectory().expect("hay recorrido").expect("valida");
    s.set_fold_targets(FoldTargets::Schedule(sch.clone())).unwrap();
    assert_eq!(s.fold_targets, FoldTargets::Schedule(sch));
}

/// GARANTIZA: sin recorrido no hay calendario; y `adopt_...` degrada a
/// `Uniform` (sin pánico) cuando el recorrido no vale.
#[test]
fn si_el_recorrido_no_valida_se_degrada_a_uniforme() {
    let cp = CreasePattern::from_json_str(NON_RIGID).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    // `non_rigid` no tiene camino rígido: el recorrido es de física y empieza
    // con UN fotograma (el plano); un calendario necesita al menos dos.
    s.fold_targets = FoldTargets::Schedule(calendario_ajeno());
    let e = s.adopt_fold_targets_from_trajectory().unwrap_err();
    assert!(matches!(e, ScheduleError::TooFewFrames { got: 1 }), "{e:?}");
    assert_eq!(s.fold_targets, FoldTargets::Uniform, "un calendario inválido se degrada");
    s.solver = SolverKind::Newton;
    s.precompute_trajectory(6);
    let frames = fotogramas(&s, 6);
    assert!(frames.iter().flatten().all(|p| p.coords.iter().all(|c| c.is_finite())));
}

/// GARANTIZA: un calendario AJENO metido a mano en el campo (saltándose el
/// setter) no rompe el Newton ni lo cambia: la sesión sigue con objetivo
/// uniforme, idéntica bit a bit y sin NaN.
#[test]
fn un_calendario_ajeno_no_se_aplica_en_el_newton() {
    let corre = |ft: FoldTargets| {
        let mut s = miura();
        s.solver = SolverKind::Newton;
        s.fold_targets = ft;
        s.precompute_trajectory(8);
        fotogramas(&s, 8)
    };
    let uniforme = corre(FoldTargets::Uniform);
    let ajeno = corre(FoldTargets::Schedule(calendario_ajeno()));
    assert!(ajeno.iter().flatten().all(|p| p.coords.iter().all(|c| c.is_finite())));
    assert_eq!(huella(&uniforme), huella(&ajeno));
}

/// GARANTIZA (P1): con un calendario puesto, el XPBD sigue IDÉNTICO bit a bit
/// (el calendario solo se lee en la rama Newton de `relax_sample`), y
/// `begin_trajectory` no lo resetea.
#[test]
fn xpbd_con_calendario_puesto_es_bit_a_bit_el_mismo() {
    let corre = |con_calendario: bool| {
        let mut s = miura();
        if con_calendario {
            let sch = s.fold_targets_from_trajectory().unwrap().unwrap();
            s.set_fold_targets(FoldTargets::Schedule(sch)).unwrap();
        }
        s.solver = SolverKind::Xpbd;
        s.precompute_trajectory(10);
        if con_calendario {
            assert!(matches!(s.fold_targets, FoldTargets::Schedule(_)), "no se resetea");
        }
        fotogramas(&s, 10)
    };
    assert_eq!(huella(&corre(false)), huella(&corre(true)));
}

/// GARANTIZA: con `Newton`, un calendario del camino rígido CAMBIA el recorrido
/// (si no, no estaría leyéndose) y lo deja finito.
#[test]
fn newton_con_calendario_cambia_el_recorrido_y_es_finito() {
    let corre = |con_calendario: bool| {
        let mut s = miura();
        if con_calendario {
            let sch = s.fold_targets_from_trajectory().unwrap().unwrap();
            s.set_fold_targets(FoldTargets::Schedule(sch)).unwrap();
        }
        s.solver = SolverKind::Newton;
        s.precompute_trajectory(10);
        fotogramas(&s, 10)
    };
    let (uni, cal) = (corre(false), corre(true));
    assert!(cal.iter().flatten().all(|p| p.coords.iter().all(|c| c.is_finite())));
    assert_ne!(huella(&uni), huella(&cal), "el calendario no se está leyendo");
}
