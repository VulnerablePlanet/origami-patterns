//! Sombreado por densidad de capas (cambio `color-y-sombreado-3d`, modo «Sombreado por capas»).
//! Todo PURO (sin ECS ni assets): del color base del papel y del número de capas de cada región a
//! colores de vértice. Los sistemas de Bevy que lo pintan viven en [`crate::appearance_render`].
//!
//! # La paleta
//!
//! El usuario elige UN color. De él solo se toman el TONO y la INTENSIDAD (croma) en OKLab; la
//! luminosidad la fija la escala: [`LEVELS`] niveles que bajan de `L = 0.94` (1 capa) a `L = 0.50`
//! (5 o más capas) en pasos IGUALES de luminosidad perceptual. Así, sea cual sea el color elegido,
//! nunca hay niveles demasiado oscuros (ilegibles, se pierden los pliegues) ni demasiado
//! saturados: el croma crece con las capas desde un cuarto hasta el del color elegido (con un
//! tope) y se recorta por tono hasta caber en sRGB, sin cambiar el tono.
//!
//! # Qué es exacto (política por escalones, cambio `capas-por-pliegue`)
//!
//! Todo lo que se pinta es una cuenta REAL: la del estado plano certificado de cada hito de la
//! pista ([`crate::layer_steps`]). Entre dos hitos se ve la cuenta del hito ANTERIOR (el pliegue
//! en curso todavía no ha puesto sus capas) y cada zona cambia al completarse el pliegue que le
//! añade capas, en una ventana corta al final del tramo. Papel plano (barra al 0 %): 1 capa;
//! figura final (barra al 100 %): la cuenta real de la figura certificada. Sin escalones, 1 capa.

use bevy::prelude::Vec3;

use crate::appearance::{lambert, light_direction, AMBIENT, DIFFUSE};
use crate::layer_steps::LayerSteps;

/// Niveles de la paleta: 1, 2, 3, 4 y «5 o más» capas.
pub const LEVELS: usize = 5;
/// Luminosidad OKLab de 1 capa (el más claro) y de 5 o más (el más oscuro).
pub const L_TOP: f32 = 0.94;
pub const L_BOTTOM: f32 = 0.50;
/// Croma máximo que se toma del color elegido (más saturado no se lee como papel).
pub const MAX_CHROMA: f32 = 0.15;
/// Croma del nivel más claro, como fracción del elegido.
const CHROMA_TOP_FRACTION: f32 = 0.25;
/// Color base por defecto: el azul de la referencia del diseño.
pub const DEFAULT_BASE: [u8; 3] = [0x60, 0x94, 0xCC];
/// Muestras de la tabla de color por cada tramo entre dos niveles.
pub const LUT_STEPS: usize = 16;
/// Cuánto se oscurece como máximo una cara que no mira a la luz (relieve legible, sin tapar el
/// tono de las capas: el 18 %).
pub const RELIEF: f32 = 0.18;

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// sRGB de 8 bits a OKLab `[L, a, b]` (Ottosson, 2020).
pub fn srgb_to_oklab(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|v| srgb_to_linear(f32::from(v) / 255.0));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// OKLab a sRGB LINEAL, sin recortar (fuera de gama sale algún canal fuera de `[0, 1]`).
pub fn oklab_to_linear([l, a, b]: [f32; 3]) -> [f32; 3] {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// OKLab a sRGB de 8 bits (recorta a la gama).
pub fn oklab_to_srgb(lab: [f32; 3]) -> [u8; 3] {
    oklab_to_linear(lab).map(|v| (linear_to_srgb(v) * 255.0).round() as u8)
}

fn in_gamut(lab: [f32; 3]) -> bool {
    oklab_to_linear(lab).iter().all(|&v| (-1e-4..=1.0 + 1e-4).contains(&v))
}

/// La paleta en OKLab, de 1 capa (claro) a 5 o más (oscuro): tono del color elegido, luminosidad
/// uniforme y croma creciente, recortado por tono hasta caber en sRGB.
pub fn palette_lab(base: [u8; 3]) -> [[f32; 3]; LEVELS] {
    let [_, a, b] = srgb_to_oklab(base);
    let chroma = a.hypot(b);
    let (ux, uy) = if chroma < 1e-4 { (0.0, 0.0) } else { (a / chroma, b / chroma) };
    let chroma = chroma.min(MAX_CHROMA);
    let mut out = [[0.0; 3]; LEVELS];
    for (i, slot) in out.iter_mut().enumerate() {
        let f = i as f32 / (LEVELS - 1) as f32;
        let l = L_TOP + (L_BOTTOM - L_TOP) * f;
        let wanted = chroma * (CHROMA_TOP_FRACTION + (1.0 - CHROMA_TOP_FRACTION) * f);
        let at = |c: f32| [l, ux * c, uy * c];
        *slot = if in_gamut(at(wanted)) {
            at(wanted)
        } else {
            // El mayor croma de ese tono y esa luminosidad que cabe en sRGB (bisección).
            let (mut lo, mut hi) = (0.0_f32, wanted);
            for _ in 0..20 {
                let mid = 0.5 * (lo + hi);
                if in_gamut(at(mid)) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            at(lo)
        };
    }
    out
}

/// La paleta en sRGB de 8 bits: `[0]` = 1 capa … `[4]` = 5 o más.
pub fn layer_palette(base: [u8; 3]) -> [[u8; 3]; LEVELS] {
    palette_lab(base).map(oklab_to_srgb)
}

/// Tabla de color por número (fraccionario) de capas, en sRGB LINEAL (lo que espera el color de
/// vértice de Bevy): se construye UNA vez por color base y pintar es una consulta, sin conversiones
/// de color por triángulo ni por fotograma.
#[derive(Debug, Clone, PartialEq)]
pub struct DensityLut {
    linear: Vec<[f32; 3]>,
}

impl DensityLut {
    pub fn new(base: [u8; 3]) -> DensityLut {
        let lab = palette_lab(base);
        let mut linear = Vec::with_capacity((LEVELS - 1) * LUT_STEPS + 1);
        for s in 0..=(LEVELS - 1) * LUT_STEPS {
            let (seg, k) =
                ((s / LUT_STEPS).min(LEVELS - 2), s - (s / LUT_STEPS).min(LEVELS - 2) * LUT_STEPS);
            let t = k as f32 / LUT_STEPS as f32;
            let mix = |j: usize| lab[seg][j] + (lab[seg + 1][j] - lab[seg][j]) * t;
            linear.push(oklab_to_linear([mix(0), mix(1), mix(2)]).map(|v| v.clamp(0.0, 1.0)));
        }
        DensityLut { linear }
    }

    /// El color (lineal) de `layers` capas (1 = claro; de [`LEVELS`] en adelante = el más oscuro;
    /// entre dos niveles se interpola en OKLab). Un valor no finito es 1 capa.
    pub fn color(&self, layers: f32) -> [f32; 3] {
        let layers = if layers.is_finite() { layers } else { 1.0 };
        let top = (LEVELS - 1) as f32;
        let at = (layers - 1.0).clamp(0.0, top) * LUT_STEPS as f32;
        self.linear[(at.round() as usize).min(self.linear.len() - 1)]
    }
}

/// Factor de relieve de una cara con la normal dada, en `[1 − RELIEF, 1]`: 1 de cara a la luz.
pub fn relief(normal: Vec3) -> f32 {
    1.0 - RELIEF * (1.0 - lambert(normal, light_direction(), AMBIENT, DIFFUSE))
}

fn tinted(color: [f32; 3], k: f32) -> [f32; 4] {
    [color[0] * k, color[1] * k, color[2] * k, 1.0]
}

/// Los dos colores de una cara (`[0]` el lado de la normal, `[1]` el opuesto) con `layers` capas.
pub fn density_face_colors(lut: &DensityLut, layers: f32, normal: Vec3) -> [[f32; 4]; 2] {
    let c = lut.color(layers);
    [tinted(c, relief(normal)), tinted(c, relief(-normal))]
}

/// Colores del papel de la pista con la barra en `bar`: un color por vértice (tres por triángulo,
/// en el orden de `normals`) y por lado. `steps` son las cuentas de cada hito de la pista; sin
/// ellos (o con un triángulo sin dato) cuenta 1 capa. Reusa la capacidad de `toward` y `away`.
pub fn density_colors_into(
    toward: &mut Vec<[f32; 4]>,
    away: &mut Vec<[f32; 4]>,
    normals: &[[f32; 3]],
    lut: &DensityLut,
    steps: Option<&LayerSteps>,
    bar: f64,
) {
    toward.clear();
    away.clear();
    toward.reserve(normals.len());
    away.reserve(normals.len());
    let blend = steps.map(|s| s.blend(bar));
    for (tri, n) in normals.chunks_exact(3).enumerate() {
        let layers = match (steps, blend) {
            (Some(s), Some(b)) => s.shown(tri, b),
            _ => 1.0,
        };
        // La luz va por esquina (ver `appearance::paper_side_colors_into`); las capas, por
        // triángulo.
        for corner in n {
            let [t, a] = density_face_colors(lut, layers, Vec3::from(*corner));
            toward.push(t);
            away.push(a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: el sombreado por capas, el que viene de serie, respeta el liso de la malla: la
    /// arista interna de una cara tiene el mismo color en sus dos triángulos.
    #[test]
    fn the_light_goes_by_corner() {
        let (a, b, c) = ([0.0, 1.0, 0.0], [0.6, 0.8, 0.0], [1.0, 0.0, 0.0]);
        let (mut t, mut w) = (Vec::new(), Vec::new());
        let lut = DensityLut::new([0x60, 0x94, 0xCC]);
        density_colors_into(&mut t, &mut w, &[a, b, b, b, b, c], &lut, None, 0.5);
        assert_eq!((t[1], w[1]), (t[4], w[4]));
        assert_ne!(t[0], t[1]);
    }

    /// Los cinco colores base de la validación, con tonos muy distintos.
    const BASES: [(&str, [u8; 3]); 5] = [
        ("azul", [0x60, 0x94, 0xCC]),
        ("rojo", [0xD0, 0x30, 0x30]),
        ("verde", [0x30, 0xA0, 0x50]),
        ("amarillo", [0xF0, 0xD0, 0x20]),
        ("gris", [0x80, 0x80, 0x80]),
    ];

    fn chroma(lab: [f32; 3]) -> f32 {
        lab[1].hypot(lab[2])
    }

    fn delta_e(a: [f32; 3], b: [f32; 3]) -> f32 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    /// GARANTIZA: la conversión sRGB -> OKLab -> sRGB devuelve el mismo color (a un escalón de 8
    /// bits) y los valores de referencia de Ottosson: blanco = (1, 0, 0), negro = (0, 0, 0).
    #[test]
    fn oklab_round_trips_and_matches_the_reference_values() {
        let white = srgb_to_oklab([255, 255, 255]);
        assert!((white[0] - 1.0).abs() < 1e-3 && white[1].abs() < 1e-3 && white[2].abs() < 1e-3);
        assert_eq!(srgb_to_oklab([0, 0, 0]), [0.0, 0.0, 0.0]);
        // Rojo puro de la referencia publicada: L = 0.628, a = 0.225, b = 0.126.
        let red = srgb_to_oklab([255, 0, 0]);
        assert!((red[0] - 0.628).abs() < 2e-3, "{red:?}");
        assert!((red[1] - 0.225).abs() < 2e-3, "{red:?}");
        assert!((red[2] - 0.126).abs() < 2e-3, "{red:?}");
        for c in [[12, 200, 99], [255, 0, 0], [3, 3, 250], [128, 128, 128], [240, 240, 10]] {
            let back = oklab_to_srgb(srgb_to_oklab(c));
            for i in 0..3 {
                assert!(back[i].abs_diff(c[i]) <= 1, "{c:?} -> {back:?}");
            }
        }
    }

    /// GARANTIZA, con cinco tonos distintos: la paleta tiene 5 niveles que bajan de luminosidad en
    /// pasos IGUALES, ni demasiado claros ni demasiado oscuros ni demasiado saturados, y cada par
    /// contiguo se distingue.
    #[test]
    fn the_palette_darkens_uniformly_without_extremes() {
        for (name, base) in BASES {
            let lab = palette_lab(base);
            assert_eq!(lab.len(), 5, "{name}: al menos 5 niveles");
            let steps: Vec<f32> = lab.windows(2).map(|w| w[0][0] - w[1][0]).collect();
            for s in &steps {
                assert!((s - steps[0]).abs() < 1e-4, "{name}: pasos desiguales {steps:?}");
                assert!(*s > 0.05, "{name}: baja poco {steps:?}");
            }
            for l in lab {
                assert!((0.45..=0.96).contains(&l[0]), "{name}: L fuera de rango {l:?}");
                assert!(chroma(l) <= MAX_CHROMA + 1e-4, "{name}: saturado {l:?}");
            }
            for w in lab.windows(2) {
                assert!(delta_e(w[0], w[1]) >= 0.07, "{name}: dos niveles se confunden");
            }
            // Y tras pasar a 8 bits (lo que se enseña) siguen bajando.
            let l8: Vec<f32> = layer_palette(base).iter().map(|c| srgb_to_oklab(*c)[0]).collect();
            assert!(l8.windows(2).all(|w| w[1] < w[0]), "{name}: {l8:?}");
        }
    }

    /// GARANTIZA: cada nivel cabe en sRGB sin recortar (el recorte cambiaría el tono) y conserva el
    /// TONO del color elegido; el gris da una paleta acromática.
    #[test]
    fn the_palette_keeps_the_hue_and_stays_in_gamut() {
        for (name, base) in BASES {
            let hue = |l: [f32; 3]| l[2].atan2(l[1]);
            let base_lab = srgb_to_oklab(base);
            for (i, l) in palette_lab(base).iter().enumerate() {
                for v in oklab_to_linear(*l) {
                    assert!((-1e-3..=1.001).contains(&v), "{name} nivel {i}: fuera de gama");
                }
                if name == "gris" {
                    assert!(chroma(*l) < 0.01, "el gris sigue gris: {l:?}");
                } else if chroma(*l) > 0.04 {
                    let d = (hue(*l) - hue(base_lab)).abs();
                    assert!(d < 0.05, "{name} nivel {i}: el tono se mueve {d} rad");
                }
            }
        }
    }

    /// GARANTIZA: el azul de la referencia de diseño (orientativa) sale con el mismo carácter:
    /// el nivel claro y el oscuro caen cerca de #E1ECF9 y #33689E.
    #[test]
    fn the_blue_palette_resembles_the_design_reference() {
        let p = layer_palette(DEFAULT_BASE);
        for (got, want) in [(p[0], [0xE1, 0xEC, 0xF9]), (p[4], [0x33, 0x68, 0x9E])] {
            let d = delta_e(srgb_to_oklab(got), srgb_to_oklab(want));
            assert!(d < 0.07, "{got:02X?} lejos de {want:02X?}: {d}");
        }
    }

    /// GARANTIZA: la tabla da en los niveles enteros EXACTAMENTE los de la paleta, acota
    /// (0 capas = 1; 40 capas = el último), interpola entre medias y es monótona.
    #[test]
    fn the_lut_hits_the_levels_clamps_and_is_monotonic() {
        let lut = DensityLut::new(DEFAULT_BASE);
        let lab = palette_lab(DEFAULT_BASE);
        for n in 1..=5 {
            let want = oklab_to_linear(lab[n - 1]).map(|v| v.clamp(0.0, 1.0));
            assert_eq!(lut.color(n as f32), want, "nivel {n}");
        }
        assert_eq!(lut.color(0.0), lut.color(1.0));
        assert_eq!(lut.color(40.0), lut.color(5.0));
        assert_eq!(lut.color(f32::NAN), lut.color(1.0));
        let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let mut last = f32::MAX;
        for i in 0..=16 {
            let l = luma(lut.color(1.0 + i as f32 * 0.25));
            assert!(l <= last + 1e-6, "no es monótona en {i}");
            last = l;
        }
        assert!(luma(lut.color(2.5)) < luma(lut.color(2.0)));
        assert!(luma(lut.color(2.5)) > luma(lut.color(3.0)));
    }

    /// Escalones de un triángulo en las `u` dadas con las cuentas dadas.
    fn steps_of(us: &[f64], counts: &[u32]) -> LayerSteps {
        LayerSteps::new(
            us.iter()
                .zip(counts)
                .map(|(&u, &c)| crate::layer_steps::LayerStep { u, counts: vec![c] })
                .collect(),
        )
    }

    /// GARANTIZA: entre dos hitos la densidad pinta la cuenta del hito ANTERIOR (no una rampa hacia
    /// la final) y en el hito, la suya.
    #[test]
    fn la_densidad_entre_hitos_usa_la_cuenta_del_hito_anterior() {
        let lut = DensityLut::new(DEFAULT_BASE);
        let steps = steps_of(&[0.0, 0.4, 1.0], &[1, 2, 4]);
        let normals = vec![light_direction().to_array(); 3];
        let (mut t, mut a) = (Vec::new(), Vec::new());
        let color = |bar: f64, t: &mut Vec<[f32; 4]>, a: &mut Vec<[f32; 4]>| {
            density_colors_into(t, a, &normals, &lut, Some(&steps), bar);
            t[0]
        };
        let expected = |layers: f32| density_face_colors(&lut, layers, light_direction())[0];
        assert_eq!(color(0.6, &mut t, &mut a), expected(2.0), "tramo 2: se ve el hito de 2 capas");
        assert_eq!(color(0.2, &mut t, &mut a), expected(1.0));
        assert_eq!(color(0.4, &mut t, &mut a), expected(2.0), "en el hito, la suya");
        assert_eq!(color(1.0, &mut t, &mut a), expected(4.0), "la figura final");
        assert_eq!(color(0.0, &mut t, &mut a), expected(1.0), "papel plano");
    }

    /// GARANTIZA: sin escalones (sin datos de capas) todo es 1 capa, sea cual sea la barra.
    #[test]
    fn la_densidad_sin_escalones_es_una_capa() {
        let lut = DensityLut::new(DEFAULT_BASE);
        let normals = vec![light_direction().to_array(); 6];
        let (mut t, mut a) = (Vec::new(), Vec::new());
        let one = density_face_colors(&lut, 1.0, light_direction())[0];
        for bar in [0.0, 0.5, 1.0, f64::NAN] {
            density_colors_into(&mut t, &mut a, &normals, &lut, None, bar);
            assert!(t.iter().all(|c| *c == one), "barra {bar}");
        }
    }

    /// GARANTIZA: el relieve oscurece como mucho el 18 %, nada de cara a la luz y más cuanto más
    /// se aparta la cara.
    #[test]
    fn relief_is_a_mild_darkening_that_follows_the_normal() {
        let toward = relief(light_direction());
        let away = relief(-light_direction());
        assert!((toward - 1.0).abs() < 1e-6, "de cara a la luz: {toward}");
        assert!((away - (1.0 - RELIEF * (1.0 - AMBIENT))).abs() < 1e-5, "de espaldas: {away}");
        let side = relief(Vec3::X);
        assert!(away < side && side < toward);
        assert!(away >= 1.0 - RELIEF);
    }

    /// GARANTIZA: el color de cada región sale de su número REAL de capas (1, 2, 3, 4, 5, 6 y 9):
    /// más capas = más oscuro; 5 o más comparten el nivel más oscuro; con la barra en 0 todas son
    /// 1 capa; y el tono NO depende del orden de los triángulos.
    #[test]
    fn each_region_takes_its_tone_from_its_real_layer_count() {
        let lut = DensityLut::new(DEFAULT_BASE);
        let counts = [1_u32, 2, 3, 4, 5, 6, 9];
        let normals = vec![light_direction().to_array(); 3 * counts.len()];
        let (mut toward, mut away) = (Vec::new(), Vec::new());
        let fin = |c: &[u32]| {
            LayerSteps::new(vec![crate::layer_steps::LayerStep { u: 1.0, counts: c.to_vec() }])
        };
        density_colors_into(&mut toward, &mut away, &normals, &lut, Some(&fin(&counts)), 1.0);
        assert_eq!((toward.len(), away.len()), (21, 21));
        let tone = |t: usize| toward[3 * t];
        for t in 0..4 {
            assert!(tone(t + 1)[0] < tone(t)[0], "{} capas no es mas oscuro que {}", t + 2, t + 1);
        }
        for t in 4..7 {
            assert_eq!(tone(t), tone(4), "5 o mas capas = el mismo nivel");
        }
        for t in 0..7 {
            assert_eq!(&toward[3 * t..3 * t + 3], &[tone(t); 3], "los tres vértices iguales");
        }
        // El orden de los triángulos no importa: se invierte y cada cuenta conserva su tono.
        let rev: Vec<u32> = counts.iter().rev().copied().collect();
        let (mut t2, mut a2) = (Vec::new(), Vec::new());
        density_colors_into(&mut t2, &mut a2, &normals, &lut, Some(&fin(&rev)), 1.0);
        for (i, n) in counts.iter().enumerate() {
            let j = rev.iter().position(|m| m == n).unwrap();
            assert_eq!(t2[3 * j], toward[3 * i]);
        }
        // Una cuenta que falta cuenta como 1 capa.
        density_colors_into(&mut t2, &mut a2, &normals, &lut, Some(&fin(&[])), 1.0);
        assert_eq!(t2[0], toward[0]);
    }

    /// GARANTIZA: los dos lados llevan el mismo tono y solo cambia el relieve: de espaldas a la
    /// luz el lado es más oscuro, nunca más claro, y alfa = 1.
    #[test]
    fn both_sides_share_the_tone_and_differ_only_by_relief() {
        let lut = DensityLut::new(DEFAULT_BASE);
        let [t, a] = density_face_colors(&lut, 3.0, light_direction());
        assert_eq!((t[3], a[3]), (1.0, 1.0));
        for i in 0..3 {
            assert!(a[i] <= t[i] + 1e-6);
            assert!(a[i] >= t[i] * (1.0 - RELIEF) - 1e-5);
        }
    }

    /// GARANTIZA: cambiar el color base solo cambia los colores; la longitud (la geometría que los
    /// acompaña) es la misma y se reusa la capacidad de los búferes.
    #[test]
    fn a_new_base_color_changes_only_the_colors() {
        let normals = vec![Vec3::Y.to_array(); 12];
        let (mut t, mut a) = (Vec::new(), Vec::new());
        let two =
            LayerSteps::new(vec![crate::layer_steps::LayerStep { u: 1.0, counts: vec![2; 4] }]);
        density_colors_into(
            &mut t,
            &mut a,
            &normals,
            &DensityLut::new(BASES[0].1),
            Some(&two),
            1.0,
        );
        let (before, ptr) = (t.clone(), t.as_ptr());
        density_colors_into(
            &mut t,
            &mut a,
            &normals,
            &DensityLut::new(BASES[1].1),
            Some(&two),
            1.0,
        );
        assert_eq!(t.len(), before.len());
        assert_ne!(t, before, "otro color");
        assert_eq!(t.as_ptr(), ptr, "mismo búfer");
    }
}
