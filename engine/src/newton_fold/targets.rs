//! Calendario de objetivos por pliegue (cambio `modelo-energia-plegado`, F1).
//!
//! El objetivo UNIFORME del Newton (`directed_fold_target`: cada pliegue busca
//! `signo · π · progreso`) es el que lo deja atrapado en un mínimo local: en el
//! waterbomb 3×3 da 0.372 / 7.26 %, y en el Miura 4×4 forzado a física 0.969 /
//! 1.43 %. Un camino RÍGIDO (el que ya calcula el visor) sabe en cada fotograma
//! qué ángulo lleva CADA pliegue, y esos ángulos no son uniformes: en el Miura
//! 4×4 a mitad de recorrido van de 0.311π a 0.495π. Un [`TargetSchedule`] los
//! guarda por pliegue y fotograma, y el término de bisagra los toma como
//! objetivo en lugar del uniforme.
//!
//! Correspondencia rígido ↔ física: NO hay mapa crease → bisagra. Los fotogramas
//! de la trayectoria rígida son posiciones del MISMO patrón, con los mismos
//! índices de vértice, y las bisagras son las de la sesión (`session.hinges`):
//! el ángulo de cada bisagra se MIDE sobre cada fotograma con `dihedral_angle`.

use crate::physics::{dihedral_angle, dihedral_toward, Hinge, HingeKind, FOLD_CLOSED_EPS};
use nalgebra::Point3;
use std::f64::consts::PI;
use std::fmt;

use super::energy::wrap_pi;

/// Factor sobre `k_fold` con un calendario puesto. MEDIDO (Miura 4×4 forzado a
/// física, 120 muestras): ×1 da 0.926 / 0.62 %, ×10 da 0.996 / 0.45 %, ×100 da
/// 1.000 / 0.39 %; el uniforme da 0.961 / 1.37 %. Se elige ×10 y no ×100: ×100
/// iguala `k_fold` con `k_stretch` y rompe la jerarquía (la isometría gana
/// siempre). Va DENTRO del calendario y no como parámetro suelto porque con
/// objetivo UNIFORME ×10 es dañino (waterbomb 3×3: 0.32 / 23 %).
pub const SCHEDULE_K_FOLD_SCALE: f64 = 10.0;

/// Fracción del pliegue más cerrado por debajo de la cual el signo del ángulo
/// final es ruido y no se exige que coincida con el dibujado. Es el mismo 3 %
/// que usa `rigid_trajectory_folds_it` para decidir si una trayectoria rígida
/// «pliega» el patrón.
pub const SIGN_NOISE_SHARE: f64 = 0.03;

/// Por qué un calendario no es válido.
#[derive(Debug, Clone, PartialEq)]
pub enum ScheduleError {
    /// Hacen falta al menos dos fotogramas para interpolar.
    TooFewFrames { got: usize },
    /// Un fotograma no tiene los mismos nodos que el primero.
    FrameLength { frame: usize, expected: usize, got: usize },
    /// Una bisagra apunta a un vértice que los fotogramas no tienen.
    HingeOutOfRange { hinge: usize, node: usize, len: usize },
    /// Un fotograma trae coordenadas no finitas.
    NonFinite { frame: usize },
    /// Un pliegue acaba cerrado hacia el lado CONTRARIO al dibujado.
    WrongSign { hinge: usize, final_angle: f64, target: f64 },
    /// El calendario es de otro número de bisagras que el de la sesión.
    HingeCount { expected: usize, got: usize },
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooFewFrames { got } => write!(f, "faltan fotogramas: {got} (mínimo 2)"),
            Self::FrameLength { frame, expected, got } => {
                write!(f, "el fotograma {frame} tiene {got} nodos y se esperaban {expected}")
            }
            Self::HingeOutOfRange { hinge, node, len } => {
                write!(f, "la bisagra {hinge} usa el nodo {node} y los fotogramas tienen {len}")
            }
            Self::NonFinite { frame } => write!(f, "el fotograma {frame} no es finito"),
            Self::WrongSign { hinge, final_angle, target } => write!(
                f,
                "la bisagra {hinge} acaba en {final_angle:.4} rad y el dibujo pide {target:.4}"
            ),
            Self::HingeCount { expected, got } => {
                write!(f, "el calendario es de {got} bisagras y la sesión tiene {expected}")
            }
        }
    }
}

impl std::error::Error for ScheduleError {}

/// Ángulos objetivo por bisagra y fotograma, DESENVUELTOS (continuos: sin los
/// saltos de `2π` de `atan2`).
#[derive(Debug, Clone, PartialEq)]
pub struct TargetSchedule {
    n_hinges: usize,
    n_frames: usize,
    /// Fotograma-mayor: `angles[k * n_hinges + h]`. Las bisagras que no se
    /// calendarizan (`Bending`, o `Fold` con objetivo 0) valen 0.
    angles: Vec<f64>,
    k_fold_scale: f64,
}

impl TargetSchedule {
    /// Calendario a partir de los fotogramas de un recorrido factible (p. ej. el
    /// rígido). Por bisagra `Fold` con objetivo ≠ 0: `θ₀` es el diedro crudo del
    /// fotograma 0 y `θ_k = θ_{k−1} + wrap_π(crudo_k − θ_{k−1})` (continuo).
    /// EXCEPCIÓN: con `|crudo_k| ≥ π − FOLD_CLOSED_EPS` el signo de `atan2` es
    /// ruido y se toma `dihedral_toward(crudo, signo del objetivo)`.
    pub fn from_frames(
        frames: &[Vec<Point3<f64>>],
        hinges: &[Hinge],
    ) -> Result<Self, ScheduleError> {
        if frames.len() < 2 {
            return Err(ScheduleError::TooFewFrames { got: frames.len() });
        }
        let len = frames[0].len();
        for (k, f) in frames.iter().enumerate() {
            if f.len() != len {
                return Err(ScheduleError::FrameLength { frame: k, expected: len, got: f.len() });
            }
            if f.iter().any(|p| !p.coords.iter().all(|c| c.is_finite())) {
                return Err(ScheduleError::NonFinite { frame: k });
            }
        }
        for (idx, h) in hinges.iter().enumerate() {
            if let Some(&node) = [h.i, h.j, h.flap_a, h.flap_b].iter().find(|&&n| n >= len) {
                return Err(ScheduleError::HingeOutOfRange { hinge: idx, node, len });
            }
        }
        let (n_hinges, n_frames) = (hinges.len(), frames.len());
        let mut angles = vec![0.0; n_hinges * n_frames];
        for (idx, h) in hinges.iter().enumerate() {
            if h.kind != HingeKind::Fold || h.target_angle == 0.0 {
                continue;
            }
            let signo = h.target_angle.signum();
            let mut prev = 0.0;
            for (k, f) in frames.iter().enumerate() {
                let crudo = dihedral_angle(f, h.i, h.j, h.flap_a, h.flap_b);
                let theta = if k == 0 {
                    crudo
                } else if crudo.abs() >= PI - FOLD_CLOSED_EPS {
                    dihedral_toward(crudo, signo)
                } else {
                    prev + wrap_pi(crudo - prev)
                };
                angles[k * n_hinges + idx] = theta;
                prev = theta;
            }
        }
        // El signo final debe ser el dibujado, salvo en pliegues casi planos.
        let final_angle = |idx: usize| angles[(n_frames - 1) * n_hinges + idx];
        let mayor = (0..n_hinges).map(|i| final_angle(i).abs()).fold(0.0_f64, f64::max);
        for (idx, h) in hinges.iter().enumerate() {
            if h.kind != HingeKind::Fold || h.target_angle == 0.0 {
                continue;
            }
            let fin = final_angle(idx);
            if fin.abs() >= SIGN_NOISE_SHARE * mayor && fin.signum() != h.target_angle.signum() {
                return Err(ScheduleError::WrongSign {
                    hinge: idx,
                    final_angle: fin,
                    target: h.target_angle,
                });
            }
        }
        Ok(Self { n_hinges, n_frames, angles, k_fold_scale: SCHEDULE_K_FOLD_SCALE })
    }

    pub fn n_hinges(&self) -> usize {
        self.n_hinges
    }

    pub fn n_frames(&self) -> usize {
        self.n_frames
    }

    /// Factor sobre `k_fold` de las bisagras `Fold` con este calendario.
    pub fn k_fold_scale(&self) -> f64 {
        self.k_fold_scale
    }

    /// El mismo calendario con otro factor sobre `k_fold` (CONTROLES del
    /// experimento de contacto: `1.0` = la rigidez de pliegue sin subir).
    pub fn with_k_fold_scale(mut self, scale: f64) -> Self {
        self.k_fold_scale = scale;
        self
    }

    /// Objetivo de la bisagra `hinge` al mando `progress ∈ [0, 1]`: interpolación
    /// lineal entre los dos fotogramas vecinos.
    pub fn at(&self, hinge: usize, progress: f64) -> f64 {
        let p = if progress.is_finite() { progress.clamp(0.0, 1.0) } else { 0.0 };
        let x = p * (self.n_frames - 1) as f64;
        let lo = (x.floor() as usize).min(self.n_frames - 2);
        let t = x - lo as f64;
        let a = self.angles[lo * self.n_hinges + hinge];
        let b = self.angles[(lo + 1) * self.n_hinges + hinge];
        a + (b - a) * t
    }
}

/// Qué objetivo persigue cada pliegue en el Newton.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum FoldTargets {
    /// El de siempre: `directed_fold_target` (uniforme). Por defecto.
    #[default]
    Uniform,
    /// Calendario por pliegue (y `k_fold` ×[`SCHEDULE_K_FOLD_SCALE`]).
    Schedule(TargetSchedule),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cp::CreasePattern;
    use crate::physics::{Material, PhysicsParams, PhysicsSession};

    const MIURA_4X4: &str = include_str!("../../tests/fixtures/miura_4x4.json");

    /// Cuatro nodos `[i, j, k, l]` con el flap `l` plegado `phi` (misma
    /// construcción que los tests del Hessiano diédrico).
    fn cuatro_nodos(phi: f64) -> Vec<Point3<f64>> {
        let (c, s) = (phi.cos(), phi.sin());
        vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.2, 0.0, 0.0),
            Point3::new(0.7, 0.9, 0.0),
            Point3::new(0.6, -0.9 * c, 0.9 * s),
        ]
    }

    fn bisagra(target: f64, kind: HingeKind) -> Hinge {
        Hinge { i: 0, j: 1, flap_a: 2, flap_b: 3, rest_angle: target, target_angle: target, kind }
    }

    fn frames_de(phis: &[f64]) -> Vec<Vec<Point3<f64>>> {
        phis.iter().map(|&p| cuatro_nodos(p)).collect()
    }

    /// Signo con el que la construcción de `cuatro_nodos` mide un `phi` pequeño
    /// positivo (el convenio del diedro lo decide `dihedral_angle`).
    fn signo_de_la_construccion() -> f64 {
        dihedral_angle(&cuatro_nodos(0.5), 0, 1, 2, 3).signum()
    }

    fn miura() -> PhysicsSession {
        let cp = CreasePattern::from_json_str(MIURA_4X4).unwrap();
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap()
    }

    #[test]
    fn miura_4x4_calendario_desde_el_camino_rigido() {
        let s = miura();
        let frames = s.trajectory.as_ref().expect("camino rígido").frame_data();
        assert_eq!(frames.len(), 101, "el Miura 4×4 rígido trae 101 fotogramas");
        let sch = TargetSchedule::from_frames(frames, &s.hinges).expect("valida");
        assert_eq!((sch.n_hinges(), sch.n_frames()), (s.hinges.len(), 101));
        assert_eq!(sch.k_fold_scale(), SCHEDULE_K_FOLD_SCALE);
        let folds: Vec<usize> = (0..s.hinges.len())
            .filter(|&h| s.hinges[h].kind == HingeKind::Fold && s.hinges[h].target_angle != 0.0)
            .collect();
        assert!(!folds.is_empty());
        // p = 0: plano.
        for &h in &folds {
            assert!(sch.at(h, 0.0).abs() < 1e-9, "p=0 en {h}: {}", sch.at(h, 0.0));
        }
        // p = 0.5: difiere entre pliegues (medido 0.311π..0.495π).
        let medios: Vec<f64> = folds.iter().map(|&h| sch.at(h, 0.5).abs() / PI).collect();
        let (lo, hi) = medios.iter().fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(hi - lo > 0.05, "el calendario debe ser NO uniforme: {lo:.3}..{hi:.3}");
        assert!(lo > 0.2 && hi < 0.6, "rango fuera de lo medido: {lo:.3}..{hi:.3}");
        // Continuo: ningún salto de rama entre fotogramas vecinos.
        for &h in &folds {
            for k in 1..101 {
                let d = sch.at(h, k as f64 / 100.0) - sch.at(h, (k - 1) as f64 / 100.0);
                assert!(d.abs() < PI, "salto {d} en la bisagra {h}, fotograma {k}");
            }
        }
        // p = 1: el último fotograma, sin llegar a π (medido ≤ 0.99π).
        let ultimo = frames.last().unwrap();
        for &h in &folds {
            let hg = &s.hinges[h];
            let real = dihedral_angle(ultimo, hg.i, hg.j, hg.flap_a, hg.flap_b);
            assert!((sch.at(h, 1.0) - real).abs() < 1e-9, "p=1 en {h}");
            assert!(sch.at(h, 1.0).abs() <= 0.99 * PI + 1e-9);
            assert_eq!(sch.at(h, 1.0).signum(), hg.target_angle.signum(), "signo en {h}");
        }
    }

    #[test]
    fn at_interpola_lineal_y_acota_el_mando() {
        let s = signo_de_la_construccion();
        let sch = TargetSchedule::from_frames(
            &frames_de(&[0.0, 0.4, 1.2]),
            &[bisagra(s * 0.99 * PI, HingeKind::Fold)],
        )
        .unwrap();
        let a = |p: f64| sch.at(0, p);
        assert!((a(0.5) - s * 0.4).abs() < 1e-9, "mitad = fotograma central");
        assert!((a(0.25) - s * 0.2).abs() < 1e-9, "cuarto = media de 0 y 0.4");
        assert!((a(0.75) - s * 0.8).abs() < 1e-9);
        assert_eq!(a(-3.0), a(0.0));
        assert_eq!(a(7.0), a(1.0));
        assert_eq!(a(f64::NAN), a(0.0), "un mando NaN no contamina");
    }

    #[test]
    fn desenvuelve_el_salto_de_rama() {
        let s = signo_de_la_construccion();
        // 3.3 > π: el diedro CRUDO salta de signo, el calendario no.
        let phis = [0.5, 2.0, 3.0, 3.3];
        let sch = TargetSchedule::from_frames(
            &frames_de(&phis),
            &[bisagra(s * 0.99 * PI, HingeKind::Fold)],
        )
        .unwrap();
        let crudo_final = dihedral_angle(&cuatro_nodos(3.3), 0, 1, 2, 3);
        assert_eq!(crudo_final.signum(), -s, "el crudo SÍ salta de rama");
        assert!((sch.at(0, 1.0) - s * 3.3).abs() < 1e-9, "desenvuelto: {}", sch.at(0, 1.0));
        for k in 1..phis.len() {
            let d = sch.at(0, k as f64 / 3.0) - sch.at(0, (k - 1) as f64 / 3.0);
            assert!(d.abs() < PI);
        }
    }

    #[test]
    fn excepcion_en_pi_exacto_va_hacia_el_signo_del_objetivo() {
        let crudo = dihedral_angle(&cuatro_nodos(PI), 0, 1, 2, 3);
        assert!(crudo.abs() >= PI - FOLD_CLOSED_EPS, "{crudo}");
        for signo in [1.0, -1.0] {
            let sch = TargetSchedule::from_frames(
                &frames_de(&[0.0, 1.5, PI]),
                &[bisagra(signo * PI, HingeKind::Fold)],
            )
            .unwrap();
            assert!((sch.at(0, 1.0) - signo * PI).abs() < 1e-9, "signo {signo}");
        }
    }

    #[test]
    fn solo_calendariza_los_fold_con_objetivo() {
        let s = signo_de_la_construccion();
        let hs = [
            bisagra(s * 0.99 * PI, HingeKind::Fold),
            bisagra(0.0, HingeKind::Fold),
            bisagra(0.3, HingeKind::Bending),
        ];
        let sch = TargetSchedule::from_frames(&frames_de(&[0.0, 1.0, 2.0]), &hs).unwrap();
        assert_eq!(sch.n_hinges(), 3);
        assert!((sch.at(0, 1.0) - s * 2.0).abs() < 1e-9);
        assert_eq!(sch.at(1, 1.0), 0.0);
        assert_eq!(sch.at(2, 1.0), 0.0);
    }

    #[test]
    fn errores_de_validacion() {
        let s = signo_de_la_construccion();
        let h = [bisagra(s * 0.99 * PI, HingeKind::Fold)];
        // Menos de 2 fotogramas.
        assert_eq!(
            TargetSchedule::from_frames(&frames_de(&[1.0]), &h),
            Err(ScheduleError::TooFewFrames { got: 1 })
        );
        assert_eq!(
            TargetSchedule::from_frames(&[], &h),
            Err(ScheduleError::TooFewFrames { got: 0 })
        );
        // Longitud de fotograma distinta.
        let mut f = frames_de(&[0.0, 1.0, 2.0]);
        f[2].pop();
        assert_eq!(
            TargetSchedule::from_frames(&f, &h),
            Err(ScheduleError::FrameLength { frame: 2, expected: 4, got: 3 })
        );
        // Bisagra fuera de rango.
        let fuera = [Hinge { flap_b: 9, ..h[0] }];
        assert!(matches!(
            TargetSchedule::from_frames(&frames_de(&[0.0, 1.0]), &fuera),
            Err(ScheduleError::HingeOutOfRange { hinge: 0, node: 9, len: 4 })
        ));
        // No finito.
        let mut f = frames_de(&[0.0, 1.0, 2.0]);
        f[1][2].x = f64::NAN;
        assert_eq!(TargetSchedule::from_frames(&f, &h), Err(ScheduleError::NonFinite { frame: 1 }));
        // Signo final contrario al dibujado.
        let contraria = [bisagra(-s * 0.99 * PI, HingeKind::Fold)];
        assert!(matches!(
            TargetSchedule::from_frames(&frames_de(&[0.0, 1.0, 2.0]), &contraria),
            Err(ScheduleError::WrongSign { hinge: 0, .. })
        ));
    }

    #[test]
    fn el_signo_contrario_de_un_pliegue_casi_plano_es_ruido() {
        let s = signo_de_la_construccion();
        // Bisagra 0 a 2.0 rad; bisagra 1 (nodo 4 en lugar del 3) a 0.01 rad
        // (< 3 % de 2.0) con el signo CONTRARIO al dibujado: tolerada.
        let nodos = |phi: f64, eps: f64| {
            let mut v = cuatro_nodos(phi);
            let (c, sn) = (eps.cos(), eps.sin());
            v.push(Point3::new(0.6, -0.9 * c, 0.9 * sn));
            v
        };
        let hs = |t1: f64| {
            [
                bisagra(s * 0.99 * PI, HingeKind::Fold),
                Hinge { flap_b: 4, ..bisagra(t1, HingeKind::Fold) },
            ]
        };
        let frames: Vec<Vec<Point3<f64>>> =
            [(0.0, 0.0), (1.0, 0.005), (2.0, 0.01)].iter().map(|&(a, b)| nodos(a, b)).collect();
        assert!(TargetSchedule::from_frames(&frames, &hs(-s * 0.99 * PI)).is_ok());
        // Con 0.5 rad ya no es ruido: error.
        let frames: Vec<Vec<Point3<f64>>> =
            [(0.0, 0.0), (1.0, 0.25), (2.0, 0.5)].iter().map(|&(a, b)| nodos(a, b)).collect();
        assert!(matches!(
            TargetSchedule::from_frames(&frames, &hs(-s * 0.99 * PI)),
            Err(ScheduleError::WrongSign { hinge: 1, .. })
        ));
    }

    #[test]
    fn fold_targets_por_defecto_es_uniforme() {
        assert_eq!(FoldTargets::default(), FoldTargets::Uniform);
    }
}
