//! Gradiente y Hessiano EXACTOS del ángulo diédrico de una bisagra, y
//! proyección a semidefinida positiva del Hessiano de energía por elemento.
//!
//! La energía de una bisagra es `½ k (θ − θ*)²`; su Hessiano es
//! `k [∇θ ∇θᵀ + (θ − θ*) ∇²θ]` (Tamstorf & Grinspun 2013). El segundo sumando
//! es el que Gauss–Newton omite, y aquí NO se puede omitir: el objetivo `θ*`
//! llega a ±π y está lejos de cualquier θ alcanzable, así que `(θ − θ*)` es
//! grande y sin ese término la convergencia de Newton sería lineal.

use nalgebra::{Point3, SMatrix, Vector3};

/// Hessiano 12×12 del diedro, por bloques de 3 en el orden `[i, j, k, l]`.
pub type Hess12 = SMatrix<f64, 12, 12>;

/// `(θ, ∇θ, ∇²θ)` del diedro de la arista `(i, j)` con flaps `k`, `l`.
/// Misma convención que `physics::dihedral_angle` / `dihedral_gradient`.
pub fn theta_grad_hess(
    x: &[Point3<f64>],
    i: usize,
    j: usize,
    k: usize,
    l: usize,
) -> (f64, [Vector3<f64>; 4], Hess12) {
    let theta = crate::physics::dihedral_angle(x, i, j, k, l);
    let e = x[j] - x[i];
    let u = x[k] - x[i];
    let v = x[l] - x[i];
    let len = e.norm();
    let n_a = e.cross(&u);
    let n_b = v.cross(&e);
    let (na2, nb2) = (n_a.norm_squared(), n_b.norm_squared());
    if len == 0.0 || na2 == 0.0 || nb2 == 0.0 {
        // Triángulo degenerado: sin gradiente ni curvatura (como
        // `dihedral_gradient`), nunca NaN.
        return (theta, [Vector3::zeros(); 4], Hess12::zeros());
    }
    let l2 = len * len;

    // Selección de variables: de/dx, du/dx, dv/dx como matrices 3×12 con
    // bloques [i, j, k, l]. e = xj−xi, u = xk−xi, v = xl−xi.
    let id = SMatrix::<f64, 3, 3>::identity();
    let bloque = |ci: f64, cj: f64, ck: f64, cl: f64| {
        let mut m = SMatrix::<f64, 3, 12>::zeros();
        for (n, c) in [ci, cj, ck, cl].into_iter().enumerate() {
            m.fixed_view_mut::<3, 3>(0, 3 * n).copy_from(&(id * c));
        }
        m
    };
    let de = bloque(-1.0, 1.0, 0.0, 0.0);
    let du = bloque(-1.0, 0.0, 1.0, 0.0);
    let dv = bloque(-1.0, 0.0, 0.0, 1.0);
    // d(a × b) = −[b]× da + [a]× db.
    let cruz =
        |a: &Vector3<f64>, da: &SMatrix<f64, 3, 12>, b: &Vector3<f64>, db: &SMatrix<f64, 3, 12>| {
            -b.cross_matrix() * da + a.cross_matrix() * db
        };
    let dn_a = cruz(&e, &de, &u, &du);
    let dn_b = cruz(&v, &dv, &e, &de);

    // Fila 1×12 de d|e| y de t = (p − xi)·e / L² para un ápice p.
    let dlen = e.transpose() * de / len;
    let t_k = u.dot(&e) / l2;
    let t_l = v.dot(&e) / l2;
    let dt = |p: &Vector3<f64>, dp: &SMatrix<f64, 3, 12>, t: f64| {
        (p.transpose() * de + e.transpose() * dp) / l2 - (e.transpose() * de) * (2.0 * t / l2)
    };
    let dt_k = dt(&u, &du, t_k);
    let dt_l = dt(&v, &dv, t_l);

    // g = n · L / |n|²  y su jacobiano 3×12.
    let g_a = n_a * (len / na2);
    let g_b = n_b * (len / nb2);
    let djac = |n: &Vector3<f64>, dn: &SMatrix<f64, 3, 12>, n2: f64| {
        let d_coef = dlen / n2 - (n.transpose() * dn) * (2.0 * len / (n2 * n2));
        dn * (len / n2) + n * d_coef
    };
    let dg_a = djac(&n_a, &dn_a, na2);
    let dg_b = djac(&n_b, &dn_b, nb2);

    // ∇i = g_a(1−t_k) + g_b(1−t_l); ∇j = g_a t_k + g_b t_l; ∇k = −g_a; ∇l = −g_b.
    let grad_i = g_a * (1.0 - t_k) + g_b * (1.0 - t_l);
    let grad_j = g_a * t_k + g_b * t_l;
    let jac_i = dg_a * (1.0 - t_k) - g_a * dt_k + dg_b * (1.0 - t_l) - g_b * dt_l;
    let jac_j = dg_a * t_k + g_a * dt_k + dg_b * t_l + g_b * dt_l;
    let jac_k = -dg_a;
    let jac_l = -dg_b;

    let mut h = Hess12::zeros();
    for (n, jac) in [jac_i, jac_j, jac_k, jac_l].iter().enumerate() {
        h.fixed_view_mut::<3, 12>(3 * n, 0).copy_from(jac);
    }
    // Simétrica en exacto; se promedia para quitar el ruido de redondeo.
    let h = (h + h.transpose()) * 0.5;
    (theta, [grad_i, grad_j, -g_a, -g_b], h)
}

/// Proyecta un Hessiano simétrico por elemento a semidefinido positivo
/// (autovalores negativos a 0): la matriz PSD más cercana en norma de Frobenius.
///
/// Es lo que hace que Newton sea un método de DESCENSO con un Hessiano
/// indefinido (`r = θ − θ*` grande vuelve negativo el segundo sumando). Si ya es
/// PSD se devuelve TAL CUAL, sin reconstruir: reconstruir `V Λ Vᵀ` metería ruido
/// de redondeo en el caso común (barras, bisagras cerca del reposo).
pub fn project_psd(h: &Hess12) -> Hess12 {
    // Solo el triángulo simétrico: se promedia por si el redondeo la descuadró.
    let sim = (h + h.transpose()) * 0.5;
    let eig = nalgebra::SymmetricEigen::new(sim);
    // Tolerancia relativa: un PSD de rango bajo (`g gᵀ`) trae autovalores de
    // ±1e-17·‖H‖ de puro redondeo (medido), y proyectarlos reconstruiría la
    // matriz entera por nada.
    if eig.eigenvalues.min() >= -1e-12 * sim.norm() {
        return *h;
    }
    let mut lambda = eig.eigenvalues;
    for v in lambda.iter_mut() {
        *v = v.max(0.0);
    }
    eig.eigenvectors * Hess12::from_diagonal(&lambda) * eig.eigenvectors.transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{dihedral_angle, dihedral_gradient};
    use std::f64::consts::PI;

    /// Generador congruencial determinista (semilla fija): los tests no pueden
    /// depender de una fuente de azar del sistema.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0
        }
    }

    /// Cuatro puntos `[i, j, k, l]` con diedro ≈ `phi` (el flap `l` rotado `phi`
    /// alrededor de la arista desde su posición plana) y un ruido de 0.05 en
    /// todas las coordenadas para romper cualquier simetría.
    fn config(rng: &mut Lcg, phi: f64) -> Vec<Point3<f64>> {
        let (c, s) = (phi.cos(), phi.sin());
        let t_k = 0.5 + 0.3 * rng.next();
        let t_l = 0.5 + 0.3 * rng.next();
        let h_k = 0.8 + 0.3 * rng.next();
        let h_l = 0.8 + 0.3 * rng.next();
        let base = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.2, 0.0, 0.0),
            Point3::new(1.2 * t_k, h_k, 0.0),
            Point3::new(1.2 * t_l, -h_l * c, h_l * s),
        ];
        base.iter().map(|p| p + Vector3::new(rng.next(), rng.next(), rng.next()) * 0.05).collect()
    }

    fn wrap_pi(a: f64) -> f64 {
        let mut r = (a + PI).rem_euclid(2.0 * PI) - PI;
        if r == -PI {
            r = PI;
        }
        r
    }

    fn con_punto(x: &[Point3<f64>], n: usize, c: usize, delta: f64) -> Vec<Point3<f64>> {
        let mut y = x.to_vec();
        y[n][c] += delta;
        y
    }

    fn theta_de(x: &[Point3<f64>]) -> f64 {
        dihedral_angle(x, 0, 1, 2, 3)
    }

    fn casos() -> Vec<f64> {
        // Lejos del reposo, valle positivo, pliegue negativo y los dos lados de
        // ±π (donde atan2 salta 2π y un FD ingenuo de θ fallaría).
        vec![0.3, 1.2, 2.5, -2.0, PI - 1e-3, -(PI - 1e-3), PI - 1e-6]
    }

    #[test]
    fn el_gradiente_coincide_con_diferencias_finitas_y_con_dihedral_gradient() {
        let mut rng = Lcg(7);
        for phi in casos() {
            let x = config(&mut rng, phi);
            let (th, g, _) = theta_grad_hess(&x, 0, 1, 2, 3);
            assert!((th - theta_de(&x)).abs() < 1e-12, "θ de {phi}");
            let l = (x[1] - x[0]).norm();
            let paso = 1e-6 * l;
            // Cruce con el gradiente que ya usa el XPBD y el oráculo del repo.
            let viejo = dihedral_gradient(&x, 0, 1, 2, 3);
            for n in 0..4 {
                assert!((g[n] - viejo[n]).norm() < 1e-9 * (1.0 + viejo[n].norm()), "n={n}");
                for (c, gc) in g[n].iter().enumerate() {
                    let mas = theta_de(&con_punto(&x, n, c, paso));
                    let menos = theta_de(&con_punto(&x, n, c, -paso));
                    // Diferencia DESENVUELTA: cerca de ±π, θ+ y θ− pueden caer
                    // a lados distintos del corte.
                    let fd = wrap_pi(mas - menos) / (2.0 * paso);
                    let err = (gc - fd).abs() / (1.0 + fd.abs());
                    assert!(err < 1e-6, "phi={phi} n={n} c={c}: {gc} vs {fd}");
                }
            }
        }
    }

    #[test]
    fn el_hessiano_coincide_con_diferencias_finitas_del_gradiente() {
        let mut rng = Lcg(11);
        for phi in casos() {
            let x = config(&mut rng, phi);
            let (_, _, h) = theta_grad_hess(&x, 0, 1, 2, 3);
            let l = (x[1] - x[0]).norm();
            let paso = 1e-6 * l;
            let mut fd = Hess12::zeros();
            for n in 0..4 {
                for c in 0..3 {
                    let (_, gm, _) = theta_grad_hess(&con_punto(&x, n, c, paso), 0, 1, 2, 3);
                    let (_, gn, _) = theta_grad_hess(&con_punto(&x, n, c, -paso), 0, 1, 2, 3);
                    for m in 0..4 {
                        for d in 0..3 {
                            fd[(3 * m + d, 3 * n + c)] = (gm[m][d] - gn[m][d]) / (2.0 * paso);
                        }
                    }
                }
            }
            let rel = (h - fd).norm() / fd.norm().max(1e-12);
            assert!(rel < 1e-6, "phi={phi}: error relativo del Hessiano {rel:e}");
            // Simétrico e invariante por traslación (cada fila de bloques suma 0).
            assert!((h - h.transpose()).norm() < 1e-9 * h.norm(), "simetría");
            for c in 0..12 {
                for d in 0..3 {
                    let s: f64 = (0..4).map(|m| h[(3 * m + d, c)]).sum();
                    assert!(s.abs() < 1e-9 * h.norm(), "traslación, columna {c}: {s:e}");
                }
            }
        }
    }

    /// Hessiano de energía `g gᵀ + r ∇²θ` con `r = θ − θ*` grande (objetivo
    /// lejano): indefinido de verdad, que es el caso que obliga a proyectar.
    fn hess_energia(x: &[Point3<f64>], r: f64) -> Hess12 {
        let (_, g, h) = theta_grad_hess(x, 0, 1, 2, 3);
        let mut gv = nalgebra::SVector::<f64, 12>::zeros();
        for (n, gn) in g.iter().enumerate() {
            gv.fixed_rows_mut::<3>(3 * n).copy_from(gn);
        }
        gv * gv.transpose() + h * r
    }

    fn min_autovalor(h: &Hess12) -> f64 {
        h.symmetric_eigenvalues().min()
    }

    #[test]
    fn project_psd_elimina_los_autovalores_negativos() {
        let mut rng = Lcg(23);
        for phi in [1.2, 2.5, -2.0] {
            let x = config(&mut rng, phi);
            let h = hess_energia(&x, 2.5);
            assert!(min_autovalor(&h) < -1e-6, "el caso debe ser indefinido de verdad");
            let p = project_psd(&h);
            assert!(min_autovalor(&p) >= -1e-12 * h.norm(), "phi={phi}");
            assert!((p - p.transpose()).norm() < 1e-12 * h.norm(), "simetría");
        }
    }

    #[test]
    fn project_psd_deja_inalterado_un_hessiano_ya_semidefinido() {
        let mut rng = Lcg(29);
        let x = config(&mut rng, 1.2);
        // r = 0 ⇒ solo `g gᵀ`, PSD de rango 1.
        let h = hess_energia(&x, 0.0);
        assert!(min_autovalor(&h) >= -1e-12 * h.norm());
        assert_eq!(project_psd(&h), h);
        // Y una PSD de rango completo (identidad escalada).
        let id = Hess12::identity() * 3.0;
        assert_eq!(project_psd(&id), id);
    }
}
