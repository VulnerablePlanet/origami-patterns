//! Aceptación del solver Newton cuasiestático (lote E del cambio
//! `solver-newton-cuasiestatico`): los criterios P5-P7 y N8 de la spec contra
//! los fixtures reales, construyendo el recorrido por el camino de física.
//!
//! # Estado de cada criterio (MEDIDO, perfil `ci`, 120 muestras)
//!
//! | criterio | umbral de la spec        | Newton medido      | estado        |
//! |----------|--------------------------|--------------------|---------------|
//! | P5       | waterbomb 3×3 ≥0.85 / ≤3 % | 0.372 / 7.26 %   | `#[ignore]`   |
//! | P6       | Miura 4×4 ≥0.95 / ≤1 %   | 0.969 / 1.43 % (uniforme); 0.989 / 0.376 % (calendario) | activo (calendario) |
//! | P7       | non_rigid: 0 tramos en contra | 0 (XPBD: 1)   | activo        |
//! | N8       | ≤20 iteraciones/muestra  | máx. 20 (non_rigid), 16 (waterbomb) | activo |
//! | N8 coste | p95 ≤6 ms, ≤1.5 s        | 3×3: 4.8 ms, 270 ms; 6×6: 26.7 ms, 1659 ms | `#[ignore]` |
//!
//! # Re-medición de F0 (cambio `modelo-energia-plegado`)
//!
//! Procedencia: 2026-10-03, rama `feat/modelo-energia` tras `fix(newton_fold):
//! fold_fraction robusta en ±pi`, `cargo test -p engine --profile ci --test
//! newton_fold_test medida_f0 -- --ignored --nocapture`. «Antes» = cifras de la
//! tabla anterior (`feat/solver-newton`, a11e78d). La métrica pasó a orientar
//! los diedros a menos de `FOLD_CLOSED_EPS` = 1e-9 de ±π hacia el signo del
//! objetivo (`dihedral_toward`); el diseño PREDIJO que los recorridos no
//! cambiarían (ningún fotograma queda a <1e-9 de π) y que solo cambiarían el
//! ancla y la banda de la NEB. La medida lo confirma:
//!
//! | caso                     | antes             | ahora             |
//! |--------------------------|-------------------|-------------------|
//! | waterbomb 3×3 Newton     | 0.372 / 7.26 %    | 0.3719 / 7.262 %  |
//! | waterbomb 3×3 XPBD       | 0.658 / 16.76 %   | 0.6576 / 16.757 % |
//! | Miura 4×4 Newton         | 0.969 / 1.43 %    | 0.9689 / 1.434 %  |
//! | Miura 4×4 XPBD           | 0.935 / 1.13 %    | 0.9350 / 1.126 %  |
//! | non_rigid Newton         | 0.207 / 3.30 %    | 0.2074 / 3.296 %  |
//! | non_rigid XPBD           | 0.976 / 14.31 %   | 0.9761 / 14.308 % |
//! | ancla NEB w3 (±π)        | 0.729             | **1.0000**        |
//! | NEB w3 (XPBD)            | 16.76 → 11.53 %, ~8 s | 16.76 → 11.53 %, 5.0 s, extremo 1.0000 / 0.000 % |
//!
//! Los recorridos son idénticos a la precisión medida; lo único que cambia es
//! el ancla (0.729 → 1.000: 13 de 48 pliegues tenían el signo de `atan2`
//! contrario al del objetivo). El tiempo de la NEB (5.0 s frente a los ~8 s
//! de la exploración) NO es un cambio de código: es la máquina/carga de esta
//! ejecución, y por eso los criterios de E2 son relativos al XPBD de la misma
//! ejecución. Como las cifras de recorrido no cambian, los suelos y techos de
//! los tests de abajo (≈20 % bajo lo medido el suelo, 25-40 % sobre lo medido
//! el techo) siguen vigentes.
//!
//! Los umbrales de la spec NO se han bajado para que pasen: lo que no cumple
//! está `#[ignore]` con su motivo y, al lado, hay un test ACTIVO que fija lo
//! que el Newton sí garantiza hoy (regresión), para que mejorar el modelo de
//! energía en el SDD siguiente se note y no se pueda empeorar sin querer.

use engine::bar_hinge::reconstruct_positions;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::newton_fold::fold_fraction;
use engine::physics::{max_bar_strain, Material, PhysicsParams, PhysicsSession, SolverKind};
use nalgebra::Point3;

const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");
const MIURA_4X4: &str = include_str!("fixtures/miura_4x4.json");
const WATERBOMB_3X3: &str = include_str!("fixtures/waterbomb_3x3.json");
const WATERBOMB_6X6: &str = include_str!("fixtures/waterbomb_6x6.json");

/// Sesión con el solver pedido, lista para construir el recorrido. Se pasa por
/// `folded_from_pattern` y luego se fuerza el camino de física con
/// `precompute_trajectory`: es lo que significa «Miura forzado a física».
fn sesion(json: &str, solver: SolverKind) -> PhysicsSession {
    let cp = CreasePattern::from_json_str(json).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    s.solver = solver;
    s
}

/// Lo que se mide de un recorrido de `muestras` muestras.
struct Recorrido {
    /// Fracción de plegado del último fotograma (`fold_fraction`).
    fraccion: f64,
    /// Estirado máximo de barra sobre TODOS los fotogramas.
    estirado: f64,
    /// Fracción de plegado en 21 puntos del mando (20 tramos).
    en_20_tramos: Vec<f64>,
    /// Todas las coordenadas de todos los fotogramas son finitas.
    finito: bool,
    sesion: PhysicsSession,
}

fn recorre(json: &str, solver: SolverKind, muestras: usize) -> Recorrido {
    recorre_sesion(sesion(json, solver), muestras)
}

/// Como [`recorre`] pero con el calendario de objetivos del camino RÍGIDO que
/// trae la sesión recién creada (`folded_from_pattern`), tomado ANTES de que
/// `precompute_trajectory` lo sustituya por el de física (cambio
/// `modelo-energia-plegado`, F1).
fn recorre_con_calendario(json: &str, muestras: usize) -> Recorrido {
    let mut s = sesion(json, SolverKind::Newton);
    s.adopt_fold_targets_from_trajectory().expect("el camino rígido da un calendario válido");
    recorre_sesion(s, muestras)
}

fn recorre_sesion(mut s: PhysicsSession, muestras: usize) -> Recorrido {
    s.precompute_trajectory(muestras);
    let tr = s.trajectory.as_ref().expect("hay recorrido");
    let mut out = vec![Point3::origin(); s.state.positions.len()];
    let mut estirado = 0.0f64;
    let mut finito = true;
    for k in 0..=muestras {
        tr.write_into(k as f64 / muestras as f64, &mut out);
        estirado = estirado.max(max_bar_strain(&out, &s.state.bars));
        finito &= out.iter().all(|p| p.coords.iter().all(|c| c.is_finite()));
    }
    tr.write_into(1.0, &mut out);
    let fraccion = fold_fraction(&out, &s.hinges);
    let en_20_tramos = (0..=20)
        .map(|k| {
            tr.write_into(k as f64 / 20.0, &mut out);
            fold_fraction(&out, &s.hinges)
        })
        .collect();
    Recorrido { fraccion, estirado, en_20_tramos, finito, sesion: s }
}

/// Tramos (de los 20 del mando) en que el plegado RETROCEDE al subir el mando.
fn tramos_en_contra(r: &Recorrido) -> usize {
    r.en_20_tramos.windows(2).filter(|w| w[1] < w[0] - 1e-9).count()
}

// ---------------------------------------------------------------------------
// P5 — waterbomb 3×3
// ---------------------------------------------------------------------------

/// Criterio P5 de la spec, con sus umbrales ORIGINALES: waterbomb 3×3 con
/// fracción ≥ 0.85 y estirado ≤ 3 %.
///
/// Con la energía actual (`k_fold = 1` frente a `k_stretch = 100`, objetivo
/// uniforme `directed_fold_target`) el Newton converge a un mínimo local
/// estacionario (0.372 / 7.26 %, ~5 iteraciones por muestra, sin LM): menos
/// estirado que XPBD (16.76 %) pero también menos plegado (XPBD 0.658). Ningún
/// `h` ni `γ` del barrido lo arregla (ver `barrido_newton`), así que el cuello
/// no es el optimizador sino el paisaje de energía. Se resolverá en el SDD del
/// modelo de energía (objetivos coherentes por pliegue y arranque desde un
/// recorrido factible).
#[test]
#[ignore = "P5: con la energia actual Newton converge a un minimo local en el waterbomb \
            (0.372 / 7.26 % frente a >=0.85 / <=3 %); se resolvera en el SDD del modelo de energia"]
fn p5_waterbomb_3x3_cumple_los_umbrales_de_la_spec() {
    let r = recorre(WATERBOMB_3X3, SolverKind::Newton, 120);
    assert!(r.finito);
    assert!(r.fraccion >= 0.85, "fraccion {:.3} < 0.85", r.fraccion);
    assert!(r.estirado <= 0.03, "estirado {:.2} % > 3 %", r.estirado * 100.0);
}

/// GARANTIZA lo que el Newton cumple HOY en el waterbomb 3×3 (regresión, no
/// aceptación de P5).
///
/// # MEDIDO (ci, 120 muestras)
///
/// Newton: fracción 0.372, estirado 7.26 %, máx. 16 iteraciones, 0 muestras con
/// LM. XPBD: 0.658, 16.76 %.
///
/// # De dónde salen los márgenes
///
/// - Suelo de fracción 0.30: ~20 % por debajo de lo medido. Si baja de ahí el
///   solver se ha vuelto peor plegando (la ejecución es determinista; el margen
///   cubre cambios legítimos de redondeo u orden de ensamblado).
/// - Techo de estirado 9 %: ~25 % por encima de lo medido, y aun así MUY por
///   debajo del 16.76 % de XPBD: es la ventaja real del Newton hoy.
/// - LM ≤ 12 muestras (el 10 % de 121): hoy son 0; un LM explosivo (muchas
///   muestras amortiguadas) delataría un Hessiano mal condicionado.
#[test]
fn waterbomb_3x3_newton_fija_lo_que_garantiza_hoy() {
    let n = recorre(WATERBOMB_3X3, SolverKind::Newton, 120);
    let x = recorre(WATERBOMB_3X3, SolverKind::Xpbd, 120);
    assert!(n.finito, "coordenadas no finitas en el recorrido de Newton");
    assert!(n.fraccion >= 0.30, "plegado por debajo del suelo medido: {:.3}", n.fraccion);
    assert!(
        n.estirado <= 0.09,
        "estirado por encima del techo medido: {:.2} %",
        n.estirado * 100.0
    );
    assert!(
        n.estirado < x.estirado,
        "Newton debe estirar menos que XPBD: {:.2} % vs {:.2} %",
        n.estirado * 100.0,
        x.estirado * 100.0
    );
    let st = n.sesion.newton_stats;
    assert!(st.lm_samples <= 12, "LM explosivo: {st:?}");
    assert!(st.iters_max <= n.sesion.newton_params.max_iters);
}

// ---------------------------------------------------------------------------
// F0 — la métrica a ±π
// ---------------------------------------------------------------------------

/// El ancla de la NEB (todas las creases a ±π con el signo del dibujo,
/// `reconstruct_positions`) es un pliegue TOTALMENTE cerrado: su fracción tiene
/// que ser 1.000. Antes de `dihedral_toward` daba 0.729 en el waterbomb 3×3
/// porque a ±π exactos el signo de `atan2` es ruido (13 de 48 pliegues con el
/// signo contrario al del objetivo y fracción 0 en cada uno).
#[test]
fn el_ancla_neb_del_waterbomb_3x3_cuenta_como_totalmente_plegada() {
    let cp = CreasePattern::from_json_str(WATERBOMB_3X3).unwrap();
    let s = sesion(WATERBOMB_3X3, SolverKind::Newton);
    let objetivo: Vec<f64> = cp
        .creases
        .iter()
        .map(|c| match c.assignment {
            CreaseAssignment::Mountain => -std::f64::consts::PI,
            CreaseAssignment::Valley => std::f64::consts::PI,
            _ => 0.0,
        })
        .collect();
    let ancla = reconstruct_positions(&cp, &objetivo);
    let f = fold_fraction(&ancla, &s.hinges);
    assert!((f - 1.0).abs() < 1e-9, "fraccion del ancla {f:.3} (antes de la correccion 0.729)");
}

// ---------------------------------------------------------------------------
// P6 — Miura 4×4 forzado a física
// ---------------------------------------------------------------------------

/// Criterio P6 de la spec, con sus umbrales ORIGINALES: Miura 4×4 forzado al
/// camino de física con fracción ≥ 0.95 y estirado ≤ 1 %. ACTIVO desde el
/// calendario de objetivos (cambio `modelo-energia-plegado`, F1).
///
/// # Procedencia
///
/// Con objetivo UNIFORME el Newton da 0.969 / 1.43 % (la fracción cumple, el
/// estirado no; XPBD 0.935 / 1.13 %). Con el calendario del camino rígido y
/// `k_fold` ×10 (`SCHEDULE_K_FOLD_SCALE`) —el objetivo de cada pliegue deja de
/// ser el uniforme `signo·π·progreso` y pasa a ser el ángulo que ese pliegue
/// lleva en el fotograma rígido— se mide lo de la tabla de
/// `p6_miura_4x4_calendario_vs_uniforme`.
#[test]
fn p6_miura_4x4_forzado_cumple_los_umbrales_de_la_spec() {
    let r = recorre_con_calendario(MIURA_4X4, 120);
    assert!(r.finito);
    assert!(r.fraccion >= 0.95, "fraccion {:.3} < 0.95", r.fraccion);
    assert!(r.estirado <= 0.01, "estirado {:.2} % > 1 %", r.estirado * 100.0);
}

/// Mide P6 con objetivo uniforme y con calendario, los imprime y fija la mejora.
///
/// # MEDIDO (ci, 120 muestras, 2026-10-03, rama `feat/modelo-energia`;
/// `cargo test -p engine --profile ci --test newton_fold_test p6_miura_4x4_calendario -- --nocapture`)
///
/// | objetivo   | fracción | estirado | iters máx. | LM | TOI |
/// |------------|----------|----------|------------|----|-----|
/// | uniforme   | 0.9689   | 1.434 %  | 5          | 0  | —   |
/// | calendario | 0.9892   | 0.376 %  | 4          | 0  | 0   |
///
/// El diseño esperaba ~0.996 / 0.45 % (medido con otra configuración en la
/// exploración); la medida de esta rama es 0.989 / 0.376 %: algo menos plegado
/// y menos estirado, y cumple P6 (≥ 0.95 / ≤ 1 %) con margen en las dos.
#[test]
fn p6_miura_4x4_calendario_vs_uniforme() {
    let u = recorre(MIURA_4X4, SolverKind::Newton, 120);
    let c = recorre_con_calendario(MIURA_4X4, 120);
    println!("P6 uniforme : fraccion {:.4} estirado {:.3} %", u.fraccion, u.estirado * 100.0);
    println!(
        "P6 calendario: fraccion {:.4} estirado {:.3} % iters_max {} lm {} toi {}",
        c.fraccion,
        c.estirado * 100.0,
        c.sesion.newton_stats.iters_max,
        c.sesion.newton_stats.lm_samples,
        c.sesion.newton_stats.toi_samples
    );
    // El uniforme sigue siendo EXACTAMENTE el de F0 (el calendario es opt-in).
    assert!((u.fraccion - 0.9689).abs() < 5e-4 && (u.estirado - 0.01434).abs() < 5e-5);
    // El calendario mejora las DOS cosas, no una a costa de la otra.
    assert!(c.fraccion > u.fraccion, "{:.4} vs {:.4}", c.fraccion, u.fraccion);
    assert!(c.estirado < u.estirado, "{:.4} vs {:.4}", c.estirado, u.estirado);
    assert!(c.finito && c.sesion.newton_stats.iters_max <= 20, "N8");
}

/// CONTROL F2 preliminar (lote 1 de la barrera): el Miura 4×4 con calendario
/// (F1) y la barrera ENCENDIDA no empeora P6. Es un control, no el gate: el
/// Miura casi no tiene contactos, y lo que se mira es que la barrera no estorba.
/// `cargo test -p engine --profile ci --test newton_fold_test control_f2 -- --ignored --nocapture`
#[test]
#[ignore = "control del experimento de contacto; se mide con --ignored"]
fn control_f2_miura_4x4_calendario_con_barrera_no_empeora_p6() {
    use engine::newton_fold::BarrierParams;
    let mut s = sesion(MIURA_4X4, SolverKind::Newton);
    s.adopt_fold_targets_from_trajectory().expect("calendario");
    s.newton_params.barrier = Some(BarrierParams { dhat_over_gap: 4.0, kappa_over_kstretch: 1.0 });
    let r = recorre_sesion(s, 120);
    println!(
        "F2 control Miura 4x4 + barrera: fraccion {:.4} estirado {:.3} % iters_max {} lm {} toi {}",
        r.fraccion,
        r.estirado * 100.0,
        r.sesion.newton_stats.iters_max,
        r.sesion.newton_stats.lm_samples,
        r.sesion.newton_stats.toi_samples
    );
    assert!(r.finito);
    assert!(r.fraccion >= 0.95, "fraccion {:.3} < 0.95", r.fraccion);
    assert!(r.estirado <= 0.01, "estirado {:.2} % > 1 %", r.estirado * 100.0);
}

/// GARANTIZA lo que el Newton cumple HOY en el Miura 4×4 forzado a física: la
/// mitad de P6 que sí pasa (fracción ≥ 0.95) y un techo de estirado medido.
///
/// # MEDIDO (ci, 120 muestras)
///
/// Newton 0.969 / 1.43 %, máx. 5 iteraciones, 0 LM; XPBD 0.935 / 1.13 %. El
/// suelo 0.95 es el de la spec (se cumple con 0.019 de margen); el techo de
/// estirado 2 % deja un ~40 % sobre lo medido.
#[test]
fn miura_4x4_forzado_newton_pliega_y_no_estira_de_mas() {
    let r = recorre(MIURA_4X4, SolverKind::Newton, 120);
    assert!(r.finito);
    assert!(r.fraccion >= 0.95, "fraccion {:.3} < 0.95", r.fraccion);
    assert!(r.estirado <= 0.02, "estirado {:.2} % > 2 %", r.estirado * 100.0);
    assert_eq!(r.sesion.newton_stats.lm_samples, 0, "el Miura no debia necesitar LM");
}

// ---------------------------------------------------------------------------
// P7 — non_rigid sin tramos en contra
// ---------------------------------------------------------------------------

/// GARANTIZA (P7): subir el mando no hace RETROCEDER el plegado en `non_rigid`.
///
/// Se lee el recorrido de 120 muestras en 20 tramos del mando. MEDIDO: XPBD
/// tiene 1 tramo en contra (0.855 -> 0.805 en el tramo 18); Newton, 0.
///
/// Honestidad sobre el alcance: en `non_rigid` el Newton llega solo a 0.207
/// (XPBD 0.976), con mesetas donde la muestra no avanza (la CCD acota el paso).
/// Cumple la letra de P7 —el plegado nunca desciende— pero no es una victoria
/// de calidad: es la misma limitación del paisaje de energía.
#[test]
fn p7_non_rigid_no_tiene_tramos_en_contra_del_mando() {
    let r = recorre(NON_RIGID, SolverKind::Newton, 120);
    assert!(r.finito);
    assert_eq!(tramos_en_contra(&r), 0, "tramos en contra: {:?}", r.en_20_tramos);
    let x = recorre(NON_RIGID, SolverKind::Xpbd, 120);
    assert_eq!(tramos_en_contra(&x), 1, "la linea base XPBD tiene 1 tramo en contra");
}

// ---------------------------------------------------------------------------
// N8 — iteraciones por muestra
// ---------------------------------------------------------------------------

/// GARANTIZA (N8): ninguna muestra de ningún patrón supera las 20 iteraciones
/// de Newton, y hay una entrada de estadística por muestra (121).
///
/// MEDIDO: máx. 20 en `non_rigid` (con LM), 16 en waterbomb 3×3, 7 en Miura 4×4.
#[test]
fn n8_ninguna_muestra_pasa_de_20_iteraciones() {
    for (nombre, json) in
        [("non_rigid", NON_RIGID), ("miura 4x4", MIURA_4X4), ("waterbomb 3x3", WATERBOMB_3X3)]
    {
        let r = recorre(json, SolverKind::Newton, 120);
        let st = r.sesion.newton_stats;
        assert_eq!(st.samples, 121, "{nombre}: una entrada por muestra");
        assert!(st.iters_max <= 20, "{nombre}: {} iteraciones en una muestra", st.iters_max);
        assert!(st.iters_sum <= 20 * st.samples, "{nombre}: {st:?}");
    }
}

// ---------------------------------------------------------------------------
// N8 — coste (medido, #[ignore]: los tiempos dependen de la máquina)
// ---------------------------------------------------------------------------

/// Milisegundos del recorrido completo y p95 por muestra (cada `step` construye
/// una muestra; `begin_trajectory` construye el fotograma 0).
fn coste(json: &str) -> (f64, f64) {
    use std::time::Instant;
    let mut s = sesion(json, SolverKind::Newton);
    let mut ms = Vec::new();
    let t0 = Instant::now();
    s.begin_trajectory(120);
    ms.push(t0.elapsed().as_secs_f64() * 1e3);
    while !s.trajectory_is_ready() {
        let t = Instant::now();
        s.step();
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let total = t0.elapsed().as_secs_f64() * 1e3;
    ms.sort_by(|a, b| a.total_cmp(b));
    (total, ms[(ms.len() as f64 * 0.95) as usize - 1])
}

/// Presupuesto N8 sobre el waterbomb 3×3: p95 ≤ 6 ms/muestra y ≤ 1.5 s en total.
///
/// MEDIDO (ci): 270 ms en total, p95 4.8 ms: CUMPLE. Está `#[ignore]` porque los
/// tiempos de un runner de CI son ruido (decisión del diseño): se corre a mano
/// con `cargo test -p engine --profile ci --test newton_fold_test coste -- --ignored`.
#[test]
#[ignore = "coste medido a mano: los tiempos dependen de la maquina (3x3 cumple: 270 ms, p95 4.8 ms)"]
fn coste_waterbomb_3x3_dentro_del_presupuesto() {
    let (total, p95) = coste(WATERBOMB_3X3);
    println!("waterbomb 3x3: total {total:.0} ms, p95 {p95:.2} ms");
    assert!(p95 <= 6.0, "p95 {p95:.2} ms > 6 ms");
    assert!(total <= 1500.0, "total {total:.0} ms > 1500 ms");
}

/// Presupuesto N8 sobre la malla más grande medida (waterbomb 6×6, 85 vértices).
///
/// MEDIDO (ci): 1659 ms en total, p95 26.7 ms: NO CUMPLE. El coste es ~lineal en
/// grados de libertad (~0.42 ms por iteración en 3×3, ~1.8 ms en 6×6; el
/// ensamblado y el Cholesky no están optimizados) y el Newton cuesta ≈3.7× el
/// XPBD en esa malla. Se deja el test con el umbral original para que sea la
/// vara de medir de una optimización futura.
#[test]
#[ignore = "N8 coste en 6x6 NO se cumple: p95 26.7 ms frente a 6 ms y 1659 ms frente a 1500 ms; \
            requiere optimizar ensamblado/Cholesky"]
fn coste_waterbomb_6x6_dentro_del_presupuesto() {
    let (total, p95) = coste(WATERBOMB_6X6);
    println!("waterbomb 6x6: total {total:.0} ms, p95 {p95:.2} ms");
    assert!(p95 <= 6.0, "p95 {p95:.2} ms > 6 ms");
    assert!(total <= 1500.0, "total {total:.0} ms > 1500 ms");
}

// ---------------------------------------------------------------------------
// F0 — re-medición de las líneas base con la métrica corregida (#[ignore])
// ---------------------------------------------------------------------------

/// Imprime las cifras de las líneas base (fracción, estirado, iteraciones) con
/// la métrica de `dihedral_toward`, y las del afinado NEB del waterbomb 3×3 con
/// el relajador XPBD actual (tiempo, desenlace, fracción del extremo de la
/// banda, ancla). No afirma nada: es el origen de las cifras de la cabecera.
///
/// `cargo test -p engine --profile ci --test newton_fold_test medida_f0 -- --ignored --nocapture`
#[test]
#[ignore = "medida de lineas base (F0): imprime las cifras de la cabecera; ~10 s"]
fn medida_f0_lineas_base_y_neb() {
    use engine::physics::RefinementOutcome;
    use std::time::Instant;
    for (nombre, json) in
        [("waterbomb 3x3", WATERBOMB_3X3), ("miura 4x4", MIURA_4X4), ("non_rigid", NON_RIGID)]
    {
        for solver in [SolverKind::Newton, SolverKind::Xpbd] {
            let r = recorre(json, solver, 120);
            let st = r.sesion.newton_stats;
            println!(
                "{nombre} {solver:?}: fraccion {:.4} estirado {:.3} % en_contra {} | iters_max {} lm {} toi {}",
                r.fraccion,
                r.estirado * 100.0,
                tramos_en_contra(&r),
                st.iters_max,
                st.lm_samples,
                st.toi_samples
            );
        }
    }
    // Ancla de la NEB w3.
    let cp = CreasePattern::from_json_str(WATERBOMB_3X3).unwrap();
    let s = sesion(WATERBOMB_3X3, SolverKind::Xpbd);
    let objetivo: Vec<f64> = cp
        .creases
        .iter()
        .map(|c| match c.assignment {
            CreaseAssignment::Mountain => -std::f64::consts::PI,
            CreaseAssignment::Valley => std::f64::consts::PI,
            _ => 0.0,
        })
        .collect();
    let ancla = reconstruct_positions(&cp, &objetivo);
    println!("ancla w3: fraccion {:.4}", fold_fraction(&ancla, &s.hinges));
    // NEB w3 con el relajador XPBD.
    let mut s = sesion(WATERBOMB_3X3, SolverKind::Xpbd);
    s.precompute_trajectory(120);
    let t0 = Instant::now();
    assert!(s.begin_refinement(&cp), "la NEB debe arrancar");
    while s.is_refining() {
        s.step();
    }
    let t = t0.elapsed().as_secs_f64();
    let tr = s.trajectory.as_ref().unwrap();
    let mut out = vec![Point3::origin(); s.state.positions.len()];
    tr.write_into(1.0, &mut out);
    println!(
        "NEB w3: {t:.2} s, desenlace {:?}, fraccion extremo {:.4}, estirado extremo {:.3} %",
        s.last_refinement(),
        fold_fraction(&out, &s.hinges),
        max_bar_strain(&out, &s.state.bars) * 100.0
    );
    // Regresión de la NEB (cifras de la cabecera): adopta, baja el pico de
    // 16.76 % a 11.53 % (techo 14.5 %, ~25 % sobre lo medido) y el extremo es
    // el ancla, plegado por completo e isométrico.
    let Some(RefinementOutcome::Adopted { antes, despues }) = s.last_refinement() else {
        panic!("la NEB debia adoptar la banda: {:?}", s.last_refinement());
    };
    assert!((antes - 0.1676).abs() < 1e-3, "pico previo {antes}");
    assert!(despues <= 0.145, "pico de la banda {despues}");
    assert!(fold_fraction(&out, &s.hinges) >= 0.99);
}
