//! Corte DESTRUCTIVO del contorno del papel: partir la hoja con una línea.
//!
//! Es la mitad geométrica de la decisión «el papel es lo que queda tras los
//! cortes»: aquí solo se PARTE el polígono en dos; qué mitad se conserva es
//! política de la herramienta, no de este módulo (ver [`split_outline`]).
//!
//! CONVIVENCIA CON EL KIRIGAMI (ADR-0003), decidida por GEOMETRÍA y sin modos
//! nuevos: un corte que va de BORDE A BORDE parte el papel y se resuelve aquí;
//! un corte INTERIOR —una ranura que no llega a separar— no puede recortar nada
//! y sigue siendo el `SegmentAssignment::Cut` de siempre, que el motor convierte
//! en cirugía topológica al simular. Este módulo devuelve
//! [`CutError::NotBorderToBorder`] para ese caso, que es la señal de «esto es
//! kirigami, no un recorte».
//!
//! LÍMITE DECLARADO: solo se admiten cortes que cruzan el contorno EXACTAMENTE
//! dos veces. Con un polígono cóncavo una recta puede producir tres o más
//! trozos, y «las dos mitades» dejaría de tener sentido; eso sale como
//! [`CutError::MultiplePieces`] en vez de devolver un polígono con puentes de
//! anchura cero, que es lo que haría un recorte ingenuo.

/// Punto del contorno en coordenadas de papel.
pub type Point = (f64, f64);

/// Tolerancia relativa para decidir de qué lado de la recta cae un vértice.
/// Por debajo de esto el vértice se considera SOBRE la recta (ni un lado ni el
/// otro), que es lo que evita duplicar esquinas al cortar justo por una.
const SIDE_EPSILON: f64 = 1e-12;

/// Errores del recorte, siempre explicables (nunca panic) — mismo estilo que
/// `DocumentError`: enum simple con `Display` a mano, sin dependencias nuevas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CutError {
    /// El corte no ABARCA el papel: alguno de sus extremos queda estrictamente
    /// dentro del contorno, así que no separa nada. Es el caso de la ranura
    /// KIRIGAMI (ADR-0003) — una señal de a quién le toca, no un fallo.
    NotBorderToBorder,
    /// Contorno cóncavo partido en más de dos trozos por la misma recta.
    MultiplePieces { crossings: usize },
    /// Una de las mitades no tiene área utilizable (corte tangente a un borde).
    DegenerateResult,
    /// Contorno inválido (menos de 3 esquinas o coordenadas no finitas).
    InvalidOutline,
}

impl std::fmt::Display for CutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CutError::NotBorderToBorder => {
                write!(f, "el corte no atraviesa el papel de borde a borde")
            }
            CutError::MultiplePieces { crossings } => write!(
                f,
                "el corte parte el papel en más de dos trozos ({crossings} cruces)"
            ),
            CutError::DegenerateResult => write!(f, "el corte no deja dos trozos con área"),
            CutError::InvalidOutline => write!(f, "contorno de papel inválido"),
        }
    }
}

/// Las dos mitades en que una recta parte el contorno.
#[derive(Debug, Clone, PartialEq)]
pub struct Halves {
    /// Mitad a la IZQUIERDA de la dirección `a → b` (producto cruzado > 0).
    pub left: Vec<Point>,
    /// Mitad a la DERECHA de la dirección `a → b`.
    pub right: Vec<Point>,
}

/// Área con signo del polígono (shoelace). Positiva si va en sentido antihorario.
pub fn signed_area(poly: &[Point]) -> f64 {
    let n = poly.len();
    let mut acc = 0.0;
    for i in 0..n {
        let (x0, y0) = poly[i];
        let (x1, y1) = poly[(i + 1) % n];
        acc += x0 * y1 - x1 * y0;
    }
    0.5 * acc
}

/// Área (siempre positiva) del polígono.
pub fn area(poly: &[Point]) -> f64 {
    signed_area(poly).abs()
}

/// De qué lado de la recta dirigida `a → b` cae `p`: `+1` izquierda, `-1`
/// derecha, `0` sobre la recta (dentro de la tolerancia relativa al tamaño del
/// corte, para que un vértice tocado por el corte no se duplique).
fn side_of(a: Point, b: Point, p: Point, scale: f64) -> i32 {
    let cross = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
    let tol = SIDE_EPSILON * scale.max(1.0);
    if cross > tol {
        1
    } else if cross < -tol {
        -1
    } else {
        0
    }
}

/// Punto donde el segmento `p → q` corta la recta `a → b` (se llama solo cuando
/// se sabe que cambian de lado, así que el denominador no es cero).
fn line_intersection(a: Point, b: Point, p: Point, q: Point) -> Point {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let num = dx * (p.1 - a.1) - dy * (p.0 - a.0);
    let den = dx * (q.1 - p.1) - dy * (q.0 - p.0);
    let t = if den.abs() > f64::MIN_POSITIVE { -num / den } else { 0.0 };
    (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t)
}

/// ¿`p` cae sobre el contorno (a menos de `tol` de alguna arista)?
fn on_boundary(poly: &[Point], p: Point, tol: f64) -> bool {
    let n = poly.len();
    (0..n).any(|i| {
        let (x0, y0) = poly[i];
        let (x1, y1) = poly[(i + 1) % n];
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = dx * dx + dy * dy;
        if len2 <= 0.0 {
            return (p.0 - x0).hypot(p.1 - y0) <= tol;
        }
        let t = (((p.0 - x0) * dx + (p.1 - y0) * dy) / len2).clamp(0.0, 1.0);
        (p.0 - (x0 + dx * t)).hypot(p.1 - (y0 + dy * t)) <= tol
    })
}

/// ¿`p` está DENTRO del contorno? (lanzamiento de rayo; el borde lo decide
/// `on_boundary`, que se consulta antes).
fn inside(poly: &[Point], p: Point) -> bool {
    let n = poly.len();
    let mut hit = false;
    for i in 0..n {
        let (x0, y0) = poly[i];
        let (x1, y1) = poly[(i + 1) % n];
        if (y0 > p.1) != (y1 > p.1) {
            let x = x0 + (p.1 - y0) / (y1 - y0) * (x1 - x0);
            if p.0 < x {
                hit = !hit;
            }
        }
    }
    hit
}

/// Parte el contorno con la RECTA que pasa por `a` y `b`.
///
/// Devuelve las dos mitades, etiquetadas por el lado de la dirección `a → b`.
/// NO decide cuál se conserva: esa es política de la herramienta, y dejarla
/// fuera mantiene este módulo puramente geométrico y testeable.
///
/// La recta se considera INFINITA a efectos de partir: un corte dibujado de
/// borde a borde ya la determina, y extenderla evita depender de que el usuario
/// clave los extremos exactamente en el contorno.
pub fn split_outline(outline: &[Point], a: Point, b: Point) -> Result<Halves, CutError> {
    if outline.len() < 3 || outline.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return Err(CutError::InvalidOutline);
    }
    if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
        return Err(CutError::InvalidOutline);
    }
    let scale = (b.0 - a.0).hypot(b.1 - a.1);
    if scale <= 0.0 {
        return Err(CutError::InvalidOutline);
    }

    // El corte debe ABARCAR el papel: si un extremo queda estrictamente dentro,
    // es una ranura interior y le toca al kirigami (ADR-0003). Esto se decide
    // sobre el SEGMENTO dibujado; el reparto posterior sí usa la recta infinita,
    // para no depender de que el usuario clave los extremos en el contorno.
    let tol = scale * 1e-9;
    let strictly_inside = |p: Point| inside(outline, p) && !on_boundary(outline, p, tol);
    if strictly_inside(a) || strictly_inside(b) {
        return Err(CutError::NotBorderToBorder);
    }

    let n = outline.len();
    let sides: Vec<i32> = outline.iter().map(|&p| side_of(a, b, p, scale)).collect();

    // Cruces del contorno: cambios de lado ESTRICTOS a lo largo del recorrido
    // (los vértices sobre la recta no cuentan por sí solos; lo que cuenta es
    // pasar de un lado al otro).
    let mut crossings = 0usize;
    let mut last = 0i32;
    let mut first = 0i32;
    for i in 0..n {
        let s = sides[i];
        if s != 0 {
            if last != 0 && s != last {
                crossings += 1;
            }
            if first == 0 {
                first = s;
            }
            last = s;
        }
    }
    if last != 0 && first != 0 && last != first {
        crossings += 1; // el cierre del polígono
    }
    match crossings {
        0 | 1 => return Err(CutError::NotBorderToBorder),
        2 => {}
        _ => return Err(CutError::MultiplePieces { crossings }),
    }

    // Recorte por semiplano (Sutherland–Hodgman) a cada lado. Con exactamente
    // dos cruces cada mitad sale como un polígono simple.
    let clip = |keep: i32| -> Vec<Point> {
        let mut out: Vec<Point> = Vec::with_capacity(n + 2);
        for i in 0..n {
            let (p, q) = (outline[i], outline[(i + 1) % n]);
            let (sp, sq) = (sides[i], sides[(i + 1) % n]);
            // Un vértice se conserva si está del lado bueno o SOBRE la recta
            // (el corte pasa por él: es esquina de las dos mitades).
            if sp == keep || sp == 0 {
                out.push(p);
            }
            if sp != 0 && sq != 0 && sp != sq {
                out.push(line_intersection(a, b, p, q));
            }
        }
        out
    };
    let left = clip(1);
    let right = clip(-1);
    if left.len() < 3 || right.len() < 3 {
        return Err(CutError::DegenerateResult);
    }
    let total = area(outline);
    if area(&left) <= total * 1e-9 || area(&right) <= total * 1e-9 {
        return Err(CutError::DegenerateResult);
    }
    Ok(Halves { left, right })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [Point; 4] = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    /// GARANTIZA: partir por la mitad da dos mitades de la MISMA área, y su suma
    /// es el papel entero — no se pierde ni se inventa papel al cortar.
    #[test]
    fn a_middle_cut_halves_the_paper() {
        let h = split_outline(&SQUARE, (1.0, -1.0), (1.0, 3.0)).unwrap();
        assert!(approx(area(&h.left), 2.0), "izquierda: {}", area(&h.left));
        assert!(approx(area(&h.right), 2.0), "derecha: {}", area(&h.right));
        assert!(approx(area(&h.left) + area(&h.right), area(&SQUARE)));
    }

    /// GARANTIZA: cortar una esquina deja el triángulo pequeño y el resto, y las
    /// áreas siguen sumando el total (el caso real de «hacer un octógono»).
    #[test]
    fn cutting_a_corner_keeps_the_areas_consistent() {
        let h = split_outline(&SQUARE, (0.0, 0.5), (0.5, 0.0)).unwrap();
        let (small, big) = if area(&h.left) < area(&h.right) {
            (area(&h.left), area(&h.right))
        } else {
            (area(&h.right), area(&h.left))
        };
        assert!(approx(small, 0.125), "el triangulo de la esquina: {small}");
        assert!(approx(small + big, area(&SQUARE)), "sin perder papel");
    }

    /// GARANTIZA: la etiqueta del lado sigue la DIRECCIÓN del corte — invertirlo
    /// intercambia las mitades. Es lo que permite que la herramienta decida qué
    /// conservar a partir del gesto.
    #[test]
    fn the_sides_follow_the_cut_direction() {
        let a = split_outline(&SQUARE, (1.0, -1.0), (1.0, 3.0)).unwrap();
        let b = split_outline(&SQUARE, (1.0, 3.0), (1.0, -1.0)).unwrap();
        assert!(approx(area(&a.left), area(&b.right)), "invertir intercambia lados");
        assert!(approx(area(&a.right), area(&b.left)));
    }

    /// GARANTIZA: un corte INTERIOR no es un recorte — es la señal de que sigue
    /// siendo una ranura kirigami (ADR-0003), no un fallo.
    #[test]
    fn an_interior_cut_is_not_a_reshape() {
        let err = split_outline(&SQUARE, (0.5, 0.5), (1.5, 0.5)).unwrap_err();
        assert!(
            err == CutError::NotBorderToBorder,
            "una ranura interior debe delegarse al kirigami, fue {err:?}"
        );
    }

    /// GARANTIZA: si la recta parte un contorno cóncavo en más de dos trozos, se
    /// RECHAZA con su cuenta de cruces en vez de devolver un polígono con
    /// puentes de anchura cero (lo que haría un recorte ingenuo).
    #[test]
    fn a_concave_paper_cut_into_many_pieces_is_rejected() {
        // Papel en forma de U: una recta horizontal baja lo cruza 4 veces.
        let u: [Point; 8] = [
            (0.0, 0.0),
            (3.0, 0.0),
            (3.0, 3.0),
            (2.0, 3.0),
            (2.0, 1.0),
            (1.0, 1.0),
            (1.0, 3.0),
            (0.0, 3.0),
        ];
        let err = split_outline(&u, (-1.0, 2.0), (4.0, 2.0)).unwrap_err();
        assert!(
            matches!(err, CutError::MultiplePieces { crossings: 4 }),
            "esperaba 4 cruces, fue {err:?}"
        );
    }

    /// GARANTIZA: entradas basura NO producen un papel corrupto.
    #[test]
    fn garbage_input_is_rejected() {
        assert_eq!(
            split_outline(&SQUARE[..2], (0.0, 0.0), (1.0, 1.0)).unwrap_err(),
            CutError::InvalidOutline
        );
        assert_eq!(
            split_outline(&SQUARE, (1.0, 1.0), (1.0, 1.0)).unwrap_err(),
            CutError::InvalidOutline,
            "un corte de longitud cero no define recta"
        );
        assert_eq!(
            split_outline(&SQUARE, (f64::NAN, 0.0), (1.0, 1.0)).unwrap_err(),
            CutError::InvalidOutline
        );
    }

    /// GARANTIZA: un corte que solo roza un borde no inventa una mitad vacía.
    #[test]
    fn a_tangent_cut_does_not_produce_an_empty_half() {
        let err = split_outline(&SQUARE, (0.0, -1.0), (0.0, 3.0)).unwrap_err();
        assert!(
            matches!(err, CutError::NotBorderToBorder | CutError::DegenerateResult),
            "rozar el borde no parte el papel, fue {err:?}"
        );
    }
}
