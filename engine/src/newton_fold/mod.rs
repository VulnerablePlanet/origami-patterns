//! Solver de Newton implícito (Euler implícito + Hessiano exacto) para el
//! recorrido de plegado. Sustituye a la relajación XPBD en los casos que no
//! tienen camino rígido. Ver el diseño `solver-newton-cuasiestatico`.

pub mod assembly;
pub mod dihedral_hessian;
pub mod energy;
pub mod line_search;

#[cfg(test)]
mod tests {
    use faer::sparse::linalg::solvers::{Llt, SymbolicLlt};
    use faer::sparse::{SparseColMat, Triplet};
    use faer::Side;

    /// Cholesky DISPERSO de faer (`sparse-linalg`) sobre una SPD 3x3, con el
    /// análisis simbólico separado del numérico: así lo usará el solver (el
    /// patrón es fijo por recorrido, el símbolo se calcula UNA vez).
    #[test]
    fn cholesky_disperso_resuelve_un_sistema_3x3() {
        // A = [[4,1,0],[1,3,1],[0,1,2]] (triángulo inferior).
        let t = |r, c, v| Triplet::new(r, c, v);
        let a = SparseColMat::<usize, f64>::try_new_from_triplets(
            3,
            3,
            &[t(0, 0, 4.0), t(1, 0, 1.0), t(1, 1, 3.0), t(2, 1, 1.0), t(2, 2, 2.0)],
        )
        .expect("matriz CSC");
        let sym = SymbolicLlt::try_new(a.symbolic(), Side::Lower).expect("simbólico");
        let llt = Llt::try_new_with_symbolic(sym, a.as_ref(), Side::Lower).expect("llt");
        let b = faer::Mat::from_fn(3, 1, |r, _| [1.0, 2.0, 3.0][r]);
        use faer::linalg::solvers::Solve;
        let x = llt.solve(&b);
        // Comprobación A·x = b con la matriz densa, sin fiarse del solver.
        let dens = [[4.0, 1.0, 0.0], [1.0, 3.0, 1.0], [0.0, 1.0, 2.0]];
        for r in 0..3 {
            let ax: f64 = (0..3).map(|c| dens[r][c] * x[(c, 0)]).sum();
            assert!((ax - b[(r, 0)]).abs() < 1e-12, "fila {r}: {ax}");
        }
    }
}
