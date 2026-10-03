//! Energía del potencial incremental `Φ(x) = Σ términos`, un término por
//! elemento (barra, bisagra, nodo). Cada término da su energía, su gradiente y
//! su Hessiano ya PROYECTADO a semidefinido positivo (lo que hace de Newton un
//! método de descenso). Ver el diseño `solver-newton-cuasiestatico`.

use super::assembly::{HessianAssembler, PatternBuilder};
use super::dihedral_hessian::{project_psd, theta_grad_hess, Hess12};
use crate::physics::{dihedral_angle, directed_fold_target, Hinge, HingeKind, Material};
use nalgebra::{Matrix3, Point3, Vector3};
use std::f64::consts::PI;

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

/// Ángulo `a` llevado a `(−π, π]`.
pub(crate) fn wrap_pi(a: f64) -> f64 {
    let r = (a + PI).rem_euclid(2.0 * PI) - PI;
    // `rem_euclid` da [0, 2π): el extremo −π equivale a +π, que es el que se
    // conserva (mismo convenio que `atan2`).
    if r == -PI {
        PI
    } else {
        r
    }
}

/// Bisagra `½ k (θ_u − θ*)²`, con `θ_u` el diedro DESENVUELTO respecto de
/// `ctx.theta_prev[idx]` y `θ*` el objetivo de la bisagra (`Fold`: el mismo
/// empuje dirigido que el XPBD; `Bending`: su ángulo de reposo).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HingeTerm {
    /// Índice de la bisagra (para `ctx.theta_prev`).
    pub idx: usize,
    /// Nodos `[i, j, flap_a, flap_b]`, en el orden de `dihedral_angle`.
    pub nodes: [usize; 4],
    pub k: f64,
    pub rest_angle: f64,
    pub kind: HingeKind,
    /// Proyectar el Hessiano del elemento a PSD. `true` en el solver; los tests
    /// lo apagan para contrastar el Hessiano EXACTO con diferencias finitas.
    pub project: bool,
    /// Objetivo FIJADO de la bisagra (calendario de objetivos por pliegue).
    /// `None` = el de siempre (`directed_fold_target` / reposo); `Some(θ*)`
    /// sustituye a ambos y no depende del mando, que ya está dentro del
    /// calendario.
    pub target: Option<f64>,
}

impl HingeTerm {
    pub fn new(idx: usize, h: &Hinge, mat: &Material) -> Self {
        Self {
            idx,
            nodes: [h.i, h.j, h.flap_a, h.flap_b],
            k: h.stiffness(mat),
            rest_angle: h.rest_angle,
            kind: h.kind,
            project: true,
            target: None,
        }
    }

    /// Objetivo `θ*` de la bisagra a este mando.
    pub fn target(&self, progress: f64) -> f64 {
        if let Some(t) = self.target {
            return t;
        }
        match self.kind {
            HingeKind::Fold => directed_fold_target(self.rest_angle, progress),
            HingeKind::Bending => self.rest_angle,
        }
    }

    /// Residuo `θ_u − θ*` con `θ_u = θ_prev + wrap_π(θ − θ_prev)`: continuo al
    /// cruzar ±π, donde `atan2` salta `2π` y el residuo ingenuo lo heredaría.
    fn residual_of(&self, theta: f64, ctx: &TermCtx) -> f64 {
        let prev = ctx.theta_prev[self.idx];
        prev + wrap_pi(theta - prev) - self.target(ctx.progress)
    }

    fn theta(&self, x: &[Point3<f64>]) -> f64 {
        let [i, j, k, l] = self.nodes;
        dihedral_angle(x, i, j, k, l)
    }
}

impl EnergyTerm for HingeTerm {
    fn pattern(&self, p: &mut PatternBuilder) {
        for a in 0..4 {
            for b in 0..=a {
                p.add_block(self.nodes[a], self.nodes[b]);
            }
        }
    }
    fn energy(&self, x: &[Point3<f64>], ctx: &TermCtx) -> f64 {
        let r = self.residual_of(self.theta(x), ctx);
        0.5 * self.k * r * r
    }
    fn add_gradient(&self, x: &[Point3<f64>], ctx: &TermCtx, g: &mut [Vector3<f64>]) {
        let [i, j, k, l] = self.nodes;
        let (theta, grad, _) = theta_grad_hess(x, i, j, k, l);
        let r = self.residual_of(theta, ctx);
        for (n, gn) in self.nodes.iter().zip(grad) {
            g[*n] += gn * (self.k * r);
        }
    }
    /// `k [∇θ ∇θᵀ + r ∇²θ]`, proyectado a PSD por elemento (12×12): con `r`
    /// grande el segundo sumando lo vuelve indefinido.
    fn add_hessian(&self, x: &[Point3<f64>], ctx: &TermCtx, h: &mut HessianAssembler) {
        let [i, j, k, l] = self.nodes;
        let (theta, grad, hess) = theta_grad_hess(x, i, j, k, l);
        let r = self.residual_of(theta, ctx);
        let mut g12 = nalgebra::SVector::<f64, 12>::zeros();
        for (n, gn) in grad.iter().enumerate() {
            g12.fixed_rows_mut::<3>(3 * n).copy_from(gn);
        }
        let mut he: Hess12 = (g12 * g12.transpose() + hess * r) * self.k;
        if self.project {
            he = project_psd(&he);
        }
        // Cada par de nodos UNA vez; el ensamblador completa la simetría.
        for a in 0..4 {
            for b in 0..=a {
                let blk: Matrix3<f64> = he.fixed_view::<3, 3>(3 * a, 3 * b).into_owned();
                h.add_block(self.nodes[a], self.nodes[b], &blk);
            }
        }
    }
    fn residuals(&self, x: &[Point3<f64>], ctx: &TermCtx, out: &mut Vec<f64>) {
        out.push(self.residual_of(self.theta(x), ctx));
    }
}

/// Inercia del Euler implícito de un nodo: `m/(2h²) |x − x̃|²`.
#[derive(Debug, Clone, Copy)]
pub struct InertiaTerm {
    pub node: usize,
    pub mass: f64,
    pub h: f64,
    /// Predicción inercial `x̃ = xₙ + h·γ·vₙ`.
    pub x_tilde: Point3<f64>,
}

impl InertiaTerm {
    fn coef(&self) -> f64 {
        self.mass / (self.h * self.h)
    }
}

impl EnergyTerm for InertiaTerm {
    fn pattern(&self, p: &mut PatternBuilder) {
        p.add_block(self.node, self.node);
    }
    fn energy(&self, x: &[Point3<f64>], _ctx: &TermCtx) -> f64 {
        0.5 * self.coef() * (x[self.node] - self.x_tilde).norm_squared()
    }
    fn add_gradient(&self, x: &[Point3<f64>], _ctx: &TermCtx, g: &mut [Vector3<f64>]) {
        g[self.node] += (x[self.node] - self.x_tilde) * self.coef();
    }
    fn add_hessian(&self, _x: &[Point3<f64>], _ctx: &TermCtx, h: &mut HessianAssembler) {
        h.add_block(self.node, self.node, &(Matrix3::identity() * self.coef()));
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

    // ---- Bisagra ----

    /// Dos triángulos `[i, j, k, l]` con el flap `l` plegado `phi` (como los
    /// tests de `dihedral_hessian`), con ruido para romper simetrías.
    fn dos_triangulos(rng: &mut Lcg, phi: f64) -> Vec<Point3<f64>> {
        let (c, s) = (phi.cos(), phi.sin());
        let base = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.2, 0.0, 0.0),
            Point3::new(0.7, 0.9, 0.0),
            Point3::new(0.6, -0.9 * c, 0.9 * s),
        ];
        base.iter().map(|p| p + Vector3::new(rng.next(), rng.next(), rng.next()) * 0.05).collect()
    }

    fn bisagra(kind: HingeKind, rest: f64, project: bool) -> HingeTerm {
        HingeTerm {
            idx: 0,
            nodes: [0, 1, 2, 3],
            k: 3.0,
            rest_angle: rest,
            kind,
            project,
            target: None,
        }
    }

    /// Fold con reposo ±1 a mando 0.5: objetivo `±0.5π`. Casos: lejos del
    /// objetivo, a los dos lados de ±π (con `theta_prev` en la rama contraria,
    /// que obliga a desenvolver) y en valle negativo.
    #[test]
    fn bisagra_gradiente_y_hessiano_exacto_coinciden_con_diferencias_finitas() {
        let mut rng = Lcg(3);
        for (phi, rest) in [
            (0.3, 1.0),
            (2.5, 1.0),
            (-2.0, -1.0),
            (PI - 1e-3, 1.0),
            (-(PI - 1e-3), 1.0),
            (PI - 1e-6, 1.0),
        ] {
            let x = dos_triangulos(&mut rng, phi);
            let th = dihedral_angle(&x, 0, 1, 2, 3);
            // `theta_prev` a 2π de distancia en las ramas cercanas a ±π: el
            // desenvuelto debe quedar en la rama de `theta_prev`.
            let prev = if phi.abs() > 3.0 { th - th.signum() * 2.0 * PI } else { th };
            let tp = [prev];
            let c = TermCtx { progress: 0.5, theta_prev: &tp };
            let t = bisagra(HingeKind::Fold, rest, false);
            let e = |y: &[Point3<f64>]| t.energy(y, &c);
            assert!(e(&x).is_finite() && e(&x) > 0.0, "phi={phi}");
            let g: Vec<f64> = grad_de(&t, &x, &c).iter().flat_map(|v| [v.x, v.y, v.z]).collect();
            let err_g = rel(&g, &fd_grad(&e, &x, 1.2));
            assert!(err_g < 1e-6, "phi={phi}: gradiente {err_g}");
            let h = hess_de(&t, &x, &c);
            let hfd = fd_hess(&|y| grad_de(&t, y, &c), &x, 1.2);
            let err_h = (&h - &hfd).norm() / h.norm().max(1.0);
            assert!(err_h < 1e-6, "phi={phi}: Hessiano {err_h}");
        }
    }

    #[test]
    fn bisagra_proyectada_es_psd_y_es_project_psd_del_exacto() {
        let mut rng = Lcg(9);
        // Lejos del objetivo (r grande) el Hessiano exacto es indefinido.
        let x = dos_triangulos(&mut rng, 2.5);
        let tp = [dihedral_angle(&x, 0, 1, 2, 3)];
        let c = TermCtx { progress: 1.0, theta_prev: &tp };
        let exacto = hess_de(&bisagra(HingeKind::Fold, 1.0, false), &x, &c);
        assert!(exacto.clone().symmetric_eigen().eigenvalues.min() < -1e-6, "debe ser indefinido");
        let proy = hess_de(&bisagra(HingeKind::Fold, 1.0, true), &x, &c);
        let min = proy.clone().symmetric_eigen().eigenvalues.min();
        assert!(min >= -1e-9 * proy.norm(), "autovalor mínimo {min}");
        // Coincide con la proyección directa del 12×12 exacto.
        let mut e12 = Hess12::zeros();
        for r in 0..12 {
            for q in 0..12 {
                e12[(r, q)] = exacto[(r, q)];
            }
        }
        let esperado = project_psd(&e12);
        assert!((proy.fixed_view::<12, 12>(0, 0).into_owned() - esperado).norm() < 1e-9);
    }

    #[test]
    fn bisagra_residuo_continuo_al_cruzar_pi() {
        let t = bisagra(HingeKind::Fold, 1.0, false);
        // SIN ruido (el ruido de 0.05 desplaza θ más que el margen al corte):
        // el flap pasa de θ = π − 0.01 a θ = −π + 0.01 (a un lado y otro del corte).
        let plegado = |phi: f64| {
            vec![
                Point3::new(0.0, 0.0, 0.0),
                Point3::new(1.2, 0.0, 0.0),
                Point3::new(0.7, 0.9, 0.0),
                Point3::new(0.6, -0.9 * phi.cos(), 0.9 * phi.sin()),
            ]
        };
        let x1 = plegado(PI + 0.01);
        let x2 = plegado(PI - 0.01);
        let th1 = dihedral_angle(&x1, 0, 1, 2, 3);
        let th2 = dihedral_angle(&x2, 0, 1, 2, 3);
        assert!(th1 > 3.0 && th2 < -3.0, "a lados opuestos del corte: {th1} {th2}");
        // Con `theta_prev = th1` (rama alta), el segundo estado se lee como
        // ≈ π + algo, no como −π: el residuo no salta 2π.
        let tp = [th1];
        let c = TermCtx { progress: 1.0, theta_prev: &tp };
        let (mut r1, mut r2) = (vec![], vec![]);
        t.residuals(&x1, &c, &mut r1);
        t.residuals(&x2, &c, &mut r2);
        assert!((r1[0] - (th1 - PI)).abs() < 1e-12);
        assert!((r2[0] - r1[0]).abs() < 0.05, "salto {} → {}", r1[0], r2[0]);
        // Y es la rama desenvuelta: th2 + 2π − π.
        assert!((r2[0] - (th2 + 2.0 * PI - PI)).abs() < 1e-9);
    }

    #[test]
    fn wrap_pi_lleva_a_el_intervalo_semiabierto() {
        assert!((wrap_pi(0.3) - 0.3).abs() < 1e-15);
        assert!((wrap_pi(2.0 * PI + 0.3) - 0.3).abs() < 1e-12);
        assert!((wrap_pi(-2.0 * PI - 0.3) + 0.3).abs() < 1e-12);
        assert!((wrap_pi(PI + 0.1) - (-PI + 0.1)).abs() < 1e-12);
        assert!((wrap_pi(PI) - PI).abs() < 1e-12, "π se queda en +π");
    }

    #[test]
    fn bisagra_bending_apunta_a_su_reposo_y_no_al_mando() {
        let t = HingeTerm {
            idx: 0,
            nodes: [0, 1, 2, 3],
            k: 2.0,
            rest_angle: 0.4,
            kind: HingeKind::Bending,
            project: true,
            target: None,
        };
        assert_eq!(t.target(0.0), 0.4);
        assert_eq!(t.target(1.0), 0.4);
        let f = HingeTerm { kind: HingeKind::Fold, ..t };
        assert!((f.target(0.5) - 0.5 * PI).abs() < 1e-12);
        assert_eq!(HingeTerm { rest_angle: 0.0, ..f }.target(1.0), 0.0, "reposo plano: sin empuje");
    }

    #[test]
    fn bisagra_con_objetivo_fijado_lo_usa_y_sin_el_es_la_de_siempre() {
        let base = bisagra(HingeKind::Fold, PI, true);
        assert_eq!(base.target, None);
        let fijada = HingeTerm { target: Some(0.7), ..base };
        // El objetivo fijado NO depende del mando ni del reposo.
        for p in [0.0, 0.5, 1.0] {
            assert_eq!(fijada.target(p), 0.7);
        }
        let x = dos_triangulos(&mut Lcg(5), 0.9);
        let th = dihedral_angle(&x, 0, 1, 2, 3);
        // θ_prev = θ: el desenvuelto es θ y el residuo es θ − θ*.
        let prev = [th];
        let ctx = TermCtx { progress: 0.3, theta_prev: &prev };
        let r = th - 0.7;
        let e = fijada.energy(&x, &ctx);
        assert!((e - 0.5 * 3.0 * r * r).abs() < 1e-12, "E = {e}");
        // Sin objetivo fijado, el residuo es contra directed_fold_target(π, 0.3).
        let e0 = base.energy(&x, &ctx);
        let r0 = th - base.target(0.3);
        assert!((e0 - 0.5 * 3.0 * r0 * r0).abs() < 1e-12);
        assert!((e - e0).abs() > 1e-6, "los dos objetivos deben diferir");
    }

    #[test]
    fn bisagra_new_toma_rigidez_del_tipo() {
        let mat = Material { k_stretch: 100.0, k_bend: 10.0, k_fold: 1.0 };
        let h = Hinge {
            i: 0,
            j: 1,
            flap_a: 2,
            flap_b: 3,
            rest_angle: 1.0,
            target_angle: 1.0,
            kind: HingeKind::Bending,
        };
        let t = HingeTerm::new(4, &h, &mat);
        assert_eq!((t.idx, t.nodes, t.k, t.project), (4, [0, 1, 2, 3], 10.0, true));
    }

    // ---- Inercia ----

    #[test]
    fn inercia_gradiente_hessiano_y_minimo_en_x_tilde() {
        let t = InertiaTerm { node: 1, mass: 2.0, h: 0.1, x_tilde: Point3::new(0.2, -0.1, 0.4) };
        let x = vec![Point3::new(1.0, 2.0, 3.0), Point3::new(0.5, 0.3, -0.2)];
        let c = ctx();
        let e = |y: &[Point3<f64>]| t.energy(y, &c);
        let g: Vec<f64> = grad_de(&t, &x, &c).iter().flat_map(|v| [v.x, v.y, v.z]).collect();
        assert!(rel(&g, &fd_grad(&e, &x, 1.0)) < 1e-6);
        let h = hess_de(&t, &x, &c);
        assert!((h[(3, 3)] - 2.0 / 0.01).abs() < 1e-9 && h[(0, 0)] == 0.0);
        let mut en_min = x.clone();
        en_min[1] = t.x_tilde;
        assert!(e(&en_min).abs() < 1e-15);
    }

    // ---- Φ total ----

    /// Φ de dos triángulos: 5 barras ESTIRADAS (reposo = 0.8 L, así el Hessiano
    /// exacto de cada barra es PSD), bisagra sin proyectar e inercia en los 4
    /// nodos, todos como `dyn EnergyTerm`.
    fn phi_total(x: &[Point3<f64>]) -> Vec<Box<dyn EnergyTerm>> {
        let mut v: Vec<Box<dyn EnergyTerm>> = vec![];
        for (i, j) in [(0, 1), (0, 2), (1, 2), (0, 3), (1, 3)] {
            v.push(Box::new(BarTerm { i, j, rest_length: 0.8 * (x[j] - x[i]).norm(), k: 100.0 }));
        }
        v.push(Box::new(bisagra(HingeKind::Fold, 1.0, false)));
        for (n, p) in x.iter().enumerate() {
            v.push(Box::new(InertiaTerm {
                node: n,
                mass: 0.3 + 0.1 * n as f64,
                h: 0.2,
                x_tilde: *p + Vector3::new(0.01, -0.02, 0.03),
            }));
        }
        v
    }

    #[test]
    fn phi_total_gradiente_y_hessiano_coinciden_con_diferencias_finitas() {
        let mut rng = Lcg(17);
        for phi in [0.4, 2.0, PI - 1e-3] {
            let x = dos_triangulos(&mut rng, phi);
            let terms = phi_total(&x);
            let tp = [dihedral_angle(&x, 0, 1, 2, 3)];
            let c = TermCtx { progress: 0.7, theta_prev: &tp };
            let energia = |y: &[Point3<f64>]| terms.iter().map(|t| t.energy(y, &c)).sum::<f64>();
            let grad = |y: &[Point3<f64>]| {
                let mut g = vec![Vector3::zeros(); y.len()];
                for t in &terms {
                    t.add_gradient(y, &c, &mut g);
                }
                g
            };
            let g: Vec<f64> = grad(&x).iter().flat_map(|v| [v.x, v.y, v.z]).collect();
            let err_g = rel(&g, &fd_grad(&energia, &x, 1.2));
            assert!(err_g < 1e-6, "phi={phi}: ∇Φ {err_g}");
            let mut asm = HessianAssembler::dense(x.len());
            for t in &terms {
                t.add_hessian(&x, &c, &mut asm);
            }
            let h = asm.into_dense();
            let hfd = fd_hess(&grad, &x, 1.2);
            let err_h = (&h - &hfd).norm() / h.norm();
            assert!(err_h < 1e-6, "phi={phi}: ∇²Φ {err_h}");
        }
    }
}
