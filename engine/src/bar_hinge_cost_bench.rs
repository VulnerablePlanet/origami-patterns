//! Banco `#[ignore]`: ¿en qué se va el tiempo de `bar_hinge_solve`, y qué álgebra daría lo MISMO
//! en segundos? (tarea 2.0 de `secuencia-plegado-3d`). Nada de aquí entra en producción.
//!
//! El corpus se vuelca antes con `vuelca_el_corpus_del_rigido`
//! (`figure-protocol/tests/build_cost_bench_test.rs`) a una carpeta FUERA del repo. Luego:
//!
//! `ORIGAMI_BENCH_CORPUS=<carpeta> cargo test -p engine --lib --profile ci <prueba> -- --ignored
//! --nocapture`, con `<prueba>`:
//! - `reparto_del_coste`: el Newton de hoy, iteración a iteración, y el espectro de J;
//! - `estructura_del_jacobiano`: forma, componentes, columnas nulas y menores valores singulares;
//! - `prototipos_frente_a_hoy`: cada álgebra contra el solver, con un CONTROL (el propio solver con
//!   la semilla movida 1e-15) que dice cuánto de la diferencia es ruido de hoy;
//! - `solo_el_prototipo_disperso`: los patrones donde la referencia no acaba
//!   (`ORIGAMI_BENCH_NUCLEO=1` para la variante sin núcleo);
//! - `el_mismo_paso_por_cada_algebra`: la diferencia relativa de UN paso con la misma J.
//!
//! `ORIGAMI_BENCH_SOLO=a,b` filtra por nombre, `ORIGAMI_BENCH_MAX=n` por número de creases y
//! `ORIGAMI_BENCH_ITER=n` corta el reparto tras n iteraciones; `ORIGAMI_BENCH_HASTA_RANGO=1` para los prototipos
//! en la semilla, los GDL y el núcleo (1 GDL), sin rama ni continuación.
//! Los resultados están en `openspec/changes/archive/2026-12-15-secuencia-plegado-3d/apply-progress.md`.
use super::*;
use std::path::PathBuf;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

struct Patron {
    nombre: String,
    cp: CreasePattern,
}

fn lee(ruta: &std::path::Path) -> CreasePattern {
    use crate::cp::{Crease, CreaseAssignment, Face, Vertex};
    let mut cp = CreasePattern { vertices: vec![], creases: vec![], faces: vec![] };
    let bits = |s: &str| f64::from_bits(u64::from_str_radix(s, 16).unwrap());
    for l in std::fs::read_to_string(ruta).unwrap().lines() {
        let t: Vec<&str> = l.split_whitespace().collect();
        match t[0] {
            "v" => cp.vertices.push(Vertex {
                position: nalgebra::Point2::new(bits(t[1]), bits(t[2])),
                is_boundary: t[3] == "1",
            }),
            "c" => cp.creases.push(Crease {
                v0: t[1].parse().unwrap(),
                v1: t[2].parse().unwrap(),
                assignment: match t[3] {
                    "Mountain" => CreaseAssignment::Mountain,
                    "Valley" => CreaseAssignment::Valley,
                    "Border" => CreaseAssignment::Border,
                    "Flat" => CreaseAssignment::Flat,
                    "Cut" => CreaseAssignment::Cut,
                    otra => panic!("asignación {otra}"),
                },
                target_fold_angle: bits(t[4]),
            }),
            _ => cp
                .faces
                .push(Face { vertices: t[1..].iter().map(|v| v.parse().unwrap()).collect() }),
        }
    }
    cp
}

fn corpus() -> Vec<Patron> {
    let Some(dir) = std::env::var_os("ORIGAMI_BENCH_CORPUS").map(PathBuf::from) else {
        eprintln!("OMITIDO: falta ORIGAMI_BENCH_CORPUS");
        return vec![];
    };
    let solo = std::env::var("ORIGAMI_BENCH_SOLO").unwrap_or_default();
    let mut rutas: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "cp"))
        .collect();
    rutas.sort();
    let mut v: Vec<Patron> = rutas
        .iter()
        .map(|r| Patron { nombre: r.file_stem().unwrap().to_string_lossy().into(), cp: lee(r) })
        .collect();
    let tope = std::env::var("ORIGAMI_BENCH_MAX").ok().and_then(|s| s.parse().ok());
    v.retain(|p| p.cp.creases.len() <= tope.unwrap_or(usize::MAX));
    v.retain(|p| solo.is_empty() || solo.split(',').any(|s| p.nombre.contains(s)));
    v.sort_by_key(|p| p.cp.creases.len());
    v
}

fn a_faer(j: &DMatrix<f64>) -> faer::Mat<f64> {
    faer::Mat::from_fn(j.nrows(), j.ncols(), |r, c| j[(r, c)])
}

fn espectro(j: &DMatrix<f64>) -> Vec<f64> {
    let mut s = a_faer(j).singular_values().unwrap();
    s.sort_by(|a, b| b.total_cmp(a));
    s
}

#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_CORPUS"]
fn reparto_del_coste() {
    let config = BarHingeConfig::default();
    for Patron { nombre, cp } in corpus() {
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold: Vec<usize> =
            (0..cp.creases.len()).filter(|&c| cp.creases[c].assignment.is_fold()).collect();
        let p = fold.len();
        if p == 0 {
            println!("## {nombre}: sin pliegues");
            continue;
        }
        let mut seed = vec![0.0; cp.creases.len()];
        for &c in &fold {
            seed[c] = SEED_FOLD * branch_sign(cp.creases[c].target_fold_angle);
        }
        let raw = seed.clone();
        let (mut tg, mut tj, mut tqr, mut tsvd) = (0.0, 0.0, 0.0, 0.0);
        let mut por = "límite";
        let mut iters = 0;
        let tope = std::env::var("ORIGAMI_BENCH_ITER").ok().and_then(|s| s.parse().ok());
        for it in 0..tope.unwrap_or(config.max_newton_iterations) {
            let t = Instant::now();
            let g = constraints(&cp, &interior, &seed);
            tg += ms(t);
            if g.norm() < config.newton_tolerance {
                por = "tolerancia";
                break;
            }
            iters += 1;
            let t = Instant::now();
            let j = constraint_jacobian(&cp, &interior, &seed, &fold);
            tj += ms(t);
            if it == 0 {
                let nnz = j.iter().filter(|v| **v != 0.0).count();
                println!(
                    "== {nombre}: J {}x{} no nulos {:.3} %",
                    j.nrows(),
                    p,
                    100.0 * nnz as f64 / j.len().max(1) as f64
                );
            }
            let t = Instant::now();
            let qr = qr_step_if_full_rank(&j, &g);
            let d1 = ms(t);
            tqr += d1;
            let via_qr = qr.is_some();
            let t = Instant::now();
            let delta = qr.unwrap_or_else(|| {
                let svd = j.clone().svd(true, true);
                -(svd.pseudo_inverse(1e-12).unwrap() * &g)
            });
            let d2 = if via_qr { 0.0 } else { ms(t) };
            tsvd += d2;
            if !delta.iter().all(|x| x.is_finite()) {
                por = "no finito";
                break;
            }
            let s = espectro(&j);
            let cuenta = |u: f64| s.iter().filter(|x| **x <= u).count();
            let norm = delta.norm();
            let escala = if norm > SEED_STEP_LIMIT { SEED_STEP_LIMIT / norm } else { 1.0 };
            for (idx, &c) in fold.iter().enumerate() {
                seed[c] += delta[idx] * escala;
            }
            let amp = fold.iter().map(|&c| seed[c].abs()).fold(0.0, f64::max);
            println!(
                "  it {it:2}: |g|={:.2e} |d|={norm:.2e} esc={escala:.1e} {} qr={d1:.0}ms svd={d2:.0}ms smin={:.2e} s<=1e-12:{} 1e-10:{} 1e-8:{} 1e-6:{} 1e-4:{} amp={amp:.2e}",
                g.norm(),
                if via_qr { "QR " } else { "SVD" },
                s.last().copied().unwrap_or(0.0),
                cuenta(1e-12), cuenta(1e-10), cuenta(1e-8), cuenta(1e-6), cuenta(1e-4)
            );
        }
        let amp = fold.iter().map(|&c| seed[c].abs()).fold(0.0, f64::max);
        let vuelve = !(SEED_FOLD * 0.1..=SEED_MAX_ANGLE).contains(&amp);
        if vuelve {
            seed = raw;
        }
        let j = constraint_jacobian(&cp, &interior, &seed, &fold);
        let t = Instant::now();
        let gram = j.transpose() * &j;
        let tgram = ms(t);
        let t = Instant::now();
        let svd = gram.clone().svd(true, true);
        let tsvdg = ms(t);
        let mut sv: Vec<f64> = svd.singular_values.iter().map(|s| s.sqrt()).collect();
        sv.sort_by(|a, b| b.total_cmp(a));
        let rank = sv.iter().filter(|&&s| s > RANK_TOL).count();
        let cola: Vec<String> =
            sv[p.saturating_sub(8)..].iter().map(|s| format!("{s:.1e}")).collect();
        println!(
            "## {nombre}: iters={iters} para={por} amp={amp:.2e} vuelve_a_cruda={vuelve} | g={tg:.0} J={tj:.0} QR={tqr:.0} SVD={tsvd:.0} gram={tgram:.0} svd_gram={tsvdg:.0} ms | rango={rank} dof={} | cola {}",
            p - rank,
            cola.join(" ")
        );
        if p - rank > 1 {
            let t = Instant::now();
            let r = multi_dof_trajectory(
                &cp,
                &interior,
                &fold,
                cp.creases.len(),
                &config,
                &Go::always(),
            );
            println!(
                "## {nombre}: multi_dof {:.1} ms -> {}",
                ms(t),
                r.map_or("None".into(), |r| format!("{} pasos", r.len()))
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Estructura dispersa
// ---------------------------------------------------------------------------

type Dispersa = faer::sparse::SparseColMat<usize, f64>;
type Terna = faer::sparse::Triplet<usize, usize, f64>;
/// Vértices y columnas de una componente conexa.
type Componente = (Vec<usize>, Vec<usize>);

/// Topología precalculada y los MISMOS números que `constraint_jacobian`, sin matriz densa.
struct Topo {
    stars: Vec<Vec<CreaseId>>,
    sectors: Vec<Vec<f64>>,
    rows_of: Vec<Vec<usize>>,
}

impl Topo {
    fn new(cp: &CreasePattern, interior: &[VertexId]) -> Self {
        let stars: Vec<_> = interior.iter().map(|&v| cp.vertex_star(v)).collect();
        let sectors = interior.iter().map(|&v| cp.sector_angles(v)).collect();
        let mut rows_of = vec![Vec::new(); cp.creases.len()];
        for (k, star) in stars.iter().enumerate() {
            for &c in star {
                rows_of[c].push(k);
            }
        }
        Self { stars, sectors, rows_of }
    }
    fn residuo(&self, k: usize, fa: &[f64]) -> Vector3<f64> {
        let mut m = Matrix3::identity();
        for (i, &c) in self.stars[k].iter().enumerate() {
            m *= rot_x(fa[c]) * rot_z(self.sectors[k][i]);
        }
        skew_residual(&m)
    }
    fn g(&self, fa: &[f64]) -> DVector<f64> {
        let mut g = DVector::zeros(3 * self.stars.len());
        for k in 0..self.stars.len() {
            g.fixed_rows_mut::<3>(3 * k).copy_from(&self.residuo(k, fa));
        }
        g
    }
    /// Columnas `(fila, valor)`, una por variable.
    fn columnas(&self, fa0: &[f64], vars: &[usize]) -> Vec<Vec<(usize, f64)>> {
        let mut fa = fa0.to_vec();
        vars.iter()
            .map(|&c| {
                let orig = fa[c];
                let mut col = Vec::with_capacity(6);
                for &k in &self.rows_of[c] {
                    fa[c] = orig + FD_EPS;
                    let gp = self.residuo(k, &fa);
                    fa[c] = orig - FD_EPS;
                    let gm = self.residuo(k, &fa);
                    fa[c] = orig;
                    for d in 0..3 {
                        col.push((3 * k + d, (gp[d] - gm[d]) / (2.0 * FD_EPS)));
                    }
                }
                col
            })
            .collect()
    }
}

fn dispersa(m: usize, cols: &[Vec<(usize, f64)>]) -> Dispersa {
    let t: Vec<Terna> = cols
        .iter()
        .enumerate()
        .flat_map(|(c, col)| col.iter().map(move |&(r, v)| Terna::new(r, c, v)))
        .collect();
    Dispersa::try_new_from_triplets(m, cols.len(), &t).unwrap()
}

/// `JᵀJ − τ²·I` dispersa.
fn gram_desplazado(m: usize, cols: &[Vec<(usize, f64)>], tau2: f64) -> Dispersa {
    let mut filas: Vec<Vec<(usize, f64)>> = vec![vec![]; m];
    for (c, col) in cols.iter().enumerate() {
        for &(r, v) in col {
            filas[r].push((c, v));
        }
    }
    let mut t: Vec<Terna> = (0..cols.len()).map(|c| Terna::new(c, c, -tau2)).collect();
    for f in &filas {
        for &(a, x) in f {
            t.extend(f.iter().map(|&(b, y)| Terna::new(a, b, x * y)));
        }
    }
    Dispersa::try_new_from_triplets(cols.len(), cols.len(), &t).unwrap()
}

/// Componentes conexas del grafo vértice–crease: `(vértices, columnas)`, la mayor primero, y las
/// columnas NULAS (creases de borde a borde, que no entran en ningún lazo).
fn componentes(topo: &Topo, fold: &[usize]) -> (Vec<Componente>, Vec<usize>) {
    let n = topo.stars.len();
    let mut padre: Vec<usize> = (0..n).collect();
    fn raiz(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for &c in fold {
        if let [a, b] = topo.rows_of[c][..] {
            let (a, b) = (raiz(&mut padre, a), raiz(&mut padre, b));
            padre[a] = b;
        }
    }
    let mut por: std::collections::BTreeMap<usize, (Vec<usize>, Vec<usize>)> = Default::default();
    for v in 0..n {
        por.entry(raiz(&mut padre, v)).or_default().0.push(v);
    }
    let mut nulas = vec![];
    for (i, &c) in fold.iter().enumerate() {
        match topo.rows_of[c].first() {
            Some(&v) => por.get_mut(&raiz(&mut padre, v)).unwrap().1.push(i),
            None => nulas.push(i),
        }
    }
    let mut v: Vec<_> = por.into_values().collect();
    v.sort_by_key(|c| std::cmp::Reverse(c.1.len()));
    (v, nulas)
}

fn semilla_cruda(cp: &CreasePattern, fold: &[usize]) -> Vec<f64> {
    let mut s = vec![0.0; cp.creases.len()];
    for &c in fold {
        s[c] = SEED_FOLD * branch_sign(cp.creases[c].target_fold_angle);
    }
    s
}

fn pliegues(cp: &CreasePattern) -> Vec<usize> {
    (0..cp.creases.len()).filter(|&c| cp.creases[c].assignment.is_fold()).collect()
}

#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_CORPUS"]
fn estructura_del_jacobiano() {
    for Patron { nombre, cp } in corpus() {
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold = pliegues(&cp);
        let t = Instant::now();
        let topo = Topo::new(&cp, &interior);
        let ttopo = ms(t);
        let raw = semilla_cruda(&cp, &fold);
        let t = Instant::now();
        let cols = topo.columnas(&raw, &fold);
        let tcols = ms(t);
        let (comps, nulas) = componentes(&topo, &fold);
        let forma: Vec<String> =
            comps.iter().take(8).map(|(v, c)| format!("{}x{}", 3 * v.len(), c.len())).collect();
        println!(
            "EST {nombre}: J {}x{} topo={ttopo:.1}ms J_disp={tcols:.1}ms columnas nulas={} componentes={} [{}]",
            3 * interior.len(), fold.len(), nulas.len(), comps.len(), forma.join(" ")
        );
        if fold.len() < 100 {
            continue;
        }
        let t = Instant::now();
        let (_, s) = nucleo(3 * interior.len(), &cols, 32);
        let menores: Vec<String> = s.iter().take(12).map(|s| format!("{s:.1e}")).collect();
        println!("EST   σ menores en la semilla cruda: {}", menores.join(" "));
        let a = gram_desplazado(3 * interior.len(), &cols, RANK_TOL * RANK_TOL);
        let tg = ms(t);
        let t = Instant::now();
        let ok = a.sp_cholesky(faer::Side::Lower).is_ok();
        println!(
            "EST   Gram disperso nnz={} {tg:.1}ms; Cholesky(JtJ-1e-12 I) ok={ok} en {:.1}ms",
            a.compute_nnz(),
            ms(t)
        );
    }
}

// ---------------------------------------------------------------------------
// Prototipos: el mismo solver con otro álgebra
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Metodo {
    /// `bar_hinge_solve` tal cual (copia comprobada bit a bit contra él).
    Ref,
    /// CONTROL: lo mismo con la semilla movida 1e-15. Lo que cambie aquí es ruido del solver
    /// de hoy, no del prototipo.
    RefRuido,
    /// QR dispersa por componentes; donde no hay garantía, `least_squares_step` de hoy.
    /// OJO: la QR supernodal de faer 0.24.4 hace PANIC al resolver con algún tablero de 12×12.
    Disperso,
    /// Cholesky dispersa de `JᵀJ` con refinamiento, por componentes; donde no hay garantía,
    /// `least_squares_step` de hoy.
    Cholesky,
    /// SVD densa de faer en el paso y autovalores de faer en el Gram.
    FaerSvd,
    /// Como `Cholesky`, pero sin garantía usa la descomposición ortogonal completa (faer).
    DispersoCod,
    /// Como `Cholesky`, pero sin garantía, mínima norma DISPERSA quitando el núcleo (lo mismo
    /// que la ortogonal completa, sin formar ninguna matriz densa).
    DispersoNucleo,
}

/// Un bloque conexo de J: sus vértices y sus variables (índices en `vars`).
struct Bloque {
    verts: Vec<usize>,
    cols: Vec<usize>,
    simbolica: Option<faer::sparse::linalg::solvers::SymbolicQr<usize>>,
}

/// Álgebra de un conjunto de variables fijo: la estructura se calcula una vez.
struct Algebra<'a> {
    topo: &'a Topo,
    vars: Vec<usize>,
    bloques: Vec<Bloque>,
    fila_local: Vec<usize>,
    /// Pasos resueltos sin atajo.
    densos: usize,
}

/// Sondas de la estimación estadística del número de condición.
const SONDAS: usize = 4;

impl<'a> Algebra<'a> {
    fn new(topo: &'a Topo, vars: &[usize]) -> Self {
        let (comps, _) = componentes(topo, vars);
        let mut fila_local = vec![0; topo.stars.len()];
        let bloques: Vec<Bloque> = comps
            .into_iter()
            .filter(|(_, c)| !c.is_empty())
            .map(|(verts, cols)| {
                for (i, &v) in verts.iter().enumerate() {
                    fila_local[v] = i;
                }
                Bloque { verts, cols, simbolica: None }
            })
            .collect();
        Self { topo, vars: vars.to_vec(), bloques, fila_local, densos: 0 }
    }

    /// Columnas del bloque `b` con filas locales.
    fn local(&self, b: usize, cols: &[Vec<(usize, f64)>]) -> Vec<Vec<(usize, f64)>> {
        self.bloques[b]
            .cols
            .iter()
            .map(|&c| {
                cols[c].iter().map(|&(r, v)| (3 * self.fila_local[r / 3] + r % 3, v)).collect()
            })
            .collect()
    }

    /// `−J⁺·g` por QR dispersa si `σ_min(J)` queda holgadamente sobre el umbral de hoy.
    fn qr_dispersa(&mut self, b: usize, cols: &[Vec<(usize, f64)>], g: &[f64]) -> Option<Vec<f64>> {
        use faer::linalg::solvers::SolveLstsq;
        use faer::sparse::linalg::solvers::{Qr, SymbolicQr};
        let (m, n) = (g.len(), cols.len());
        if m < n {
            return ancha_dispersa(cols, g);
        }
        let a = dispersa(m, cols);
        let bloque = &mut self.bloques[b];
        if bloque.simbolica.is_none() {
            bloque.simbolica = Some(SymbolicQr::try_new(a.symbolic()).ok()?);
        }
        let qr = Qr::try_new_with_symbolic(bloque.simbolica.clone()?, a.as_ref()).ok()?;
        // Sondas N(0,1)-ish: E‖J⁺b‖² = ‖J⁺‖_F² ≥ 1/σ_min².
        let mut x = 0x9E3779B97F4A7C15u64;
        let mut azar = || {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) * 3f64.sqrt()
        };
        let rhs = faer::Mat::from_fn(m, 1 + SONDAS, |r, c| if c == 0 { g[r] } else { azar() });
        let s = qr.solve_lstsq(&rhs);
        let suma: f64 =
            (1..=SONDAS).map(|c| (0..n).map(|r| s[(r, c)] * s[(r, c)]).sum::<f64>()).sum();
        let sigma = (SONDAS as f64 / suma).sqrt();
        if sigma.is_nan() || sigma <= QR_FULL_RANK_TOL {
            return None;
        }
        let paso: Vec<f64> = (0..n).map(|r| -s[(r, 0)]).collect();
        paso.iter().all(|v| v.is_finite()).then_some(paso)
    }

    fn paso(&mut self, metodo: Metodo, fa: &[f64], g: &DVector<f64>) -> Vec<f64> {
        let cols = self.topo.columnas(fa, &self.vars);
        let mut d = vec![0.0; self.vars.len()];
        for b in 0..self.bloques.len() {
            let local = self.local(b, &cols);
            let gl: Vec<f64> = self.bloques[b]
                .verts
                .iter()
                .flat_map(|&v| [g[3 * v], g[3 * v + 1], g[3 * v + 2]])
                .collect();
            let rapido = match metodo {
                Metodo::Disperso => self.qr_dispersa(b, &local, &gl),
                _ if gl.len() < local.len() => ancha_dispersa(&local, &gl),
                _ => alta_dispersa(&local, &gl),
            };
            let x = rapido.unwrap_or_else(|| {
                self.densos += 1;
                if metodo == Metodo::DispersoNucleo && local.len() > NUCLEO_MIN {
                    return paso_sin_nucleo(gl.len(), &local, &gl);
                }
                let j = densa(gl.len(), &local);
                let g = DVector::from_vec(gl.clone());
                match metodo {
                    Metodo::DispersoCod | Metodo::DispersoNucleo => paso_cod(&j, &g),
                    _ => least_squares_step(&j, &g).as_slice().to_vec(),
                }
            });
            for (i, &c) in self.bloques[b].cols.iter().enumerate() {
                d[c] = x[i];
            }
        }
        d
    }

    /// Grados de libertad: `p − rango`, con el umbral de hoy. La Cholesky de `JᵀJ − tol²·I`
    /// existe si y solo si TODO σ supera `tol`, o sea que certifica el rango completo del bloque.
    fn gdl(&self, fa: &[f64]) -> usize {
        let cols = self.topo.columnas(fa, &self.vars);
        let nulas = self.vars.len() - self.bloques.iter().map(|b| b.cols.len()).sum::<usize>();
        let por_bloque = (0..self.bloques.len()).map(|b| {
            let local = self.local(b, &cols);
            let m = 3 * self.bloques[b].verts.len();
            let n = local.len();
            let a = gram_desplazado(m, &local, RANK_TOL * RANK_TOL);
            if m >= n && a.sp_cholesky(faer::Side::Lower).is_ok() {
                return 0;
            }
            if m < n {
                let a = gram_desplazado(n, &traspuesta(m, &local), RANK_TOL * RANK_TOL);
                if a.sp_cholesky(faer::Side::Lower).is_ok() {
                    return n - m;
                }
            }
            if n > NUCLEO_MIN {
                let mut k = 32;
                while k < n {
                    let (_, s) = nucleo(m, &local, k);
                    if s[k - 1] > RANK_TOL {
                        return s.iter().filter(|s| **s <= RANK_TOL).count();
                    }
                    k *= 4;
                }
            }
            let j = a_faer(&densa(m, &local));
            let gram = j.transpose() * &j;
            let ev = gram.self_adjoint_eigenvalues(faer::Side::Lower).unwrap();
            ev.iter().filter(|s| s.max(0.0).sqrt() <= RANK_TOL).count()
        });
        nulas + por_bloque.sum::<usize>()
    }
}

fn traspuesta(m: usize, cols: &[Vec<(usize, f64)>]) -> Vec<Vec<(usize, f64)>> {
    let mut filas = vec![vec![]; m];
    for (c, col) in cols.iter().enumerate() {
        for &(r, v) in col {
            filas[r].push((c, v));
        }
    }
    filas
}

/// Mínima norma con MENOS ecuaciones que incógnitas: `x = −Jᵀ(JJᵀ)⁻¹g` por Cholesky dispersa y un
/// refinamiento. Solo si `σ_min(J) > RANK_TOL` (certificado con la Cholesky desplazada).
fn ancha_dispersa(cols: &[Vec<(usize, f64)>], g: &[f64]) -> Option<Vec<f64>> {
    use faer::linalg::solvers::Solve;
    let (m, n) = (g.len(), cols.len());
    let filas = traspuesta(m, cols);
    gram_desplazado(n, &filas, RANK_TOL * RANK_TOL).sp_cholesky(faer::Side::Lower).ok()?;
    let ch = gram_desplazado(n, &filas, 0.0).sp_cholesky(faer::Side::Lower).ok()?;
    let mut x = vec![0.0; n];
    for _ in 0..2 {
        let r = faer::Mat::from_fn(m, 1, |i, _| {
            g[i] + filas[i].iter().map(|&(c, v)| v * x[c]).sum::<f64>()
        });
        let y = ch.solve(&r);
        for (i, f) in filas.iter().enumerate() {
            for &(c, v) in f {
                x[c] -= v * y[(i, 0)];
            }
        }
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// Por debajo de este número de variables el bloque se resuelve en denso.
const NUCLEO_MIN: usize = 300;
const REGULAR: f64 = 1e-9;

/// `J·V`, con `J` por columnas.
fn por_j(m: usize, cols: &[Vec<(usize, f64)>], v: &faer::Mat<f64>) -> faer::Mat<f64> {
    let mut w = faer::Mat::zeros(m, v.ncols());
    for (c, col) in cols.iter().enumerate() {
        for &(r, x) in col {
            for k in 0..v.ncols() {
                w[(r, k)] += x * v[(c, k)];
            }
        }
    }
    w
}

/// Los `k` menores valores singulares (ascendentes) y sus vectores, por iteración inversa en
/// bloque sobre `JᵀJ + δI` (Cholesky dispersa).
fn nucleo(m: usize, cols: &[Vec<(usize, f64)>], k: usize) -> (faer::Mat<f64>, Vec<f64>) {
    use faer::linalg::solvers::Solve;
    let ch = gram_desplazado(m, cols, -REGULAR).sp_cholesky(faer::Side::Lower).unwrap();
    let mut x = 0x9E3779B97F4A7C15u64;
    let mut v = faer::Mat::from_fn(cols.len(), k, |_, _| {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    });
    for _ in 0..8 {
        v = ch.solve(&v).qr().compute_thin_Q();
    }
    let svd = por_j(m, cols, &v).thin_svd().unwrap();
    let s = svd.S().column_vector();
    let sv: Vec<f64> = (0..k).map(|i| s[k - 1 - i]).collect();
    let v = &v * faer::Mat::from_fn(k, k, |r, c| svd.V()[(r, k - 1 - c)]);
    (v, sv)
}

/// Mínima norma dispersa con J deficiente: `(JᵀJ + δI)` refinado, y fuera el núcleo.
fn paso_sin_nucleo(m: usize, cols: &[Vec<(usize, f64)>], g: &[f64]) -> Vec<f64> {
    use faer::linalg::solvers::Solve;
    let n = cols.len();
    let (v, s) = nucleo(m, cols, 32);
    let k = s.iter().filter(|s| **s <= QR_FULL_RANK_TOL).count();
    let ch = gram_desplazado(m, cols, -REGULAR).sp_cholesky(faer::Side::Lower).unwrap();
    let mut x = faer::Mat::<f64>::zeros(n, 1);
    for _ in 0..5 {
        let jx = por_j(m, cols, &x);
        let b = faer::Mat::from_fn(n, 1, |c, _| {
            -cols[c].iter().map(|&(r, a)| a * (g[r] + jx[(r, 0)])).sum::<f64>()
        });
        x += ch.solve(&b);
        for i in 0..k {
            let d: f64 = (0..n).map(|r| v[(r, i)] * x[(r, 0)]).sum();
            for r in 0..n {
                x[(r, 0)] -= d * v[(r, i)];
            }
        }
    }
    (0..n).map(|r| x[(r, 0)]).collect()
}

/// Mínimos cuadrados con J ALTA: ecuaciones normales dispersas y refinamiento con el residuo en
/// J (Björck). Solo si `σ_min(J) > RANK_TOL`, certificado con la Cholesky desplazada.
fn alta_dispersa(cols: &[Vec<(usize, f64)>], g: &[f64]) -> Option<Vec<f64>> {
    use faer::linalg::solvers::Solve;
    let (m, n) = (g.len(), cols.len());
    gram_desplazado(m, cols, RANK_TOL * RANK_TOL).sp_cholesky(faer::Side::Lower).ok()?;
    let ch = gram_desplazado(m, cols, 0.0).sp_cholesky(faer::Side::Lower).ok()?;
    let mut x = vec![0.0; n];
    for _ in 0..6 {
        let mut r = g.to_vec();
        for (c, col) in cols.iter().enumerate() {
            for &(f, v) in col {
                r[f] += v * x[c];
            }
        }
        let b = faer::Mat::from_fn(n, 1, |c, _| cols[c].iter().map(|&(f, v)| v * r[f]).sum());
        let d = ch.solve(&b);
        let (mut nd, mut nx) = (0.0, 0.0);
        for c in 0..n {
            x[c] -= d[(c, 0)];
            nd += d[(c, 0)] * d[(c, 0)];
            nx += x[c] * x[c];
        }
        if !f64::is_finite(nx) {
            return None;
        }
        if nd <= 1e-24 * nx {
            return Some(x);
        }
    }
    None
}

fn densa(m: usize, cols: &[Vec<(usize, f64)>]) -> DMatrix<f64> {
    let mut j = DMatrix::zeros(m, cols.len());
    for (c, col) in cols.iter().enumerate() {
        for &(r, v) in col {
            j[(r, c)] = v;
        }
    }
    j
}

/// Mínima norma por SVD densa de faer, con el umbral absoluto de hoy (1e-12).
fn paso_svd_faer(j: &DMatrix<f64>, g: &DVector<f64>) -> Vec<f64> {
    if j.is_empty() {
        return vec![0.0; j.ncols()];
    }
    let svd = a_faer(j).thin_svd().unwrap();
    let rhs = faer::Mat::from_fn(g.len(), 1, |r, _| g[r]);
    let mut c = svd.U().transpose() * &rhs;
    let s = svd.S().column_vector();
    for i in 0..c.nrows() {
        c[(i, 0)] = if s[i] > 1e-12 { -c[(i, 0)] / s[i] } else { 0.0 };
    }
    let x = svd.V() * &c;
    (0..j.ncols()).map(|r| x[(r, 0)]).collect()
}

/// Mínima norma por descomposición ortogonal completa: QR con pivoteo, corte del rango en
/// [`QR_FULL_RANK_TOL`] y QR de `[R11 R12]ᵀ`.
fn paso_cod(j: &DMatrix<f64>, g: &DVector<f64>) -> Vec<f64> {
    let (m, n) = j.shape();
    let qr = a_faer(j).col_piv_qr();
    let r = qr.thin_R();
    let rango = (0..m.min(n)).take_while(|&i| r[(i, i)].abs() > QR_FULL_RANK_TOL).count();
    let rhs = faer::Mat::from_fn(m, 1, |r, _| g[r]);
    let c = qr.compute_thin_Q().transpose() * &rhs;
    // min‖y‖ con [R11 R12]·y = c1 ⇒ y = W·(WᵀW)⁻¹·c1, W = [R11 R12]ᵀ. Con W = Q₂T: y = Q₂T⁻ᵀc1.
    let w = faer::Mat::from_fn(n, rango, |a, b| if a >= b { r[(b, a)] } else { 0.0 });
    let q2 = w.qr();
    let t = q2.thin_R();
    let mut z = vec![0.0; rango];
    for i in 0..rango {
        let s: f64 = (0..i).map(|k| t[(k, i)] * z[k]).sum();
        z[i] = (c[(i, 0)] - s) / t[(i, i)];
    }
    let z = faer::Mat::from_fn(rango, 1, |r, _| z[r]);
    let y = q2.compute_thin_Q() * &z;
    let mut x = vec![0.0; n];
    let fwd = qr.P().arrays().0;
    for i in 0..n {
        x[fwd[i]] = -y[(i, 0)];
    }
    x
}

#[derive(Debug, Default)]
struct Salida {
    iters: usize,
    /// Primera iteración tras la que la amplitud queda por debajo del mínimo admitido.
    colapso: Option<usize>,
    cruda: bool,
    gdl: usize,
    densos: usize,
    semilla: Vec<f64>,
    conductora: Option<usize>,
    /// `Ok`: los ángulos de cada fotograma.
    res: Option<Vec<Vec<f64>>>,
    error: String,
    t_newton: f64,
    t_rango: f64,
    t_rama: f64,
    t_cont: f64,
}

/// `bar_hinge_solve` desde la semilla, con el álgebra de `metodo`.
fn resuelve(cp: &CreasePattern, metodo: Metodo) -> Salida {
    let config = BarHingeConfig::default();
    let tol = config.newton_tolerance;
    let n_creases = cp.creases.len();
    let mut s = Salida::default();
    let interior: Vec<VertexId> = cp.interior_vertices().collect();
    let fold = pliegues(cp);
    let p = fold.len();
    if p == 0 {
        s.error = "NoFoldCreases".into();
        return s;
    }
    let es_disp = matches!(
        metodo,
        Metodo::Disperso | Metodo::Cholesky | Metodo::DispersoCod | Metodo::DispersoNucleo
    );
    let topo = Topo::new(cp, &interior);
    let mut alg = Algebra::new(&topo, &fold);
    let denso = |fa: &[f64], vars: &[usize], g: &DVector<f64>| -> Vec<f64> {
        let j = constraint_jacobian(cp, &interior, fa, vars);
        match metodo {
            Metodo::FaerSvd => paso_svd_faer(&j, g),
            _ => least_squares_step(&j, g).as_slice().to_vec(),
        }
    };

    let t = Instant::now();
    let mut raw = semilla_cruda(cp, &fold);
    if metodo == Metodo::RefRuido {
        for (i, &c) in fold.iter().enumerate() {
            raw[c] *= 1.0 + if i % 2 == 0 { 1e-15 } else { -1e-15 };
        }
    }
    let mut seed = raw.clone();
    for _ in 0..config.max_newton_iterations {
        let g = if es_disp { topo.g(&seed) } else { constraints(cp, &interior, &seed) };
        if g.norm() < tol {
            break;
        }
        s.iters += 1;
        let delta = if es_disp { alg.paso(metodo, &seed, &g) } else { denso(&seed, &fold, &g) };
        if !delta.iter().all(|x| x.is_finite()) {
            break;
        }
        let norm = delta.iter().fold(0.0_f64, |m, x| m + x * x).sqrt();
        let escala = if norm > SEED_STEP_LIMIT { SEED_STEP_LIMIT / norm } else { 1.0 };
        for (idx, &c) in fold.iter().enumerate() {
            seed[c] += delta[idx] * escala;
        }
        let amp = fold.iter().map(|&c| seed[c].abs()).fold(0.0, f64::max);
        if amp < SEED_FOLD * 0.1 && s.colapso.is_none() {
            s.colapso = Some(s.iters);
        }
    }
    let amp = fold.iter().map(|&c| seed[c].abs()).fold(0.0, f64::max);
    s.cruda = !(SEED_FOLD * 0.1..=SEED_MAX_ANGLE).contains(&amp);
    if s.cruda {
        seed = raw;
    }
    s.t_newton = ms(t);
    s.densos = alg.densos;
    s.semilla = seed.clone();

    let t = Instant::now();
    let mut kernel = vec![0.0; n_creases];
    if es_disp {
        s.gdl = alg.gdl(&seed);
    }
    if !es_disp || s.gdl == 1 {
        let j = constraint_jacobian(cp, &interior, &seed, &fold);
        let gram = j.transpose() * &j;
        if matches!(metodo, Metodo::FaerSvd | Metodo::DispersoCod) {
            let e = a_faer(&gram).self_adjoint_eigen(faer::Side::Lower).unwrap();
            let ev = e.S().column_vector();
            s.gdl = (0..p).filter(|&i| ev[i].max(0.0).sqrt() <= RANK_TOL).count();
            for (idx, &c) in fold.iter().enumerate() {
                kernel[c] = e.U()[(idx, 0)];
            }
        } else {
            let svd = gram.clone().svd(true, true);
            let rank = svd.singular_values.iter().filter(|&&s| s.sqrt() > RANK_TOL).count();
            s.gdl = p - rank;
            let v_t = svd.v_t.unwrap();
            for (idx, &c) in fold.iter().enumerate() {
                kernel[c] = v_t[(p - 1, idx)];
            }
        }
    }
    s.t_rango = ms(t);
    if s.gdl == 0 {
        s.error = "NotSingleDof 0".into();
        return s;
    }
    if s.gdl > 1 {
        let t = Instant::now();
        s.res = multi_dof_trajectory(cp, &interior, &fold, n_creases, &config, &Go::always());
        s.t_cont = ms(t);
        if s.res.is_none() {
            s.error = format!("NotSingleDof {}", s.gdl);
        }
        return s;
    }

    if std::env::var("ORIGAMI_BENCH_HASTA_RANGO").is_ok() {
        // Solo lo que cambiaría la propuesta: semilla, GDL y núcleo (en lugar de la trayectoria).
        s.res = Some(vec![kernel]);
        return s;
    }
    let t = Instant::now();
    let signo = |c: usize| branch_sign(cp.creases[c].target_fold_angle);
    let deseo: Vec<f64> = fold.iter().map(|&c| signo(c)).collect();
    if let Some(v) =
        second_order_branch(cp, &interior, &fold, &vec![0.0; n_creases], &deseo, &Go::always())
    {
        for (idx, &c) in fold.iter().enumerate() {
            kernel[c] = v[idx];
        }
    }
    s.t_rama = ms(t);
    let t = Instant::now();
    let driver = *fold
        .iter()
        .max_by(|&&a, &&b| kernel[a].abs().partial_cmp(&kernel[b].abs()).unwrap())
        .unwrap();
    s.conductora = Some(driver);
    if kernel[driver].signum() * signo(driver) < 0.0 {
        for &c in &fold {
            kernel[c] = -kernel[c];
        }
    }
    let objetivo = cp.creases[driver].target_fold_angle;
    let drive =
        if objetivo != 0.0 { objetivo } else { signo(driver) * std::f64::consts::FRAC_PI_2 };
    let free: Vec<usize> = fold.iter().copied().filter(|&c| c != driver).collect();
    let n = config.continuation_steps;
    let mut fa = vec![0.0; n_creases];
    let scale = (drive / n as f64) / kernel[driver];
    for (i, &c) in fold.iter().enumerate() {
        fa[c] = scale * kernel[c];
        if metodo == Metodo::RefRuido {
            fa[c] *= 1.0 + if i % 2 == 0 { 1e-15 } else { -1e-15 };
        }
    }
    if let Some(r) = backward_trajectory(cp, &interior, &fold, n_creases, &config, &Go::always()) {
        s.res = Some(r);
        s.t_cont = ms(t);
        return s;
    }
    let mut alg = Algebra::new(&topo, &free);
    let mut cuadros = vec![vec![0.0; n_creases]];
    for k in 1..=n {
        fa[driver] = (k as f64 / n as f64) * drive;
        let mut converged = false;
        for _ in 0..config.max_newton_iterations {
            let g = if es_disp { topo.g(&fa) } else { constraints(cp, &interior, &fa) };
            if g.norm() < tol {
                converged = true;
                break;
            }
            let delta = if es_disp { alg.paso(metodo, &fa, &g) } else { denso(&fa, &free, &g) };
            if !delta.iter().all(|x| x.is_finite()) {
                break;
            }
            for (idx, &c) in free.iter().enumerate() {
                fa[c] += delta[idx];
            }
        }
        if !converged {
            s.error = format!("LoopClosureDiverged paso {k}");
            s.t_cont = ms(t);
            return s;
        }
        cuadros.push(fa.clone());
    }
    s.densos += 1000 * alg.densos;
    s.t_cont = ms(t);
    s.res = Some(cuadros);
    s
}

fn dif(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
}

/// Compara con la referencia. `true` si el veredicto y la trayectoria coinciden.
fn compara(nombre: &str, m: Metodo, r: &Salida, s: &Salida) -> bool {
    let (dtray, dfin) = match (&r.res, &s.res) {
        (Some(a), Some(b)) => (
            a.iter().zip(b).map(|(x, y)| dif(x, y)).fold(0.0, f64::max),
            dif(a.last().unwrap(), b.last().unwrap()),
        ),
        _ => (0.0, 0.0),
    };
    let igual =
        r.error == s.error && r.gdl == s.gdl && r.res.is_some() == s.res.is_some() && dtray < 1e-6;
    println!(
        "CMP {} {nombre} {m:?}: it {}/{} cruda {}/{} gdl {}/{} cond {:?}/{:?} err [{}]/[{}] dsem={:.1e} dtray={dtray:.1e} dfin={dfin:.1e} densos={} | newton {:.1}/{:.1} rango {:.1}/{:.1} rama {:.1}/{:.1} cont {:.1}/{:.1} ms",
        if igual { "IGUAL" } else { "DISTINTO" },
        r.iters, s.iters, r.cruda as u8, s.cruda as u8, r.gdl, s.gdl,
        r.conductora, s.conductora, r.error, s.error, dif(&r.semilla, &s.semilla), s.densos,
        r.t_newton, s.t_newton, r.t_rango, s.t_rango, r.t_rama, s.t_rama, r.t_cont, s.t_cont
    );
    igual
}

/// Objetivos a ±π exactos: es lo que activa `backward_trajectory`.
fn a_pi(cp: &CreasePattern, fraccion: f64) -> CreasePattern {
    let mut cp = cp.clone();
    for c in cp.creases.iter_mut().filter(|c| c.assignment.is_fold()) {
        c.target_fold_angle = branch_sign(c.target_fold_angle) * fraccion * std::f64::consts::PI;
    }
    cp
}

/// Los casos de la comparación: el corpus (con los generadores y los Miura de libro además a ±π
/// y a 0,99π), los fixtures del motor y el dataset 200×2.
fn casos_de_comparacion() -> Vec<(String, CreasePattern)> {
    let mut casos: Vec<(String, CreasePattern)> = vec![];
    for Patron { nombre, cp } in corpus() {
        if nombre.starts_with("gen_") || nombre.starts_with("libro_") {
            casos.push((format!("{nombre}@pi"), a_pi(&cp, 1.0)));
            casos.push((format!("{nombre}@.99pi"), a_pi(&cp, 0.99)));
        }
        casos.push((nombre, cp));
    }
    if std::env::var_os("ORIGAMI_BENCH_SOLO").is_none_or(|s| s.is_empty()) {
        let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for f in [
            "miura_3x3",
            "single_vertex_miura",
            "non_rigid",
            "kawasaki_violation",
            "maekawa_violation",
        ] {
            let t = std::fs::read_to_string(raiz.join(format!("tests/fixtures/{f}.json"))).unwrap();
            casos.push((format!("fix_{f}"), CreasePattern::from_json_str(&t).unwrap()));
        }
        let datos = raiz.join("../data/fixtures/dataset_seed42_n200.jsonl");
        for (i, l) in std::fs::read_to_string(datos).unwrap().lines().enumerate() {
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            let cp: CreasePattern = serde_json::from_value(v["cp"].clone()).unwrap();
            casos.push((format!("datos_{i}@.99pi"), a_pi(&cp, 0.99)));
            casos.push((format!("datos_{i}"), cp));
        }
    }
    casos
}

#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_CORPUS"]
fn prototipos_frente_a_hoy() {
    let casos = casos_de_comparacion();
    let metodos = [
        Metodo::RefRuido,
        Metodo::Disperso,
        Metodo::Cholesky,
        Metodo::FaerSvd,
        Metodo::DispersoCod,
        Metodo::DispersoNucleo,
    ];
    let mut cuenta = [[0usize; 2]; 6];
    let mut pliegan = 0;
    for (nombre, cp) in &casos {
        let r = resuelve(cp, Metodo::Ref);
        // La copia tiene que ser EL solver, no algo parecido.
        if cp.creases.len() < 500 && std::env::var("ORIGAMI_BENCH_HASTA_RANGO").is_err() {
            match (bar_hinge_solve(cp, &BarHingeConfig::default()), &r.res) {
                (Ok(t), Some(c)) => {
                    assert_eq!(t.dof, r.gdl);
                    assert!(
                        t.frames.iter().zip(c).all(|(f, a)| &f.state.fold_angles == a),
                        "{nombre}"
                    );
                }
                (Err(_), None) => {}
                _ => panic!("la copia difiere del solver en {nombre}"),
            }
        }
        pliegan += (r.gdl == 1 && r.res.is_some()) as usize;
        for (i, &m) in metodos.iter().enumerate() {
            let s = resuelve(cp, m);
            cuenta[i][!compara(nombre, m, &r, &s) as usize] += 1;
        }
    }
    println!("CMP TOTAL casos={} con trayectoria de 1 GDL={pliegan}", casos.len());
    for (i, m) in metodos.iter().enumerate() {
        println!("CMP TOTAL {m:?}: iguales={} distintos={}", cuenta[i][0], cuenta[i][1]);
    }
}

/// Los patrones donde la referencia no acaba: solo el prototipo, con su tiempo y su memoria.
#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_CORPUS"]
fn solo_el_prototipo_disperso() {
    let metodo = match std::env::var_os("ORIGAMI_BENCH_NUCLEO") {
        Some(_) => Metodo::DispersoNucleo,
        None => Metodo::Cholesky,
    };
    for Patron { nombre, cp } in corpus() {
        let t = Instant::now();
        let tol = crate::validate::ValidationConfig::default().kawasaki_tolerance;
        let avisos = crate::kawasaki::kawasaki_check(&cp, tol).is_err() as usize
            + crate::maekawa::maekawa_check(&cp).is_err() as usize
            + crate::flat_fold::local_flat_foldability_check(&cp, tol).is_err() as usize;
        println!("SOLO {nombre}: validaciones locales {:.0} ms (avisos {avisos})", ms(t));
        let t = Instant::now();
        let s = resuelve(&cp, metodo);
        let (m, p) = (3 * cp.interior_vertices().count(), pliegues(&cp).len());
        println!(
            "SOLO {nombre}: J {m}x{p} (densa {:.0} MB, Gram {:.0} MB) it={} cruda={} colapso={:?} densos={} gdl={} err=[{}] newton={:.0} rango={:.0} cont={:.0} total={:.0} ms",
            (m * p * 8) as f64 / 1e6, (p * p * 8) as f64 / 1e6,
            s.iters, s.cruda, s.colapso, s.densos, s.gdl, s.error, s.t_newton, s.t_rango, s.t_cont, ms(t)
        );
    }
}

/// El MISMO paso (misma J, misma g) por cada álgebra, a lo largo del Newton de hoy: la mayor
/// diferencia relativa frente a `least_squares_step`, aparte las J con garantía y las que no.
#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_CORPUS"]
fn el_mismo_paso_por_cada_algebra() {
    for Patron { nombre, cp } in corpus() {
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold = pliegues(&cp);
        if fold.is_empty() || interior.is_empty() {
            continue;
        }
        let topo = Topo::new(&cp, &interior);
        let mut alg = Algebra::new(&topo, &fold);
        let mut seed = semilla_cruda(&cp, &fold);
        let metodos = [Metodo::Disperso, Metodo::Cholesky, Metodo::DispersoNucleo];
        // [método][con garantía / sin ella]
        let mut peor = [[0.0_f64; 2]; 4];
        let mut pasos = 0;
        for _ in 0..50 {
            let g = constraints(&cp, &interior, &seed);
            if g.norm() < 1e-12 {
                break;
            }
            pasos += 1;
            let j = constraint_jacobian(&cp, &interior, &seed, &fold);
            let hoy = least_squares_step(&j, &g);
            let rel = |d: &[f64]| (DVector::from_row_slice(d) - &hoy).norm() / hoy.norm();
            for (i, &m) in metodos.iter().enumerate() {
                let antes = alg.densos;
                let d = alg.paso(m, &seed, &g);
                let sin = (alg.densos > antes) as usize;
                peor[i][sin] = peor[i][sin].max(rel(&d));
            }
            peor[3][0] = peor[3][0].max(rel(&paso_svd_faer(&j, &g)));
            let escala = (SEED_STEP_LIMIT / hoy.norm()).min(1.0);
            for (i, &c) in fold.iter().enumerate() {
                seed[c] += hoy[i] * escala;
            }
        }
        println!(
            "PASO {nombre}: {pasos} pasos | QR {:.0e} sin garantía {:.0e} | Cholesky {:.0e} sin {:.0e} | núcleo {:.0e} sin {:.0e} | SVD faer {:.0e}",
            peor[0][0], peor[0][1], peor[1][0], peor[1][1], peor[2][0], peor[2][1], peor[3][0]
        );
    }
}

/// 2.0c: EL SOLVER DE PRODUCCIÓN (`SolverRoute::Auto`) frente al de hoy.
///
/// Compara cada caso del corpus con `resuelve(Metodo::Ref)` (copia del solver anterior, comprobada
/// bit a bit contra él) y, además, con la ruta `Dense` del propio `bar_hinge_solve_route`, que es
/// la que quedó alcanzable. Con `ORIGAMI_BENCH_HASTA_RANGO=1` se compara solo hasta el rango
/// (GDL y núcleo), que es lo único que cambia la ruta rápida y es lo que se puede medir en los
/// patrones donde el solver anterior no acaba. `ORIGAMI_BENCH_MAX=n` filtra por tamaño y
/// `ORIGAMI_BENCH_FORZAR=1` baja a 0 el umbral de la ruta rápida.
#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_CORPUS"]
fn produccion_frente_a_hoy() {
    let hasta_rango = std::env::var_os("ORIGAMI_BENCH_HASTA_RANGO").is_some();
    // `ORIGAMI_BENCH_FORZAR=1`: la ruta rápida desde 0 pliegues, para medirla en los patrones
    // pequeños (con el umbral de producción, 300, no entra en ninguno de los 556 casos).
    let forzar = std::env::var_os("ORIGAMI_BENCH_FORZAR").is_some();
    let config = BarHingeConfig {
        fast_min_folds: if forzar { 0 } else { 300 },
        ..BarHingeConfig::default()
    };
    let mut tot = [0usize; 2];
    let (mut cert_total, mut cert_casos) = (0, 0);
    let mut dif_dof = 0;
    let mut hay_dense = 0;
    for (nombre, cp) in casos_de_comparacion() {
        let t0 = Instant::now();
        let r = resuelve(&cp, Metodo::Ref);
        let t_ref = ms(t0);
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold = pliegues(&cp);
        if hasta_rango {
            if fold.is_empty() {
                continue;
            }
            let t1 = Instant::now();
            let rango = project_seed_and_rank(
                &cp,
                &interior,
                &fold,
                &config,
                SolverRoute::Auto,
                &Go::always(),
                semilla_cruda(&cp, &fold),
            );
            let t_prod = ms(t1);
            let (igual, txt) = match rango {
                Ok(s) => {
                    let nucleo = match (&s.kernel, r.res.as_ref().and_then(|c| c.first())) {
                        (Some(k), Some(c)) => {
                            let kr: Vec<f64> = fold.iter().map(|&i| c[i]).collect();
                            let a = dif(&kr, k);
                            let b =
                                kr.iter().zip(k).map(|(x, y)| (x + y).abs()).fold(0.0, f64::max);
                            a.min(b)
                        }
                        _ => 0.0,
                    };
                    (
                        s.dof == r.gdl && nucleo < 1e-6,
                        format!("gdl {}/{} nucleo={nucleo:.1e}", r.gdl, s.dof),
                    )
                }
                Err(e) => (false, format!("error {e}")),
            };
            println!(
                "PROD {} {nombre}: {txt} | ref {t_ref:.0} ms prod {t_prod:.0} ms",
                if igual { "IGUAL" } else { "DISTINTO" }
            );
            tot[!igual as usize] += 1;
            continue;
        }
        let cert0 = sparse_route::certificados();
        let t1 = Instant::now();
        let prod = bar_hinge_solve_route(&cp, &config, SolverRoute::Auto);
        let cert = sparse_route::certificados() - cert0;
        cert_total += cert;
        cert_casos += (cert > 0) as usize;
        let t_prod = ms(t1);
        let t2 = Instant::now();
        let dense = bar_hinge_solve_route(&cp, &BarHingeConfig::default(), SolverRoute::Dense);
        let t_dense = ms(t2);
        // La ruta alcanzable «Dense» es EL solver de siempre: bit a bit con la copia.
        if let (Ok(d), Some(c)) = (&dense, &r.res) {
            assert!(d.frames.iter().zip(c).all(|(f, a)| &f.state.fold_angles == a), "{nombre}");
            hay_dense += 1;
        }
        let (ok, dof, error) = match &prod {
            Ok(t) => (true, t.dof, String::new()),
            Err(RigidFoldError::NotSingleDof { detected }) => {
                (false, *detected, format!("NotSingleDof {detected}"))
            }
            Err(RigidFoldError::NoFoldCreases) => (false, 0, "NoFoldCreases".into()),
            Err(RigidFoldError::LoopClosureDiverged { step, .. }) => {
                (false, 1, format!("LoopClosureDiverged paso {step}"))
            }
            Err(e) => (false, 0, format!("{e}")),
        };
        let dtray = match (&prod, &r.res) {
            (Ok(t), Some(c)) => t
                .frames
                .iter()
                .zip(c)
                .map(|(f, a)| dif(&f.state.fold_angles, a))
                .fold(0.0, f64::max),
            _ => 0.0,
        };
        let mismo_veredicto = ok == r.res.is_some() && (ok || error == r.error);
        let mismo_dof = !ok || dof == r.gdl;
        let igual = mismo_veredicto && mismo_dof && dtray < 1e-6;
        dif_dof += (!mismo_dof || !mismo_veredicto) as usize;
        println!(
            "PROD {} {nombre}: ok {}/{} gdl {}/{} err [{}]/[{}] dtray={dtray:.1e} cert={cert} | ref {t_ref:.0} dense {t_dense:.0} prod {t_prod:.0} ms",
            if igual { "IGUAL" } else { "DISTINTO" },
            r.res.is_some(), ok, r.gdl, dof, r.error, error
        );
        tot[!igual as usize] += 1;
    }
    println!(
        "PROD TOTAL iguales={} distintos={} cambios de veredicto/GDL={dif_dof} dense bit a bit={hay_dense} | la ruta rápida certificó en {cert_casos} casos ({cert_total} veces)",
        tot[0], tot[1]
    );
}

/// 2.0c: tiempos de extremo a extremo de la validación (`validate_and_solve`) con la ruta de
/// producción y, con `ORIGAMI_BENCH_DENSO=1`, también con la de siempre (`Dense`: en Hu Tao son
/// unos 4,5 min y en los tableros de 12×12 no acaba, así que se filtra con `ORIGAMI_BENCH_SOLO`).
#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_CORPUS"]
fn tiempos_de_la_validacion() {
    let denso = std::env::var_os("ORIGAMI_BENCH_DENSO").is_some();
    for Patron { nombre, cp } in corpus() {
        let veredicto = |r: &Option<Result<FoldTrajectory, RigidFoldError>>| match r {
            Some(Ok(t)) => format!("Ok dof={}", t.dof),
            Some(Err(e)) => format!("Err {}", e.to_string().chars().take(60).collect::<String>()),
            None => "sin solver".into(),
        };
        let t = Instant::now();
        let v =
            crate::validate::validate_and_solve(&cp, &crate::validate::ValidationConfig::default());
        println!(
            "TIEMPO {nombre} ({} pliegues): producción {:.0} ms -> {} dof={:?} too_large={}",
            pliegues(&cp).len(),
            ms(t),
            veredicto(&v.rigid),
            v.report.rigid_dof,
            v.report.rigid_too_large
        );
        if denso {
            let t = Instant::now();
            let r = bar_hinge_solve_route(&cp, &BarHingeConfig::default(), SolverRoute::Dense);
            println!(
                "TIEMPO {nombre}: siempre (solo el solver) {:.0} ms -> {}",
                ms(t),
                veredicto(&Some(r))
            );
        }
    }
}

/// 2.1: el retraso del botón «Cancelar» = el mayor intervalo entre dos consultas de `keep_going`
/// durante la validación entera (`validate_and_solve_with`: solver y Möller).
///
/// `ORIGAMI_BENCH_SOLO=a,b` elige los patrones del corpus.
#[test]
#[ignore = "medición: lee ORIGAMI_BENCH_CORPUS"]
fn intervalo_entre_consultas_de_cancelacion() {
    for Patron { nombre, cp } in corpus() {
        let ultima = std::cell::Cell::new(Instant::now());
        let (n, peor, donde) = (
            std::cell::Cell::new(0usize),
            std::cell::Cell::new(0.0_f64),
            std::cell::Cell::new(0usize),
        );
        let t = Instant::now();
        let r = crate::validate::validate_and_solve_with(
            &cp,
            &crate::validate::ValidationConfig::default(),
            &|| {
                let ahora = Instant::now();
                let gap = (ahora - ultima.get()).as_secs_f64() * 1000.0;
                if gap > peor.get() {
                    peor.set(gap);
                    donde.set(n.get());
                }
                n.set(n.get() + 1);
                ultima.set(ahora);
                true
            },
        );
        // Lo que queda entre la última consulta y el final también cuenta.
        let cola = ultima.get().elapsed().as_secs_f64() * 1000.0;
        println!(
            "GAP {nombre} ({} pliegues): total {:.0} ms, {} consultas, mayor intervalo {:.1} ms (en la consulta {}), cola {:.1} ms, veredicto {}",
            pliegues(&cp).len(),
            ms(t),
            n.get(),
            peor.get(),
            donde.get(),
            cola,
            r.map_or("cancelado".into(), |v| format!("dof={:?}", v.report.rigid_dof)),
        );
    }
}
