//! EXPERIMENTO DE CONTACTO del cambio `modelo-energia-plegado` (lote F2-2):
//! ¿una barrera tipo IPC evita el congelado por TOI del Newton en el apilado del
//! waterbomb, a un coste que permita B (E1) y/o C (E2)?
//!
//! Todo son medidas `#[ignore]` reproducibles; NO afirman nada (el gate lo
//! decide el usuario con las cifras). Imprimen la rejilla ENTERA, no solo la
//! mejor celda. Comandos (perfil `ci`, nunca debug):
//!
//! ```text
//! cargo test -p engine --profile ci --test contact_barrier_experiment control_sin_barrera -- --ignored --nocapture
//! cargo test -p engine --profile ci --test contact_barrier_experiment e1_retrazado        -- --ignored --nocapture
//! cargo test -p engine --profile ci --test contact_barrier_experiment e1_visor_calendario -- --ignored --nocapture
//! cargo test -p engine --profile ci --test contact_barrier_experiment e1_visor_uniforme   -- --ignored --nocapture
//! cargo test -p engine --profile ci --test contact_barrier_experiment e2_neb              -- --ignored --nocapture
//! CELDA=4,1 cargo test -p engine --profile ci --test contact_barrier_experiment coste_6x6 -- --ignored --nocapture
//! ```
//!
//! # Criterios FIJADOS antes de medir (decisión #2305/#2307; NO se editan)
//!
//! E1 (por variante, en al menos una semilla/objetivo y una celda; los seis a la
//! vez): 1 desviación ≤ 0.3 rad (a la banda/calendario, hasta k=120 sin reset;
//! NO aplica al objetivo UNIFORME, que no tiene calendario); 2 `toi_limited` ≤ 5 %
//! de las muestras; 3 fracción final ≥ 0.85; 4 estirado pico ≤ 3 % (del
//! recorrido COMPLETO: en B-retrazado, banda[0..k0] + Newton); 5 0 penetraciones;
//! 6 LM ≤ 10 % de las muestras.
//!
//! E2: tiempo ≤ 0.5·T_x, pico ≤ P_x (T_x y P_x del XPBD en la MISMA ejecución),
//! extremo 0.00 %, 0 penetraciones, desenlace Adopted; tope duro 2·T_x.
//!
//! Fracaso común: p95 por solve en 6x6 > 53.4 ms, o algún NaN.
//!
//! # Rejilla (FIJADA)
//!
//! `d̂/gap ∈ {1 (control negativo), 4, 8}` × `κ/k_stretch ∈ {0.1, 1, 10}`.

use engine::cp::CreasePattern;
use engine::newton_fold::targets::{FoldTargets, TargetSchedule};
use engine::newton_fold::{fold_fraction, solve_sample, BarrierParams, NewtonParams};
use engine::newton_fold::{NewtonStats, NewtonWorkspace};
use engine::physics::{
    dihedral_angle, dihedral_toward, max_bar_strain, BandRelaxer, HingeKind, Material,
    PhysicsParams, PhysicsSession, PhysicsState, RefinementOutcome, SolverKind,
};
use nalgebra::Point3;
use std::f64::consts::PI;
use std::time::Instant;

const WATERBOMB_3X3: &str = include_str!("fixtures/waterbomb_3x3.json");
const WATERBOMB_6X6: &str = include_str!("fixtures/waterbomb_6x6.json");

const MUESTRAS: usize = 120;
const DHATS: [f64; 3] = [1.0, 4.0, 8.0];
const KAPPAS: [f64; 3] = [0.1, 1.0, 10.0];

fn celdas() -> Vec<BarrierParams> {
    let mut v = Vec::new();
    for d in DHATS {
        for k in KAPPAS {
            v.push(BarrierParams { dhat_over_gap: d, kappa_over_kstretch: k });
        }
    }
    v
}

fn nombre(b: Option<BarrierParams>) -> String {
    match b {
        None => "sin barrera".to_string(),
        Some(b) => format!("d{:>1}/k{:<4}", b.dhat_over_gap, b.kappa_over_kstretch),
    }
}

/// Tope de tiempo por corrida, en segundos (`CAP_S`; por defecto 1200).
fn tope_s() -> f64 {
    std::env::var("CAP_S").ok().and_then(|v| v.parse().ok()).unwrap_or(1200.0)
}

fn sesion(json: &str) -> (CreasePattern, PhysicsSession) {
    let cp = CreasePattern::from_json_str(json).unwrap();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    s.solver = SolverKind::Xpbd;
    (cp, s)
}

/// La banda de la NEB real (XPBD) del patrón, calculada UNA vez, y la sesión que
/// la contiene (para la malla, las bisagras, el material y la CCD).
struct Banda {
    s: PhysicsSession,
    frames: Vec<Vec<Point3<f64>>>,
    /// Estado de partida del visor (papel plano sembrado, velocidades 0).
    plano: PhysicsState,
    /// Calendario de la banda (sin él, la desviación no se mide y vale 0).
    calendario: Option<TargetSchedule>,
}

fn banda(json: &str) -> Banda {
    let (cp, mut s) = sesion(json);
    let mut plano = s.state.clone();
    for v in plano.velocities.iter_mut() {
        *v = nalgebra::Vector3::zeros();
    }
    s.precompute_trajectory(MUESTRAS);
    let t0 = Instant::now();
    assert!(s.begin_refinement(&cp), "la NEB debe arrancar");
    while s.is_refining() {
        s.step();
    }
    println!(
        "[banda] NEB XPBD {:.2} s, desenlace {:?}",
        t0.elapsed().as_secs_f64(),
        s.last_refinement()
    );
    let frames = s.trajectory.as_ref().unwrap().frame_data().to_vec();
    let calendario =
        TargetSchedule::from_frames(&frames, &s.hinges).expect("calendario de la banda");
    Banda { s, frames, plano, calendario: Some(calendario) }
}

/// Lo que se registra de CADA muestra.
#[derive(Debug, Clone, Copy, Default)]
struct Muestra {
    k: usize,
    toi: bool,
    iters: usize,
    lm: bool,
    desv_max: f64,
    desv_media: f64,
    estirado: f64,
    penetra: bool,
    pares: usize,
    excluidos: usize,
    rebuilds: usize,
    ms: f64,
    mov: f64,
}

fn wrap(a: f64) -> f64 {
    let mut x = (a + PI) % (2.0 * PI);
    if x < 0.0 {
        x += 2.0 * PI;
    }
    x - PI
}

/// (máx., media) de `|θ − calendario|` sobre las bisagras `Fold` con objetivo.
fn desviacion(
    s: &PhysicsSession,
    pos: &[Point3<f64>],
    cal: &TargetSchedule,
    progreso: f64,
) -> (f64, f64) {
    let (mut mx, mut sum, mut n) = (0.0f64, 0.0, 0usize);
    for (i, h) in s.hinges.iter().enumerate() {
        if h.kind != HingeKind::Fold || h.target_angle == 0.0 {
            continue;
        }
        let th = dihedral_toward(dihedral_angle(pos, h.i, h.j, h.flap_a, h.flap_b), h.target_angle);
        let d = wrap(th - cal.at(i, progreso)).abs();
        mx = mx.max(d);
        sum += d;
        n += 1;
    }
    (mx, if n > 0 { sum / n as f64 } else { 0.0 })
}

/// `π − |θ|` por bisagra `Fold` con objetivo, al final: (media, máx.).
fn delta_final(s: &PhysicsSession, pos: &[Point3<f64>]) -> (f64, f64) {
    let (mut mx, mut sum, mut n) = (0.0f64, 0.0, 0usize);
    for h in &s.hinges {
        if h.kind != HingeKind::Fold || h.target_angle == 0.0 {
            continue;
        }
        let th = dihedral_toward(dihedral_angle(pos, h.i, h.j, h.flap_a, h.flap_b), h.target_angle);
        let d = PI - th.abs();
        mx = mx.max(d);
        sum += d;
        n += 1;
    }
    (if n > 0 { sum / n as f64 } else { 0.0 }, mx)
}

#[derive(Debug, Clone)]
struct Corrida {
    muestras: Vec<Muestra>,
    /// ¿Se abortó por tiempo?
    cortada: bool,
    nan: bool,
    fraccion: f64,
    delta_medio: f64,
    delta_max: f64,
    /// Pico de estirado del tramo Newton / del recorrido compuesto.
    pico_newton: f64,
    pico_compuesto: f64,
    total_s: f64,
}

/// Una corrida de Newton desde `semilla` (estado ya situado en el fotograma
/// `k_ini − 1`), muestras `k_ini..=120`, con el objetivo y la barrera dados. El
/// workspace VIVE toda la corrida (el patrón crece con los contactos).
/// `prefijo` = fotogramas de banda ya recorridos (para el pico compuesto).
#[allow(clippy::too_many_arguments)]
fn corre(
    b: &Banda,
    semilla: &PhysicsState,
    k_ini: usize,
    tgt: &FoldTargets,
    barrera: Option<BarrierParams>,
    prefijo: &[Vec<Point3<f64>>],
) -> Corrida {
    let s = &b.s;
    let mut st = semilla.clone();
    let mut ws = NewtonWorkspace::default();
    let p = NewtonParams { barrier: barrera, ..NewtonParams::default() };
    let mut out = Corrida {
        muestras: Vec::new(),
        cortada: false,
        nan: false,
        fraccion: 0.0,
        delta_medio: 0.0,
        delta_max: 0.0,
        pico_newton: 0.0,
        pico_compuesto: prefijo
            .iter()
            .map(|f| max_bar_strain(f, &s.state.bars))
            .fold(0.0, f64::max),
        total_s: 0.0,
    };
    let t_all = Instant::now();
    for k in k_ini..=MUESTRAS {
        let prog = k as f64 / MUESTRAS as f64;
        let antes = st.positions.clone();
        let t0 = Instant::now();
        let inf = solve_sample(
            &mut st,
            &s.hinges,
            &s.material,
            &s.mesh,
            &s.ccd,
            s.safety,
            &s.pinned,
            prog,
            &p,
            tgt,
            &mut ws,
        );
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        let fin = st.positions.iter().all(|q| q.coords.iter().all(|c| c.is_finite()));
        out.nan |= !fin;
        let est = max_bar_strain(&st.positions, &s.state.bars);
        let pen = fin && engine::ccd::self_intersects(&s.mesh, &st.positions);
        let (dm, dmed) =
            b.calendario.as_ref().map_or((0.0, 0.0), |c| desviacion(s, &st.positions, c, prog));
        let mov = st.positions.iter().zip(&antes).map(|(a, c)| (a - c).norm()).fold(0.0, f64::max);
        out.pico_newton = out.pico_newton.max(est);
        out.pico_compuesto = out.pico_compuesto.max(est);
        out.muestras.push(Muestra {
            k,
            toi: inf.toi_limited,
            iters: inf.iters,
            lm: inf.lm_used,
            desv_max: dm,
            desv_media: dmed,
            estirado: est,
            penetra: pen,
            pares: inf.barrier_pairs,
            excluidos: inf.barrier_excluded,
            rebuilds: inf.pattern_rebuilds,
            ms,
            mov,
        });
        if out.nan || t_all.elapsed().as_secs_f64() > tope_s() {
            out.cortada = !out.nan;
            break;
        }
    }
    out.total_s = t_all.elapsed().as_secs_f64();
    out.fraccion = fold_fraction(&st.positions, &s.hinges);
    let (dmed, dmax) = delta_final(s, &st.positions);
    out.delta_medio = dmed;
    out.delta_max = dmax;
    out
}

fn pct(v: &[Muestra], f: impl Fn(&Muestra) -> bool) -> f64 {
    if v.is_empty() {
        return 100.0;
    }
    100.0 * v.iter().filter(|m| f(m)).count() as f64 / v.len() as f64
}

fn percentil(mut v: Vec<f64>, q: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[(((v.len() as f64) * q).ceil() as usize).clamp(1, v.len()) - 1]
}

/// Los seis criterios de E1 sobre una corrida. `None` = no aplica.
/// `aplica_desv`: el objetivo UNIFORME no tiene calendario al que desviarse.
fn criterios(c: &Corrida, aplica_desv: bool) -> [Option<bool>; 6] {
    let m = &c.muestras;
    let desv = m.iter().map(|x| x.desv_max).fold(0.0, f64::max);
    let ok = !c.nan && !c.cortada && !m.is_empty();
    [
        if aplica_desv { Some(ok && desv <= 0.3) } else { None },
        Some(ok && pct(m, |x| x.toi) <= 5.0),
        Some(ok && c.fraccion >= 0.85),
        Some(ok && c.pico_compuesto <= 0.03),
        Some(ok && !m.iter().any(|x| x.penetra)),
        Some(ok && pct(m, |x| x.lm) <= 10.0),
    ]
}

fn marca(c: Option<bool>) -> &'static str {
    match c {
        Some(true) => "OK",
        Some(false) => "NO",
        None => "n/a",
    }
}

fn pasa(cr: &[Option<bool>; 6]) -> bool {
    cr.iter().all(|c| c.unwrap_or(true))
}

fn cabecera() {
    println!(
        "| fila | celda | desv.max | toi% | fracc | pico comp% | pico Nwt% | pen | LM% | cong% | it.max | pares max | excl | rebuilds | p95 ms | tot s | delta med/max | C1 C2 C3 C4 C5 C6 | E1 |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
}

fn fila(etq: &str, barrera: Option<BarrierParams>, c: &Corrida, aplica_desv: bool) -> bool {
    let m = &c.muestras;
    let cr = criterios(c, aplica_desv);
    let desv = m.iter().map(|x| x.desv_max).fold(0.0, f64::max);
    let ok = pasa(&cr);
    println!(
        "| {etq} | {} | {:.3} | {:.1} | {:.3} | {:.2} | {:.2} | {} | {:.1} | {:.1} | {} | {} | {} | {} | {:.1} | {:.1} | {:.4}/{:.4} | {} | {} |{}",
        nombre(barrera),
        desv,
        pct(m, |x| x.toi),
        c.fraccion,
        c.pico_compuesto * 100.0,
        c.pico_newton * 100.0,
        m.iter().filter(|x| x.penetra).count(),
        pct(m, |x| x.lm),
        pct(m, |x| x.mov < 1e-9),
        m.iter().map(|x| x.iters).max().unwrap_or(0),
        m.iter().map(|x| x.pares).max().unwrap_or(0),
        m.iter().map(|x| x.excluidos).max().unwrap_or(0),
        m.iter().map(|x| x.rebuilds).sum::<usize>(),
        percentil(m.iter().map(|x| x.ms).collect(), 0.95),
        c.total_s,
        c.delta_medio,
        c.delta_max,
        cr.iter().map(|c| marca(*c)).collect::<Vec<_>>().join(" "),
        if ok { "**PASA**" } else { "no" },
        match (c.nan, c.cortada) {
            (true, _) => " NaN",
            (_, true) => " CORTADA por tiempo",
            _ => "",
        }
    );
    ok
}

/// Traza compacta de las muestras alrededor del escape de la banda (k≈81-95).
fn traza(c: &Corrida, desde: usize, hasta: usize) {
    for m in c.muestras.iter().filter(|m| m.k >= desde && m.k <= hasta) {
        println!(
            "    k={:>3} toi={} it={:>2} lm={} desv={:.3}/{:.3} mov={:.2e} est={:.2}% pares={}",
            m.k,
            u8::from(m.toi),
            m.iters,
            u8::from(m.lm),
            m.desv_max,
            m.desv_media,
            m.mov,
            m.estirado * 100.0,
            m.pares
        );
    }
}

fn semilla_de_banda(b: &Banda, k0: usize) -> PhysicsState {
    let mut st = b.plano.clone();
    st.positions = b.frames[k0].clone();
    st
}

fn cal_banda(b: &Banda, escala: Option<f64>) -> FoldTargets {
    let c = b.calendario.clone().expect("calendario de la banda");
    FoldTargets::Schedule(match escala {
        Some(e) => c.with_k_fold_scale(e),
        None => c,
    })
}

// ---------------------------------------------------------------------------
// 3.4 — CONTROL sin barrera
// ---------------------------------------------------------------------------

/// CONTROL: sin barrera (k_fold ×10 y ×1) el Newton debe reproducir el escape de
/// la banda w3 en k≈81–95 (`toi_limited`, 1 iteración, ángulos congelados). Si
/// NO se reproduce el experimento es INVÁLIDO. Se prueba desde las semillas
/// k0 ∈ {0, 60, 90} y desde plano (visor) con calendario y con objetivo uniforme.
#[test]
#[ignore = "medida del experimento de contacto (control); ~1-2 min"]
fn control_sin_barrera() {
    let b = banda(WATERBOMB_3X3);
    cabecera();
    let mut reproduce = false;
    for (etq, escala) in [("calx10", None), ("calx1", Some(1.0))] {
        for k0 in [0usize, 60, 90] {
            let tgt = cal_banda(&b, escala);
            let c = corre(&b, &semilla_de_banda(&b, k0), k0 + 1, &tgt, None, &b.frames[..=k0]);
            fila(&format!("retraz k0={k0} {etq}"), None, &c, true);
            // Escape: muestra con toi y <=1 iteración entre k 75..=100 y la
            // desviación posterior supera 0.3.
            let escapa =
                c.muestras.iter().any(|m| m.k >= 75 && m.k <= 100 && m.toi && m.iters <= 1)
                    && c.muestras.last().is_some_and(|m| m.desv_max > 0.3);
            let primera = c.muestras.iter().find(|m| m.toi && m.iters <= 1).map(|m| m.k);
            let primera_toi = c.muestras.iter().find(|m| m.toi).map(|m| m.k);
            println!("    escape en k 75-100 (toi, <=1 iter) con desv final>0.3: {escapa}; primer toi k={primera_toi:?}; primer congelado (toi, <=1 iter) k={primera:?}");
            if escapa {
                reproduce = true;
                traza(&c, 78, 100);
            }
        }
        let tgt = cal_banda(&b, escala);
        let c = corre(&b, &b.plano, 0, &tgt, None, &[]);
        fila(&format!("visor cal {etq}"), None, &c, true);
        let escapa = c.muestras.iter().any(|m| m.k >= 75 && m.k <= 100 && m.toi && m.iters <= 1);
        println!("    toi con <=1 iter en k 75-100: {escapa}");
        reproduce |= escapa && c.muestras.last().is_some_and(|m| m.desv_max > 0.3);
    }
    let c = corre(&b, &b.plano, 0, &FoldTargets::Uniform, None, &[]);
    fila("visor uniforme", None, &c, false);
    println!("CONTROL reproduce el escape: {reproduce}");
}

// ---------------------------------------------------------------------------
// 3.5 — E1 B-retrazado
// ---------------------------------------------------------------------------

#[test]
#[ignore = "medida del experimento de contacto (E1, B-retrazado); varios minutos"]
fn e1_retrazado() {
    let b = banda(WATERBOMB_3X3);
    cabecera();
    let mut pasan = 0;
    for k0 in [0usize, 60, 90] {
        // Prefijo de la banda (publicado): pico del tramo banda[0..=k0].
        let pre =
            b.frames[..=k0].iter().map(|f| max_bar_strain(f, &b.s.state.bars)).fold(0.0, f64::max);
        println!("| semilla k0={k0}: pico del prefijo de banda {:.2} % |", pre * 100.0);
        let tgt = cal_banda(&b, None);
        let c = corre(&b, &semilla_de_banda(&b, k0), k0 + 1, &tgt, None, &b.frames[..=k0]);
        fila(&format!("retraz k0={k0}"), None, &c, true);
        for celda in celdas() {
            let c =
                corre(&b, &semilla_de_banda(&b, k0), k0 + 1, &tgt, Some(celda), &b.frames[..=k0]);
            pasan += usize::from(fila(&format!("retraz k0={k0}"), Some(celda), &c, true));
        }
    }
    println!("celdas que PASAN E1 (B-retrazado): {pasan}");
}

// ---------------------------------------------------------------------------
// 3.6 — E1 B-visor (desde plano)
// ---------------------------------------------------------------------------

fn e1_visor(tgt: FoldTargets, etq: &str, aplica_desv: bool) {
    let b = banda(WATERBOMB_3X3);
    cabecera();
    let c = corre(&b, &b.plano, 0, &tgt, None, &[]);
    fila(etq, None, &c, aplica_desv);
    let mut pasan = 0;
    for celda in celdas() {
        let c = corre(&b, &b.plano, 0, &tgt, Some(celda), &[]);
        pasan += usize::from(fila(etq, Some(celda), &c, aplica_desv));
    }
    println!("celdas que PASAN E1 ({etq}): {pasan}");
}

#[test]
#[ignore = "medida del experimento de contacto (E1, B-visor con calendario de la banda)"]
fn e1_visor_calendario() {
    let b = banda(WATERBOMB_3X3);
    e1_visor(cal_banda(&b, None), "visor cal", true);
}

/// Cuenta para el gate (decisión #2307): la única variante no circular.
#[test]
#[ignore = "medida del experimento de contacto (E1, B-visor con objetivo UNIFORME; cuenta para el gate)"]
fn e1_visor_uniforme() {
    e1_visor(FoldTargets::Uniform, "visor uniforme", false);
}

// ---------------------------------------------------------------------------
// 3.7 — E2: la NEB real con el relajador XPBD y con Newton+barrera
// ---------------------------------------------------------------------------

struct ResultadoNeb {
    t: f64,
    desenlace: Option<RefinementOutcome>,
    cortada: bool,
    progreso: f64,
    extremo_fraccion: f64,
    extremo_estirado: f64,
    penetraciones: usize,
    stats: NewtonStats,
}

fn neb(json: &str, relajador: BandRelaxer, tope: Option<f64>) -> ResultadoNeb {
    let (cp, mut s) = sesion(json);
    s.precompute_trajectory(MUESTRAS);
    s.band_relaxer = relajador;
    assert!(s.begin_refinement(&cp), "la NEB debe arrancar");
    let t0 = Instant::now();
    let mut cortada = false;
    let mut progreso = 1.0;
    while s.is_refining() {
        s.step();
        if let Some(tp) = tope {
            if t0.elapsed().as_secs_f64() > tp {
                cortada = true;
                progreso = s.refinement_progress().unwrap_or(0.0);
                break;
            }
        }
    }
    let t = t0.elapsed().as_secs_f64();
    let fr = s.trajectory.as_ref().unwrap().frame_data().to_vec();
    let ultima = fr.last().unwrap();
    let penetraciones = if cortada {
        0
    } else {
        (1..fr.len() - 1).filter(|&k| engine::ccd::self_intersects(&s.mesh, &fr[k])).count()
    };
    ResultadoNeb {
        t,
        desenlace: s.last_refinement(),
        cortada,
        progreso,
        extremo_fraccion: fold_fraction(ultima, &s.hinges),
        extremo_estirado: max_bar_strain(ultima, &s.state.bars),
        penetraciones,
        stats: s.band_newton_stats,
    }
}

#[test]
#[ignore = "medida del experimento de contacto (E2, NEB real w3); minutos"]
fn e2_neb() {
    let x = neb(WATERBOMB_3X3, BandRelaxer::Xpbd, None);
    let Some(RefinementOutcome::Adopted { antes, despues }) = x.desenlace else {
        panic!("el XPBD debia adoptar: {:?}", x.desenlace);
    };
    let (tx, px) = (x.t, despues);
    println!(
        "[E2] XPBD: T_x {tx:.2} s, pico {:.3} % ({:.3} -> {:.3} %), extremo fracc {:.4} estirado {:.4} %, pen {}",
        px * 100.0,
        antes * 100.0,
        despues * 100.0,
        x.extremo_fraccion,
        x.extremo_estirado * 100.0,
        x.penetraciones
    );
    println!(
        "| celda | T s | T/T_x | pico % | desenlace | extremo fracc | extremo est % | pen | tiempo<=0.5Tx | pico<=Px | extremo 0.00% | pen=0 | Adopted | tope 2Tx | E2 | it.max | toi muestras/imagenes | pares max | rebuilds |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for celda in celdas() {
        let r = neb(WATERBOMB_3X3, BandRelaxer::Newton(celda), Some(2.0 * tx));
        let pico = match r.desenlace {
            Some(RefinementOutcome::Adopted { despues, .. }) => Some(despues),
            Some(RefinementOutcome::NotWorthIt { mejor, .. }) => Some(mejor),
            _ => None,
        };
        let adopted = matches!(r.desenlace, Some(RefinementOutcome::Adopted { .. }));
        let c1 = !r.cortada && r.t <= 0.5 * tx;
        let c2 = pico.is_some_and(|p| p <= px);
        let c3 = r.extremo_estirado < 5e-5;
        let c4 = !r.cortada && r.penetraciones == 0;
        let c5 = adopted;
        let c6 = !r.cortada;
        let ok = c1 && c2 && c3 && c4 && c5 && c6;
        let b = |v: bool| if v { "OK" } else { "NO" };
        println!(
            "| {} | {:.2}{} | {:.2} | {} | {:?} | {:.4} | {:.4} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {}/{} | {} | {} |",
            nombre(Some(celda)),
            r.t,
            if r.cortada { format!(" (CORTADA al {:.1} % del afinado)", r.progreso * 100.0) } else { String::new() },
            r.t / tx,
            pico.map_or("-".into(), |p| format!("{:.3}", p * 100.0)),
            r.desenlace.map(|d| match d {
                RefinementOutcome::Adopted { .. } => "Adopted",
                RefinementOutcome::NotWorthIt { .. } => "NotWorthIt",
                RefinementOutcome::NoCleanBand { .. } => "NoCleanBand",
            }),
            r.extremo_fraccion,
            r.extremo_estirado * 100.0,
            r.penetraciones,
            b(c1),
            b(c2),
            b(c3),
            b(c4),
            b(c5),
            b(c6),
            if ok { "**PASA**" } else { "no" },
            r.stats.iters_max,
            r.stats.toi_samples,
            r.stats.samples,
            r.stats.barrier_pairs_max,
            r.stats.pattern_rebuilds,
        );
    }
}

// ---------------------------------------------------------------------------
// 3.8 — coste 6x6 con pares activos reales
// ---------------------------------------------------------------------------

fn celda_env() -> BarrierParams {
    let v = std::env::var("CELDA").unwrap_or_else(|_| "4,1".into());
    let mut it = v.split(',').map(|x| x.parse::<f64>().unwrap());
    BarrierParams { dhat_over_gap: it.next().unwrap(), kappa_over_kstretch: it.next().unwrap() }
}

/// p95 por solve en 6x6 (fracaso si > 53.4 ms o NaN), con los pares activos
/// REALES. E1: desde plano con el calendario de la trayectoria XPBD 6x6 (sin la
/// NEB: la banda 6x6 cuesta mucho); E2: 2 pasadas del relajador Newton sobre la
/// banda inicial 6x6, tiempo por imagen (un `step` = una imagen).
#[test]
#[ignore = "coste 6x6 con barrera (3.8); minutos; CELDA=d,k"]
fn coste_6x6() {
    let celda = celda_env();
    println!("[6x6] celda {}", nombre(Some(celda)));
    // --- E1 desde plano, calendario XPBD ---
    let (_cp, mut s) = sesion(WATERBOMB_6X6);
    let mut plano = s.state.clone();
    for v in plano.velocities.iter_mut() {
        *v = nalgebra::Vector3::zeros();
    }
    s.precompute_trajectory(MUESTRAS);
    let frames = s.trajectory.as_ref().unwrap().frame_data().to_vec();
    // El calendario del recorrido XPBD 6x6 NO es válido (una bisagra acaba con el
    // signo contrario al dibujo: `WrongSign`), así que, como el XPBD 6x6 es un
    // recorrido pobre, se usa el de la BANDA 6x6 (la NEB real, una vez); si
    // tampoco vale, objetivo Uniforme. Se declara en la salida.
    let mut frames = frames;
    let mut cal = TargetSchedule::from_frames(&frames, &s.hinges);
    if let Err(e) = &cal {
        println!("[6x6] calendario del XPBD 6x6 NO valido ({e}); se calcula la banda 6x6");
        let (cp, _) = sesion(WATERBOMB_6X6);
        let t0 = Instant::now();
        assert!(s.begin_refinement(&cp));
        while s.is_refining() {
            s.step();
        }
        println!(
            "[6x6] NEB XPBD 6x6 {:.1} s, desenlace {:?}",
            t0.elapsed().as_secs_f64(),
            s.last_refinement()
        );
        frames = s.trajectory.as_ref().unwrap().frame_data().to_vec();
        cal = TargetSchedule::from_frames(&frames, &s.hinges);
    }
    let tgt = match &cal {
        Ok(c) => {
            println!("[6x6] objetivo: calendario");
            FoldTargets::Schedule(c.clone())
        }
        Err(e) => {
            println!("[6x6] calendario 6x6 NO valido ({e}); objetivo Uniforme");
            FoldTargets::Uniform
        }
    };
    let b = Banda { calendario: cal.ok(), s, frames, plano };
    for (etq, barrera) in [("sin barrera", None), ("con barrera", Some(celda))] {
        let c = corre(&b, &b.plano, 0, &tgt, barrera, &[]);
        let ms: Vec<f64> = c.muestras.iter().map(|m| m.ms).collect();
        println!(
            "[6x6 E1 {etq}] muestras {} p95 {:.1} ms p50 {:.1} max {:.1} total {:.1} s | pares max {} excl max {} rebuilds {} | NaN {} cortada {} | toi% {:.1} fracc {:.3} pico {:.2} %",
            c.muestras.len(),
            percentil(ms.clone(), 0.95),
            percentil(ms.clone(), 0.5),
            ms.iter().cloned().fold(0.0, f64::max),
            c.total_s,
            c.muestras.iter().map(|m| m.pares).max().unwrap_or(0),
            c.muestras.iter().map(|m| m.excluidos).max().unwrap_or(0),
            c.muestras.iter().map(|m| m.rebuilds).sum::<usize>(),
            c.nan,
            c.cortada,
            pct(&c.muestras, |m| m.toi),
            c.fraccion,
            c.pico_newton * 100.0
        );
    }
    // --- E2: 2 pasadas del relajador sobre la banda inicial 6x6 ---
    for (etq, relajador) in
        [("Xpbd", BandRelaxer::Xpbd), ("Newton+barrera", BandRelaxer::Newton(celda))]
    {
        let (cp, mut s) = sesion(WATERBOMB_6X6);
        s.precompute_trajectory(MUESTRAS);
        s.band_relaxer = relajador;
        assert!(s.begin_refinement(&cp));
        let imagenes = 2 * (MUESTRAS - 1);
        let mut ms = Vec::new();
        for _ in 0..imagenes {
            let t = Instant::now();
            s.step();
            ms.push(t.elapsed().as_secs_f64() * 1e3);
            if t.elapsed().as_secs_f64() * 1e3 > 0.0 && ms.iter().sum::<f64>() / 1e3 > tope_s() {
                break;
            }
        }
        let st = s.band_newton_stats;
        println!(
            "[6x6 E2 {etq}] imagenes {} p95 {:.1} ms p50 {:.1} max {:.1} total {:.1} s | pares max {} excl max {} rebuilds {} it.max {} toi {}/{}",
            ms.len(),
            percentil(ms.clone(), 0.95),
            percentil(ms.clone(), 0.5),
            ms.iter().cloned().fold(0.0, f64::max),
            ms.iter().sum::<f64>() / 1e3,
            st.barrier_pairs_max,
            st.barrier_excluded_max,
            st.pattern_rebuilds,
            st.iters_max,
            st.toi_samples,
            st.samples
        );
    }
}

// ---------------------------------------------------------------------------
// Diagnóstico: traza por muestra de UNA celda (sin criterios)
// ---------------------------------------------------------------------------

/// Traza por muestra desde plano de la celda `CELDA=d,k` con objetivo
/// `OBJ=uniforme|calendario` (por defecto uniforme). Sirve para ver DÓNDE se
/// atasca la celda mejor: `toi`, iteraciones, movimiento, pares.
#[test]
#[ignore = "diagnostico de una celda; CELDA=d,k OBJ=uniforme|calendario"]
fn traza_celda() {
    let b = banda(WATERBOMB_3X3);
    let tgt = if std::env::var("OBJ").is_ok_and(|v| v == "calendario") {
        cal_banda(&b, None)
    } else {
        FoldTargets::Uniform
    };
    let c = corre(&b, &b.plano, 0, &tgt, Some(celda_env()), &[]);
    traza(&c, 0, MUESTRAS);
}
