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

/// Recorta el segmento `a→b` al interior del contorno, o `None` si no queda
/// nada dentro.
///
/// # Para qué
///
/// Para que la tijera se lleve lo que hay dibujado en el trozo que corta. Antes
/// del corte solo se recortaba la geometría a la CAJA ENVOLVENTE del papel
/// nuevo, así que los trazos del pedazo eliminado se quedaban flotando fuera del
/// contorno: se veían, estorbaban y llegaban al plegado como pliegues que ya no
/// existen sobre papel que ya no existe.
///
/// La política de «nunca se borra geometría al cambiar el papel» sigue en pie
/// para REDIMENSIONAR —ahí encoger y volver a agrandar debe recuperar el
/// dibujo—, pero un CORTE no es un redimensionado: es una tijera, y lo que
/// separa no vuelve.
///
/// # Convexidad
///
/// Se recorta por semiplanos (Cyrus–Beck), lo que exige contorno CONVEXO. Lo es
/// por construcción: el papel nace rectangular y [`split_outline`] parte con una
/// recta, y cortar un convexo por una recta da dos convexos.
pub fn clip_segment(outline: &[Point], a: Point, b: Point) -> Option<(Point, Point)> {
    if outline.len() < 3 {
        return None;
    }
    // El signo del área da el devanado, y de él sale hacia dónde mira la normal
    // exterior de cada lado.
    let sentido = if signed_area(outline) >= 0.0 { 1.0 } else { -1.0 };
    let d = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    // Tolerancia relativa al tamaño del papel: un trazo apoyado EN el borde
    // pertenece al papel y no debe desaparecer por un error de redondeo.
    let escala = outline
        .iter()
        .fold(0.0_f64, |m, p| m.max(p.0.abs()).max(p.1.abs()))
        .max(1.0);
    let eps = escala * 1e-9;
    for i in 0..outline.len() {
        let p = outline[i];
        let q = outline[(i + 1) % outline.len()];
        let lado = (q.0 - p.0, q.1 - p.1);
        // Normal EXTERIOR del lado, orientada con el devanado.
        let n = (lado.1 * sentido, -lado.0 * sentido);
        let denom = n.0 * d.0 + n.1 * d.1;
        let num = n.0 * (a.0 - p.0) + n.1 * (a.1 - p.1);
        if denom.abs() <= f64::EPSILON {
            // Paralelo al lado: o está dentro del semiplano o no está en absoluto.
            if num > eps {
                return None;
            }
            continue;
        }
        let t = -num / denom;
        if denom < 0.0 {
            t0 = t0.max(t); // entra
        } else {
            t1 = t1.min(t); // sale
        }
        if t0 > t1 {
            return None;
        }
    }
    let punto = |t: f64| (a.0 + d.0 * t, a.1 + d.1 * t);
    let (i, f) = (punto(t0), punto(t1));
    // Lo que queda dentro tiene que ser un segmento, no un punto.
    if (f.0 - i.0).hypot(f.1 - i.1) <= eps {
        return None;
    }
    Some((i, f))
}

/// Trozos del segmento `a→b` que caen DENTRO del contorno, en orden desde `a`.
///
/// A diferencia de [`clip_segment`], no exige contorno convexo: parte el
/// segmento por cada cruce con el borde y se queda con los tramos cuyo punto
/// medio está dentro. Un contorno cóncavo puede devolver VARIOS trozos, que es
/// justo lo que hace falta para dibujar una línea de rejilla sobre un papel
/// recortado.
///
/// # Para qué
///
/// La rejilla del editor se pintaba sobre la CAJA ENVOLVENTE del papel. Con
/// papel rectangular da igual —la caja ES el papel—, pero en cuanto se corta, la
/// hoja pasa a ser un polígono y la rejilla se salía por los trozos que ya no
/// existen. El código lo declaraba como límite cosmético, y dejó de serlo el día
/// que cortar se volvió una herramienta de uso normal: la rejilla es la
/// referencia para dibujar, y una referencia sobre papel inexistente invita a
/// dibujar donde no se puede.
pub fn clip_segment_pieces(outline: &[Point], a: Point, b: Point) -> Vec<(Point, Point)> {
    if outline.len() < 3 {
        return Vec::new();
    }
    let d = (b.0 - a.0, b.1 - a.1);
    let largo = d.0.hypot(d.1);
    if largo <= 0.0 {
        return Vec::new();
    }
    // Parámetros de corte: los extremos más cada cruce con un lado.
    let mut ts = vec![0.0_f64, 1.0];
    for i in 0..outline.len() {
        let p = outline[i];
        let q = outline[(i + 1) % outline.len()];
        let e = (q.0 - p.0, q.1 - p.1);
        let den = d.0 * e.1 - d.1 * e.0;
        if den.abs() <= f64::EPSILON {
            continue; // paralelo: no aporta corte
        }
        let t = ((p.0 - a.0) * e.1 - (p.1 - a.1) * e.0) / den;
        let u = ((p.0 - a.0) * d.1 - (p.1 - a.1) * d.0) / den;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
            ts.push(t);
        }
    }
    ts.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    let punto = |t: f64| (a.0 + d.0 * t, a.1 + d.1 * t);
    // Tolerancia en el PARÁMETRO: descarta trozos de longitud despreciable.
    let min_t = (1e-9 / largo).min(1e-6);
    let mut trozos = Vec::new();
    for par in ts.windows(2) {
        let (t0, t1) = (par[0], par[1]);
        if t1 - t0 <= min_t {
            continue;
        }
        if point_in_polygon(outline, punto((t0 + t1) * 0.5)) {
            trozos.push((punto(t0), punto(t1)));
        }
    }
    // Une los trozos contiguos: un cruce tangente parte el segmento sin que
    // ninguno de los dos lados salga del papel, y dibujarlo en dos gizmos con
    // una costura invisible no aporta nada.
    let mut unidos: Vec<(Point, Point)> = Vec::new();
    for (i, f) in trozos {
        match unidos.last_mut() {
            Some(ultimo) if (ultimo.1 .0 - i.0).hypot(ultimo.1 .1 - i.1) <= 1e-9 => ultimo.1 = f,
            _ => unidos.push((i, f)),
        }
    }
    unidos
}

/// ¿Está el punto dentro del polígono? Cruce de rayos, válido para cóncavos.
fn point_in_polygon(outline: &[Point], p: Point) -> bool {
    let mut dentro = false;
    let n = outline.len();
    for i in 0..n {
        let a = outline[i];
        let b = outline[(i + 1) % n];
        if (a.1 > p.1) != (b.1 > p.1) {
            let x = a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0);
            if p.0 < x {
                dentro = !dentro;
            }
        }
    }
    dentro
}

#[cfg(test)]
mod tests_recorte {
    use super::*;

    /// GARANTIZA que la rejilla se recorta al papel: un tramo que sale del
    /// contorno se devuelve cortado, y el que está entero fuera no se devuelve.
    ///
    /// Es lo que arregla la rejilla flotando tras un corte. Antes se pintaba
    /// sobre la CAJA ENVOLVENTE, y con papel rectangular daba igual —la caja ES
    /// el papel—, pero en cuanto se corta, la hoja pasa a ser un polígono y la
    /// referencia para dibujar quedaba sobre papel que ya no existe.
    #[test]
    fn grid_lines_are_clipped_to_the_paper_outline() {
        // Triángulo: mitad de un cuadrado de lado 2 cortado por su diagonal.
        let contorno = vec![(0.0, 0.0), (2.0, 0.0), (0.0, 2.0)];

        // Un tramo horizontal a media altura cruza la diagonal: se corta.
        let t = clip_segment_pieces(&contorno, (0.0, 1.0), (2.0, 1.0));
        assert_eq!(t.len(), 1, "un solo trozo dentro");
        assert!((t[0].0 .0 - 0.0).abs() < 1e-9);
        assert!((t[0].1 .0 - 1.0).abs() < 1e-9, "se corta en la diagonal, x = 1");

        // Un tramo entero en el lado eliminado no devuelve nada.
        assert!(
            clip_segment_pieces(&contorno, (1.5, 1.5), (1.9, 1.9)).is_empty(),
            "fuera del papel no se pinta"
        );

        // Y uno entero dentro sale intacto.
        let d = clip_segment_pieces(&contorno, (0.2, 0.2), (0.6, 0.6));
        assert_eq!(d.len(), 1);
        assert!((d[0].0 .0 - 0.2).abs() < 1e-9 && (d[0].1 .0 - 0.6).abs() < 1e-9);
    }

    /// GARANTIZA que un contorno CÓNCAVO devuelve VARIOS trozos.
    ///
    /// `clip_segment` —el del corte— no sirve para esto: trabaja por semiplanos
    /// y exige convexidad. La rejilla no puede permitírselo, porque un papel
    /// recortado dos veces deja de ser convexo y ahí una línea entra, sale y
    /// vuelve a entrar.
    #[test]
    fn a_concave_outline_yields_several_pieces() {
        // «U»: cuadrado de lado 3 con una muesca rectangular en el centro.
        let contorno = vec![
            (0.0, 0.0),
            (3.0, 0.0),
            (3.0, 3.0),
            (2.0, 3.0),
            (2.0, 1.0),
            (1.0, 1.0),
            (1.0, 3.0),
            (0.0, 3.0),
        ];
        let t = clip_segment_pieces(&contorno, (0.0, 2.0), (3.0, 2.0));
        assert_eq!(t.len(), 2, "la muesca parte la linea en dos: {t:?}");
        assert!((t[0].1 .0 - 1.0).abs() < 1e-9, "el primer trozo acaba en la muesca");
        assert!((t[1].0 .0 - 2.0).abs() < 1e-9, "el segundo arranca al otro lado");
    }
}
