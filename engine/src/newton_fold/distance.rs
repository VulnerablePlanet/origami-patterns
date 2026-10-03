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
use nalgebra::SVector;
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

    #[test]
    fn jet_constante_no_tiene_derivadas() {
        let c = Jet::constant(2.5);
        assert_eq!(c.g.amax(), 0.0);
        assert_eq!(c.h.amax(), 0.0);
    }
}
