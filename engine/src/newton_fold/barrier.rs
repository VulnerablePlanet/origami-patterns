//! Barrera de contacto tipo IPC (Li et al. 2020) para el Newton de plegado: un
//! término de energía por PAR de primitivas más cerca que `d̂`, que crece sin
//! cota cuando la distancia tiende a 0. Es la pieza EXPERIMENTAL de F2 del diseño
//! `modelo-energia-plegado`: va detrás de `NewtonParams::barrier` (`None` por
//! defecto) y no cambia ni un bit del Newton mientras esté apagada.
//!
//! # La forma, y por qué en DISTANCIA
//!
//! `E = κ · m · b(d)`, con `b(d) = −(d − d̂)² ln(d/d̂)` para `0 < d < d̂` y 0 si
//! `d ≥ d̂`. `b` es C² en `d̂` (valor, pendiente y curvatura se anulan: ver los
//! tests) y diverge como `−ln d` cuando `d → 0`. Se escribe en distancia (no en
//! distancia²) para que `κ` escale igual que `k_stretch`: `E ~ κ L²`, como las
//! barras. Por eso el parámetro es `κ / k_stretch` y `d̂` es relativo al umbral
//! de la CCD (`ccd.contact_gap`): la barrera repele ANTES de que la CCD frene.
//!
//! # Mollifier de aristas casi paralelas
//!
//! Para arista–arista la distancia entre RECTAS no es suave cuando las aristas
//! se vuelven paralelas (el punto más cercano salta). IPC multiplica la energía
//! por `m(c) = −c²/ε² + 2c/ε` (si `c < ε`, si no 1) con `c = |u × v|²`, que la
//! apaga justo ahí. El umbral `ε = 1e-3 |u₀|²|v₀|²` se mide con las longitudes de
//! REPOSO (las actuales cambiarían el mollifier al deformar). `m` es C¹ en `ε`.
//!
//! # Lo que NO es una barrera, y la guarda de factibilidad
//!
//! Un par a `d → 0` tiene energía infinita: la barrera solo vale si la muestra
//! EMPIEZA factible. Los pares a `d < 1e-3 · d̂` al empezar la muestra se EXCLUYEN
//! de toda ella y se cuentan (`SampleReport::barrier_excluded`), como
//! `CONTACT_DEGENERATE` en `solve_contact`: medido en el diseño, el ancla de la NEB
//! (±π exacto) tiene 2304 pares a `d < 1e-9` en el 3×3 y una imagen interior de la
//! banda tiene uno a 6.9e-18. El conjunto de la barrera debe ser SUPERCONJUNTO de lo
//! que la CCD marca (un solo par en el gap recorta el α global), así que NO se
//! excluyen «los que comparten arista»: solo son el 38 % / 12 % de los pares.

use super::dihedral_hessian::{project_psd, Hess12};
use super::distance::{cross, edge_edge, norm2, pair_vars, point_triangle, sub, Grad12, Jet, V3};
use crate::ccd::{point_triangle_gap, segment_segment_gap, ContactKind};
use nalgebra::Point3;

/// Parámetros de la barrera. Rejilla del experimento (fijada ANTES de medir):
/// `dhat_over_gap ∈ {1, 4, 8}` × `kappa_over_kstretch ∈ {0.1, 1, 10}`; `dhat =
/// gap` es el control negativo (la barrera no se adelanta a la CCD).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarrierParams {
    /// `d̂` en unidades de `CcdParams::contact_gap`.
    pub dhat_over_gap: f64,
    /// `κ` en unidades de `Material::k_stretch`.
    pub kappa_over_kstretch: f64,
}

/// Fracción de `d̂` por debajo de la cual un par se excluye al empezar la muestra.
pub const FLOOR_FRACTION: f64 = 1e-3;

/// Fracción de `|u₀|²|v₀|²` que fija el `ε` del mollifier.
pub const MOLLIFIER_FRACTION: f64 = 1e-3;

/// Los parámetros ya traducidos a unidades absolutas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarrierSetup {
    /// Distancia de activación `d̂`.
    pub dhat: f64,
    /// Rigidez `κ`.
    pub kappa: f64,
    /// Suelo de exclusión `1e-3 · d̂`.
    pub floor: f64,
}

impl BarrierSetup {
    pub fn new(p: &BarrierParams, contact_gap: f64, k_stretch: f64) -> Self {
        let dhat = p.dhat_over_gap * contact_gap;
        Self { dhat, kappa: p.kappa_over_kstretch * k_stretch, floor: FLOOR_FRACTION * dhat }
    }

    /// ¿Un par a esta distancia se excluye al empezar la muestra?
    pub fn excluded(&self, d: f64) -> bool {
        d < self.floor
    }
}

/// `b(d)` como Jet (`d` ya es una distancia con derivadas). 0 si `d ≥ d̂`.
pub fn barrier_b(d: Jet, dhat: f64) -> Jet {
    if d.v >= dhat {
        return Jet::constant(0.0);
    }
    let r = d - dhat;
    -(r * r) * (d * (1.0 / dhat)).ln()
}

/// `b(d)` escalar (misma fórmula, sin derivadas).
pub fn barrier_b_f64(d: f64, dhat: f64) -> f64 {
    if d >= dhat {
        0.0
    } else {
        -(d - dhat) * (d - dhat) * (d / dhat).ln()
    }
}

/// Mollifier `m(c)` como Jet: `−c²/ε² + 2c/ε` si `c < ε`, 1 si no.
pub fn mollifier(c: Jet, eps: f64) -> Jet {
    if eps > 0.0 && c.v < eps {
        (c * c) * (-1.0 / (eps * eps)) + c * (2.0 / eps)
    } else {
        Jet::constant(1.0)
    }
}

/// Mollifier escalar.
pub fn mollifier_f64(c: f64, eps: f64) -> f64 {
    if eps > 0.0 && c < eps {
        -c * c / (eps * eps) + 2.0 * c / eps
    } else {
        1.0
    }
}

/// `ε` del mollifier con las longitudes de reposo de las dos aristas.
fn mollifier_eps(rest: (f64, f64)) -> f64 {
    MOLLIFIER_FRACTION * rest.0 * rest.0 * rest.1 * rest.1
}

/// Distancia de un par (valor; la que mide la CCD).
pub fn pair_gap(kind: ContactKind, x: &[Point3<f64>; 4]) -> f64 {
    match kind {
        ContactKind::VertexFace => point_triangle_gap(&x[0], &x[1], &x[2], &x[3]),
        ContactKind::EdgeEdge => segment_segment_gap(&x[0], &x[1], &x[2], &x[3]),
    }
}

/// Energía de un par como Jet sobre sus 12 coordenadas. `x` son los cuatro nodos
/// del contacto (`Contact::nodes`), `rest` las longitudes de reposo de las dos
/// aristas (solo se usan en arista–arista). `+∞` si la distancia es 0.
pub fn pair_energy_jet(kind: ContactKind, x: &[V3; 4], rest: (f64, f64), s: &BarrierSetup) -> Jet {
    let dist = match kind {
        ContactKind::VertexFace => point_triangle(x),
        ContactKind::EdgeEdge => edge_edge(x),
    };
    if dist.d2.v >= s.dhat * s.dhat {
        return Jet::constant(0.0);
    }
    if dist.d2.v <= 0.0 {
        return Jet::constant(f64::INFINITY);
    }
    let b = barrier_b(dist.d2.sqrt(), s.dhat);
    let m = match kind {
        ContactKind::VertexFace => Jet::constant(1.0),
        ContactKind::EdgeEdge => {
            let c = norm2(&cross(&sub(&x[1], &x[0]), &sub(&x[3], &x[2])));
            mollifier(c, mollifier_eps(rest))
        }
    };
    m * b * s.kappa
}

/// Energía de un par, solo el valor (la que evalúa cada prueba de Armijo).
/// `+∞` si la distancia es 0 o negativa.
pub fn pair_energy(
    kind: ContactKind,
    x: &[Point3<f64>; 4],
    rest: (f64, f64),
    s: &BarrierSetup,
) -> f64 {
    let d = pair_gap(kind, x);
    if d >= s.dhat {
        return 0.0;
    }
    if d <= 0.0 {
        return f64::INFINITY;
    }
    let m = match kind {
        ContactKind::VertexFace => 1.0,
        ContactKind::EdgeEdge => {
            let c = (x[1] - x[0]).cross(&(x[3] - x[2])).norm_squared();
            mollifier_f64(c, mollifier_eps(rest))
        }
    };
    s.kappa * m * barrier_b_f64(d, s.dhat)
}

/// Energía, gradiente y Hessiano (YA proyectado a PSD con `project_psd`) de un
/// par. `None` si no aporta (`d ≥ d̂`, `d ≤ 0`) o si salió algo no finito: el
/// llamador lo trata como «sin barrera» en ese par, nunca propaga NaN.
pub fn pair_derivatives(
    kind: ContactKind,
    x: &[Point3<f64>; 4],
    rest: (f64, f64),
    s: &BarrierSetup,
) -> Option<(f64, Grad12, Hess12)> {
    let j = pair_energy_jet(kind, &pair_vars(x), rest, s);
    let finito =
        j.v.is_finite() && j.g.iter().all(|c| c.is_finite()) && j.h.iter().all(|c| c.is_finite());
    if !finito || (j.v == 0.0 && j.g.amax() == 0.0) {
        return None;
    }
    Some((j.v, j.g, project_psd(&j.h)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::newton_fold::distance::tests::{fd_max_err, Lcg};

    /// `d̂ = 0.1`, `κ = 1`: las distancias de los casos (~0.05) quedan dentro.
    fn setup() -> BarrierSetup {
        BarrierSetup::new(
            &BarrierParams { dhat_over_gap: 4.0, kappa_over_kstretch: 1.0 },
            0.025,
            1.0,
        )
    }

    fn v3(v: &[Jet; 12]) -> [V3; 4] {
        std::array::from_fn(|n| [v[3 * n], v[3 * n + 1], v[3 * n + 2]])
    }

    fn pt_e(v: &[Jet; 12]) -> Jet {
        pair_energy_jet(ContactKind::VertexFace, &v3(v), (0.0, 0.0), &setup())
    }

    const REPOSO: (f64, f64) = (1.0, 1.0);

    fn ee_e(v: &[Jet; 12]) -> Jet {
        pair_energy_jet(ContactKind::EdgeEdge, &v3(v), REPOSO, &setup())
    }

    fn plano(c: [[f64; 3]; 4]) -> [f64; 12] {
        std::array::from_fn(|i| c[i / 3][i % 3])
    }

    fn puntos(c: [[f64; 3]; 4]) -> [Point3<f64>; 4] {
        std::array::from_fn(|n| Point3::new(c[n][0], c[n][1], c[n][2]))
    }

    /// Triángulo `(0,0,0) (1,0,0) (0,1,0)` con el punto a altura `h` sobre su
    /// interior.
    fn pt_a(h: f64) -> [[f64; 3]; 4] {
        [[0.3, 0.3, h], [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
    }

    /// Aristas `ab` y `cd` cruzadas a altura `h`.
    fn ee_a(h: f64) -> [[f64; 3]; 4] {
        [[0.0; 3], [1.0, 0.0, 0.0], [0.5, -0.5, h], [0.5, 0.5, h]]
    }

    /// `b` es C² en `d̂`: valor, pendiente y curvatura tienden a 0 y fuera es 0.
    #[test]
    fn la_barrera_b_es_c2_en_dhat_y_nula_fuera() {
        let dhat = 0.1;
        for rel in [1e-2, 1e-4, 1e-6] {
            let d = Jet::var(dhat * (1.0 - rel), 0);
            let b = barrier_b(d, dhat);
            // b ~ rel³ dhat²/…, b' ~ rel², b'' ~ rel: todos → 0 al acercarse.
            assert!(b.v >= 0.0 && b.v < 10.0 * rel.powi(3) * dhat * dhat, "b {rel}: {}", b.v);
            assert!(b.g[0].abs() < 10.0 * rel * rel * dhat, "b' {rel}: {}", b.g[0]);
            assert!(b.h[(0, 0)].abs() < 10.0 * rel, "b'' {rel}: {}", b.h[(0, 0)]);
        }
        for d in [dhat, 1.5 * dhat, 10.0] {
            let b = barrier_b(Jet::var(d, 0), dhat);
            assert_eq!((b.v, b.g.amax(), b.h.amax()), (0.0, 0.0, 0.0));
            assert_eq!(barrier_b_f64(d, dhat), 0.0);
        }
        // Dentro: positiva y creciente hacia 0.
        assert!(barrier_b_f64(0.5 * dhat, dhat) > 0.0);
        assert!(barrier_b_f64(0.01 * dhat, dhat) > barrier_b_f64(0.5 * dhat, dhat));
        // Diverge como -ln d (lento, pero sin cota): ln(1e12) / ln(1e2) = 6.
        assert!(barrier_b_f64(1e-12 * dhat, dhat) > 5.0 * barrier_b_f64(0.01 * dhat, dhat));
    }

    #[test]
    fn el_valor_escalar_y_el_del_jet_coinciden() {
        let s = setup();
        for h in [0.01, 0.05, 0.099, 0.2] {
            let c = pt_a(h);
            let jet =
                pair_energy_jet(ContactKind::VertexFace, &pair_vars(&puntos(c)), (0.0, 0.0), &s);
            let esc = pair_energy(ContactKind::VertexFace, &puntos(c), (0.0, 0.0), &s);
            assert!((jet.v - esc).abs() <= 1e-12 * esc.abs().max(1e-300), "PT h={h}");
            let c = ee_a(h);
            let jet = pair_energy_jet(ContactKind::EdgeEdge, &pair_vars(&puntos(c)), REPOSO, &s);
            let esc = pair_energy(ContactKind::EdgeEdge, &puntos(c), REPOSO, &s);
            assert!((jet.v - esc).abs() <= 1e-12 * esc.abs().max(1e-300), "EE h={h}");
        }
        // Fuera de d̂: exactamente 0 y sin derivadas.
        assert_eq!(pair_energy(ContactKind::VertexFace, &puntos(pt_a(0.2)), (0.0, 0.0), &s), 0.0);
        assert!(
            pair_derivatives(ContactKind::VertexFace, &puntos(pt_a(0.2)), (0.0, 0.0), &s).is_none()
        );
    }

    /// El mollifier vale 1 lejos de las paralelas, es continuo y de pendiente
    /// nula en `ε` (C¹), y se apaga (0) con aristas paralelas.
    #[test]
    fn el_mollifier_es_uno_lejos_de_las_paralelas_y_continuo() {
        let eps = 1e-3;
        assert_eq!(mollifier_f64(10.0 * eps, eps), 1.0);
        assert_eq!(mollifier(Jet::var(10.0 * eps, 0), eps).v, 1.0);
        for rel in [1e-3, 1e-6] {
            let m = mollifier(Jet::var(eps * (1.0 - rel), 0), eps);
            assert!((m.v - 1.0).abs() < 4.0 * rel * rel, "valor {}", m.v);
            assert!(m.g[0].abs() < 4.0 * rel / eps, "pendiente {}", m.g[0]);
        }
        assert_eq!(mollifier_f64(0.0, eps), 0.0);
        // Con las aristas de reposo 1 y paralelas, el par no aporta energía.
        let paralelas = [[0.0; 3], [1.0, 0.0, 0.0], [0.2, 0.05, 0.0], [0.7, 0.05, 0.0]];
        assert_eq!(pair_energy(ContactKind::EdgeEdge, &puntos(paralelas), REPOSO, &setup()), 0.0);
        // Lejos de las paralelas (cruzadas): m = 1, o sea E = κ b(d).
        let s = setup();
        let e = pair_energy(ContactKind::EdgeEdge, &puntos(ee_a(0.05)), REPOSO, &s);
        assert!((e - s.kappa * barrier_b_f64(0.05, s.dhat)).abs() < 1e-15);
    }

    #[test]
    fn aristas_casi_paralelas_y_colineales_dan_energia_finita() {
        let s = setup();
        for ang in [1e-1, 1e-3, 1e-6, 1e-9, 1e-12, 0.0] {
            let c = [[0.0; 3], [1.0, 0.0, 0.0], [0.2, 0.05, 0.0], [0.7, 0.05 + 0.5 * ang, 0.0]];
            let e = pair_energy(ContactKind::EdgeEdge, &puntos(c), REPOSO, &s);
            assert!(e.is_finite() && e >= 0.0, "ang={ang}: {e}");
            if let Some((v, g, h)) = pair_derivatives(ContactKind::EdgeEdge, &puntos(c), REPOSO, &s)
            {
                assert!(v.is_finite());
                assert!(g.iter().chain(h.iter()).all(|c| c.is_finite()), "ang={ang}");
            }
        }
        // Colineales y solapadas (d = 0): energía infinita, a propósito; el
        // llamador las EXCLUYE al empezar (d < suelo) y nunca llega a evaluarlas.
        let col = [[0.0; 3], [1.0, 0.0, 0.0], [0.5, 0.0, 0.0], [2.0, 0.0, 0.0]];
        assert_eq!(pair_energy(ContactKind::EdgeEdge, &puntos(col), REPOSO, &s), f64::INFINITY);
        assert!(pair_derivatives(ContactKind::EdgeEdge, &puntos(col), REPOSO, &s).is_none());
    }

    /// 2.4: gradiente y Hessiano de la energía ENTERA (barrera × mollifier) contra
    /// diferencias finitas centrales, PT y EE, de `d ≈ d̂` hacia dentro.
    #[test]
    fn energia_de_barrera_derivadas_contra_diferencias_finitas() {
        let mut rng = Lcg(17);
        for h in [0.098, 0.09, 0.05, 0.02, 0.005] {
            for _ in 0..10 {
                let mut c = pt_a(h);
                for fila in c.iter_mut() {
                    for v in fila.iter_mut() {
                        *v += 1e-3 * rng.next();
                    }
                }
                let e = fd_max_err(&pt_e, &plano(c), 1e-7);
                assert!(e < 1e-6, "PT h={h}: error {e:e}");
                let mut c = ee_a(h);
                for fila in c.iter_mut() {
                    for v in fila.iter_mut() {
                        *v += 1e-3 * rng.next();
                    }
                }
                let e = fd_max_err(&ee_e, &plano(c), 1e-7);
                assert!(e < 1e-6, "EE h={h}: error {e:e}");
            }
        }
    }

    /// Las regiones límite (punto–arista, punto–punto) y el tramo donde el
    /// mollifier no vale 1 también cuadran con el FD.
    #[test]
    fn derivadas_de_la_barrera_en_regiones_limite_y_con_mollifier() {
        let casos_pt = [[0.5, -0.04, 0.03], [-0.04, -0.03, 0.02]];
        for p in casos_pt {
            let c = [p, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
            let e = fd_max_err(&pt_e, &plano(c), 1e-7);
            assert!(e < 1e-6, "PT {p:?}: {e:e}");
        }
        // EE con extremos (PE), (PP) y con mollifier activo (casi paralelas:
        // `c = |u×v|²` por debajo de `ε = 1e-3`).
        let casos_ee = [
            [[0.0; 3], [1.0, 0.0, 0.0], [0.5, 0.03, 0.04], [0.5, 1.0, 0.04]],
            [[0.0; 3], [1.0, 0.0, 0.0], [1.03, 0.03, 0.04], [2.0, 1.0, 0.04]],
            [[0.0; 3], [1.0, 0.0, 0.0], [0.2, 0.05, 0.0], [0.7, 0.05 + 0.5e-3, 0.01]],
        ];
        for c in casos_ee {
            let e = fd_max_err(&ee_e, &plano(c), 1e-7);
            assert!(e < 1e-5, "EE {c:?}: {e:e}");
        }
    }

    /// Hessiano proyectado: simétrico y con autovalores ≥ 0.
    #[test]
    fn el_hessiano_del_par_sale_semidefinido_positivo() {
        let s = setup();
        let mut rng = Lcg(23);
        let mut indefinidos = 0;
        for h in [0.09, 0.05, 0.02, 0.005] {
            for _ in 0..10 {
                for (kind, mut c) in
                    [(ContactKind::VertexFace, pt_a(h)), (ContactKind::EdgeEdge, ee_a(h))]
                {
                    for fila in c.iter_mut() {
                        for v in fila.iter_mut() {
                            *v += 1e-3 * rng.next();
                        }
                    }
                    let x = puntos(c);
                    let (_, _, hp) = pair_derivatives(kind, &x, REPOSO, &s).expect("dentro de d̂");
                    let crudo = pair_energy_jet(kind, &pair_vars(&x), REPOSO, &s).h;
                    let min_crudo =
                        nalgebra::SymmetricEigen::new((crudo + crudo.transpose()) * 0.5)
                            .eigenvalues
                            .min();
                    indefinidos += usize::from(min_crudo < -1e-9 * crudo.norm());
                    let eig = nalgebra::SymmetricEigen::new((hp + hp.transpose()) * 0.5);
                    assert!(
                        eig.eigenvalues.min() >= -1e-9 * hp.norm().max(1e-300),
                        "{kind:?} h={h}"
                    );
                    assert!((hp - hp.transpose()).norm() <= 1e-12 * hp.norm().max(1e-300));
                }
            }
        }
        // La prueba tiene sentido solo si algún Hessiano crudo SÍ era indefinido.
        assert!(indefinidos > 0, "ningún caso indefinido: la proyección no se ejerció");
    }

    /// Caso ±π: un par a `d` por debajo del suelo se EXCLUYE (el llamador no lo
    /// evalúa); si se evaluara a d = 0 la energía es +∞, nunca NaN.
    #[test]
    fn par_por_debajo_del_suelo_se_excluye_y_a_cero_es_infinito_no_nan() {
        let s = setup();
        assert!(s.excluded(1e-12));
        assert!(s.excluded(0.99 * s.floor));
        assert!(!s.excluded(1.01 * s.floor));
        let pegadas = [[0.3, 0.3, 1e-12], [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let d = pair_gap(ContactKind::VertexFace, &puntos(pegadas));
        assert!(s.excluded(d));
        // Excluido: no se llama. Aun llamándolo, finito y sin NaN (d > 0).
        let e = pair_energy(ContactKind::VertexFace, &puntos(pegadas), (0.0, 0.0), &s);
        assert!(e.is_finite() && e > 0.0);
        let cero = [[0.3, 0.3, 0.0], [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let e0 = pair_energy(ContactKind::VertexFace, &puntos(cero), (0.0, 0.0), &s);
        assert_eq!(e0, f64::INFINITY);
        assert!(pair_derivatives(ContactKind::VertexFace, &puntos(cero), (0.0, 0.0), &s).is_none());
    }

    #[test]
    fn la_configuracion_traduce_la_rejilla_a_unidades_absolutas() {
        let s = BarrierSetup::new(
            &BarrierParams { dhat_over_gap: 8.0, kappa_over_kstretch: 0.1 },
            6.18e-5,
            50.0,
        );
        assert!((s.dhat - 4.944e-4).abs() < 1e-15);
        assert!((s.kappa - 5.0).abs() < 1e-12);
        assert!((s.floor - 4.944e-7).abs() < 1e-18);
    }
}
