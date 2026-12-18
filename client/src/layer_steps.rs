//! El sombreado por capas avanza pliegue a pliegue (cambio `capas-por-pliegue`). Puro: sin ECS ni
//! assets. De la cuenta de capas de cada HITO de la pista (un estado plano certificado) y de la
//! posición de la barra, qué se enseña.
//!
//! La política: entre dos hitos se ve la cuenta del hito ANTERIOR (el pliegue en curso todavía no
//! ha puesto sus capas) y, en una ventana corta al FINAL del tramo ([`STEP_FADE`]), se pasa a la
//! del siguiente, de modo que en el hito se ve su cuenta exacta.

/// Fracción FINAL de cada tramo en la que se pasa del escalón anterior al siguiente.
pub const STEP_FADE: f64 = 0.15;

/// La cuenta de capas de cada triángulo de la pista en un hito y su posición en la barra.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerStep {
    pub u: f64,
    pub counts: Vec<u32>,
}

/// Los escalones de una pista, ordenados por `u` (el primero, el fotograma 0; el último, u = 1) y
/// el mayor número de capas de todos ellos (el de la leyenda).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayerSteps {
    steps: Vec<LayerStep>,
    max: u32,
}

/// Qué se enseña con la barra en `bar`: el escalón `from`, el `to` y cuánto de `to` (0..=1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepBlend {
    pub from: usize,
    pub to: usize,
    pub alpha: f32,
}

/// La mezcla en `bar` para los escalones en `us` (ordenados, creciente). Pura.
pub fn blend_at(us: &[f64], bar: f64) -> StepBlend {
    let bar = if bar.is_finite() { bar.clamp(0.0, 1.0) } else { 0.0 };
    let Some(&first) = us.first() else { return StepBlend { from: 0, to: 0, alpha: 0.0 } };
    if bar <= first {
        return StepBlend { from: 0, to: 0, alpha: 0.0 };
    }
    // Primer escalón con `u >= bar`: el tramo es el que acaba en él.
    let to = us.partition_point(|&u| u < bar);
    if to >= us.len() {
        let last = us.len() - 1;
        return StepBlend { from: last, to: last, alpha: 0.0 };
    }
    let from = to - 1;
    let length = us[to] - us[from];
    let alpha = if length <= 0.0 || bar >= us[to] {
        1.0
    } else {
        let start = us[to] - STEP_FADE * length;
        if bar < start {
            0.0
        } else {
            let t = ((bar - start) / (STEP_FADE * length)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }
    };
    StepBlend { from, to, alpha: alpha as f32 }
}

impl LayerSteps {
    /// Los escalones ya ordenados por `u`.
    pub fn new(steps: Vec<LayerStep>) -> LayerSteps {
        let max = steps.iter().flat_map(|s| s.counts.iter().copied()).max().unwrap_or(0);
        LayerSteps { steps, max }
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn blend(&self, bar: f64) -> StepBlend {
        let us: Vec<f64> = self.steps.iter().map(|s| s.u).collect();
        blend_at(&us, bar)
    }

    /// Capas (fraccionarias en la ventana) del triángulo `tri`: «Densidad de capas».
    pub fn shown(&self, tri: usize, b: StepBlend) -> f32 {
        let (from, to, w) = self.pair(tri, b);
        (1.0 - w) * from.max(1) as f32 + w * to.max(1) as f32
    }

    /// Las dos cuentas y el peso: «Número de capas por color».
    pub fn pair(&self, tri: usize, b: StepBlend) -> (u32, u32, f32) {
        let at = |i: usize| self.steps.get(i).and_then(|s| s.counts.get(tri)).copied().unwrap_or(0);
        (at(b.from), at(b.to), b.alpha)
    }

    pub fn max(&self) -> u32 {
        self.max
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Escalones de un triángulo con las cuentas dadas en las `u` dadas.
    fn steps(us: &[f64], counts: &[u32]) -> LayerSteps {
        LayerSteps::new(
            us.iter().zip(counts).map(|(&u, &c)| LayerStep { u, counts: vec![c] }).collect(),
        )
    }

    fn shown(s: &LayerSteps, bar: f64) -> f32 {
        s.shown(0, s.blend(bar))
    }

    const US: [f64; 3] = [0.0, 0.4, 1.0];
    const COUNTS: [u32; 3] = [1, 2, 4];

    #[test]
    fn entre_hitos_se_ve_la_cuenta_del_hito_anterior() {
        let s = steps(&US, &COUNTS);
        assert_eq!(shown(&s, 0.6), 2.0);
        assert_eq!(shown(&s, 0.2), 1.0);
    }

    #[test]
    fn en_el_hito_se_ve_su_cuenta_exacta() {
        let s = steps(&US, &COUNTS);
        assert_eq!(shown(&s, 0.4), 2.0);
        assert_eq!(shown(&s, 1.0), 4.0);
        assert_eq!(shown(&s, 0.0), 1.0);
    }

    #[test]
    fn la_cuenta_final_no_se_adelanta() {
        let s = steps(&US, &COUNTS);
        let end = 1.0 - STEP_FADE * 0.6;
        let mut bar = 0.0;
        while bar <= end {
            assert!(shown(&s, bar) <= 2.0 + 1e-6, "barra {bar}");
            bar += 0.001;
        }
    }

    #[test]
    fn la_ventana_va_al_final_del_tramo_y_es_continua_y_monotona() {
        let s = steps(&US, &COUNTS);
        let mut prev = shown(&s, 0.91);
        let mut bar = 0.91_f64;
        for _ in 0..90 {
            bar += 0.001;
            let v = shown(&s, bar.min(1.0));
            assert!(v >= prev - 1e-6, "no monótona en {bar}");
            assert!(v - prev < 0.2, "salto en {bar}");
            prev = v;
        }
        assert_eq!(prev, 4.0);
        assert!(shown(&s, 0.95) > 2.0 && shown(&s, 0.95) < 4.0);
    }

    #[test]
    fn un_tramo_degenerado_no_da_nan() {
        let s = steps(&[0.0, 0.5, 0.5, 1.0], &[1, 2, 3, 4]);
        for i in 0..=100 {
            let v = shown(&s, f64::from(i) / 100.0);
            assert!(v.is_finite(), "barra {i}");
        }
        assert_eq!(shown(&s, 1.0), 4.0);
    }

    #[test]
    fn una_barra_no_finita_es_cero_y_una_fuera_de_rango_se_acota() {
        let s = steps(&US, &COUNTS);
        assert_eq!(s.blend(f64::NAN), s.blend(0.0));
        assert_eq!(s.blend(f64::INFINITY), s.blend(0.0));
        assert_eq!(s.blend(-3.0), s.blend(0.0));
        assert_eq!(s.blend(7.0), s.blend(1.0));
    }

    #[test]
    fn es_funcion_pura_de_la_barra() {
        let s = steps(&US, &COUNTS);
        let bars: Vec<f64> = (0..=200).map(|i| f64::from(i) / 200.0).collect();
        let fwd: Vec<StepBlend> = bars.iter().map(|&b| s.blend(b)).collect();
        let back: Vec<StepBlend> = bars.iter().rev().map(|&b| s.blend(b)).collect();
        for (a, b) in fwd.iter().zip(back.iter().rev()) {
            assert_eq!((a.from, a.to, a.alpha.to_bits()), (b.from, b.to, b.alpha.to_bits()));
        }
    }

    #[test]
    fn una_sola_etapa_no_tine_hasta_la_ventana_final() {
        let s = steps(&[0.0, 1.0], &[1, 4]);
        assert_eq!(shown(&s, 0.8), 1.0);
        assert_eq!(shown(&s, 1.0), 4.0);
    }

    #[test]
    fn pair_da_las_dos_cuentas_y_el_peso() {
        let s = steps(&US, &COUNTS);
        assert_eq!(s.pair(0, s.blend(0.6)), (2, 4, 0.0));
        let (a, b, w) = s.pair(0, s.blend(0.95));
        assert_eq!((a, b), (2, 4));
        assert!(w > 0.0 && w < 1.0);
        assert_eq!(s.pair(0, s.blend(1.0)), (2, 4, 1.0));
    }

    #[test]
    fn max_es_el_mayor_de_todos_los_escalones() {
        assert_eq!(steps(&US, &[1, 5, 4]).max(), 5);
        assert_eq!(LayerSteps::default().max(), 0);
    }
}
