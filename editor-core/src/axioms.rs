//! Axiomas de Huzita-Justin (O1–O7) como resolvedores geométricos PUROS
//! (Fase 6.6).
//!
//! Los siete axiomas describen TODOS los pliegues construibles con un solo
//! doblez que alinea puntos y/o rectas dadas. Aquí cada uno es una función
//! cerrada que recibe puntos/rectas y devuelve la(s) **recta de pliegue**
//! resultante(s). No hay ventana ni ECS: es geometría 2D testeable headless,
//! igual que el resto de `editor-core`.
//!
//! ## Contrato con el editor
//!
//! Las rectas que producen los axiomas son INFINITAS. La herramienta UI
//! («plegar A sobre B», estilo ORIPA) toma cada [`Line`], la recorta al papel
//! con [`clip_to_paper`] y la inserta como una LÍNEA DE REFERENCIA
//! ([`crate::document::ElementKind::Reference`]) — nunca como pliegue. El
//! usuario decide después si la traza como montaña/valle. Esto respeta la
//! decisión semántica nº3 del documento: las referencias son geometría de
//! construcción, jamás entran a `planarize`.
//!
//! ## Representación
//!
//! Una recta es su forma implícita NORMALIZADA `a·x + b·y + c = 0` con
//! `a² + b² = 1`. Esta forma hace triviales las tres operaciones que los
//! axiomas repiten sin cesar: distancia con signo (`a·x + b·y + c`), reflexión
//! de un punto, y bisección (dos rectas normalizadas se combinan sumando o
//! restando coeficientes). El plano es el mismo `(f64, f64)` del documento.
//!
//! ## Multiplicidad de soluciones
//!
//! O3 devuelve hasta 2 rectas (las dos bisectrices), O5 hasta 2 (intersección
//! círculo-recta), O6 hasta 3 (la tangente común a dos parábolas — una
//! cúbica). Cada función devuelve un `Vec<Line>` con TODAS las soluciones
//! reales; la UI presenta las candidatas y el usuario elige. O1/O2/O4/O7 son
//! únicos (devuelven `Option`).
//!
//! ## O6, el delicado
//!
//! O6 lleva un punto a una recta y otro punto a otra recta a la vez: su recta
//! de pliegue es la tangente común a dos parábolas (foco = punto, directriz =
//! recta), lo que en general es una CÚBICA (0..3 soluciones reales). En lugar
//! de derivar la cúbica simbólica en `tan(θ/2)` — numéricamente frágil — se
//! plantea la ecuación de eliminación `F(θ) = 0` en la dirección normal del
//! pliegue SIN divisiones (se elimina el desplazamiento `k` cruzando las dos
//! condiciones de reflexión), se muestrea densamente en `θ ∈ [0, π)`, se
//! acotan los cambios de signo, se refina con Newton, y CADA candidata se
//! **valida** reflejando de verdad los focos sobre sus directrices. Una raíz
//! espuria se descarta por geometría, no por fe en un coeficiente.

/// Punto del plano del documento.
pub type Point = (f64, f64);

/// Tolerancia geométrica para validación y detección de degeneraciones.
/// Coherente con las escalas del documento (papel de lado ~2.0).
const EPS: f64 = 1e-9;

/// Tolerancia de aceptación al validar candidatas de O6 (residuo de reflexión).
const O6_TOL: f64 = 1e-7;

/// Recta infinita en forma implícita normalizada `a·x + b·y + c = 0` con
/// `a² + b² = 1`. `(a, b)` es la normal unitaria; `(-b, a)` la dirección.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub a: f64,
    pub b: f64,
    pub c: f64,
}

impl Line {
    /// Construye desde coeficientes crudos normalizándolos. `None` si la normal
    /// es degenerada (`a² + b² ≈ 0`) o algún coeficiente no es finito.
    pub fn from_coeffs(a: f64, b: f64, c: f64) -> Option<Line> {
        let n = (a * a + b * b).sqrt();
        if !n.is_finite() || n < EPS || !c.is_finite() {
            return None;
        }
        Some(Line { a: a / n, b: b / n, c: c / n })
    }

    /// Recta que pasa por dos puntos distintos.
    pub fn through(p: Point, q: Point) -> Option<Line> {
        let dir = (q.0 - p.0, q.1 - p.1);
        // Normal perpendicular a la dirección.
        let (a, b) = (-dir.1, dir.0);
        let c = -(a * p.0 + b * p.1);
        Line::from_coeffs(a, b, c)
    }

    /// Distancia con signo de un punto a la recta (positiva del lado de la
    /// normal). Como la forma está normalizada, es la distancia euclídea real.
    pub fn signed_distance(&self, p: Point) -> f64 {
        self.a * p.0 + self.b * p.1 + self.c
    }

    /// Reflexión de un punto respecto a la recta.
    pub fn reflect(&self, p: Point) -> Point {
        let d = self.signed_distance(p);
        (p.0 - 2.0 * d * self.a, p.1 - 2.0 * d * self.b)
    }

    /// Dirección unitaria de la recta.
    pub fn direction(&self) -> (f64, f64) {
        (-self.b, self.a)
    }

    /// `true` si el punto está sobre la recta (dentro de tolerancia).
    pub fn contains(&self, p: Point) -> bool {
        self.signed_distance(p).abs() < O6_TOL
    }
}

/// **O1** — la recta que pasa por dos puntos. Única; `None` si coinciden.
pub fn o1(p1: Point, p2: Point) -> Option<Line> {
    Line::through(p1, p2)
}

/// **O2** — pliega `p1` sobre `p2`: la mediatriz del segmento `p1p2`. Única;
/// `None` si los puntos coinciden.
pub fn o2(p1: Point, p2: Point) -> Option<Line> {
    let dir = (p2.0 - p1.0, p2.1 - p1.1);
    let m = ((p1.0 + p2.0) * 0.5, (p1.1 + p2.1) * 0.5);
    // Normal = dirección del segmento (la mediatriz es perpendicular a él).
    let (a, b) = (dir.0, dir.1);
    let c = -(a * m.0 + b * m.1);
    Line::from_coeffs(a, b, c)
}

/// **O3** — pliega la recta `l1` sobre la recta `l2`: las bisectrices. Dos si
/// las rectas se cruzan (bisectriz interna y externa), una si son paralelas
/// (la equidistante), vacío si son coincidentes.
///
/// Las dos bisectrices salen de igualar distancias con signo:
/// `l1(x) = ±l2(x)`. La combinación `(a1∓a2, b1∓b2, c1∓c2)` cubre AMBOS casos
/// y, cuando las rectas son paralelas, una de las dos combinaciones degenera
/// (normal nula) y se descarta sola.
pub fn o3(l1: Line, l2: Line) -> Vec<Line> {
    let mut out = Vec::new();
    for sign in [1.0f64, -1.0] {
        if let Some(line) =
            Line::from_coeffs(l1.a + sign * l2.a, l1.b + sign * l2.b, l1.c + sign * l2.c)
        {
            push_unique(&mut out, line);
        }
    }
    out
}

/// **O4** — pliega por `p` perpendicularmente a la recta `l`. Única.
pub fn o4(p: Point, l: Line) -> Option<Line> {
    // La normal del pliegue es la dirección de `l`.
    let (a, b) = l.direction();
    let c = -(a * p.0 + b * p.1);
    Line::from_coeffs(a, b, c)
}

/// **O5** — pliega por `pivot` llevando `moving` sobre la recta `l`. La recta
/// de pliegue pasa por `pivot` y refleja `moving` a un punto de `l`; como el
/// pliegue conserva la distancia a `pivot`, la imagen está en el círculo de
/// centro `pivot` y radio `|pivot − moving|`. Hasta 2 soluciones (las dos
/// intersecciones círculo-recta), 1 si es tangente, 0 si no corta.
pub fn o5(pivot: Point, moving: Point, l: Line) -> Vec<Line> {
    let r = distance(pivot, moving);
    // Pie de la perpendicular de `pivot` a `l` y semicuerda.
    let d = l.signed_distance(pivot);
    let disc = r * r - d * d;
    if disc < -EPS {
        return Vec::new();
    }
    let h = disc.max(0.0).sqrt();
    let foot = (pivot.0 - d * l.a, pivot.1 - d * l.b);
    let u = l.direction();
    let mut out = Vec::new();
    for s in [1.0f64, -1.0] {
        let q = (foot.0 + s * h * u.0, foot.1 + s * h * u.1);
        // Pliegue = mediatriz de `moving` y su imagen `q` (pasa por `pivot`
        // porque `|pivot−moving| = |pivot−q| = r`).
        if let Some(line) = o2(moving, q) {
            push_unique(&mut out, line);
        }
        if h < EPS {
            break; // tangente: una sola solución
        }
    }
    out
}

/// **O6** — pliega llevando `p1` sobre `l1` y `p2` sobre `l2` a la vez. Hasta
/// 3 soluciones reales (tangente común a dos parábolas — la cúbica). Ver la
/// nota «O6, el delicado» en la cabecera del módulo para el método.
pub fn o6(p1: Point, l1: Line, p2: Point, l2: Line) -> Vec<Line> {
    // F(θ) = 0 en la dirección normal n = (cosθ, sinθ) del pliegue, obtenida
    // por eliminación del desplazamiento k entre las dos condiciones de
    // reflexión (sin divisiones → sin polos):
    //
    //   α_i = n·n_i,  β_i = n·p_i,  d_i = n_i·p_i,  k_i = −c_i
    //   R_i = (k_i − d_i) + 2 β_i α_i        (2k α_i = R_i)
    //   F   = R1 α2 − R2 α1
    //       = (k1−d1) α2 − (k2−d2) α1 + 2 α1 α2 (β1 − β2)
    let k1 = -l1.c;
    let k2 = -l2.c;
    let d1 = l1.a * p1.0 + l1.b * p1.1;
    let d2 = l2.a * p2.0 + l2.b * p2.1;

    let f = |theta: f64| -> f64 {
        let (ct, st) = (theta.cos(), theta.sin());
        let a1 = ct * l1.a + st * l1.b;
        let a2 = ct * l2.a + st * l2.b;
        let b1 = ct * p1.0 + st * p1.1;
        let b2 = ct * p2.0 + st * p2.1;
        (k1 - d1) * a2 - (k2 - d2) * a1 + 2.0 * a1 * a2 * (b1 - b2)
    };

    let mut out = Vec::new();
    for theta in find_roots(&f, 0.0, std::f64::consts::PI, 720) {
        let (ct, st) = (theta.cos(), theta.sin());
        let a1 = ct * l1.a + st * l1.b;
        let a2 = ct * l2.a + st * l2.b;
        let b1 = ct * p1.0 + st * p1.1;
        let b2 = ct * p2.0 + st * p2.1;
        // k = R_i / (2 α_i); usa la ecuación con |α_i| mayor (más estable).
        let k = if a1.abs() >= a2.abs() {
            if a1.abs() < EPS {
                continue;
            }
            (k1 - d1 + 2.0 * b1 * a1) / (2.0 * a1)
        } else {
            (k2 - d2 + 2.0 * b2 * a2) / (2.0 * a2)
        };
        let Some(line) = Line::from_coeffs(ct, st, -k) else { continue };
        // Validación geométrica: reflejar de verdad y comprobar incidencia.
        if line.reflect(p1).pipe(|q| l1.signed_distance(q).abs()) < O6_TOL
            && line.reflect(p2).pipe(|q| l2.signed_distance(q).abs()) < O6_TOL
        {
            push_unique(&mut out, line);
        }
    }
    out
}

/// **O7** — pliega perpendicularmente a `l2` llevando `p` sobre `l1`. Única;
/// `None` si `l1` es perpendicular a `l2` (el pliegue, paralelo a `l1`, no
/// puede mover `p` hasta ella).
pub fn o7(p: Point, l1: Line, l2: Line) -> Option<Line> {
    // Normal del pliegue = dirección de l2 (pliegue ⟂ l2).
    let (na, nb) = l2.direction();
    // α1 = n·n1; si es ~0, l1 ∥ dirección de pliegue → sin solución.
    let a1 = na * l1.a + nb * l1.b;
    if a1.abs() < EPS {
        return None;
    }
    let k1 = -l1.c;
    let n_dot_p = na * p.0 + nb * p.1;
    let n1_dot_p = l1.a * p.0 + l1.b * p.1;
    let k = n_dot_p + (k1 - n1_dot_p) / (2.0 * a1);
    Line::from_coeffs(na, nb, -k)
}

/// **Incentro** del triángulo `(a, b, c)` (7.4): el centro de la circunferencia
/// inscrita, intersección de las tres bisectrices internas. Media de los
/// vértices ponderada por la longitud del lado OPUESTO. `None` si el triángulo
/// es degenerado (colineal / área ~0). Base de la construcción "incentro" de
/// ORIPA (tres segmentos vértice→incentro, el gadget de la oreja de conejo).
pub fn incenter(a: Point, b: Point, c: Point) -> Option<Point> {
    let la = distance(b, c); // lado opuesto a A
    let lb = distance(a, c); // opuesto a B
    let lc = distance(a, b); // opuesto a C
    let perimeter = la + lb + lc;
    // Área (por producto cruz): descarta triángulos degenerados.
    let area2 = ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs();
    if perimeter < EPS || area2 < EPS {
        return None;
    }
    Some((
        (la * a.0 + lb * b.0 + lc * c.0) / perimeter,
        (la * a.1 + lb * b.1 + lc * c.1) / perimeter,
    ))
}

/// **Segmento por valor** (7.4): desde `origin`, longitud `length` y ángulo
/// `angle_deg` (grados, CCW desde +X). Es la "entrada por valor" de ORIPA.
/// `None` si la longitud no es finita positiva.
pub fn segment_by_value(origin: Point, length: f64, angle_deg: f64) -> Option<(Point, Point)> {
    if !length.is_finite() || length <= 0.0 || !angle_deg.is_finite() {
        return None;
    }
    let rad = angle_deg.to_radians();
    let end = (origin.0 + length * rad.cos(), origin.1 + length * rad.sin());
    Some((origin, end))
}

/// Recorta una recta infinita al contorno del papel, devolviendo el segmento
/// (los dos puntos extremos de la cuerda). `None` si la recta no corta el
/// polígono. Para polígonos cóncavos donde la recta cruza más de dos veces se
/// devuelven los extremos (mín/máx a lo largo de la recta): basta para una
/// línea de construcción.
pub fn clip_to_paper(line: Line, outline: &[Point]) -> Option<(Point, Point)> {
    if outline.len() < 2 {
        return None;
    }
    let u = line.direction();
    let proj = |p: Point| u.0 * p.0 + u.1 * p.1;
    let mut lo: Option<(f64, Point)> = None;
    let mut hi: Option<(f64, Point)> = None;
    let mut consider = |p: Point| {
        let t = proj(p);
        if lo.is_none_or(|(tl, _)| t < tl) {
            lo = Some((t, p));
        }
        if hi.is_none_or(|(th, _)| t > th) {
            hi = Some((t, p));
        }
    };

    let n = outline.len();
    for i in 0..n {
        let av = outline[i];
        let bv = outline[(i + 1) % n];
        let da = line.signed_distance(av);
        let db = line.signed_distance(bv);
        if da.abs() < EPS && db.abs() < EPS {
            // Arista colineal con la recta: ambos extremos cuentan.
            consider(av);
            consider(bv);
        } else if (da <= 0.0 && db >= 0.0) || (da >= 0.0 && db <= 0.0) {
            let denom = da - db;
            if denom.abs() < EPS {
                continue;
            }
            let t = da / denom;
            consider((av.0 + t * (bv.0 - av.0), av.1 + t * (bv.1 - av.1)));
        }
    }

    match (lo, hi) {
        (Some((_, p)), Some((_, q))) if distance(p, q) > EPS => Some((p, q)),
        _ => None,
    }
}

// -- utilidades internas -----------------------------------------------------

fn distance(a: Point, b: Point) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Añade una recta si no está ya presente (misma recta salvo signo global de
/// los coeficientes, que representa la misma geometría).
fn push_unique(out: &mut Vec<Line>, line: Line) {
    let same = |x: &Line| {
        (x.a - line.a).abs() < 1e-7 && (x.b - line.b).abs() < 1e-7 && (x.c - line.c).abs() < 1e-7
    };
    let opposite = |x: &Line| {
        (x.a + line.a).abs() < 1e-7 && (x.b + line.b).abs() < 1e-7 && (x.c + line.c).abs() < 1e-7
    };
    if !out.iter().any(|x| same(x) || opposite(x)) {
        out.push(line);
    }
}

/// Encuentra las raíces de `f` en `[lo, hi)` muestreando en `samples`
/// intervalos, acotando los cambios de signo y refinando cada uno con Newton
/// (con derivada numérica) más respaldo de bisección. Diseñado para las ≤3
/// raíces de la ecuación de O6: el muestreo denso las separa todas.
fn find_roots(f: &impl Fn(f64) -> f64, lo: f64, hi: f64, samples: usize) -> Vec<f64> {
    let step = (hi - lo) / samples as f64;
    let mut roots = Vec::new();
    let mut prev_x = lo;
    let mut prev_v = f(lo);
    for i in 1..=samples {
        let x = lo + step * i as f64;
        let v = f(x);
        if prev_v == 0.0 {
            push_root(&mut roots, prev_x);
        } else if prev_v * v < 0.0 {
            push_root(&mut roots, refine(f, prev_x, x));
        }
        prev_x = x;
        prev_v = v;
    }
    roots
}

fn push_root(roots: &mut Vec<f64>, r: f64) {
    if !roots.iter().any(|&x| (x - r).abs() < 1e-8) {
        roots.push(r);
    }
}

/// Refina una raíz acotada en `[a, b]` combinando Newton (derivada numérica)
/// con bisección de respaldo cuando el paso de Newton se sale del intervalo.
fn refine(f: &impl Fn(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let mut fa = f(a);
    let mut x = 0.5 * (a + b);
    for _ in 0..60 {
        let fx = f(x);
        if fx.abs() < 1e-14 {
            return x;
        }
        // Mantén el bracket.
        if fa * fx < 0.0 {
            b = x;
        } else {
            a = x;
            fa = fx;
        }
        // Paso de Newton con derivada numérica.
        let h = 1e-7;
        let dfx = (f(x + h) - f(x - h)) / (2.0 * h);
        let nx = if dfx.abs() > EPS { x - fx / dfx } else { f64::NAN };
        x = if nx.is_finite() && nx > a && nx < b { nx } else { 0.5 * (a + b) };
    }
    x
}

/// Azúcar para encadenar (mantiene legible la validación de O6).
trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> Pipe for T {}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    fn line_contains(l: &Line, p: Point) -> bool {
        l.signed_distance(p).abs() < 1e-6
    }

    // -- O1 ------------------------------------------------------------------

    #[test]
    fn o1_through_two_points() {
        let l = o1((0.0, 0.0), (1.0, 1.0)).unwrap();
        assert!(line_contains(&l, (0.0, 0.0)));
        assert!(line_contains(&l, (1.0, 1.0)));
        assert!(line_contains(&l, (2.0, 2.0)));
        assert!(!line_contains(&l, (1.0, 0.0)));
    }

    #[test]
    fn o1_degenerate_when_points_coincide() {
        assert!(o1((1.0, 1.0), (1.0, 1.0)).is_none());
    }

    // -- O2 ------------------------------------------------------------------

    #[test]
    fn o2_perpendicular_bisector() {
        let l = o2((0.0, 0.0), (2.0, 0.0)).unwrap();
        // Mediatriz de (0,0)-(2,0) es x = 1.
        assert!(line_contains(&l, (1.0, 5.0)));
        assert!(line_contains(&l, (1.0, -3.0)));
        // Refleja p1 en p2.
        let r = l.reflect((0.0, 0.0));
        assert!(approx(r.0, 2.0) && approx(r.1, 0.0));
    }

    // -- O3 ------------------------------------------------------------------

    #[test]
    fn o3_two_bisectors_when_crossing() {
        let x_axis = Line::from_coeffs(0.0, 1.0, 0.0).unwrap(); // y = 0
        let y_axis = Line::from_coeffs(1.0, 0.0, 0.0).unwrap(); // x = 0
        let bis = o3(x_axis, y_axis);
        assert_eq!(bis.len(), 2);
        // Deben ser y = x  y  y = -x: ambas pasan por el origen con pendiente ±1.
        for l in &bis {
            assert!(line_contains(l, (0.0, 0.0)));
            let p = (1.0, 0.0);
            let refl = l.reflect(p);
            // Reflejar la recta l1 (eje x) debe caer sobre l2 (eje y): un punto
            // del eje x reflejado por la bisectriz cae sobre el eje y.
            assert!(line_contains(&y_axis, refl) || line_contains(&x_axis, refl));
        }
    }

    #[test]
    fn o3_single_bisector_when_parallel() {
        let l1 = Line::from_coeffs(0.0, 1.0, 0.0).unwrap(); // y = 0
        let l2 = Line::from_coeffs(0.0, 1.0, -2.0).unwrap(); // y = 2
        let bis = o3(l1, l2);
        assert_eq!(bis.len(), 1);
        assert!(line_contains(&bis[0], (5.0, 1.0))); // y = 1
    }

    // -- O4 ------------------------------------------------------------------

    #[test]
    fn o4_perpendicular_through_point() {
        let x_axis = Line::from_coeffs(0.0, 1.0, 0.0).unwrap(); // y = 0
        let l = o4((3.0, 7.0), x_axis).unwrap();
        // Perpendicular al eje x por (3,7) es x = 3.
        assert!(line_contains(&l, (3.0, 0.0)));
        assert!(line_contains(&l, (3.0, 100.0)));
    }

    // -- O5 ------------------------------------------------------------------

    #[test]
    fn o5_two_solutions_reflect_onto_line() {
        let l = Line::from_coeffs(0.0, 1.0, 0.0).unwrap(); // y = 0
        let pivot = (0.0, 2.0);
        let moving = (3.0, 2.0); // radio = 3 > dist(pivot,l)=2 → dos cortes
        let folds = o5(pivot, moving, l);
        assert_eq!(folds.len(), 2);
        for f in &folds {
            // El pliegue pasa por el pivote y lleva `moving` a la recta.
            assert!(line_contains(f, pivot));
            let img = f.reflect(moving);
            assert!(line_contains(&l, img));
        }
    }

    #[test]
    fn o5_no_solution_when_circle_misses_line() {
        let l = Line::from_coeffs(0.0, 1.0, 0.0).unwrap(); // y = 0
        let pivot = (0.0, 5.0);
        let moving = (0.0, 3.0); // radio 2 < distancia 5
        assert!(o5(pivot, moving, l).is_empty());
    }

    // -- O6 ------------------------------------------------------------------

    /// Construye un caso con solución CONOCIDA: se elige el pliegue `f`, se
    /// derivan los puntos reflejando puntos de las directrices, y se comprueba
    /// que O6 recupera `f`. Corrección por construcción, sin números mágicos.
    #[test]
    fn o6_recovers_known_fold() {
        let fold = Line::from_coeffs(1.0, 2.0, -1.0).unwrap();
        let l1 = Line::from_coeffs(0.0, 1.0, 0.5).unwrap(); // y = -0.5
        let l2 = Line::from_coeffs(1.0, 0.0, -0.3).unwrap(); // x = 0.3
                                                             // p1 es la reflexión de un punto de l1; así `fold` lleva p1 a l1.
        let p1 = fold.reflect((0.7, -0.5));
        let p2 = fold.reflect((0.3, 1.4));
        let sols = o6(p1, l1, p2, l2);
        assert!(!sols.is_empty(), "O6 debe hallar al menos la solución construida");
        assert!(
            sols.iter().any(|s| {
                (approx(s.a, fold.a) && approx(s.b, fold.b) && approx(s.c, fold.c))
                    || (approx(s.a, -fold.a) && approx(s.b, -fold.b) && approx(s.c, -fold.c))
            }),
            "la solución construida {fold:?} debe estar entre {sols:?}"
        );
        // Toda solución devuelta es VÁLIDA (refleja p1→l1 y p2→l2).
        for s in &sols {
            assert!(line_contains(&l1, s.reflect(p1)));
            assert!(line_contains(&l2, s.reflect(p2)));
        }
    }

    /// Caso con TRES tangentes comunes reales (la cúbica de O6 con tres
    /// raíces — el régimen de la trisección de ángulo). Regresión sobre el
    /// conteo, que prueba que el buscador de raíces las separa TODAS, más la
    /// validación geométrica de cada una.
    #[test]
    fn o6_three_real_solutions() {
        let l1 = Line::from_coeffs(0.0, 1.0, 1.0).unwrap(); // y = -1
        let l2 = Line::from_coeffs(1.0, -1.0, 0.0).unwrap(); // y = x
        let p1 = (-1.0, 1.0);
        let p2 = (2.0, 1.0);
        let sols = o6(p1, l1, p2, l2);
        assert_eq!(sols.len(), 3, "esperadas 3 tangentes comunes, hay {}", sols.len());
        for s in &sols {
            assert!(line_contains(&l1, s.reflect(p1)));
            assert!(line_contains(&l2, s.reflect(p2)));
        }
    }

    // -- O7 ------------------------------------------------------------------

    #[test]
    fn o7_perpendicular_fold_maps_point_onto_line() {
        let l1 = Line::from_coeffs(0.0, 1.0, 0.0).unwrap(); // y = 0
        let l2 = Line::from_coeffs(1.0, 0.0, 0.0).unwrap(); // x = 0 (vertical)
        let p = (2.0, 3.0);
        let fold = o7(p, l1, l2).unwrap();
        // Pliegue ⟂ l2 (vertical) → pliegue horizontal.
        assert!(approx(fold.a.abs(), 1.0) && approx(fold.b, 0.0) || approx(fold.b.abs(), 1.0));
        // Lleva p a l1.
        assert!(line_contains(&l1, fold.reflect(p)));
    }

    #[test]
    fn o7_none_when_target_parallel_to_fold() {
        // l1 vertical, l2 vertical → pliegue ⟂ l2 es horizontal, paralelo a
        // NADA que pueda llevar p a una recta vertical salvo… l1 es vertical
        // y el pliegue horizontal no mueve p en x. Sin solución.
        let l1 = Line::from_coeffs(1.0, 0.0, -5.0).unwrap(); // x = 5
        let l2 = Line::from_coeffs(1.0, 0.0, 0.0).unwrap(); // x = 0
        assert!(o7((2.0, 3.0), l1, l2).is_none());
    }

    // -- clip_to_paper -------------------------------------------------------

    #[test]
    fn clip_diagonal_across_unit_square() {
        let square = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
        let diag = o1((0.0, 0.0), (2.0, 2.0)).unwrap();
        let (p, q) = clip_to_paper(diag, &square).unwrap();
        // Extremos deben ser las dos esquinas opuestas (en algún orden).
        let corners = [(0.0, 0.0), (2.0, 2.0)];
        assert!(corners.iter().any(|c| approx(c.0, p.0) && approx(c.1, p.1)));
        assert!(corners.iter().any(|c| approx(c.0, q.0) && approx(c.1, q.1)));
    }

    #[test]
    fn clip_returns_none_when_line_misses_paper() {
        let square = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
        let outside = Line::from_coeffs(0.0, 1.0, 5.0).unwrap(); // y = -5
        assert!(clip_to_paper(outside, &square).is_none());
    }

    #[test]
    fn clip_vertical_line_through_square() {
        let square = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
        let vline = Line::from_coeffs(1.0, 0.0, -1.0).unwrap(); // x = 1
        let (p, q) = clip_to_paper(vline, &square).unwrap();
        assert!(approx(p.0, 1.0) && approx(q.0, 1.0));
        let ys = [p.1, q.1];
        assert!(ys.iter().any(|y| approx(*y, 0.0)) && ys.iter().any(|y| approx(*y, 2.0)));
    }

    // -- incentro / por valor (7.4) -----------------------------------------

    #[test]
    fn incenter_of_right_triangle() {
        // Triángulo (0,0),(4,0),(0,3): lados 3,4,5; incentro conocido en
        // (r, r) con r = (a+b−c)/2 = (3+4−5)/2 = 1.
        let i = incenter((0.0, 0.0), (4.0, 0.0), (0.0, 3.0)).unwrap();
        assert!(approx(i.0, 1.0) && approx(i.1, 1.0), "incentro {i:?}");
    }

    #[test]
    fn incenter_none_for_degenerate() {
        assert!(incenter((0.0, 0.0), (1.0, 0.0), (2.0, 0.0)).is_none(), "colineal");
        assert!(incenter((1.0, 1.0), (1.0, 1.0), (2.0, 3.0)).is_none(), "vértices repetidos");
    }

    #[test]
    fn segment_by_value_places_endpoint() {
        let (a, b) = segment_by_value((1.0, 1.0), 2.0, 90.0).unwrap();
        assert_eq!(a, (1.0, 1.0));
        assert!(approx(b.0, 1.0) && approx(b.1, 3.0), "90° sube 2: {b:?}");
        assert!(segment_by_value((0.0, 0.0), 0.0, 0.0).is_none(), "longitud nula");
    }
}
