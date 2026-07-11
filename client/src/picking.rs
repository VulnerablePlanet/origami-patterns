//! Picking PURO: rayos en espacio mundo, intersección rayo-triángulo por
//! Möller–Trumbore (Möller & Trumbore 1997, implementación propia del client;
//! el `moller_intersect` del engine es barrido triángulo-triángulo y NO se
//! toca) y selección de vértices/creases por proximidad al rayo.
//!
//! Sin dependencias de ventana ni ECS: todo testeable headless.

use bevy::math::{Mat4, Vec2, Vec3};

/// Rayo en espacio mundo con dirección normalizada.
#[derive(Debug, Clone, Copy)]
pub struct PickRay {
    pub origin: Vec3,
    pub dir: Vec3,
}

/// Impacto rayo-triángulo: distancia `t` a lo largo del rayo y coordenadas
/// baricéntricas (u, v) del punto de impacto.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TriHit {
    pub t: f32,
    pub u: f32,
    pub v: f32,
}

/// Elemento seleccionable de la escena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PickTarget {
    Vertex(usize),
    Crease(usize),
}

/// Construye el rayo de cámara que pasa por un punto NDC (x, y ∈ [−1, 1],
/// +Y hacia arriba). `world_from_view` es el transform de la cámara (inversa
/// de la view matrix) y `clip_from_view` una proyección con convención wgpu
/// (profundidad clip en [0, 1], como `Mat4::perspective_rh`).
pub fn ray_from_ndc(ndc: Vec2, world_from_view: Mat4, clip_from_view: Mat4) -> PickRay {
    let world_from_clip = world_from_view * clip_from_view.inverse();
    let unproject = |z: f32| -> Vec3 {
        let p = world_from_clip * ndc.extend(z).extend(1.0);
        p.truncate() / p.w
    };
    // Punto sobre el plano near (z=0 en wgpu) y un punto interior del frustum:
    // el rayo une ambos alejándose de la cámara.
    let near = unproject(0.0);
    let inner = unproject(0.5);
    PickRay { origin: near, dir: (inner - near).normalize() }
}

/// Intersección rayo-triángulo de Möller–Trumbore, SIN backface culling (el
/// papel es de doble cara). Devuelve `None` si el rayo es paralelo al plano
/// del triángulo, si el impacto cae fuera (con una tolerancia epsilon en los
/// bordes, que cuentan como impacto) o si queda detrás del origen.
pub fn moller_trumbore(ray: &PickRay, a: Vec3, b: Vec3, c: Vec3) -> Option<TriHit> {
    const EPS: f32 = 1e-7;
    let e1 = b - a;
    let e2 = c - a;
    let p = ray.dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < EPS {
        return None; // Paralelo al plano del triángulo.
    }
    let inv_det = 1.0 / det;
    let s = ray.origin - a;
    let u = s.dot(p) * inv_det;
    if !(-EPS..=1.0 + EPS).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = ray.dir.dot(q) * inv_det;
    if v < -EPS || u + v > 1.0 + EPS {
        return None;
    }
    let t = e2.dot(q) * inv_det;
    if t <= EPS {
        return None; // El triángulo queda detrás del origen del rayo.
    }
    Some(TriHit { t, u, v })
}

/// Distancia mínima entre el rayo (t ≥ 0) y un punto, junto con el parámetro
/// `t` del punto más cercano sobre el rayo.
pub fn ray_point_distance(ray: &PickRay, p: Vec3) -> (f32, f32) {
    let t = (p - ray.origin).dot(ray.dir).max(0.0);
    ((ray.origin + ray.dir * t - p).length(), t)
}

/// Distancia mínima entre el rayo (t ≥ 0) y el segmento [a, b], junto con el
/// parámetro `t` sobre el rayo del punto de máxima aproximación. Método de
/// Ericson (Real-Time Collision Detection §5.1.9) con re-proyección tras el
/// clamp de cada parámetro.
pub fn ray_segment_distance(ray: &PickRay, a: Vec3, b: Vec3) -> (f32, f32) {
    const EPS: f32 = 1e-9;
    let e = b - a;
    let w = ray.origin - a;
    let bb = ray.dir.dot(e);
    let c = e.dot(e);
    let d = ray.dir.dot(w);
    let ee = e.dot(w);
    // Segmento degenerado: distancia rayo-punto.
    if c < EPS {
        let (dist, t) = ray_point_distance(ray, a);
        return (dist, t);
    }
    let denom = c - bb * bb; // ≥ 0 (Cauchy-Schwarz; dir es unitaria).
    let mut s = if denom > EPS { ((ee - d * bb) / denom).clamp(0.0, 1.0) } else { 0.0 };
    let mut t = s * bb - d;
    if t < 0.0 {
        // Re-proyecta s con t fijado al origen del rayo.
        t = 0.0;
        s = (ee / c).clamp(0.0, 1.0);
    }
    let closest_ray = ray.origin + ray.dir * t;
    let closest_seg = a + e * s;
    ((closest_ray - closest_seg).length(), t)
}

/// Geometría seleccionable de la escena (posiciones del frame ACTUAL).
pub struct PickScene<'a> {
    pub positions: &'a [Vec3],
    /// (índice de crease original, (v0, v1)).
    pub creases: &'a [(usize, (usize, usize))],
    pub triangles: &'a [[usize; 3]],
}

/// Radios de captura en unidades de mundo.
#[derive(Debug, Clone, Copy)]
pub struct PickRadii {
    pub vertex: f32,
    pub crease: f32,
}

/// Resuelve qué elemento queda bajo el cursor, con estas reglas:
/// 1. El impacto más cercano contra la malla (Möller–Trumbore) define la
///    profundidad de oclusión: no se puede seleccionar a través del papel
///    (candidatos claramente detrás del impacto quedan descartados).
/// 2. Prioridad vértice > crease (un vértice pertenece a varias creases y es
///    el objetivo más específico).
/// 3. Entre candidatos del mismo tipo gana el más cercano al rayo.
pub fn pick(ray: &PickRay, scene: &PickScene<'_>, radii: PickRadii) -> Option<PickTarget> {
    let surface_t = scene
        .triangles
        .iter()
        .filter_map(|tri| {
            moller_trumbore(
                ray,
                scene.positions[tri[0]],
                scene.positions[tri[1]],
                scene.positions[tri[2]],
            )
        })
        .map(|hit| hit.t)
        .fold(f32::INFINITY, f32::min);

    // Tolerancia de oclusión: los elementos viven SOBRE la superficie, así
    // que un candidato visible tiene t ≈ surface_t; uno oculto queda detrás.
    let visible = |t: f32, radius: f32| t <= surface_t + radius * 2.0;

    let best_vertex = scene
        .positions
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let (dist, t) = ray_point_distance(ray, *p);
            (dist <= radii.vertex && visible(t, radii.vertex)).then_some((dist, i))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, i)) = best_vertex {
        return Some(PickTarget::Vertex(i));
    }

    let best_crease = scene
        .creases
        .iter()
        .filter_map(|(crease_id, (v0, v1))| {
            let (dist, t) = ray_segment_distance(ray, scene.positions[*v0], scene.positions[*v1]);
            (dist <= radii.crease && visible(t, radii.crease)).then_some((dist, *crease_id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    best_crease.map(|(_, id)| PickTarget::Crease(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    fn ray(origin: Vec3, toward: Vec3) -> PickRay {
        PickRay { origin, dir: (toward - origin).normalize() }
    }

    /// Triángulo de referencia en el plano z=0.
    const A: Vec3 = Vec3::new(0.0, 0.0, 0.0);
    const B: Vec3 = Vec3::new(2.0, 0.0, 0.0);
    const C: Vec3 = Vec3::new(0.0, 2.0, 0.0);

    /// GARANTIZA: un rayo que atraviesa el interior del triángulo impacta,
    /// con t igual a la distancia geométrica y baricéntricas coherentes.
    #[test]
    fn moller_hits_inside() {
        let r = ray(Vec3::new(0.5, 0.5, 3.0), Vec3::new(0.5, 0.5, 0.0));
        let hit = moller_trumbore(&r, A, B, C).expect("debe impactar");
        assert!((hit.t - 3.0).abs() < EPS);
        assert!((hit.u - 0.25).abs() < EPS && (hit.v - 0.25).abs() < EPS);
    }

    /// GARANTIZA: un rayo que pasa fuera del triángulo NO impacta.
    #[test]
    fn moller_misses_outside() {
        let r = ray(Vec3::new(3.0, 3.0, 3.0), Vec3::new(3.0, 3.0, 0.0));
        assert!(moller_trumbore(&r, A, B, C).is_none());
    }

    /// GARANTIZA: el impacto exactamente sobre un borde (u=0) y sobre un
    /// vértice (u=v=0) cuenta como impacto (epsilon inclusivo: sin "costuras"
    /// muertas entre triángulos adyacentes).
    #[test]
    fn moller_hits_edge_and_vertex() {
        let edge = ray(Vec3::new(0.0, 1.0, 5.0), Vec3::new(0.0, 1.0, 0.0));
        assert!(moller_trumbore(&edge, A, B, C).is_some(), "borde AB→AC");
        let vertex = ray(Vec3::new(0.0, 0.0, 5.0), A);
        assert!(moller_trumbore(&vertex, A, B, C).is_some(), "vértice A");
    }

    /// GARANTIZA: un rayo paralelo al plano del triángulo no impacta (no hay
    /// división por determinante ≈ 0).
    #[test]
    fn moller_parallel_ray_misses() {
        let r = PickRay { origin: Vec3::new(-1.0, 0.5, 0.0), dir: Vec3::X };
        assert!(moller_trumbore(&r, A, B, C).is_none());
    }

    /// GARANTIZA: un triángulo DETRÁS del origen del rayo no impacta (t > 0).
    #[test]
    fn moller_behind_origin_misses() {
        let r = PickRay { origin: Vec3::new(0.5, 0.5, -1.0), dir: -Vec3::Z };
        assert!(moller_trumbore(&r, A, B, C).is_none());
    }

    /// GARANTIZA: el rayo funciona igual impactando por la cara trasera
    /// (sin backface culling: el papel se pica desde ambos lados).
    #[test]
    fn moller_hits_backface() {
        let r = ray(Vec3::new(0.5, 0.5, -3.0), Vec3::new(0.5, 0.5, 0.0));
        let hit = moller_trumbore(&r, A, B, C).expect("debe impactar por detrás");
        assert!((hit.t - 3.0).abs() < EPS);
    }

    /// GARANTIZA: `ray_from_ndc` en el centro de pantalla devuelve el rayo
    /// desde el near plane a lo largo de la dirección de mirada (−Z local).
    #[test]
    fn ray_from_ndc_center_matches_view_direction() {
        let world_from_view =
            Mat4::from_rotation_translation(bevy::math::Quat::IDENTITY, Vec3::new(1.0, 2.0, 5.0));
        let proj = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.5, 0.1, 100.0);
        let r = ray_from_ndc(Vec2::ZERO, world_from_view, proj);
        assert!((r.dir - Vec3::NEG_Z).length() < EPS);
        assert!((r.origin - Vec3::new(1.0, 2.0, 5.0 - 0.1)).length() < 1e-3);
    }

    /// GARANTIZA: round-trip — un punto de mundo arbitrario proyectado a NDC
    /// queda sobre el rayo generado desde ese NDC.
    #[test]
    fn ray_from_ndc_roundtrip_through_world_point() {
        let world_from_view = Mat4::from_rotation_translation(
            bevy::math::Quat::from_rotation_y(0.7) * bevy::math::Quat::from_rotation_x(-0.3),
            Vec3::new(2.0, 3.0, 6.0),
        );
        let proj = Mat4::perspective_rh(1.0, 16.0 / 9.0, 0.1, 100.0);
        let target = Vec3::new(0.4, -0.8, 1.2);
        let clip = proj * world_from_view.inverse() * target.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let r = ray_from_ndc(ndc.truncate(), world_from_view, proj);
        let (dist, _) = ray_point_distance(&r, target);
        assert!(dist < 1e-3, "el punto debe quedar sobre el rayo (dist = {dist})");
    }

    /// GARANTIZA: distancia rayo-segmento en los tres regímenes (interior,
    /// clamp en un extremo y segmento degenerado).
    #[test]
    fn ray_segment_distance_regimes() {
        let r = PickRay { origin: Vec3::ZERO, dir: Vec3::X };
        // Segmento perpendicular que cruza por (2, 0±, 1): distancia 1.
        let (d, t) = ray_segment_distance(&r, Vec3::new(2.0, -1.0, 1.0), Vec3::new(2.0, 1.0, 1.0));
        assert!((d - 1.0).abs() < EPS && (t - 2.0).abs() < EPS);
        // Segmento cuyo punto más cercano es un extremo.
        let (d, _) = ray_segment_distance(&r, Vec3::new(3.0, 2.0, 0.0), Vec3::new(3.0, 5.0, 0.0));
        assert!((d - 2.0).abs() < EPS);
        // Degenerado (a == b): igual que rayo-punto.
        let (d, _) = ray_segment_distance(&r, Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 0.0));
        assert!((d - 1.0).abs() < EPS);
    }

    /// Escena mínima: un triángulo con una crease en su borde AB.
    fn scene<'a>(
        positions: &'a [Vec3],
        creases: &'a [(usize, (usize, usize))],
        triangles: &'a [[usize; 3]],
    ) -> PickScene<'a> {
        PickScene { positions, creases, triangles }
    }

    const RADII: PickRadii = PickRadii { vertex: 0.1, crease: 0.05 };

    /// GARANTIZA: con el cursor cerca de un vértice que también está sobre
    /// una crease, gana el vértice (prioridad vértice > crease).
    #[test]
    fn pick_prefers_vertex_over_crease() {
        let positions = [A, B, C];
        let creases = [(7, (0, 1))];
        let triangles = [[0, 1, 2]];
        let r = ray(Vec3::new(0.02, 0.01, 4.0), Vec3::new(0.02, 0.01, 0.0));
        let got = pick(&r, &scene(&positions, &creases, &triangles), RADII);
        assert_eq!(got, Some(PickTarget::Vertex(0)));
    }

    /// GARANTIZA: lejos de los vértices pero sobre la crease se selecciona la
    /// crease con su ÍNDICE ORIGINAL (no la posición en la lista filtrada).
    #[test]
    fn pick_selects_crease_by_original_index() {
        let positions = [A, B, C];
        let creases = [(7, (0, 1))];
        let triangles = [[0, 1, 2]];
        let r = ray(Vec3::new(1.0, 0.01, 4.0), Vec3::new(1.0, 0.01, 0.0));
        let got = pick(&r, &scene(&positions, &creases, &triangles), RADII);
        assert_eq!(got, Some(PickTarget::Crease(7)));
    }

    /// GARANTIZA: un vértice OCULTO detrás de la malla no es seleccionable
    /// (la oclusión por Möller–Trumbore manda).
    #[test]
    fn pick_ignores_occluded_vertex() {
        // Pantalla: triángulo grande en z=1 entre el rayo y el vértice 3 en z=0.
        let positions = [
            Vec3::new(-5.0, -5.0, 1.0),
            Vec3::new(5.0, -5.0, 1.0),
            Vec3::new(0.0, 5.0, 1.0),
            Vec3::new(0.0, 0.0, 0.0),
        ];
        let creases: [(usize, (usize, usize)); 0] = [];
        let triangles = [[0, 1, 2]];
        let r = ray(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
        let got = pick(&r, &scene(&positions, &creases, &triangles), RADII);
        assert_eq!(got, None, "el vértice tras el papel no debe picarse");
    }

    /// GARANTIZA: sin candidatos dentro del radio no se selecciona nada
    /// (click en vacío → `None`, que la selección interpreta como deselección).
    #[test]
    fn pick_empty_space_returns_none() {
        let positions = [A, B, C];
        let creases = [(0, (0, 1))];
        let triangles = [[0, 1, 2]];
        let r = ray(Vec3::new(10.0, 10.0, 4.0), Vec3::new(10.0, 10.0, 0.0));
        assert_eq!(pick(&r, &scene(&positions, &creases, &triangles), RADII), None);
    }
}
