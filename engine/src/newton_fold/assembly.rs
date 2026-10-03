//! Ensamblado del Hessiano global por BLOQUES 3×3 (un bloque por par de nodos
//! que comparten un elemento). Los términos de energía (`energy.rs`) no saben
//! si escriben en una matriz densa o en el CSC disperso del solver: solo llaman
//! a [`HessianAssembler::add_block`].

use faer::sparse::SymbolicSparseColMat;
use nalgebra::{DMatrix, Matrix3, Vector3};
use std::collections::{BTreeSet, HashMap};

/// Recoge qué bloques `(a, b)` con `a >= b` son no nulos. Es la fase SIMBÓLICA:
/// el patrón de un recorrido es fijo (la malla no cambia), así que se construye
/// UNA vez y los valores se rellenan en cada iteración de Newton.
#[derive(Debug, Clone, Default)]
pub struct PatternBuilder {
    blocks: BTreeSet<(usize, usize)>,
}

impl PatternBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Declara el bloque entre los nodos `a` y `b` (en cualquier orden): se
    /// guarda el del triángulo inferior, `(max, min)`.
    pub fn add_block(&mut self, a: usize, b: usize) {
        self.blocks.insert((a.max(b), a.min(b)));
    }

    /// Fija el patrón CSC (triángulo inferior) de `n_nodes` nodos. La diagonal
    /// siempre está: cada nodo la tiene por la inercia, y la condición de
    /// Dirichlet necesita su casilla.
    pub fn build(self, n_nodes: usize) -> AssemblyMap {
        let mut blocks = self.blocks;
        for n in 0..n_nodes {
            blocks.insert((n, n));
        }
        let n_dofs = 3 * n_nodes;
        let mut col_ptr = Vec::with_capacity(n_dofs + 1);
        let mut row_idx = Vec::new();
        let mut slots: HashMap<(usize, usize), [usize; 9]> = HashMap::new();
        let mut diag = vec![0; n_dofs];
        col_ptr.push(0);
        // `BTreeSet` ordena por (fila, col); hace falta por COLUMNA de bloque y
        // dentro de ella por fila ascendente (filas ordenadas en el CSC).
        let mut por_col: Vec<Vec<usize>> = vec![vec![]; n_nodes];
        for &(a, b) in &blocks {
            por_col[b].push(a);
        }
        for (b, filas) in por_col.iter().enumerate() {
            for c in 0..3 {
                for &a in filas {
                    // En el bloque diagonal solo el triángulo inferior (r >= c).
                    let r0 = if a == b { c } else { 0 };
                    for r in r0..3 {
                        let slot = row_idx.len();
                        row_idx.push(3 * a + r);
                        slots.entry((a, b)).or_insert([NONE; 9])[r * 3 + c] = slot;
                        if a == b && r == c {
                            diag[3 * b + c] = slot;
                        }
                    }
                }
                col_ptr.push(row_idx.len());
            }
        }
        AssemblyMap { n_dofs, col_ptr, row_idx, blocks: slots, diag }
    }
}

/// Dónde cae cada entrada de cada bloque en el vector de valores del CSC: el
/// «mapa tripleta → casilla». Se construye una vez y el rellenado de las
/// iteraciones no reserva memoria.
#[derive(Debug, Clone, Default)]
pub struct AssemblyMap {
    n_dofs: usize,
    col_ptr: Vec<usize>,
    row_idx: Vec<usize>,
    /// `(bloque_fila, bloque_col)` con fila >= col → casilla de cada una de sus
    /// 9 entradas `[r*3 + c]`; `NONE` donde cae en el triángulo superior de un
    /// bloque diagonal (no se guarda).
    blocks: HashMap<(usize, usize), [usize; 9]>,
    /// Casilla de la diagonal de cada grado de libertad.
    diag: Vec<usize>,
}

pub(crate) const NONE: usize = usize::MAX;

impl AssemblyMap {
    pub fn n_dofs(&self) -> usize {
        self.n_dofs
    }

    /// ¿Está el bloque entre los nodos `a` y `b` (en cualquier orden) en el patrón?
    pub fn has_block(&self, a: usize, b: usize) -> bool {
        self.blocks.contains_key(&(a.max(b), a.min(b)))
    }

    /// Número de entradas guardadas (triángulo inferior).
    pub fn nnz(&self) -> usize {
        self.row_idx.len()
    }

    /// Patrón simbólico para faer (`SymbolicLlt::try_new(.., Side::Lower)`).
    pub fn symbolic(&self) -> SymbolicSparseColMat<usize> {
        SymbolicSparseColMat::new_checked(
            self.n_dofs,
            self.n_dofs,
            self.col_ptr.clone(),
            None,
            self.row_idx.clone(),
        )
    }

    /// Suma `extra[d]` a la diagonal del grado de libertad `d` (amortiguación de
    /// Levenberg–Marquardt: `H + μ·diag(M/h²)`).
    pub fn add_diagonal(&self, values: &mut [f64], extra: &[f64]) {
        for (&slot, e) in self.diag.iter().zip(extra) {
            values[slot] += e;
        }
    }

    /// Condición de Dirichlet para los nodos fijos: filas y columnas de sus
    /// grados de libertad a cero con 1 en la diagonal, y su gradiente a 0 (el
    /// paso de Newton los deja quietos y el sistema sigue siendo SPD).
    pub fn apply_dirichlet(&self, values: &mut [f64], grad: &mut [Vector3<f64>], pinned: &[bool]) {
        for (n, g) in grad.iter_mut().enumerate() {
            if pinned[n] {
                *g = Vector3::zeros();
            }
        }
        for col in 0..self.n_dofs {
            let col_fija = pinned[col / 3];
            let rango = self.col_ptr[col]..self.col_ptr[col + 1];
            for (&row, v) in self.row_idx[rango.clone()].iter().zip(&mut values[rango]) {
                if col_fija || pinned[row / 3] {
                    *v = 0.0;
                }
            }
        }
        for (d, &slot) in self.diag.iter().enumerate() {
            if pinned[d / 3] {
                values[slot] = 1.0;
            }
        }
    }
}

/// Destino de los bloques 3×3 de un Hessiano simétrico.
///
/// Convención de [`add_block`](Self::add_block): cada par de nodos DISTINTOS se
/// emite UNA sola vez; el destino completa la simetría (`(b, a) = mᵀ`).
#[derive(Debug)]
pub struct HessianAssembler<'a> {
    sink: Sink<'a>,
}

#[derive(Debug)]
enum Sink<'a> {
    /// Matriz densa completa `3n × 3n` (referencia de los tests).
    Dense(DMatrix<f64>),
    /// Valores del CSC triangular inferior, vía el mapa.
    Sparse { map: &'a AssemblyMap, values: &'a mut [f64] },
}

impl<'a> HessianAssembler<'a> {
    /// Ensamblador denso de `n_nodes` nodos, a cero.
    pub fn dense(n_nodes: usize) -> Self {
        Self { sink: Sink::Dense(DMatrix::zeros(3 * n_nodes, 3 * n_nodes)) }
    }

    /// Ensamblador disperso: SUMA sobre `values` (el llamador lo pone a cero).
    pub fn sparse(map: &'a AssemblyMap, values: &'a mut [f64]) -> Self {
        Self { sink: Sink::Sparse { map, values } }
    }

    /// Suma el bloque `m` (filas del nodo `a`, columnas del nodo `b`).
    pub fn add_block(&mut self, a: usize, b: usize, m: &Matrix3<f64>) {
        match &mut self.sink {
            Sink::Dense(d) => {
                let mut v = d.fixed_view_mut::<3, 3>(3 * a, 3 * b);
                v += m;
                if a != b {
                    let mut t = d.fixed_view_mut::<3, 3>(3 * b, 3 * a);
                    t += m.transpose();
                }
            }
            Sink::Sparse { map, values } => {
                // Solo el triángulo inferior: se emite el bloque con fila >= col.
                let (a, b, m) = if a >= b { (a, b, *m) } else { (b, a, m.transpose()) };
                let slots = map.blocks.get(&(a, b)).expect("bloque fuera del patrón simbólico");
                for r in 0..3 {
                    for c in 0..3 {
                        let slot = slots[r * 3 + c];
                        if slot != NONE {
                            values[slot] += m[(r, c)];
                        }
                    }
                }
            }
        }
    }

    /// La matriz densa ensamblada (solo para el ensamblador denso).
    pub fn into_dense(self) -> DMatrix<f64> {
        match self.sink {
            Sink::Dense(d) => d,
            Sink::Sparse { .. } => panic!("into_dense sobre un ensamblador disperso"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cp::CreasePattern;
    use crate::newton_fold::energy::{BarTerm, EnergyTerm, HingeTerm, InertiaTerm, TermCtx};
    use crate::physics::{
        dihedral_angle, hinges_from_pattern, Hinge, HingeKind, Material, PhysicsParams,
        PhysicsState,
    };
    use faer::linalg::solvers::Solve;
    use faer::sparse::linalg::solvers::{Llt, SymbolicLlt};
    use faer::sparse::SparseColMat;
    use faer::Side;
    use nalgebra::Point3;

    /// Mallas de prueba: posiciones perturbadas (determinista), términos y
    /// `theta_prev` coherente con ellas.
    struct Malla {
        x: Vec<Point3<f64>>,
        terms: Vec<Box<dyn EnergyTerm>>,
        theta_prev: Vec<f64>,
    }

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0
        }
    }

    fn malla_de(
        rest: Vec<Point3<f64>>,
        bars: &[(usize, usize)],
        hinges: &[Hinge],
        seed: u64,
    ) -> Malla {
        let mut rng = Lcg(seed);
        let x: Vec<Point3<f64>> = rest
            .iter()
            .map(|p| p + Vector3::new(rng.next() * 0.03, rng.next() * 0.03, rng.next() * 0.15))
            .collect();
        let mat = Material::default();
        let mut terms: Vec<Box<dyn EnergyTerm>> = vec![];
        for &(i, j) in bars {
            terms.push(Box::new(BarTerm {
                i,
                j,
                rest_length: (rest[j] - rest[i]).norm(),
                k: mat.k_stretch,
            }));
        }
        let mut theta_prev = vec![];
        for (idx, h) in hinges.iter().enumerate() {
            terms.push(Box::new(HingeTerm::new(idx, h, &mat)));
            theta_prev.push(dihedral_angle(&x, h.i, h.j, h.flap_a, h.flap_b));
        }
        for (n, p) in x.iter().enumerate() {
            terms.push(Box::new(InertiaTerm {
                node: n,
                mass: 0.5 + 0.1 * (n % 3) as f64,
                h: 0.1,
                x_tilde: *p + Vector3::new(0.01, 0.0, -0.01),
            }));
        }
        Malla { x, terms, theta_prev }
    }

    fn dos_triangulos() -> Malla {
        let rest = vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.0, 0.0, 0.0),
            Point3::new(0.4, 0.8, 0.0),
            Point3::new(0.6, -0.8, 0.0),
        ];
        let hinge = Hinge {
            i: 0,
            j: 1,
            flap_a: 2,
            flap_b: 3,
            rest_angle: 1.0,
            target_angle: 1.0,
            kind: HingeKind::Fold,
        };
        malla_de(rest, &[(0, 1), (0, 2), (1, 2), (0, 3), (1, 3)], &[hinge], 5)
    }

    fn miura_3x3() -> Malla {
        let cp = CreasePattern::from_json_str(include_str!("../../tests/fixtures/miura_3x3.json"))
            .unwrap();
        let st = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
        let mut hinges = hinges_from_pattern(&cp).unwrap();
        for h in hinges.iter_mut() {
            if h.kind == HingeKind::Fold {
                h.rest_angle = h.target_angle;
            }
        }
        let bars: Vec<(usize, usize)> = st.bars.iter().map(|b| (b.i, b.j)).collect();
        malla_de(st.positions.clone(), &bars, &hinges, 8)
    }

    fn patron(m: &Malla) -> AssemblyMap {
        let mut pb = PatternBuilder::new();
        for t in &m.terms {
            t.pattern(&mut pb);
        }
        pb.build(m.x.len())
    }

    fn ctx(m: &Malla) -> TermCtx<'_> {
        TermCtx { progress: 0.8, theta_prev: &m.theta_prev }
    }

    fn denso(m: &Malla, x: &[Point3<f64>]) -> DMatrix<f64> {
        let c = ctx(m);
        let mut a = HessianAssembler::dense(x.len());
        for t in &m.terms {
            t.add_hessian(x, &c, &mut a);
        }
        a.into_dense()
    }

    fn rellenar(m: &Malla, map: &AssemblyMap, x: &[Point3<f64>], values: &mut [f64]) {
        values.fill(0.0);
        let c = ctx(m);
        let mut a = HessianAssembler::sparse(map, values);
        for t in &m.terms {
            t.add_hessian(x, &c, &mut a);
        }
    }

    /// Triángulo inferior disperso a matriz densa SIMÉTRICA completa.
    fn simetrica(map: &AssemblyMap, values: &[f64]) -> DMatrix<f64> {
        let s = SparseColMat::new(map.symbolic(), values.to_vec());
        let low = s.to_dense();
        let n = map.n_dofs();
        DMatrix::from_fn(n, n, |r, c| if r >= c { low[(r, c)] } else { low[(c, r)] })
    }

    fn comparar(m: &Malla) {
        let map = patron(m);
        assert_eq!(map.n_dofs(), 3 * m.x.len());
        let mut v = vec![0.0; map.nnz()];
        rellenar(m, &map, &m.x, &mut v);
        let (s, d) = (simetrica(&map, &v), denso(m, &m.x));
        assert!(d.norm() > 1.0, "la referencia no puede ser trivial");
        let err = (&s - &d).norm() / d.norm();
        assert!(err < 1e-13, "disperso vs denso: {err}");
    }

    #[test]
    fn el_ensamblado_disperso_iguala_al_denso_en_dos_triangulos() {
        let m = dos_triangulos();
        comparar(&m);
        // Patrón completo: 4 diagonales (6 entradas) + 6 bloques fuera (9).
        assert_eq!(patron(&m).nnz(), 4 * 6 + 6 * 9);
    }

    #[test]
    fn el_ensamblado_disperso_iguala_al_denso_en_el_miura_3x3() {
        comparar(&miura_3x3());
    }

    #[test]
    fn dirichlet_deja_filas_y_columnas_fijas_como_la_identidad() {
        for m in [dos_triangulos(), miura_3x3()] {
            let map = patron(&m);
            let mut v = vec![0.0; map.nnz()];
            rellenar(&m, &map, &m.x, &mut v);
            let n = m.x.len();
            let pinned: Vec<bool> = (0..n).map(|i| i == 0 || i == n - 1).collect();
            let mut g: Vec<Vector3<f64>> =
                (0..n).map(|i| Vector3::new(1.0, 2.0, 3.0) * (i as f64 + 1.0)).collect();
            let g0 = g.clone();
            map.apply_dirichlet(&mut v, &mut g, &pinned);
            // Referencia densa, construida a mano.
            let mut d = denso(&m, &m.x);
            for (a, &p) in pinned.iter().enumerate() {
                if !p {
                    continue;
                }
                for c in 0..3 {
                    d.row_mut(3 * a + c).fill(0.0);
                    d.column_mut(3 * a + c).fill(0.0);
                    d[(3 * a + c, 3 * a + c)] = 1.0;
                }
            }
            let err = (&simetrica(&map, &v) - &d).norm() / d.norm();
            assert!(err < 1e-13, "Dirichlet: {err}");
            for (a, &p) in pinned.iter().enumerate() {
                assert_eq!(
                    g[a],
                    if p { Vector3::zeros() } else { g0[a] },
                    "gradiente del nodo {a}"
                );
            }
        }
    }

    #[test]
    fn el_simbolico_reutilizado_resuelve_igual_que_el_denso_en_dos_estados() {
        let m = miura_3x3();
        let map = patron(&m);
        let sym = SymbolicLlt::try_new(map.symbolic().as_ref(), Side::Lower).expect("simbólico");
        let n = m.x.len();
        let pinned: Vec<bool> = (0..n).map(|i| i == 0).collect();
        let mut v = vec![0.0; map.nnz()];
        let mut previo = None;
        for (semilla, escala) in [(1u64, 1.0), (2, 1.7)] {
            // Segundo estado: otras posiciones con el MISMO símbolo.
            let mut rng = Lcg(semilla);
            let x: Vec<Point3<f64>> =
                m.x.iter()
                    .map(|p| p + Vector3::new(rng.next(), rng.next(), rng.next()) * 0.02 * escala)
                    .collect();
            rellenar(&m, &map, &x, &mut v);
            let mut g: Vec<Vector3<f64>> =
                (0..n).map(|i| Vector3::new(0.3, -0.2, 0.1) * (i as f64 + 1.0)).collect();
            map.apply_dirichlet(&mut v, &mut g, &pinned);
            let mat = SparseColMat::new(map.symbolic(), v.clone());
            let llt = Llt::try_new_with_symbolic(sym.clone(), mat.as_ref(), Side::Lower)
                .expect("la matriz es SPD: la inercia y Dirichlet la sostienen");
            let b = faer::Mat::from_fn(3 * n, 1, |r, _| g[r / 3][r % 3]);
            let sol = llt.solve(&b);
            // Referencia: Cholesky denso de nalgebra sobre la misma matriz.
            let d = simetrica(&map, &v);
            let rhs = nalgebra::DVector::from_fn(3 * n, |r, _| b[(r, 0)]);
            let r = d.clone().cholesky().expect("SPD").solve(&rhs);
            let err = (0..3 * n).map(|k| (sol[(k, 0)] - r[k]).powi(2)).sum::<f64>().sqrt()
                / r.norm().max(1e-300);
            assert!(err < 1e-9, "símbolo reutilizado: {err}");
            if let Some(p) = previo {
                assert!(p != r.norm(), "los dos estados deben dar sistemas distintos");
            }
            previo = Some(r.norm());
        }
    }

    #[test]
    fn rellenar_no_reasigna_ni_cambia_el_patron() {
        let m = dos_triangulos();
        let map = patron(&m);
        let mut v = vec![0.0; map.nnz()];
        let (ptr, cap) = (v.as_ptr(), v.capacity());
        rellenar(&m, &map, &m.x, &mut v);
        let primero = v.clone();
        rellenar(&m, &map, &m.x, &mut v);
        assert_eq!((v.as_ptr(), v.capacity()), (ptr, cap), "sin realocar");
        assert_eq!(v, primero, "rellenar es idempotente (se pone a cero antes)");
    }
}
