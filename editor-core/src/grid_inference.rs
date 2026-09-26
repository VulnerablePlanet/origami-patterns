//! Inferencia de rejilla por fracciones continuas (Front B, spec
//! `grid-inference`): deduce [`GridFamilies`] de las coordenadas de un
//! patrón importado, o declara que no hay rejilla detectable — NUNCA
//! inventa una (ni un patrón a 22.5°, ni un desbordamiento del tope).
//!
//! LÍMITE DECLARADO: el denominador de cada fracción está acotado a
//! [`MAX_DENOMINATOR`], y el m.c.m. por eje se corta al superarlo — ver
//! [`GridNote::NoGridDetected`]. Es la misma familia de límite que el
//! «no hay rejilla a 22.5°» del ADR-0006 (`document.rs`, doc de
//! [`crate::document::GridFamilies`]): geometría, no un defecto.

use crate::document::{GridFamilies, GridSpec};

/// Un segmento del patrón como par de extremos `(x, y)`: la forma que reciben
/// [`infer_grid_families`] e [`infer_grid_spec`] para buscar la familia
/// `diag45`. Mismo nombre que el alias local de `constraints.rs` — el tipo
/// literal en las firmas es lo que `clippy::type_complexity` rechaza.
pub type Seg = ((f64, f64), (f64, f64));

/// Tope del denominador aceptado en la aproximación por fracciones
/// continuas (Decisión 3 del diseño). Patrones reales no necesitan más
/// finura, y pone techo a un m.c.m. que de otro modo podría dispararse.
pub const MAX_DENOMINATOR: u32 = 512;

/// Tolerancia RELATIVA propia de esta inferencia — DELIBERADAMENTE distinta
/// de [`crate::import::RELATIVE_TOLERANCE`] (`1e-9`): esa pregunta «¿es el
/// mismo papel?», esta pregunta «¿es la misma fracción racional?» y debe
/// absorber el redondeo decimal de ficheros ajenos (`0.333333` → 1/3).
pub const GRID_TOLERANCE: f64 = 1e-6;

/// Eje de rejilla sobre el que se informa un [`GridNote`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridAxis {
    Vertical,
    Horizontal,
    Diag45,
}

/// Resultado OBSERVABLE de que una familia no obtuvo rejilla — nunca se
/// finge una división inventada.
#[derive(Debug, Clone, PartialEq)]
pub enum GridNote {
    NoGridDetected { axis: GridAxis, reason: String },
}

/// Aproxima `value` (se espera en `[0,1]`) por la MEJOR fracción `n/d` con
/// `d <= MAX_DENOMINATOR`, vía el algoritmo clásico de convergentes de
/// fracciones continuas. Devuelve el denominador `d` si el error relativo
/// final está dentro de [`GRID_TOLERANCE`]; `None` si ninguna fracción
/// acotada se ajusta (patrón a 22.5°, ruido, etc. — nunca se inventa).
fn continued_fraction_denominator(value: f64) -> Option<u32> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return None;
    }
    // Casos borde exactos: extremos de la celda.
    if value.abs() <= GRID_TOLERANCE {
        return Some(1); // 0/1
    }
    if (1.0 - value).abs() <= GRID_TOLERANCE {
        return Some(1); // 1/1
    }

    // Convergentes p_k/q_k por la recurrencia estándar, cortando en cuanto
    // el denominador se pasaría del tope — el ÚLTIMO convergente dentro del
    // tope es la mejor aproximación que podemos ofrecer.
    let (mut h_prev, mut h_curr): (u64, u64) = (0, 1);
    let (mut k_prev, mut k_curr): (u64, u64) = (1, 0);
    let mut xi = value;
    let mut best_k = 1u64;

    for _ in 0..64 {
        let a = xi.floor();
        if !a.is_finite() || a < 0.0 || a > u64::MAX as f64 {
            break;
        }
        let a_u = a as u64;
        let (Some(h_next), Some(k_next)) = (
            a_u.checked_mul(h_curr).and_then(|v| v.checked_add(h_prev)),
            a_u.checked_mul(k_curr).and_then(|v| v.checked_add(k_prev)),
        ) else {
            break;
        };
        if k_next == 0 || k_next > MAX_DENOMINATOR as u64 {
            break;
        }
        h_prev = h_curr;
        h_curr = h_next;
        k_prev = k_curr;
        k_curr = k_next;
        best_k = k_curr;

        let frac = xi - a;
        if frac.abs() < 1e-15 {
            break;
        }
        xi = 1.0 / frac;
    }

    if best_k == 0 {
        return None;
    }
    let approx = h_curr as f64 / best_k as f64;
    // `GRID_TOLERANCE` es RELATIVA A LA EXTENSIÓN (Decisión 3 del diseño),
    // no al valor de la coordenada: `value` YA está normalizado a `[0,1]`
    // sobre esa extensión, así que comparar el error ABSOLUTO aquí es
    // exactamente comparar "relativo a la extensión" — y evita que el error
    // relativo AL VALOR se dispare cerca de 0 (o el borde ±1e-6 de
    // redondeo que produciría un error relativo puro para 0.333333 ≈ 1/3).
    let abs_err = (approx - value).abs();
    if abs_err <= GRID_TOLERANCE {
        Some(best_k as u32)
    } else {
        None
    }
}

/// m.c.m. de dos denominadores, cortado en [`MAX_DENOMINATOR`]. `None` si
/// el resultado (o el producto intermedio) se pasa del tope — el
/// desbordamiento observable de la spec, nunca una rejilla inventada.
fn lcm_capped(a: u32, b: u32) -> Option<u32> {
    fn gcd(mut a: u32, mut b: u32) -> u32 {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    }
    let g = gcd(a, b);
    if g == 0 {
        return None;
    }
    let l = (a / g).checked_mul(b)?;
    if l > MAX_DENOMINATOR {
        None
    } else {
        Some(l)
    }
}

/// Infiere las divisiones de UN eje: cada coordenada normalizada a `[0,1]`
/// se aproxima por fracciones continuas y las divisiones son el m.c.m. de
/// los denominadores encontrados. `coords` vacío ⇒ `0` sin nota (no hay
/// datos que decidan nada, no es un fallo de detección).
fn infer_axis_divisions(coords: &[f64], axis: GridAxis) -> (u32, Option<GridNote>) {
    if coords.is_empty() {
        return (0, None);
    }
    let mut lcm: u32 = 1;
    for &c in coords {
        let Some(denom) = continued_fraction_denominator(c) else {
            return (
                0,
                Some(GridNote::NoGridDetected {
                    axis,
                    reason: format!(
                        "coordenada {c:.6} no ajusta a ninguna fracción con denominador \
                         ≤ {MAX_DENOMINATOR} dentro de la tolerancia — límite geométrico \
                         (p. ej. un pliegue a 22.5°, ADR-0006), no un fallo"
                    ),
                }),
            );
        };
        match lcm_capped(lcm, denom) {
            Some(next) => lcm = next,
            None => {
                return (
                    0,
                    Some(GridNote::NoGridDetected {
                        axis,
                        reason: format!(
                            "el m.c.m. de los denominadores supera el tope de \
                             {MAX_DENOMINATOR}: desbordamiento, no se inventa rejilla"
                        ),
                    }),
                );
            }
        }
    }
    (lcm, None)
}

/// Infiere [`GridFamilies`] a partir de la geometría de un patrón:
/// `vertices` (para `vertical`/`horizontal`, normalizados por `paper_extent`)
/// y `segments` (para `diag45`: se buscan pliegues de pendiente `±1`, y su
/// desplazamiento `x∓y` se normaliza por el lado mayor del papel — el mismo
/// retículo propio que usa [`crate::document::EditorDocument::grid_steps`]).
/// Devuelve también las [`GridNote`] de cada familia que no sobrevivió.
pub fn infer_grid_families(
    paper_extent: (f64, f64),
    vertices: &[(f64, f64)],
    segments: &[Seg],
) -> (GridFamilies, Vec<GridNote>) {
    let (w, h) = paper_extent;
    let mut notes = Vec::new();

    let vertical = if w > 0.0 {
        let xs: Vec<f64> = vertices.iter().map(|p| (p.0 / w).clamp(0.0, 1.0)).collect();
        let (n, note) = infer_axis_divisions(&xs, GridAxis::Vertical);
        if let Some(note) = note {
            notes.push(note);
        }
        n
    } else {
        0
    };

    let horizontal = if h > 0.0 {
        let ys: Vec<f64> = vertices.iter().map(|p| (p.1 / h).clamp(0.0, 1.0)).collect();
        let (n, note) = infer_axis_divisions(&ys, GridAxis::Horizontal);
        if let Some(note) = note {
            notes.push(note);
        }
        n
    } else {
        0
    };

    let diag_size = w.max(h);
    let diag45 = if diag_size > 0.0 {
        // Pendiente ±1 (spec: "MUST detectarse pendiente ±1 para diag45").
        // El desplazamiento de la recta (`x - y` para pendiente +1, `x + y`
        // para pendiente -1) es constante a lo largo de esa recta; se
        // normaliza al `[0,1]` del retículo diagonal (lado mayor, como
        // `grid_steps`) y se infiere igual que un eje ortogonal.
        let offsets: Vec<f64> = segments
            .iter()
            .filter_map(|(a, b)| {
                let dx = b.0 - a.0;
                let dy = b.1 - a.1;
                if dx.abs() <= f64::EPSILON && dy.abs() <= f64::EPSILON {
                    return None;
                }
                let len = (dx * dx + dy * dy).sqrt();
                let slope_err_pos = (dy - dx).abs() / len; // pendiente +1
                let slope_err_neg = (dy + dx).abs() / len; // pendiente -1

                // El desplazamiento (`x - y` a pendiente +1, `x + y` a
                // pendiente -1) es constante a lo largo de la recta; se
                // normaliza al lado mayor y se envuelve a `[0,1)` —
                // `rem_euclid` trata igual el desplazamiento negativo (una
                // recta a pendiente +1 puede cruzar bajo el origen).
                if slope_err_pos <= GRID_TOLERANCE {
                    Some(((a.0 - a.1) / diag_size).rem_euclid(1.0))
                } else if slope_err_neg <= GRID_TOLERANCE {
                    Some(((a.0 + a.1) / diag_size).rem_euclid(1.0))
                } else {
                    None
                }
            })
            .collect();
        if offsets.is_empty() {
            0
        } else {
            let (n, note) = infer_axis_divisions(&offsets, GridAxis::Diag45);
            if let Some(note) = note {
                notes.push(note);
            }
            n
        }
    } else {
        0
    };

    (GridFamilies { vertical, horizontal, diag45 }, notes)
}

/// Infiere el [`GridSpec`] HONESTO: si ninguna familia sobrevive, el
/// resultado es [`GridSpec::Off`] — nunca `Explicit(GridFamilies{0,0,0})`,
/// que [`crate::document::EditorDocument::grid_spec`] releería como
/// `Inherit` (la ambigüedad que Decisión 1 del diseño existe para resolver).
pub fn infer_grid_spec(
    paper_extent: (f64, f64),
    vertices: &[(f64, f64)],
    segments: &[Seg],
) -> (GridSpec, Vec<GridNote>) {
    let (families, notes) = infer_grid_families(paper_extent, vertices, segments);
    let spec = if families.is_empty() { GridSpec::Off } else { GridSpec::Explicit(families) };
    (spec, notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA (spec grid-inference, "inferencia por fracciones
    /// continuas"): vértices que caen en una rejilla de 16 divisiones por
    /// eje se infieren como 16 tanto en `vertical` como en `horizontal`.
    #[test]
    fn rejilla_de_16_se_infiere_16() {
        let paper_extent = (2.0, 2.0);
        // 0/16 (denom 1), 1/16 (denom 16) y 16/16 (denom 1): m.c.m. = 16.
        let vertices = [(0.0, 0.0), (2.0 / 16.0, 2.0 / 16.0), (2.0, 2.0)];
        let (families, notes) = infer_grid_families(paper_extent, &vertices, &[]);
        assert_eq!((families.vertical, families.horizontal), (16, 16));
        assert!(notes.is_empty(), "rejilla regular: sin notas de fallo");
    }

    /// GARANTIZA (spec grid-inference, "tolerancia propia... redondeo
    /// decimal de fichero ajeno no rompe la detección"): una coordenada
    /// redondeada a 6 decimales (`0.333333`, el 1/3 que escribiría un
    /// exportador ajeno) se sigue reconociendo como 1/3 bajo
    /// `GRID_TOLERANCE = 1e-6` — TRIANGULA la 16 de arriba con un
    /// denominador distinto y una entrada que NO es exacta en f64.
    #[test]
    fn redondeo_decimal_de_fichero_ajeno_no_rompe_la_deteccion() {
        let paper_extent = (1.0, 1.0);
        let vertices = [(0.0, 0.0), (0.333333, 0.666667), (1.0, 1.0)];
        let (families, notes) = infer_grid_families(paper_extent, &vertices, &[]);
        assert_eq!(families.vertical, 3, "0.333333 se reconoce como 1/3");
        assert_eq!(families.horizontal, 3, "0.666667 se reconoce como 2/3, m.c.m. con 1 y 1 es 3");
        assert!(notes.is_empty());
    }

    /// GARANTIZA (spec grid-inference, límite declarado ADR-0006): un
    /// patrón con pliegues a múltiplos de 22.5° NO tiene fracción racional
    /// simple del papel — las coordenadas son combinaciones de
    /// `sin`/`cos`/`tan` de 22.5°, irracionales, y ninguna se ajusta a un
    /// denominador ≤ 512 dentro de `GRID_TOLERANCE`. El resultado MUST ser
    /// `GridSpec::Off`, con al menos una `NoGridDetected` que lo explique
    /// como límite GEOMÉTRICO, no como fallo.
    #[test]
    fn a_22_5_grados_se_declara_sin_rejilla() {
        let angle = 22.5_f64.to_radians();
        let (sin, cos, tan) = (angle.sin(), angle.cos(), angle.tan()); // tan = sqrt(2)-1
        let paper_extent = (1.0, 1.0);
        let vertices = [(0.0, 0.0), (1.0, tan), (tan, 1.0), (cos, sin)];
        let (spec, notes) = infer_grid_spec(paper_extent, &vertices, &[]);
        assert_eq!(spec, GridSpec::Off, "22.5° no ofrece fracción racional simple del papel");
        assert!(
            notes.iter().any(|GridNote::NoGridDetected { reason, .. }| reason
                .contains("límite geométrico")),
            "la nota debe explicarlo como límite geométrico (ADR-0006), no como fallo: {notes:?}"
        );
    }

    /// GARANTIZA (spec grid-inference, "sin rejilla es un resultado
    /// observable"): tres coordenadas exactas de denominadores coprimos
    /// (7, 11, 13) fuerzan un m.c.m. de 1001 — por encima del tope de 512 —
    /// así que esa familia queda en 0 con `NoGridDetected` explicando el
    /// desbordamiento, NUNCA una rejilla inventada.
    #[test]
    fn mcm_por_encima_del_tope_no_inventa_rejilla() {
        let paper_extent = (1.0, 1.0);
        // Denominadores individuales 7, 11 y 13 (cada uno perfectamente
        // representable dentro del tope de 512), pero coprimos entre sí:
        // m.c.m.(7, 11) = 77, m.c.m.(77, 13) = 1001 > 512.
        let vertices = [(1.0 / 7.0, 0.0), (1.0 / 11.0, 0.0), (1.0 / 13.0, 0.0)];
        let (families, notes) = infer_grid_families(paper_extent, &vertices, &[]);
        assert_eq!(families.vertical, 0, "m.c.m.(7,11,13) = 1001 > 512: no se inventa rejilla");
        assert!(
            notes.iter().any(|GridNote::NoGridDetected { axis, reason }| {
                *axis == GridAxis::Vertical && reason.contains("desbordamiento")
            }),
            "la nota debe explicar el desbordamiento del m.c.m.: {notes:?}"
        );
    }

    /// GARANTIZA el caso POSITIVO de la familia diagonal, que ningún test
    /// ejercitaba: todos pasaban `segments` vacíos, y el único camino que la
    /// tocaba (en `client`) solo probaba que NO sale.
    ///
    /// Cada pliegue deja una HUELLA distinta en el m.c.m., para que el test
    /// distinga QUÉ se rompió y no solo que algo cambió:
    /// - +1 por el origen → 1; +1 a 1/4 → 4; −1 a 1/3 → 3. Esperado: 12.
    /// - sin la detección de −1 saldría 4; sin la de +1, 3.
    /// - el señuelo de pendiente 1/2 caería en 1/5 si el filtro de pendiente
    ///   dejara pasar cualquier recta: saldría 60.
    #[test]
    fn pliegues_a_45_grados_dan_rejilla_diagonal() {
        let paper_extent = (1.0, 1.0);
        let segments: [Seg; 4] = [
            ((0.0, 0.0), (1.0, 1.0)),             // +1, desplazamiento x-y = 0
            ((0.25, 0.0), (1.0, 0.75)),           // +1, desplazamiento 1/4
            ((1.0 / 3.0, 0.0), (0.0, 1.0 / 3.0)), // -1, desplazamiento x+y = 1/3
            ((0.2, 0.0), (1.0, 0.4)),             // pendiente 1/2: señuelo, no es diagonal
        ];
        let vertices = [(0.0, 0.0), (1.0, 1.0)];
        let (families, notes) = infer_grid_families(paper_extent, &vertices, &segments);
        assert_eq!(families.diag45, 12, "m.c.m.(1, 4, 3) = 12; el señuelo no cuenta");
        assert!(
            !notes.iter().any(|GridNote::NoGridDetected { axis, .. }| *axis == GridAxis::Diag45),
            "la diagonal SÍ se detectó: no hay nota de que falte: {notes:?}"
        );
    }
}
