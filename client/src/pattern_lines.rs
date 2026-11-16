//! Las líneas del patrón sobre el papel plegado de la PISTA: de qué cara son, cuánto se separan
//! del papel y qué grosor tienen. Puro (sin ECS); los sistemas están en `track_systems`.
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
}
