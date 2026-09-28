//! SPIKE: ¿se puede abaratar el paso de Newton de `bar_hinge_solve`?
//!
//! Medido antes (ver el MR !15): con el `dragon_drop` de Lang (846 creases
//! plegables) el solver tarda 105 s en release, y casi todo es la proyección de
//! la semilla por Newton: hasta 50 iteraciones, cada una con una SVD DENSA con
//! vectores de un Jacobiano de ~1300×846 que es casi todo ceros.
//!
//! Aquí se compara, en CADA paso de Newton del corpus, la referencia actual
//! (`least_squares_step`: SVD de nalgebra + pseudo-inversa con umbral 1e-12)
//! contra cuatro candidatos, y luego se corre Newton ENTERO con cada uno para
//! ver si el VEREDICTO (colapso al plano, GDL) sale igual.
//!
//! `DIAG_DIR=<dir con *.json> cargo test --release -p engine --lib \
//!   bar_hinge_disperso_spike -- --ignored --nocapture --test-threads=1`
//! (y `jacobiano_local_spike`, igual). `SOLO=<nombre>` filtra un patrón.
//!
//! # Resultados (release, 26 patrones: el `dragon_drop`, Miura 2×2…4×4,
//! waterbomb 1…5, acordeones, estrellas del árbol y los fixtures del motor)
//!
//! ## 1. El paso de Newton (J del dragón: 1245×846, 0,47 % no nulos)
//!
//! | método                        | un paso    | Newton (47 it.) | veredicto      |
//! |-------------------------------|------------|-----------------|----------------|
//! | referencia (SVD nalgebra)     | 1,56 s     | 70,5 s          | colapsa, 0 GDL |
//! | nalgebra sin formar la pinv   | 1,52 s     | 66,3 s          | igual          |
//! | SVD densa de faer             | 261 ms     | 9,8 s           | igual          |
//! | QR densa con pivoteo (faer)   | 80 ms      | 3,4 s           | igual          |
//! | **QR dispersa (faer)**        | **4,6 ms** | **0,21 s**      | igual          |
//!
//! Diferencia del paso frente a la referencia: ~1e-14 relativo. En los 26
//! patrones, todos los métodos aplicables dan el MISMO veredicto. La QR
//! dispersa solo aplica con m ≥ p (en los pequeños no, pero ahí la referencia
//! tarda microsegundos).
//!
//! ## 2. El cuello de botella que quedaba: MONTAR J
//!
//! Con el paso disperso, Newton del dragón bajaba solo de 107 s a 50 s: el resto
//! era `constraint_jacobian` (diferencias finitas que reevalúan TODOS los
//! vértices por cada crease, y `vertex_star` que recorre todas las creases).
//! `jacobiano_local` solo recalcula los dos vértices de cada crease:
//!
//! - g y J **idénticos BIT A BIT** en el 100 % de las evaluaciones del corpus
//!   (dragón: 48 de 48). Cero riesgo: el solver ve exactamente lo mismo.
//! - Montar g+J, dragón, 48 veces: 76,8 s → 134 ms (570×).
//!
//! ## 3. Extremo a extremo (local + QR dispersa + rango con faer)
//!
//! Proyección de Newton + rango del dragón: **~107 s → 0,57 s**, con las mismas
//! 47 iteraciones, el mismo colapso y 0 GDL. Mismo veredicto en los 26.
//!
//! ## Lo que falta para adoptarlo
//!
//! 1. Jacobiano local: sin dependencias y bit a bit igual → adoptable ya.
//! 2. QR dispersa: `faer` es dependencia nueva (comprobar wasm: `rayon` por
//!    defecto), y con J deficiente de rango NO es la solución de mínima norma
//!    de la pseudo-inversa. El corpus solo tiene UN caso grande con m ≥ p (el
//!    dragón): hacen falta más patrones grandes, y que PLIEGUEN, antes de fiarse.
use super::*;
use faer::linalg::solvers::SolveLstsq;
use faer::sparse::{SparseColMat, Triplet};
use faer::Mat;
use std::time::{Duration, Instant};

/// Umbral de la referencia (`least_squares_step`): absoluto sobre los valores
/// singulares, como `nalgebra::SVD::pseudo_inverse`.
const PINV_EPS: f64 = 1e-12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Metodo {
    /// La referencia: `least_squares_step` tal cual.
    Referencia,
    /// A: la misma SVD de nalgebra, sin formar la pseudo-inversa entera.
    NalgebraSinPinv,
    /// B: SVD fina de faer + mínima norma con el MISMO umbral absoluto.
    FaerSvd,
    /// C: QR densa con pivoteo de columnas (faer).
    FaerColPivQr,
    /// D: QR dispersa (faer). Solo si m >= p.
    FaerSparseQr,
}

const METODOS: [Metodo; 5] = [
    Metodo::Referencia,
    Metodo::NalgebraSinPinv,
    Metodo::FaerSvd,
    Metodo::FaerColPivQr,
    Metodo::FaerSparseQr,
];

fn a_faer(j: &DMatrix<f64>) -> Mat<f64> {
    Mat::from_fn(j.nrows(), j.ncols(), |r, c| j[(r, c)])
}

/// El paso `Δ = −J⁺·g` por el método pedido. `None` si no aplica.
fn paso(m: Metodo, j: &DMatrix<f64>, g: &DVector<f64>) -> Option<DVector<f64>> {
    let (filas, cols) = (j.nrows(), j.ncols());
    if filas == 0 || cols == 0 {
        return Some(DVector::zeros(cols));
    }
    match m {
        Metodo::Referencia => Some(least_squares_step(j, g)),
        Metodo::NalgebraSinPinv => {
            let svd = j.clone().svd(true, true);
            let (u, vt) = (svd.u.as_ref()?, svd.v_t.as_ref()?);
            let mut ut_g = u.transpose() * g;
            for (k, s) in svd.singular_values.iter().enumerate() {
                ut_g[k] = if *s > PINV_EPS { ut_g[k] / s } else { 0.0 };
            }
            Some(-(vt.transpose() * ut_g))
        }
        Metodo::FaerSvd => {
            let svd = a_faer(j).thin_svd().ok()?;
            let (u, s, v) = (svd.U(), svd.S(), svd.V());
            let k = s.dim();
            let mut coef = vec![0.0; k];
            for (i, c) in coef.iter_mut().enumerate() {
                let si = s[i];
                if si > PINV_EPS {
                    let mut dot = 0.0;
                    for r in 0..filas {
                        dot += u[(r, i)] * g[r];
                    }
                    *c = dot / si;
                }
            }
            Some(DVector::from_fn(cols, |r, _| -(0..k).map(|i| v[(r, i)] * coef[i]).sum::<f64>()))
        }
        Metodo::FaerColPivQr => {
            if filas < cols {
                return None;
            }
            let qr = a_faer(j).col_piv_qr();
            let rhs = Mat::from_fn(filas, 1, |r, _| g[r]);
            let x = qr.solve_lstsq(&rhs);
            Some(DVector::from_fn(cols, |r, _| -x[(r, 0)]))
        }
        Metodo::FaerSparseQr => {
            if filas < cols {
                return None;
            }
            let mut trip = Vec::new();
            for c in 0..cols {
                for r in 0..filas {
                    let v = j[(r, c)];
                    if v != 0.0 {
                        trip.push(Triplet::new(r, c, v));
                    }
                }
            }
            let sp = SparseColMat::<usize, f64>::try_new_from_triplets(filas, cols, &trip).ok()?;
            let qr = sp.sp_qr().ok()?;
            let rhs = Mat::from_fn(filas, 1, |r, _| g[r]);
            let x = qr.solve_lstsq(&rhs);
            Some(DVector::from_fn(cols, |r, _| -x[(r, 0)]))
        }
    }
}

fn dof_at(cp: &CreasePattern, interior: &[VertexId], seed: &[f64], fold: &[usize]) -> usize {
    let j = constraint_jacobian(cp, interior, seed, fold);
    let gram = j.transpose() * &j;
    let sv = gram.svd(false, false).singular_values;
    fold.len().saturating_sub(sv.iter().filter(|&&s| s.sqrt() > RANK_TOL).count())
}

/// El GDL con la SVD (solo valores singulares) de faer sobre el MISMO Gram.
fn dof_faer(cp: &CreasePattern, interior: &[VertexId], seed: &[f64], fold: &[usize]) -> usize {
    let j = constraint_jacobian(cp, interior, seed, fold);
    let gram = j.transpose() * &j;
    let sv = a_faer(&gram).singular_values().unwrap();
    fold.len().saturating_sub(sv.iter().filter(|&&s| s.sqrt() > RANK_TOL).count())
}

struct Newton {
    t_total: Duration,
    t_rango: Duration,
    iters: usize,
    colapsa: bool,
    dof: usize,
    t_pasos: Duration,
}

/// La proyección de la semilla de `bar_hinge_solve`, con el paso pedido, y el
/// GDL que mediría el solver después (con su fallback a la semilla cruda).
fn newton(
    m: Metodo,
    cp: &CreasePattern,
    interior: &[VertexId],
    fold: &[usize],
    raw: &[f64],
) -> Option<Newton> {
    let config = BarHingeConfig::default();
    let t0 = Instant::now();
    let mut seed = raw.to_vec();
    let mut iters = 0;
    let mut t_pasos = Duration::ZERO;
    for _ in 0..config.max_newton_iterations.max(1) {
        let g = constraints(cp, interior, &seed);
        if g.norm() < config.newton_tolerance {
            break;
        }
        iters += 1;
        let j = constraint_jacobian(cp, interior, &seed, fold);
        let t = Instant::now();
        let delta = paso(m, &j, &g)?;
        t_pasos += t.elapsed();
        if !delta.iter().all(|x| x.is_finite()) {
            break;
        }
        let norm = delta.iter().fold(0.0_f64, |a, x| a + x * x).sqrt();
        let escala = if norm > SEED_STEP_LIMIT { SEED_STEP_LIMIT / norm } else { 1.0 };
        for (idx, &c) in fold.iter().enumerate() {
            seed[c] += delta[idx] * escala;
        }
    }
    let ampl = fold.iter().map(|&c| seed[c].abs()).fold(0.0, f64::max);
    let colapsa = !(SEED_FOLD * 0.1..=SEED_MAX_ANGLE).contains(&ampl);
    let medir = if colapsa { raw } else { &seed[..] };
    let tr = Instant::now();
    let dof = if m == Metodo::FaerSparseQr {
        dof_faer(cp, interior, medir, fold)
    } else {
        dof_at(cp, interior, medir, fold)
    };
    let t_rango = tr.elapsed();
    Some(Newton { t_total: t0.elapsed(), t_rango, iters, colapsa, dof, t_pasos })
}

#[test]
#[ignore]
fn bar_hinge_disperso_spike() {
    let dir = std::env::var("DIAG_DIR").expect("DIAG_DIR");
    let mut rutas: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    rutas.sort();
    for ruta in rutas {
        let nombre = ruta.file_stem().unwrap().to_string_lossy().to_string();
        if std::env::var("SOLO").is_ok_and(|s| s != nombre) {
            continue;
        }
        let cp = CreasePattern::from_json_str(&std::fs::read_to_string(&ruta).unwrap()).unwrap();
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold: Vec<usize> = cp
            .creases
            .iter()
            .enumerate()
            .filter(|(_, c)| c.assignment.is_fold())
            .map(|(i, _)| i)
            .collect();
        if fold.is_empty() {
            continue;
        }
        let mut raw = vec![0.0; cp.creases.len()];
        for &c in &fold {
            raw[c] = SEED_FOLD * branch_sign(cp.creases[c].target_fold_angle);
        }

        // Estructura del Jacobiano en la semilla.
        let j0 = constraint_jacobian(&cp, &interior, &raw, &fold);
        let nnz = j0.iter().filter(|v| **v != 0.0).count();
        println!(
            "SPIKE {nombre}: J {}x{} nnz={} ({:.2} %)",
            j0.nrows(),
            j0.ncols(),
            nnz,
            100.0 * nnz as f64 / (j0.nrows() * j0.ncols()).max(1) as f64
        );

        // 1) El MISMO paso, en la semilla cruda: diferencia relativa y tiempo.
        let g0 = constraints(&cp, &interior, &raw);
        let referencia = paso(Metodo::Referencia, &j0, &g0).unwrap();
        for m in METODOS {
            let t = Instant::now();
            let d = paso(m, &j0, &g0);
            let dt = t.elapsed();
            match d {
                Some(d) => {
                    let rel = (&d - &referencia).norm() / referencia.norm().max(1e-300);
                    println!("SPIKE   paso {m:?}: {dt:.2?}  dif_rel={rel:.1e}");
                }
                None => println!("SPIKE   paso {m:?}: no aplica (m < p)"),
            }
        }

        // 2) Newton ENTERO con cada método: ¿mismo veredicto?
        for m in METODOS {
            match newton(m, &cp, &interior, &fold, &raw) {
                Some(n) => println!(
                    "SPIKE   newton {m:?}: iters={} colapsa={} dof={} t_pasos={:.2?} t_total={:.2?} t_rango={:.2?}",
                    n.iters, n.colapsa, n.dof, n.t_pasos, n.t_total, n.t_rango
                ),
                None => println!("SPIKE   newton {m:?}: no aplica"),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Segundo cuello de botella: MONTAR el Jacobiano.
//
// `constraint_jacobian` va por diferencias finitas centrales y, por cada
// crease, reevalúa las restricciones de TODOS los vértices interiores (y
// `vertex_star` recorre todas las creases en cada llamada). Una crease solo
// entra en el lazo de sus dos extremos: las demás filas de su columna dan
// `(g − g)/2ε = 0` EXACTO. Recalcular solo esas dos debe dar el MISMO Jacobiano
// bit a bit.
// ---------------------------------------------------------------------------

/// Estrellas y sectores de cada vértice interior, precalculados UNA vez, y las
/// filas (vértices interiores) en que entra cada crease.
struct Pre {
    star: Vec<Vec<CreaseId>>,
    sectors: Vec<Vec<f64>>,
    filas_de: Vec<Vec<usize>>,
}

fn pre(cp: &CreasePattern, interior: &[VertexId]) -> Pre {
    let star: Vec<Vec<CreaseId>> = interior.iter().map(|&v| cp.vertex_star(v)).collect();
    let sectors = interior.iter().map(|&v| cp.sector_angles(v)).collect();
    let mut filas_de = vec![Vec::new(); cp.creases.len()];
    for (k, s) in star.iter().enumerate() {
        for &c in s {
            filas_de[c].push(k);
        }
    }
    Pre { star, sectors, filas_de }
}

/// `loop_matrix` con la estrella precalculada: MISMO orden de productos.
fn lazo(pre: &Pre, k: usize, fa: &[f64]) -> Matrix3<f64> {
    let mut m = Matrix3::identity();
    for (i, &c) in pre.star[k].iter().enumerate() {
        m *= rot_x(fa[c]) * rot_z(pre.sectors[k][i]);
    }
    m
}

fn jacobiano_local(pre: &Pre, filas: usize, fa0: &[f64], vars: &[usize]) -> DMatrix<f64> {
    let mut j = DMatrix::zeros(filas, vars.len());
    let mut fa = fa0.to_vec();
    for (col, &c) in vars.iter().enumerate() {
        let orig = fa[c];
        for &k in &pre.filas_de[c] {
            fa[c] = orig + FD_EPS;
            let gp = skew_residual(&lazo(pre, k, &fa));
            fa[c] = orig - FD_EPS;
            let gm = skew_residual(&lazo(pre, k, &fa));
            fa[c] = orig;
            for (d, (p, m)) in [(gp.x, gm.x), (gp.y, gm.y), (gp.z, gm.z)].into_iter().enumerate() {
                j[(3 * k + d, col)] = (p - m) / (2.0 * FD_EPS);
            }
        }
    }
    j
}

fn restricciones_local(pre: &Pre, fa: &[f64]) -> DVector<f64> {
    let mut g = DVector::zeros(3 * pre.star.len());
    for k in 0..pre.star.len() {
        let r = skew_residual(&lazo(pre, k, fa));
        g[3 * k] = r.x;
        g[3 * k + 1] = r.y;
        g[3 * k + 2] = r.z;
    }
    g
}

#[test]
#[ignore]
fn jacobiano_local_spike() {
    let dir = std::env::var("DIAG_DIR").expect("DIAG_DIR");
    let mut rutas: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    rutas.sort();
    for ruta in rutas {
        let nombre = ruta.file_stem().unwrap().to_string_lossy().to_string();
        let cp = CreasePattern::from_json_str(&std::fs::read_to_string(&ruta).unwrap()).unwrap();
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold: Vec<usize> = cp
            .creases
            .iter()
            .enumerate()
            .filter(|(_, c)| c.assignment.is_fold())
            .map(|(i, _)| i)
            .collect();
        if fold.is_empty() {
            continue;
        }
        let mut seed = vec![0.0; cp.creases.len()];
        for &c in &fold {
            seed[c] = SEED_FOLD * branch_sign(cp.creases[c].target_fold_angle);
        }
        let raw = seed.clone();
        let t = Instant::now();
        let pr = pre(&cp, &interior);
        let t_pre = t.elapsed();

        // Igualdad BIT A BIT en la semilla y a lo largo de Newton (referencia).
        let config = BarHingeConfig::default();
        let (mut iguales, mut distintas) = (0, 0);
        let (mut t_ref, mut t_loc) = (Duration::ZERO, Duration::ZERO);
        for _ in 0..config.max_newton_iterations.max(1) {
            let t = Instant::now();
            let g = constraints(&cp, &interior, &seed);
            let j = constraint_jacobian(&cp, &interior, &seed, &fold);
            t_ref += t.elapsed();
            let t = Instant::now();
            let gl = restricciones_local(&pr, &seed);
            let jl = jacobiano_local(&pr, 3 * interior.len(), &seed, &fold);
            t_loc += t.elapsed();
            let bit =
                |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits());
            if bit(g.as_slice(), gl.as_slice()) && bit(j.as_slice(), jl.as_slice()) {
                iguales += 1;
            } else {
                distintas += 1;
            }
            if g.norm() < config.newton_tolerance {
                break;
            }
            let delta = least_squares_step(&j, &g);
            if !delta.iter().all(|x| x.is_finite()) {
                break;
            }
            let norm = delta.iter().fold(0.0_f64, |a, x| a + x * x).sqrt();
            let escala = if norm > SEED_STEP_LIMIT { SEED_STEP_LIMIT / norm } else { 1.0 };
            for (idx, &c) in fold.iter().enumerate() {
                seed[c] += delta[idx] * escala;
            }
        }
        println!(
            "SPIKE {nombre}: g+J bit a bit iguales={iguales} distintas={distintas} | montar ref={t_ref:.2?} local={t_loc:.2?} (+pre {t_pre:.2?})"
        );

        // Extremo a extremo con TODO lo local + QR dispersa donde aplica.
        let t = Instant::now();
        let mut seed = raw.clone();
        let mut iters = 0;
        for _ in 0..config.max_newton_iterations.max(1) {
            let g = restricciones_local(&pr, &seed);
            if g.norm() < config.newton_tolerance {
                break;
            }
            iters += 1;
            let j = jacobiano_local(&pr, 3 * interior.len(), &seed, &fold);
            let metodo =
                if j.nrows() >= j.ncols() { Metodo::FaerSparseQr } else { Metodo::Referencia };
            let delta = paso(metodo, &j, &g).unwrap();
            if !delta.iter().all(|x| x.is_finite()) {
                break;
            }
            let norm = delta.iter().fold(0.0_f64, |a, x| a + x * x).sqrt();
            let escala = if norm > SEED_STEP_LIMIT { SEED_STEP_LIMIT / norm } else { 1.0 };
            for (idx, &c) in fold.iter().enumerate() {
                seed[c] += delta[idx] * escala;
            }
        }
        let ampl = fold.iter().map(|&c| seed[c].abs()).fold(0.0, f64::max);
        let colapsa = !(SEED_FOLD * 0.1..=SEED_MAX_ANGLE).contains(&ampl);
        let medir = if colapsa { raw.clone() } else { seed.clone() };
        let jr = jacobiano_local(&pr, 3 * interior.len(), &medir, &fold);
        let gram = jr.transpose() * &jr;
        let sv = a_faer(&gram).singular_values().unwrap();
        let dof = fold.len().saturating_sub(sv.iter().filter(|&&s| s.sqrt() > RANK_TOL).count());
        println!(
            "SPIKE   extremo a extremo local+disperso: iters={iters} colapsa={colapsa} dof={dof} en {:.2?}",
            t.elapsed()
        );
    }
}
