//! Las líneas del patrón sobre el papel plegado (la PISTA y el plegado de siempre, rígido y
//! física): de qué cara son, cuánto se separan del papel y qué grosor tienen. Puro (sin ECS);
//! los sistemas están en `track_systems` (pista) y `app::draw_overlay` (plegado de siempre, con
//! [`PatternLines`]).
//!
//! # Por qué las líneas traspasaban el papel
//!
//! Antes cada extremo se adelantaba hacia el OJO el 0,2 % de su distancia a la cámara
//! (`fold_model::toward_eye`, para ganar el desempate de profundidad). Con la cámara a ~9
//! unidades son ~0,018 unidades; el grosor del papel (y por tanto el hueco entre dos capas) es
//! `1e-3 ×` la barra media del patrón, del orden de `1e-4`. La línea de una capa de abajo se
//! adelantaba, pues, DECENAS de grosores: salía por delante de las capas que la cubren y se
//! veía a través del papel, desde los dos lados.
//!
//! # La solución
//!
//! Las líneas son de UNA cara: el ANVERSO. Se levantan una fracción del GROSOR
//! ([`LINE_LIFT_OF_THICKNESS`]) a lo largo de la normal del anverso del triángulo en que viven,
//! no hacia el ojo. Así (1) no empatan en profundidad con su hoja (están por encima), (2) las
//! tapa la propia hoja desde el reverso (están por detrás de ella vistas desde allí) y (3) las
//! tapa cualquier hoja que tengan delante, porque la separación cabe en el hueco entre capas.
//! Se dibujan con prueba de profundidad real (gizmos), sin sesgo de profundidad.
//!
//! ANVERSO = la cara hacia la que apunta el devanado antihorario del papel (el de
//! `FoldTrack::triangles`, que `TrackPose::render` conserva): con el papel plano del visor es
//! `+Y`, la cara que mira a la cámara por defecto (`(4, 8, 4)` mirando al origen). Las capas
//! vueltas al plegar llevan su anverso hacia abajo, y sus líneas con él.

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::prelude::*;
use std::collections::HashMap;

use crate::track_view::CreaseEdge;

/// Grosor (px) del trazo de las líneas del patrón en 3D. Antes 2 px (el de los gizmos por
/// defecto); un trazo fino, que deja ver el sombreado de las capas debajo.
pub const PATTERN_LINE_WIDTH: f32 = 1.0;

/// Sesgo de profundidad de los gizmos del patrón: 0 = prueba de profundidad exacta. La
/// separación del papel es geométrica ([`LINE_LIFT_OF_THICKNESS`]); si en ángulos muy rasantes
/// se ven las líneas rotas, es aquí (un valor negativo MUY pequeño) donde se ajusta.
pub const PATTERN_DEPTH_BIAS: f32 = 0.0;

/// Cuánto se levanta una línea sobre su hoja, como fracción del grosor del papel. Menos de la
/// mitad: las líneas de dos hojas contiguas que se miran no se cruzan, y ninguna llega a la
/// hoja de al lado.
pub const LINE_LIFT_OF_THICKNESS: f32 = 0.25;

/// Longitud de la suma de dos normales unitarias por debajo de la cual se consideran opuestas
/// (pliegue cerrado del todo).
const CLOSED_FOLD_SUM: f32 = 1.0e-3;

/// «Este tramo no tiene triángulo» (caché de otra pista).
pub const NO_TRIANGLE: u32 = u32::MAX;

/// El grupo de gizmos de las líneas del patrón (su propio grosor, sin tocar el de los demás).
#[derive(Default, Reflect)]
pub struct PatternGizmos;

impl GizmoConfigGroup for PatternGizmos {}

/// La configuración del grupo: trazo fino y prueba de profundidad.
pub fn pattern_gizmo_config() -> GizmoConfig {
    GizmoConfig {
        line: GizmoLineConfig { width: PATTERN_LINE_WIDTH, ..Default::default() },
        depth_bias: PATTERN_DEPTH_BIAS,
        ..Default::default()
    }
}

/// La separación de las líneas respecto a su hoja para un papel de grosor `thickness`; 0 si el
/// grosor no es un número positivo y finito.
pub fn lift_distance(thickness: f64) -> f32 {
    if thickness.is_finite() && thickness > 0.0 {
        (thickness * f64::from(LINE_LIFT_OF_THICKNESS)) as f32
    } else {
        0.0
    }
}

/// La normal unitaria del ANVERSO del triángulo `a, b, c` (devanado antihorario del papel);
/// `ZERO` si es degenerado.
pub fn front_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    (b - a).cross(c - a).normalize_or_zero()
}

/// Los extremos `a`, `b` levantados `lift` a lo largo de `normal`.
pub fn lifted(a: Vec3, b: Vec3, normal: Vec3, lift: f32) -> (Vec3, Vec3) {
    (a + normal * lift, b + normal * lift)
}

/// Un triángulo de `triangles` por cada tramo de `edges`: el primero que contiene sus dos nodos
/// (los tramos de un pliegue son aristas de la malla) o, si no hay, el primero que contiene el
/// primer nodo; [`NO_TRIANGLE`] si no hay ninguno. Se calcula UNA vez por pista.
pub fn edge_triangles(triangles: &[[usize; 3]], edges: &[CreaseEdge]) -> Vec<u32> {
    let mut by_edge: HashMap<(usize, usize), u32> = HashMap::new();
    let mut by_node: HashMap<usize, u32> = HashMap::new();
    for (t, tri) in triangles.iter().enumerate() {
        for k in 0..3 {
            let (p, q) = (tri[k], tri[(k + 1) % 3]);
            by_edge.entry((p.min(q), p.max(q))).or_insert(t as u32);
            by_node.entry(p).or_insert(t as u32);
        }
    }
    edges
        .iter()
        .map(|e| {
            let (a, b) = (e.a as usize, e.b as usize);
            by_edge
                .get(&(a.min(b), a.max(b)))
                .or_else(|| by_node.get(&a))
                .copied()
                .unwrap_or(NO_TRIANGLE)
        })
        .collect()
}

/// Las hojas de cada pliegue del plegado de SIEMPRE (modelo rígido y física), y cuánto se
/// levantan las líneas sobre ellas. Se construye UNA vez por modelo o sesión (en
/// `FoldModel::from_trajectory` y `PhysicsView::new`), nunca por fotograma.
///
/// # Regla del levantado
///
/// Cada tramo vive en una o dos hojas (triángulos de la malla): en el borde del papel, una; en un
/// pliegue interior, dos, con normales de anverso distintas. Se levanta [`lift`](Self::lift) por
/// la normal MEDIA de los anversos de sus hojas (la suma normalizada): así queda por el lado del
/// anverso de las dos y NUNCA en el plano de ninguna. Levantarlo por la normal de UNA hoja lo
/// dejaría, en un valle de 90°, exactamente en el plano de la otra (empate de profundidad: el
/// parpadeo que se quiere evitar). Con las dos normales opuestas (pliegue cerrado del todo) la
/// suma es nula y se usa la de la primera hoja.
///
/// Coste por fotograma: un producto vectorial por hoja y una normalización por tramo, sin
/// reservas de memoria; antes eran dos interpolaciones por tramo.
#[derive(Debug, Clone, Default)]
pub struct PatternLines {
    /// Por tramo, hasta dos triángulos (índices de nodo) que contienen su arista.
    faces: Vec<[Option<[usize; 3]>; 2]>,
    lift: f32,
}

impl PatternLines {
    /// Para los tramos `edges` (pares de nodos) sobre la malla `triangles`; `thickness` es el
    /// grosor del papel (ver [`lift_distance`]).
    pub fn from_edges(
        triangles: &[[usize; 3]],
        edges: impl IntoIterator<Item = (usize, usize)>,
        thickness: f64,
    ) -> Self {
        // Por arista (ordenada), los triángulos que la tienen, en el orden de la malla.
        let mut by_edge: HashMap<(usize, usize), [Option<[usize; 3]>; 2]> = HashMap::new();
        for tri in triangles {
            for k in 0..3 {
                let (p, q) = (tri[k], tri[(k + 1) % 3]);
                let slots = by_edge.entry((p.min(q), p.max(q))).or_default();
                if let Some(slot) = slots.iter_mut().find(|s| s.is_none()) {
                    *slot = Some(*tri);
                }
            }
        }
        let faces = edges
            .into_iter()
            .map(|(a, b)| by_edge.get(&(a.min(b), a.max(b))).copied().unwrap_or_default())
            .collect();
        Self { faces, lift: lift_distance(thickness) }
    }

    /// Para los pliegues de `cp` sobre la malla `triangles`, con el grosor de papel del motor.
    pub fn new(triangles: &[[usize; 3]], cp: &engine::cp::CreasePattern) -> Self {
        Self::from_edges(
            triangles,
            cp.creases.iter().map(|c| (c.v0, c.v1)),
            engine::flat_figure::paper_thickness(cp),
        )
    }

    /// Cuánto se levantan las líneas (unidades de render).
    pub fn lift(&self) -> f32 {
        self.lift
    }

    /// Cuántas hojas tiene el pliegue `k` (0 = ninguna conocida).
    pub fn face_count(&self, k: usize) -> usize {
        self.faces.get(k).map_or(0, |f| f.iter().flatten().count())
    }

    /// Los extremos del pliegue `k` (nodos `a`, `b`), levantados sobre su(s) hoja(s) en las
    /// `positions` del fotograma. Sin hojas, o con las hojas degeneradas, no se mueve.
    pub fn segment(&self, k: usize, a: usize, b: usize, positions: &[Vec3]) -> (Vec3, Vec3) {
        let normals = self
            .faces
            .get(k)
            .into_iter()
            .flatten()
            .flatten()
            .map(|t| front_normal(positions[t[0]], positions[t[1]], positions[t[2]]));
        // Suma de los anversos; si se anulan (pliegue cerrado), el de la primera hoja útil.
        let mut sum = Vec3::ZERO;
        let mut first = Vec3::ZERO;
        for n in normals {
            if first == Vec3::ZERO {
                first = n;
            }
            sum += n;
        }
        // «Se anulan» = anversos opuestos con menos de ~0,06° de diferencia: más allá de eso la
        // dirección de la suma sería ruido numérico.
        let direction = if sum.length() > CLOSED_FOLD_SUM { sum.normalize() } else { first };
        lifted(positions[a], positions[b], direction, self.lift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track_view::CreaseEdge;
    use bevy::prelude::Vec3;
    use engine::cp::CreaseAssignment;

    /// Grosor de trazo que tenían las líneas antes (el de los gizmos de Bevy por defecto).
    const PREVIOUS_WIDTH: f32 = 2.0;

    /// GARANTIZA: el trazo del patrón en 3D es más fino que el de antes (2 px) y sigue siendo
    /// visible (no baja de 1 px), y la configuración del grupo de gizmos lo lleva con la prueba
    /// de profundidad sin sesgo (la separación del papel es geométrica, no un sesgo).
    #[test]
    fn the_pattern_stroke_is_thinner_than_before_but_still_visible() {
        const { assert!(PATTERN_LINE_WIDTH < PREVIOUS_WIDTH) };
        const { assert!(PATTERN_LINE_WIDTH >= 1.0) };
        let config = pattern_gizmo_config();
        assert_eq!(config.line.width, PATTERN_LINE_WIDTH);
        assert_eq!(config.depth_bias, PATTERN_DEPTH_BIAS);
        assert!(config.enabled);
    }

    /// GARANTIZA: la separación del papel es una fracción del GROSOR del papel: positiva, menor
    /// que la mitad (dos líneas de dos capas contiguas que se miran no se cruzan) y proporcional;
    /// sin grosor válido no hay separación (en vez de un número inventado).
    #[test]
    fn the_lift_is_a_fraction_of_the_paper_thickness_below_half_of_it() {
        let t = 1.0e-3;
        let lift = lift_distance(t);
        assert!(lift > 0.0 && f64::from(lift) < t / 2.0, "{lift}");
        assert!((f64::from(lift) - t * f64::from(LINE_LIFT_OF_THICKNESS)).abs() < 1e-9);
        assert!((lift_distance(2.0 * t) - 2.0 * lift).abs() < 1e-9, "proporcional");
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(lift_distance(bad), 0.0, "grosor {bad}");
        }
    }

    /// GARANTIZA: el ANVERSO es la cara hacia la que apunta el devanado antihorario del papel
    /// (en el visor, `+Y` con el papel plano: la cara que mira a la cámara por defecto); un
    /// triángulo vuelto del revés apunta al otro lado y uno degenerado no tiene normal.
    #[test]
    fn the_front_side_is_where_the_paper_winding_points() {
        // Papel plano del visor: (x, y) del papel -> (x, 0, -y), antihorario en el papel.
        let (a, b, c) = (Vec3::ZERO, Vec3::X, -Vec3::Z);
        assert_eq!(front_normal(a, b, c), Vec3::Y);
        assert_eq!(front_normal(a, c, b), -Vec3::Y, "vuelto del revés");
        assert_eq!(front_normal(a, a, b), Vec3::ZERO, "degenerado");
        let big = front_normal(a * 7.0, b * 7.0, c * 7.0);
        assert!((big.length() - 1.0).abs() < 1e-6, "unitaria");
    }

    /// GARANTIZA: la línea se levanta por el LADO DEL ANVERSO de su cara, los dos extremos lo
    /// mismo, y sin normal (triángulo degenerado) no se mueve.
    #[test]
    fn a_line_is_lifted_along_the_front_normal() {
        let (a, b) = (Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0));
        let (la, lb) = lifted(a, b, Vec3::Y, 0.25);
        assert_eq!((la, lb), (Vec3::new(1.0, 0.25, 0.0), Vec3::new(2.0, 0.25, 0.0)));
        assert_eq!(lifted(a, b, Vec3::ZERO, 0.25), (a, b), "sin normal no se mueve");
    }

    /// GARANTIZA, con la escala real: dos hojas contiguas separadas un grosor, ambas con el
    /// anverso hacia arriba, y la línea de la de abajo levantada queda DEBAJO de la hoja de
    /// arriba (la hoja de arriba la tapa) y POR ENCIMA de la suya (no se hunde en ella).
    #[test]
    fn a_lifted_line_stays_between_its_own_sheet_and_the_next_one() {
        let t = 1.0e-3_f64;
        let lift = lift_distance(t);
        let (lower, upper) = (0.0_f32, t as f32);
        let line_y = lower + lift;
        assert!(line_y > lower, "por encima de su hoja");
        assert!(line_y < upper, "por debajo de la hoja de arriba");
        // Y la línea de la hoja de arriba tampoco baja a la de abajo si va al revés (anverso
        // hacia abajo): queda a `lift` de la suya, dentro del hueco, sin cruzar a la de abajo.
        let flipped_y = upper - lift;
        assert!(flipped_y > line_y, "las dos líneas del hueco no se cruzan");
    }

    /// GARANTIZA: cada tramo de pliegue encuentra un triángulo que contiene sus dos nodos
    /// (el primero que lo tenga), uno que solo contiene su primer nodo es el recurso, y un nodo
    /// que no existe no tiene triángulo.
    #[test]
    fn every_crease_edge_finds_a_triangle_of_the_mesh() {
        let tris = [[0, 1, 2], [1, 3, 2]];
        let e = |a, b| CreaseEdge { a, b, assignment: CreaseAssignment::Mountain };
        let edges = [e(1, 2), e(3, 2), e(0, 3), e(9, 10)];
        assert_eq!(edge_triangles(&tris, &edges), vec![0, 1, 0, NO_TRIANGLE]);
    }

    /// Dos hojas que comparten el pliegue (nodos 0 y 1, el eje X): la A, plana, con el anverso
    /// hacia +Y; la B, girada `phi` sobre el eje (`phi` > 0 hacia el anverso: valle). Las dos con
    /// el devanado del papel (la arista compartida se recorre al revés en cada una).
    fn hinge(phi: f32) -> ([[usize; 3]; 2], Vec<Vec3>) {
        let positions = vec![Vec3::ZERO, Vec3::X, -Vec3::Z, Vec3::new(0.0, phi.sin(), phi.cos())];
        ([[0, 1, 2], [1, 0, 3]], positions)
    }

    /// Un `PatternLines` de un solo pliegue (0, 1) sobre las hojas de `hinge` con levantado 1.
    fn hinge_lines(tris: &[[usize; 3]]) -> PatternLines {
        PatternLines::from_edges(tris, [(0, 1)], 4.0)
    }

    /// GARANTIZA: el pliegue se encuentra en sus DOS hojas si es interior y en UNA si es de
    /// borde, y el levantado es una fracción del grosor.
    #[test]
    fn a_crease_knows_its_one_or_two_sheets_and_its_lift() {
        let (tris, _) = hinge(0.0);
        let lines = PatternLines::from_edges(&tris, [(0, 1), (0, 2), (7, 8)], 4.0);
        assert_eq!(lines.face_count(0), 2, "interior: dos hojas");
        assert_eq!(lines.face_count(1), 1, "de borde: una");
        assert_eq!(lines.face_count(2), 0, "sin malla: ninguna");
        assert_eq!(lines.face_count(9), 0, "fuera de rango");
        assert!((lines.lift() - 1.0).abs() < 1e-6, "{}", lines.lift());
    }

    /// GARANTIZA: sobre el papel PLANO el tramo se levanta recto hacia el anverso (+Y) en los
    /// dos extremos, tanto si es interior como si es de borde.
    #[test]
    fn a_flat_crease_is_lifted_straight_up_on_the_front() {
        let (tris, pos) = hinge(0.0);
        let lines = PatternLines::from_edges(&tris, [(0, 1), (0, 2)], 4.0);
        for k in 0..2 {
            let (a, b) = lines.segment(k, 0, if k == 0 { 1 } else { 2 }, &pos);
            assert!((a - (pos[0] + Vec3::Y)).length() < 1e-5, "k={k} a={a}");
            let end = pos[if k == 0 { 1 } else { 2 }];
            assert!((b - (end + Vec3::Y)).length() < 1e-5, "k={k} b={b}");
        }
    }

    /// GARANTIZA: en un VALLE de 90° el tramo queda por la normal MEDIA de los anversos: a
    /// distancia positiva (lift/√2) del plano de CADA hoja. Levantarlo por la normal de una sola
    /// hoja lo dejaría en el plano de la otra (empate de profundidad, el parpadeo).
    #[test]
    fn a_valley_at_90_degrees_is_lifted_off_both_planes() {
        let (tris, pos) = hinge(std::f32::consts::FRAC_PI_2);
        let (a, _) = hinge_lines(&tris).segment(0, 0, 1, &pos);
        let h = std::f32::consts::FRAC_1_SQRT_2;
        assert!((a.y - h).abs() < 1e-5, "distancia al plano de la hoja A (y = 0): {}", a.y);
        assert!((-a.z - h).abs() < 1e-5, "distancia al plano de la hoja B (z = 0): {}", a.z);
    }

    /// GARANTIZA: en una MONTAÑA de 90° pasa lo mismo por el otro lado: la normal media apunta
    /// hacia fuera del pico, a distancia positiva de las dos hojas.
    #[test]
    fn a_mountain_at_90_degrees_is_lifted_off_both_planes() {
        let (tris, pos) = hinge(-std::f32::consts::FRAC_PI_2);
        let (a, _) = hinge_lines(&tris).segment(0, 0, 1, &pos);
        let h = std::f32::consts::FRAC_1_SQRT_2;
        assert!((a.y - h).abs() < 1e-5, "{}", a.y);
        assert!((a.z - h).abs() < 1e-5, "{}", a.z);
    }

    /// GARANTIZA, para todo diedro hasta casi cerrado: el tramo queda por el lado del ANVERSO de
    /// las dos hojas (producto escalar positivo con cada normal) y la separación es finita.
    #[test]
    fn the_lifted_crease_is_on_the_front_of_both_sheets_at_any_dihedral() {
        for deg in (-170..=170).step_by(10) {
            let (tris, pos) = hinge((deg as f32).to_radians());
            let (a, b) = hinge_lines(&tris).segment(0, 0, 1, &pos);
            let up = a - pos[0];
            assert!(a.is_finite() && b.is_finite(), "{deg}°");
            assert!((up - (b - pos[1])).length() < 1e-6, "{deg}°: los dos extremos igual");
            for t in tris {
                let n = front_normal(pos[t[0]], pos[t[1]], pos[t[2]]);
                assert!(up.dot(n) > 0.0, "{deg}°: debe quedar por delante de la hoja {t:?}");
            }
        }
    }

    /// GARANTIZA: con el pliegue cerrado del todo (anversos opuestos) la suma de normales es
    /// nula y el tramo no se pierde ni da un número no finito: se levanta por la primera hoja.
    #[test]
    fn a_fully_closed_crease_falls_back_to_the_first_sheet() {
        let (tris, pos) = hinge(std::f32::consts::PI);
        let (a, b) = hinge_lines(&tris).segment(0, 0, 1, &pos);
        assert!((a - (pos[0] + Vec3::Y)).length() < 1e-4, "{a}");
        assert!((b - (pos[1] + Vec3::Y)).length() < 1e-4, "{b}");
    }

    /// GARANTIZA: un tramo sin hojas, o con las hojas degeneradas, no se mueve (nunca NaN).
    #[test]
    fn a_crease_without_usable_sheets_is_not_moved() {
        let pos = vec![Vec3::ZERO, Vec3::X, Vec3::X * 2.0];
        let lines = PatternLines::from_edges(&[[0, 1, 2]], [(0, 1), (5, 6)], 4.0);
        assert_eq!(lines.segment(0, 0, 1, &pos), (pos[0], pos[1]), "triángulo degenerado");
        assert_eq!(lines.segment(1, 0, 1, &pos), (pos[0], pos[1]), "sin hoja");
        assert_eq!(lines.segment(7, 0, 1, &pos), (pos[0], pos[1]), "tramo desconocido");
    }

    /// GARANTIZA con un patrón de verdad (Miura 3×3), en dos fotogramas del plegado: cada pliegue
    /// encuentra sus hojas, su tramo se levanta exactamente `lift` y queda por el anverso de
    /// todas ellas. Y las caras del patrón van en el devanado del papel (antihorario en el
    /// plano del patrón): sin eso «anverso» no sería la cara que ve la cámara por defecto.
    /// (El fotograma 0 del fixture NO es plano: ya trae los ángulos de arranque de la Miura.)
    #[test]
    fn the_rigid_model_lifts_every_crease_of_the_miura_on_the_front() {
        let mut model = crate::fold_model::FoldModel::from_json(crate::fold_model::MIURA_3X3_JSON)
            .expect("el Miura resuelve");
        let tris = crate::fold_model::triangulate_fan(&model.cp);
        let lines = PatternLines::new(&tris, &model.cp);
        assert!(lines.lift() > 0.0 && lines.lift().is_finite());
        for t in &tris {
            let p = |i: usize| model.cp.vertices[t[i]].position;
            let area2 =
                (p(1).x - p(0).x) * (p(2).y - p(0).y) - (p(2).x - p(0).x) * (p(1).y - p(0).y);
            assert!(area2 > 0.0, "triángulo {t:?} en sentido horario en el patrón");
        }
        for fraction in [0.0, 0.6] {
            model.set_fraction(fraction);
            let pos = model.current_positions();
            for (k, c) in model.cp.creases.iter().enumerate() {
                assert!(lines.face_count(k) >= 1, "pliegue {k} sin hoja");
                let (a, _) = lines.segment(k, c.v0, c.v1, &pos);
                let up = a - pos[c.v0];
                assert!((up.length() - lines.lift()).abs() < 1e-6, "k={k} f={fraction}");
                for t in tris.iter().filter(|t| t.contains(&c.v0) && t.contains(&c.v1)) {
                    let n = front_normal(pos[t[0]], pos[t[1]], pos[t[2]]);
                    assert!(up.dot(n) > 0.0, "k={k} f={fraction}: detrás de la hoja {t:?}");
                }
            }
        }
    }
}
