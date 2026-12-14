//! Ruta RÁPIDA del solver rígido para patrones grandes (decisión D5 de `secuencia-plegado-3d`).
//!
//! # Qué es y por qué existe
//!
//! La proyección de la semilla de `bar_hinge_solve` hace hasta 50 pasos de Newton, y cada uno
//! era una QR DENSA con pivotes sobre un Jacobiano de 3·vértices × pliegues que tiene un 0,2 %
//! de no nulos. Medido en Hu Tao (2886×1432): 271 s de 271 s. Aquí el mismo paso sale de la
//! Cholesky DISPERSA de `JᵀJ` con refinamiento (0,4 s), y el rango, de la propia Cholesky del
//! Gram desplazado.
//!
//! # Por qué NO la QR dispersa de faer
//!
//! `faer` 0.24.4 hace PANIC en su QR dispersa (`sparse/linalg/qr.rs:789`) con bloques que tienen
//! valores singulares exactamente nulos (medido con un tablero 12×12 con pliegues perimetrales).
//! En wasm un panic aborta el módulo y mata la app. La Cholesky devuelve `Err`.
//!
//! # El contrato: certifica o no actúa
//!
//! Ninguna función de aquí decide a ciegas. Cada una devuelve `None` salvo que la Cholesky de
//! `JᵀJ − RANK_TOL²·I` (o de `JJᵀ − RANK_TOL²·I` si hay menos ecuaciones que incógnitas) exista,
//! lo que equivale a que TODO valor singular supere `RANK_TOL`: el mismo umbral con que el
//! solver de hoy cuenta el rango. Con rango completo la solución de mínimos cuadrados (o de
//! mínima norma) es ÚNICA, así que da lo mismo que la pseudo-inversa salvo redondeo. Si no se
//! certifica, quien llama sigue con el álgebra de hoy. Ningún camino hace `unwrap`: una entrada
//! que `faer` rechaza es un `None`, no un panic.
//!
//! Solo se usa con [`FAST_MIN_FOLDS`] pliegues o más: por debajo, el solver es el de siempre bit
//! a bit (el 2×2 de IDSC cambia de 1 a 2 GDL con 1e-15 de ruido en la semilla).
use super::*;
use faer::linalg::solvers::Solve;
use faer::sparse::{SparseColMat, Triplet};

// Cuántas veces entró la ruta rápida en este hilo (solo pruebas): sujeta que por debajo de
// `FAST_MIN_FOLDS` no se usa.
#[cfg(test)]
thread_local! {
    static USOS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static DENSOS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CERTIFICADOS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Cuántas veces la ruta rápida CERTIFICÓ y respondió (solo pruebas y bancos).
#[cfg(test)]
pub(super) fn certificados() -> usize {
    CERTIFICADOS.with(|c| c.get())
}

#[cfg(test)]
fn cuenta_certificado() {
    CERTIFICADOS.with(|c| c.set(c.get() + 1));
}

/// Cuántas veces se formó el Jacobiano DENSO de la semilla o del rango (solo pruebas).
#[cfg(test)]
pub(super) fn cuenta_denso() {
    DENSOS.with(|c| c.set(c.get() + 1));
}

#[cfg(test)]
fn densos() -> usize {
    DENSOS.with(|c| c.get())
}

#[cfg(test)]
fn reinicia_densos() {
    DENSOS.with(|c| c.set(0));
}

#[cfg(test)]
fn cuenta_uso() {
    USOS.with(|c| c.set(c.get() + 1));
}

#[cfg(test)]
fn reinicia_usos() {
    USOS.with(|c| c.set(0));
}

#[cfg(test)]
fn usos() -> usize {
    USOS.with(|c| c.get())
}

/// Con menos pliegues que esto, el solver NO toca la ruta rápida.
pub(super) const FAST_MIN_FOLDS: usize = 300;

type Dispersa = SparseColMat<usize, f64>;
/// Columna dispersa: `(fila, valor)`.
type Columna = Vec<(usize, f64)>;

/// Un bloque conexo de `J`: los vértices interiores que toca y sus variables (índices en `vars`).
struct Bloque {
    verts: Vec<usize>,
    cols: Vec<usize>,
}

/// La estructura de `J` para un conjunto fijo de variables, calculada una vez.
pub(super) struct FastRoute {
    stars: Vec<Vec<CreaseId>>,
    sectors: Vec<Vec<f64>>,
    rows_of: Vec<Vec<usize>>,
    vars: Vec<usize>,
    bloques: Vec<Bloque>,
    /// Posición de cada vértice interior dentro de su bloque.
    fila_local: Vec<usize>,
    /// Variables que no entran en ningún lazo (creases de borde a borde): columnas NULAS de `J`.
    nulas: usize,
}

impl FastRoute {
    pub(super) fn new(cp: &CreasePattern, interior: &[VertexId], vars: &[usize]) -> Self {
        let stars: Vec<Vec<CreaseId>> = interior.iter().map(|&v| cp.vertex_star(v)).collect();
        let sectors: Vec<Vec<f64>> = interior.iter().map(|&v| cp.sector_angles(v)).collect();
        let mut rows_of: Vec<Vec<usize>> = vec![Vec::new(); cp.creases.len()];
        for (k, star) in stars.iter().enumerate() {
            for &c in star {
                rows_of[c].push(k);
            }
        }
        // Componentes conexas del grafo vértice–crease (unión-búsqueda).
        let n = stars.len();
        let mut padre: Vec<usize> = (0..n).collect();
        fn raiz(p: &mut [usize], mut x: usize) -> usize {
            while p[x] != x {
                p[x] = p[p[x]];
                x = p[x];
            }
            x
        }
        for &c in vars {
            if let [a, b] = rows_of[c][..] {
                let (a, b) = (raiz(&mut padre, a), raiz(&mut padre, b));
                padre[a] = b;
            }
        }
        let mut por: std::collections::BTreeMap<usize, Bloque> = Default::default();
        for v in 0..n {
            let r = raiz(&mut padre, v);
            por.entry(r).or_insert_with(|| Bloque { verts: vec![], cols: vec![] }).verts.push(v);
        }
        let mut nulas = 0;
        for (i, &c) in vars.iter().enumerate() {
            match rows_of[c].first() {
                Some(&v) => {
                    let r = raiz(&mut padre, v);
                    if let Some(b) = por.get_mut(&r) {
                        b.cols.push(i);
                    }
                }
                None => nulas += 1,
            }
        }
        let bloques: Vec<Bloque> = por.into_values().filter(|b| !b.cols.is_empty()).collect();
        let mut fila_local = vec![0; n];
        for b in &bloques {
            for (i, &v) in b.verts.iter().enumerate() {
                fila_local[v] = i;
            }
        }
        Self { stars, sectors, rows_of, vars: vars.to_vec(), bloques, fila_local, nulas }
    }

    /// El residuo de un vértice: el MISMO producto, en el mismo orden, que `constraint_jacobian`.
    fn residuo(&self, k: usize, fa: &[f64]) -> Vector3<f64> {
        let mut m = Matrix3::identity();
        for (i, &c) in self.stars[k].iter().enumerate() {
            m *= rot_x(fa[c]) * rot_z(self.sectors[k][i]);
        }
        skew_residual(&m)
    }

    /// Columnas de `J` (diferencias centrales, como `constraint_jacobian`), sin matriz densa.
    fn columnas(&self, fa0: &[f64]) -> Vec<Columna> {
        let mut fa = fa0.to_vec();
        self.vars
            .iter()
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

    /// Las columnas del bloque `b`, con las filas renumeradas dentro del bloque.
    fn local(&self, b: usize, cols: &[Columna]) -> Vec<Columna> {
        self.bloques[b]
            .cols
            .iter()
            .map(|&c| {
                cols[c].iter().map(|&(r, v)| (3 * self.fila_local[r / 3] + r % 3, v)).collect()
            })
            .collect()
    }

    /// El paso de Newton `−J⁺·g` para TODAS las variables, o `None` si algún bloque no certifica
    /// rango completo.
    pub(super) fn step(&self, fa: &[f64], g: &DVector<f64>) -> Option<Vec<f64>> {
        #[cfg(test)]
        cuenta_uso();
        let cols = self.columnas(fa);
        let mut d = vec![0.0; self.vars.len()];
        for (b, bloque) in self.bloques.iter().enumerate() {
            let local = self.local(b, &cols);
            let gl: Vec<f64> =
                bloque.verts.iter().flat_map(|&v| [g[3 * v], g[3 * v + 1], g[3 * v + 2]]).collect();
            let x = if gl.len() < local.len() {
                paso_ancho(&local, &gl)?
            } else {
                paso_alto(&local, &gl)?
            };
            for (i, &c) in bloque.cols.iter().enumerate() {
                d[c] = x[i];
            }
        }
        #[cfg(test)]
        cuenta_certificado();
        Some(d)
    }
}

impl FastRoute {
    /// Grados de libertad `p − rango(J)` en `fa`, SOLO si cada bloque certifica su rango: la
    /// Cholesky de `JᵀJ − RANK_TOL²·I` existe si y solo si todo valor singular supera `RANK_TOL`
    /// (rango de columna completo: 0 GDL en el bloque); con menos ecuaciones que incógnitas, la de
    /// `JJᵀ − RANK_TOL²·I` certifica rango de FILA completo y deja `n − m` GDL. `None` si algún
    /// bloque no certifica: el rango se mira entonces con el álgebra de hoy.
    pub(super) fn dof(&self, fa: &[f64]) -> Option<usize> {
        #[cfg(test)]
        cuenta_uso();
        let cols = self.columnas(fa);
        let tau2 = RANK_TOL * RANK_TOL;
        let mut total = self.nulas;
        for b in 0..self.bloques.len() {
            let local = self.local(b, &cols);
            let m = 3 * self.bloques[b].verts.len();
            let n = local.len();
            let certificado = if m >= n {
                gram_desplazado(m, &local, tau2)?.sp_cholesky(faer::Side::Lower).is_ok()
            } else {
                gram_desplazado(n, &traspuesta(m, &local), tau2)?
                    .sp_cholesky(faer::Side::Lower)
                    .is_ok()
            };
            if !certificado {
                return None;
            }
            total += n.saturating_sub(m);
        }
        #[cfg(test)]
        cuenta_certificado();
        Some(total)
    }
}

/// `JᵀJ − tau2·I` dispersa, con `m` filas de `J`.
fn gram_desplazado(m: usize, cols: &[Columna], tau2: f64) -> Option<Dispersa> {
    let mut filas: Vec<Columna> = vec![vec![]; m];
    for (c, col) in cols.iter().enumerate() {
        for &(r, v) in col {
            filas[r].push((c, v));
        }
    }
    let mut t: Vec<Triplet<usize, usize, f64>> =
        (0..cols.len()).map(|c| Triplet::new(c, c, -tau2)).collect();
    for f in &filas {
        for &(a, x) in f {
            t.extend(f.iter().map(|&(b, y)| Triplet::new(a, b, x * y)));
        }
    }
    Dispersa::try_new_from_triplets(cols.len(), cols.len(), &t).ok()
}

fn traspuesta(m: usize, cols: &[Columna]) -> Vec<Columna> {
    let mut filas = vec![vec![]; m];
    for (c, col) in cols.iter().enumerate() {
        for &(r, v) in col {
            filas[r].push((c, v));
        }
    }
    filas
}

/// Mínimos cuadrados con `J` ALTA (`m ≥ n`): ecuaciones normales dispersas y refinamiento con el
/// residuo en `J` (Björck). Solo si `σ_min(J) > RANK_TOL`, certificado con la Cholesky desplazada.
fn paso_alto(cols: &[Columna], g: &[f64]) -> Option<Vec<f64>> {
    let (m, n) = (g.len(), cols.len());
    gram_desplazado(m, cols, RANK_TOL * RANK_TOL)?.sp_cholesky(faer::Side::Lower).ok()?;
    let ch = gram_desplazado(m, cols, 0.0)?.sp_cholesky(faer::Side::Lower).ok()?;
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

/// Mínima norma con MENOS ecuaciones que incógnitas: `x = −Jᵀ(JJᵀ)⁻¹g` por Cholesky dispersa y un
/// refinamiento. Solo si `σ_min(J) > RANK_TOL` (certificado con la Cholesky desplazada).
fn paso_ancho(cols: &[Columna], g: &[f64]) -> Option<Vec<f64>> {
    let (m, n) = (g.len(), cols.len());
    let filas = traspuesta(m, cols);
    gram_desplazado(n, &filas, RANK_TOL * RANK_TOL)?.sp_cholesky(faer::Side::Lower).ok()?;
    let ch = gram_desplazado(n, &filas, 0.0)?.sp_cholesky(faer::Side::Lower).ok()?;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Miura-ori de LIBRO de `cols`×`rows` celdas: filas rectas, columnas en zigzag. Pliega con un
    /// grado de libertad. Misma construcción que `figure-protocol/tests/build_cost_bench_test.rs`.
    fn miura_de_libro(cols: usize, rows: usize) -> CreasePattern {
        use crate::cp::{Crease, CreaseAssignment, Face, Vertex};
        let objetivo = 0.99 * std::f64::consts::PI;
        let idx = |i: usize, j: usize| i * (cols + 1) + j;
        let vertices = (0..=rows)
            .flat_map(|i| {
                (0..=cols).map(move |j| Vertex {
                    position: nalgebra::Point2::new(
                        j as f64 + (i % 2) as f64 * 0.35,
                        i as f64 * 0.8,
                    ),
                    is_boundary: i == 0 || j == 0 || i == rows || j == cols,
                })
            })
            .collect();
        let arista = |v0, v1, assignment| {
            let target_fold_angle = match assignment {
                CreaseAssignment::Mountain => -objetivo,
                CreaseAssignment::Valley => objetivo,
                _ => 0.0,
            };
            Crease { v0, v1, assignment, target_fold_angle }
        };
        let mut creases = Vec::new();
        for i in 0..=rows {
            for j in 0..cols {
                let borde = i == 0 || i == rows;
                let a = if borde { CreaseAssignment::Border } else { CreaseAssignment::Mountain };
                creases.push(arista(idx(i, j), idx(i, j + 1), a));
            }
        }
        for i in 0..rows {
            for j in 0..=cols {
                let a = match (j == 0 || j == cols, i % 2) {
                    (true, _) => CreaseAssignment::Border,
                    (_, 0) => CreaseAssignment::Mountain,
                    _ => CreaseAssignment::Valley,
                };
                creases.push(arista(idx(i, j), idx(i + 1, j), a));
            }
        }
        let faces = (0..rows)
            .flat_map(|i| {
                (0..cols).map(move |j| Face {
                    vertices: vec![idx(i, j), idx(i, j + 1), idx(i + 1, j + 1), idx(i + 1, j)],
                })
            })
            .collect();
        CreasePattern { vertices, creases, faces }
    }

    /// El mismo Miura con los vértices INTERIORES movidos un poco: pierde el mecanismo y J queda de
    /// rango completo (el papel es rígido). Determinista.
    fn miura_rigido(cols: usize, rows: usize) -> CreasePattern {
        let mut cp = miura_de_libro(cols, rows);
        let mut x = 0x2545F4914F6CDD1Du64;
        for v in cp.vertices.iter_mut().filter(|v| !v.is_boundary) {
            for k in 0..2 {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let u = (x >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
                v.position[k] += 0.08 * u;
            }
        }
        cp
    }

    fn pliegues(cp: &CreasePattern) -> Vec<usize> {
        (0..cp.creases.len()).filter(|&c| cp.creases[c].assignment.is_fold()).collect()
    }

    fn semilla(cp: &CreasePattern) -> Vec<f64> {
        (0..cp.creases.len())
            .map(|c| {
                if cp.creases[c].assignment.is_fold() {
                    SEED_FOLD * branch_sign(cp.creases[c].target_fold_angle)
                } else {
                    0.0
                }
            })
            .collect()
    }

    #[test]
    fn cholesky_da_el_mismo_paso_que_la_qr_en_rango_completo() {
        let cp = miura_rigido(14, 14);
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold = pliegues(&cp);
        assert!(fold.len() >= 300, "{} pliegues", fold.len());
        let fa = semilla(&cp);
        let g = constraints(&cp, &interior, &fa);
        let j = constraint_jacobian(&cp, &interior, &fa, &fold);
        let hoy = least_squares_step(&j, &g);
        let ruta = FastRoute::new(&cp, &interior, &fold);
        let rapido = ruta.step(&fa, &g).expect("J de rango completo: la Cholesky certifica");
        let dif = (DVector::from_vec(rapido) - &hoy).norm() / hoy.norm();
        assert!(dif < 1e-7, "difiere {dif:e} del paso de hoy");
    }

    #[test]
    fn cholesky_no_certifica_rango_deficiente() {
        // En el estado PLANO J degenera (bifurcación): ni el paso ni el rango se certifican.
        let cp = miura_de_libro(14, 14);
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold = pliegues(&cp);
        let plano = vec![0.0; cp.creases.len()];
        let g = constraints(&cp, &interior, &plano);
        let ruta = FastRoute::new(&cp, &interior, &fold);
        assert!(ruta.step(&plano, &g).is_none(), "en el plano no hay certificado");
        assert_eq!(ruta.dof(&plano), None);
        // En cambio, un papel rígido en la semilla: rango completo certificado, 0 GDL.
        let rigido = miura_rigido(14, 14);
        let interior: Vec<VertexId> = rigido.interior_vertices().collect();
        let fold = pliegues(&rigido);
        let ruta = FastRoute::new(&rigido, &interior, &fold);
        assert_eq!(ruta.dof(&semilla(&rigido)), Some(0));
    }

    /// Columnas dispersas de una matriz densa de ejemplo, bien condicionada.
    fn columnas_de(m: usize, n: usize) -> (Vec<Columna>, DMatrix<f64>) {
        let a = DMatrix::from_fn(m, n, |r, c| {
            let x = ((r * 31 + c * 17) % 97) as f64 / 97.0 - 0.5;
            if r == c {
                x + 3.0
            } else if (r + 2 * c) % 3 == 0 {
                x
            } else {
                0.0
            }
        });
        let cols = (0..n)
            .map(|c| (0..m).filter(|&r| a[(r, c)] != 0.0).map(|r| (r, a[(r, c)])).collect())
            .collect();
        (cols, a)
    }

    #[test]
    fn el_paso_alto_y_el_ancho_dan_la_pseudoinversa() {
        for (m, n) in [(40, 25), (9, 20)] {
            let (cols, a) = columnas_de(m, n);
            let g = DVector::from_fn(m, |r, _| (r as f64 * 0.37).sin());
            let esperado = -(a.clone().svd(true, true).pseudo_inverse(1e-12).unwrap() * &g);
            let rapido = if m >= n {
                paso_alto(&cols, g.as_slice())
            } else {
                paso_ancho(&cols, g.as_slice())
            }
            .unwrap_or_else(|| panic!("{m}x{n}: debía certificar"));
            let dif = (DVector::from_vec(rapido) - &esperado).norm() / esperado.norm();
            assert!(dif < 1e-9, "{m}x{n}: difiere {dif:e}");
        }
    }

    #[test]
    fn una_columna_repetida_no_certifica_ni_alta_ni_ancha() {
        let (mut cols, _) = columnas_de(30, 12);
        cols[7] = cols[3].clone();
        assert!(paso_alto(&cols, &[1.0; 30]).is_none());
        let (mut cols, _) = columnas_de(8, 20);
        // Dos filas iguales (columnas de Jᵀ): rango de fila deficiente.
        let f1: Vec<(usize, f64)> = traspuesta(8, &cols)[1].clone();
        for c in cols.iter_mut() {
            c.retain(|&(r, _)| r != 5);
        }
        for &(c, v) in &f1 {
            cols[c].push((5, v));
        }
        assert!(paso_ancho(&cols, &[1.0; 8]).is_none());
    }

    /// Lo que identifica un resultado del solver: el veredicto, los GDL y, si hay trayectoria,
    /// los bits de cada posición.
    fn huella(r: &Result<FoldTrajectory, RigidFoldError>) -> String {
        match r {
            Ok(t) => format!(
                "Ok dof={} {:?}",
                t.dof,
                t.frames.iter().map(|f| &f.positions).collect::<Vec<_>>()
            ),
            Err(e) => format!("Err {e}"),
        }
    }

    #[test]
    fn por_debajo_de_300_no_se_usa_la_ruta_rapida() {
        let cp = miura_de_libro(4, 4);
        assert!(pliegues(&cp).len() < FAST_MIN_FOLDS);
        reinicia_usos();
        let hoy = bar_hinge_solve_route(&cp, &BarHingeConfig::default(), SolverRoute::Dense);
        let auto = bar_hinge_solve_route(&cp, &BarHingeConfig::default(), SolverRoute::Auto);
        assert_eq!(usos(), 0, "ni el paso ni el rango pasan por la ruta rápida");
        assert_eq!(huella(&hoy), huella(&auto), "bit a bit el solver de hoy");
        assert!(auto.is_ok());
        // El umbral es de la configuración (los bancos lo bajan para medir la ruta en patrones
        // pequeños): con 0, hasta el 4×4 pasa por la ruta rápida.
        reinicia_usos();
        let baja = BarHingeConfig { fast_min_folds: 0, ..BarHingeConfig::default() };
        let _ = bar_hinge_solve_route(&cp, &baja, SolverRoute::Auto);
        assert!(usos() > 0, "con fast_min_folds = 0 entra aunque sea pequeño");
        reinicia_usos();
        // Con 300 o más, sí.
        let grande = miura_rigido(14, 14);
        assert!(pliegues(&grande).len() >= FAST_MIN_FOLDS);
        let _ = bar_hinge_solve_route(&grande, &BarHingeConfig::default(), SolverRoute::Auto);
        assert!(usos() > 0, "con 300 pliegues o más entra la ruta rápida");
    }

    fn semilla_y_rango(cp: &CreasePattern, ruta: SolverRoute) -> SeedRank {
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold = pliegues(cp);
        project_seed_and_rank(
            cp,
            &interior,
            &fold,
            &BarHingeConfig::default(),
            ruta,
            &Go::always(),
            semilla(cp),
        )
        .expect("el rango se mide")
    }

    #[test]
    fn mismo_veredicto_y_gdl_en_un_patron_propio_de_mas_de_300_pliegues() {
        // Rígido (0 GDL): el veredicto del solver completo es idéntico por las dos rutas.
        let rigido = miura_rigido(14, 14);
        let hoy = bar_hinge_solve_route(&rigido, &BarHingeConfig::default(), SolverRoute::Dense);
        let auto = bar_hinge_solve_route(&rigido, &BarHingeConfig::default(), SolverRoute::Auto);
        assert!(matches!(auto, Err(RigidFoldError::NotSingleDof { detected: 0 })), "{auto:?}");
        assert_eq!(huella(&hoy), huella(&auto));

        // Un mecanismo de 1 GDL (Miura de libro 14×14, 364 pliegues): mismos GDL y mismo núcleo.
        let libro = miura_de_libro(14, 14);
        assert!(pliegues(&libro).len() >= FAST_MIN_FOLDS);
        let (a, b) = (
            semilla_y_rango(&libro, SolverRoute::Dense),
            semilla_y_rango(&libro, SolverRoute::Auto),
        );
        assert_eq!(a.dof, b.dof);
        assert_eq!(b.dof, 1, "un Miura es un mecanismo de 1 GDL");
        let (ka, kb) = (DVector::from_vec(a.kernel.unwrap()), DVector::from_vec(b.kernel.unwrap()));
        // El núcleo es un vector unitario con signo libre.
        let dif = ((&ka - &kb).norm()).min((&ka + &kb).norm());
        assert!(dif < 1e-6, "el núcleo difiere {dif:e}");
    }

    #[test]
    fn demasiado_grande_sin_certificar_devuelve_error_propio() {
        // Miura de libro 14×14: 364 pliegues y UN mecanismo, o sea que J pierde rango y la
        // ruta rápida no certifica. Con el tope de álgebra densa en 300 se niega a entrar en ella.
        let cp = miura_de_libro(14, 14);
        let n = pliegues(&cp).len();
        let config = BarHingeConfig { max_dense_folds: 300, ..BarHingeConfig::default() };
        reinicia_densos();
        let r = bar_hinge_solve(&cp, &config);
        assert!(
            matches!(r, Err(RigidFoldError::TooLargeToCheck { folds, limit }) if folds == n && limit == 300),
            "{:?}",
            r.as_ref().map(|t| t.dof)
        );
        assert_eq!(densos(), 0, "ni una matriz densa se formó antes de negarse");
        // El mensaje no dice «0 GDL» ni «rígido»: dice que no se pudo comprobar.
        let texto = r.unwrap_err().to_string();
        assert!(texto.contains("demasiado grande"), "{texto}");
        assert!(!texto.contains("0 GDL") && !texto.contains("rígido"), "{texto}");
        // Con el tope por defecto (1500) ese mismo patrón se resuelve como antes.
        let normal = semilla_y_rango(&cp, SolverRoute::Auto);
        assert_eq!(normal.dof, 1);
    }

    #[test]
    fn el_informe_de_un_patron_demasiado_grande_no_afirma_ni_cero_gdl_ni_bloqueos() {
        use crate::validate::{validate_crease_pattern, StageStatus, ValidationConfig};
        let cp = miura_de_libro(14, 14);
        let mut config = ValidationConfig::default();
        config.bar_hinge.max_dense_folds = 300;
        let informe = validate_crease_pattern(&cp, &config);
        assert_eq!(informe.rigid_foldability, StageStatus::Failed);
        assert!(informe.rigid_too_large, "el informe dice que no se pudo comprobar");
        assert_eq!(informe.rigid_dof, None, "no afirma ningún conteo de GDL");
        assert!(informe.rigid_blockers.is_empty(), "no señala bloqueos que no ha medido");
        assert!(!informe.is_valid);
        // Un rígido de verdad (0 GDL medido) NO es «demasiado grande».
        let rigido = validate_crease_pattern(&miura_rigido(14, 14), &ValidationConfig::default());
        assert!(!rigido.rigid_too_large);
        assert_eq!(rigido.rigid_dof, Some(0));
    }
}
