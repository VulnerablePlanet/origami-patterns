//! Distancias de contacto con derivadas EXACTAS de segundo orden, para la barrera
//! de contacto (`barrier.rs`). Ver el diseño `modelo-energia-plegado`, F2.
//!
//! La derivación es por DIFERENCIACIÓN AUTOMÁTICA hacia delante de segundo orden
//! con una [`Jet`] propia (valor, gradiente y Hessiano respecto de las 12
//! coordenadas de los cuatro nodos de un par). Alternativas descartadas: las
//! fórmulas a mano (una por tipo de región y cada una con su Hessiano: es donde
//! IPC sufre los errores de signo) y un crate de AD (`num-dual`): dependencia
//! nueva que además hay que auditar para wasm32.

use super::dihedral_hessian::Hess12;
use crate::ccd::{closest_barycentric, closest_segment_params};
use nalgebra::{Point3, SVector};
use std::ops::{Add, Div, Mul, Neg, Sub};

/// Gradiente respecto de las 12 variables `[a, b, c, d] × [x, y, z]`.
pub type Grad12 = SVector<f64, 12>;

/// Jet de segundo orden: `f`, `∇f` y `∇²f` en un punto, sobre 12 variables.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jet {
    pub v: f64,
    pub g: Grad12,
    pub h: Hess12,
}

impl Jet {
    /// Constante: derivadas nulas.
    pub fn constant(v: f64) -> Self {
        Self { v, g: Grad12::zeros(), h: Hess12::zeros() }
    }

    /// La variable independiente número `i` (`0..12`), de valor `v`.
    pub fn var(v: f64, i: usize) -> Self {
        let mut g = Grad12::zeros();
        g[i] = 1.0;
        Self { v, g, h: Hess12::zeros() }
    }

    /// Regla de la cadena para `f(self)` dados `f`, `f'` y `f''` en `self.v`.
    fn chain(&self, f0: f64, f1: f64, f2: f64) -> Self {
        Self { v: f0, g: self.g * f1, h: self.h * f1 + self.g * self.g.transpose() * f2 }
    }

    pub fn sqrt(&self) -> Self {
        let r = self.v.sqrt();
        self.chain(r, 0.5 / r, -0.25 / (self.v * r))
    }

    pub fn ln(&self) -> Self {
        self.chain(self.v.ln(), 1.0 / self.v, -1.0 / (self.v * self.v))
    }

    pub fn recip(&self) -> Self {
        let r = 1.0 / self.v;
        self.chain(r, -r * r, 2.0 * r * r * r)
    }
}

impl Add for Jet {
    type Output = Jet;
    fn add(self, o: Jet) -> Jet {
        Jet { v: self.v + o.v, g: self.g + o.g, h: self.h + o.h }
    }
}

impl Sub for Jet {
    type Output = Jet;
    fn sub(self, o: Jet) -> Jet {
        Jet { v: self.v - o.v, g: self.g - o.g, h: self.h - o.h }
    }
}

impl Neg for Jet {
    type Output = Jet;
    fn neg(self) -> Jet {
        Jet { v: -self.v, g: -self.g, h: -self.h }
    }
}

impl Mul for Jet {
    type Output = Jet;
    fn mul(self, o: Jet) -> Jet {
        Jet {
            v: self.v * o.v,
            g: self.g * o.v + o.g * self.v,
            h: self.h * o.v + o.h * self.v + self.g * o.g.transpose() + o.g * self.g.transpose(),
        }
    }
}

impl Div for Jet {
    type Output = Jet;
    #[allow(clippy::suspicious_arithmetic_impl)] // a/b = a·(1/b), a propósito
    fn div(self, o: Jet) -> Jet {
        self * o.recip()
    }
}

impl Mul<f64> for Jet {
    type Output = Jet;
    fn mul(self, k: f64) -> Jet {
        Jet { v: self.v * k, g: self.g * k, h: self.h * k }
    }
}

impl Add<f64> for Jet {
    type Output = Jet;
    fn add(self, k: f64) -> Jet {
        Jet { v: self.v + k, ..self }
    }
}

impl Sub<f64> for Jet {
    type Output = Jet;
    fn sub(self, k: f64) -> Jet {
        Jet { v: self.v - k, ..self }
    }
}

// ---------------------------------------------------------------------------
// Distancias por región (Ericson / IPC)
// ---------------------------------------------------------------------------

/// Vector de tres [`Jet`]: una posición (o diferencia) con sus derivadas.
pub type V3 = [Jet; 3];

/// Los cuatro nodos de un par como Jets sobre las 12 variables, en el orden de
/// `Contact::nodes`: variable `3n + c` = coordenada `c` del nodo `n`.
pub fn pair_vars(x: &[Point3<f64>; 4]) -> [V3; 4] {
    std::array::from_fn(|n| std::array::from_fn(|c| Jet::var(x[n][c], 3 * n + c)))
}

/// Qué fórmula dio la distancia: la región de Voronoi en la que cae el par.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    /// Punto–punto (vértices más cercanos).
    PointPoint,
    /// Punto–recta de una arista.
    PointEdge,
    /// Punto–plano del triángulo (punto sobre el interior de la cara).
    PointPlane,
    /// Recta–recta (aristas que se cruzan en proyección).
    LineLine,
    /// Aristas casi paralelas: mínimo de los cuatro punto–arista.
    Parallel,
}

/// Distancia AL CUADRADO de un par con sus derivadas, y la región que la dio.
#[derive(Debug, Clone, Copy)]
pub struct PairDistance {
    pub region: Region,
    pub d2: Jet,
}

pub(crate) fn val(p: &V3) -> Point3<f64> {
    Point3::new(p[0].v, p[1].v, p[2].v)
}

pub(crate) fn sub(a: &V3, b: &V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: &V3, b: &V3) -> Jet {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: &V3, b: &V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(crate) fn norm2(a: &V3) -> Jet {
    dot(a, a)
}

fn point_point(p: &V3, q: &V3) -> Jet {
    norm2(&sub(p, q))
}

/// `|(p − a) × (b − a)|² / |b − a|²`: distancia² a la RECTA `ab`.
fn point_line(p: &V3, a: &V3, b: &V3) -> Jet {
    let e = sub(b, a);
    norm2(&cross(&sub(p, a), &e)) / norm2(&e)
}

/// `((p − a)·n)² / |n|²` con `n = (b − a) × (c − a)`: distancia² al PLANO.
fn point_plane(p: &V3, a: &V3, b: &V3, c: &V3) -> Jet {
    let n = cross(&sub(b, a), &sub(c, a));
    let s = dot(&sub(p, a), &n);
    s * s / norm2(&n)
}

/// `((c − a)·n)² / |n|²` con `n = (b − a) × (d − c)`: distancia² entre RECTAS.
fn line_line(a: &V3, b: &V3, c: &V3, d: &V3) -> Jet {
    let n = cross(&sub(b, a), &sub(d, c));
    let s = dot(&sub(c, a), &n);
    s * s / norm2(&n)
}

/// Punto contra el SEGMENTO `ab`, con la región según la proyección.
fn point_segment(p: &V3, a: &V3, b: &V3) -> PairDistance {
    let (pv, av, bv) = (val(p), val(a), val(b));
    let e = bv - av;
    let e2 = e.norm_squared();
    if e2 == 0.0 {
        return PairDistance { region: Region::PointPoint, d2: point_point(p, a) };
    }
    let t = (pv - av).dot(&e) / e2;
    if t <= 0.0 {
        PairDistance { region: Region::PointPoint, d2: point_point(p, a) }
    } else if t >= 1.0 {
        PairDistance { region: Region::PointPoint, d2: point_point(p, b) }
    } else {
        PairDistance { region: Region::PointEdge, d2: point_line(p, a, b) }
    }
}

/// Umbral de «aristas paralelas»: `|u × v|² < PARALLEL_EPS · |u|²|v|²`.
pub const PARALLEL_EPS: f64 = 1e-20;

/// Punto–triángulo: nodos `[p, a, b, c]`. La región sale de los pesos
/// baricéntricos del punto más cercano ([`closest_barycentric`]): un peso → un
/// vértice (PP); dos → una arista (PE); tres → el interior (punto–plano).
pub fn point_triangle(x: &[V3; 4]) -> PairDistance {
    let w = closest_barycentric(&val(&x[0]), &val(&x[1]), &val(&x[2]), &val(&x[3]));
    let nz: Vec<usize> = (0..3).filter(|&i| w[i] > 0.0).collect();
    let (p, t) = (&x[0], [&x[1], &x[2], &x[3]]);
    match nz.as_slice() {
        [i] => PairDistance { region: Region::PointPoint, d2: point_point(p, t[*i]) },
        [i, j] => PairDistance { region: Region::PointEdge, d2: point_line(p, t[*i], t[*j]) },
        _ => {
            let plano = point_plane(p, t[0], t[1], t[2]);
            if plano.v.is_finite() {
                PairDistance { region: Region::PointPlane, d2: plano }
            } else {
                // Triángulo degenerado (área nula): el plano no existe; la
                // distancia es la menor a sus tres aristas.
                let mejor = [(0, 1), (1, 2), (2, 0)]
                    .iter()
                    .map(|&(i, j)| point_segment(p, t[i], t[j]))
                    .min_by(|a, b| a.d2.v.total_cmp(&b.d2.v))
                    .expect("tres aristas");
                mejor
            }
        }
    }
}

/// Arista–arista: nodos `[a, b, c, d]` (segmentos `ab` y `cd`). La región sale
/// de los parámetros de los puntos más cercanos ([`closest_segment_params`]): los
/// dos en un extremo → PP; uno → PE; ninguno → recta–recta. Casi paralelas → el
/// mínimo de los cuatro punto–arista (la recta–recta divide por `|u × v|² → 0`).
pub fn edge_edge(x: &[V3; 4]) -> PairDistance {
    let (a, b, c, d) = (&x[0], &x[1], &x[2], &x[3]);
    let (av, bv, cv, dv) = (val(a), val(b), val(c), val(d));
    let (u, v) = (bv - av, dv - cv);
    if u.cross(&v).norm_squared() < PARALLEL_EPS * u.norm_squared() * v.norm_squared() {
        let mejor = [
            point_segment(a, c, d),
            point_segment(b, c, d),
            point_segment(c, a, b),
            point_segment(d, a, b),
        ]
        .into_iter()
        .min_by(|p, q| p.d2.v.total_cmp(&q.d2.v))
        .expect("cuatro candidatos");
        return PairDistance { region: Region::Parallel, d2: mejor.d2 };
    }
    let (s, t) = closest_segment_params(&av, &bv, &cv, &dv);
    let (s_ext, t_ext) = (s <= 0.0 || s >= 1.0, t <= 0.0 || t >= 1.0);
    let punto_s = if s <= 0.0 { a } else { b };
    let punto_t = if t <= 0.0 { c } else { d };
    match (s_ext, t_ext) {
        (true, true) => {
            PairDistance { region: Region::PointPoint, d2: point_point(punto_s, punto_t) }
        }
        (true, false) => PairDistance { region: Region::PointEdge, d2: point_line(punto_s, c, d) },
        (false, true) => PairDistance { region: Region::PointEdge, d2: point_line(punto_t, a, b) },
        (false, false) => PairDistance { region: Region::LineLine, d2: line_line(a, b, c, d) },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Generador congruencial determinista (semilla fija).
    pub(crate) struct Lcg(pub u64);
    impl Lcg {
        pub fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0
        }
    }

    /// Las 12 variables del punto `x0`.
    pub(crate) fn vars(x0: &[f64; 12]) -> [Jet; 12] {
        std::array::from_fn(|i| Jet::var(x0[i], i))
    }

    /// Error relativo `‖a − b‖ / max(‖b‖, escala)`.
    fn rel(a: f64, b: f64, escala: f64) -> f64 {
        (a - b).abs() / b.abs().max(escala)
    }

    /// Contrasta gradiente y Hessiano de `f` en `x0` con diferencias finitas
    /// CENTRALES: el gradiente contra el valor, el Hessiano contra el gradiente
    /// (la AD del gradiente es exacta, así que el FD de primer orden es mucho más
    /// limpio que uno de segundo sobre el valor). Devuelve el peor error relativo.
    pub(crate) fn fd_max_err(f: &dyn Fn(&[Jet; 12]) -> Jet, x0: &[f64; 12], paso: f64) -> f64 {
        let j0 = f(&vars(x0));
        let mut peor = 0.0f64;
        let gscale = j0.g.amax().max(1e-12);
        let hscale = j0.h.amax().max(1e-12);
        for i in 0..12 {
            let (mut xp, mut xm) = (*x0, *x0);
            xp[i] += paso;
            xm[i] -= paso;
            let (jp, jm) = (f(&vars(&xp)), f(&vars(&xm)));
            peor = peor.max(rel((jp.v - jm.v) / (2.0 * paso), j0.g[i], gscale));
            for k in 0..12 {
                peor = peor.max(rel((jp.g[k] - jm.g[k]) / (2.0 * paso), j0.h[(k, i)], hscale));
            }
        }
        peor
    }

    fn funcion_de_prueba(x: &[Jet; 12]) -> Jet {
        // Mezcla de todas las operaciones: + - * / sqrt ln, constantes y escalares.
        let a = x[0] * x[1] + x[2] * x[2] + 3.0;
        let b = (x[3] * x[3] + 1.0).ln();
        let c = x[4] + 5.0;
        (a.sqrt() * b) / c - x[5] * x[6] + (x[7] * x[8] + 2.0).recip() * 0.5
            - (-x[9]) * x[10] * x[11]
    }

    #[test]
    fn jet_valor_gradiente_y_hessiano_contra_diferencias_finitas() {
        let mut rng = Lcg(7);
        for _ in 0..20 {
            let x0: [f64; 12] = std::array::from_fn(|_| rng.next());
            let e = fd_max_err(&funcion_de_prueba, &x0, 1e-5);
            assert!(e < 1e-6, "error relativo {e:e} en {x0:?}");
        }
    }

    #[test]
    fn jet_valor_coincide_con_la_evaluacion_escalar() {
        let x0 = [0.3, 0.7, -0.2, 0.4, 0.1, 0.9, -0.5, 0.2, 0.6, 0.8, -0.3, 0.5];
        let j = funcion_de_prueba(&vars(&x0));
        let k: [Jet; 12] = std::array::from_fn(|i| Jet::constant(x0[i]));
        assert_eq!(j.v, funcion_de_prueba(&k).v);
        let esperado = ((x0[0] * x0[1] + x0[2] * x0[2] + 3.0).sqrt() * (x0[3] * x0[3] + 1.0).ln())
            / (x0[4] + 5.0)
            - x0[5] * x0[6]
            + 0.5 / (x0[7] * x0[8] + 2.0)
            + x0[9] * x0[10] * x0[11];
        assert!((j.v - esperado).abs() < 1e-14, "{} vs {esperado}", j.v);
    }

    // ---- Distancias por región (2.2) ----

    use crate::ccd::{point_triangle_gap, segment_segment_gap};

    fn pts(c: [[f64; 3]; 4]) -> [Point3<f64>; 4] {
        std::array::from_fn(|n| Point3::new(c[n][0], c[n][1], c[n][2]))
    }

    fn plano12(c: [[f64; 3]; 4]) -> [f64; 12] {
        std::array::from_fn(|i| c[i / 3][i % 3])
    }

    fn en_v3(v: &[Jet; 12]) -> [V3; 4] {
        std::array::from_fn(|n| [v[3 * n], v[3 * n + 1], v[3 * n + 2]])
    }

    fn pt_d2(v: &[Jet; 12]) -> Jet {
        point_triangle(&en_v3(v)).d2
    }

    fn ee_d2(v: &[Jet; 12]) -> Jet {
        edge_edge(&en_v3(v)).d2
    }

    fn pt(c: [[f64; 3]; 4]) -> PairDistance {
        point_triangle(&pair_vars(&pts(c)))
    }

    fn ee(c: [[f64; 3]; 4]) -> PairDistance {
        edge_edge(&pair_vars(&pts(c)))
    }

    /// Triángulo `(0,0,0) (1,0,0) (0,1,0)` con el punto `p` como primer nodo.
    fn con_p(p: [f64; 3]) -> [[f64; 3]; 4] {
        [p, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
    }

    #[test]
    fn punto_triangulo_valor_y_region_conocidos() {
        let casos = [
            ([0.3, 0.3, 0.2], 0.04, Region::PointPlane),
            ([0.5, -0.3, 0.4], 0.25, Region::PointEdge),
            ([0.8, 0.8, 0.1], 0.19, Region::PointEdge),
            ([-0.3, -0.4, 0.0], 0.25, Region::PointPoint),
            ([1.2, -0.1, 0.0], 0.05, Region::PointPoint),
        ];
        for (p, d2, region) in casos {
            let r = pt(con_p(p));
            assert_eq!(r.region, region, "{p:?}");
            assert!((r.d2.v - d2).abs() < 1e-12, "{p:?}: {} vs {d2}", r.d2.v);
        }
    }

    #[test]
    fn arista_arista_valor_y_region_conocidos() {
        let ab = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let casos = [
            // Se cruzan en proyección: recta-recta.
            ([[0.5, -0.5, 0.3], [0.5, 0.5, 0.3]], 0.09, Region::LineLine),
            // b contra c: punto-punto.
            ([[1.5, 0.2, 0.0], [2.0, 1.0, 0.0]], 0.29, Region::PointPoint),
            // c contra la recta ab: punto-arista.
            ([[0.5, 0.3, 0.1], [0.5, 1.3, 0.1]], 0.10, Region::PointEdge),
            // Paralelas con solape.
            ([[0.2, 0.5, 0.0], [0.7, 0.5, 0.0]], 0.25, Region::Parallel),
            // Colineales sin solape.
            ([[2.0, 0.0, 0.0], [3.0, 0.0, 0.0]], 1.0, Region::Parallel),
        ];
        for (cd, d2, region) in casos {
            let r = ee([ab[0], ab[1], cd[0], cd[1]]);
            assert_eq!(r.region, region, "{cd:?}");
            assert!((r.d2.v - d2).abs() < 1e-12, "{cd:?}: {} vs {d2}", r.d2.v);
        }
    }

    #[test]
    fn la_distancia_coincide_con_la_de_la_ccd_en_configuraciones_al_azar() {
        let mut rng = Lcg(11);
        for _ in 0..3000 {
            let c: [[f64; 3]; 4] = std::array::from_fn(|_| std::array::from_fn(|_| rng.next()));
            let x = pts(c);
            let a = pt(c).d2.v.sqrt();
            let b = point_triangle_gap(&x[0], &x[1], &x[2], &x[3]);
            assert!((a - b).abs() < 1e-9, "PT {c:?}: {a} vs {b}");
            let a = ee(c).d2.v.sqrt();
            let b = segment_segment_gap(&x[0], &x[1], &x[2], &x[3]);
            assert!((a - b).abs() < 1e-9, "EE {c:?}: {a} vs {b}");
        }
    }

    #[test]
    fn punto_triangulo_derivadas_contra_diferencias_finitas_en_cada_region() {
        let mut rng = Lcg(3);
        let bases = [
            [0.3, 0.3, 0.2],
            [0.5, -0.3, 0.4],
            [0.8, 0.8, 0.1],
            [-0.3, -0.4, 0.2],
            [1.2, -0.1, 0.3],
        ];
        for p in bases {
            for _ in 0..10 {
                let mut c = con_p(p);
                for fila in c.iter_mut() {
                    for v in fila.iter_mut() {
                        *v += 0.02 * rng.next();
                    }
                }
                let e = fd_max_err(&pt_d2, &plano12(c), 1e-5);
                assert!(e < 1e-6, "PT {p:?}: error {e:e}");
            }
        }
    }

    #[test]
    fn arista_arista_derivadas_contra_diferencias_finitas_en_cada_region() {
        let mut rng = Lcg(5);
        let ab = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let cds = [
            [[0.5, -0.5, 0.3], [0.5, 0.5, 0.3]],
            [[1.5, 0.2, 0.0], [2.0, 1.0, 0.0]],
            [[0.5, 0.3, 0.1], [0.5, 1.3, 0.1]],
            [[0.2, 0.5, 0.0], [0.7, 0.5, 0.0]],
        ];
        for cd in cds {
            for _ in 0..10 {
                let mut c = [ab[0], ab[1], cd[0], cd[1]];
                for fila in c.iter_mut() {
                    for v in fila.iter_mut() {
                        *v += 0.02 * rng.next();
                    }
                }
                let e = fd_max_err(&ee_d2, &plano12(c), 1e-5);
                assert!(e < 1e-6, "EE {cd:?}: error {e:e}");
            }
        }
    }

    /// Cerca de las FRONTERAS entre regiones (a 1e-3, mayor que el paso del FD) las
    /// derivadas siguen siendo exactas; y EN la frontera (a ±1e-12) el valor y el
    /// gradiente son continuos y nada es NaN (la distancia² es C¹: solo el
    /// Hessiano salta).
    #[test]
    fn derivadas_cerca_y_en_las_fronteras_de_region() {
        for y in [-1e-3, 1e-3] {
            let e = fd_max_err(&pt_d2, &plano12(con_p([0.5, y, 0.2])), 1e-5);
            assert!(e < 1e-6, "frontera PE/plano y={y}: {e:e}");
        }
        for x in [-1e-3, 1e-3] {
            let e = fd_max_err(&pt_d2, &plano12(con_p([x, -0.3, 0.2])), 1e-5);
            assert!(e < 1e-6, "frontera PP/PE x={x}: {e:e}");
        }
        let (menos, mas) = (pt(con_p([0.5, -1e-12, 0.2])), pt(con_p([0.5, 1e-12, 0.2])));
        assert_ne!(menos.region, mas.region, "la prueba debe cruzar la frontera");
        assert!((menos.d2.v - mas.d2.v).abs() < 1e-12);
        assert!((menos.d2.g - mas.d2.g).amax() < 1e-9);
        for j in [menos.d2, mas.d2] {
            assert!(j.g.iter().chain(j.h.iter()).all(|c| c.is_finite()));
        }
        // Arista-arista: frontera recta-recta / punto-arista (t = 0 de cd).
        for dy in [-1e-3, 1e-3] {
            let c = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, dy, 0.3], [0.5, 1.0, 0.3]];
            let e = fd_max_err(&ee_d2, &plano12(c), 1e-5);
            assert!(e < 1e-6, "frontera EE dy={dy}: {e:e}");
        }
    }

    /// Casi paralelas (por encima del umbral de «paralelas») y paralelas exactas:
    /// siempre finito; el valor sigue siendo la distancia de la CCD.
    #[test]
    fn aristas_casi_paralelas_y_colineales_sin_nan() {
        for ang in [1e-1, 1e-3, 1e-6, 1e-9, 1e-11, 0.0] {
            let c =
                [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.2, 0.5, 0.0], [0.7, 0.5 + 0.5 * ang, 0.0]];
            let r = ee(c);
            assert!(r.d2.v.is_finite(), "ang={ang}");
            assert!(r.d2.g.iter().chain(r.d2.h.iter()).all(|v| v.is_finite()), "ang={ang}");
            let x = pts(c);
            let gap = segment_segment_gap(&x[0], &x[1], &x[2], &x[3]);
            assert!((r.d2.v.sqrt() - gap).abs() < 1e-9, "ang={ang}");
        }
        // Colineales y solapadas: distancia 0, sin NaN.
        let r = ee([[0.0; 3], [1.0, 0.0, 0.0], [0.5, 0.0, 0.0], [2.0, 0.0, 0.0]]);
        assert!(r.d2.v.abs() < 1e-24 && r.d2.g.iter().all(|v| v.is_finite()));
        // Con ángulo moderado el FD sigue valiendo (paso más fino por la curvatura).
        let c = [[0.0; 3], [1.0, 0.0, 0.0], [0.2, 0.5, 0.0], [0.7, 0.5 + 0.5e-2, 0.0]];
        let e = fd_max_err(&ee_d2, &plano12(c), 1e-6);
        assert!(e < 1e-5, "casi paralelas: {e:e}");
    }

    #[test]
    fn jet_constante_no_tiene_derivadas() {
        let c = Jet::constant(2.5);
        assert_eq!(c.g.amax(), 0.0);
        assert_eq!(c.h.amax(), 0.0);
    }
}
