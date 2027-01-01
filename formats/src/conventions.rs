//! Convenciones de COLOR que un patrón estructural puede usar, y la lectura de los roles.
//!
//! Un PDF de Lang no colorea por monte/valle sino por ESTRUCTURA (contornos, crestas, bisagras,
//! referencias): leer esos colores como M/V inventa una asignación que el autor no dibujó. Este
//! módulo decide, a partir de los colores y del criterio de Maekawa, si el fichero usa una
//! convención estructural conocida. Está pensado para crecer: una convención nueva es una
//! variante de [`Convention`] y su paleta en [`Hue::from_rgb`], sin tocar el importador.

use engine::assignment::role::CreaseRole;
use engine::cp::{CreaseAssignment, CreasePattern};

/// La clase de color de un trazo, en la paleta de las convenciones conocidas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hue {
    Green,
    Brown,
    Red,
    Blue,
    /// Gris neutro (referencia de construcción).
    Gray,
    Black,
    /// Cualquier color fuera de la paleta conocida.
    Other,
}

/// Convención estructural reconocida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Convention {
    /// Robert Lang: verde y marrón = contornos (alternan paridad), rojo = crestas, azul =
    /// bisagras, gris = referencia, negro = borde.
    Lang,
}

/// Los colores de la paleta de Lang en RGB 0..1: los CMYK del `dragon.pdf` real
/// (`0.68 0 0.9 0`, `0.28 0.42 0.57 0`, `0 0.87 0.83 0`, `0.65 0.55 0 0`) pasados a RGB como los
/// lee el importador. [S]: una sola fuente medida; Lang no los publica.
const LANG_PALETTE: [(Hue, (f64, f64, f64)); 4] = [
    (Hue::Green, (0.32, 1.0, 0.10)),
    (Hue::Brown, (0.72, 0.58, 0.43)),
    (Hue::Red, (1.0, 0.13, 0.17)),
    (Hue::Blue, (0.35, 0.45, 1.0)),
];

/// Radio (distancia euclídea en RGB 0..1) dentro del cual un color cuenta como de la paleta.
/// Las parejas de la paleta están a >= 0,59 entre sí, pero el AZUL de ORIPA (0,2, 0,45, 0,9)
/// queda a 0,18 del azul de Lang y su rojo a 0,19: un radio holgado los confundiría. Los colores
/// del `dragon.pdf` caen a 0 de su centro, así que 0,1 los toma y deja fuera los de ORIPA.
const HUE_RADIUS: f64 = 0.1;

impl Hue {
    /// Clasifica un color RGB 0..1. El gris y el negro se miran aparte porque no tienen tono.
    pub fn from_rgb((r, g, b): (f64, f64, f64)) -> Hue {
        if !is_coloured((r, g, b)) {
            let l = (r + g + b) / 3.0;
            if l < 0.15 {
                return Hue::Black;
            }
            if l <= 0.85 {
                return Hue::Gray;
            }
            return Hue::Other;
        }
        LANG_PALETTE
            .iter()
            .map(|&(h, c)| (h, ((r - c.0).powi(2) + (g - c.1).powi(2) + (b - c.2).powi(2)).sqrt()))
            .filter(|&(_, d)| d <= HUE_RADIUS)
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map_or(Hue::Other, |(h, _)| h)
    }
}

/// ¿Tiene tono? Un azul marino apagado separa poco los canales, pero en proporción a lo oscuro
/// que es separa mucho: la auxiliar de este proyecto se queda en 0,27 y el `#303161` de un patrón
/// de Lang llega a 0,5.
pub(crate) fn is_coloured((r, g, b): (f64, f64, f64)) -> bool {
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    high - low > 0.20 || (high >= 0.3 && high - low > 0.4 * high)
}

/// Decide la convención: la asignación leída NO es monte/valle (criterio de Maekawa) Y todos los
/// colores caen en la paleta de la convención, con al menos un color estructural.
pub fn detect(
    not_mountain_valley: bool,
    hues: impl IntoIterator<Item = Hue>,
) -> Option<Convention> {
    if !not_mountain_valley {
        return None;
    }
    let mut estructural = false;
    for h in hues {
        match h {
            Hue::Other => return None,
            Hue::Green | Hue::Brown | Hue::Red | Hue::Blue => estructural = true,
            Hue::Gray | Hue::Black => {}
        }
    }
    estructural.then_some(Convention::Lang)
}

/// Los roles de un patrón cuya asignación es REAL (FOLD, `.cp`, SVG, PNG): M/V ⇒ `MvReal`,
/// borde y corte ⇒ `Border`, auxiliar/sin asignar (`Flat`) ⇒ `Reference`. Un rol por pliegue,
/// en el orden de `cp.creases`; no toca la asignación.
pub fn roles_from_assignments(cp: &CreasePattern) -> Vec<CreaseRole> {
    cp.creases
        .iter()
        .map(|c| match c.assignment {
            CreaseAssignment::Mountain | CreaseAssignment::Valley => CreaseRole::MvReal,
            CreaseAssignment::Border | CreaseAssignment::Cut => CreaseRole::Border,
            CreaseAssignment::Flat => CreaseRole::Reference,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Los colores del `dragon.pdf` real (CMYK pasados a RGB como los lee el importador).
    fn cmyk((c, m, y, k): (f64, f64, f64, f64)) -> (f64, f64, f64) {
        let canal = |x: f64| ((1.0 - x) * (1.0 - k)).clamp(0.0, 1.0);
        (canal(c), canal(m), canal(y))
    }

    #[test]
    fn detecta_lang_por_paleta_y_maekawa() {
        let dragon = [
            Hue::from_rgb(cmyk((0.68, 0.0, 0.9, 0.0))),
            Hue::from_rgb(cmyk((0.28, 0.42, 0.57, 0.0))),
            Hue::from_rgb(cmyk((0.0, 0.87, 0.83, 0.0))),
            Hue::from_rgb(cmyk((0.65, 0.55, 0.0, 0.0))),
            Hue::from_rgb(cmyk((0.0, 0.0, 0.0, 0.5))),
            Hue::from_rgb(cmyk((0.0, 0.0, 0.0, 1.0))),
        ];
        assert_eq!(
            dragon,
            [Hue::Green, Hue::Brown, Hue::Red, Hue::Blue, Hue::Gray, Hue::Black],
            "cada color del dragón cae en su clase"
        );
        // paleta de Lang + Maekawa roto => Lang.
        assert_eq!(detect(true, dragon), Some(Convention::Lang));
        // Maekawa se cumple (la asignación leída ES monte/valle) => sin convención.
        assert_eq!(detect(false, dragon), None);
        // un color fuera de la paleta => sin convención, aunque Maekawa falle.
        let con_otro = dragon.into_iter().chain([Hue::Other]);
        assert_eq!(detect(true, con_otro), None);
        // solo negro y gris no es una convención estructural.
        assert_eq!(detect(true, [Hue::Black, Hue::Gray]), None);
        // sin trazos tampoco.
        assert_eq!(detect(true, []), None);
        // los colores de ORIPA (monte rojo, valle azul) NO son la paleta de Lang.
        assert_eq!(Hue::from_rgb((0.851, 0.251, 0.200)), Hue::Other);
        assert_eq!(Hue::from_rgb((0.2, 0.451, 0.902)), Hue::Other);
        assert_eq!(Hue::from_rgb((1.0, 1.0, 1.0)), Hue::Other, "el blanco no es nada");
    }
}
