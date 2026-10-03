//! PERFIL POR BLOQUES del afinado de la banda (la NEB) con el relajador XPBD y
//! con el Newton+barrera. Cambio `modelo-energia-plegado`, variante C: antes de
//! optimizar nada hay que saber DÓNDE se va el tiempo.
//!
//! Es una MEDIDA `#[ignore]` reproducible: no afirma nada. Mide UNA corrida por
//! invocación (con varios tests en paralelo los tiempos se inflan: el T_x del
//! XPBD 3x3 salió 10.35 s en vez de 7.7 s), con la NEB COMPLETA (todas las
//! pasadas) y su calidad final.
//!
//! ```text
//! MALLA=3 RELAJADOR=xpbd cargo test -p engine --profile ci --test neb_perfil perfil_neb -- --ignored --nocapture
//! MALLA=3 RELAJADOR=newton CELDA=4,0.1 cargo test -p engine --profile ci --test neb_perfil perfil_neb -- --ignored --nocapture
//! MALLA=6 RELAJADOR=newton CELDA=1,1 cargo test -p engine --profile ci --test neb_perfil perfil_neb -- --ignored --nocapture
//! ```
//!
//! `MALLA` = 3 | 6 (waterbomb NxN); `RELAJADOR` = xpbd | newton; `CELDA` = `d,k`
//! (`dhat_over_gap, kappa_over_kstretch`; por defecto 4,0.1, la de mejor calidad
//! del gate).

use engine::cp::CreasePattern;
use engine::newton_fold::{fold_fraction, BarrierParams};
use engine::physics::{
    max_bar_strain, BandProfile, BandRelaxer, Material, PhysicsParams, PhysicsSession,
    RefinementOutcome, SolverKind,
};
use std::time::{Duration, Instant};

const WATERBOMB_3X3: &str = include_str!("fixtures/waterbomb_3x3.json");
const WATERBOMB_6X6: &str = include_str!("fixtures/waterbomb_6x6.json");
const MUESTRAS: usize = 120;

fn celda() -> BarrierParams {
    let v = std::env::var("CELDA").unwrap_or_else(|_| "4,0.1".into());
    let mut it = v.split(',').map(|x| x.parse::<f64>().unwrap());
    BarrierParams { dhat_over_gap: it.next().unwrap(), kappa_over_kstretch: it.next().unwrap() }
}

fn s(d: Duration) -> f64 {
    d.as_secs_f64()
}

fn fila(nombre: &str, d: Duration, total: Duration) {
    println!("| {nombre} | {:.2} | {:.1} |", s(d), 100.0 * s(d) / s(total));
}

fn muestra_del_perfil(p: &BandProfile, total: Duration, newton: bool) {
    println!("| bloque | s | % del total |");
    println!("|---|---|---|");
    let n = &p.newton;
    fila("RELAJACION (relajador entero)", p.relajacion, total);
    if newton {
        fila("  newton: terminos (build_terms)", n.terminos, total);
        fila("  newton: patron + analisis simbolico", n.patron_simbolico, total);
        fila("  newton: gradiente", n.gradiente, total);
        fila("  newton: barrera, pares activos (fase amplia)", n.barrera_activos, total);
        fila("  newton: barrera, derivadas por par (Jet) + ensamblado", n.barrera_derivadas, total);
        fila("  newton: barrera, energia en la busqueda lineal", n.barrera_energia, total);
        fila("  newton: clon del simbolo y del patron", n.clon_simbolico, total);
        fila("  newton: ensamblado del Hessiano", n.hessiano, total);
        fila("  newton: factorizacion Cholesky", n.factorizacion, total);
        fila("  newton: resolucion triangular", n.resolucion, total);
        fila("  newton: busqueda lineal, evaluar Phi", n.busqueda_phi, total);
        fila("  newton: busqueda lineal, CCD", n.busqueda_ccd, total);
        fila("  newton: cola (grad final + contactos)", n.cola, total);
        fila(
            "  newton: sin atribuir dentro de solve_sample",
            n.total.saturating_sub(n.atribuido()),
            total,
        );
        fila(
            "  fuera de solve_sample (clones, estado, copias)",
            p.relajacion.saturating_sub(n.total),
            total,
        );
    } else {
        fila("  xpbd: active_contacts", p.xpbd_contactos, total);
        fila("  xpbd: barridos", p.xpbd_barridos, total);
        fila(
            "  xpbd: sin atribuir",
            p.relajacion.saturating_sub(p.xpbd_contactos + p.xpbd_barridos),
            total,
        );
    }
    fila("CCD (advance_with_ccd por imagen)", p.ccd, total);
    fila("ventana: repair_band", p.ventana_reparacion, total);
    fila("ventana: Moller + estirado", p.ventana_chequeo, total);
    fila("pasada: estirado maximo de la banda", p.pasada_estirado, total);
    fila("cierre (finish_refinement)", p.cierre, total);
    let resto = total.saturating_sub(
        p.relajacion
            + p.ccd
            + p.ventana_reparacion
            + p.ventana_chequeo
            + p.pasada_estirado
            + p.cierre,
    );
    fila("RESTO (tangente, desplazamiento, copias, begin)", resto, total);
    println!("| TOTAL pared | {:.2} | 100.0 |", s(total));
    println!(
        "imagenes {} | ms/imagen total {:.2} | ms/imagen relajacion {:.2}",
        p.imagenes,
        1e3 * s(total) / p.imagenes.max(1) as f64,
        1e3 * s(p.relajacion) / p.imagenes.max(1) as f64
    );
}

#[test]
#[ignore = "perfil por bloques de la NEB completa; segundos (3x3) a minutos (6x6); ver cabecera"]
fn perfil_neb() {
    let malla = std::env::var("MALLA").unwrap_or_else(|_| "3".into());
    let json = if malla == "6" { WATERBOMB_6X6 } else { WATERBOMB_3X3 };
    let rel = std::env::var("RELAJADOR").unwrap_or_else(|_| "xpbd".into());
    let newton = rel == "newton";
    let cp = CreasePattern::from_json_str(json).unwrap();
    let mut sesion =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    sesion.solver = SolverKind::Xpbd;
    sesion.precompute_trajectory(MUESTRAS);
    sesion.band_relaxer = if newton { BandRelaxer::Newton(celda()) } else { BandRelaxer::Xpbd };
    sesion.band_profile = Some(BandProfile::default());
    assert!(sesion.begin_refinement(&cp), "la NEB debe arrancar");
    let t0 = Instant::now();
    // Un `step` = una imagen: se cronometra cada una para el coste POR MUESTRA.
    let mut ms = Vec::new();
    while sesion.is_refining() {
        let t = Instant::now();
        sesion.step();
        ms.push(1e3 * s(t.elapsed()));
    }
    let total = t0.elapsed();
    let p = sesion.band_profile.expect("perfil");
    let desenlace = sesion.last_refinement();
    let fr = sesion.trajectory.as_ref().unwrap().frame_data().to_vec();
    let ultima = fr.last().unwrap();
    let pen =
        (1..fr.len() - 1).filter(|&k| engine::ccd::self_intersects(&sesion.mesh, &fr[k])).count();
    println!(
        "[perfil] malla {malla}x{malla} relajador {} {}",
        if newton { "Newton+barrera" } else { "XPBD" },
        if newton {
            format!("celda d{},k{}", celda().dhat_over_gap, celda().kappa_over_kstretch)
        } else {
            String::new()
        }
    );
    muestra_del_perfil(&p, total, newton);
    let pico = match desenlace {
        Some(RefinementOutcome::Adopted { antes, despues }) => {
            format!("Adopted: pico {:.3} % -> {:.3} %", antes * 100.0, despues * 100.0)
        }
        Some(RefinementOutcome::NotWorthIt { antes, mejor }) => {
            format!("NotWorthIt: {:.3} % -> {:.3} %", antes * 100.0, mejor * 100.0)
        }
        Some(RefinementOutcome::NoCleanBand { antes }) => {
            format!("NoCleanBand (antes {:.3} %)", antes * 100.0)
        }
        None => "sin desenlace".into(),
    };
    println!(
        "[calidad] {pico} | extremo fraccion {:.4} estirado {:.4} % | penetraciones en la banda {pen}",
        fold_fraction(ultima, &sesion.hinges),
        max_bar_strain(ultima, &sesion.state.bars) * 100.0
    );
    let por_pasada = MUESTRAS - 2;
    let media = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let mut ord = ms.clone();
    ord.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |f: f64| ord[((ord.len() - 1) as f64 * f) as usize];
    let n2 = (2 * por_pasada).min(ms.len());
    println!(
        "[ms/imagen] n {} | media {:.3} | p50 {:.3} | p95 {:.3} | max {:.3} | media 1as 2 pasadas {:.3} | media resto {:.3}",
        ms.len(),
        media(&ms),
        q(0.5),
        q(0.95),
        q(1.0),
        media(&ms[..n2]),
        media(&ms[n2..])
    );
    let st = sesion.band_newton_stats;
    if newton {
        println!(
            "[newton] imagenes {} iters_sum {} it.max {} lm {} toi {} pares max {} rebuilds {}",
            st.samples,
            st.iters_sum,
            st.iters_max,
            st.lm_samples,
            st.toi_samples,
            st.barrier_pairs_max,
            st.pattern_rebuilds
        );
    }
}
