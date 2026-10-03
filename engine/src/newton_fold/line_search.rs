//! Búsqueda lineal de Newton: Armijo con el paso máximo ACOTADO por el tiempo de
//! impacto de la CCD. Ver el diseño `solver-newton-cuasiestatico`.
//!
//! Por qué la cota va DENTRO de la búsqueda y no a posteriori (como hace
//! `advance_with_ccd` con el XPBD): escalar el paso después de aceptarlo rompe
//! la condición de Armijo que lo aceptó. Aquí `α_max = min(1, toi·seguridad)` es
//! el primer candidato, y Armijo solo puede REDUCIRLO: el trayecto de `x` a
//! `x + α d` es un prefijo del trayecto que la CCD certificó, así que no hace
//! falta volver a consultarla al retroceder.

use crate::ccd::{first_time_of_impact, CcdParams, CcdResult, CollisionMesh};
use nalgebra::{Point3, Vector3};

/// Veredicto de la búsqueda.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineSearchOutcome {
    /// Paso aceptado con este `α`.
    Step { alpha: f64 },
    /// La CCD no puede garantizar el trayecto (`Indeterminate`) o el contacto es
    /// inmediato (`α_max = 0`): `α = 0`, el papel se queda donde estaba. NUNCA
    /// se mueve a un estado dudoso (doctrina del engine).
    Blocked,
    /// Ningún `α` de la secuencia cumple Armijo: la dirección no sirve (o el
    /// Hessiano es malo) y toca amortiguar.
    Exhausted,
}

/// Resultado de [`armijo_toi`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineSearch {
    pub outcome: LineSearchOutcome,
    /// ¿Se recortó `α_max` por un contacto (`toi < 1`)?
    pub toi_limited: bool,
}

/// Armijo con retroceso a la mitad desde `α_max = min(1, toi·safety)`.
///
/// - `phi0`: `Φ(x)`; `slope`: derivada direccional `∇Φ·d` (debe ser negativa).
/// - Acepta el primer `α` con `Φ(x + α d) ≤ Φ(x) + c1·α·slope`; prueba como
///   mucho `max_backtracks + 1` valores (`α_max, α_max/2, …`).
#[allow(clippy::too_many_arguments)]
pub fn armijo_toi(
    x: &[Point3<f64>],
    d: &[Vector3<f64>],
    phi0: f64,
    slope: f64,
    phi: &dyn Fn(&[Point3<f64>]) -> f64,
    mesh: &CollisionMesh,
    ccd: &CcdParams,
    safety: f64,
    c1: f64,
    max_backtracks: usize,
) -> LineSearch {
    let full: Vec<Point3<f64>> = x.iter().zip(d).map(|(p, v)| p + v).collect();
    let (alpha_max, toi_limited) = match first_time_of_impact(mesh, x, &full, ccd) {
        CcdResult::Safe => (1.0, false),
        CcdResult::Collision { toi } => ((toi * safety).clamp(0.0, 1.0), true),
        CcdResult::Indeterminate => {
            return LineSearch { outcome: LineSearchOutcome::Blocked, toi_limited: false };
        }
    };
    if alpha_max <= 0.0 {
        return LineSearch { outcome: LineSearchOutcome::Blocked, toi_limited };
    }
    // Sin descenso garantizado Armijo no tiene sentido (y con `slope >= 0` el
    // criterio aceptaría aumentos).
    if slope.is_nan() || slope >= 0.0 {
        return LineSearch { outcome: LineSearchOutcome::Exhausted, toi_limited };
    }
    let mut alpha = alpha_max;
    let mut trial = x.to_vec();
    for _ in 0..=max_backtracks {
        for ((t, p), v) in trial.iter_mut().zip(x).zip(d) {
            *t = p + v * alpha;
        }
        if phi(&trial) <= phi0 + c1 * alpha * slope {
            return LineSearch { outcome: LineSearchOutcome::Step { alpha }, toi_limited };
        }
        alpha *= 0.5;
    }
    LineSearch { outcome: LineSearchOutcome::Exhausted, toi_limited }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ccd::{collision_mesh, self_intersects};
    use crate::cp::{CreasePattern, Face, Vertex};
    use nalgebra::Point2;
    use std::cell::Cell;

    /// Dos triángulos INDEPENDIENTES (no comparten vértice), para que «atraviesa»
    /// tenga sentido (mismo montaje que los tests de `physics`).
    fn dos_papeles() -> CreasePattern {
        let vtx = || Vertex { position: Point2::new(0.0, 0.0), is_boundary: true };
        CreasePattern {
            vertices: (0..6).map(|_| vtx()).collect(),
            creases: vec![],
            faces: vec![Face { vertices: vec![0, 1, 2] }, Face { vertices: vec![3, 4, 5] }],
        }
    }

    /// El segundo papel flota a `z = 1` sobre el primero.
    fn separados() -> Vec<Point3<f64>> {
        vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(2.0, 0.0, 0.0),
            Point3::new(0.0, 2.0, 0.0),
            Point3::new(0.2, 0.2, 1.0),
            Point3::new(1.2, 0.2, 1.0),
            Point3::new(0.2, 1.2, 1.0),
        ]
    }

    /// Dirección que baja el segundo papel `dz` (el primero queda quieto).
    fn bajar(dz: f64) -> Vec<Vector3<f64>> {
        let mut d = vec![Vector3::zeros(); 6];
        for v in d.iter_mut().skip(3) {
            *v = Vector3::new(0.0, 0.0, -dz);
        }
        d
    }

    /// `Φ = ½ Σ |x − objetivo|²` con el objetivo `dz` por debajo del segundo papel
    /// (el mínimo está al otro lado del primer papel: hay que cruzarlo).
    fn cuadratica(x0: &[Point3<f64>], dz: f64) -> impl Fn(&[Point3<f64>]) -> f64 {
        let objetivo: Vec<Point3<f64>> = x0
            .iter()
            .enumerate()
            .map(|(i, p)| if i >= 3 { Point3::new(p.x, p.y, p.z - dz) } else { *p })
            .collect();
        move |x: &[Point3<f64>]| {
            0.5 * x.iter().zip(&objetivo).map(|(a, b)| (a - b).norm_squared()).sum::<f64>()
        }
    }

    /// N3 CCD: el paso completo ATRAVESARÍA el primer papel (TOI < 1): el `α`
    /// aceptado está acotado por `toi·seguridad` y el resultado no penetra.
    #[test]
    fn alpha_queda_acotado_por_el_toi_y_no_penetra() {
        let mesh = collision_mesh(&dos_papeles());
        let x = separados();
        let (dz, safety) = (2.0, 0.9);
        let d = bajar(dz);
        let phi = cuadratica(&x, dz);
        let slope = -(0..6).map(|i| d[i].norm_squared()).sum::<f64>();
        // TOI real del trayecto completo, medido aparte con la CCD.
        let full: Vec<_> = x.iter().zip(&d).map(|(p, v)| p + v).collect();
        let CcdResult::Collision { toi } =
            first_time_of_impact(&mesh, &x, &full, &CcdParams::default())
        else {
            panic!("el montaje debe colisionar");
        };
        assert!(toi < 1.0);

        let r =
            armijo_toi(&x, &d, phi(&x), slope, &phi, &mesh, &CcdParams::default(), safety, 1e-4, 8);
        assert!(r.toi_limited);
        let LineSearchOutcome::Step { alpha } = r.outcome else {
            panic!("debía aceptar un paso acotado, salió {:?}", r.outcome);
        };
        assert!(alpha > 0.0 && alpha <= toi * safety + 1e-12, "alpha {alpha} toi {toi}");
        let nuevo: Vec<_> = x.iter().zip(&d).map(|(p, v)| p + v * alpha).collect();
        assert!(!self_intersects(&mesh, &nuevo), "el paso aceptado penetra");
    }

    /// Armijo: una dirección que sobrepasa el mínimo (3× el paso exacto) rechaza
    /// `α = 1` y retrocede a la mitad, y `Φ` baja.
    #[test]
    fn armijo_retrocede_cuando_el_paso_completo_sobrepasa() {
        let mesh = collision_mesh(&dos_papeles());
        let x = separados();
        // Mínimo a 0.2 por debajo; la dirección pide 0.6 (3×): sin colisión.
        let phi = cuadratica(&x, 0.2);
        let d = bajar(0.6);
        // ∇Φ = x − objetivo = (0, 0, +0.2) en el segundo papel.
        let slope: f64 = 3.0 * 0.2 * (-0.6);
        let r =
            armijo_toi(&x, &d, phi(&x), slope, &phi, &mesh, &CcdParams::default(), 0.9, 1e-4, 8);
        let LineSearchOutcome::Step { alpha } = r.outcome else { panic!("{:?}", r.outcome) };
        assert!(!r.toi_limited);
        assert_eq!(alpha, 0.5, "α=1 sobrepasa (Φ sube); α=0.5 vuelve al valor inicial y baja");
        let nuevo: Vec<_> = x.iter().zip(&d).map(|(p, v)| p + v * alpha).collect();
        assert!(phi(&nuevo) < phi(&x));
    }

    /// Si ningún `α` cumple Armijo, `Exhausted` tras EXACTAMENTE
    /// `max_backtracks + 1` evaluaciones (tope duro, nunca bucle abierto).
    #[test]
    fn armijo_agota_los_retrocesos_si_la_direccion_sube() {
        let mesh = collision_mesh(&dos_papeles());
        let x = separados();
        let d = bajar(0.001);
        let evals = Cell::new(0usize);
        // Φ crece con cualquier movimiento: la «pendiente» -1 es mentira.
        let phi = |y: &[Point3<f64>]| {
            evals.set(evals.get() + 1);
            5.0 + (1.0 - y[3].z)
        };
        let r = armijo_toi(&x, &d, phi(&x), -1.0, &phi, &mesh, &CcdParams::default(), 0.9, 1e-4, 8);
        assert_eq!(r.outcome, LineSearchOutcome::Exhausted);
        assert_eq!(evals.get(), 1 + 9, "1 de phi0 + 9 candidatos");
    }

    /// `Indeterminate` de la CCD → `Blocked` (α = 0): jamás se mueve a ciegas.
    #[test]
    fn ccd_indeterminada_bloquea_el_paso() {
        let mesh = collision_mesh(&dos_papeles());
        let x = separados();
        let d = bajar(2.0);
        let phi = cuadratica(&x, 2.0);
        let sin_presupuesto = CcdParams { max_iterations: 1, ..CcdParams::default() };
        let full: Vec<_> = x.iter().zip(&d).map(|(p, v)| p + v).collect();
        assert_eq!(
            first_time_of_impact(&mesh, &x, &full, &sin_presupuesto),
            CcdResult::Indeterminate,
            "el montaje debe agotar el presupuesto para que el test signifique algo"
        );
        let r = armijo_toi(&x, &d, phi(&x), -8.0, &phi, &mesh, &sin_presupuesto, 0.9, 1e-4, 8);
        assert_eq!(r.outcome, LineSearchOutcome::Blocked);
    }
}
