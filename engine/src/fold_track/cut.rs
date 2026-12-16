//! CORTE TEMPRANO de la marcha de una etapa (cambio `estado-plano-con-capas`, lote «corte
//! temprano de la pista»).
//!
//! Una etapa que no llega a su hito tarda en decirlo: la marcha entera (y el acercamiento) se
//! gastan antes de que se sepa (GenericMan16: 638.000 unidades, ~85 s, para un colapso que se
//! atasca). MEDIDO en el corpus del arnés (`stage_coverage_test`: 28 patrones en `Auto` y en
//! `Always`, ~190 intentos de marcha, 26 patrones que llegan y 2 que no), hay dos señales BARATAS,
//! medibles en cada equilibrio aceptado, que separan los intentos que no van a llegar de todos los
//! que llegan:
//!
//! 1. **Error angular** ([`Doom::Angles`]): la raíz cuadrática media (ponderada por el largo de la
//!    arista) de lo que cada pliegue se desvía de su ángulo objetivo `θ*(t)`. Un colapso o un
//!    pliegue simple que llega sigue sus objetivos (error ≤ 0,36 rad en el MEJOR caso medido, el
//!    giro de un cuadrado; ≤ 0,30 el resto); GenericMan16 (colapso de 568 pliegues) lo pasa de
//!    0,6 a las ~30 % de la marcha y acaba en 1,8 rad: el papel no puede plegar donde la figura lo
//!    pide. En una operación INVERTIDA el error es grande por construcción (el ángulo da la
//!    vuelta, hasta 1,75 rad llegando): ver [`AngleScope`].
//! 2. **Alejamiento** ([`Doom::Receding`]): la distancia al hito (RMS tras el mejor movimiento
//!    rígido) crece hasta [`DOOM_RISE`] veces la del arranque. Una invertida que llega se aleja a
//!    lo sumo 3,3 veces (waterbomb 5 forzado) antes de volver; las de Bookman, que no llegan,
//!    pasan de 4 a las 30-50 % de la marcha y siguen subiendo (hasta 9).
//!
//! Ambas se exigen en [`DOOM_HITS`] equilibrios SEGUIDOS (un salto aislado no corta). El corte
//! NUNCA cambia lo que se calcula: solo da por fallido el intento antes de tiempo, por el mismo
//! camino que un intento que llega al final sin alcanzar el hito (mismos reintentos sin atar y sin
//! guía, mismo rescate por fusión, mismo `StageFailure`). Solo vigila la MARCHA (`t > 0`): el
//! afinado y el acercamiento del final no se tocan.
//!
//! DESCARTADAS por medición (falsos positivos en el corpus): la razón distancia/distancia inicial
//! a un avance fijo (hay etapas que llegan con la distancia plana: waterbomb 5 forzado, 8/7), los
//! recuentos de saltos, equilibrios sin converger o reintentos (la grulla que llega: 165 sin
//! converger), la distancia absoluta (llegan desde 0,149·D) y el error angular de los pliegues
//! que NO son de la invertida (también es grande en ellas).

use super::mesh::{HKind, SimMesh};
use super::model::Model;
use crate::flat_milestones::{MilestoneChain, OperationKind};

/// Error angular (rad) desde el que un intento se da por perdido.
pub(super) const DOOM_ANGLE_ERR: f64 = 0.6;
/// Cuántas veces la distancia inicial al hito se da por perdido el intento.
pub(super) const DOOM_RISE: f64 = 4.0;
/// Distancia mínima al hito (fracción de D) para que el alejamiento cuente: por debajo, una
/// razón alta es ruido de un arranque casi sobre el hito.
pub(super) const DOOM_RISE_MIN_OFF: f64 = 0.02;
/// Equilibrios seguidos que tienen que cumplir la señal.
pub(super) const DOOM_HITS: u8 = 2;

/// Por qué se corta una marcha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Doom {
    /// Los pliegues se desvían de sus ángulos objetivo.
    Angles,
    /// El papel se aleja del hito.
    Receding,
}

/// Vigilancia de un intento de marcha: se alimenta con cada equilibrio aceptado.
#[derive(Debug, Clone, Default)]
pub(super) struct Watch {
    /// Distancia al hito en el primer equilibrio.
    off0: Option<f64>,
    angles: u8,
    receding: u8,
}

impl Watch {
    /// Un equilibrio aceptado: distancia al hito (`off`, fracción de D) y error angular (`angle`,
    /// rad; 0 si el tramo no lo mide, ver [`AngleScope`]). `Some` si el intento ya no llega.
    pub(super) fn observe(&mut self, off: f64, angle: f64) -> Option<Doom> {
        let off0 = *self.off0.get_or_insert(off);
        self.angles = if angle >= DOOM_ANGLE_ERR { self.angles.saturating_add(1) } else { 0 };
        let far = off >= DOOM_RISE_MIN_OFF && off >= DOOM_RISE * off0;
        self.receding = if far { self.receding.saturating_add(1) } else { 0 };
        if self.angles >= DOOM_HITS {
            Some(Doom::Angles)
        } else if self.receding >= DOOM_HITS {
            Some(Doom::Receding)
        } else {
            None
        }
    }
}

/// Qué pliegues cuentan para el error angular de un tramo. En una operación INVERTIDA el ángulo
/// da la vuelta por construcción (error grande aunque llegue): sus tramos no lo miden, salvo los
/// fusionados que contienen un colapso, donde solo cuentan los pliegues de ese colapso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AngleScope {
    /// Todos los pliegues del patrón (tramo sin invertidas).
    All,
    /// Solo estos (índices del patrón): los del colapso de un tramo con invertidas.
    Only(Vec<bool>),
    /// Ninguno: el tramo tiene invertidas y no tiene colapso.
    Off,
}

impl AngleScope {
    /// El alcance del error angular de las etapas `lo..=i` de la cadena.
    pub(super) fn of(chain: &MilestoneChain, lo: usize, i: usize) -> AngleScope {
        let ops: Vec<_> = (lo..=i).filter_map(|k| chain.milestones[k].op.as_ref()).collect();
        if !ops.iter().any(|o| o.kind == OperationKind::Inverted) {
            return AngleScope::All;
        }
        let mut only = vec![false; chain.milestones[0].assignment.len()];
        let mut any = false;
        for o in ops.iter().filter(|o| o.kind == OperationKind::Collapse) {
            for &c in &o.creases {
                only[c] = true;
                any = true;
            }
        }
        if any {
            AngleScope::Only(only)
        } else {
            AngleScope::Off
        }
    }
}

/// Error angular medio (ponderado por el largo de la arista, RMS) de los pliegues del alcance
/// respecto de su ángulo objetivo en `t`; 0 si no hay ninguno. `cur` son los ángulos de las
/// bisagras en el equilibrio.
pub(super) fn hinge_angle_error(
    mesh: &SimMesh,
    model: &Model,
    cur: &[f64],
    t: f64,
    scope: &AngleScope,
) -> f64 {
    let (mut sum, mut weight) = (0.0f64, 0.0f64);
    for (h, &c) in mesh.hinges.iter().zip(cur) {
        let HKind::Crease(k) = h.kind else { continue };
        let counts = match scope {
            AngleScope::All => true,
            AngleScope::Only(only) => only.get(k) == Some(&true),
            AngleScope::Off => false,
        };
        if counts {
            let e = c - model.target(h, t);
            sum += h.le * e * e;
            weight += h.le;
        }
    }
    if weight > 0.0 {
        (sum / weight).sqrt()
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serie medida: `(distancia al hito, error angular)` por equilibrio aceptado.
    type Series = &'static [(f64, f64)];

    /// Primer equilibrio en el que se corta la serie; cada equilibrio se repite `repeat` veces.
    fn cut_at(series: &[(f64, f64)], repeat: usize) -> Option<(usize, Doom)> {
        let mut w = Watch::default();
        let mut k = 0;
        for &(off, err) in series {
            for _ in 0..repeat {
                if let Some(d) = w.observe(off, err) {
                    return Some((k, d));
                }
                k += 1;
            }
        }
        None
    }

    /// GARANTIZA: las marchas MEDIDAS que no llegan (GenericMan16, Bookman, dos invertidas
    /// fusionadas del waterbomb 5) se cortan, y por la señal que toca.
    #[test]
    fn las_marchas_medidas_que_no_llegan_se_cortan() {
        let casos: [(&str, Series, Doom); 7] = [
            ("genericman16", GENERICMAN16, Doom::Angles),
            ("bookman_colapso", BOOKMAN_C, Doom::Angles),
            ("bookman_colapso_e_invertidas_fusionados", BOOKMAN_FUSED_C, Doom::Angles),
            ("bookman_invertida_6", BOOKMAN_I5, Doom::Receding),
            ("bookman_invertida_4", BOOKMAN_I3, Doom::Receding),
            ("bookman_dos_invertidas_fusionadas", BOOKMAN_FUSED_II, Doom::Receding),
            ("waterbomb_5_dos_invertidas", WB5_FUSED_II, Doom::Receding),
        ];
        for (name, series, doom) in casos {
            let (k, got) =
                cut_at(series, 1).unwrap_or_else(|| panic!("{name}: no se corta, y no llega"));
            assert_eq!(got, doom, "{name}");
            assert!(k + 1 >= series.len() / 2, "{name}: se corta ANTES de lo medido ({k})");
        }
    }

    /// GARANTIZA: ninguna marcha MEDIDA que llega se corta, ni con cada equilibrio repetido
    /// (peor caso: el pico de cada serie cuenta como dos seguidos).
    #[test]
    fn las_marchas_medidas_que_llegan_no_se_cortan() {
        let casos: [(&str, Series); 15] = [
            ("giro_cuadrado", GIRO_CUADRADO),
            ("grulla_simple_8", GRULLA_S7),
            ("grulla_invertida_7", GRULLA_I6),
            ("grulla_invertida_4", GRULLA_I3),
            ("grulla_invertida_9", GRULLA_I8),
            ("waterbomb_3_invertida_alejandose", WB3_I8),
            ("waterbomb_3_invertida", WB3_I10),
            ("miura_4x4_fusionada_al_papel", MIURA4_FUSED),
            ("waterbomb_5_fusionada_al_papel", WB5_FUSED_SSII),
            ("waterbomb_5_invertida_22", WB5_I21),
            ("waterbomb_5_invertida_20", WB5_I19),
            ("waterbomb_5_invertida_27", WB5_I26),
            ("waterbomb_5_simple_e_invertida", WB5_FUSED_SI),
            ("tree_star_3_invertida", TREE3_I),
            ("grulla_simple_8_otra_vez", GRULLA_S7),
        ];
        for (name, series) in casos {
            assert_eq!(cut_at(series, 2), None, "{name}: se corta y llega");
        }
    }

    /// Un salto aislado (un solo equilibrio fuera de rango) no corta.
    #[test]
    fn un_equilibrio_aislado_no_corta() {
        let mut w = Watch::default();
        assert_eq!(w.observe(0.2, 0.01), None);
        assert_eq!(w.observe(0.2, 5.0), None);
        assert_eq!(w.observe(0.2, 0.01), None);
        assert_eq!(w.observe(0.2, 5.0), None);
        let mut w = Watch::default();
        assert_eq!(w.observe(0.01, 0.0), None);
        assert_eq!(w.observe(0.05, 0.0), None);
        assert_eq!(w.observe(0.011, 0.0), None);
        assert_eq!(w.observe(0.05, 0.0), None);
    }

    /// Una distancia pequeña al hito no cuenta como alejamiento, aunque la razón sea alta: el
    /// arranque estaba casi sobre el hito.
    #[test]
    fn un_hito_casi_alcanzado_no_cuenta_como_alejamiento() {
        let mut w = Watch::default();
        assert_eq!(w.observe(0.001, 0.0), None);
        for _ in 0..10 {
            assert_eq!(w.observe(0.015, 0.0), None);
        }
        // y una vez por encima del suelo, la razón sí corta
        assert_eq!(w.observe(0.03, 0.0), None);
        assert_eq!(w.observe(0.03, 0.0), Some(Doom::Receding));
    }

    /// GenericMan16, colapso de 568 pliegues desde el papel (no llega: 16,8 %·D).
    const GENERICMAN16: &[(f64, f64)] = &[
        (0.2458, 0.013),
        (0.2456, 0.029),
        (0.2449, 0.065),
        (0.2438, 0.101),
        (0.2423, 0.138),
        (0.2404, 0.175),
        (0.2382, 0.211),
        (0.2358, 0.248),
        (0.2331, 0.285),
        (0.2318, 0.304),
        (0.2304, 0.322),
        (0.2290, 0.341),
        (0.2276, 0.360),
        (0.2261, 0.379),
        (0.2247, 0.397),
        (0.2233, 0.416),
        (0.2219, 0.434),
        (0.2205, 0.453),
        (0.2191, 0.471),
        (0.2177, 0.489),
        (0.2164, 0.507),
        (0.2149, 0.525),
        (0.2136, 0.542),
        (0.2123, 0.560),
        (0.2110, 0.578),
        (0.2096, 0.596),
        (0.2090, 0.605),
        (0.2083, 0.614),
    ];

    /// Bookman, colapso de 356 pliegues desde el papel (no llega).
    const BOOKMAN_C: &[(f64, f64)] = &[
        (0.2708, 0.018),
        (0.2709, 0.025),
        (0.2710, 0.040),
        (0.2711, 0.057),
        (0.2711, 0.073),
        (0.2710, 0.090),
        (0.2712, 0.107),
        (0.2713, 0.124),
        (0.2713, 0.142),
        (0.2712, 0.158),
        (0.2711, 0.192),
        (0.2711, 0.226),
        (0.2711, 0.260),
        (0.2711, 0.293),
        (0.2711, 0.328),
        (0.2710, 0.361),
        (0.2708, 0.396),
        (0.2706, 0.430),
        (0.2705, 0.465),
        (0.2701, 0.501),
        (0.2697, 0.537),
        (0.2693, 0.574),
        (0.2682, 0.611),
        (0.2677, 0.629),
    ];

    /// Bookman, colapso + 5 invertidas fusionados hasta el papel (no llega); error medido en el colapso.
    const BOOKMAN_FUSED_C: &[(f64, f64)] = &[
        (0.2784, 0.021),
        (0.2783, 0.040),
        (0.2779, 0.079),
        (0.2777, 0.119),
        (0.2775, 0.158),
        (0.2776, 0.199),
        (0.2775, 0.239),
        (0.2774, 0.279),
        (0.2774, 0.320),
        (0.2773, 0.359),
        (0.2771, 0.398),
        (0.2769, 0.439),
        (0.2767, 0.478),
        (0.2761, 0.516),
        (0.2756, 0.551),
        (0.2749, 0.591),
        (0.2745, 0.611),
        (0.2742, 0.633),
    ];

    /// Bookman, invertida 6/6 (no llega: se aleja del hito).
    const BOOKMAN_I5: &[(f64, f64)] = &[
        (0.0048, 0.000),
        (0.0049, 0.000),
        (0.0051, 0.000),
        (0.0054, 0.000),
        (0.0058, 0.000),
        (0.0061, 0.000),
        (0.0065, 0.000),
        (0.0069, 0.000),
        (0.0074, 0.000),
        (0.0080, 0.000),
        (0.0088, 0.000),
        (0.0094, 0.000),
        (0.0100, 0.000),
        (0.0106, 0.000),
        (0.0114, 0.000),
        (0.0121, 0.000),
        (0.0129, 0.000),
        (0.0138, 0.000),
        (0.0146, 0.000),
        (0.0155, 0.000),
        (0.0166, 0.000),
        (0.0177, 0.000),
        (0.0190, 0.000),
        (0.0205, 0.000),
        (0.0213, 0.000),
    ];

    /// Bookman, invertida 4/6.
    const BOOKMAN_I3: &[(f64, f64)] = &[
        (0.0106, 0.000),
        (0.0107, 0.000),
        (0.0113, 0.000),
        (0.0123, 0.000),
        (0.0134, 0.000),
        (0.0144, 0.000),
        (0.0159, 0.000),
        (0.0170, 0.000),
        (0.0179, 0.000),
        (0.0193, 0.000),
        (0.0213, 0.000),
        (0.0234, 0.000),
        (0.0256, 0.000),
        (0.0282, 0.000),
        (0.0307, 0.000),
        (0.0332, 0.000),
        (0.0353, 0.000),
        (0.0369, 0.000),
        (0.0383, 0.000),
        (0.0395, 0.000),
        (0.0406, 0.000),
        (0.0416, 0.000),
        (0.0425, 0.000),
        (0.0430, 0.000),
    ];

    /// Bookman, dos invertidas fusionadas (5 y 6): no llega.
    const BOOKMAN_FUSED_II: &[(f64, f64)] = &[
        (0.0068, 0.000),
        (0.0068, 0.000),
        (0.0070, 0.000),
        (0.0077, 0.000),
        (0.0084, 0.000),
        (0.0094, 0.000),
        (0.0103, 0.000),
        (0.0113, 0.000),
        (0.0121, 0.000),
        (0.0130, 0.000),
        (0.0138, 0.000),
        (0.0151, 0.000),
        (0.0163, 0.000),
        (0.0174, 0.000),
        (0.0186, 0.000),
        (0.0198, 0.000),
        (0.0210, 0.000),
        (0.0222, 0.000),
        (0.0235, 0.000),
        (0.0249, 0.000),
        (0.0263, 0.000),
        (0.0272, 0.000),
        (0.0277, 0.000),
    ];

    /// Waterbomb 5 forzado, dos invertidas fusionadas (no llegan).
    const WB5_FUSED_II: &[(f64, f64)] = &[
        (0.0751, 0.000),
        (0.0755, 0.000),
        (0.0768, 0.000),
        (0.0790, 0.000),
        (0.0820, 0.000),
        (0.0855, 0.000),
        (0.0896, 0.000),
        (0.0940, 0.000),
        (0.0987, 0.000),
        (0.1036, 0.000),
        (0.1087, 0.000),
        (0.1139, 0.000),
        (0.1193, 0.000),
        (0.1249, 0.000),
        (0.1306, 0.000),
        (0.1366, 0.000),
        (0.1426, 0.000),
        (0.1488, 0.000),
        (0.1551, 0.000),
        (0.1614, 0.000),
        (0.1678, 0.000),
        (0.1744, 0.000),
        (0.1812, 0.000),
        (0.1883, 0.000),
        (0.2566, 0.000),
        (0.2989, 0.000),
        (0.2999, 0.000),
        (0.3004, 0.000),
        (0.3008, 0.000),
    ];

    /// Giro de cuadrado: colapso que LLEGA con el mayor error angular medido de los que llegan.
    const GIRO_CUADRADO: &[(f64, f64)] = &[
        (0.1955, 0.010),
        (0.1951, 0.054),
        (0.1939, 0.108),
        (0.1919, 0.160),
        (0.1895, 0.204),
        (0.1874, 0.232),
        (0.1854, 0.255),
        (0.1832, 0.277),
        (0.1805, 0.297),
        (0.1775, 0.314),
        (0.1740, 0.329),
        (0.1699, 0.341),
        (0.1650, 0.352),
        (0.1593, 0.360),
        (0.1458, 0.364),
        (0.1300, 0.358),
        (0.1130, 0.341),
        (0.0961, 0.315),
        (0.0801, 0.284),
        (0.0653, 0.247),
        (0.0516, 0.207),
        (0.0390, 0.163),
        (0.0272, 0.118),
        (0.0160, 0.071),
        (0.0050, 0.023),
        (0.0009, 0.004),
        (0.0001, 0.001),
    ];

    /// Grulla, etapa 8 (simple, resuelta): LLEGA.
    const GRULLA_S7: &[(f64, f64)] = &[
        (0.0324, 0.005),
        (0.0323, 0.030),
        (0.0318, 0.057),
        (0.0310, 0.083),
        (0.0302, 0.075),
        (0.0295, 0.056),
        (0.0287, 0.064),
        (0.0279, 0.063),
        (0.0271, 0.066),
        (0.0262, 0.069),
        (0.0253, 0.071),
        (0.0243, 0.073),
        (0.0232, 0.074),
        (0.0221, 0.075),
        (0.0210, 0.076),
        (0.0199, 0.078),
        (0.0187, 0.079),
        (0.0175, 0.080),
        (0.0163, 0.081),
        (0.0150, 0.082),
        (0.0138, 0.084),
        (0.0124, 0.084),
        (0.0111, 0.085),
        (0.0098, 0.088),
        (0.0087, 0.091),
        (0.0083, 0.091),
        (0.0055, 0.085),
        (0.0028, 0.080),
        (0.0015, 0.079),
        (0.0014, 0.080),
        (0.0014, 0.080),
    ];

    /// Grulla, invertida 7: LLEGA.
    const GRULLA_I6: &[(f64, f64)] = &[
        (0.0847, 0.000),
        (0.0847, 0.000),
        (0.0848, 0.000),
        (0.0849, 0.000),
        (0.0851, 0.000),
        (0.0851, 0.000),
        (0.0851, 0.000),
        (0.0850, 0.000),
        (0.0843, 0.000),
        (0.0829, 0.000),
        (0.0783, 0.000),
        (0.0745, 0.000),
        (0.0643, 0.000),
        (0.0562, 0.000),
        (0.0499, 0.000),
        (0.0486, 0.000),
        (0.0469, 0.000),
        (0.0445, 0.000),
        (0.0423, 0.000),
        (0.0424, 0.000),
        (0.0226, 0.000),
        (0.0204, 0.000),
        (0.0169, 0.000),
        (0.0150, 0.000),
        (0.0130, 0.000),
        (0.0100, 0.000),
        (0.0071, 0.000),
        (0.0042, 0.000),
        (0.0015, 0.000),
        (0.0002, 0.000),
        (0.0001, 0.000),
    ];

    /// Grulla, invertida 4: LLEGA.
    const GRULLA_I3: &[(f64, f64)] = &[
        (0.0915, 0.000),
        (0.0916, 0.000),
        (0.0919, 0.000),
        (0.0921, 0.000),
        (0.0921, 0.000),
        (0.0920, 0.000),
        (0.0903, 0.000),
        (0.0859, 0.000),
        (0.0818, 0.000),
        (0.0781, 0.000),
        (0.0739, 0.000),
        (0.0691, 0.000),
        (0.0639, 0.000),
        (0.0553, 0.000),
        (0.0543, 0.000),
        (0.0500, 0.000),
        (0.0487, 0.000),
        (0.0336, 0.000),
        (0.0333, 0.000),
        (0.0298, 0.000),
        (0.0272, 0.000),
        (0.0234, 0.000),
        (0.0188, 0.000),
        (0.0141, 0.000),
        (0.0091, 0.000),
        (0.0042, 0.000),
        (0.0006, 0.000),
        (0.0000, 0.000),
    ];

    /// Grulla, invertida 9: LLEGA.
    const GRULLA_I8: &[(f64, f64)] = &[
        (0.0092, 0.000),
        (0.0092, 0.000),
        (0.0092, 0.000),
        (0.0092, 0.000),
        (0.0091, 0.000),
        (0.0090, 0.000),
        (0.0088, 0.000),
        (0.0086, 0.000),
        (0.0082, 0.000),
        (0.0078, 0.000),
        (0.0073, 0.000),
        (0.0065, 0.000),
        (0.0056, 0.000),
        (0.0048, 0.000),
        (0.0042, 0.000),
        (0.0036, 0.000),
        (0.0031, 0.000),
        (0.0026, 0.000),
        (0.0022, 0.000),
        (0.0018, 0.000),
        (0.0014, 0.000),
        (0.0010, 0.000),
        (0.0008, 0.000),
        (0.0005, 0.000),
        (0.0002, 0.000),
        (0.0001, 0.000),
        (0.0000, 0.000),
    ];

    /// Waterbomb 3 forzado, invertida que LLEGA alejandose 2,5 veces del hito.
    const WB3_I8: &[(f64, f64)] = &[
        (0.0352, 0.000),
        (0.0354, 0.000),
        (0.0363, 0.000),
        (0.0377, 0.000),
        (0.0396, 0.000),
        (0.0420, 0.000),
        (0.0447, 0.000),
        (0.0479, 0.000),
        (0.0511, 0.000),
        (0.0553, 0.000),
        (0.0592, 0.000),
        (0.0631, 0.000),
        (0.0673, 0.000),
        (0.0718, 0.000),
        (0.0764, 0.000),
        (0.0810, 0.000),
        (0.0850, 0.000),
        (0.0878, 0.000),
        (0.0890, 0.000),
        (0.0889, 0.000),
        (0.0889, 0.000),
        (0.0889, 0.000),
        (0.0889, 0.000),
        (0.0890, 0.000),
        (0.0891, 0.000),
        (0.0893, 0.000),
        (0.0893, 0.000),
    ];

    /// Waterbomb 3 forzado, invertida que LLEGA.
    const WB3_I10: &[(f64, f64)] = &[
        (0.0352, 0.000),
        (0.0355, 0.000),
        (0.0364, 0.000),
        (0.0379, 0.000),
        (0.0399, 0.000),
        (0.0423, 0.000),
        (0.0450, 0.000),
        (0.0480, 0.000),
        (0.0506, 0.000),
        (0.0592, 0.000),
        (0.0671, 0.000),
        (0.0676, 0.000),
        (0.0680, 0.000),
        (0.0649, 0.000),
        (0.0641, 0.000),
        (0.0632, 0.000),
        (0.0625, 0.000),
        (0.0620, 0.000),
        (0.0614, 0.000),
        (0.0610, 0.000),
        (0.0607, 0.000),
        (0.0605, 0.000),
        (0.0603, 0.000),
        (0.0602, 0.000),
        (0.0602, 0.000),
        (0.0602, 0.000),
    ];

    /// Miura 4x4 forzada, tres simples y tres invertidas fusionadas hasta el papel: LLEGA.
    const MIURA4_FUSED: &[(f64, f64)] = &[
        (0.2492, 0.000),
        (0.2381, 0.000),
        (0.2244, 0.000),
        (0.2109, 0.000),
        (0.1976, 0.000),
        (0.1845, 0.000),
        (0.1714, 0.000),
        (0.1583, 0.000),
        (0.1453, 0.000),
        (0.1326, 0.000),
        (0.1202, 0.000),
        (0.1081, 0.000),
        (0.0965, 0.000),
        (0.0855, 0.000),
        (0.0750, 0.000),
        (0.0652, 0.000),
        (0.0562, 0.000),
        (0.0478, 0.000),
        (0.0401, 0.000),
        (0.0331, 0.000),
        (0.0265, 0.000),
        (0.0204, 0.000),
        (0.0147, 0.000),
        (0.0094, 0.000),
        (0.0043, 0.000),
        (0.0012, 0.000),
        (0.0000, 0.000),
    ];

    /// Waterbomb 5 forzado, dos simples y dos invertidas fusionadas hasta el papel: LLEGA.
    const WB5_FUSED_SSII: &[(f64, f64)] = &[
        (0.3447, 0.000),
        (0.3220, 0.000),
        (0.2977, 0.000),
        (0.2727, 0.000),
        (0.2507, 0.000),
        (0.2349, 0.000),
        (0.2012, 0.000),
        (0.1801, 0.000),
        (0.1600, 0.000),
        (0.1480, 0.000),
        (0.1402, 0.000),
        (0.1309, 0.000),
        (0.1171, 0.000),
        (0.1031, 0.000),
        (0.0952, 0.000),
        (0.0945, 0.000),
        (0.1248, 0.000),
        (0.1305, 0.000),
        (0.1359, 0.000),
        (0.1407, 0.000),
        (0.1438, 0.000),
        (0.1452, 0.000),
        (0.1466, 0.000),
        (0.1449, 0.000),
        (0.1548, 0.000),
        (0.1528, 0.000),
        (0.1565, 0.000),
        (0.1486, 0.000),
        (0.1478, 0.000),
        (0.1474, 0.000),
    ];

    /// Waterbomb 5 forzado, invertida 22 que LLEGA alejandose 3,3 veces del hito.
    const WB5_I21: &[(f64, f64)] = &[
        (0.0133, 0.000),
        (0.0135, 0.000),
        (0.0142, 0.000),
        (0.0153, 0.000),
        (0.0165, 0.000),
        (0.0180, 0.000),
        (0.0195, 0.000),
        (0.0212, 0.000),
        (0.0228, 0.000),
        (0.0245, 0.000),
        (0.0259, 0.000),
        (0.0274, 0.000),
        (0.0291, 0.000),
        (0.0305, 0.000),
        (0.0319, 0.000),
        (0.0434, 0.000),
        (0.0403, 0.000),
        (0.0368, 0.000),
        (0.0370, 0.000),
        (0.0371, 0.000),
        (0.0374, 0.000),
        (0.0377, 0.000),
        (0.0380, 0.000),
        (0.0385, 0.000),
        (0.0389, 0.000),
        (0.0390, 0.000),
        (0.0390, 0.000),
    ];

    /// Waterbomb 5 forzado, invertida 20 que LLEGA (la de mayor pendiente de alejamiento).
    const WB5_I19: &[(f64, f64)] = &[
        (0.0132, 0.000),
        (0.0136, 0.000),
        (0.0146, 0.000),
        (0.0161, 0.000),
        (0.0181, 0.000),
        (0.0205, 0.000),
        (0.0233, 0.000),
        (0.0260, 0.000),
        (0.0292, 0.000),
        (0.0324, 0.000),
        (0.0367, 0.000),
        (0.0359, 0.000),
        (0.0360, 0.000),
        (0.0340, 0.000),
        (0.0340, 0.000),
        (0.0343, 0.000),
        (0.0346, 0.000),
        (0.0351, 0.000),
        (0.0354, 0.000),
        (0.0358, 0.000),
        (0.0362, 0.000),
        (0.0366, 0.000),
        (0.0371, 0.000),
        (0.0377, 0.000),
        (0.0379, 0.000),
        (0.0379, 0.000),
    ];

    /// Waterbomb 5 forzado, invertida 27 que LLEGA.
    const WB5_I26: &[(f64, f64)] = &[
        (0.0133, 0.000),
        (0.0143, 0.000),
        (0.0167, 0.000),
        (0.0202, 0.000),
        (0.0244, 0.000),
        (0.0326, 0.000),
        (0.0338, 0.000),
        (0.0337, 0.000),
        (0.0336, 0.000),
        (0.0333, 0.000),
        (0.0333, 0.000),
        (0.0333, 0.000),
        (0.0333, 0.000),
        (0.0334, 0.000),
        (0.0334, 0.000),
        (0.0334, 0.000),
        (0.0334, 0.000),
        (0.0335, 0.000),
        (0.0335, 0.000),
        (0.0336, 0.000),
        (0.0336, 0.000),
        (0.0337, 0.000),
        (0.0338, 0.000),
        (0.0339, 0.000),
        (0.0340, 0.000),
        (0.0341, 0.000),
        (0.0343, 0.000),
        (0.0344, 0.000),
        (0.0345, 0.000),
        (0.0345, 0.000),
    ];

    /// Waterbomb 5 forzado, simple e invertida fusionadas: LLEGA con la distancia plana.
    const WB5_FUSED_SI: &[(f64, f64)] = &[
        (0.1330, 0.000),
        (0.1324, 0.000),
        (0.1312, 0.000),
        (0.1302, 0.000),
        (0.1286, 0.000),
        (0.1267, 0.000),
        (0.1245, 0.000),
        (0.1236, 0.000),
        (0.1229, 0.000),
        (0.1221, 0.000),
        (0.1216, 0.000),
        (0.1213, 0.000),
        (0.1211, 0.000),
        (0.1211, 0.000),
        (0.1209, 0.000),
        (0.1208, 0.000),
        (0.1209, 0.000),
        (0.1206, 0.000),
        (0.1199, 0.000),
        (0.1193, 0.000),
        (0.1185, 0.000),
        (0.1183, 0.000),
        (0.1178, 0.000),
        (0.1146, 0.000),
        (0.1178, 0.000),
        (0.1163, 0.000),
        (0.1145, 0.000),
        (0.1143, 0.000),
    ];

    /// Tree star 3 forzado, invertida que LLEGA (se aleja 1,9 veces).
    const TREE3_I: &[(f64, f64)] = &[
        (0.1321, 0.000),
        (0.1326, 0.000),
        (0.1332, 0.000),
        (0.1353, 0.000),
        (0.1368, 0.000),
        (0.1405, 0.000),
        (0.1427, 0.000),
        (0.1483, 0.000),
        (0.1566, 0.000),
        (0.1728, 0.000),
        (0.1926, 0.000),
        (0.2158, 0.000),
        (0.2339, 0.000),
        (0.2456, 0.000),
        (0.2459, 0.000),
        (0.2429, 0.000),
        (0.2327, 0.000),
        (0.2194, 0.000),
        (0.2018, 0.000),
        (0.1824, 0.000),
        (0.1602, 0.000),
        (0.1363, 0.000),
        (0.1113, 0.000),
        (0.0852, 0.000),
        (0.0589, 0.000),
        (0.0322, 0.000),
        (0.0053, 0.000),
        (0.0027, 0.000),
        (0.0000, 0.000),
    ];
}
