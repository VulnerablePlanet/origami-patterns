//! Energía del potencial incremental `Φ(x) = Σ términos`, un término por
//! elemento (barra, bisagra, nodo). Cada término da su energía, su gradiente y
//! su Hessiano ya PROYECTADO a semidefinido positivo (lo que hace de Newton un
//! método de descenso). Ver el diseño `solver-newton-cuasiestatico`.

use super::assembly::{HessianAssembler, PatternBuilder};
use nalgebra::{Matrix3, Point3, Vector3};

/// Contexto común de los términos: lo que cambia entre muestras pero no es
/// estado de nodos.
#[derive(Debug, Clone, Copy)]
pub struct TermCtx<'a> {
    /// Mando de plegado en `[0, 1]`: escala el objetivo de las bisagras.
    pub progress: f64,
    /// Ángulo desenvuelto de cada bisagra en la iteración aceptada previa (por
    /// índice de bisagra), para que el residuo no salte `2π` cerca de ±π.
    pub theta_prev: &'a [f64],
}

/// Un término de la energía. Todos los métodos de acumulación SUMAN.
pub trait EnergyTerm {
    /// Declara los bloques 3×3 que tocará el Hessiano.
    fn pattern(&self, p: &mut PatternBuilder);
    fn energy(&self, x: &[Point3<f64>], ctx: &TermCtx) -> f64;
    fn add_gradient(&self, x: &[Point3<f64>], ctx: &TermCtx, g: &mut [Vector3<f64>]);
    fn add_hessian(&self, x: &[Point3<f64>], ctx: &TermCtx, h: &mut HessianAssembler);
    /// Residuo(s) del elemento (para diagnóstico y la parada); por defecto ninguno.
    fn residuals(&self, _x: &[Point3<f64>], _ctx: &TermCtx, _out: &mut Vec<f64>) {}
}

/// Barra elástica `½ k (L − L0)²`.
#[derive(Debug, Clone, Copy)]
pub struct BarTerm {
    pub i: usize,
    pub j: usize,
    pub rest_length: f64,
    pub k: f64,
}

impl EnergyTerm for BarTerm {
    fn pattern(&self, p: &mut PatternBuilder) {
        p.add_block(self.i, self.i);
        p.add_block(self.j, self.j);
        p.add_block(self.i, self.j);
    }
    fn energy(&self, x: &[Point3<f64>], _ctx: &TermCtx) -> f64 {
        let dl = (x[self.j] - x[self.i]).norm() - self.rest_length;
        0.5 * self.k * dl * dl
    }
    fn add_gradient(&self, x: &[Point3<f64>], _ctx: &TermCtx, g: &mut [Vector3<f64>]) {
        let e = x[self.j] - x[self.i];
        let len = e.norm();
        if len == 0.0 {
            return; // sin dirección: gradiente nulo, nunca NaN
        }
        let f = e * (self.k * (len - self.rest_length) / len);
        g[self.j] += f;
        g[self.i] -= f;
    }
    /// `k [d dᵀ + max(0, 1 − L0/L)(I − d dᵀ)]`: el término transversal es
    /// `(L − L0)/L` y se vuelve negativo con la barra comprimida; recortarlo a 0
    /// da la PSD más cercana (los dos sumandos son PSD, y `d dᵀ` ya lo es).
    fn add_hessian(&self, x: &[Point3<f64>], _ctx: &TermCtx, h: &mut HessianAssembler) {
        let e = x[self.j] - x[self.i];
        let len = e.norm();
        if len == 0.0 {
            return;
        }
        let d = e / len;
        let dd = d * d.transpose();
        let trans = (1.0 - self.rest_length / len).max(0.0);
        let kb: Matrix3<f64> = (dd + (Matrix3::identity() - dd) * trans) * self.k;
        h.add_block(self.i, self.i, &kb);
        h.add_block(self.j, self.j, &kb);
        h.add_block(self.i, self.j, &(-kb));
    }
    fn residuals(&self, x: &[Point3<f64>], _ctx: &TermCtx, out: &mut Vec<f64>) {
        out.push((x[self.j] - x[self.i]).norm() - self.rest_length);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nalgebra::DMatrix;

    /// Generador congruencial determinista (semilla fija).
    pub(super) struct Lcg(pub u64);
    impl Lcg {
        pub fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0
        }
    }

    pub(super) fn ctx() -> TermCtx<'static> {
        TermCtx { progress: 0.5, theta_prev: &[] }
    }

    pub(super) fn grad_de(t: &dyn EnergyTerm, x: &[Point3<f64>], c: &TermCtx) -> Vec<Vector3<f64>> {
        let mut g = vec![Vector3::zeros(); x.len()];
        t.add_gradient(x, c, &mut g);
        g
    }

    pub(super) fn hess_de(t: &dyn EnergyTerm, x: &[Point3<f64>], c: &TermCtx) -> DMatrix<f64> {
        let mut h = HessianAssembler::dense(x.len());
        t.add_hessian(x, c, &mut h);
        h.into_dense()
    }

    type Grad = Vec<Vector3<f64>>;

    /// Diferencias centrales de `f` en cada coordenada, paso `1e-6·escala`.
    pub(super) fn fd_grad(
        f: &dyn Fn(&[Point3<f64>]) -> f64,
        x: &[Point3<f64>],
        escala: f64,
    ) -> Vec<f64> {
        let paso = 1e-6 * escala;
        let mut out = vec![];
        for n in 0..x.len() {
            for c in 0..3 {
                let mut a = x.to_vec();
                let mut b = x.to_vec();
                a[n][c] += paso;
                b[n][c] -= paso;
                out.push((f(&a) - f(&b)) / (2.0 * paso));
            }
        }
        out
    }

    /// Hessiano por diferencias centrales DEL GRADIENTE analítico.
    pub(super) fn fd_hess(
        g: &dyn Fn(&[Point3<f64>]) -> Grad,
        x: &[Point3<f64>],
        escala: f64,
    ) -> DMatrix<f64> {
        let paso = 1e-6 * escala;
        let n3 = 3 * x.len();
        let mut h = DMatrix::zeros(n3, n3);
        for n in 0..x.len() {
            for c in 0..3 {
                let mut a = x.to_vec();
                let mut b = x.to_vec();
                a[n][c] += paso;
                b[n][c] -= paso;
                let (ga, gb) = (g(&a), g(&b));
                for m in 0..x.len() {
                    for d in 0..3 {
                        h[(3 * m + d, 3 * n + c)] = (ga[m][d] - gb[m][d]) / (2.0 * paso);
                    }
                }
            }
        }
        h
    }

    pub(super) fn rel(a: &[f64], b: &[f64]) -> f64 {
        let num: f64 = a.iter().zip(b).map(|(p, q)| (p - q).powi(2)).sum::<f64>().sqrt();
        let den: f64 = b.iter().map(|q| q * q).sum::<f64>().sqrt();
        num / den.max(1.0)
    }

    fn dos_nodos(rng: &mut Lcg, largo: f64) -> Vec<Point3<f64>> {
        let p = |r: &mut Lcg| Point3::new(r.next(), r.next(), r.next());
        let a = p(rng);
        let d = Vector3::new(rng.next(), rng.next(), rng.next()).normalize() * largo;
        vec![a, a + d]
    }

    #[test]
    fn barra_estirada_gradiente_y_hessiano_coinciden_con_diferencias_finitas() {
        let mut rng = Lcg(11);
        let t = BarTerm { i: 0, j: 1, rest_length: 1.0, k: 100.0 };
        // Estirada (1.3 > L0): ahí el Hessiano EXACTO ya es PSD y no se proyecta.
        for _ in 0..5 {
            let x = dos_nodos(&mut rng, 1.3);
            let c = ctx();
            let e = |y: &[Point3<f64>]| t.energy(y, &c);
            assert!((e(&x) - 0.5 * 100.0 * 0.3f64.powi(2)).abs() < 1e-9);
            let g: Vec<f64> = grad_de(&t, &x, &c).iter().flat_map(|v| [v.x, v.y, v.z]).collect();
            assert!(rel(&g, &fd_grad(&e, &x, 1.0)) < 1e-6);
            let h = hess_de(&t, &x, &c);
            let hfd = fd_hess(&|y| grad_de(&t, y, &c), &x, 1.0);
            assert!((&h - &hfd).norm() / h.norm() < 1e-6, "{}", (&h - &hfd).norm() / h.norm());
        }
    }

    #[test]
    fn barra_comprimida_proyecta_la_curvatura_negativa_y_sigue_psd() {
        let mut rng = Lcg(5);
        let t = BarTerm { i: 0, j: 1, rest_length: 1.0, k: 100.0 };
        let x = dos_nodos(&mut rng, 0.6); // comprimida: (1 − L0/L) < 0
        let c = ctx();
        let h = hess_de(&t, &x, &c);
        let min = h.clone().symmetric_eigen().eigenvalues.min();
        assert!(min >= -1e-9 * h.norm(), "autovalor mínimo {min}");
        // Con el término transversal recortado a 0, queda k·d·dᵀ en los bloques:
        // la curvatura a lo largo de la barra se conserva (rango 1).
        let d = (x[1] - x[0]).normalize();
        let k_dd = d * d.transpose() * 100.0;
        let blk = h.fixed_view::<3, 3>(0, 0).into_owned();
        assert!((blk - k_dd).norm() < 1e-9, "bloque diagonal = k d dᵀ");
    }

    #[test]
    fn barra_en_reposo_tiene_gradiente_cero_y_residuo_nulo() {
        let t = BarTerm { i: 0, j: 1, rest_length: 2.0, k: 7.0 };
        let x = vec![Point3::new(0.0, 0.0, 0.0), Point3::new(0.0, 2.0, 0.0)];
        let c = ctx();
        assert!(t.energy(&x, &c).abs() < 1e-15);
        assert!(grad_de(&t, &x, &c).iter().all(|g| g.norm() < 1e-15));
        let mut r = vec![];
        t.residuals(&x, &c, &mut r);
        assert_eq!(r.len(), 1);
        assert!(r[0].abs() < 1e-15);
    }
}
